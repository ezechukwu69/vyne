# 0019: Users' grammars are native libraries

Date: 2026-11-29. Status: accepted, chosen by the owner.

## Context

A language with a Tree-sitter grammar that Vyne does not build in needs a way to be
supplied while Vyne runs.

## Options

- **Native libraries,** compiled from the grammar's C source, as Neovim, Helix and
  Emacs do. Every published grammar works. Its code runs with all of the user's
  permissions.
- **WebAssembly,** which keeps a grammar contained. It needs a WebAssembly engine in
  the program and a further toolchain to build grammars.

## Decision

Native libraries.

- **Unsafe code is allowed in one small crate,** `vyne-grammar-loader`, for opening a
  library. The workspace goes on forbidding it everywhere else.
- **A library is named by its whole path** and is never unloaded.
- **The grammar's version is checked** against what Tree-sitter reads before it is
  used.
- **Vyne can fetch and compile a grammar** with the user's own `git` and C compiler,
  only from a source the user wrote in a script or at the prompt.

## Consequences

- A bad or hostile grammar can crash Vyne or do anything the user can. The user pages
  say so, and advise naming a commit.
- Building needs `git` and a C compiler. Each command is given ten minutes.
- A grammar loaded again stays in memory beside the one it replaces.
