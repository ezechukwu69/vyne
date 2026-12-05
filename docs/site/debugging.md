# Debugging

Vyne debugs programs through the Debug Adapter Protocol, the one VS Code uses: a *debug
adapter* is a program that knows how to debug one language, and Vyne talks to it. Several
can run at once, in one project or in several, and Scheme can send any of them any
request, as the Flutter hot reload on save below does.

Vyne installs no adapter. Those it knows of are declared, and run only once you start
one:

| Adapter | Command | Major modes |
|---|---|---|
| `lldb` | `lldb-dap` (comes with LLVM; on macOS, if it is not on your `PATH`, Vyne asks `xcrun -f lldb-dap` for the copy in Xcode, once) | `rust-mode`, `c-mode`, `c++-mode` |
| `python` | `python3 -m debugpy.adapter` (`pip install debugpy`) | `python-mode` |
| `dart` | `dart debug_adapter` | `dart-mode` |
| `flutter` | `flutter debug-adapter` | `dart-mode` |

## Starting

`C-c d d` (`debug-start`) offers the configurations of the project you are in, and
starts the one you choose:

1. those in the project's `.vyne-launch.json`, then in `.vscode/launch.json`;
2. those declared with `define-debug-configuration!`;
3. one for each adapter of the buffer's major mode, such as `lldb: default`.

A configuration file has VS Code's shape. Comments and a comma after the last item are
allowed, as VS Code allows them:

```json
{
  "configurations": [
    // "type" names an adapter; the rest is given to it.
    // "vyneBuild" is run first, as a compilation; only its success starts the session.
    {"name": "server", "type": "lldb", "request": "launch", "vyneBuild": "cargo build",
     "program": "${workspaceFolder}/target/debug/server", "args": ["--port", "8080"]},
    {"name": "app", "type": "flutter", "request": "launch", "program": "lib/main.dart"}
  ]
}
```

`${workspaceFolder}`, `${workspaceFolderBasename}`, `${file}`, `${fileBasename}` and
`${fileDirname}` are filled in. `type` names an adapter you or Vyne declared: a
project's file never names a program for Vyne to run. Starting a configuration runs the
project's own code, so nothing starts until you choose one.

### Trusting a project

A configuration from a project's own file can name a command line (`vyneBuild`) and a
program to run, and the project may be someone else's. The first time you choose one in a
project, Vyne asks `Trust the project NAME to run what it configures?`, showing the file
and the configuration (it may be cut off: read the file before agreeing).

- `no`, which `RET` alone chooses, runs nothing. Choosing a configuration again asks again.
- `yes` starts it, and remembers the project by its directory: its configurations then
  start unasked, also after the files change, until you take that back.

`M-x project-revoke-trust` takes it back for the project of the current buffer, as does
`M-x project-forget-project`. Configurations you declare in Scheme are not asked about.
This does not cover what you type yourself (`compile`, `project-run-command`), nor what a
[language server](language-servers.md#safety) runs of a project it reads, such as build
scripts: turn those off for a project you do not trust.

The adapter's output, and the program's, goes to the buffer `*debug name*`; `C-c d o`
shows the one in focus.

### From a code lens

`rust-analyzer` puts a `Debug` lens above each test and `main`, as it does `Run`;
`C-c c l` on its line (or a click) builds that test or binary with cargo, as a
[compilation](processes.md), and if the build succeeds starts it under the `lldb`
adapter, with the test's name and the arguments, directory and environment the lens
names. Nothing starts if the build fails. The session is called by the lens's label, and
`C-c d R` starts the program again without building it.

## Several at once

Each session belongs to the project it was started in, and each project has one in
focus: the last started, or the one you choose with `C-c d s` (`debug-switch-session`).
Commands act on the session in focus of the project you are in. Start a Flutter app and
then its backend, and both run, each with its own threads, stack, output and
breakpoints sent to it; switch between them with `C-c d s`. Two projects each have their
own sessions, and stepping in one does nothing to the other.

Sessions live in the Vyne server: closing the window leaves them running, and a window
that attaches again finds them.

## Attaching to a running adapter

`C-c d c` (`debug-connect`) asks for an adapter's name and `host:port`, and attaches to
an adapter already listening there, on this machine or another one: `dart
debug_adapter` on a server, or one started inside a container. To always reach an
adapter so, declare it with `(list "tcp" host port)` as its command (below).

## Stepping and breakpoints

| Keys | Command | Does |
|---|---|---|
| `C-c d d` | `debug-start` | Choose a configuration and start it |
| `C-c d c` | `debug-connect` | Attach to an adapter at a host and port |
| `C-c d R` | `debug-restart` | Stop, and start what this project ran last again |
| `C-c d q` | `debug-stop` | End the session in focus |
| `C-c d SPC` | `debug-continue` | Run on |
| `C-c d P` | `debug-pause` | Pause |
| `C-c d n` | `debug-next` | Step over |
| `C-c d i` | `debug-step-in` | Step into |
| `C-c d u` | `debug-step-out` | Step out |
| `C-c d b` | `debug-toggle-breakpoint` | Put a breakpoint on this line, or take it away |
| `C-c d B` | `debug-conditional-breakpoint` | One that stops only where an expression holds |
| `C-c d l` | `debug-log-point` | One that prints a message, `{x}` filled in, and goes on |
| `C-c d e` | `debug-exception-breakpoints` | The exceptions to stop at, as the adapter names them |
| `C-c d s` | `debug-switch-session` | Choose the session in focus |
| `C-c d t` | `debug-switch-thread` | Choose the thread whose stack is shown and which steps act on, until the session stops again |
| `C-c d w` | `debug-add-watch` | Watch an expression |
| `C-c d :` | `debug-evaluate` | Evaluate an expression where the program stopped |
| `C-c d C` | `debug-console` | Type one expression after another at `Debug>`, kept with their values in `*debug console name*`; `C-g` ends it |
| `C-c d p` | `debug-panel` | Show the panel |
| `C-c d o` | `debug-output` | Show the output |
| `C-c d r` | `flutter-hot-reload` | Hot reload this project's Flutter apps |
| `C-c d S` | `flutter-hot-restart` | Hot restart them |

Vyne has no function keys yet, so `F5` and the like are not bound.

Breakpoints show in the gutter: `●` plain, `◐` with a condition, `◆` a log point. They
move with the lines they are on as you edit, are sent again to the project's sessions
when the file is saved, and are kept for the next time Vyne runs, with the project the file is in
(`project-data` under `debug-breakpoints`, see [Projects](reference/projects.md)). A file in no
project has its breakpoints for this run only. Forgetting a project forgets its breakpoints.

When a session stops, Vyne shows the place, and the panel (`C-c d p`, a sidebar to the right of the code) shows the
project's sessions, the stack, the variables of the frame (open a row to see what is
in it), the watches and the breakpoints. `RET` on a session puts it in focus, on a frame
goes there, and on a breakpoint goes to it. In a terminal the panel is drawn in cells,
worked by the same keys.

