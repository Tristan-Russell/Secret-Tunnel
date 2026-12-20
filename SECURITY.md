# Security

## Reporting a problem

Please report security problems privately through
[GitHub's private vulnerability reporting](https://github.com/Tristan-Russell/Secret-Tunnel/security/advisories/new)
rather than in a public issue. Include what you found, how to reproduce it
and which version you tested. You'll get a reply as soon as possible.

## What Secret Tunnel protects

- **Traffic** between friends and the host is encrypted with QUIC (TLS 1.3).
- **Who can join**: the room code is checked with SPAKE2, a
  password-authenticated key exchange. The code never crosses the network,
  so watching the traffic doesn't reveal it, and each guess costs a full
  connection attempt. Five wrong codes from one address lock that address
  out for ten minutes.
- **The host is real**: the host has to prove it knows the room code too,
  and both proofs are tied to the exact encrypted connection, so a
  go-between can't relay a session between a friend and the real host.
- **The host's computer**: friends can only reach the host's Warcraft III
  game port and any ports the host shares with `--tcp`.

## Limits

- The room code is six characters. That's plenty against online guessing
  with the lock-out above, but don't reuse a code for long periods; a new
  room gets a new code.
- Anyone in the room can see the other players' names and pings, and the
  host's game list.
- Warcraft III's own LAN protocol is unencrypted and trusts other players;
  Secret Tunnel doesn't change that between players in the same game.
