# Compiling

Run a build, a test run or any other command without leaving Vyne, and go from each
error it prints to the place it names.

## Running a command

`C-x p c` asks for a command line, `make -k` at first and then the one you ran last, and
runs it in a shell. It runs in the [project](projects.md) of the buffer you are in, or
else in that buffer's directory; asked for in a compilation's output, where that command
ran, and in its place. The shell is `/bin/sh` unless the `compile-shell`
[setting](configuration.md) names another, by name or path, such as
`(set-setting! 'compile-shell "zsh")`.

What it prints appears as it comes, in its colours and those behind it, in the buffer
`*compilation*`, which opens in a [popup](display-rules.md#popups) at the bottom. While
a command still runs there, the next goes to `*2 compilation*`, then `*3 compilation*`,
and so on, so that several run at once. A last line says how it ended:
finished, an exit code or a signal. A message says the same.

Each place named in the output, a file with its line and any column, is underlined, in
the [face](themes.md) `compile-place`.
**Click one, or press `RET` on its line**, to go there in another window.

In a compilation's output:

| Keys | Does |
|---|---|
| `RET`, or a click on a place | Go to the place named on this line, or for `RET` on the next that names one, in another window |
| `n` `p` | Move to the next or previous line that names a place |
| `g` | Run the command again |
| `k` | End it |
| `i` | Type a line for it to read, if it was started with `C-u` |
| `C-c C-d` | Tell it there is nothing more to read |
| `q` | Leave the buffer |

From any buffer, `M-g e` goes to the next error's place and `M-g E` to the one before,
in the compilation run last. `M-x recompile`, `M-x kill-compilation`,
`M-x compilation-send-input` and `M-x compilation-end-input` work anywhere too, on that
compilation.

## While it runs

- **You can keep working.** A command that prints faster than Vyne shows it is made to
  wait, so typing is not held up.
- The output stays where you are reading it. To follow its end, go there with `M->`.
- The last four megabytes or so are kept.
- Ending it ends everything it started: they are asked to end, and after a second made
  to. Killing the buffer and quitting Vyne end it too.
- Running another from its output ends it and runs there; from elsewhere, the other runs
  in a buffer of its own.
- The command is given nothing to read, so one that asks a question finds no answer,
  unless you start it with `C-u C-x p c`. Then `i` in its output asks for a line and
  gives it, and `C-c C-d` ends what it reads. It reads from a pipe, not a terminal, so
  a program that asks for a password may refuse, and one may hold its output until its
  input ends.

## Places in the output

Vyne finds the places named by the Rust compiler and Rust panics, Python tracebacks,
TypeScript's compiler, JavaScript stack traces, Dart's analyser, and anything that
writes `file:line:` or `file:line:column:`, such as C compilers, Go and search tools.
Teach it another with a regular expression whose first group is the file, the second the
line and a third, if wanted, the column:

```scheme
(define-error-pattern! "lua" "^lua: ([^:]+):([0-9]+):")
```

A file given without its full path is looked for in the directory the command ran in, or
in the one `make` says it went into (`make: Entering directory`), as `make -C` and
makefiles that run `make` in directories below do.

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

Colours beyond the sixteen a terminal names are drawn as the nearest of those, and a
bright colour behind text as the plain one. Clicking is in the graphical client only. A
tool other than `make` that names files from a directory it moved to itself is not
followed there. A program reads from a pipe, never a terminal.

[Every command and its keys](keys.md#compiling).
