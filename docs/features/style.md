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

`set-face!` is a `StyleChange::Face`. The core's `Style` keeps the themes as declared and,
for use, each with the user's faces laid over it, so that a theme declared later has them
and taking one away brings back the theme's own.

`set-setting-for!` is data too (`Event::DeclareLocals`, `vyne-core/src/local.rs`), matched
as a view is made with the matchers of [display rules](display-rules.md). The core ranks
the rules that hold for a window's buffer and sends what differs as
`TextWindow::settings`; a client lays those over the global ones with
`Metrics::in_window`. Only settings in `LOCAL_NAMES` are accepted: none changes the size of
a character or a line, by which a client lays out all its windows.

## Faces

A face is a foreground, a background, a weight, a scale (hundredths of the editor's
size, 100 to 300; see `vyne_core::line_weight` for how it makes a line taller), and
bold, italic, underline and strike-through, each optional: what a face leaves out is that of the text beneath it.
The names are the design's, with three Vyne adds: two for [searching](search.md) and one for
[help](help.md)'s links, which the design has no colours for:

| Face | For | Colour |
|---|---|---|
| `isearch` | The current match | The design's `merge-theirs`, underlined |
| `lazy-highlight` | The other matches near it | The design's `merge-ours` |
| `link` | A name that leads to its help | The design's `info`, underlined |

[Spelling](spelling.md) adds `misspelling`, an underline in the colour of `warning`.
[Diffs](diffs.md) add `diff-heading`, drawn behind their headings in the design's
`surface`. [Language servers](language-servers.md) add `deprecated`, which strikes
through and has no colour.

These three are the project owner's to accept or change. A view names them in a window's
`highlights`. The other faces a client applies to what it draws as follows.

| Drawn | Faces |
|---|---|
| A text window | `text` on `bg`; the cursor's line `current-line`, as far as the setting `cursorline` says |
| Selections and the cursor | `selection`, `cursor` |
| A prompt and its candidates | on `menu`; what is asked in `prompt`; names in `text`, keys in `key`, notes in `subtle`; matches in `accent`; the chosen one on `menu-selected`, its note in `muted` |
| Icons beside candidates | the face the [design](../design/design-scheme.md#command-menu) gives each kind |
| What can follow a key | on `menu`: keys in `key`, `+prefix` in `keyword` |
| The title bar | `muted` on `surface` |
| The message area | `text` on `bg`, under a line of `border` |

Vyne also added four faces for the command menu, when the owner asked for a new look for
it, and put them in the design's colour table with the command menu's new layout. Their
colours are Vyne's choice, and the owner's to accept or change: `menu`, `menu-selected`,
`prompt` and `key`.

`tests/style.rs` in `vyne-script` holds the themes to the design: every colour equal to
its table, the two added faces equal to the colours above, and every contrast the design
requires, with the lowest it computed. A face the core names in a view must be in both
themes, which the same test holds.

## Settings

Those shipped are listed in [themes and settings](../site/themes.md#settings). The
server itself reads one, `candidate-rows`: how many of a prompt's candidates it sends,
held between 1 and 100. The rest are for clients.

## Checking values

`OWN` in `vyne-script/src/style.rs` lists each setting Vyne ships with the words or range
it takes, which are those clients draw within; a test holds it to `theme.scm`. A setting
not listed is a script's own: it takes anything of its kind and may differ by buffer,
which `buffer-setting` reads from `ScriptCall::locals`. A new setting of Vyne's needs a
row, and a name in `LOCAL_NAMES` if it may differ.

## Scrollbars and the prompt's place

The graphical client draws both from what a view already carries: a window's first line,
its rows and its buffer's line count (`status::scrollbar` in `vyne-client`). Nothing new
is sent. A prompt at the top keeps the message area at the bottom.

## Importing themes

`vyne-script/src/zed.scm` turns the text of a Zed theme file into Scheme that defines
themes, all in Scheme: Steel reads the JSON. What the file says reaches the code written
only as a theme's name made of letters, digits and dashes, as colours checked to be
hexadecimal and written anew, as weights from 100 to 900, and in comments of one line.
`%zed-faces` is the mapping; the [user page](../site/themes.md#importing-a-theme-from-zed)
shows it. Themes of Neovim and Emacs are programs and are not imported: popular themes
are to be built in instead (PLAN.md, M14).

## Adding a theme that ships with Vyne

The popular themes are in `vyne-script/src/themes.scm`: one `%palette-theme` call each,
with a colour for each of `%palette-roles`, which the helper turns into every face Vyne
Night has. Add a call there, a section to `docs/theme-notices.md` with the
source, commit, copyright line and licence read in its own repository, and its name to
`POPULAR` in `tests/style.rs`, which checks that it loads, applies and has a notice. A
theme of Vyne's own is a `derive-theme` after the two in `theme.scm`; `tests/style.rs`
holds only Vyne Night and Day to the design. Ship one only if its licence is compatible
with AGPL-3.0-or-later.

Themes outside Vyne need no change here: see [sharing themes as a
package](../site/themes.md#sharing-themes-as-a-package), which
`a_package_of_themes_adds_them` in `vyne-server/tests/packages.rs` covers.

## Limits

- A theme without `menu`, `menu-selected`, `prompt` or `key` is drawn with `raised`,
  `selection`, `accent` and `number` in their place.
- The [graphical client](gui.md) draws with the style. The command-line client declares
  none. `popup-radius` rounds only a floating popup.
- Themes and settings are one for the whole server, not per session.
- At most 100 themes, 1,000 faces in each, 1,000 settings, names of 100 bytes and text
  of 1,000 bytes. These keep the message well under the frame limit.
- A setting that names no theme there is leaves clients without one, without complaint.
- Setting values other than the three kinds, and per-language or per-buffer faces and
  settings, are M14's.

## Trying a theme

`preview-themes!` marks a prompt. After each event the core takes the selected candidate of
such a prompt and, while it names a theme, `Style::chosen` returns that theme for both
settings; a change sends every client the style anew. The preview is the same for all
sessions, as the settings that accepting it sets are. `derive-theme` joins face lists in
Scheme, which keeps each theme as it was declared.
