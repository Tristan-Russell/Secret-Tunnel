//! lan-tunnel: play LAN-only games like classic Warcraft III with friends
//! over the internet. One person hosts a room, friends join it, and the
//! host's LAN games appear in everyone's Local Area Network list.

mod client;
mod host;
mod net;
mod proto;
mod upnp;
mod wc3;

use std::io::{BufRead, Write};
use std::net::IpAddr;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    version,
    about = "Play LAN games like classic Warcraft III with friends over the internet."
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

fn default_name() -> String {
    std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "player".to_string())
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let interactive = cli.command.is_none();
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

    let result = match cli.command {
        Some(cmd) => run(cmd).await,
        None => match ask_what_to_do() {
            Ok(Some(cmd)) => run(cmd).await,
            Ok(None) => Ok(()),
            Err(e) => Err(e),
        },
    };

    if let Err(e) = &result {
        eprintln!("\nError: {e:#}");
    }
    // Started by double-clicking: keep the window open so the message can be read.
    if interactive {
        prompt("\nPress Enter to close.");
    }
    if result.is_err() {
        std::process::exit(1);
    }
}

async fn run(cmd: Command) -> Result<()> {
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
            let code = code
                .map(|c| proto::normalise_code(&c))
                .filter(|c| !c.is_empty())
                .unwrap_or_else(proto::new_room_code);
            host::run(host::HostOpts {
                port,
                code,
                name: name.unwrap_or_else(default_name),
                game_host,
                wc3: !no_wc3,
                wc3_port,
                wc3_version,
                tcp_ports,
                upnp: !no_upnp,
            })
            .await
        }
        Command::Join {
            invite,
            code,
            name,
            wc3_port,
        } => {
            let (server, invite_code) = client::parse_invite(&invite);
            let code = code.or(invite_code).unwrap_or_default();
            client::run(client::JoinOpts {
                server,
                code,
                name: name.unwrap_or_else(default_name),
                wc3_port,
            })
            .await
        }
    }
}

fn prompt(question: &str) -> String {
    print!("{question} ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    line.trim().to_string()
}

/// Menu shown when the program is opened without arguments.
fn ask_what_to_do() -> Result<Option<Command>> {
    println!(
        "lan-tunnel {}: play LAN games with friends over the internet\n",
        env!("CARGO_PKG_VERSION")
    );
    println!("  1) Host a room (you host the game)");
    println!("  2) Join a friend's room");
    println!();
    loop {
        match prompt("Choose 1 or 2:").as_str() {
            "1" => {
                return Ok(Some(Command::Host {
                    port: proto::DEFAULT_PORT,
                    code: None,
                    name: None,
                    game_host: [127, 0, 0, 1].into(),
                    tcp_ports: vec![],
                    no_wc3: false,
                    wc3_port: 6112,
                    wc3_version: None,
                    no_upnp: false,
                }));
            }
            "2" => {
                let invite =
                    prompt("Paste the invite from the host (like 203.0.113.7:6200/K7PX9Q):");
                if invite.is_empty() {
                    return Ok(None);
                }
                let code = if client::parse_invite(&invite).1.is_none() {
                    Some(prompt("Room code:"))
                } else {
                    None
                };
                let name = prompt(&format!("Your name [{}]:", default_name()));
                return Ok(Some(Command::Join {
                    invite,
                    code,
                    name: (!name.is_empty()).then_some(name),
                    wc3_port: 6112,
                }));
            }
            "" => return Ok(None),
            _ => continue,
        }
    }
}
