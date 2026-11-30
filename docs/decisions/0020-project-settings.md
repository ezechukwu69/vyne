# 0020: Project settings are data, agreed to by their contents

Date: 2026-11-29. Status: accepted.

## Context

A project may carry settings for its files, as Emacs's directory-local variables do.
Projects come from other people, and the plan requires that nothing from an untrusted
one runs without consent.

## Options

- **Scheme in the project,** run once trusted. It could do anything, so one answer to
  one question would give a repository all of the user's permissions, and each change
  to it would need reading as a program.
- **A list of names and values, applied unasked.** Nothing runs, but a project could
  change how its files look and behave, and any setting a user's script acts on, with
  no one told.
- **A list of names and values, applied once agreed to.**

## Decision

The last.

- **`.vyne-settings` is read by Rust as data** and never evaluated.
- **Only settings that can differ by buffer** apply, under the project's directory.
  Those that choose what Vyne does as a whole, such as where state or grammars are
  kept, cannot be given.
- **Agreement is to the file's whole contents** for that root. Any change is asked
  about again, and until then the earlier settings are taken back.
- **The default answer is no.**
- **Agreement is kept with Vyne's state,** never in the project.

## Consequences

- A project cannot give commands, keys or hooks of its own. If that is wanted, it needs
  its own decision.
- A user's own setting that a script treats as code or a program name is still such,
  once the file is agreed to. The user page says so.
