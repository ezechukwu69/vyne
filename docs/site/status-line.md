# The status line

Each window has a line under its text. It is made of **segments**, some at the left end
and the rest at the right:

| Segment | End | Priority | Reads |
|---|---|---|---|
| `state` | left | 1 | The editing state, such as `NORMAL` with [Evil](evil.md) |
| `buffer` | left | 1 | The buffer's name, and `●` if it has unsaved changes |
| `project` | left | 4 | The [project](projects.md) you are in |
| `position` | right | 2 | The cursor's line and column, and how many selections there are if more than one |
| `diagnostics` | right | 3 | The errors (`✖ 1`) and warnings (`▲ 2`) [language servers](language-servers.md) report |
| `modes` | right | 6 | The [modes](modes.md) that are on, less one `state` already names |
| `server` | right | 7 | The buffer's language server, and how many more it has |
| `tasks` | right | 7 | The task running, or how many are, while any is |
| `progress` | right | 9 | What a [language server](language-servers.md) is busy with, while it says it is |
| `encoding` | right | 8 | How the file is written: its charset, `BOM` if it has a byte order mark and its line breaks, such as `UTF-8 LF` or `Latin-1 CRLF` |

The window draws the Git branch and the diagnostics as labels.

Where a window is too narrow for all of them, the segment with the **highest** priority
number is shortened with `…`, or left out once there would be little of it, and then the
next.

## Your own segments

A segment has a name, an end (`'left` or `'right`), a priority from 1 to 255 and usually
a procedure that says what it reads:

```scheme
(define-status-segment! "lines" 'right 5
  (lambda (cx) (string-append (number->string (line-count cx)) " lines")))
```

The procedure is given a command's context for the buffer, and returns text, or `#f` to
show nothing. Declaring a name that exists replaces that segment where it stands, so you
can change one of Vyne's:

```scheme
(define-status-segment! "project" 'left 4
  (lambda (cx)
    (define root (current-project cx))
    (and root (string-append "in " (project-name root)))))
```

To take one off:

```scheme
(remove-status-segment! "encoding")
```

## On the tab line and the workspace bar

The [tab line](tabs.md) above a window and the [workspace bar](workspaces.md) take
segments too, declared the same way:

```scheme
(define-tab-segment! "folder" 'right 5
  (lambda (cx) (default-directory cx)))  ; at the far end of every tab line

;; At the left of the workspace bar: how long the buffer you are in is.
(define-workspace-segment! "size" 'left 5
  (lambda (cx) (string-append (number->string (line-count cx)) " lines")))
```

- A `'left` segment stands before the tabs or the workspaces, and a `'right` one at the
  far end of the line.
- A tab line's segments are of the buffer its window shows, and the bar's of the buffer
  your keyboard is in.
- The bar is otherwise shown once there are two workspaces. While you have a segment on
  it, it is shown for one too.
- Segments have at most half of their line. As on the status line, the one with the
  highest priority number is shortened or left out first.
- The three lines share names. Declaring a name that is on another line moves it, so
  `(define-tab-segment! "position" 'right 2)` takes the cursor's place off the status
  line and puts it on the tab line. `remove-status-segment!` takes a segment off
  whichever line it is on. The name `tab-label` is [what tabs
  read](tabs.md).
- Without tab lines, or with `workspace-line` off, their segments are not seen.

## When a segment is worked out

Never while the window is drawn. The procedures run [beside your
typing](modes.md#hooks-that-follow-your-typing), as the hook `status-hook`, when your
window turns to another buffer, once you pause and when a task of yours ends. A window
shows what they last said, for each buffer, so a slow one leaves an old value on the
line and delays nothing.

- A procedure that fails shows its name followed by `: failed`.
- One that takes longer than two seconds, three times running, turns `status-hook` off
  for **all** segments with procedures, and the message area says so. Fix or remove it,
  then declare a segment again to turn the hook back on.

To show something the moment it happens rather than at the next pause, declare a segment
without a procedure and set it from a command or a hook:

```scheme
(define-status-segment! "seen" 'left 5)

(add-hook! 'file-saved-hook 'seen
  (lambda (cx) (set-segment! cx "seen" "saved")))
```

What `set-segment!` gives stays on that buffer's line until it is set again; an empty
string takes it off.

## Colours and hiding

These faces colour the line. What a theme or `set-face!` leaves out stays as usual.

| Face | Colours |
|---|---|
| `status-line` | The line of the window with the keyboard, its background and text |
| `status-line-inactive` | The others'. Without a background of its own it takes that of `status-line` |

```scheme
(set-face! 'status-line 'background "#1f3a5f" 'foreground "#ffffff")
(set-face! 'status-line-inactive 'background "#222833")
```

To do without the line:

```scheme
(set-setting! 'status-line #f)
```

The row goes to the window, in the [window on screen](gui.md) and in the
[terminal](terminal.md) (which draws a rule on the line left between windows). A
line is still left between windows one above the other. The `status-line-height`
setting says how high the line is.

## Writing your lines in Scheme

Put what follows in your [init file](configuration.md). It writes all three lines: the
status line here, the [tab line](tabs.md) above each window and the [workspace
bar](workspaces.md) at the top.

```scheme
;; The status line: choose its segments, then colour it.
(remove-status-segment! "encoding")
(define-status-segment! "lines" 'right 5
  (lambda (cx) (string-append (number->string (line-count cx)) " lines")))
(set-face! 'status-line 'background "#1f3a5f" 'foreground "#ffffff")

;; The tab line: what each tab reads, then colours.
(define-tab-label!
  (lambda (cx)
    (and (buffer-path cx) (string-append "· " (buffer-name cx)))))
(set-face! 'tab-line 'background "#20262f")
(set-face! 'tab-current 'background "#6ee7a8" 'foreground "#000000")
(define-tab-segment! "folder" 'right 5
  (lambda (cx) (default-directory cx)))

;; The workspace bar: what each name reads, then colours.
(set-setting! 'workspace-label "[{number}] {name}")
(set-face! 'workspace-line 'background "#2b2038")
(set-face! 'workspace-current 'foreground "#ffd166")
```

## In the terminal

The [terminal client](terminal.md) draws the same three lines from the same segments:

- **Status line.** One row under each window, in the faces `status-line` and
  `status-line-inactive` (the theme's surface colour if they set none). Segments are
  cut at the row's end by priority, as in the window.
- **Tab line.** Two rows: the tabs, then a rule. A tab shows its label, then `×` to close it
  (`●` instead when modified). The active tab is in `tab-current`, or
  reversed if the theme sets no background for it; a preview tab is in italics. `‹` and `›`
  stand for tabs scrolled out of sight. Clicking a tab, `×`, `‹` or `›` does what it does
  in the window.
- **Workspace bar.** A row at the top once there are two workspaces or a segment of
  your own, with the label from `workspace-label`. Clicking a workspace switches to it.
- The labels are not drawn as rounded outlines, and the colours are reduced to the
  terminal's depth.
- Hiding the lines (`status-line`, `tab-line`, `workspace-line`) works as in the window.

## Limits

- The editing state is not coloured by which state it is.
- There can be 128 segments on the three lines together, Vyne's own thirty or so among
  them, and 200 characters of each are kept.
- Segments are text in the line's own colours: no icons, faces or clicks yet.
- Two windows on one buffer read the same.
- Widths are counted in characters, so wide characters may be cut off at the line's end.
