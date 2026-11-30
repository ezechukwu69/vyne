# 0024: Markdown is rendered by a reader of Vyne's own

Date: 2026-11-30. Status: accepted.

## Context

Language servers write what they say of a symbol in Markdown. Shown as written, its marks
hide it: backslashes, fences, rules and link addresses. Several places show it (a popup, a
buffer, one line below the windows), and all want the same thing: text without marks, and
the faces to draw it with.

## Options

- **A Markdown crate**, such as `pulldown-cmark`: all of Markdown, and a new dependency.
- **The tree-sitter Markdown grammar**, which is built in already. It needs two parses,
  and turning its trees into text without marks is more code than reading what servers
  write.
- **A reader of the part servers write**: fences, headings, rules, lists, code, emphasis,
  links and escapes.

## Decision

The last, in `vyne-core/src/markdown.rs`. It gives plain text and stretches of it with
face names, so that no client reads Markdown. Blocks of code are coloured by the grammar
of the language they name. It was written against answers saved from `rust-analyzer`,
`gopls`, `clangd`, `typescript-language-server` and Dart's server.

## Consequences

- What it does not know, such as tables and quotes, is shown as written. A document that
  uses much of Markdown will want more of it, or the crate.
- Emphasis and code within a line must end on that line.
- Lines are kept where the source breaks them, so a copy of a buffer has the shape of what
  the server sent.
