//! Messages between the host and players, sent over QUIC streams.

use anyhow::{Context, Result, bail};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const ALPN: &[u8] = b"secret-tunnel/1";
pub const MAGIC: [u8; 4] = *b"STNL";
pub const PROTO_VERSION: u8 = 1;
pub const DEFAULT_PORT: u16 = 6200;
const MAX_FRAME: usize = 256 * 1024;

/// First bytes a player writes on a data stream: "open a TCP connection to
/// this port on the host side".
pub const STREAM_TCP: u8 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    Hello {
        version: u8,
        code: String,
        name: String,
    },
    Welcome {
        host_name: String,
    },
    Reject {
        reason: String,
    },
    /// Every Warcraft III game currently open on the host, as raw GAMEINFO.
    Wc3Games(Vec<Vec<u8>>),
    Players(Vec<String>),
    /// Extra TCP ports the host shares (for games you join by IP).
    TcpPorts(Vec<u16>),
}

impl Msg {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = Vec::new();
        match self {
            Msg::Hello {
                version,
                code,
                name,
            } => {
                w.push(1);
                w.extend_from_slice(&MAGIC);
                w.push(*version);
                put_str(&mut w, code);
                put_str(&mut w, name);
            }
            Msg::Welcome { host_name } => {
                w.push(2);
                put_str(&mut w, host_name);
            }
            Msg::Reject { reason } => {
                w.push(3);
                put_str(&mut w, reason);
            }
            Msg::Wc3Games(games) => {
                w.push(4);
                w.extend_from_slice(&(games.len() as u16).to_be_bytes());
                for g in games {
                    put_bytes(&mut w, g);
                }
            }
            Msg::Players(names) => {
                w.push(5);
                w.extend_from_slice(&(names.len() as u16).to_be_bytes());
                for n in names {
                    put_str(&mut w, n);
                }
            }
            Msg::TcpPorts(ports) => {
                w.push(6);
                w.extend_from_slice(&(ports.len() as u16).to_be_bytes());
                for p in ports {
                    w.extend_from_slice(&p.to_be_bytes());
                }
            }
        }
        w
    }

    pub fn decode(buf: &[u8]) -> Result<Msg> {
        let mut r = Reader { buf, pos: 0 };
        let msg = match r.u8()? {
            1 => {
                if r.take(4)? != MAGIC {
                    bail!("not a secret-tunnel client");
                }
                Msg::Hello {
                    version: r.u8()?,
                    code: r.str()?,
                    name: r.str()?,
                }
            }
            2 => Msg::Welcome {
                host_name: r.str()?,
            },
            3 => Msg::Reject { reason: r.str()? },
            4 => {
                let n = r.u16()?;
                Msg::Wc3Games(
                    (0..n)
                        .map(|_| r.bytes().map(<[u8]>::to_vec))
                        .collect::<Result<_>>()?,
                )
            }
            5 => {
                let n = r.u16()?;
                Msg::Players((0..n).map(|_| r.str()).collect::<Result<_>>()?)
            }
            6 => {
                let n = r.u16()?;
                Msg::TcpPorts((0..n).map(|_| r.u16()).collect::<Result<_>>()?)
            }
            t => bail!("unknown message type {t}"),
        };
        Ok(msg)
    }
}

fn put_str(w: &mut Vec<u8>, s: &str) {
    put_bytes(w, s.as_bytes());
}

fn put_bytes(w: &mut Vec<u8>, b: &[u8]) {
    let len = b.len().min(u16::MAX as usize);
    w.extend_from_slice(&(len as u16).to_be_bytes());
    w.extend_from_slice(&b[..len]);
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|&e| e <= self.buf.len())
            .context("message too short")?;
        let s = &self.buf[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        let b = self.take(2)?;
        Ok(u16::from_be_bytes([b[0], b[1]]))
    }
    fn bytes(&mut self) -> Result<&'a [u8]> {
        let n = self.u16()? as usize;
        self.take(n)
    }
    fn str(&mut self) -> Result<String> {
        Ok(String::from_utf8_lossy(self.bytes()?).into_owned())
    }
}

pub async fn write_msg<W: AsyncWrite + Unpin>(w: &mut W, msg: &Msg) -> Result<()> {
    let body = msg.encode();
    w.write_all(&(body.len() as u32).to_be_bytes()).await?;
    w.write_all(&body).await?;
    Ok(())
}

pub async fn read_msg<R: AsyncRead + Unpin>(r: &mut R) -> Result<Msg> {
    let len = r.read_u32().await? as usize;
    if len > MAX_FRAME {
        bail!("message too large ({len} bytes)");
    }
    let mut body = vec![0; len];
    r.read_exact(&mut body).await?;
    Msg::decode(&body)
}

/// Normalise a room code so "k7px-9q" and "K7PX9Q" match.
pub fn normalise_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

/// A short random room code without look-alike characters.
pub fn new_room_code() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    (0..6)
        .map(|_| ALPHABET[rand::random_range(..ALPHABET.len())] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let msgs = [
            Msg::Hello {
                version: 1,
                code: "ABC123".into(),
                name: "Bob".into(),
            },
            Msg::Welcome {
                host_name: "Tristan".into(),
            },
            Msg::Reject {
                reason: "wrong code".into(),
            },
            Msg::Wc3Games(vec![vec![1, 2, 3], vec![]]),
            Msg::Players(vec!["a".into(), "b".into()]),
            Msg::TcpPorts(vec![4000, 27015]),
        ];
        for m in msgs {
            assert_eq!(Msg::decode(&m.encode()).unwrap(), m);
        }
    }

    #[test]
    fn rejects_garbage() {
        assert!(Msg::decode(&[]).is_err());
        assert!(Msg::decode(&[1, b'X', b'X', b'X', b'X']).is_err());
        assert!(Msg::decode(&[4, 0, 5]).is_err());
    }

    #[test]
    fn codes() {
        assert_eq!(normalise_code(" k7px-9q "), "K7PX9Q");
        let c = new_room_code();
        assert_eq!(c.len(), 6);
        assert_eq!(normalise_code(&c), c);
    }
}
