# The init file and live evaluation

The first part of the plan's [M2](../../PLAN.md#m2--scheme-modes-and-keymaps) and
[M14](../../PLAN.md#m14--fonts-and-ui-configuration). For users, see
[configuring Vyne](../site/configuration.md).

## The init file

| Part | Where |
|---|---|
| Finding the file: `VYNE_CONFIG_DIR`, `XDG_CONFIG_HOME/vyne`, `HOME/.config/vyne`; `VYNE_NO_INIT` | `vyne-server/src/launch.rs` |
| Evaluating it: `Options::init`, `load_init` | `vyne-server/src/server.rs` |
| Telling every session: `Event::Notice` | `vyne-core/src/editor.rs` |

`Server::start` evaluates the file on the script thread before the core starts, so no
client sees the editor half configured. A relative directory in a variable is ignored,
since it would depend on where the server was started. A missing file is not an error.

The start waits at most 10 seconds (`INIT_LIMIT`), then stops the job with
`Runtime::stop`. A failure of any kind becomes a notice, queued behind whatever the file
declared before it failed. The core keeps the latest notice and gives it to each new
session. Steel compiles the whole file before running it, so a name defined nowhere or
text that cannot be read stops all of it, while an error raised as it runs leaves what
came before. `Options::scheme` is different: code given there that fails stops the start.

Only a server run as a program reads the file. Tests build `Options` themselves, and tests
that run the binaries set `VYNE_CONFIG_DIR`, so that the user's own file never reaches them.

A server started by a client takes the client's environment, so `VYNE_NO_INIT` and
`VYNE_CONFIG_DIR` act only when that server is started.

`vyne-gui` writes a first file (`write_starter_init`, from `starter-init.scm`) before it
starts or joins a server, with `create_new`, so that nothing already there is touched. A
test in `vyne-script` holds the file's values to the defaults, so a changed default must
change both.

## Evaluation

`eval-expression`, `eval-buffer` and `eval-region` are Scheme commands (`commands.scm`)
that call `evaluate!`. That is `Action::Evaluate`: the core runs the code as a script call
of its own after the command ends, with `ScriptCall::code` set. The runtime binds `cx` to
the call's context, runs the code and says its last value. If the code has no value and said
nothing itself, it says `Evaluated`. It is interrupted by `C-g` as any command is, and its
declarations reach the core as a command's do.

## Fonts

The settings are declared in `theme.scm` and read by `vyne-client/src/look.rs`, which holds
each within bounds and ignores what it cannot read. Text scale multiplies sizes by 1.1 to
the power of the step, rounded, from −10 to 10. A row is never lower than 1.2 times its
text. The window (`app.rs`) asks the system which families are installed once, replaces a
missing one with Menlo and says so. `text-rendering` is set for the whole program, since
GPUI sets it so.

Checked by drawing the window to images ([capture](gui.md)) on one Mac, 2026-11-29:
`ligatures`, `font-features` (Iosevka's `ss09` changes the digit `1`), `font-fallbacks`
(CJK in another face), `font-weight`, the interface font, and the cursor after CJK and
emoji. The three values of `text-rendering` gave identical images.

## Limits

- No startup safe mode on the command line: `VYNE_NO_INIT` is the only way.
- The init file is not read again after the Scheme engine is rebuilt.
- Code the engine cannot interrupt, such as a long wait inside one built-in function, is
  given up on after 2 more seconds. The server then serves, but commands written in Scheme
  wait behind it.
- Nothing yet reports a setting a client ignores. The command-line client ignores all but
  `candidate-rows`.

## Testing

`tests/guides.rs` in `vyne-script` runs the code of `docs/site/live.md`, block by block,
as a buffer, and the starting init file with its commented examples.

| Test | Checks |
|---|---|
| `vyne-server/tests/server.rs` | The init file loads; a failing one and an endless one are told of and the server serves; `M-:` works after |
| `vyne-script/tests/built_ins.rs` | Each command's example runs |
| `vyne-client/src/look.rs` | Font settings read and held within bounds |
