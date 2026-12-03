<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: tasks

## `cancel-task!`

```scheme
(cancel-task! cx id)
```

Stop a task, whose command is then not run. Return #t, or #f if there is no waiting or running task of the number. Scheme code stops at once; a task inside a long function of Vyne's stops when that returns. Only a command can cancel a task, not a task.

Example:

```scheme
(cancel-task! cx 1)
```

## `http-request`

```scheme
(http-request method url headers body options)
```

Ask for a URL and return the list (status headers body encoding): the status number; the headers, a list of (name value) lists with lowercased names; the body; and the body's encoding, "text", or "base64" when the bytes are not UTF-8 text. method is GET, HEAD, POST, PUT, PATCH or DELETE; headers is a list of (name value) lists; body is a string ("" for none); options is a hash that may hold "timeout" (seconds, default 30, at most 120, connect included) and "max-bytes" (the body's size, default 8 MB, at most 64 MB; a larger response is an error, never cut short). Only https URLs are asked, and http only to localhost, 127.0.0.1 and \[::1]; a redirect to anything else, or from https to http, is refused, at most 5 are followed, and a redirect to another host carries only the Accept, Accept-Language and Content-Type headers. No cookies are kept, no proxy is used, and an error never holds a header's value. It waits for the network, so it is an error in a command: call it in a task, or use http-request!.

Example:

```scheme
(start-task! cx "get" "say-reply" (lambda () (list (caddr (http-request "GET" "http://127.0.0.1:8080/" (list (list "accept" "text/plain")) "" (hash))))))
```

## `http-request!`

```scheme
(http-request! cx method url headers body then)
```

Start a task that asks as http-request does, with no options, and then run the command named then, which must be one written in Scheme, with command-data holding strings: "ok", the status, the body's encoding ("text" or "base64"), the body, then each header's name and value one after another; or "error" and the reason, which never holds a header's value. Return the task's number, which cancel-task! stops.

Example:

```scheme
(begin
  (define-command 'say-reply 'user "Say a reply's status." "(say-reply cx)"
    (lambda (cx) (message! cx (string-join (take (command-data cx) 2) " "))))
  (http-request! cx "GET" "http://127.0.0.1:8080/" (list) "" "say-reply"))
```

## `running-tasks`

```scheme
(running-tasks)
```

Return the tasks waiting or running, in the order started, each as a list of its number and name.

Example:

```scheme
(running-tasks)
```

## `start-task!`

```scheme
(start-task! cx name command procedure)
```

Run a procedure of no arguments beside the editor, and return the task's number. The name is what messages call it. The procedure returns a string, a list of strings or nothing; when it has, the command named, which must be one written in Scheme, is run in this session, once nothing else is going on there, and command-data gives it the strings. That command may change text and show a buffer, which never takes the keyboard; it may not ask, open a menu or a file, move between windows or run another command. The procedure has no command context: read what it needs first. Three tasks run at a time and the others wait. A task that fails is said so, and its command is not run.

Example:

```scheme
(begin
  (define-command 'say-sum 'user "Say a task's sum." "(say-sum cx)"
    (lambda (cx) (message! cx (car (command-data cx)))))
  (start-task! cx "sum" "say-sum" (lambda () (number->string (+ 1 2)))))
```
