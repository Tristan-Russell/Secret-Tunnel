# Secret Tunnel

[![build](https://github.com/Tristan-Russell/Secret-Tunnel/actions/workflows/build.yml/badge.svg)](https://github.com/Tristan-Russell/Secret-Tunnel/actions/workflows/build.yml)

Play LAN-only games, like classic Warcraft III from the CD, with friends over
the internet. One person opens a room, friends join it, and the host's game
shows up in everyone's **Local Area Network** list as if you were all on the
same network.

- A cosy pixel-art dungeon window: flickering torches, a little party of
  heroes, treasure chests for open games, and a live tunnel you can watch.
- One `.exe`, no drivers, no admin rights, no account.
- Encrypted connection (QUIC, TLS 1.3) and a room code to keep strangers out.
  The code is checked without ever being sent, and the host has to prove
  it's real too.
- Shows each player's ping.
- Tries to open the router port by itself (UPnP), and reconnects if the
  connection drops.

| Choose your path | Hosting a room |
|---|---|
| ![Home screen](docs/home.png) | ![Host screen](docs/host.png) |
| **Entering a friend's invite** | **In a friend's room** |
| ![Join screen](docs/join.png) | ![Friend screen](docs/friend.png) |

## Quick start

Everyone needs `secret-tunnel.exe` (see [Getting the exe](#getting-the-exe)).
Double-click it to open the window.

### The host

1. Type your hero name and click **Host a room**.
2. Click **Copy invite** and send it to your friends. It looks like
   `203.0.113.7:6200/K7PX9Q`.
3. In Warcraft III, go to **Local Area Network** and create a game as usual.
   It shows up under **Loot** when Secret Tunnel finds it. Leave the window
   open while you play.

If the quest log says your router kept the port shut, either forward **UDP
port 6200** on your router to the host's computer, or use Tailscale (below).

### Each friend

1. Click **Join a friend**, paste the invite (Ctrl+V) and click
   **Enter the tunnel**.
2. In Warcraft III, open **Local Area Network**. The host's game appears in
   the list within a couple of seconds. Join it.

### From a terminal

The same exe works without the window:

```
secret-tunnel host
secret-tunnel join 203.0.113.7:6200/K7PX9Q
```

### No port forwarding: use Tailscale

If the host can't open a port (some ISPs and mobile networks don't allow it),
put everyone on a free [Tailscale](https://tailscale.com) network and use the
host's Tailscale address in the invite, for example `100.101.102.103:6200/K7PX9Q`.
Tailscale on its own isn't enough for Warcraft III, because it doesn't carry
the LAN broadcasts the game uses to find games. secret-tunnel fills that gap.

## How it works

Warcraft III finds LAN games over UDP port 6112. A player in the LAN screen
sends a "search" packet, a hosting game answers with a `GAMEINFO` packet, and
the joining game connects over TCP to whoever sent that packet, on the port
written at the end of it.

- **Host side:** every 2 seconds secret-tunnel asks the local Warcraft III for
  its open games (for both Reign of Chaos and The Frozen Throne, and for every
  patch version unless you pin one) and sends the answers to everyone in the
  room.
- **Friend side:** secret-tunnel opens a local TCP port, rewrites the port in
  each `GAMEINFO` to point at it, and hands the packet to the local Warcraft
  III on `127.0.0.1:6112`. The game shows up in the list "hosted" by
  `127.0.0.1`. When the game connects, secret-tunnel carries the connection to
  the host's game through the tunnel.
- **The tunnel:** one QUIC connection per friend, over a single UDP port.
  Each game connection is its own stream, so one slow connection doesn't hold
  up the others.

### Why not a virtual network adapter?

Tools like Hamachi, ZeroTier and Radmin VPN install a virtual network adapter
so every game sees a fake LAN. That works for many games, but it needs a
driver install with admin rights, and Windows only sends Warcraft III's
broadcasts out of one adapter, so people often have to change adapter
priorities before games show up. A Warcraft III-aware relay (the approach of
older WC3 LAN proxy tools) avoids both problems: nothing to install, and
games appear reliably. The cost is that it only understands Warcraft III's
discovery. For other games, see the next section.

### Other games

Games where you join by typing an IP address can use `--tcp` to share a TCP
port. For example, Diablo II's TCP/IP games use port 4000:

```
secret-tunnel host --tcp 4000
```

Friends then join `127.0.0.1` in the game. Games that find each other with
LAN broadcasts other than Warcraft III's, or that use UDP for gameplay, need a
virtual adapter tool instead.

## Options

```
secret-tunnel host [--port 6200] [--code ROOMCODE] [--name NAME] [--tcp PORT]...
                [--game-host IP] [--wc3-version 26] [--wc3-port 6112]
                [--no-wc3] [--no-upnp] [--verbose]
secret-tunnel join INVITE [--code ROOMCODE] [--name NAME] [--wc3-port 6112] [--verbose]
```

- `--code` sets your own room code instead of a random one.
- `--game-host` is for when the game runs on another computer on the host's LAN.
- `--wc3-version` pins the patch (26 for 1.26a, 27 for 1.27, and so on) if
  you'd rather not search all of them.

## Getting the exe

Every push to `main` builds `secret-tunnel-windows.zip` in GitHub Actions:
open the latest run of the **build** workflow and download it under
**Artifacts**. It holds the exe, this README, the licence files and the
third-party licence notices. Tagging a version (for example `v0.2.0`) also
publishes the zip and its SHA-256 checksum as a GitHub release.

To build it yourself, install Rust from <https://rustup.rs> and run:

```
cargo build --release
```

The exe is at `target\release\secret-tunnel.exe`. From Linux you can
cross-compile with `rustup target add x86_64-pc-windows-gnu`, the
`gcc-mingw-w64-x86-64` package, and
`cargo build --release --target x86_64-pc-windows-gnu`.

## Troubleshooting

- **Friend sees "no answer from …":** the host's window isn't open, the
  address is wrong, or UDP 6200 isn't forwarded. Try Tailscale.
- **Friend joins the room but no game shows up:** make sure the host created a
  LAN game and that both of you run the same Warcraft III patch. Run the host
  with `--verbose` to see the search. Close any other LAN tools (Hamachi,
  other proxies) that may hold port 6112.
- **Windows Firewall prompt on first run:** allow it, on private networks at
  least, for the host.
- **The game drops out of the list after it starts:** that's normal. Games in
  progress stop answering searches, as on a real LAN.

## Security and privacy

- Traffic between friends and the host is encrypted (QUIC, TLS 1.3).
- The room code is checked with SPAKE2, a password-authenticated key
  exchange. The code never crosses the network, and both sides prove they
  know it in a way tied to that exact connection, so nobody can pose as the
  host or relay a session in the middle.
- Five wrong codes from one address lock it out for ten minutes.
- Friends can only reach the host's Warcraft III game port and any ports
  given with `--tcp`, nothing else on the host's computer.
- To show the host a ready invite, Secret Tunnel asks the router for its
  public address (UPnP), and if that fails asks api.ipify.org, which only sees
  the address the request comes from.

More detail, and how to report a problem privately, is in
[SECURITY.md](SECURITY.md).

## Limits

- Each friend runs their own copy; one copy serves one Warcraft III on that
  computer.
- The window uses OpenGL, which any PC from the last 15 years has.

## Development

See [CONTRIBUTING.md](CONTRIBUTING.md) for building, the checks CI runs, and
how the code is laid out. Changes are listed in [CHANGELOG.md](CHANGELOG.md).

`SECRET_TUNNEL_DEMO=host` (or `friend`, `join`) opens the window on a made-up
room, which is how the screenshots above were taken.

## Credits

- **Fonts:** [Pixelify Sans](https://github.com/eifetx/Pixelify-Sans) by
  Stefie Justprince and [Press Start 2P](https://www.zone38.net/font/) by
  CodeMan38, both under the SIL Open Font License 1.1. The licence texts are
  in [`assets/fonts`](assets/fonts).
- **Art:** all sprites, the icon and the dungeon are drawn in code in
  `src/sprites.rs` and `src/ui.rs`.
- **Libraries:** built on [quinn](https://github.com/quinn-rs/quinn) (QUIC),
  [rustls](https://github.com/rustls/rustls),
  [egui/eframe](https://github.com/emilk/egui),
  [tokio](https://tokio.rs),
  [spake2](https://github.com/RustCrypto/PAKEs) and
  [igd-next](https://github.com/dariusc93/rust-igd), among others. The full
  list with each licence text ships in the release zip as
  `THIRD-PARTY-NOTICES.html` (generate it with
  `cargo about generate about.hbs -o THIRD-PARTY-NOTICES.html`).
- **Protocol notes:** the Warcraft III LAN packet layouts follow the
  community documentation of the W3GS protocol.

## Licence

Secret Tunnel is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT licence ([LICENSE-MIT](LICENSE-MIT))

at your option. The fonts keep their own SIL Open Font License, and the
libraries their own licences, listed in `THIRD-PARTY-NOTICES.html`.

Unless you say otherwise, any contribution you submit for inclusion in
Secret Tunnel, as defined in the Apache-2.0 licence, is dual licensed as
above, without any extra terms or conditions.

## Trademarks

Warcraft is a trademark of Blizzard Entertainment, Inc. Secret Tunnel is a
fan-made tool and isn't affiliated with or endorsed by Blizzard. You need
your own copy of the game.