## Inline values

A stop also writes the values of the frame's local variables in the source itself, in a
muted face at the end of each line, within 25 lines either side of the stop, where a
variable's name is a word of its own: `let total = a + b;  a = 3  b = 4`. A value is cut at
40 characters and a line's note at 300. They are asked for on every stop, with or without
the panel, and go as soon as the program runs on (continue, step, pause) or the session
ends; choosing another frame in the panel shows that frame's. Turn them off with:

```scheme
(debug-inline-values! #f)
```

## Flutter: hot reload on save

Saving a Dart file hot reloads every Flutter app being debugged in its project. Vyne
sends the Flutter adapter its own request, `hotReload`, with `reason` `"save"`, as the
Flutter SDK's adapter (`packages/flutter_tools/lib/src/debug_adapters/flutter_adapter.dart`)
names it. `C-c d r` reloads by hand and `C-c d S` restarts, losing the app's state. Turn
the reload on save off with:

```scheme
(flutter-reload-on-save! #f)
```

This is a hook like any other, written with the functions below. Its core, in
`crates/vyne-script/src/debug.scm`, comes to:

```scheme
(add-hook! "file-saved-hook" "my-flutter-reload"
  (lambda (cx)
    (define path (buffer-path cx))
    (when (and path (ends-with? path ".dart"))
      (for-each (lambda (one)
                  (when (and (equal? (list-ref one 2) "flutter")
                             (equal? (list-ref one 3) (current-project cx)))
                    (debug-request! cx (car one) "hotReload" "{\"reason\": \"save\"}" "")))
                (debug-sessions cx)))))
```

## Your own adapters

`define-debug-adapter!` declares an adapter: its name, its command, the major modes it
debugs and, if wanted, a pattern of file names (`""` for any) and the arguments of the
configuration offered when a project has none:

```scheme
(define-debug-adapter! "go" (list "dlv" "dap") (list "go-mode") ""
  "{\"name\": \"This package\", \"type\": \"go\", \"request\": \"launch\", \"mode\": \"debug\", \"program\": \"${fileDirname}\"}")

;; One already listening, here or on another machine.
(define-debug-adapter! "remote-dart" (list "tcp" "10.0.0.5" 4711) (list "dart-mode"))
```

An adapter that talks on its standard input and output is launched in the project's
directory. One that only listens on a port is reached with `(list "tcp" host port)`;
start it yourself first. Declaring a name again replaces it, and `(debug-adapters)` lists
the names.

`define-debug-configuration!` adds a configuration in Scheme, for one project or, with
`""`, for every one:

```scheme
(define-debug-configuration! "" "Attach to 4711" "dart" "attach"
  "{\"vmServiceUri\": \"ws://127.0.0.1:4711/ws\"}")
```

## Hooks and requests

Every function is in [the reference](reference/debugging.md). What a hook or command
needs:

- `(debug-sessions cx)`: each session's number, name, adapter, project, state, the thread
  it stopped in, why, and its output buffer.
- `(debug-focused cx root)`: the session in focus in a project.
- `(debug-request! cx id command arguments then)`: send any request, the adapter's own
  custom ones too, with its arguments as JSON text. The answer comes later: the command
  named by `then` is run, and `command-data` gives it the session, the command, `"true"`
  or `"false"`, the body as JSON (or why it failed) and the request's number. Give `""`
  to ignore the answer.
- `debug-event-hook`: runs for each event of a session but its output, and when it ends.
  `hook-data` gives the session's number, the event's name (`"stopped"`, `"ended"`,
  `"flutter.appStarted"` and so on) and its body as JSON.

```scheme
(define-command "show-threads" "user" "Say the threads of the session in focus." "C-c z t"
  (lambda (cx)
    (define data (command-data cx))
    (if (pair? data)
        (message! cx (list-ref data 3))
        (debug-request! cx (debug-focused cx (current-project cx)) "threads" "" "show-threads"))))

(add-hook! "debug-event-hook" "say-stops"
  (lambda (cx)
    (when (equal? (list-ref (hook-data cx) 1) "stopped")
      (message! cx "Stopped"))))
```

`string->jsexpr` reads a body: objects become tables with symbols for names, arrays
lists, and numbers have a fraction (`1.0`).

## What is not done yet

- Adapters that start child sessions (`startDebugging`, as VS Code's JavaScript debugger
  does) are told Vyne cannot, and so are those that ask Vyne to run the program in a
  terminal (`runInTerminal`): they run it themselves where they can.
- An adapter's standard error is not kept.
