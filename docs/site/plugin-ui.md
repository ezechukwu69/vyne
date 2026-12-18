# Panels and charts from Scheme

A plugin can show its own panel: a *component* is a procedure from state to a tree of
elements, and opening it puts the result in a buffer that holds no text. Display rules,
windows and tabs treat that buffer like any other, so it can sit in a panel, a split or a
tab. The window draws the elements itself; the terminal draws them in cells.

Elements show things, and some take the keyboard: lists, trees, tables, buttons, toggles,
fields and choices. A panel can be worked wholly from the keyboard.

## A component

```scheme
(define-component "clock"
  (lambda (state)
    (column (list 'gap 1)
      (text (string-append "It is " (hash-ref state 'time)) 'face 'ui-heading)
      (framed (list 'title "Today" 'border 'rounded)
        (row (text "Mon") (spacer 2) (text "Tue")))))
  #f
  (hash 'time "noon"))
```

Open it from a command, and change it by setting its state:

```scheme
(define-command 'open-clock 'user "Show the clock." "C-c 1"
  (lambda (cx) (ui-open! cx "clock" "*clock*")))
(define-command 'later 'user "Set the clock to one." "C-c 2"
  (lambda (cx) (ui-set-state! cx "*clock*" (hash 'time "one"))))
```

`ui-close!` closes it. The state is plain data: flags, whole numbers, text, lists and
tables. A tree or state that is too large, too deep or not that data is refused with its
reason, and nothing is opened.

## Elements

