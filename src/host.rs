//! Host mode: runs on the computer that hosts the game.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::{Mutex, watch};

use crate::auth;
use crate::net;
use crate::proto::{self, Msg, PROTO_VERSION, STREAM_TCP};
use crate::report::{GameView, Phase, PlayerView, Report};
use crate::upnp;
use crate::wc3::{self, GameInfo};

pub struct HostOpts {
    pub port: u16,
    pub code: String,
    pub name: String,
    /// Where the game itself runs, normally this computer.
    pub game_host: IpAddr,
    pub wc3: bool,
    pub wc3_port: u16,
    pub wc3_version: Option<u32>,
    pub tcp_ports: Vec<u16>,
    pub upnp: bool,
}

struct Room {
    opts: HostOpts,
    report: Report,
    games: watch::Sender<Vec<GameInfo>>,
    players: watch::Sender<Vec<(String, u16)>>,
    roster: Mutex<BTreeMap<u64, (String, quinn::Connection)>>,
    /// Wrong room codes per address, to slow down guessing.
    misses: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

/// After this many wrong codes from one address, it waits out the cool-down.
const MAX_MISSES: u32 = 5;
const MISS_COOLDOWN: Duration = Duration::from_secs(10 * 60);

impl Room {
    fn port_allowed(&self, port: u16) -> bool {
        self.opts.tcp_ports.contains(&port) || self.games.borrow().iter().any(|g| g.port() == port)
    }

    /// Share who is in the room and each player's ping to the host.
    async fn publish_players(&self) {
        let mut list = vec![(format!("{} (host)", self.opts.name), u16::MAX)];
        for (name, conn) in self.roster.lock().await.values() {
            list.push((name.clone(), conn.rtt().as_millis().min(u16::MAX as u128 - 1) as u16));
        }
        self.report.update(|v| v.players = list.iter().map(|(n, p)| PlayerView::new(n, *p)).collect());
        self.players.send_if_modified(|old| {
            let changed = *old != list;
            *old = list;
            changed
        });
    }

    /// True if this address has guessed wrong too often lately.
    async fn cooling_down(&self, ip: IpAddr) -> bool {
        let mut misses = self.misses.lock().await;
        misses.retain(|_, (_, at)| at.elapsed() < MISS_COOLDOWN);
        misses.get(&ip).is_some_and(|(n, _)| *n >= MAX_MISSES)
    }

    async fn missed(&self, ip: IpAddr) {
        let mut misses = self.misses.lock().await;
        let entry = misses.entry(ip).or_insert((0, Instant::now()));
        entry.0 += 1;
        entry.1 = Instant::now();
    }
}

pub async fn run(opts: HostOpts, report: Report, mut stop: watch::Receiver<bool>) -> Result<()> {
    report.phase(Phase::Opening);
    report.update(|v| {
        v.code = opts.code.clone();
        v.port = opts.port;
        v.host_name = opts.name.clone();
        v.players = vec![PlayerView::new(&format!("{} (host)", opts.name), u16::MAX)];
        v.tcp_ports = opts.tcp_ports.iter().map(|&p| (p, p)).collect();
    });
    let endpoint = net::server_endpoint(opts.port)
        .with_context(|| format!("couldn't listen on UDP port {} (is another copy running?)", opts.port))?;

    let lan_ip = net::local_ip();
    let mapping = match (opts.upnp, lan_ip) {
        (true, Some(ip)) => upnp::open_port(ip, opts.port).await,
        _ => None,
    };

    let mut public_ip = mapping.as_ref().and_then(|m| m.external_ip);
    if public_ip.is_none() {
        public_ip = net::public_ip().await;
    }
    let invite = |ip: IpAddr| format!("{}/{}", fmt_addr(ip, opts.port), opts.code);
    report.update(|v| {
        v.invite = public_ip.map(invite);
        v.lan_invite = lan_ip.map(invite);
        v.router_opened = mapping.is_some();
        v.phase = Phase::Open;
    });
    if !report.is_window() {
        print_invites(&opts, lan_ip, public_ip, mapping.is_some());
    }
    if mapping.is_some() {
        report.good(format!("Your router opened port {} by itself.", opts.port));
    } else {
        report.warn(format!("Router kept port {} shut. Forward it or use Tailscale.", opts.port));
    }
    report.good(format!("The room is open. Room code: {}", opts.code));

    let room = Arc::new(Room {
        games: watch::channel(Vec::new()).0,
        players: watch::channel(vec![(format!("{} (host)", opts.name), u16::MAX)]).0,
        roster: Mutex::new(BTreeMap::new()),
        misses: Mutex::new(HashMap::new()),
        report: report.clone(),
        opts,
    });

    {
        // Refresh pings every couple of seconds.
        let room = room.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(2));
            loop {
                tick.tick().await;
                room.publish_players().await;
            }
        });
    }

    if room.opts.wc3 {
        let room = room.clone();
        tokio::spawn(async move {
            let report = room.report.clone();
            if let Err(e) = discover_wc3(room).await {
                report.bad(format!("Warcraft III game search stopped: {e:#}"));
            }
        });
    }

    let accept = async {
        let mut next_id = 0u64;
        while let Some(incoming) = endpoint.accept().await {
            next_id += 1;
            let room = room.clone();
            let id = next_id;
            tokio::spawn(async move {
                let from = incoming.remote_address();
                match incoming.await {
                    Ok(conn) => {
                        if let Err(e) = serve_player(room, conn, id).await {
                            tracing::debug!("{from}: {e:#}");
                        }
                    }
                    Err(e) => tracing::debug!("{from}: handshake failed: {e}"),
                }
            });
        }
    };

    tokio::select! {
        _ = accept => {}
        _ = stop.wait_for(|s| *s) => report.info("Closing the room."),
    }
    endpoint.close(0u32.into(), b"host closed the room");
    if let Some(m) = mapping {
        m.close().await;
    }
    report.phase(Phase::Closed);
    Ok(())
}

