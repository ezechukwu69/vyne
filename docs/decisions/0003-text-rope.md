# 0003: Text storage

Date: 2026-11-28. Status: accepted. It replaced an earlier choice of Zed's rope while
Vyne's licence ruled out GPL code. The current [licence](0006-license.md) allows Zed's
rope again, so the owner may revisit this. M1 began on `ropey`.

**Requirement from the owner:** store text in a rope, similar to the Zed editor.

## Decision

Use **`ropey` 2.0.0-beta.1**, pinned exactly, with `metric_lines_lf` and
`metric_utf16` enabled, behind a text module in `vyne-core` so the rest of the editor
does not depend on its API.

Like Zed's rope, it is a balanced tree of text chunks that caches counts in each node
and shares nodes between copies, so snapshots are cheap.

## Evidence

`spikes/ropey/results.txt`, three runs:

| | ropey 2.0.0-beta.1 | ropey 1.6.1 |
|---|---|---|
| Matches a `String` over 120,000 random edits | yes | yes |
| Load 99 MB | 65–133 ms | 65–98 ms |
| Memory after loading | 111 MB | 113 MB |
| Single edit, median / p99 | 0.33 µs / under 2 µs | 0.42 µs / under 2 µs |
| Memory per retained version | about 6 KB | about 6 KB |
| Byte to line and UTF-16, median | 0.21 µs | 0.29 µs |
| Snapshot (clone), p99 | under 0.1 µs | under 0.1 µs |

Both are `Send + Sync`. ropey 2 indexes by **byte**, as tree-sitter does, and tracks
**two kinds of line break at once**: LF only (tree-sitter rows) and LF, CR or CRLF
(LSP).

Zed's rope was measured too: about twice the memory and slower single edits. Its code
and results are in commit `92805fa`.

## Risks

2.0 has been a beta with no newer release since 2025-08-02, though its branch had
commits on 2026-09-12. Its README says it is not battle tested and that the API may
still change in small ways. 1.6.1 is the fallback, and the text module limits the
change.

## In M1

Done in `vyne-core` ([notes](../features/text-model.md)): undo stores edits and the text
they remove, line ending style is preserved, and the differential test now runs there.
`metric_lines_lf_cr`, the second line metric, comes from `ropey`'s default features.

Still open:

- Load large files on a worker.
- Many edits applied at once have not been measured.
- If 1.x is ever used, disable its default features and enable `cr_lines`: by default
  it also counts U+2028 and other separators as line breaks, which LSP does not.

## Alternatives

Zed's own `rope` crate (GPL-3.0-or-later): the closest to Zed, at the cost measured
above.

A Vyne rope on Zed's `sum_tree` crate (Apache-2.0) would follow Zed's design more
closely. We would have to write it without copying Zed's GPL code. Not evaluated.
