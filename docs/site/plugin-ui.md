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