fn print_invites(opts: &HostOpts, lan_ip: Option<IpAddr>, public_ip: Option<IpAddr>, _router_opened: bool) {
    let port = opts.port;
    let code = &opts.code;
    println!();
    println!("  Room is open. Room code: {code}");
    println!();
    match public_ip {
        Some(ip) => println!("  Send friends this invite:   {}/{code}", fmt_addr(ip, port)),
        None => println!("  Send friends this invite:   <your public IP>:{port}/{code}"),
    }
    if let Some(ip) = lan_ip {
        println!("  Friends on your own Wi-Fi:  {}/{code}", fmt_addr(ip, port));
    }
    println!("  On Tailscale or ZeroTier:   <your Tailscale/ZeroTier IP>:{port}/{code}");
    println!();
    println!("  Now host a LAN game in Warcraft III as usual. Leave this window open.");
    println!();
}

fn fmt_addr(ip: IpAddr, port: u16) -> String {
    SocketAddr::new(ip, port).to_string()
}

/// Tell a player why they can't join, after a short pause that slows
/// down guessing.
async fn turn_away(mut send: quinn::SendStream, reason: String) -> Result<()> {
    tokio::time::sleep(Duration::from_secs(1)).await;
    proto::write_msg(&mut send, &Msg::Reject { reason }).await?;
    let _ = send.finish();
    tokio::time::sleep(Duration::from_millis(500)).await;
    Ok(())
}

async fn serve_player(room: Arc<Room>, conn: quinn::Connection, id: u64) -> Result<()> {
    let (mut ctl_send, mut ctl_recv) =
        tokio::time::timeout(Duration::from_secs(10), conn.accept_bi()).await.context("player didn't say hello")??;
    let hello = tokio::time::timeout(Duration::from_secs(10), proto::read_msg(&mut ctl_recv))
        .await
        .context("player didn't say hello")??;
    let Msg::Hello { version, name, pake } = hello else { bail!("expected hello") };
    let name: String = name.chars().filter(|c| !c.is_control()).take(24).collect();
    let name = if name.trim().is_empty() { format!("player{id}") } else { name };
    let ip = conn.remote_address().ip();

    if version != PROTO_VERSION {
        room.report.warn(format!("Turned away a player running a different Secret Tunnel release ({version})."));
        return turn_away(ctl_send, format!(
            "version mismatch: the host runs Secret Tunnel protocol {PROTO_VERSION}, you run {version}. Use the same release."
        ))
        .await;
    }
    if room.cooling_down(ip).await {
        room.report.warn(format!("Turned away {name}: too many wrong room codes from their address."));
        return turn_away(ctl_send, "too many wrong room codes. Wait a few minutes, then check the invite".to_string())
            .await;
    }

    // Room code check: both sides prove they know the code without sending it.
    let (hs, ours) = auth::start(&room.opts.code);
    let binding = auth::binding(&conn)?;
    let key = auth::finish(hs, &pake)?;
    proto::write_msg(&mut ctl_send, &Msg::Pake { pake: ours, confirm: auth::prove(&key, auth::HOST, &binding) })
        .await?;
    let proof = tokio::time::timeout(Duration::from_secs(10), proto::read_msg(&mut ctl_recv)).await;
    let ok = matches!(&proof, Ok(Ok(Msg::Confirm { confirm })) if auth::check(&key, auth::FRIEND, &binding, confirm));
    if !ok {
        room.missed(ip).await;
        room.report.warn(format!("Turned away {name}: wrong room code."));
        return turn_away(ctl_send, "wrong room code".to_string()).await;
    }
    room.misses.lock().await.remove(&ip);

    proto::write_msg(&mut ctl_send, &Msg::Welcome { host_name: room.opts.name.clone() }).await?;
    proto::write_msg(&mut ctl_send, &Msg::TcpPorts(room.opts.tcp_ports.clone())).await?;

    room.roster.lock().await.insert(id, (name.clone(), conn.clone()));
    room.publish_players().await;
    room.report.good(format!("{name} joined the party!"));

    // Game traffic: each stream is one TCP connection from the player's game.
    let streams = {
        let room = room.clone();
        let conn = conn.clone();
        async move {
            while let Ok((send, mut recv)) = conn.accept_bi().await {
                let room = room.clone();
                tokio::spawn(async move {
                    let mut head = [0u8; 3];
                    if recv.read_exact(&mut head).await.is_err() || head[0] != STREAM_TCP {
                        return;
                    }
                    let port = u16::from_be_bytes([head[1], head[2]]);
                    if !room.port_allowed(port) {
                        room.report.warn(format!("Refused a connection to port {port}, which isn't shared."));
                        return;
                    }
                    match TcpStream::connect((room.opts.game_host, port)).await {
                        Ok(tcp) => net::pump(tcp, send, recv).await,
                        Err(e) => room.report.warn(format!("Couldn't reach the game on port {port}: {e}")),
                    }
                });
            }
        }
    };

    // Keep the player's game list and room roster up to date.
    let updates = async {
        let mut games_rx = room.games.subscribe();
        let mut players_rx = room.players.subscribe();
        players_rx.mark_changed(); // send the current roster straight away
        let mut tick = tokio::time::interval(Duration::from_secs(2));
        loop {
            tokio::select! {
                _ = tick.tick() => {}
                r = games_rx.changed() => r?,
                r = players_rx.changed() => {
                    r?;
                    let names = players_rx.borrow_and_update().clone();
                    proto::write_msg(&mut ctl_send, &Msg::Players(names)).await?;
                    continue;
                }
            }
            let games: Vec<Vec<u8>> = games_rx.borrow_and_update().iter().map(|g| g.raw().to_vec()).collect();
            proto::write_msg(&mut ctl_send, &Msg::Wc3Games(games)).await?;
        }
        #[allow(unreachable_code)]
        anyhow::Ok(())
    };

    tokio::select! {
        _ = streams => {}
        r = updates => { let _ = r; }
        _ = conn.closed() => {}
    }

    room.roster.lock().await.remove(&id);
    room.publish_players().await;
    room.report.info(format!("{name} left the party."));
    Ok(())
}

