# Vyne design scheme

Status: agreed direction, 2026-11-28. The colours and the sizes of text, borders, rows
and the status line are in Vyne's [themes and settings](../features/style.md), which the
[basic graphical client](../features/gui.md) draws with. The project owner has not yet
checked its screens against the design. The project owner's design, a set of screens titled "Vyne — initial editor look", is the reference
([plan, section 1.10](../../PLAN.md)). It is kept privately by the owner; this page
records its values so that the repository is enough to build from. When the two differ,
the design is right and this page needs updating.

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
tell equal names apart. The active tab uses `bg` with an `accent` underline; others use
`muted` on `surface`. Preview tabs are italic until edited.

## Command menu

The first line holds which entry of how many is chosen, what is asked and what has been
typed, in `prompt`, with its cursor. Each entry below is one line: an icon for the kind
of thing it is, its name, its keybinding in brackets in `key`, and the first line of its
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

## Type and spacing

| Setting | Default |
|---|---|
| Editor font | The platform's monospace font (Menlo on macOS), with user fallbacks |
| Interface font | The editor font |
| Size | 14 px |
| Line height | 20 px, always a whole number |
| Spacing unit | 4 px |
| Borders | 1 px; corners 6 px on popups only |
| Cursor | Block in normal state, bar in insert state |

No font is bundled, so there is no font licence to carry. Ligatures are off.

| Element | Size and shape |
|---|---|
| Tab line | 28 high; tabs padded 4 top, 8 sides, 2 bottom; the active tab has a 2 px `accent` underline |
| Text line | 20 high |
| Gutter, left to right | Marks, 2 characters (an added line shows a 4 px bar); line number, 4 characters, right-aligned, in `subtle`; 2 characters of space |
| Status line | 24 high on `surface`; 8 padding at the sides; 16 between segments |
| Message area | 20 high on `bg`, with a 1 px `border` line above it |
| Command menu rows | 22 high |
| Foldable sections (Git, review) | `▾` open and `▸` closed before the heading |

A transient menu shows its title and `C-g leave    ? help for an entry`, then a group
of arguments (key, `[x] on` or `[ ] off`, name) and groups of actions (key and name).

## Colours

Two themes ship: **Vyne Night** (dark) and **Vyne Day** (light), following the system
appearance by default.

| Face | Night | Day | Used for |
|---|---|---|---|
| `bg` | `#16191d` | `#fbfaf7` | Editor background |
| `surface` | `#1f242a` | `#efede6` | Status line, tab line, workspace bar |
| `raised` | `#272d35` | `#ffffff` | Popups, completion |
| `current-line` | `#1e2328` | `#f3f1ea` | Line holding the cursor |
| `selection` | `#2f4a3a` | `#d3ead7` | Selected text |
| `menu` | `#121417` | `#ffffff` | Command menu and key hints |
| `menu-selected` | `#25344a` | `#dce7f7` | The chosen entry of the command menu |
| `prompt` | `#e5c07b` | `#7f5200` | What a prompt asks, its count and its cursor |
| `key` | `#f0a875` | `#97460a` | Keys, beside commands and in key hints |
| `border` | `#333a43` | `#d6d2c7` | Split and popup borders |
| `text` | `#d6dde4` | `#23272e` | Main text, variables |
| `muted` | `#9aa5b1` | `#4f5863` | Secondary text, annotations, operators |
| `subtle` | `#6e7a88` | `#767f8b` | Line numbers, inactive hints (not for essential text) |
| `accent` | `#7fc78a` | `#246b3c` | Focus, active tab, matched characters |
| `cursor` | `#a8e6a3` | `#1f6e3a` | Cursor |
| `error` | `#f27983` | `#b3261e` | Errors |
| `warning` | `#e5c07b` | `#7f5200` | Warnings, unsaved changes |
| `info` | `#6cb6ff` | `#1a5aa8` | Information |
| `success` | `#7fc78a` | `#246b3c` | Success, additions |
| `keyword` | `#c99cf0` | `#74389f` | Syntax: keywords |
| `function` | `#6cb6ff` | `#1a5aa8` | Syntax: functions |
| `type` | `#5fd0c5` | `#0c6660` | Syntax: types |
| `string` | `#c3d982` | `#48650f` | Syntax: strings |
| `number` | `#f0a875` | `#97460a` | Syntax: numbers and constants |
| `comment` | `#8a96a5` | `#5c6571` | Syntax: comments |
| `diff-added` | `#1f3527` | `#dcefdc` | Added lines background |
| `diff-removed` | `#3d2429` | `#f8dedc` | Removed lines background |
| `diff-added-word` | `#2a4d35` | `#a6d7a9` | Changed words in added lines, also underlined |
| `diff-removed-word` | `#683540` | `#f0b8b4` | Changed words in removed lines, also underlined |
| `merge-ours` | `#1d2b3c` | `#e6f0fc` | Our side of a conflict |
| `merge-base` | `#2a2e34` | `#eae8e1` | The common ancestor |
| `merge-theirs` | `#3a2f4a` | `#e8daf5` | Their side of a conflict |
| `mention` | `#ff9ecb` | `#94135f` | A person named in a topic or comment, bold |

`menu`, `menu-selected`, `prompt` and `key` were added by Vyne on 2026-11-28 for the
command menu look the project owner asked for. Their colours are proposed, for the owner
to accept or change, and are not in the contrast table below.

### Contrast

Lowest WCAG contrast ratio in each group, computed from the values above. A theme test
should enforce the required ratios.

| Pairs | Required | Night | Day |
|---|---|---|---|
| Text, syntax, accent and status colours on `bg`, `current-line`, `surface` and `raised` | 4.5 | 4.62 | 5.04 |
| Main text on `selection` | 4.5 | 7.09 | 11.79 |
| The same colours on `selection` and diff backgrounds | 3.0 | 3.23 | 4.63 |
| The same colours on the diff word and merge backgrounds | 3.0 | 3.16 | 3.44 |
| `mention` on `bg`, `current-line`, `surface` and `raised` | 4.5 | 7.27 | 7.12 |
| `subtle` and `cursor` on `bg` | 3.0 | 4.03 | 3.88 |

## Motion

None by default, apart from an optional cursor blink. Anything added later must be
possible to turn off and must not delay input.

## Terminal client

Uses 24-bit colour where available and the nearest 256-colour values otherwise. The
user's terminal chooses the font. Borders use box-drawing characters, the cursor shape
uses terminal escapes where supported, and italic or underline fall back to colour plus
the existing symbol.

## Theming from Scheme

Illustrative only. The real interface is designed in M14.

```scheme
(define-theme 'vyne-night
  #:appearance 'dark
  (face 'bg           #:background "#16191d")
  (face 'text         #:foreground "#d6dde4")
  (face 'keyword      #:foreground "#c99cf0" #:weight 'bold))
```

## Open questions

- Should the workspace bar and the tab line merge when a workspace has one window?
- Are icons wanted? They need an icon font or bundled images, and a terminal fallback.
