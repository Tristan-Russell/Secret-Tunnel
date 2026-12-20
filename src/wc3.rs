//! Warcraft III LAN discovery packets (the "W3GS" protocol).
//!
//! In a LAN lobby, Warcraft III finds games over UDP port 6112:
//! a player looking for games sends `SEARCHGAME`, a hosting game answers
//! with `GAMEINFO`, and the joining game then opens a TCP connection to the
//! address the `GAMEINFO` came from, on the port written at the end of it.
//! That port field is what lets this tool point the game at a local tunnel.

pub const W3GS: u8 = 0xF7;
pub const SEARCHGAME: u8 = 0x2F;
pub const GAMEINFO: u8 = 0x30;
pub const DECREATEGAME: u8 = 0x33;

/// The Frozen Throne and Reign of Chaos product ids, as sent on the wire.
pub const PRODUCT_TFT: [u8; 4] = *b"PX3W";
pub const PRODUCT_ROC: [u8; 4] = *b"3RAW";

/// Smallest GAMEINFO we accept: header, 4 dwords, 3 empty strings,
/// 5 dwords and the port.
const MIN_GAMEINFO: usize = 4 + 16 + 3 + 20 + 2;

/// Build a SEARCHGAME packet for one product and patch version.
pub fn search_game(product: [u8; 4], version: u32) -> Vec<u8> {
    let mut p = vec![W3GS, SEARCHGAME, 0x10, 0x00];
    p.extend_from_slice(&product);
    p.extend_from_slice(&version.to_le_bytes());
    p.extend_from_slice(&0u32.to_le_bytes());
    p
}

/// Build a DECREATEGAME packet, which removes a game from the LAN list.
pub fn decreate_game(host_counter: u32) -> Vec<u8> {
    let mut p = vec![W3GS, DECREATEGAME, 0x08, 0x00];
    p.extend_from_slice(&host_counter.to_le_bytes());
    p
}

/// A GAMEINFO packet as the hosting game sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameInfo {
    raw: Vec<u8>,
}

impl GameInfo {
    /// Parse a GAMEINFO packet. Returns `None` for anything else.
    pub fn parse(buf: &[u8]) -> Option<GameInfo> {
        if buf.len() < MIN_GAMEINFO || buf[0] != W3GS || buf[1] != GAMEINFO {
            return None;
        }
        let declared = u16::from_le_bytes([buf[2], buf[3]]) as usize;
        if declared < MIN_GAMEINFO || declared > buf.len() {
            return None;
        }
        let raw = buf[..declared].to_vec();
        // The game name must be a terminated string.
        raw[20..raw.len() - 2].iter().position(|&b| b == 0)?;
        Some(GameInfo { raw })
    }

    pub fn raw(&self) -> &[u8] {
        &self.raw
    }

    pub fn product(&self) -> [u8; 4] {
        [self.raw[4], self.raw[5], self.raw[6], self.raw[7]]
    }

    pub fn version(&self) -> u32 {
        u32::from_le_bytes(self.raw[8..12].try_into().unwrap())
    }

    /// The host's id for this game; stays the same while the lobby is open.
    pub fn host_counter(&self) -> u32 {
        u32::from_le_bytes(self.raw[12..16].try_into().unwrap())
    }

    pub fn name(&self) -> String {
        let rest = &self.raw[20..];
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        String::from_utf8_lossy(&rest[..end]).into_owned()
    }

    /// The TCP port the hosting game listens on (the last two bytes).
    pub fn port(&self) -> u16 {
        let n = self.raw.len();
        u16::from_le_bytes([self.raw[n - 2], self.raw[n - 1]])
    }

    /// The same packet with the TCP port replaced.
    pub fn with_port(&self, port: u16) -> Vec<u8> {
        let mut p = self.raw.clone();
        let n = p.len();
        p[n - 2..].copy_from_slice(&port.to_le_bytes());
        p
    }

    pub fn product_name(&self) -> &'static str {
        match &self.product() {
            p if p == &PRODUCT_TFT => "Frozen Throne",
            p if p == &PRODUCT_ROC => "Reign of Chaos",
            _ => "Warcraft III",
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A GAMEINFO shaped like the one a 1.26 Frozen Throne host sends.
    pub fn sample_gameinfo(host_counter: u32, name: &str, port: u16) -> Vec<u8> {
        let mut p = vec![W3GS, GAMEINFO, 0, 0];
        p.extend_from_slice(&PRODUCT_TFT);
        p.extend_from_slice(&26u32.to_le_bytes());
        p.extend_from_slice(&host_counter.to_le_bytes());
        p.extend_from_slice(&0x1234_5678u32.to_le_bytes()); // entry key
        p.extend_from_slice(name.as_bytes());
        p.push(0);
        p.push(0); // password
        p.extend_from_slice(b"\x01\x03\x49\x07\x01\x01\x77\x01\x99\x00"); // stat string
        for v in [12u32, 1, 1, 11, 42] {
            p.extend_from_slice(&v.to_le_bytes());
        }
        p.extend_from_slice(&port.to_le_bytes());
        let len = p.len() as u16;
        p[2..4].copy_from_slice(&len.to_le_bytes());
        p
    }

    #[test]
    fn parses_and_rewrites_port() {
        let raw = sample_gameinfo(7, "Tristan's DotA", 6112);
        let g = GameInfo::parse(&raw).expect("parse");
        assert_eq!(g.host_counter(), 7);
        assert_eq!(g.name(), "Tristan's DotA");
        assert_eq!(g.port(), 6112);
        assert_eq!(g.version(), 26);
        assert_eq!(g.product_name(), "Frozen Throne");
        let moved = GameInfo::parse(&g.with_port(6113)).unwrap();
        assert_eq!(moved.port(), 6113);
        assert_eq!(moved.name(), g.name());
        assert_eq!(moved.raw().len(), raw.len());
    }

    #[test]
    fn rejects_other_packets() {
        assert!(GameInfo::parse(&search_game(PRODUCT_TFT, 26)).is_none());
        assert!(GameInfo::parse(&decreate_game(3)).is_none());
        let mut raw = sample_gameinfo(1, "x", 6112);
        raw[2] = 0xFF; // length longer than the packet
        assert!(GameInfo::parse(&raw).is_none());
    }

    #[test]
    fn search_packet_layout() {
        let p = search_game(PRODUCT_ROC, 26);
        assert_eq!(p.len(), 16);
        assert_eq!(&p[..4], &[0xF7, 0x2F, 0x10, 0x00]);
        assert_eq!(&p[4..8], b"3RAW");
        assert_eq!(u32::from_le_bytes(p[8..12].try_into().unwrap()), 26);
    }
}
