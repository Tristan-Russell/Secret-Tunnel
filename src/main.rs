//! Secret Tunnel: play LAN-only games like classic Warcraft III with friends
//! over the internet. One person hosts a room, friends join it, and the
//! host's LAN games appear in everyone's Local Area Network list.

// On Windows, open as a window app with no console behind it. The terminal
// commands attach to the console they were started from (see `main`).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod client;
mod host;
mod net;
mod proto;
mod report;
mod sprites;
mod ui;
mod upnp;
mod wc3;

use std::net::IpAddr;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    version,
    about = "Secret Tunnel: play LAN games like classic Warcraft III with friends over the internet.\nRun with no command to open the window."
)]
struct Cli {
    /// Show more detail about connections.
    #[arg(short, long, global = true)]
    verbose: bool,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Open a room on the computer that hosts the game.
    Host {
        /// UDP port friends connect to. Forward this one on your router.
        #[arg(short, long, default_value_t = proto::DEFAULT_PORT)]
        port: u16,
        /// Room code friends need to join. A random one is made if left out.
        #[arg(short, long)]
        code: Option<String>,
        /// Your name, shown to the others in the room.
        #[arg(short, long)]
        name: Option<String>,
        /// Computer the game runs on, if not this one.
        #[arg(long, default_value = "127.0.0.1")]
        game_host: IpAddr,
        /// Share an extra TCP port too, for games you join by IP address
        /// (for example --tcp 4000 for Diablo II). Can be repeated.
        #[arg(long = "tcp")]
        tcp_ports: Vec<u16>,
        /// Don't look for Warcraft III games.
        #[arg(long)]
        no_wc3: bool,
        /// Warcraft III's LAN port on the host.
        #[arg(long, default_value_t = 6112)]
        wc3_port: u16,
        /// Only look for this Warcraft III patch version (26 for 1.26).
        #[arg(long)]
        wc3_version: Option<u32>,
        /// Don't ask the router to open the port automatically.
        #[arg(long)]
        no_upnp: bool,
    },
    /// Join a friend's room.
    Join {
        /// The invite the host sent, like 203.0.113.7:6200/K7PX9Q
        invite: String,
        /// Room code, if it isn't part of the invite.
        #[arg(short, long)]
        code: Option<String>,
        /// Your name, shown to the others in the room.
        #[arg(short, long)]
        name: Option<String>,
        /// Warcraft III's LAN port on this computer.
        #[arg(long, default_value_t = 6112)]
        wc3_port: u16,
    },
}

pub fn default_name() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "player".to_string())
}

fn main() {
    #[cfg(windows)]
    if std::env::args().len() > 1 {
        // Started from a terminal with a command: print there.
        unsafe {
            windows_sys::Win32::System::Console::AttachConsole(
                windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS,
            );
        }
    }

    let cli = Cli::parse();
    let Some(command) = cli.command else {
        if let Err(e) = ui::run() {
            eprintln!("Couldn't open the window: {e}");
            std::process::exit(1);
        }
        return;
    };

    tracing_subscriber::fmt()
        .with_target(false)
        .with_ansi(!cfg!(windows))
        .without_time()
        .with_max_level(if cli.verbose {
            tracing::Level::DEBUG
        } else {
            tracing::Level::INFO
        })
        .init();

    let rt = tokio::runtime::Runtime::new().expect("start runtime");
    let result = rt.block_on(async {
        let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
        tokio::spawn(async move {
            let _ = tokio::signal::ctrl_c().await;
            let _ = stop_tx.send(true);
        });
        run(command, report::Report::terminal(), stop_rx).await
    });
    if let Err(e) = result {
        eprintln!("\nError: {e:#}");
        std::process::exit(1);
    }
}

pub fn host_opts(code: Option<String>, name: Option<String>) -> host::HostOpts {
    host::HostOpts {
        port: proto::DEFAULT_PORT,
        code: code
            .map(|c| proto::normalise_code(&c))
            .filter(|c| !c.is_empty())
            .unwrap_or_else(proto::new_room_code),
        name: name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(default_name),
        game_host: [127, 0, 0, 1].into(),
        wc3: true,
        wc3_port: 6112,
        wc3_version: None,
        tcp_ports: vec![],
        upnp: true,
    }
}

async fn run(
    cmd: Command,
    report: report::Report,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    match cmd {
        Command::Host {
            port,
            code,
            name,
            game_host,
            tcp_ports,
            no_wc3,
            wc3_port,
            wc3_version,
            no_upnp,
        } => {
            let opts = host::HostOpts {
                port,
                game_host,
                wc3: !no_wc3,
                wc3_port,
                wc3_version,
                tcp_ports,
                upnp: !no_upnp,
                ..host_opts(code, name)
            };
            host::run(opts, report, stop).await
        }
        Command::Join {
            invite,
            code,
            name,
            wc3_port,
        } => {
            let (server, invite_code) = client::parse_invite(&invite);
            let code = code.or(invite_code).unwrap_or_default();
            let opts = client::JoinOpts {
                server,
                code,
                name: name.unwrap_or_else(default_name),
                wc3_port,
            };
            client::run(opts, report, stop).await
        }
    }
}
