# 0003: Text storage

Date: 2026-11-28. Status: accepted.

**Requirements from the owner:** store text in a rope, similar to the Zed editor, and
license Vyne under the GPL.

## Decision

Use **Zed's own `rope` crate**, from the same repository and commit as GPUI
(`11e4141`), behind a text module in `vyne-core` so the rest of the editor does not
depend on its API. M1 adds the dependency.

This follows from the two requirements together: Zed's rope is the closest match, and
its licence, the one reason to prefer another, is the owner's choice anyway. An earlier
draft of this record defaulted to `ropey` for that reason alone.

## Licence

Vyne is **GPL-3.0-or-later** (`LICENSE`, and `license` in `Cargo.toml`). The owner asked
for the GPL; the version is inferred from the dependencies: Zed's rope is
GPL-3.0-or-later, and GPUI is Apache-2.0, which cannot be combined with GPL-2.0.

The rope's other dependencies on this machine declare MIT, Apache-2.0, Unlicense or
Unicode-3.0 terms (`cargo tree` on `spikes/ropey`).

## Evidence

`spikes/ropey/results.txt`, three runs; `ropey` is shown for comparison:

| | Zed rope | ropey 2.0.0-beta.1 | ropey 1.6.1 |
|---|---|---|---|
| Matches a `String` over 120,000 random edits | yes | yes | yes |
| Load 99 MB | 75–78 ms | 64–72 ms | 66–69 ms |
| Memory after loading | 233 MB | 111 MB | 113 MB |
| Single edit, median / p99 | 24–25 µs / 42–46 µs | 0.33 µs / under 2 µs | 0.42 µs / under 2 µs |
| Memory per retained version | about 100 KB | about 6 KB | about 6 KB |
| Byte to line and UTF-16, median | 0.17 µs | 0.21 µs | 0.29 µs |
| Snapshot (clone), p99 | under 0.1 µs | under 0.1 µs | under 0.1 µs |

All three are `Send + Sync`. Zed's rope costs more memory and edits more slowly, but a
single edit is far inside the 16 ms budget.

10,000 replacements spread over 99 MB took 208–224 ms as separate `replace` calls and
67–180 ms in one cursor pass (the first of three runs was the slow one). Both give the
same text.

## Requirements for M1

- **Undo stores edits, not a snapshot per edit:** 10,000 retained versions would cost
  about 1 GB.
- **A transaction's edits are applied in one cursor pass.**
- **Large transactions must not hold up typing.** Even one pass can take several times
  the budget, so build the result away from the core thread and commit it against the
  buffer version.
- **Line endings are normalised to LF on load and restored on save.** The rope counts
  only LF as a line break, as Zed does; LSP positions then map through its UTF-16
  points.
- Load large files on a worker.
- Move the differential test into `vyne-core`.
- The rope moves with the GPUI commit, so check the text module whenever
  `Cargo.lock` moves.

## Alternative

`ropey` (MIT) is the fallback if the rope's cost or API churn becomes a problem; the
text module limits the change.
