# Which key can follow

After a prefix such as `C-x`, the window lists what can come next. For users, see
[what can follow a key](../site/which-key.md).

| Part | Where |
|---|---|
| The next keys: `Editor::continuations` | `vyne-core/src/editor.rs` |
| Sending them: `View::hints` | `vyne-server/src/view.rs`, `vyne-protocol/src/message.rs` |
| The delay | `vyne-client/src/frontend.rs` |
| The panel | `vyne-gui/src/app/panels.rs` |
| Arranging it in columns: `grid` | `vyne-client/src/menu.rs` |

The core answers from the same keymaps, in the same order of precedence, that it looks keys
up in, so the list cannot disagree with what a key does. A key that needs more keys has no
command, or the name of the prefix, which begins with `+`. At most 200 are sent: letters,
letters with Meta, digits, named keys, then punctuation.

A prefix is named by binding it to `+name` (`Keymap::bind`): the name is kept apart from the
bindings, so it runs nothing and overlaps nothing. A package's names go when it is
unloaded, as its keys do. `every_prefix_that_ships_has_a_name` in
`vyne-script/tests/built_ins.rs` fails for a shipped prefix without one.

The server sends them with every view that has an unfinished sequence. The delay is the
client's: it starts a timer when the pending keys change, and once the panel is up keeps it
through further keys of the same sequence. The settings are `which-key` and
`which-key-delay`.

## Limits

- The layout is the client's; Scheme cannot change it yet (plan, section 1.9).
- No paging: keys without room are only counted.
- Commands are shown by name, without descriptions.

## Testing

| Test | Checks |
|---|---|
| `vyne-core/tests/prompt.rs` | What can follow a prefix, its order and its name |
| `vyne-script/tests/built_ins.rs` | Every shipped prefix has a name |
| `vyne-server/tests/server.rs` | A view carries the hints and drops them |
| `vyne-client/src/menu.rs` | Columns, and what is left out |
