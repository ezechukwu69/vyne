# Themes and settings

How the colours, fonts and sizes clients draw with are defined, kept and sent. For users,
see [themes and settings](../site/themes.md).

Views name what is on screen and never say what it looks like. That is said once, as
**themes** of named **faces** and as **settings**, written in Scheme and sent to each
client that can use them. The values are the owner's
[design scheme](../design/design-scheme.md).

## Parts

| Part | Where |
|---|---|
| The shipped themes and settings, and the Scheme functions | `vyne-script/src/theme.scm` |
| Checking what Scheme declares | `vyne-script/src/style.rs` |
| What is in force | `vyne-core/src/style.rs`, `Editor::style` |
| The message, and what a client declares | `vyne-protocol/src/message.rs` |
| Sending it | `vyne-server`: `view.rs`, `server.rs`, `outbox.rs` |

## From Scheme to a client

1. `define-theme`, `define-setting` and `set-setting!` check their arguments in the
   script runtime, which keeps each setting's value so that `setting` can answer and
   `set-setting!` can refuse a name there is not or a value of another kind.
2. Like commands and keys, changes are reported once the code that made them has run, as
   `Event::Restyle`. The core keeps them and, only if something is now different, says
   `Effect::Restyled`.
3. The server sends a client that declared `Capabilities::style` a
   `ServerMessage::Style` after its welcome, ahead of the first view, and after each
   change. It holds the whole of the themes chosen for a light and a dark appearance,
   and every setting. A client that did not declare it is never sent one, so one built
   before the message existed goes on working.
4. A client that reads slowly keeps only the latest, in the place of the one it
   replaces.

The client picks the light or the dark theme by the system's appearance. The server does
not know it.

A script command that fails still reports what it changed before it failed, as it does
for commands and keys. An engine rebuilt after a panic declares the shipped values
again, which undoes a user's changes, as it forgets their commands.

## Faces

A face is a foreground, a background, and bold, italic and underline, each optional: what
a face leaves out is that of the text beneath it. The names are the design's, with two Vyne
adds for [searching](search.md), which the design has no colours for:

| Face | For | Colour |
|---|---|---|
| `isearch` | The current match | The design's `merge-theirs`, underlined |
| `lazy-highlight` | The other matches near it | The design's `merge-ours` |

These two are the project owner's to accept or change. A view names them in a window's
`highlights`. The other faces a client applies to what it draws as follows.

| Drawn | Faces |
|---|---|
| A text window | `text` on `bg`; the cursor's line `current-line` |
| Selections and the cursor | `selection`, `cursor` |
| A prompt and its candidates | on `raised`, notes in `muted`, the chosen one `selection` |
| The message area | `text` on `bg`, under a line of `border` |

`tests/style.rs` in `vyne-script` holds the themes to the design: every colour equal to
its table, the two added faces equal to the colours above, and every contrast the design
requires, with the lowest it computed. A face the core names in a view must be in both
themes, which the same test holds.

## Settings

Those shipped are listed in [themes and settings](../site/themes.md#settings). The
server itself reads one, `candidate-rows`: how many of a prompt's candidates it sends,
held between 1 and 100. The rest are for clients.

## Limits

- No client draws with a style yet. The command-line client declares none.
- Themes and settings are one for the whole server, not per session.
- At most 100 themes, 1,000 faces in each, 1,000 settings, names of 100 bytes and text
  of 1,000 bytes. These keep the message well under the frame limit.
- A setting that names no theme there is leaves clients without one, without complaint.
- Setting values other than the three kinds, and per-language or per-buffer faces and
  settings, are M14's.
