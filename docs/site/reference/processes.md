<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: processes

## `define-error-pattern!`

```scheme
(define-error-pattern! name pattern)
```

Find places in the output of compile with a regular expression, and highlight them there, in place of any of this name. Its first group is the file, its second the line, counted from one, and a third, if there is one, the column. It is tried on each line, and the first pattern defined that fits a line counts.

Example:

```scheme
(define-error-pattern! "lua" "^lua: ([^:]+):([0-9]+):")
```

## `end-process-input!`

```scheme
(end-process-input! cx buffer)
```

After the command ends, tell the program writing into the buffer of this name that there is nothing more for it to read.

Example:

```scheme
(end-process-input! cx "*compilation*")
```

## `kill-process!`

```scheme
(kill-process! cx buffer)
```

After the command ends, end the program writing into the buffer of this name and all it started: they are asked to end, and after a second made to. A message says if none is running there.

Example:

```scheme
(kill-process! cx "*compilation*")
```

## `process-gpu-note`

```scheme
(process-gpu-note)
```

Return why per-process GPU use is not shown on this system.

Example:

```scheme
(process-gpu-note)
```

## `process-running?`

```scheme
(process-running? cx buffer)
```

Return whether a program started into the buffer of this name is still running, as the command began.

Example:

```scheme
(process-running? cx "*compilation*")
```

## `process-sample`

```scheme
(process-sample)
```

Read the processes Vyne has started, and what each started, once, from the system: only a process monitor that is open should call it. Returns a list of rows, each a list of texts: the number, the name (indented under what started it), CPU use in percent of one core (as a number, or n/a), memory in MiB, GPU (n/a: see process-gpu-note), the kind, what started it, what it is for, yes or no for whether it may be stopped, and what is lost if it is stopped or why not. An error says why the figures could not be read.

Example:

```scheme
(map (lambda (row) (car (cdr row))) (process-sample))
```

## `process-stop!`

```scheme
(process-stop! pid force)
```

Stop a process Vyne started: with force #f it is asked to end (and what it started, if it leads a group) and "asked" is returned; with force #t it is made to, "forced" is returned, which is refused unless it was asked at least three seconds ago and is still there. A process Vyne did not start, one that may never be stopped, and one whose number now belongs to another process are refused with an error. The caller should ask the user first: see process-stop-warning.

Example:

```scheme
(process-stop! 4242 #f)
```

## `process-stop-warning`

```scheme
(process-stop-warning pid)
```

Return what stopping the process of this number would take away from the interface, empty if nothing, or an error saying why it may not be stopped: Vyne did not start it, or it is one the interface cannot do without.

Example:

```scheme
(process-stop-warning 4242)
```

## `process-totals`

```scheme
(process-totals)
```

Return the sums of the latest process-sample as numbers: CPU use in tenths of a percent of one core, memory in KiB, the number of cores, and the number of processes.

Example:

```scheme
(car (process-totals))
```

## `run-compilation!`

```scheme
(run-compilation! cx command directory)
```

Run a command line in a directory, by the shell the compile-shell setting names, with its output shown in the buffer \*compilation\*, or if a command is still running there in \*2 compilation\* and so on. Run from such a buffer, it ends any command running there and runs in it. M-x recompile runs it again.

Example:

```scheme
(run-compilation! cx "echo hello" "/tmp")
```

## `run-compilation-then!`

```scheme
(run-compilation-then! cx command directory proceed)
```

Run a command line as run-compilation! does, and once it exits with 0, call proceed with a command's context. If it fails or is ended, proceed is not called.

Example:

```scheme
(run-compilation-then! cx "true" "/tmp" (lambda (cx) (message! cx "built")))
```

## `send-to-process!`

```scheme
(send-to-process! cx buffer text echo)
```

After the command ends and any program it starts has been, give the program writing into the buffer of this name this text to read. With echo true the text is added to the buffer too; in a terminal, which shows what the program makes of it, echo true has the text typed as keys instead of pasted. A message says if none is running there, or if it was not started to read input.

Example:

```scheme
(send-to-process! cx "*compilation*" "yes\n" #t)
```

## `signal-process!`

```scheme
(signal-process! cx buffer signal)
```

After the command ends, send a signal to the program writing into the buffer of this name and to all it started: "INT", "TERM", "KILL", "HUP", "QUIT", "STOP", "CONT", "USR1" or "USR2". A message says if none is running there.

Example:

```scheme
(signal-process! cx "*compilation*" "INT")
```

## `start-process!`

```scheme
(start-process! cx buffer command directory then follow)
```

After the command ends, run a program, given as a list of its name and arguments, in a directory given by its whole path. What it prints goes to the end of the buffer of this name, which only Vyne writes in, after any text set in this command; colours are kept. A program still writing into the buffer is ended first. The program reads nothing, and runs with all it starts in a group of its own. When it has ended, the command named, if the name is not empty, is run in this session once nothing else is going on there, and command-data gives it "ended", the buffer's name, then "exited" and the code, "signalled" and the signal's number, or "failed" and why. With follow true it is also run as output comes, given "output" and the buffer's name; read what is new with buffer-substring-of. A buffer keeps the last four megabytes or so.

Example:

```scheme
(begin
  (start-process! cx "*files*" (list "ls") "/" "" #f)
  (display-buffer cx "*files*"))
```

## `start-process-with-input!`

```scheme
(start-process-with-input! cx buffer command directory then follow)
```

As start-process!, but the program reads what send-to-process! gives it, until end-process-input! says there is no more. One that reads its input to the end waits until then.

Example:

```scheme
(begin
  (start-process-with-input! cx "*sorted*" (list "sort") "/" "" #f)
  (send-to-process! cx "*sorted*" "b\na\n" #f)
  (end-process-input! cx "*sorted*"))
```

## `start-terminal!`

```scheme
(start-terminal! cx buffer command directory then)
```

After the command ends, run a program on a terminal in the buffer of this name, which only Vyne writes in: its screen is shown in place of text, keys typed there go to it, and it may be a shell or a full-screen program. The command is a list of the program's name and arguments, the directory a whole path. When it has ended, the command named, if the name is not empty, is run as for start-process!. The escape key C-] makes the next key an editor key.

Example:

```scheme
(begin
  (start-terminal! cx "*terminal*" (list "/bin/sh") "/" "")
  (display-buffer cx "*terminal*"))
```

## `terminal-jump-prompt!`

```scheme
(terminal-jump-prompt! cx buffer forward)
```

After the command ends, scroll the terminal in the buffer of this name to the shell prompt before the one at the top of its view, or after it with forward true (to the live screen past the last). Prompts are the places the shell told the terminal of with OSC 133 \`A\`. A message says if the buffer is not a terminal.

Example:

```scheme
(terminal-jump-prompt! cx "*terminal*" #f)
```
