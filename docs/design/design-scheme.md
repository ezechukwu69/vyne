# Vyne design scheme

Status: agreed direction, 2026-11-28; modernised on 2026-11-29 at the project owner's
request, keeping the structure. The colours and the sizes of text, rows, popups and the
status line, and of borders, are in Vyne's [themes and settings](../features/style.md), which the
[basic graphical client](../features/gui.md) draws with. The outlined tabs, the inset
command menu with rounded rows and keycaps, and the status line's labels have been
drawn since 2026-12-01 or before, and checked in drawn images. The project owner has not yet checked the client's screens against the design. The
design, a set of screens titled "Vyne — modern redesign" after the owner's "Vyne —
initial editor look", is the reference ([plan, section 1.10](../../PLAN.md)). It is kept
privately by the owner; this page records its values so that the repository is enough to
build from. When the two differ, the design is right and this page needs updating.

M14 makes every value configurable, M18 builds the status line, tab line and
workspaces, and M2 builds the command menu.

## Screens in the design

| Screens | Milestone |
|---|---|
| Editing, in both themes; first launch with no configuration | M24 |
| `M-x` command menu | M2 |
| Git status and staging, log and diff, commit, branches, worktrees, commit and push menus | M9 |
| Merge editor, rebase, cherry-pick, conflicts, leftover markers, use as `git mergetool`, Jujutsu | M9 |
| Forge setup and sign-in, topics, review and suggestions, notifications, offline and failure states | M21 |

The design has no screen for the workspace bar, the embedded terminal (M22) or remote
files (M23). Design those from the faces and sizes below and show the owner first.

Vyne Board (M35, M39, M40; approved 2026-12-02) is designed that way in
[board.md](board.md), and drawn on the design canvas's Agents page.

