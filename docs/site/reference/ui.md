<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: ui

## `canvas`

```scheme
(canvas options . items)
```

Make a drawing in data coordinates, for a chart or a graph. Options: 'bounds a list of xmin ymin xmax ymax, whole numbers (scale to thousandths where you need them), 'label the text read out when it takes the keyboard, which it must have, and 'rows how many rows it has, 8 if not given. The items are made by canvas-line, canvas-points, canvas-rect, canvas-area, canvas-text and canvas-axes, drawn in order, the later over the earlier, each in a named face. The graphical client paints it with shapes; the terminal client uses the Kitty graphics protocol where the terminal has it (VYNE\_CANVAS=kitty, braille or text overrides), else braille dots, else a line of text saying what it is. At most 512 items and 4,096 points to an item.

Example:

```scheme
(canvas (list 'bounds (list 0 0 100 10) 'label "CPU use" 'rows 6)
  (canvas-axes 'ui-border 4 2)
  (canvas-line 'ui-progress 0 2 50 8 100 4))
```

## `canvas-area`

```scheme
(canvas-area face baseline x y x y . more)
```

An item of canvas: the space between a line through two or more points and a horizontal baseline, filled.

Example:

```scheme
(canvas-area 'ui-progress 0 0 10 4 20 7)
```

## `canvas-axes`

```scheme
(canvas-axes face xticks yticks)
```

An item of canvas: rules along the left and bottom edges, with this many ticks on each.

Example:

```scheme
(canvas-axes 'ui-border 4 2)
```

## `canvas-line`

```scheme
(canvas-line face x y x y . more)
```

An item of canvas: a line through two or more points, each given as an x and a y.

Example:

```scheme
(canvas-line 'ui-progress 0 2 50 8 100 4)
```

## `canvas-points`

```scheme
(canvas-points face . points)
```

An item of canvas: a dot at each point, given as an x and a y each.

Example:

```scheme
(canvas-points 'ui-link 10 3 20 7)
```

## `canvas-rect`

```scheme
(canvas-rect face x0 y0 x1 y1)
```

An item of canvas: a filled rectangle, such as a bar of a chart.

Example:

```scheme
(canvas-rect 'ui-progress 10 0 20 6)
```

## `canvas-text`

```scheme
(canvas-text face x y label)
```

An item of canvas: a label written from a point. A terminal writes it on its cells, so it is placed on the nearest.

Example:

```scheme
(canvas-text 'ui-muted 5 9 "peak")
```

## `column`

```scheme
(column options-or-element . elements)
```

Make an element that puts the elements inside it one under another. The first argument may be a list of options before them: 'gap n for rows left between them, 'align 'start, 'center or 'end for where each is across.

Example:

```scheme
(column (list 'gap 1) (text "one") (text "two"))
```

## `define-component`

```scheme
(define-component name render . more)
```

Declare a component of a name, in the place of one of the same name. The procedure render is given a state and returns a tree of elements made by text, column, row, framed, spacer, separator or canvas. It is run when a surface is opened and each time its state is set, in the command that does it, so it should not wait; it may not change anything. The first state is the optional second of the rest, a table made by hash, #f for none; a handler for events is the first of the rest and is kept for the elements that can send them. Surfaces already open from a component of this name are drawn again with the new procedure and keep their state, when their next state is set.

Example:

```scheme
(define-component "clock"
  (lambda (state) (text (string-append "It is " (hash-ref state 'time))))
  #f
  (hash 'time "noon"))
```

## `framed`

```scheme
(framed options-or-element . elements)
```

Make an element that draws a border round the elements inside it, put one under another. Options: 'title for text set in the top edge, 'border for 'line (the default), 'rounded or 'none, 'padding n for cells inside the border.

Example:

```scheme
(framed (list 'title "Load" 'border 'rounded) (text "fine"))
```

## `row`

```scheme
(row options-or-element . elements)
```

Make an element that puts the elements inside it side by side. Its options are those of column; 'gap is in columns.

Example:

```scheme
(row (list 'gap 2) (text "name") (text "cpu"))
```

## `separator`

```scheme
(separator)
```

Make an element that draws a line across the room it has, along a column or a row.

Example:

```scheme
(column (text "a") (separator) (text "b"))
```

## `spacer`

```scheme
(spacer size)
```

Make an element of blank cells: a number of columns in a row, or of rows in a column.

Example:

```scheme
(row (text "a") (spacer 2) (text "b"))
```

## `text`

```scheme
(text content . options)
```

Make an element of text. The content is a string, or a list of spans, each a list of a string and the name of a face, to write in different faces. Options are names each followed by a value: 'face for the face of a string, 'wrap #t to wrap at the edge instead of cutting the line with an ellipsis. Text is shown in the faces of the theme: ui-text unless another is named.

Example:

```scheme
(text "Processes" 'face 'ui-heading)
```

## `ui-close!`

```scheme
(ui-close! cx name)
```

After the command ends, end the surface of a name and close its buffer, with the windows that showed it showing what they showed before. A name with no surface is left alone.

Example:

```scheme
(ui-close! cx "*clock*")
```

## `ui-event-key`

```scheme
(ui-event-key event)
```

Return the key of the row an event happened to, or an empty string.

Example:

```scheme
(ui-event-key event)
```

## `ui-event-name`

```scheme
(ui-event-name event)
```

Return what happened, as text: activate, expand, collapse or toggle. A handler is given no other, since selecting is too frequent.

Example:

```scheme
(ui-event-name event)
```

## `ui-event-surface`

```scheme
(ui-event-surface event)
```

Return the name of the surface an event of a handler came from.

Example:

```scheme
(ui-event-surface event)
```

## `ui-event-value`

```scheme
(ui-event-value event)
```

Return the value an event carries, an empty string for those of lists and trees.

Example:

```scheme
(ui-event-value event)
```

## `ui-list`

```scheme
(ui-list model . options)
```

Make an element that shows the rows of the model of a name, one a line, with a cursor that keys move (C-n and C-p, the arrows, C-v and M-v, M-\< and M->), RET to activate a row. The element has a label, as every element that can take the keyboard must: 'label "text" (read out when it takes the keyboard), 'rows how many lines it has, 10 if not given, 'on-activate and 'on-select the name of a command to run for the event, given the surface's name, the row's key and the event by command-data. Without an 'on-activate, the component's handler is given the event.

Example:

```scheme
(ui-list "procs" 'label "Processes" 'rows 12)
```

## `ui-model-add!`

```scheme
(ui-model-add! cx surface model rows)
```

As ui-model-set!, but keeping the rows there: a row of a key that is already there takes its place.

Example:

```scheme
(ui-model-add! cx "*files*" "files" (list (list "a/b" "a" "main.rs")))
```

## `ui-model-remove!`

```scheme
(ui-model-remove! cx surface model keys)
```

After the command ends, take the rows of these keys, and those under them, out of the model.

Example:

```scheme
(ui-model-remove! cx "*files*" "files" (list "a"))
```

## `ui-model-set!`

```scheme
(ui-model-set! cx surface model rows)
```

After the command ends, replace the rows of the model of a name of the surface of a name with rows, each a list of a key (text, unique in the model), the key of its parent ("" for none), the text, and optionally an icon, whether it has children (#t or #f) and a face. At most 50,000 rows at a time, a million in all; a batch past that is refused.

Example:

```scheme
(ui-model-set! cx "*files*" "files" (list (list "a" "" "src" "" #t)))
```

## `ui-open!`

```scheme
(ui-open! cx component name)
```

After the command ends, open a surface of a name from the component of a name, in the state the component began with, and show it where the display rules say, as display-buffer does a buffer: panel-left and the like apply. The name is also that of the buffer that holds it. Opening a name that is open again draws it afresh from the first state. A surface is not given the keyboard unless the command was run by the user and a display rule asks for it. At most 64 surfaces are open at once for the user.

Example:

```scheme
(ui-open! cx "clock" "*clock*")
```

## `ui-schema-version`

```scheme
(ui-schema-version)
```

Return the number of the version of the elements a component may make: what each kind of element is called and what its attributes mean. It goes up only when one of those changes what it did.

Example:

```scheme
(ui-schema-version)
```

## `ui-set-state!`

```scheme
(ui-set-state! cx name state)
```

After the command ends, give the surface of a name a new state and draw it again from the tree its component makes of it. A state that is over its limit of a megabyte, or a tree over its limits (5,000 elements, 16 levels, 256 KiB of text), is refused with an error naming which, and the surface keeps what it had.

Example:

```scheme
(ui-set-state! cx "*clock*" (hash 'time "one"))
```

## `ui-state`

```scheme
(ui-state name)
```

Return the state of the surface of a name as it was last set in this session, or #f if there is none.

Example:

```scheme
(ui-state "*clock*")
```

## `ui-tree`

```scheme
(ui-tree model . options)
```

As ui-list, for rows that have a parent: a row with children shows as closed or open, which C-f and right (open), C-b and left (close) and SPC change. Opening a row gives the component's handler the event expand, in which it loads the children with ui-model-add!, if they are not there; the same names of options apply, and 'on-expand and 'on-collapse name commands.

Example:

```scheme
(ui-tree "files" 'label "Files" 'rows 20)
```

## `ui-update!`

```scheme
(ui-update! cx name procedure)
```

As ui-set-state!, with the state the procedure makes of the one the surface has.

Example:

```scheme
(ui-update! cx "*clock*" (lambda (state) (hash-insert state 'time "two")))
```
