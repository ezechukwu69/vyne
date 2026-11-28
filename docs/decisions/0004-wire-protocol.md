# 0004: Wire protocol and transport

Date: 2026-11-28. Status: accepted.

## Decision

- **Encoding:** MessagePack with field names (`rmp-serde` 1.3.1, `to_vec_named`).
- **Framing:** a 4-byte little-endian length, then the payload. Reject frames over
  16 MiB before allocating.
- **Versioning:** the first message from each side is a hello carrying the protocol
  version and capabilities. Add fields only as optional with a default. Send a new
  message variant only to a peer that declared it. Answer an unknown message with an
  error.
- **Transport:** a Unix socket with mode 0600 in a directory with mode 0700, under the
  per-user temporary directory.

## Why

Round trips took tens of microseconds in every format, so speed does not decide
against a 16 ms budget. Compatibility does: GUI, terminal and outside clients will not
always be the same version.

## Evidence

`spikes/protocol/results.txt`:

| | JSON | MessagePack | Postcard |
|---|---|---|---|
| 60-line view, bytes | 9,010 | 7,007 | 4,318 |
| 1 MB text, encode | 807 µs | 13 µs | 13 µs |
| Round trip, median, back to back | 52 µs | 32 µs | 20 µs |
| Round trip, p99, 5 ms apart | 1.6 ms | 0.8 ms | 0.8 ms |
| Added and missing fields tolerated | yes | yes | **no** |
| Unknown variant | rejected | rejected | rejected |

MessagePack also carries binary data directly, which images will need (through
`serde_bytes`; not exercised). JSON remains a candidate for the optional adapter in M10.

## Consequences

- A client that stops reading blocked the writer after 8 KB. The server needs a writer
  per client with a bounded queue that drops superseded views, and the core thread must
  never write to a socket.
- Large files cannot cross as one frame. Send views, and split bulk transfers.
- Socket paths are limited to 103 bytes on macOS. The temporary directory used 49.
- Owner-only access rests on the directory mode. The spike checked the modes; it did
  not try to connect as another user or check the peer's identity.
