# 0012: What version 1 of the Scheme interface promises

Date: 2026-11-29. Status: accepted (the owner asked for the interfaces to be finalized
and left the terms to be chosen).

## Decision

Version 1, which `(vyne-api-version)` returns, is stable from this date. Until Vyne raises
the number:

- **Kept:** every name in `crates/vyne-script/api/1.txt`: documented Scheme functions with
  their arguments, commands, settings with the kind of value each holds, faces of Vyne's
  themes, modes, and the hooks Vyne runs. What a function does stays what its description
  says.
- **Not a change:** adding a name; making behaviour agree with its own description.
- **Not promised:** names beginning with `%` and the `internal` reference page; Steel's
  own language and functions; the wording of messages and help; which keys are bound by
  default; the defaults of settings; the look of themes; the names of Vyne's own buffers;
  the protocol between server and clients, which has its own version
  ([decision 0004](0004-wire-protocol.md)); files Vyne keeps for itself.

The terms for users are in [what stays the same](../site/stability.md).

Some promised functions exist to carry what Vyne's own commands remember between keys or
to run its Rust helpers, among them `yanked!`, `last-command-yanked`, `recentered!`,
`last-command-recentered`, `show-cursor-at!` and `define-helper-command`. They are kept
too: replacing one of Vyne's commands in Scheme needs them.

Names are accepted as symbols or strings, and settings that hold one of a few words are
read back as symbols (asked for by the owner on 2026-11-29, before anything was released,
so version 1 includes it). The test lists names, not these forms: `tests/symbols.rs`
checks them.

## How it is held

`vyne-script/tests/stability.rs` builds the editor, lists the names, and fails if one in
`api/<version>.txt` is missing or its arguments differ, or if a new one is not listed.
`VYNE_BLESS=1` adds names and never removes one. To break something, raise
`vyne-api-version`, bless a new file and note the change in the page for users.

A change that only widens a function, such as another optional argument, fails the test
too: the line is then edited by hand, in the same commit, and the diff shows it.

The test cannot tell whether a function still does what it did. That rests on the other
tests and on review.

## Why now

Users' init files and later packages (M8) need something to build on, and every name that
was to change before the promise is cheaper to change before than after.
