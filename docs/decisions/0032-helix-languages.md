# 0032: Helix's languages are a catalogue of grammars built on first use, with Helix's queries

Date: 2026-12-06. Status: accepted (the owner asked for Helix's catalogue with a grammar
for every language, and approved fetching Helix and building every grammar, on
2026-12-06).

## Context

Vyne compiles 26 grammars in ([0018](0018-tree-sitter.md)). The owner asked for every
language Helix knows, about 340, each with a Tree-sitter grammar. Compiling all of them
in would add some 280 crates or C builds to every build of Vyne and tens of megabytes
to the program.

## Options

- **Compile every grammar in**: no network at run time, but a far slower build and a
  far larger program, for languages most users never open.
- **A catalogue built on first use**: each grammar's repository and commit, as Helix
  pins them, fetched and compiled by the user's `git` and C compiler the first time a
  file wants it, through `install-grammar`, which existed already.
- **Each grammar's own queries**: many have none, and their capture names and order
  differ from grammar to grammar.
- **Helix's queries**, embedded in Vyne: written and kept in step with the same
  commits, with one set of capture names.

## Decision

A catalogue built on first use, with Helix's highlight, injection and text-object
queries. `scripts/helix-catalogue.py` writes, from a checkout of Helix:
`crates/vyne-syntax/catalogue/` (the queries, with `; inherits:` filled in),
`crates/vyne-syntax/src/catalogue/table.rs` (each grammar's source and queries) and
`crates/vyne-script/src/catalogue.scm` (a mode for each language Vyne had none for,
with its files, comment form, grammar and language servers).

- Languages Vyne had keep their modes, grammars and servers. Those whose grammar is
  compiled in (Racket on Scheme's, Starlark on Python's) use it, with Vyne's queries.
- Helix's queries give the earlier of two patterns for one part; a grammar of the
  catalogue is highlighted so.
- Helix's `indents.scm` and `tags.scm` are written for its own engine and are left out.
- Helix lists six languages without a grammar. Idris and Cabal have grammars elsewhere,
  which are catalogued (Cabal's highlights are written for Vyne); LLVM MIR in YAML uses
  YAML's. Mint and bovex have none; qmv is a list of file names.
- The setting `grammar-fetching` turns building by itself off.

## Consequences

- Helix's queries are MPL-2.0, which is compatible with AGPL-3.0-or-later; its text is
  beside them in `LICENSE-MPL`. About 2.6 MB of queries are compiled into Vyne.
- Opening a file of such a language runs code fetched from its repository, at a
  pinned commit. Without `git`, a C compiler or the network it stays uncoloured.
- One query of Helix's (Solidity) needed a pattern changed for the Tree-sitter Vyne is
  built with; the script keeps such changes and fails if they no longer apply.
- Updating means running the script on a newer Helix, then the ignored test
  `every_grammar_of_the_catalogue_builds_and_its_queries_compile`, which fetches and
  builds all of them (about 2 GB, under two minutes here).
