# Compiling

Run a build, a test run or any other command without leaving Vyne, and go from each
error it prints to the place it names.

## Running a command

`C-x p c` asks for a command line, `make -k` at first and then the one you ran last, and
runs it in a shell. It runs in the [project](projects.md) of the buffer you are in, or
else in that buffer's directory; asked for in `*compilation*`, where the last command
ran. The shell is `/bin/sh` unless the `compile-shell`
[setting](configuration.md) names another, by name or path, such as
`(set-setting! 'compile-shell "zsh")`.

What it prints appears as it comes, in its colours, in the buffer `*compilation*`, which
opens in a [popup](display-rules.md#popups) at the bottom. A last line says how it ended:
finished, an exit code or a signal. A message says the same.

Each place named in the output, a file with its line and any column, is underlined, in
the [face](themes.md) `compile-place`.
**Click one, or press `RET` on its line**, to go there in another window.

In `*compilation*`:

| Keys | Does |
|---|---|
| `RET`, or a click on a place | Go to the place named on this line, or for `RET` on the next that names one, in another window |
| `n` `p` | Move to the next or previous line that names a place |
| `g` | Run the command again |
| `k` | End it |
| `q` | Leave the buffer |

From any buffer, `M-g e` goes to the next error's place and `M-g E` to the one before.
`M-x recompile` and `M-x kill-compilation` work anywhere too.

## While it runs

- **You can keep working.** A command that prints faster than Vyne shows it is made to
  wait, so typing is not held up.
- The output stays where you are reading it. To follow its end, go there with `M->`.
- The last four megabytes or so are kept.
- Ending it ends everything it started: they are asked to end, and after a second made
  to. Killing the buffer and quitting Vyne end it too.
- Running another command ends the one still running.
- The command is given nothing to read, so one that asks a question finds no answer.

## Places in the output

Vyne finds the places named by the Rust compiler and Rust panics, Python tracebacks,
TypeScript's compiler, JavaScript stack traces, Dart's analyser, and anything that
writes `file:line:` or `file:line:column:`, such as C compilers, Go and search tools.
Teach it another with a regular expression whose first group is the file, the second the
line and a third, if wanted, the column:

```scheme
(define-error-pattern! "lua" "^lua: ([^:]+):([0-9]+):")
```

A file given without its full path is looked for in the directory the command ran in.

## Programs of your own

[Scheme](scheme.md) can run any program with its output in a buffer, signal it and end
it. [`start-process!`](reference/processes.md) names a command to run when it has ended,
and as output comes too if asked:

```scheme
(define-command "list-root" "processes" "List the root directory."
  "M-x l i s t - r o o t RET"
  (lambda (cx)
    (start-process! cx "*root*" (list "ls" "-l") "/" "" #f)
    (display-buffer cx "*root*")))
```

A program is run as it is named, without a shell. Start `/bin/sh` to have one.

## What is not there

One compilation runs at a time. Nothing can be typed to a program. Background colours and
colours beyond the sixteen a terminal names are left out. Clicking is in the graphical
client only. A tool that names files from a directory it moved to
itself, as `make` can, is not followed there.

[Every command and its keys](keys.md#compiling).