/// Ask the local Warcraft III for its open LAN games every two seconds.
async fn discover_wc3(room: Arc<Room>) -> Result<()> {
    let opts = &room.opts;
    let target = SocketAddr::new(opts.game_host, opts.wc3_port);
    let sock = UdpSocket::bind(SocketAddr::new(
        if target.is_ipv4() { [0, 0, 0, 0].into() } else { Ipv6Addr::UNSPECIFIED.into() },
        0,
    ))
    .await?;

    // Without a pinned version, ask for every patch; the game ignores
    // searches for other versions, so only the right one answers.
    let versions: Vec<u32> = match opts.wc3_version {
        Some(v) => vec![v],
        None => (1..=32).collect(),
    };
    let searches: Vec<Vec<u8>> = [wc3::PRODUCT_TFT, wc3::PRODUCT_ROC]
        .into_iter()
        .flat_map(|p| versions.iter().map(move |&v| wc3::search_game(p, v)))
        .collect();

    let mut seen: BTreeMap<u32, (GameInfo, Instant)> = BTreeMap::new();
    let mut tick = tokio::time::interval(Duration::from_secs(2));
    let mut buf = [0u8; 2048];
    let mut warned = false;
    loop {
        tokio::select! {
            _ = tick.tick() => {
                for s in &searches {
                    if let Err(e) = sock.send_to(s, target).await
                        && !warned
                    {
                        tracing::debug!("search send failed: {e}");
                        warned = true;
                    }
                }
            }
            r = sock.recv_from(&mut buf) => {
                let (n, from) = match r {
                    Ok(x) => x,
                    // Windows reports "port unreachable" here while the game isn't running.
                    Err(_) => continue,
                };
                if from.ip() != target.ip() {
                    continue;
                }
                let Some(game) = GameInfo::parse(&buf[..n]) else { continue };
                let hc = game.host_counter();
                if !seen.contains_key(&hc) {
                    room.report.good(format!("Found your game \"{}\" (patch {}).", game.name(), game.version()));
                }
                seen.insert(hc, (game, Instant::now()));
            }
        }

        // Games that stop answering (started or closed) drop off after 7 seconds.
        let before: HashSet<u32> = seen.keys().copied().collect();
        seen.retain(|_, (g, t)| {
            let keep = t.elapsed() < Duration::from_secs(7);
            if !keep {
                room.report.info(format!("\"{}\" left the lobby (started or closed).", g.name()));
            }
            keep
        });
        let list: Vec<GameInfo> = seen.values().map(|(g, _)| g.clone()).collect();
        let changed = before.len() != seen.len() || *room.games.borrow() != list;
        if changed {
            room.report.update(|v| {
                v.games =
                    list.iter().map(|g| GameView { name: g.name(), product: g.product_name().to_string() }).collect();
            });
            room.games.send_replace(list);
        }
    }
}
