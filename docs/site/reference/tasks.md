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
  (define-command "say-sum" "user" "Say a task's sum." "(say-sum cx)"
    (lambda (cx) (message! cx (car (command-data cx)))))
  (start-task! cx "sum" "say-sum" (lambda () (number->string (+ 1 2)))))
```
