//! Join mode: runs on each friend's computer.

use std::collections::{BTreeMap, HashMap};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, UdpSocket};

use crate::net;
use crate::proto::{self, DEFAULT_PORT, Msg, PROTO_VERSION, STREAM_TCP};
use crate::wc3::{self, GameInfo};

pub struct JoinOpts {
    /// "host:port"; the port defaults to 6200.
    pub server: String,
    pub code: String,
    pub name: String,
    /// Where Warcraft III listens for LAN games on this computer.
    pub wc3_port: u16,
}

/// Split an invite like "203.0.113.7:6200/K7PX9Q" into address and code.
pub fn parse_invite(invite: &str) -> (String, Option<String>) {
    let invite = invite.trim();
    let invite = invite.strip_prefix("lan://").unwrap_or(invite);
    match invite.rsplit_once('/') {
        Some((addr, code)) if !code.is_empty() => (
            addr.trim_end_matches('/').to_string(),
            Some(code.to_string()),
        ),
        _ => (invite.trim_end_matches('/').to_string(), None),
    }
}

/// Add the default port when the address has none.
pub fn with_default_port(addr: &str) -> String {
    if addr.parse::<SocketAddr>().is_ok() {
        return addr.to_string();
    }
    if let Ok(ip) = addr.trim_matches(['[', ']']).parse::<std::net::IpAddr>() {
        return SocketAddr::new(ip, DEFAULT_PORT).to_string();
    }
    match addr.rsplit_once(':') {
        Some((_, p)) if p.parse::<u16>().is_ok() => addr.to_string(),
        _ => format!("{addr}:{DEFAULT_PORT}"),
    }
}

/// Stay in the room, reconnecting if the connection drops.
pub async fn run(opts: JoinOpts) -> Result<()> {
    let server = with_default_port(&opts.server);
    let mut first = true;
    loop {
        let session = session(&opts, &server, first);
        let result = tokio::select! {
            r = session => r,
            _ = tokio::signal::ctrl_c() => return Ok(()),
        };
        match result {
            Err(e) if e.downcast_ref::<Fatal>().is_some() => return Err(e),
            Err(e) => tracing::warn!("{e:#}. Trying again in 3 seconds."),
            Ok(()) => tracing::warn!("The host closed the room. Trying again in 3 seconds."),
        }
        first = false;
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(3)) => {}
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}

/// An error that retrying won't fix, like a wrong room code.
#[derive(Debug)]
struct Fatal(String);
impl std::fmt::Display for Fatal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Fatal {}

async fn session(opts: &JoinOpts, server: &str, first: bool) -> Result<()> {
    let addr = tokio::net::lookup_host(server)
        .await
        .with_context(|| format!("couldn't find {server}"))?
        .next()
        .with_context(|| format!("couldn't find {server}"))?;
    let bind: SocketAddr = if addr.is_ipv4() {
        (Ipv4Addr::UNSPECIFIED, 0).into()
    } else {
        (Ipv6Addr::UNSPECIFIED, 0).into()
    };
    let mut endpoint = quinn::Endpoint::client(bind)?;
    endpoint.set_default_client_config(net::client_config()?);

    if first {
        tracing::info!("Connecting to {addr}...");
    }
    let conn = tokio::time::timeout(
        Duration::from_secs(10),
        endpoint.connect(addr, "lan-tunnel")?,
    )
    .await
    .map_err(|_| {
        anyhow::anyhow!("no answer from {addr}. Is the host's window open and the port forwarded?")
    })??;

    let (mut ctl_send, mut ctl_recv) = conn.open_bi().await?;
    let hello = Msg::Hello {
        version: PROTO_VERSION,
        code: opts.code.clone(),
        name: opts.name.clone(),
    };
    proto::write_msg(&mut ctl_send, &hello).await?;
    match proto::read_msg(&mut ctl_recv).await? {
        Msg::Welcome { host_name } => tracing::info!("Joined {host_name}'s room."),
        Msg::Reject { reason } => {
            return Err(Fatal(format!("The host turned us away: {reason}")).into());
        }
        other => bail!("unexpected reply from host: {other:?}"),
    }

    let lobby = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
    let wc3_addr = SocketAddr::from((Ipv4Addr::LOCALHOST, opts.wc3_port));
    let mut ports = Tunnels::new(conn.clone());
    let mut games: BTreeMap<u32, GameInfo> = BTreeMap::new();
    let mut tick = tokio::time::interval(Duration::from_secs(2));

    let result: Result<()> = async {
        loop {
            tokio::select! {
                msg = proto::read_msg(&mut ctl_recv) => match msg? {
                    Msg::Wc3Games(list) => {
                        let mut fresh = BTreeMap::new();
                        for raw in list {
                            let Some(g) = GameInfo::parse(&raw) else { continue };
                            ports.open(g.port(), 6113).await?;
                            if !games.contains_key(&g.host_counter()) {
                                tracing::info!(
                                    "Game \"{}\" is open. It now shows in Warcraft III's Local Area Network list.",
                                    g.name()
                                );
                            }
                            fresh.insert(g.host_counter(), g);
                        }
                        for (hc, g) in &games {
                            if !fresh.contains_key(hc) {
                                tracing::info!("Game \"{}\" left the lobby list (started or closed).", g.name());
                                let _ = lobby.send_to(&wc3::decreate_game(*hc), wc3_addr).await;
                            }
                        }
                        let changed = fresh.keys().ne(games.keys());
                        games = fresh;
                        if changed {
                            announce(&lobby, wc3_addr, &games, &ports).await;
                        }
                    }
                    Msg::Players(names) => tracing::info!("In the room: {}", names.join(", ")),
                    Msg::TcpPorts(list) => {
                        for p in list {
                            let local = ports.open(p, p).await?;
                            tracing::info!("Host's TCP port {p} is reachable here at 127.0.0.1:{local}.");
                        }
                    }
                    other => tracing::debug!("ignoring {other:?}"),
                },
                _ = tick.tick() => announce(&lobby, wc3_addr, &games, &ports).await,
                e = conn.closed() => bail!("lost the connection to the host ({e})"),
            }
        }
    }
    .await;

    // Take this host's games out of the local list before leaving.
    for hc in games.keys() {
        let _ = lobby.send_to(&wc3::decreate_game(*hc), wc3_addr).await;
    }
    ports.close();
    let _ = ctl_send.shutdown().await;
    result
}

