# Transient menus

Part of the plan's [M2](../../PLAN.md#m2--scheme-modes-and-keymaps) (section 1.4). For
users, see [menus](../site/menus.md).

| Part | Where |
|---|---|
| Definitions, switches, options, nesting, help | `vyne-script/src/menus.scm` |
| `%open-menu!` | `vyne-script/src/context.rs` |
| Routing keys to an open menu | `vyne-core/src/editor.rs`, `menu_key` |
| What a client is sent | `View::menu`, `vyne-server/src/view.rs` |
| The window's panel | `vyne-gui/src/app/panels.rs`, `menu` |

The core knows nothing of switches or actions (decision
[0009](../decisions/0009-features-in-scheme.md)). `Action::Menu` gives a session a title,
entries (a heading, keys, a description, a value and whether it is set), the command to
run, and strings to give back to it. While the menu is open, keys are matched against the
entries: a prefix waits for more, another key says it is not in the menu, `C-g` closes it.
A match closes the menu and runs the command, whose `command-data` is the keys and then
the strings. Typed text, a command run by a client and opening a file close it too.

So Scheme holds the state, as those strings: the menus gone through, whether help was
asked for, and each value set. Every choice runs Scheme once, which shows the menu again
if it is to stay. A menu therefore waits for Scheme between keys, and keys typed meanwhile
wait their turn as for any command.

Entries that could not be chosen are refused when made (`%make-entry`, `%check-apart`).
Hooks that become due wait while a menu is open or a key sequence is half typed
(`settle_hooks`).

## Limits

See the [user page](../site/menus.md#limits). The plan also asks for saved and recalled
arguments, which need somewhere to keep them between sessions. Menus have not been drawn
to a design: the owner's has none.