On first launch the window shows the `*scratch*` buffer in Scheme mode, and the message
area says: `C-x C-c disconnects this client. The server keeps running.` (The owner has
since asked for the server to quit with its last client unless
[kept](../site/running.md#coming-back), so the message needs rewording when it is built.)

## Principles

1. **Text first.** Chrome is quiet and flat; the buffer has the most contrast.
2. **Keyboard first.** Everything is reachable without a pointer, and focus is always
   visible.
3. **One interface for asking and choosing.** The command menu at the bottom serves
   every question, search and selection, in the style of Vertico. No modal dialogs.
4. **One model, two clients.** Every element is described by faces and layout that the
   GUI and the terminal can both draw.
5. **Colour is never the only signal.** Diagnostics, changes and modes also have a
   symbol or a word.
6. **Nothing hard-coded.** Clients read named faces and settings.

## Layout

```
┌────────────────────────────────────────────────────────────────────┐
│ ❬1 vyne❭  2 dotfiles  3 notes                      workspace bar   │
├──────────────────────────────────┬─────────────────────────────────┤
│ main.rs ●  lib.rs  Cargo.toml    │ PLAN.md           tab line      │
│  12 │ fn main() {                │  1 │ # Vyne project plan        │
│  13 │     run();█                │  2 │                            │
│  14 │ }                          │  3 │ Source of requirements     │
│ NORMAL  vyne/src/main.rs ●   ⎇ … │ PLAN.md        status line      │
├──────────────────────────────────┴─────────────────────────────────┤
│ M-x ope▌                                            3/128          │
│ ▸ open-file          C-x C-f   file     Open a file in this window │
│   open-project       C-x p p   project  Switch to a project        │
│   open-recent                  file     Open a recent file         │
└────────────────────────────────────────────────────────────────────┘
```

| Region | Scope | Notes |
|---|---|---|
| Workspace bar | Session | Hidden when there is one workspace |
| Tab line | Window | Buffers belonging to that window; scrolls when full |
| Text area | Window | Gutter: line numbers, diagnostics, version control marks |
| Status line | Window | Unfocused windows use `muted` text on `surface` |
| Minibuffer and command menu | Frame | At the bottom; grows upward, up to 10 entries |
| Key hints | Frame | At the bottom, after a pause in a key sequence: what can follow, in columns |
| Popups | Near the cursor | Completion and documentation, on `raised` with a `border` |

## Status line

Segments are Scheme functions placed on the left or right. Each has a priority; when
space runs out, the lowest priority is shortened and then dropped.

| Side | Segment | Priority | Example |
|---|---|---|---|
| Left | Editing state (Evil, Helix) | 1 | `NORMAL` |
| Left | Buffer name and modified mark | 1 | `src/main.rs ●` |
| Left | Project | 4 | `vyne` |
| Left | Branch or change | 5 | `⎇ main` |
| Right | Cursor position and selections | 2 | `13:10  2 sel` |
| Right | Diagnostics | 3 | `✖ 1  ▲ 2` |
| Right | Major mode | 6 | `Rust` |
| Right | Language server and task progress | 7 | `rust-analyzer ⟳` |
| Right | Encoding and line ending | 8 | `UTF-8 LF` |

Editing states use a word plus a colour: normal `accent`, insert `info`, visual
`keyword`, other `muted`.

## Tab line

Each tab shows the buffer name, a `●` when modified, and the shortest path needed to
tell equal names apart. Tabs are rounded outlines on `bg`. The active tab of the focused
window has `raised` behind it and an `accent` border; that of another window has
`surface` and a `border` one; the rest are `muted` text with no border. Preview tabs are
italic until edited.

## Command menu

The menu is a panel on `menu` with a `border`, set in from the sides and bottom of the
window, under a `border` line across it. Keys are drawn as keycaps: `key` on `raised`
with a `border`.

The first line holds which entry of how many is chosen, what is asked and what has been
typed, in `prompt`, with its cursor. Each entry below is one line: an icon for the kind
of thing it is, its name, its keybinding as keycaps, and the first line of its
description in `subtle`, with names and descriptions in aligned columns. Matched
characters use `accent`; the chosen entry has `menu-selected` behind it, and its
description is in `muted`. Narrow windows drop the description.

In a window of 90 columns or more, a list whose entries have more to say gives its right
45% to the selected entry's preview, in `muted` after a `border` line, ten rows high
(proposed, not in the owner's design).

| Kind | Icon | Colour |
|---|---|---|
| Command | A box | `function` |
| Directory | A folder | `warning` |
| Buffer | A window | `success` |
| Source file | Angle brackets | `keyword` |
| Text file | A page with lines | `info` |
| Settings file | Sliders | `type` |
| Image | A picture | `string` |
| Other file | A blank page | `muted` |
| Anything else | A dot | `subtle` |

A language server's code actions are listed under headings, each with an icon for its
kind (proposed, not in the owner's design): a bulb in `warning` for a quick fix, two
arrows in `keyword` for a refactoring and sliders in `type` for a source action.

The owner asked on 2026-12-12 for the parts of a row to be told apart by colour. These
are the icons and faces added for that (proposed, not in the owner's design):

| Kind | Icon | Colour |
|---|---|---|
| A place in a file (a search result, a reference) | As its file's | As its file's |
| Function, method, macro | ƒ | `function` |
| Struct, class, enum, trait, type | A diamond | `type` |
| Variable, constant, field, key | A circle | `number` |
| Module, namespace, heading | A boxed list | `keyword` |
| Branch, remote | A branch | `success` |
| Commit, stash | A commit | `number` |
| Error, warning | A cross, a triangle | `error`, `warning` |

| Part of a row | Face |
|---|---|
| The directory of a path, and what a symbol is within | `muted` |
| A line and column; the number of a numbered choice | `number` |
| A line of code | The colours of its file's grammar |
| A name that reports an error, warning or note | `error`, `warning`, `info` |
| A note's `●`, or a Git state it begins with | `warning` for unsaved and modified, `success` for added and untracked, `error` for conflicted |
| What matches the input | `accent` and bold, over any of the above |

In the terminal each row has a character for its kind after the mark of the one chosen,
in the icon's colour. Where a theme's colour would hardly show behind a row, it is taken
toward the theme's plain text until it has 3:1, or three quarters of what that text has.
Vyne Night and Vyne Day need none of this.

## Type and spacing

| Setting | Default |
|---|---|
| Editor font | The platform's monospace font (Menlo on macOS), with user fallbacks |
| Interface font | The editor font |
| Size | 14 px |
| Line height | 22 px, always a whole number |
| Spacing unit | 4 px |
| Borders | 1 px |
| Corners | 10 px on popups and the command menu; 6 px on tabs and menu rows; 4 px on keycaps and status labels |
| Cursor | Block in normal state, bar in insert state |

No font is bundled, so there is no font licence to carry. Ligatures are off.

| Element | Size and shape |
|---|---|
| Tab line | 40 high on `bg`, with a 1 px `border` line under it; tabs 28 high, padded 12 at the sides, 4 apart |
| Text line | 22 high |
| Gutter, left to right | Marks, 2 characters (an added line shows a 4 px bar); line number, 4 characters, right-aligned, in `subtle`; 2 characters of space |
| Status line | 32 high on `surface`, with a 1 px `border` line above it; 12 padding at the sides; 12 between segments; the branch and diagnostics as labels, 20 high, on `raised` with a `border` |
| Message area | 30 high on `bg`, with a 1 px `border` line above it |
| Command menu | Panel set in 8, padded 6; first line 32 high; rows 28 high |
| Foldable sections (Git, review) | `▾` open and `▸` closed before the heading |

A transient menu shows its title and `C-g leave    ? help for an entry`, then a group
of arguments (key, `[x] on` or `[ ] off`, name) and groups of actions (key and name).

## Colours

Two themes ship: **Vyne Night** (dark) and **Vyne Day** (light), following the system
appearance by default.

| Face | Night | Day | Used for |
|---|---|---|---|
| `bg` | `#0f1115` | `#ffffff` | Editor background |
| `surface` | `#151821` | `#f5f6f8` | Status line, workspace bar, the active tab of an unfocused window |
| `raised` | `#1c2029` | `#eef0f4` | Popups, completion, the focused tab, keycaps, status labels |
| `current-line` | `#171b23` | `#f2f4f7` | Line holding the cursor |
| `selection` | `#22403a` | `#cdeedd` | Selected text |
| `menu` | `#151821` | `#f5f6f8` | Command menu and key hints |
| `menu-selected` | `#1e2637` | `#e3ecfd` | The chosen entry of the command menu |
| `prompt` | `#f2c97d` | `#805000` | What a prompt asks, its count and its cursor |
| `key` | `#ffab7a` | `#9a420a` | Keys, beside commands and in key hints |
| `border` | `#262b36` | `#e1e4ea` | Split and popup borders |
| `text` | `#e4e7ee` | `#1a1e27` | Main text, variables |
| `muted` | `#a2aaba` | `#4b5365` | Secondary text, annotations, operators |
| `subtle` | `#6f788a` | `#737c8d` | Line numbers, inactive hints (not for essential text) |
| `accent` | `#6ee7a8` | `#0f7048` | Focus, active tab, matched characters |
| `cursor` | `#8cf0bc` | `#0f7a4d` | Cursor |
| `error` | `#ff7a85` | `#b4232c` | Errors |
| `warning` | `#f2c97d` | `#805000` | Warnings, unsaved changes |
| `info` | `#74b8ff` | `#1857b0` | Information |
| `success` | `#6ee7a8` | `#0f7048` | Success, additions |
| `keyword` | `#c7a0ff` | `#6f35b0` | Syntax: keywords |
| `function` | `#74b8ff` | `#1857b0` | Syntax: functions |
| `type` | `#5fdccd` | `#0a655f` | Syntax: types |
| `string` | `#bfe085` | `#43650a` | Syntax: strings |
| `number` | `#ffab7a` | `#9a420a` | Syntax: numbers and constants |
| `comment` | `#868fa2` | `#5a6272` | Syntax: comments |
| `diff-added` | `#132b22` | `#dff3e6` | Added lines background |
| `diff-removed` | `#331c24` | `#fbe3e4` | Removed lines background |
| `diff-added-word` | `#1f4a37` | `#aadfbd` | Changed words in added lines, also underlined |
| `diff-removed-word` | `#5c2a36` | `#f3b9bd` | Changed words in removed lines, also underlined |
| `merge-ours` | `#142439` | `#e5effd` | Our side of a conflict |
| `merge-base` | `#1d212a` | `#edeef1` | The common ancestor |
| `merge-theirs` | `#2a2140` | `#efe5fb` | Their side of a conflict |
| `mention` | `#ff9ecf` | `#96135f` | A person named in a topic or comment, bold |

The design names no colours for the other parts of code. Since 2026-12-02 Vyne draws
constants in `number`, operators and punctuation in `muted`, attributes, labels and
`self` in `keyword`, and modules in `type`; parameters borrow `warning` and properties
`error`, both proposed for the owner to accept or change. Plain variables stay `text`.

`menu`, `menu-selected`, `prompt` and `key` were added by Vyne on 2026-11-28 for the
command menu look the project owner asked for. Their colours are proposed, for the owner
to accept or change, and are not in the contrast table below.

### Contrast

Lowest WCAG contrast ratio in each group, computed from the values above. A theme test
should enforce the required ratios.

| Pairs | Required | Night | Day |
|---|---|---|---|
| Text, syntax, accent and status colours on `bg`, `current-line`, `surface` and `raised` | 4.5 | 5.02 | 5.36 |
| Main text on `selection` | 4.5 | 9.11 | 13.40 |
| The same colours on `selection` and diff backgrounds | 3.0 | 3.47 | 4.92 |
| The same colours on the diff word and merge backgrounds | 3.0 | 3.09 | 3.64 |
| `mention` on `bg`, `current-line`, `surface` and `raised` | 4.5 | 8.57 | 7.20 |
| `subtle` and `cursor` on `bg` | 3.0 | 4.26 | 4.20 |

## Motion

None by default, apart from an optional cursor blink. Anything added later must be
possible to turn off and must not delay input.

## Terminal client

Uses 24-bit colour where available and the nearest 256-colour values otherwise. The
user's terminal chooses the font. Borders use box-drawing characters, the cursor shape
uses terminal escapes where supported, and italic or underline fall back to colour plus
the existing symbol. Corners are square, and tabs, keycaps and status labels are their
text on their background.

## Theming from Scheme

Illustrative only. The real interface is designed in M14.

```scheme
(define-theme 'vyne-night
  #:appearance 'dark
  (face 'bg           #:background "#0f1115")
  (face 'text         #:foreground "#e4e7ee")
  (face 'keyword      #:foreground "#c7a0ff" #:weight 'bold))
```

## Open questions

- Should the workspace bar and the tab line merge when a workspace has one window?
- Are icons wanted? They need an icon font or bundled images, and a terminal fallback.