/// Show each game in the local Warcraft III's LAN list, pointing it at our
/// local tunnel port instead of the host's.
async fn announce(
    lobby: &UdpSocket,
    wc3: SocketAddr,
    games: &BTreeMap<u32, GameInfo>,
    ports: &Tunnels,
) {
    for g in games.values() {
        if let Some(local) = ports.local_port(g.port()) {
            let _ = lobby.send_to(&g.with_port(local), wc3).await;
        }
    }
}

/// Local TCP ports that each lead to one port on the host.
struct Tunnels {
    conn: quinn::Connection,
    map: HashMap<u16, (u16, tokio::task::JoinHandle<()>)>,
}

impl Tunnels {
    fn new(conn: quinn::Connection) -> Self {
        Tunnels {
            conn,
            map: HashMap::new(),
        }
    }

    fn local_port(&self, remote: u16) -> Option<u16> {
        self.map.get(&remote).map(|(p, _)| *p)
    }

    /// Make sure a local port leads to `remote` on the host. Tries
    /// `preferred` and the next few ports, then any free port.
    async fn open(&mut self, remote: u16, preferred: u16) -> Result<u16> {
        if let Some(p) = self.local_port(remote) {
            return Ok(p);
        }
        let mut listener = None;
        for p in (0..20).filter_map(|i| preferred.checked_add(i)).chain([0]) {
            if self.map.values().any(|(used, _)| *used == p && p != 0) {
                continue;
            }
            if let Ok(l) = TcpListener::bind((Ipv4Addr::LOCALHOST, p)).await {
                listener = Some(l);
                break;
            }
        }
        let listener = listener.context("couldn't open a local port")?;
        let local = listener.local_addr()?.port();
        let conn = self.conn.clone();
        let task = tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let conn = conn.clone();
                tokio::spawn(async move {
                    let Ok((mut send, recv)) = conn.open_bi().await else {
                        return;
                    };
                    let mut head = [STREAM_TCP, 0, 0];
                    head[1..].copy_from_slice(&remote.to_be_bytes());
                    if send.write_all(&head).await.is_err() {
                        return;
                    }
                    net::pump(tcp, send, recv).await;
                });
            }
        });
        self.map.insert(remote, (local, task));
        Ok(local)
    }

    fn close(&mut self) {
        for (_, (_, task)) in self.map.drain() {
            task.abort();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invites() {
        assert_eq!(
            parse_invite("203.0.113.7:6200/K7PX9Q"),
            ("203.0.113.7:6200".into(), Some("K7PX9Q".into()))
        );
        assert_eq!(
            parse_invite(" lan://host.example:7000/abc "),
            ("host.example:7000".into(), Some("abc".into()))
        );
        assert_eq!(parse_invite("203.0.113.7"), ("203.0.113.7".into(), None));
        assert_eq!(
            parse_invite("203.0.113.7:6200/"),
            ("203.0.113.7:6200".into(), None)
        );
    }

    #[test]
    fn default_port() {
        assert_eq!(with_default_port("203.0.113.7"), "203.0.113.7:6200");
        assert_eq!(with_default_port("203.0.113.7:7000"), "203.0.113.7:7000");
        assert_eq!(
            with_default_port("box.tailnet.ts.net"),
            "box.tailnet.ts.net:6200"
        );
        assert_eq!(
            with_default_port("[2001:db8::1]:6201"),
            "[2001:db8::1]:6201"
        );
        assert_eq!(with_default_port("2001:db8::1"), "[2001:db8::1]:6200");
    }
}
