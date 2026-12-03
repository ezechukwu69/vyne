# Tasks: work beside the editor

A command runs to its end before the next one starts. For work that takes long, start a
task: it runs beside commands, and gives what it finds to another command when it is done.

```scheme
(define-command 'count-words 'user "Count the words of this buffer."
  "M-x count-words RET"
  (lambda (cx)
    ;; A task has no cx, so read what it needs now.
    (define text (buffer-substring cx 0 (buffer-size cx)))
    (start-task! cx "count-words" "counted-words"
                 (lambda () (number->string (length (split-whitespace text)))))))

(define-command 'counted-words 'user "Say what count-words found."
  "(start-task! cx \"words\" \"counted-words\" work)"
  (lambda (cx)
    (message! cx (string-append "Words: " (car (command-data cx))))))
```

[Run both](live.md), then press `M-x`, type `count-words` and press `RET`.

## Starting a task

```
(start-task! cx name command procedure)
```

| Part | Means |
|---|---|
| name | What messages call the task |
| command | The command that gets the result, written in Scheme |
| procedure | The work: a procedure of no arguments |

It returns the task's number. The procedure returns a string, a list of strings or
nothing. In the command that gets the result, `(command-data cx)` is the list of those
strings: one for a string, and none for nothing.

## When the result arrives

The command runs in the session that started the task, once you are free there: no other
command is running, no prompt, search or menu is open, and no key sequence is half typed.

It may change text, say a message and show a buffer:

```scheme
(define-command 'report-ready 'user "Show what a task wrote."
  "(start-task! cx \"report\" \"report-ready\" work)"
  (lambda (cx)
    (set-buffer-text! cx "*report*" (car (command-data cx)))
    (display-buffer cx "*report*")))
```

It never takes the keyboard from you. The buffer is shown in another window, as your
[display rules](display-rules.md) say, and the keyboard stays where it is. If there is no
other window to be had, a message says the buffer is ready. The command may not ask a
question, open a menu or a file, move between windows or run another command.

## Listing and cancelling

`(running-tasks)` is a list of the tasks waiting or running, each as its number and name.
`(cancel-task! cx number)` stops one, and its command is not run. This command stops them
all:

```scheme
(define-command 'cancel-tasks 'user "Stop every task." "M-x cancel-tasks RET"
  (lambda (cx)
    (for-each (lambda (task) (cancel-task! cx (car task))) (running-tasks))))
```

`C-g` stops the command you are waiting for, not tasks.

## When a task fails

A message gives the task's name and the error, and its command is not run.

## Limits

- Three tasks run at a time. Others wait their turn, up to 100 in all.
- Scheme code stops as soon as it is cancelled. A task inside one long function of Vyne's
  or of Scheme's own stops when that function returns.
- A task shares every definition with your commands. If both change the same variable,
  their steps can be mixed, and there are no locks to prevent it.
- A task that makes much garbage can hold up commands written in Scheme while it is
  cleared away. Typing does not wait.
- Tasks cannot read buffers while they run, report progress or run programs through Vyne.
  To feed an open prompt, give it a [source](prompts.md#candidates-found-as-you-type).
- Tasks end with the server. If you leave before a task ends, its command is not run.
- Tasks are new, and the threads under them are the least proven part of Vyne's Scheme.
  Save your work.

## Asking a web server

`http-request!` is a task that asks for a URL, so that a script needs no `curl`. When the
answer is in, the command you name runs with `"ok"`, the status, the body's encoding
(`"text"`, or `"base64"` if the body is not UTF-8), the body, then each header's name and
value; or with `"error"` and the reason.

```scheme
(define-command 'show-reply 'user "Say what the server answered."
  "(http-request! cx \"GET\" url (list) \"\" \"show-reply\")"
  (lambda (cx)
    (message! cx (string-join (take (command-data cx) 2) " "))))

(http-request! cx "GET" "http://127.0.0.1:8080/" (list) "" "show-reply")
```

What it refuses, and why:

- Any address but `https://`, and `http://` to `localhost`, `127.0.0.1` and `[::1]`: so
  nothing travels unprotected and nothing but a web address is opened (no `file:`).
- A redirect to such an address, from `https` to `http`, or more than five of them.
  A redirect to another host carries only the `Accept`, `Accept-Language` and
  `Content-Type` headers, never a key.
- A response over 8 MB, or a request that takes over 30 seconds. `http-request`, which
  `http-request!` calls, takes `"timeout"` (most 120 seconds) and `"max-bytes"` (most
  64 MB) in a hash.
- Waiting in a command: `http-request` is an error outside a task.

No cookies are kept and no proxy is used. An error never shows a header's value. While it
runs, a request is listed in the [process monitor](process-monitor.md) by method and
host.
