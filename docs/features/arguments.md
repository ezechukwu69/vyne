# Arguments and recentring

`C-u` and the digit keys give the next command a number. For how it looks to a user, see
[arguments](../site/keys.md#arguments).

## Who does what

| Part | Does |
|---|---|
| Scheme (`commands.scm`) | Declares `universal-argument`, `digit-argument` and `negative-argument` and binds their keys; kills by lines and words; `set-mark-command` and `recenter-top-bottom` |
| Core (`argument.rs`, `editor.rs`, `commands.rs`) | Holds the argument typed so far, gives it to the next command, and counts by it in the helpers |
| Server (`view.rs`) | Shows the argument before the keys of an unfinished sequence, in the view's `keys` |

## The argument

`Session::argument` is an `Argument`: `C-u` so many times, a minus sign, or a number. The
three commands that build it are core helpers, so that typing it never waits for Scheme.
Each only leaves the next argument (`Then::Argument`) and does nothing else: what the
command before did, which kills join and `C-l` goes round by, and the column that line
motions aim for, pass through it untouched.

While more may be added (`Argument::is_open`), the keymap `universal-argument` comes before
the minibuffer's and the global one. It holds the plain digits, `-` and `C-u`, so these can
be rebound like any key. A second `C-u` after digits closes the number.

Any other command takes the argument as it starts, whether or not it uses it. It is also
dropped by `C-g`, an undefined key and a file being opened. A script command's argument is
kept with it while it runs: a prompt it opens holds it for the command that receives the
answer, and a command it runs with `run-command!` is given it. So `C-u 3 M-x forward-char`
needs nothing from `execute-extended-command`.

Numbers stop at `LIMIT` (a million), and one command inserts at most a mebibyte by
repeating, since helpers run on the thread that serves every session. A counted motion
stops as soon as a step leads nowhere.

Scripts ask with `prefix-argument` (a number or `#f`) and `plain-prefix-argument?`.

## Recentring

`C-l` is Scheme. `show-cursor-at!` asks the core to put the cursor's line so far below the
top of the window; it replaces the usual scrolling that follows a command's outcome, which
would otherwise leave a window alone while the cursor is in view. `recentered!` and
`last-command-recentered` hold the step of the round in `Session::last`.

## Limits

- Lines are counted, not the rows that wrapped lines take, so in a client that wraps,
  "the middle" and "the bottom" are approximate.
- `C-y`, `M-y`, searching, transposing, changing case, saving and the prompt's keys take
  no argument.
- Deleting with an argument keeps nothing to be yanked.
- The command-line client shows the argument as it shows unfinished keys.

## Changing it

| To | Edit |
|---|---|
| Make a Rust helper count | `commands.rs`: `times`, `motion`, `insert_times` |
| Make a Scheme command count | Ask `(prefix-argument cx)` |
| Change which keys add to it | `commands.scm`, the `universal-argument` keymap |

Tests: `argument.rs` (how keys combine) and `vyne-script/tests/argument.rs` (counting
commands, prompts, the [mark ring](killing.md#the-mark) with two sessions, recentring).
