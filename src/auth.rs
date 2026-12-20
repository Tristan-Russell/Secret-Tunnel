//! Room-code check that also proves the host is real.
//!
//! Both sides run SPAKE2, a password-authenticated key exchange, with the
//! room code as the password. The code never crosses the wire, so someone
//! watching (or pretending to be the host) can't learn it, and each wrong
//! guess costs a whole connection attempt. Each side then proves it reached
//! the same key with an HMAC over the TLS session's exported keying
//! material, which ties the proof to this exact encrypted connection: a
//! go-between that relays two separate connections gets two different
//! exports and fails the check.

use anyhow::{Result, anyhow};
use hmac::{Hmac, Mac};
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};

use crate::proto::normalise_code;

pub type Handshake = Spake2<Ed25519Group>;

const IDENTITY: &[u8] = b"secret-tunnel room code v2";
const EXPORT_LABEL: &[u8] = b"EXPORTER-secret-tunnel-room-code";

pub const HOST: &[u8] = b"host";
pub const FRIEND: &[u8] = b"friend";

/// Start the exchange; send the returned message to the other side.
pub fn start(code: &str) -> (Handshake, Vec<u8>) {
    Spake2::<Ed25519Group>::start_symmetric(&Password::new(normalise_code(code)), &Identity::new(IDENTITY))
}

/// Finish with the other side's message. With different codes both sides
/// still get a key, just not the same one, which the proofs then reveal.
pub fn finish(hs: Handshake, theirs: &[u8]) -> Result<Vec<u8>> {
    hs.finish(theirs).map_err(|e| anyhow!("bad handshake message: {e:?}"))
}

/// A value unique to this TLS connection.
pub fn binding(conn: &quinn::Connection) -> Result<[u8; 32]> {
    let mut out = [0u8; 32];
    conn.export_keying_material(&mut out, EXPORT_LABEL, b"")
        .map_err(|_| anyhow!("couldn't read the connection's keying material"))?;
    Ok(out)
}

fn mac(key: &[u8], role: &[u8], binding: &[u8; 32]) -> Hmac<Sha256> {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(key).expect("HMAC takes any key length");
    m.update(role);
    m.update(binding);
    m
}

pub fn prove(key: &[u8], role: &[u8], binding: &[u8; 32]) -> Vec<u8> {
    mac(key, role, binding).finalize().into_bytes().to_vec()
}

/// Constant-time check of the other side's proof.
pub fn check(key: &[u8], role: &[u8], binding: &[u8; 32], proof: &[u8]) -> bool {
    mac(key, role, binding).verify_slice(proof).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_code_same_key() {
        let (a, ma) = start("K7PX-9Q");
        let (b, mb) = start("k7px9q");
        let ka = finish(a, &mb).unwrap();
        let kb = finish(b, &ma).unwrap();
        assert_eq!(ka, kb);
        let bind = [7u8; 32];
        assert!(check(&kb, HOST, &bind, &prove(&ka, HOST, &bind)));
        // A proof for one role or connection doesn't pass for another.
        assert!(!check(&kb, FRIEND, &bind, &prove(&ka, HOST, &bind)));
        assert!(!check(&kb, HOST, &[8u8; 32], &prove(&ka, HOST, &bind)));
    }

    #[test]
    fn wrong_code_fails_the_proof() {
        let (a, ma) = start("K7PX9Q");
        let (b, mb) = start("K7PX9R");
        let ka = finish(a, &mb).unwrap();
        let kb = finish(b, &ma).unwrap();
        let bind = [1u8; 32];
        assert!(!check(&kb, HOST, &bind, &prove(&ka, HOST, &bind)));
    }

    #[test]
    fn handshake_hides_the_code() {
        let (_, m1) = start("K7PX9Q");
        let (_, m2) = start("K7PX9Q");
        assert_ne!(m1, m2, "each run is randomised");
        assert!(!m1.windows(6).any(|w| w == b"K7PX9Q"));
    }
}
