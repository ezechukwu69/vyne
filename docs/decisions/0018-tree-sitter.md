# 0018: Tree-sitter, with the grammars compiled in

Date: 2026-11-29. Status: accepted.

## Context

M4 needs a syntax tree for highlighting, symbols and structural editing without making
typing wait.

## Decision

- **Tree-sitter, through its Rust crate.** It parses incrementally, tolerates broken
  code and can be cancelled.
- **The grammars of the languages Zed has built in are compiled into Vyne,** as crates
  at the versions Zed locks, plus Dart (`tree-sitter-dart`) and comments
  (`tree-sitter-comment`), which the owner asked for. Each is a static dependency, so
  they work with no download or compiler.
- **Query files are copied from Zed's `grammars` crate,** which is GPL-3.0-or-later.
  Section 13 of that licence allows combining it with Vyne's AGPL-3.0-or-later
  ([0006](0006-license.md)); the copied files stay under the GPL, whose text is beside
  them. Those for Scheme and Dart symbols and parts,
  and for comments, are written for Vyne. The Scheme and Dart highlight queries are
  their crates'.
- **Zed's own language crates are not depended on.** They bring in Zed's editor
  abstractions; the queries and grammars are all that is needed.
- **Tree-sitter's types stay inside `vyne-syntax`.** The rest of Vyne sees names,
  byte ranges and its own types.
- **Parsing is the server's work, on threads apart,** from snapshots of the text. The
  core only keeps trees in step and says what is to be parsed.

## Consequences

- The program is larger by every grammar, whether or not it is used, and takes longer
  to build.
- Capture names are Zed's, so colours chosen by those names carry over to `syntax.`
  faces.
- Updating a grammar means updating its queries with it. A query that no longer
  compiles shows up in the test that loads every grammar.
