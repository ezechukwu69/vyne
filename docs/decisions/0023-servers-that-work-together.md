# 0023: Servers that work together are joined by declarations

Date: 2026-11-30. Status: accepted.

## Context

Vue's language server leaves the script of a `.vue` file to a TypeScript server that has
loaded Vue's plugin, and asks that server about the project through the editor: it sends
a notification, and the editor is to run a command on the other and send the result back.
The plugin lies wherever Vue's server was installed.

## Options

- **Code for Vue** in the server crate. Another pair would need more of it.
- **Scheme handles the notification.** Every request would cross into the interpreter and
  back, while a server waits for it.
- **Declare the passing on** from Scheme, and carry it out in Rust.

## Decision

The last. A server's declaration may say which notification of its a partner answers, with
which command, and what the reply is called (`forward-server-requests!`). Its options may
name the package of a program with `${package-of:program}`. Vue is then two declarations
and one such saying, in `language.scm`, which a user can change.

Answers are joined by rule, not per pair: diagnostics are shown from all, completions are
gathered, and what one server has nothing for is asked of the next.

## Consequences

- The shapes of the notification and the command are those Vue's server uses. A pair that
  speaks otherwise needs more here.
- Which server answers first follows their names. A pair where the order matters for an
  answer that is not empty cannot yet say so.
