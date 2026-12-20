# Contributing

Thanks for helping. Bug reports, ideas for other games, and pull requests
are all welcome.

## Building

Install Rust from <https://rustup.rs>, then:

```
cargo build            # debug build
cargo run              # open the window
cargo run -- --help    # terminal commands
```

## Before you open a pull request

```
cargo fmt
cargo clippy --all-targets -- -D warnings
cargo test
cargo build && python3 tests/e2e.py target/debug/secret-tunnel
cargo deny check       # licences and security advisories (cargo install cargo-deny)
```

CI runs the same checks. For visible changes to the window, update the
screenshots in `docs/`: `SECRET_TUNNEL_DEMO=host` (or `friend`, `join`)
opens the window on a made-up room.

## Layout

- `src/wc3.rs`: Warcraft III LAN packets.
- `src/proto.rs`: messages between host and players.
- `src/auth.rs`: room-code check (SPAKE2 tied to the TLS connection).
- `src/host.rs`, `src/client.rs`: host and join modes.
- `src/net.rs`: QUIC setup and the byte pump.
- `src/ui.rs`, `src/sprites.rs`: the window and its pixel art.
- `tests/e2e.py`: end-to-end test with a pretend Warcraft III.

## Changing the protocol

Bump `PROTO_VERSION` in `src/proto.rs` whenever host and players would
no longer understand each other, so mismatched releases get a clear message.

## Licence of contributions

Secret Tunnel is dual licensed under MIT or Apache-2.0. Unless you say
otherwise, anything you contribute is licensed the same way.

## Art and fonts

Sprites are drawn in code in `src/sprites.rs`. New fonts or images must
come with a licence that allows redistribution in the exe; add them to
the credits in the README.
