<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: debugging

## `debug-adapters`

```scheme
(debug-adapters)
```

Return the names of the debug adapters declared.

Example:

```scheme
(debug-adapters)
```

## `debug-breakpoints`

```scheme
(debug-breakpoints cx)
```

Return the breakpoints as the command began, by file and line, each a list: the file's path, the line counted from one, the condition, the hit condition and the log message, each "" if not given. Their lines follow edits.

Example:

```scheme
(debug-breakpoints cx)
```

## `debug-exception-filters`

```scheme
(debug-exception-filters cx project)
```

Return the exception filters set for the project of this root.

Example:

```scheme
(debug-exception-filters cx "/tmp")
```

## `debug-focus!`

```scheme
(debug-focus! cx id)
```

After the command ends, make the debug session of a number the one its project has in focus, which commands act on, and have its events told to this session.

Example:

```scheme
(lambda (cx) (debug-focus! cx 1))
```

## `debug-focused`

```scheme
(debug-focused cx project)
```

Return the number of the debug session in focus in the project of this root, or #f if it has none.

Example:

```scheme
(debug-focused cx "/tmp")
```

## `debug-inline-values!`

```scheme
(debug-inline-values! on)
```

Say whether a stop shows the values of the local variables of the frame shown at the end of the lines up to the stop where their names are in the code, not its comments or strings, as x = 3, until the program runs on: #t, as at first, or #f.

Example:

```scheme
(debug-inline-values! #f)
```

## `debug-request!`

```scheme
(debug-request! cx id command arguments then)
```

After the command ends, send the debug session of a number a request: any command the adapter knows, its own custom ones too, with its arguments as JSON text ("" for none). Return the request's number. When the answer comes, the command named, if not empty, is run in this session once it is free, and command-data gives it the session's number, the command, "true" or "false" for success, the answer's body as JSON, or why it failed, and the request's number.

Example:

```scheme
(lambda (cx) (debug-request! cx (debug-focused cx "/tmp") "threads" "" ""))
```

## `debug-sessions`

```scheme
(debug-sessions cx)
```

Return the debug sessions as the command began, oldest first, each a list: its number, name, adapter, project, state ("starting", "running" or "stopped"), the thread it stopped in or #f, why it stopped, and the buffer its output goes to.

Example:

```scheme
(debug-sessions cx)
```

## `debug-set-breakpoints!`

```scheme
(debug-set-breakpoints! cx path breakpoints)
```

After the command ends, make these the breakpoints of the file at this full path, and send them to the debug sessions of its project. Each is a list of its line counted from one and, if wanted, a condition, a hit condition and a log message. An empty list takes them all away.

Example:

```scheme
(lambda (cx) (debug-set-breakpoints! cx "/tmp/main.rs" (list (list 3) (list 9 "x > 2"))))
```

## `debug-set-exception-filters!`

```scheme
(debug-set-exception-filters! cx project filters)
```

After the command ends, stop at the exceptions of these filters, named as the adapter names them (such as "raised" or "uncaught"), in the debug sessions of the project of this root, now and when they start.

Example:

```scheme
(lambda (cx) (debug-set-exception-filters! cx "/tmp" (list "uncaught")))
```

## `debug-start!`

```scheme
(debug-start! cx name adapter request arguments)
```

Start a debug session of this name in the project the command is in, with the adapter declared by this name, sending it "launch" or "attach" with these arguments in JSON. Return the session's number. Its output goes to the buffer \*debug name\*, and it becomes the session the project has in focus.

Example:

```scheme
(lambda (cx) (debug-start! cx "app" "lldb" "launch" "{\"program\": \"/tmp/app\"}"))
```

## `debug-stop!`

```scheme
(debug-stop! cx id)
```

After the command ends, end the debug session of a number: the adapter is asked to disconnect and end what it debugs, and after a second made to.

Example:

```scheme
(lambda (cx) (debug-stop! cx 1))
```

## `define-debug-adapter!`

```scheme
(define-debug-adapter! name command modes . options)
```

Declare a debug adapter, in place of any of this name: the command that runs it, talking on its standard input and output, or (list "tcp" host port) to connect to one already listening; the major modes it debugs; and, if wanted, a regular expression a file's path must match ("" for any) and the arguments, in JSON, of the configuration used where a project has none, in which ${workspaceFolder}, ${workspaceFolderBasename}, ${file}, ${fileBasename} and ${fileDirname} are filled in. Only your own Scheme declares adapters: a project's files never name a program to run.

Example:

```scheme
(define-debug-adapter! "lldb" (list "lldb-dap") (list "rust-mode" "c-mode") "" "{\"program\": \"${workspaceFolder}/target/debug/${workspaceFolderBasename}\"}")
```

## `define-debug-configuration!`

```scheme
(define-debug-configuration! project name adapter request arguments)
```

Offer a launch or attach configuration to debug-start in the project of this root, or in every project with "": its name, the adapter, "launch" or "attach", and the arguments the adapter is given, in JSON, with ${workspaceFolder} and the like filled in as for define-debug-adapter!. A project's .vyne-launch.json and .vscode/launch.json are offered as well.

Example:

```scheme
(define-debug-configuration! "" "Attach to 4711" "dart" "attach" "{\"vmServiceUri\": \"ws://127.0.0.1:4711/ws\"}")
```

## `flutter-reload-on-save!`

```scheme
(flutter-reload-on-save! on)
```

Say whether saving a Dart file hot reloads the Flutter apps being debugged in its project: #t, as at first, or #f.

Example:

```scheme
(flutter-reload-on-save! #f)
```
