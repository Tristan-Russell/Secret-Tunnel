# Changelog

All notable changes are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [0.2.0] - 2026-12-20

### Added
- Licensed under MIT or Apache-2.0, at your option.
- The window: a pixel-art dungeon with torches, a party of heroes, treasure
  chests for open games, a live tunnel and a quest log.
- 16-bit style art with shaded sprites and torch-lit walls.
- Room-code check with SPAKE2, tied to the encrypted connection: the code
  never crosses the network, and the host has to prove it knows it too.
- Five wrong room codes from one address lock it out for ten minutes.
- Each player's ping to the host, in the window and the terminal.
- Windows exe icon and version details.
- Licence and security checks in CI, dependency updates and third-party
  licence notices with each build.

### Changed
- Renamed from lan-tunnel to Secret Tunnel.
- Protocol version 2. Hosts and friends must use the same release.
- The host looks up its public address for a ready-made invite.

## [0.1.0] - 2026-12-20

### Added
- Host and join modes over an encrypted QUIC tunnel.
- Warcraft III LAN game discovery with the port rewritten to a local tunnel.
- Automatic router port opening (UPnP), reconnects and extra TCP ports.

