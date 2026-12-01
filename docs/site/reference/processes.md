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

## `process-running?`

```scheme
(process-running? cx buffer)
```

Return whether a program started into the buffer of this name is still running, as the command began.

Example:

```scheme
(process-running? cx "*compilation*")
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

## `send-to-process!`

```scheme
(send-to-process! cx buffer text echo)
```

After the command ends and any program it starts has been, give the program writing into the buffer of this name this text to read. With echo true the text is added to the buffer too. A message says if none is running there, or if it was not started to read input.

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
