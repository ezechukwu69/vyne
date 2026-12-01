# Panels and charts from Scheme

A plugin can show its own panel: a *component* is a procedure from state to a tree of
elements, and opening it puts the result in a buffer that holds no text. Display rules,
windows and tabs treat that buffer like any other, so it can sit in a panel, a split or a
tab. The window draws the elements itself; the terminal draws them in cells.

This is the first part: elements that show things. Keys, focus and clicks inside a panel
come later.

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

Every function is described in [the reference](reference/ui.md).
