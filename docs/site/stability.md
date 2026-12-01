# What stays the same

Code you write for Vyne is written against its **Scheme interface**. This is version 1,
stable since 2026-11-29:

```scheme
(vyne-api-version)  ; => 1
```

## What version 1 keeps

- Every function in the [reference](reference/index.md), except the
  [internal](reference/internal.md) ones: its name, its arguments and what its
  description says it does.
- Every command, by name.
- Every setting, by name and kind of value.
- That what is known by name can be given as [a symbol or a string](scheme.md#names-and-symbols),
  and that a setting holding one of a few words is read back as a symbol.
- The faces of Vyne's themes, the modes and the [hooks](modes.md#hooks) Vyne runs.

New names may appear at any time. Something that does not do what its description says may
be fixed to do so. Anything else that would break code built on the list above raises the
version number, and is noted on this page.

## What may change at any time

- Names beginning with `%`.
- Steel's own language and functions, which come with the Scheme that Vyne uses.
- The wording of messages and help.
- Which keys run what unless you bind them, what settings start as, and the colours of
  themes. Say what you want in your [init file](configuration.md).
- The names of Vyne's own buffers, such as `*help*`. Where you can, tell buffers apart by
  mode.

A [package](packages.md#writing-a-package) says which version it is written for, and is
loaded only by a Vyne with that one.

## Changes

None: version 1 is the first.
