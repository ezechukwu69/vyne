# The API for outside programs (M10)

## Parts

- `vyne-protocol/src/outside.rs`: the calls and their typed arguments.
- `vyne-server/src/outside.rs`: who is calling, the permission each call needs, rate
  limits, the guarded directories and the audit log.
- `vyne-server/src/server.rs` (`outside`, `outside_settle`): carries calls out in a
  session of their own and answers once nothing is under way in it.
- `vyne-core/src/outside.rs`: grants, in `outside-access` in the state directory (0600).
- `vyne-core/src/editor/outside.rs`: edits as `Author::Agent("outside:NAME")` in one
  undo group, which `agent-undo!` takes back.
- `vyne-script/src/outside.scm`: the user's commands.
- `vyne-cli/src/outside.rs`: `vyne call` and `vyne mcp --editor`, over `board-mcp`.
- `board-integrations` (`Server::Editor`): the entry in each agent's configuration,
  written by `vyne integrations … --editor`. The entry holds no token; `--as NAME`
  reads the grant of that name, which any process of the user could read already.

## Threat model

The socket is the user's alone, and Vyne's own clients speak it with full control.
Permissions therefore bind programs that use this API, as PLAN.md says; they are not a
sandbox. Grants are made in the editor, never by a call. Every call without `eval` is
checked against a fixed permission; a command needs `eval`, since commands can do
anything.

## Testing

`vyne-server` `outside::` (permissions, concurrent edits, undo, rate limit, log),
its unit test for the rate, `vyne-core` `outside::`, `vyne-cli` `outside::`.
