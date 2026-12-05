# Formatting and linting

## Parts

- `vyne-script/src/formatting.scm`: the registry (`define-formatter!`,
  `define-linter!`), defaults, trust, when tools run, the diagnostics list.
- `vyne-script/src/tools.rs` (`%run-tool`): runs one program without a shell, in a
  process group, with input, a time limit and an output limit. The group is ended with
  it, so a child cannot hold the pipes. Listed in the process monitor.
- `vyne-core/src/editor/tools.rs`: puts a formatter's text in a buffer as line edits
  (`compare::changes`, each narrowed to what differs) in one transaction, only if the
  buffer is still at the version the tool read; turns linters' line and column into
  diagnostics; gathers the diagnostics of all open buffers.
- `Languages::lint` keeps linters' findings apart from language server documents, so
  every reader of diagnostics sees both.

## Threading

Tools run on task threads (three, shared with other tasks; hence the hard limit).
Idle linting runs on the beside-typing engine with one second a tool, and
`set-linter-diagnostics!` is the one thing besides segments such a hook may ask for.
Format on save writes first; the formatted text, from a tool or a server, is then
written with the hooks of saving suppressed, so it cannot loop.

## Risks

- Tools run only in trusted projects; trust is kept in Vyne's own state.
- A result for an older text is dropped, not rebased.

## Testing

`vyne-script` `tools::`, `vyne-core` `editor::tools`, `vyne-server` `formatting::`.
