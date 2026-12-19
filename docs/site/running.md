# Running Vyne

What runs today is the server and two clients: a basic [window](gui.md), on macOS, and a
client that reads commands as lines of text, described here. They are useful for trying and
testing the editor, not for daily work. Keep copies of anything you edit with them. Unsaved changes to files are kept for
[recovery](editing.md#recovery).

The server describes what to show as a tree of parts, and sends a client only the kinds it
says it can draw. So far there is just the text window, which the command-line client prints
as lines of text.

## Building

```sh
cargo build --release -p vyne-cli
```

The program is `target/release/vyne`. It runs on macOS and Linux.

## The folder you start in

`vyne`, `vyne tui` and `vyne attach` tell the server the folder they were started in.
Where a buffer has no file, as `*scratch*` and the start screen have not, and its
[workspace](workspaces.md) has no folder of its own, `C-x C-f` asks from there, and the
[project](projects.md) and [Git](git.md) commands work on it. The window opened from the
Finder starts in your home folder.

## The programs Vyne finds

Language servers, debuggers, agents and other programs are looked for on your `PATH`. Started
from a terminal, Vyne has the terminal's. Opened from the Finder, the Dock or a menu, it has
only the system's, so before it starts its server it runs your login shell (`$SHELL -l -i`)
once and takes the variables your profile sets, `PATH` among them. That adds the time your
shell takes to start, to the first window only. A shell that takes longer than 10 seconds is
given up, which the server's log says (`server.log` beside its socket).

The variables are read when the server starts: after changing your profile, run `vyne stop`
and open Vyne again.

## Attaching

```sh
vyne attach notes.txt
```

This starts a server if none is running, makes a session and shows the file. Then type one
command per line:

| Line | Does |
|---|---|
| `key C-x C-s` | Presses [keys](keys.md), written as in Emacs |
| `text Hello` | Enters text |
| `run undo` | Runs a command by name |
| `open other.txt` | Shows another file |
| `show` | Prints the window, and any [prompt](prompts.md) or [search](search.md) below it |
| `resize 40`, `scroll -10` | Sets the window's height; scrolls. `scroll 0 32768` starts the window halfway down its first line, which this client says but cannot draw |
| `detach` | Leaves. So does the end of input |
| `end` | Ends the session |
| `help` | Lists these |

If a command takes too long, `key C-g` gives up on it.

## Coming back

The server **quits as soon as its last client leaves**. Files keep what you saved; unsaved
changes are kept as [recovery copies](editing.md#recovery), offered when you next open the
file. Everything else goes with it: sessions, undo history and `*scratch*`.

So if you leave as the last client while files have unsaved changes, with `C-x C-c`,
Command-Q or the window's close button, you are asked first, with the file named (or how
many there are):

| Choice | What happens |
|---|---|
| `stay`, the one `RET` alone takes | Nothing |
| `save and quit` | The files are saved, then you leave. If a save fails you stay, and it says which file |
| `quit without saving` | You leave. The changes are kept as recovery copies, as `vyne stop --force` keeps them |

You are not asked where the server stays or another client is connected, since the text
stays there. With [Evil](evil.md), `:q`, `:qa`, `ZZ` and `:wq` ask in the same way, and
`:q!`, `:qa!` and `ZQ` leave without asking.

While a file you saved is still being formatted ([format-on-save](formatting.md)), you
leave once the formatter's text is written, after at most `tool-seconds`. The message area
says that it is waiting, and `C-g` calls the leaving off. Leaving without asking (`quit
without saving`, `:q!`) does not wait.

To have the server stay and keep all of that, say so in your
[init file](configuration.md):

```scheme
(set-setting! 'keep-server-running #t)
```

Then `vyne` prints your session's number when you leave, and you can come back to it:

```sh
vyne attach --session 1
```

Attaching to a session that another client holds takes it over. While any client is
connected, the others may leave and come back, whatever the setting says.

A build with the `board` feature, which is [off by default](board.md), differs: its server
**stays when its last client leaves**, because it hosts Vyne Board's engine, which keeps
syncing agents ("keep syncing in background", on unless you turn it off). `vyne stop` stops
it, and `vyne server --no-keep`, or `VYNE_NO_KEEP` set to anything, starts one that quits as
above.

## A second instance

A build of your own, such as one of a branch, runs beside the Vyne you use every day when it
has folders and a socket of its own:

```sh
mkdir -p "$HOME"/.vyne-try && chmod 700 "$HOME"/.vyne-try
export VYNE_CONFIG_DIR="$HOME"/.vyne-try/config VYNE_STATE_DIR="$HOME"/.vyne-try/state
export VYNE_DATA_DIR="$HOME"/.vyne-try/data VYNE_SOCKET="$HOME"/.vyne-try/s.sock VYNE_NO_TRAY=1
target/release/vyne
```

| Variable | Keeps apart |
|---|---|
| `VYNE_CONFIG_DIR` | Your `init.scm` |
| `VYNE_STATE_DIR` | The [Board's](board.md) goals and agents, recovery copies and history |
| `VYNE_DATA_DIR` | Packages and builds |
| `VYNE_SOCKET` | Which server answers. Its folder must be yours alone (mode 700), and its path short: see [below](#the-server) |
| `VYNE_NO_TRAY=1` | Nothing in this version, which has no menu-bar icon. A build from before its removal starts without one |

Set all of them: one left out is shared with your everyday Vyne. The agents its Board starts use
this build's [hooks and tools](board.md#hooks-and-tools) and reach this instance. Stop it with
`target/release/vyne stop` in the same terminal; agents still running go on without it, so stop
them on the Board first. To be rid of it, delete the folder.

## The server

| Command | Does |
|---|---|
| `vyne server` | Runs the server in this terminal. It too quits when its last client leaves, unless kept. Interrupting it leaves unsaved changes to [recovery](editing.md#recovery) |
| `vyne stop` | Stops a running server. Refused while files have unsaved changes |
| `vyne stop --force` | Stops it. The unsaved changes remain only as recovery copies |
| `vyne mergetool BASE LOCAL REMOTE MERGED` | Git's merge tool: opens the [merge editor](vc.md#git-mergetool) on the four files in the running window (a server is started if none runs) and waits. Exits 0 when the file is marked resolved and 1 when it is left. Jujutsu's `jj resolve --tool` runs it too (Vyne gives the tool on jj's command line) |
| `vyne askpass PROMPT` | Git's and ssh's askpass for the remote commands Vyne itself runs (it sets `GIT_ASKPASS`, `SSH_ASKPASS`, `SSH_ASKPASS_REQUIRE=force` and `VYNE_ASKPASS=1` for them, and nothing in your configuration): asks the running editor for a password or passphrase in a [prompt that shows dots](vc.md#fetch-pull-push-merge-and-rebase) and prints it on standard output, and nowhere else. Exits 1 if the question is cancelled or no editor runs; it never starts a server |
| `vyne diffedit LEFT RIGHT` | Jujutsu's diff editor, for `jj split -i` and `jj squash -i`: opens the [diff editor](vc.md#jujutsu-conflicts-and-the-diff-editor) on the two directories (absolute, with no link that points out of them) in the running window (a server is started if none runs) and waits. Exits 0 once the choice is written into RIGHT, and 1 if it is cancelled, so that jj stops |

A server reads your [init file](configuration.md) as it starts.

All three, and `attach`, take `--socket PATH`; the variable `VYNE_SOCKET` does the same. The
socket's directory must be yours alone, with mode 0700; `vyne` makes it if need be.
The socket's full path must be short, as the system requires: under about 100 bytes. A
longer one is refused, with `path must be shorter than SUN_LEN` or, from `attach`, with
`no server answered`.

Piped input is not held back for a save to finish: a script that ends just after
`C-x C-s` may leave before the file is written, and without hearing whether it was. The
server still writes it.

A server started by `attach` writes what goes wrong to a file beside its socket
(`server.log` for the default one), except the first time, before the directory exists.
