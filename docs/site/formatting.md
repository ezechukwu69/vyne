# Formatting and linting

Vyne lays out and checks code with a [language server](language-servers.md) or with
external tools, which never hold up typing or saving.

## Trusting a project

A formatter or linter can run code that its configuration in a project names, so no
external tool runs until you allow it for that project. A command you give asks;
saving and pausing only say how to allow it. `M-x trust-project-tools` allows it, kept
between runs, and `M-x distrust-project-tools` takes that back. A file in no project
uses its own directory. This is apart from the [trust asked for debug launch
files](debugging.md#trusting-a-project): neither gives the other.

## Formatting

`C-c c f` (`format-buffer`) lays out the buffer, or the whole lines selected, with the
first of:

1. formatters you defined for the mode;
2. the language server serving the buffer;
3. the mode's default formatter, if the program is installed.

| Mode | Default |
|---|---|
| Rust | `rustfmt`, with the edition of the nearest `Cargo.toml` |
| Python | `ruff format` |
| Go | `gofmt` |
| Shell | `shfmt` |
| JavaScript, TypeScript, Vue, CSS, HTML, JSON, YAML, Markdown | `prettier` |

Only the lines that differ are changed, so the cursor stays put unless its own line
changed, and one undo takes it all back. If the text changed while the tool ran, its
result is dropped and a message says so.

Several tools run in order, each reading what the one before printed:

```scheme
(define-formatter! "python-mode"
  (list (list "ruff" "check" "--fix-only" "--stdin-filename" "{file}" "-")
        (list "ruff" "format" "--stdin-filename" "{file}" "-")))
```

Set `format-on-save` to `#t` to save, then format and save again. It can differ by mode
with `set-setting-for!`.

Tools run in the project's directory, so they read their own settings there
(`rustfmt.toml`, `pyproject.toml`, `.prettierrc` and the like). Vyne itself reads
[`.editorconfig`](syntax.md#editorconfig).

## Linting

Linters run on saving (`lint-on-save`, on by default), when you pause if
`lint-on-idle` is `#t`, and with `M-x lint-buffer`. What they find are diagnostics like
a language server's, named for the linter: `M-g n` and `M-g p` go between them. `M-x
lint-fix` applies what a linter can fix by itself.

| Mode | Default |
|---|---|
| Python | `ruff check` |
| Go | `gofmt -e` |
| Shell | `shellcheck` |

Rust is checked by rust-analyzer; to have it run Clippy, give it the setting
`{"check":{"command":"clippy"}}` (see [language servers](language-servers.md)).

Add or replace one with the program, a pattern whose four groups are line, column,
severity and message, and a program that mends the text, or an empty list:

```scheme
(define-linter! "sh-mode" "shellcheck" (list "shellcheck" "-f" "gcc" "-")
  "^-:(\\d+):(\\d+): (\\w+): (.*)$" (list))
```

A tool is ended after `tool-seconds` (20).

## Everything wrong

`C-c !` (`list-diagnostics`) opens a panel listing what servers and linters say of the
open buffers and of [files that are not open](language-servers.md#diagnostics), with its
source. It follows what they say while it is open. `RET` goes to a place, `n` and `p` move, `f` goes there
and formats, `.` goes there and offers the server's quick fixes, `g` reads the list
again and `q` closes it. The switches at the top hide errors, warnings or notes. Files are
grouped, with their lines in order.

`P` (or `M-x list-project-diagnostics`) asks the language servers for the diagnostics of the
**whole project** (LSP `workspace/diagnostic`), which arrive in the list as the servers
answer. A server that does not give them says so in the echo area.

## Limits

- Tools read the text on their input; one that only reads files is not supported.
- Tools are given and must print UTF-8, whatever charset the file is saved in.
- The list covers open buffers and the files a language server reports, which not every
  server does for files that are not open. Linters read open buffers only.
