# Tabs

Above each window is a line of **tabs**, one for each buffer the window has shown, in
the order they came to it. The graphical client draws them.

| Keys | Do |
|---|---|
| `C-<next>` or `C-x w <right>` | `tab-next`: show the next tab's buffer, going round at the end |
| `C-<prior>` or `C-x w <left>` | `tab-previous`: show the one before |
| `C-x w f`, `C-x w b` | `tab-move-right`, `tab-move-left`: move the tab shown along the line |
| `C-x w k` | `tab-close`: take the tab shown off the line, and show its neighbour |
| `C-x w o` | `tab-move-to-other-window`: move the tab shown to the next window, and go with it |
| `C-x w RET` | `tab-keep`: make a preview tab one that stays |

`<next>` and `<prior>` are the Page Down and Page Up keys; on a Mac laptop, hold `fn`
with an arrow. A number given first, as in `C-u 2 C-<next>`, goes or moves that many
tabs.

With the mouse, click a tab to show its buffer, and its `×` or the middle button to
close it. `‹` and `›` show the tabs there is no room for.

## What a tab says

- The buffer's name. Where two files on the line have the same name, enough of their
  directories to tell them apart, such as `core/src/lib.rs` and `gui/src/lib.rs`.
- `●` if the buffer has unsaved changes.
- The tab the window shows is outlined, most strongly in the window that has the
  keyboard.

Closing a tab does not close its buffer: `C-x b` still shows it, and gives it a tab
again. To close the buffer, [kill it](buffers.md), which takes its tab off every line.
A window split off another starts with the same tabs, and then keeps its own. Panels,
such as the [explorer](explorer.md), and [popups](display-rules.md) have no tab line.

## Preview tabs

A file opened from the [explorer](explorer.md) gets a **preview tab**, in italics: the
next file you open that way takes its place, so that looking through a folder does not
fill the line. The tab stays once you type in the buffer, run `tab-keep`, or open the
file some other way, such as with `C-x C-f`. The buffer of a tab that is replaced stays
open.

A command of your own can open previews too:

```scheme
(define-command "peek-readme" "files" "Look at the README here."
  "M-x p e e k - r e a d m e RET"
  (lambda (cx)
    (preview-tab! cx)
    (open-file! cx (string-append (default-directory cx) "README.md"))))
```

## What tabs read

`define-tab-label!` takes a procedure that is given a command's context for a buffer and
returns what its tab reads, or `#f` for the usual label:

```scheme
(define-tab-label!
  (lambda (cx)
    (and (buffer-path cx) (string-append "· " (buffer-name cx)))))
```

It runs [beside your typing](status-line.md#when-a-segment-is-worked-out), as status line
segments do. A tab reads the usual label until its buffer has been looked at, such as
after Vyne starts again. One that fails reads `tab-label: failed`. To go back to the
usual labels, take it out of your init file and start Vyne again.

## Colours

| Face | Colours |
|---|---|
| `tab-line` | The background of the line |
| `tab` | Tabs: their background and text |
| `tab-current` | The tab shown, in the window with the keyboard |

```scheme
(set-face! 'tab-line 'background "#20262f")
(set-face! 'tab 'foreground "#e5c07b")
(set-face! 'tab-current 'background "#6ee7a8" 'foreground "#000000")
```

[Writing your lines in Scheme](status-line.md#writing-your-lines-in-scheme) has all
three lines together.

## Without tabs

```scheme
(set-setting! 'tab-line #f)
```

`M-x toggle-tab-line` hides the tabs or shows them again, in every window, until Vyne's
server stops. The keys that go between tabs work without the line.

A tab line takes two lines of a window. A window too low for that has none.

## Limits

- Tabs cannot be dragged.
- A preview tab does not yet come from a directory listing or the file prompt.
- The [terminal client](terminal.md) draws tabs too, in two rows.
- Widths are counted in characters, so a line of wide characters may be cut off.
