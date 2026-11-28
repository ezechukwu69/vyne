# 0008: The command registry lives in the core

Date: 2026-11-28. Status: superseded in part by [0009](0009-features-in-scheme.md):
which commands and keys exist is declared in Scheme, and the core keeps only the Rust
helpers. Where the registry lives is unchanged.

[PLAN.md](../../PLAN.md) first placed the command registry in a `vyne-script` crate.

## Decision

The registry, key bindings and built-in commands are in `vyne-core`. `vyne-script` will
hold the Scheme runtime and host API, and register Scheme commands into the core's
registry.

## Why

M1 commands are Rust functions over editor state, run by the core's event handler. A
registry in another crate would need the core to call out to it, or the crate would have
to take over the event handler. Neither buys anything before Scheme exists.

## Consequences

- The core has no dependency on Steel.
- A command is a plain function pointer, run on the core thread, or since M1 a script
  command that is carried out outside the core, which must not run Scheme
  (section 1.3 of the plan, [decision 0009](0009-features-in-scheme.md)).
- The GUI, command line and agents reach the same registry through events.