| Element | Shows |
|---|---|
| `(text "words" 'face 'name)` | A line of text in a face |
| `(column options child ...)`, `(row ...)` | Children one below another, or side by side; options `'gap` and `'align` |
| `(framed options child ...)` | A border (`'border 'line`, `'rounded` or `'none`) with a `'title` |
| `(ui-card options child ...)` | A rounded, padded card on the card colour |
| `(ui-chip "label" 'tone 'info)` | A word in a colour behind it, such as a state |
| `(ui-keycaps "C-x C-f")` | Key caps for a chord, as spans for `text` or a row button |
| `(ui-fill)` | Nothing, which takes the width the others of a row leave |
| `(ui-row-button label left right ...)` | A row of a list that takes the keyboard, with spans at each end |
| `(spacer n)`, `(separator)` | Room, and a rule |
| `(canvas options item ...)` | A drawing in data coordinates, below |
| `(image options)` | A picture from a file: `'path`, `'label` (required), `'rows` (12) |
| `(browser options)` | A web page: `'url`, `'label` (required), `'rows`, `'script` with `'serial`, and `'on-message`, `'on-navigated`, `'on-title`, `'on-link` commands. See [pictures](images.md#web-pages) |

An image is drawn whole in its own shape; where a terminal cannot draw it, it is a line naming the file. See [pictures](images.md).

`box` is Scheme's own name, so the bordered element is `framed`.

## A chart

A canvas has its own coordinates: `'bounds` is `xmin ymin xmax ymax` as whole numbers (scale
to thousandths where you need them), with the least y at the bottom. `'label` is required,
as it is what is read out for the canvas. Items are drawn in order, each in a named face.

```scheme
(define-component "load"
  (lambda (state)
    (canvas (list 'bounds (list 0 0 100 10) 'label "CPU use over the last minute" 'rows 6)
      (canvas-axes 'ui-border 4 2)
      (canvas-area 'ui-progress 0 0 25 3 50 8 75 5 100 4)
      (canvas-line 'ui-heading 0 3 25 3 50 8 75 5 100 4)
      (canvas-points 'ui-link 50 8)
      (canvas-text 'ui-muted 52 9 "peak")))
  #f
  (hash))
```

The window paints it with shapes. A terminal that has the Kitty graphics protocol gets a
picture; others get Unicode braille dots, and a terminal too small for either gets a line
saying what the drawing is. Set `VYNE_CANVAS` to `kitty`, `braille` or `text` to choose.
At most 512 items, and 4,096 points to an item.

For a graph rather than a chart, `canvas-box` draws a card with rounded corners (its border in
one face, filled with the background of another, dashed if asked) and `canvas-dashed` a dashed
line. `'grid n` makes n units a column across and a row up, drawn from the top left without
stretching, so cards keep their shape whatever the width; a terminal still stretches. Where
the terminal should show something else, such as lines of text, give it as `'otherwise`: a
client that draws in cells is sent that element in place of the canvas, and only the window
gets the drawing.

## Lists, trees and tables

Large data does not go in the state: it lives in a *model* that Vyne keeps, filled from
Scheme with rows, and sorted and filtered in Rust. A row is a key (unique in the model), the
key of its parent (`""` for none), text, an icon, whether it has children, and a face; a
table's row also carries its other cells (`ui-table-row` makes one). `ui-model-set!`
replaces the rows, `ui-model-add!` adds, `ui-model-remove!` takes some away (with what is under
them), `ui-model-filter!` narrows by text in any cell, and `ui-model-sort!` sorts by a column.

Keys while an element has the keyboard: `TAB` and `M-TAB` move between elements; `C-n`,
`C-p`, the arrows, `C-v`, `M-v`, `M-<` and `M->` move the cursor; `RET` activates a row;
`SPC` or `C-f` and `C-b` open and close tree nodes; `s` sorts a table by the next column.
The handler is given each event as `(ui-event-name event)`, `(ui-event-key event)` and
`(ui-event-value event)`.

Keys alone can say where they are. With `'cursor-on-focus #t` on the component's outer
element, the element that has the keyboard shows a row under its cursor, the first one
when none was chosen, and the others show none. With `'activate-opens #t` on a tree,
`RET` on a row with children opens or closes it. `(ui-focus! cx surface model)` gives the
keyboard to the element of a model.

```scheme
(define-component "files"
  (lambda (state)
    (column
      (text (hash-ref state 'last) 'face 'ui-muted)
      (ui-tree "files" 'label "Files" 'rows 12)))
  (lambda (state event)
    (if (equal? (ui-event-name event) "expand")
        (hash-insert state 'last (string-append "opened " (ui-event-key event)))
        (hash-insert state 'last (string-append (ui-event-name event) " " (ui-event-key event)))))
  (hash 'last "nothing yet"))

(define-command 'open-files 'user "Show the file tree." "C-c 3"
  (lambda (cx)
    (ui-open! cx "files" "*files*")
    (ui-model-set! cx "*files*" "files"
      (list (list "src" "" "src" "" #t) (list "src/main.rs" "src" "main.rs")
            (list "Cargo.toml" "" "Cargo.toml")))))
```

A table names its columns, and a progress bar says its percentage in text as well:

```scheme
(define-component "procs"
  (lambda (state)
    (column
      (ui-table "procs" (list "Name" "CPU") 'label "Processes" 'rows 10)
      (ui-progress 40 'label "Indexing")))
  #f
  (hash))

(define-command 'open-procs 'user "Show processes." "C-c 4"
  (lambda (cx)
    (ui-open! cx "procs" "*procs*")
    (ui-model-set! cx "*procs*" "procs"
      (list (ui-table-row "1" "vyne" "12") (ui-table-row "2" "zsh" "3")))
    (ui-every! cx "*procs*" 5 "refresh")))
```

`ui-every!` gives the handler an event every so many seconds (at least one) while a window
shows the surface; `ui-task!` starts a task that is cancelled when the surface closes.

## A list with an input line

A field that names a list with `'list` drives it while you type: `C-n`, `C-p`, the arrows,
`C-v` and `M-v` move in the list and `RET` takes the chosen row (the first if you have not
moved). Narrow the model as the field changes, and what matched stands out. A
[display rule](display-rules.md) puts it at the bottom of the window.

```scheme
(define-component "picker"
  (lambda (state)
    (column
      (ui-field "Find" "" 'list "found" 'focus #t 'grow #t 'on-input "narrow-picker")
      (ui-list "found" 'label "Found" 'rows 6 'on-activate "picked")))
  #f
  (hash))
(display-rule! "picker" (list "name" "*pick*") (list "popup-bottom") 40 #t)
(define-command 'narrow-picker 'user "Narrow the picker." "M-x n a r r o w - p i c k e r RET"
  (lambda (cx)
    (define data (command-data cx))
    (if (pair? data) (ui-model-filter! cx (list-ref data 0) "found" (list-ref data 3)) #f)))
(define-command 'picked 'user "Say what was picked." "M-x p i c k e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (if (pair? data) (message! cx (string-append "picked " (list-ref data 1))) #f)))
(define-command 'pick 'user "Pick a fruit." "C-c 0"
  (lambda (cx)
    (ui-open! cx "picker" "*pick*")
    (display-buffer cx "*pick*")
    (ui-model-set! cx "*pick*" "found"
      (list (list "apple" "" "Apple") (list "banana" "" "Banana") (list "mango" "" "Mango")))))
(bind-key "C-c 0" "pick")
```

## Controls

`ui-button`, `ui-toggle`, `ui-field`, `ui-choice` and `ui-selection` take the keyboard and
tell the handler what changed. A field is one line of text that stays text (no undo,
search or selection: for more, use a buffer). `ui-grid`, `ui-stack`, `ui-scroll` and
`ui-split` lay elements out. **Everything that takes keys, and every drawing, needs a
`'label`**; it is read out in the message area when it takes the keyboard.

```scheme
(define-component "settings"
  (lambda (state)
    (column
      (ui-field "Name" (hash-ref state 'name) 'width 24)
      (ui-toggle "Show hidden" (hash-ref state 'hidden))
      (ui-choice "Sort by" (list "name" "size") (hash-ref state 'sort))
      (ui-button "Apply" 'on-activate "apply-settings")))
  (lambda (state event)
    (define name (ui-event-name event))
    (cond
      [(equal? name "input") (hash-insert state 'name (ui-event-value event))]
      [(equal? name "toggle") (hash-insert state 'hidden (equal? (ui-event-value event) "true"))]
      [(equal? name "choose") (hash-insert state 'sort (string->number (ui-event-value event)))]
      [else state]))
  (hash 'name "" 'hidden #f 'sort 0))
```

A handler that runs longer than two seconds is stopped, and three renders in a row that are
refused stop the surface, which shows why. A panel from a package goes with the package.

## Styling

Every element is drawn in faces, and a theme colours a face. A face a theme does not have
looks as the theme face in the last column does, so a theme made before a face existed keeps
working. A theme, or `set-face!`, changes any of them.

| Face | Used for | Until a theme says, as |
|---|---|---|
| `ui-text` | Plain text | `text` |
| `ui-muted` | Notes, hints, headings of a table | `muted` |
| `ui-heading` | Headings | `mention` |
| `ui-border` | The lines of boxes and rules | `border` |
| `ui-selected` | The row the cursor is on | `menu-selected` |
| `ui-progress` | The bar of `ui-progress` | `git-added` |
| `ui-button` | The text of a button | `link` |
| `ui-error` | A refusal | `diagnostic-error` |
| `ui-accent` | A checked toggle, what a narrowed list matched | `accent` |
| `ui-raised` | The ground of a button and a field | `raised` |
| `ui-card` | The ground of a rounded box, a card | `surface` |
| `ui-focus` | The border of the element that has the keyboard | `accent` |
| `ui-title` | The title set in the edge of a box | `muted` |
| `ui-button-primary` | A button with `'variant 'primary`: filled | `accent` |
| `ui-button-danger` | A button with `'variant 'danger`: filled | `error` |
| `ui-button-ghost` | A button with `'variant 'ghost`: no border or fill | `muted` |
| `chip-success`, `chip-warning`, `chip-info`, `chip-error`, `chip-muted` | A chip, by its `'tone`: the colour and the colour behind it | their own, in every theme |
| `vc-keycap` | A key cap | its own, in every theme |

A chip and a key cap are text in a face that has a colour behind it; give a face a
background and any text in it is one. In a window a chip is rounded and a card has rounded
corners; in a terminal the chip is its colour behind the word, and a rounded box is drawn
with rounded corners and filled with the card colour. A button's `'face` colours its border
and its text in both; `'variant` is a shorter way to a face of the buttons above, and a
`'face` given wins. `ui-progress` takes a `'face` too.

Two options apply to most elements. `'background` on `framed` is the name of a face whose
background fills the box (with `'border 'none` it is a panel), and `'key` on a control is
what `ui-event-key` says in its event, for telling several apart.

```scheme
(row (list 'gap 1)
  (ui-chip "running" 'tone 'info)
  (ui-fill)
  (text (ui-keycaps "C-g")))
(ui-card (list 'title "Build")
  (ui-progress 70 'label "Compiling" 'face 'ui-accent)
  (ui-button "Stop" 'variant 'danger 'on-activate "stop-build"))
```

Show the keys an element takes beside it, as the key bars of the panels do: every control is
used from the keyboard alone; a window shows the one that has it, a button, toggle or field, by the border in `ui-focus`.

## Links within text

For prose that leads somewhere, as help does, keep it text: `set-linked-text!` writes a
read-only buffer from strings and `ui-link`s. You can move, search and copy in it as in any
buffer. Each link's label is underlined, and a click on it runs the command its
`'on-activate` names, which gets the target as the fourth item of `command-data`. For the
keyboard, bind `follow-text-link` in the buffer's mode.

```scheme
(define-command 'open-page 'user "Say which page was chosen." "C-c 7"
  (lambda (cx)
    (define data (command-data cx))
    (if (pair? data) (message! cx (list-ref data 3)) (message! cx "Choose a link"))))
(define-command 'open-notes 'user "Show notes with a link." "C-c 8"
  (lambda (cx)
    (set-linked-text! cx "*notes*"
      (list "Read " (ui-link "the guide" "guide.md" 'on-activate "open-page") " first.\n"))
    (display-buffer cx "*notes*")))
```

## A box beside the cursor

`ui-popup!` shows a component below the cursor, in no window, and it takes no keys.
`ui-popup-beside!` says where: over the cursor's line or not, and how many characters before
the cursor it begins. A list in it draws each row's icon, shows the row of its cursor as chosen
(`ui-model-view!` puts it there) and marks what `ui-model-filter!` matched.
`ui-popup-close!` takes it away.

```scheme
(define-component "words"
  (lambda (state) (column (ui-list "w" 'label "Words" 'rows 4)))
  #f
  (hash))
(define-command 'show-words 'user "Show words beside the cursor." "M-x s h o w - w o r d s RET"
  (lambda (cx)
    (ui-popup-beside! cx "words" "*words*" #f 2)
    (ui-model-set! cx "*words*" "w"
      (list (list "print" "" "print" "ƒ") (list "private" "" "private" "§")))
    (ui-model-view! cx "*words*" "w" "print" (list))))
```

## Marks on text, status items and the context menu

Text stays text. A plugin draws on it with decorations, which have an owner (the package
that is loading, else you) and a key, and are replaced by the same key. `decorate-line!` draws in the
gutter, at the end of a line or above it; `decorate-range!` puts a face over bytes;
`undecorate!` takes them back. A row drawn above a line with a command (the last argument of
`decorate-line!`) runs that command when clicked, in the window and in the terminal client, unless a
language server offers a code lens on that line, which the click then chooses. Decorations follow the edits of the text: a line mark goes with its line, a range grows and
shrinks with the text in it, and a range whose text is deleted is gone (a line mark whose line is
deleted stays on the line where the deletion ended). `decorate-hover!` gives a range content
(Markdown) that is shown in a box beside the cursor while the cursor is within it, when nothing
else is shown there (completion, a signature); it needs no language server, and nothing runs as
the cursor moves. It shows without a pause, stays while the cursor is within the range (`C-g`
does not put it away), and is off where `documentation-at-cursor` is. A status item becomes clickable with `segment-action!`
(`status-items` chooses one from the keyboard), and `define-context-entry!` adds to the
menu that `context-menu` (`C-c C-SPC`) shows: everywhere (`'text`), in a mode, in a buffer, or
while an element of a kind (`'tree`, `'button` and so on) of a surface has the keyboard.

```scheme
(define-command 'mark-todo 'user "Mark the first line." "C-c 5"
  (lambda (cx)
    (decorate-line! cx (buffer-name cx) 'todo 0 'gutter "●" 'warning)
    (decorate-hover! cx (buffer-name cx) 'why 0 4 "**TODO**: the first line is unfinished.")))

(define-command 'click-buffer-name 'user "Make the buffer name clickable." "C-c 6"
  (lambda (cx)
    (segment-action! cx "buffer" "Buffer name" "mark-todo")
    (define-context-entry! 'text "Mark the first line" "mark-todo")))
```

Every function is described in [the reference](reference/ui.md).
