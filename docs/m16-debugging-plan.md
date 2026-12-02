# M16 — Debugging: design

Date: 2026-12-01. Built ahead of M26 at the owner's request. Decisions taken here are the
agent's, reported to the owner, as the owner prefers.

## Shape

```
Scheme (debug.scm package)            core (vyne-core editor/debug.rs)        server (vyne-server dap.rs)
  commands, panels, hooks   --Action-->  registry, breakpoints   --Effect-->   adapter links, framing,
  json via string->jsexpr   <--tell/hook-- focus, routing        <--Event---   seq correlation, handshake
```

Critical logic is Rust: framing, request/response correlation, the start-up handshake,
reverse requests, process lifecycle, breakpoints that follow edits, routing of events to
the right session. What the user sees is Scheme over M20 panels.

## Transport (server, `dap.rs`)

- Same `Content-Length` framing as language servers: `lsp::read` is shared, not copied.
- Two ways to reach an adapter: **launch** a command on stdin/stdout (in its own process
  group, so `flutter debug-adapter` takes `flutter run` and the app down with it), or
  **connect** to `host:port` over TCP (an adapter started elsewhere, on another machine
  or by hand). Both are opened on a thread of their own, never on the core thread.
- Each link has a bounded write queue and a reader thread; the server numbers every
  outgoing `seq` and keeps `seq -> token` so a response (`request_seq`) reaches the
  request that caused it.
- Handshake in Rust: `initialize`, then on its response the `launch` or `attach`
  request (its answer is not waited for); on the `initialized` event the server sends
  `setBreakpoints` for each file with breakpoints, `setExceptionBreakpoints`, then
  `configurationDone`.
- Reverse requests (`runInTerminal`, `startDebugging`) are always answered, with
  `success: false` for now, so an adapter never hangs on Vyne.
- Stop: `disconnect` with `terminateDebuggee`, then the process group is ended after a
  second.
- What the core needs is lifted out of the JSON in Rust (stopped thread and reason,
  output text and category); bodies reach Scheme as JSON text.

## Registry (core, `editor/debug.rs`)

- A debug session has a number, a name, its adapter, its **project root**, a state
  (`starting`, `running`, `stopped` with thread and reason, `ended`), its output buffer
  `*debug <name>*`, and the client session it answers to.
- Keyed by number; each project has a **focused** session. Commands act on the focused
  session of the buffer's project unless given a number. Two projects run their own
  adapters side by side; one project may run several (a Flutter app and its backend).
- Sessions live in the server. A client that leaves does not end them; replies go to
  the session that asked, and events to the session that last started, focused, asked
  or stopped it, else to any that is open, which then owns them.
- Output goes straight into the output buffer in Rust, paced like M7 processes, and is
  not handed to Scheme, so a program that floods holds up nothing.
- Scripts read a snapshot of the registry with each call (`ScriptCall::debug`).

## Breakpoints (core)

- Kept by file: line, condition, hit condition, log message. While a file is open they
  are anchored to byte offsets that edits move.
- They follow edits as they are made, are drawn as gutter marks (owner `debug`), are
  saved in Vyne's state for the project, and are sent again to the project's running
  sessions when their file is saved. `setBreakpoints` replaces a file's whole list.
- Exception breakpoints are filter names per project, sent at start and when changed.

## Scheme API

| Function | Does |
|---|---|
| `define-debug-adapter!` name command modes [pattern defaults] | Registers an adapter: a command to launch, or `(list "tcp" host port)` to connect. Only user Scheme declares programs. |
| `debug-start!` cx name adapter request arguments | Starts a session in the command's project; returns its number |
| `debug-request!` cx id command arguments then | Sends any request, custom ones too; `then` is told `id command success body token` |
| `debug-stop!`, `debug-focus!`, `debug-sessions`, `debug-focused` | Lifecycle, focus and the registry |
| `debug-set-breakpoints!`, `debug-breakpoints`, `debug-set-exception-filters!` | Breakpoints |
| `define-debug-configuration!` | A configuration in Scheme, for one project or all |

Hook: `debug-event-hook` (data: id, event, body JSON) for every event but output, and
`ended` when a session ends. Any hook (such as `file-saved-hook`) may call
`debug-request!`, so a hook can send an adapter any request, and get its answer later
as a command.

## Per-project configurations

- `.vyne-launch.json` at the project root, in VS Code's `launch.json` shape
  (`configurations: [{name, type, request, ...}]`); `.vscode/launch.json` is read too,
  with comments and trailing commas taken out. `type` names an adapter you declared;
  the rest is passed as the launch or attach arguments, with `${workspaceFolder}`,
  `${file}` and `${fileDirname}` filled in.
- A project's file cannot name an adapter's program (decisions 0020 and 0022): only your
  own Scheme declares adapters. Launching runs the project's code, so nothing starts
  until you choose a configuration by name.

## UI on M20

`debug.scm` (built in, loaded with Vyne; it moves to a package with M8/M26) opens one panel per project: sessions (focus by `RET`), threads and stack of
the focused session, variables as a tree filled on expand, watches, breakpoints. The
debug console is a buffer whose input line sends `evaluate`. Keys under `C-c d`, plus
`F5`, `F9`, `F10`, `F11`, `S-F11`.

## Flutter hot reload on save

Shipped in `debug.scm`: on `file-saved-hook`, for a `.dart` file, send `hotReload` with
`{"reason": "save"}` to each running session of adapter `flutter` in the file's project.
Source: Flutter SDK `packages/flutter_tools/lib/src/debug_adapters/flutter_adapter.dart`,
whose `customRequest` handles `hotReload` and `hotRestart` (argument `reason`, "manual"
or "save"; README in the same directory). The adapter starts with
`flutter debug-adapter`, on stdin and stdout.

## Not in this round

- Child sessions through `startDebugging` (js-debug needs them): refused for now.
- `runInTerminal`: refused; adapters then run the program themselves.
- Inline values and debug lenses (M31) wait on this landing.
