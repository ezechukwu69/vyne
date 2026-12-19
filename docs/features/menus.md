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
entries (a heading, keys, a description, a value, whether it is set, and whether it cannot
act now), the command to
run, and strings to give back to it. While the menu is open, keys are matched against the
entries: a prefix waits for more, another key says it is not in the menu, `C-g` closes it.
A match closes the menu and runs the command, whose `command-data` is the keys and then
the strings. Typed text, a command run by a client and opening a file close it too.

So Scheme holds the state, as those strings: the menus gone through, whether help was
asked for, and each value set. Every choice runs Scheme once, which shows the menu again
if it is to stay. A menu therefore waits for Scheme between keys, and keys typed meanwhile
wait their turn as for any command.

A menu whose entries depend on what is shown is made anew each time it opens (`%menu-fresh`),
as the Board's `?` is (`board.scm`); `vyne-script/tests/board.rs` holds each of those to its
mode's bindings, so a key bound later cannot be left out.

Entries that could not be chosen are refused when made (`%make-entry`, `%check-apart`).
Hooks that become due wait while a menu is open or a key sequence is half typed
(`settle_hooks`).

## Saved and earlier arguments

`C-x s`, `M-p` and `M-n` are Scheme too (`%menu-choose`). Both kinds of list are text the
core keeps and the server writes:

| What | Kept as | Written |
|---|---|---|
| Defaults, a line of keys and value for each entry set | `Action::SaveDefaults`, by menu name | At once (`Effect::KeepDefaults`), to `<state>/menus/defaults`; read at start (`Event::DefaultsLoaded`) |
| What an action was given, one text for each use | `Action::Remember` under `menu:<name>`, among the [prompts' answers](prompts.md#saved-history) | As they are, if `save-history` is on |

Scheme holds a copy of each (`%menu-defaults`, `%answers`), which the core fills at start
(`Effect::RestoreDefaults`, `RestoreAnswers`). A menu opens with the defaults of every
menu among its values, so one opened from it has its own. A file of defaults that cannot
be read is never written. Recall finds where the menu stands in the list from what is set,
as `M-p` in a prompt does.

## Limits

See the [user page](../site/menus.md#limits). Servers sharing a state directory replace
each other's defaults. Menus have not been drawn to a design: the owner's has none.

## Testing

| Test | Checks |
|---|---|
| `vyne-script/tests/menus.rs` | Switches, options, nesting, help, additions, saved defaults, recall |
| `vyne-server`, `a_menu_s_saved_defaults_are_there_in_the_next_run` | The file, and reading it at the next start |
