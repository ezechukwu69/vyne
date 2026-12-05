# Other programs

A program or an AI agent can work in a running Vyne: read buffers, edit them beside
you, run commands and evaluate Scheme. What it may do is what you grant it.

## Granting access

`M-x grant-outside-access` asks for the program's name and what it may do, and copies a
token. Give the token to the program in the `VYNE_TOKEN` environment variable. It is not
shown again.

| Permission | Allows |
|---|---|
| `read` | List commands and buffers, read their text |
| `edit` | Open files, edit buffers, undo its own edits |
| `run` | Run a command line as a [compilation](processes.md) |
| `eval` | Evaluate Scheme and run any command: everything |

A program with no token may only read. `M-x list-outside-access` says who has access,
`M-x revoke-outside-access` takes it back, and `M-x undo-outside-edits` undoes
everything a program edited, leaving what you typed. `M-x review-outside-edits` shows
every edit made, with the text taken out and put in.

## What stays yours

- Edits are not saved. A changed buffer is yours to look over and save.
- Without `eval`, Vyne's own settings, packages and state cannot be opened or read.
- Calls are limited to 50 at once and 10 a second after that.
- Every call is written to `outside.log` in Vyne's state directory: who, what kind and
  what it named (a buffer, a path, a command or a command line), never the text of
  buffers or the code of `eval`.

These permissions hold programs that use this API. They are not a sandbox: a program
you run as yourself can do what you can, by other means.

## From a shell

```bash
vyne call buffers
```

`vyne call` takes `commands`, `buffers`, `read BUFFER`, `open PATH`,
`edit BUFFER OLD NEW`, `undo`, `process LINE`, `run COMMAND [ANSWER...]` and
`eval CODE`. `edit` replaces the one place `OLD` is read. The answers of `run` fill the
command's prompts in turn. The exit status is not zero when a call is refused.
`--socket PATH`, before the rest, names the server.

## As an MCP server

`vyne mcp --editor` offers the same calls as tools on standard input and output. Vyne
must be running when the agent starts it.

## Setting up agents

```bash
vyne integrations install --editor
```

This writes a `vyne-editor` MCP server into the configuration of each agent found on
the machine: Claude Code (and Claude's desktop app), Codex, Gemini CLI, Copilot CLI,
Cursor, Amp and OpenCode. Not Goose, and not Aider, which has no MCP. It prints what it
changes; add `--dry-run` to only look. `--agent NAME` picks one, and `--scope project`
writes the current project's files instead, which hold the path of this machine's
`vyne`.

- `vyne integrations status --editor` says where it is set up and what each agent may do.
- `install` again repairs an entry, for example after `vyne` has moved.
- `vyne integrations uninstall --editor` takes the entries out again.

The [Board's entry](board.md) is separate and is left as it is.

Each agent may only read until you grant more: `M-x grant-outside-access`, with the
agent's name (`claude-code`, `codex`, `gemini`, `copilot`, `cursor`, `amp` or
`opencode`). No token goes into its configuration: `--as NAME` in the entry makes Vyne
look up the grant of that name. `M-x revoke-outside-access` takes it back.

For another client, run `vyne` with the arguments `mcp --editor` and set `VYNE_TOKEN`,
or add `--as NAME`.

## The protocol

A control connection sends `Outside { token, call }` and is answered with
`Outside { seq, ok, text }`: see `crates/vyne-protocol/src/outside.rs`. For what the
editor offers Scheme, see [For AI agents](agents.md).

## Limits

- The answer of `run`, `eval` and `process` is what the message area showed when the
  command ended. Work it started that goes on, such as a compilation, is not waited
  for; read its buffer.
- One connection makes one call at a time.
