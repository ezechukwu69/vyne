<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: ui

## `browser`

```scheme
(browser options)
```

Make a web page, for browsing: it is not a way to build interface, which components are for. Options: 'url the address to show, 'label the text read out when it takes the keyboard, which it must have, 'rows how many rows it has (all the room if not given), 'script a piece of JavaScript to run in the page and 'serial a number that says which script it is: it runs once each time the serial changes, not again when the surface is drawn again. The page reports back with events, which only an option that names a command receives, given the surface's name, the element's key, the event and its value by command-data: 'on-message gets what the page sends with window.vyne.postMessage(text) (text under 64 KiB; the page is not trusted, so check it), 'on-navigated the address after each load, 'on-title the page's title when it changes and 'on-link the address of a link that was chosen. Changing 'url from the one last shown makes the page go there. Only a window with a web view shows a page (a client says so by declaring browser); any other client is sent a line naming the address.

Example:

```scheme
(browser (list 'url "https://example.com" 'label "Example" 'on-navigated "note-address"))
```

## `canvas`

```scheme
(canvas options . items)
```

Make a drawing in data coordinates, for a chart or a graph. Options: 'bounds a list of xmin ymin xmax ymax, whole numbers (scale to thousandths where you need them), 'label the text read out when it takes the keyboard, which it must have, and 'rows how many rows it has, 8 if not given, 'grid n to make n data units a column across and a row up, drawn from the top left and not stretched to the room it has (a client that paints shapes; a terminal stretches), and 'otherwise an element sent in its place to a client that draws in cells, such as the terminal: the canvas then goes only to a client that paints shapes, where its 'label is what is read out, and every other client gets the element. The items are made by canvas-line, canvas-dashed, canvas-points, canvas-rect, canvas-box, canvas-area, canvas-text and canvas-axes, drawn in order, the later over the earlier, each in a named face. The graphical client paints it with shapes; the terminal client uses the Kitty graphics protocol where the terminal has it (VYNE\_CANVAS=kitty, braille or text overrides), else braille dots, else a line of text saying what it is. At most 512 items and 4,096 points to an item.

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

## `canvas-box`

```scheme
(canvas-box face x0 y0 x1 y1 fill width dashed)
```

An item of canvas: a box with rounded corners, its border width (0 to 4) in face, dashed if dashed is #t, and filled with the background of the face fill, or not filled if fill is #f: a card of a graph. A terminal draws its outline.

Example:

```scheme
(canvas-box 'ui-border 0 0 180 50 'raised 1 #f)
```

## `canvas-dashed`

```scheme
(canvas-dashed face x y x y . more)
```

An item of canvas: a dashed line through two or more points, each given as an x and a y. A terminal draws it as canvas-line does.

Example:

```scheme
(canvas-dashed 'ui-muted 0 2 50 8)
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

Make an element that puts the elements inside it one under another. The first argument may be a list of options before them: 'gap n for rows left between them, 'align 'start, 'center or 'end for where each is across, and 'follow #t, which on the outermost element of a surface keeps its end in view when it is taller than its window, as a chat does, 'wheel #t, which on the outermost element gives the component's handler the wheel over its window as the event wheel, whose ui-event-value is how many lines, less than 0 for up, and 'inset n, which on the outermost element stands it n columns in from the edge of its window.

Example:

```scheme
(column (list 'gap 1) (text "one") (text "two"))
```

## `decorate-hover!`

```scheme
(decorate-hover! cx buffer key start end text)
```

Show text (Markdown, at most 4,096 bytes) beside the cursor while it is within bytes start up to end of the buffer of a name; the same key replaces it. It grows and shrinks with the text as a range does. Owner and limits as decorate-line!.

Example:

```scheme
(decorate-hover! cx "main.rs" "todo" 10 14 "Left for later")
```

## `decorate-line!`

```scheme
(decorate-line! cx buffer key line kind text face . command)
```

Draw on a line of the buffer of a name, from zero, once the command ends: kind is 'gutter (a mark beside the line, which gives way to a diagnostic's), 'end (text after the line's), 'margin (text before the line's own, written within it, which a window that wraps its lines does not show), 'below (a row of its own after the line) or 'above (a row before it, which names a command, if given, that the click on it runs; a client that does not lay such a row out writes it after the line). Calling it again with the same key and line replaces it. The decoration belongs to the package that is loading, else to you, and goes with it; at most 5,000 a buffer.

Example:

```scheme
(decorate-line! cx "main.rs" "todo" 3 'gutter "●" 'warning)
```

## `decorate-range!`

```scheme
(decorate-range! cx buffer key start end face)
```

Put a face over bytes start up to end of the buffer of a name, once the command ends, under selections; the same key replaces it. Owner and limits as decorate-line!.

Example:

```scheme
(decorate-range! cx "main.rs" "todo" 10 14 'warning)
```

## `define-component`

```scheme
(define-component name render . more)
```

Declare a component of a name, in the place of one of the same name. The procedure render is given a state and returns a tree of elements made by text, column, row, framed, spacer, separator, canvas or image. It is run when a surface is opened and each time its state is set, in the command that does it, so it should not wait; it may not change anything. The first state is the optional second of the rest, a table made by hash, #f for none; a handler for events is the first of the rest and is kept for the elements that can send them. Surfaces already open from a component of this name are drawn again with the new procedure and keep their state, when their next state is set. A picture pasted while a surface is shown (Cmd-V in the window, with no text on the clipboard) is kept in ~/.vyne/pasted, and the command its outermost element names by 'on-paste-image is given the surface's name, an empty key, the event paste-image and the picture's path by command-data; with none, the echo area says nothing here takes it.

Example:

```scheme
(define-component "clock"
  (lambda (state) (text (string-append "It is " (hash-ref state 'time))))
  #f
  (hash 'time "noon"))
```

## `define-context-entry!`

```scheme
(define-context-entry! where title command)
```

Add an entry to the context menu, which context-menu shows in the completion interface: where is 'text (everywhere), the name of a major mode, a buffer's name, or the kind of a surface's element ('list, 'tree, 'table, 'button, 'toggle, 'field or 'choice), for while that element has the keyboard. Choosing it runs the command. An entry of the same title and place is replaced. It belongs to the package that is loading, else to you.

Example:

```scheme
(define-context-entry! 'text "Format buffer" "format-buffer")
```

## `framed`

```scheme
(framed options-or-element . elements)
```

Make an element that draws a border round the elements inside it, put one under another. Options: 'title for text set in the top edge, 'border for 'line (the default), 'rounded or 'none, 'padding n for cells inside the border, 'face for the face whose colour the border is drawn in (the border colour if not given), 'grow #t to take a share of the width the others of its row leave (cards side by side), 'width n for how many columns it takes (all there are if not given), which a column with 'align 'center centres.

Example:

```scheme
(framed (list 'title "Load" 'border 'rounded) (text "fine"))
```

## `image`

```scheme
(image options)
```

Make a picture from a file: a PNG, JPEG, GIF, WebP or BMP. Options: 'path the absolute name of the file, 'label the text read out when it takes the keyboard, which it must have, and 'rows how many rows it has, 12 if not given. It is drawn whole, in its own shape, within the room it has. The window draws it; the terminal client sends a PNG to a terminal that speaks the Kitty graphics protocol (VYNE\_CANVAS=kitty or text overrides), and otherwise writes a line naming the file with its format and size. A file over 32 MiB or 64 million pixels is not loaded, and the element says so. A client that cannot draw pictures is sent a line of text.

Example:

```scheme
(image (list 'path "/home/me/logo.png" 'label "The logo" 'rows 8))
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

## `set-linked-text!`

```scheme
(set-linked-text! cx name parts)
```

As set-buffer-text!, from a list of parts, each a string or a ui-link, written one after another. The text is ordinary text: it can be moved in, searched and copied. A link's label is underlined in the colour of links; a click on it, or follow-text-link with the cursor on it, runs the command its 'on-activate names, which can read the target with command-data as the fourth of its four items. A link without 'on-activate is an error.

Example:

```scheme
(set-linked-text! cx "*notes*" (list "See " (ui-link "undo" "undo" 'on-activate "help-follow") "."))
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

Make an element of text. The content is a string, or a list of spans, each a list of a string and the name of a face, to write in different faces. A span may have a third item, the name of an icon (agent, board, branch, buffer, code, command, commit, config, directory, error, file, fix, function, image, logo, module, refactor, text, type, value or warning): the window draws it in the place of the string, as wide as the string is, and a terminal writes the string. Options are names each followed by a value: 'face for the face of a string, 'wrap #t to wrap at the edge instead of cutting the line with an ellipsis. Text is shown in the faces of the theme: ui-text unless another is named.

Example:

```scheme
(text "Processes" 'face 'ui-heading)
```

## `ui-button`

```scheme
(ui-button label . options)
```

Make a button, drawn \[ label ]. RET or SPC on it gives the handler the event activate, or runs the command that 'on-activate names. 'cap is a key written before the label as a key cap, and 'face the face whose colour a button's border and text take. 'variant is primary (filled in the accent, the face ui-button-primary), danger (filled in the error colour, ui-button-danger) or ghost (no border or fill, ui-button-ghost); a 'face given wins. With 'flat #t it is a row of a list instead, without a border: 'spans (a list of spans, each a string, a face and, if wanted, an icon, as in text) is written from the left, 'right (spans too, such as key caps or a state) against the right edge, and the whole width is highlighted while it has the keyboard; a flat button in a row takes the width the others leave, unless 'fit #t keeps it to its content. With 'click-only #t it is for the mouse: a click does what RET would, but it never takes the keyboard (TAB passes it), so a mode's keys stay the mode's.

Example:

```scheme
(ui-button "Refresh" 'on-activate "refresh-procs")
```

## `ui-card`

```scheme
(ui-card options . elements)
```

Make a card: a rounded border with padding round the elements inside it, put one under another, on the card colour (the face ui-card). The first argument is a list of options, those of framed ('title, 'face, 'grow, 'width), which may be empty.

Example:

```scheme
(ui-card (list 'title "Load") (text "fine"))
```

## `ui-chip`

```scheme
(ui-chip label . options)
```

Make a chip: a short word in a colour behind it, such as a state. 'tone is success, warning, info, error or muted (the default) and picks the face chip-success and so on; 'face names a face instead. The label is drawn with a space at each end, and in the colour as well as the word, so that it does not rest on colour alone.

Example:

```scheme
(ui-chip "running" 'tone 'info)
```

## `ui-choice`

```scheme
(ui-choice label options selected . options)
```

Make a choice of one among a list of texts, drawn label: ‹ option ›. The arrows and C-n and C-p move it, and the handler is given the event choose, whose ui-event-value is the number of the option from zero. selected is the number now chosen. With 'hide-label #t only ‹ option › is drawn, for a label put over it as a text; the label is still what is read out.

Example:

```scheme
(ui-choice "Sort by" (list "name" "cpu") 0)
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

## `ui-event-context`

```scheme
(ui-event-context)
```

Return the context (cx) of the command that is running the component's handler, for what only a command can do, such as ui-model-set! or prompt!. It is good only while the handler runs: do not keep it.

Example:

```scheme
(let ([cx (ui-event-context)]) (when cx (ui-model-filter! cx "*procs*" "procs" "vyne")))
```

## `ui-event-key`

```scheme
(ui-event-key event)
```

Return the key of the row an event happened to, or an empty string.

Example:

```scheme
(ui-event-key (list "*procs*" "row-1" "activate" ""))
```

## `ui-event-name`

```scheme
(ui-event-name event)
```

Return what happened, as text: activate, expand, collapse, toggle, sort, input, submit or choose, or tick for a timer. A handler is given no other, since selecting is too frequent.

Example:

```scheme
(ui-event-name (list "*procs*" "row-1" "activate" ""))
```

## `ui-event-surface`

```scheme
(ui-event-surface event)
```

Return the name of the surface an event of a handler came from.

Example:

```scheme
(ui-event-surface (list "*procs*" "row-1" "activate" ""))
```

## `ui-event-value`

```scheme
(ui-event-value event)
```

Return the value an event carries: the text of a field, "true" or "false" for a toggle, the number of an option of a choice; an empty string for those of lists and trees.

Example:

```scheme
(ui-event-value (list "*procs*" "row-1" "activate" ""))
```

## `ui-every!`

```scheme
(ui-every! cx surface seconds event)
```

Give the component's handler the event of a name (as text) every so many seconds while a window shows the surface, as a way to keep a clock or a chart up to date: at least one second, and none runs while nothing shows it. 0 ends it. The handler runs as for any event, within the same limits, and three refused renders in a row stop the surface. Its (ui-event-context) is the session showing the surface that last had a key.

Example:

```scheme
(ui-every! cx "*clock*" 1 "tick")
```

## `ui-every-hidden!`

```scheme
(ui-every-hidden! cx surface seconds event)
```

As ui-every!, but the event comes while no window shows the surface too, in the first session then: for a surface opened with ui-open-hidden!.

Example:

```scheme
(ui-every-hidden! cx "*clock*" 1 "tick")
```

## `ui-field`

```scheme
(ui-field label value . options)
```

Make a line of text to type in, drawn label: \[value]. 'placeholder is text shown dimmed while it is empty, in place of the label, which is still what is read out. 'focus #t gives it the keyboard when it starts asking for it, as any control can ask; asking again each render does not take it back from where TAB moved it. The field has a caret, drawn where the next character goes: typing inserts at it and DEL takes the character before it, \<delete> or C-d the one after; the left and right arrows (C-b, C-f) move it by a character, and Home and End (C-a, C-e) to the start and end of the line. C-n or TAB away are taken while it has the keyboard; each change of the text gives the handler the event input, whose ui-event-value is all the text, and RET gives submit. 'rows n makes it n lines tall: RET (and S-RET and C-j) then breaks the line instead of submitting, long lines wrap at the width, the up and down arrows (C-p, C-n) move the caret between lines, and the field scrolls to keep the caret in view; a field of one row scrolls sideways. A paste (the system's, C-y, which yanks here even where a mode uses it for more, or any command that yanks, as Evil's p run by name) goes in at the caret, its lines joined by spaces in a field of one row. 'width is how many columns it shows, 20 if not given; 'rows is how many lines, 1 if not given; 'grow #t makes it take the width its column gives it, or its share of what the rest of its row leaves, and 'width is then the least. With 'list "model", the field drives the list or tree of that model while it has the keyboard: C-n, C-p, the arrows, C-v and M-v move its cursor and RET activates its row (the first one if none is chosen), so that typing narrows and the choice is made without leaving the field. A list narrowed with ui-model-filter! shows what matched in the accent colour. The text stays text: it is not a buffer, so it has no undo, search or selection (use a buffer for more than a line), and it holds at most 4,096 bytes.

Example:

```scheme
(ui-field "Filter" "" 'width 24)
```

## `ui-fill`

```scheme
(ui-fill)
```

Make nothing that takes the width the others of its row leave, to put what follows it at the end of the row.

Example:

```scheme
(row (text "name") (ui-fill) (text "cpu"))
```

## `ui-focus!`

```scheme
(ui-focus! cx surface model)
```

After the command ends, give the keyboard of the surface of a name to the list, tree or table that shows the model of a name, or to the field or other control whose 'key it is, with its cursor on the first row if it is on none. A surface whose root has 'cursor-on-focus #t shows its cursor in the element with the keyboard alone, and puts it on the first row there when TAB brings the keyboard or the rows are replaced.

Example:

```scheme
(ui-focus! cx "*files*" "files")
```

## `ui-grid`

```scheme
(ui-grid columns . elements)
```

Make an element that puts the elements inside it in rows of this many, each column as wide as the room allows, each row as tall as its tallest. The first argument may instead be a list of options, with 'columns and 'gap.

Example:

```scheme
(ui-grid 2 (text "a") (text "b") (text "c") (text "d"))
```

## `ui-keycaps`

```scheme
(ui-keycaps keys)
```

Make spans, for text or the sides of ui-row-button: a key cap for each key of a space-separated chord such as "C-x C-f", each in the face vc-keycap. Show the keys that an element takes beside it, as the design does.

Example:

```scheme
(text (ui-keycaps "C-x C-f"))
```

## `ui-link`

```scheme
(ui-link label target . options)
```

Make a link, drawn label followed by an arrow, in the colour of links. RET or SPC on it, or a click, gives the handler the event activate, whose ui-event-value is the target (an address, a file name, or any text the handler understands), or runs the command that 'on-activate names; the command can read the target with command-data, as the fourth of its four items. It takes the keyboard as a button does and has the label read out.

Example:

```scheme
(ui-link "The guide" "https://example.com/guide" 'on-activate "open-link")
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

## `ui-model-cursor`

```scheme
(ui-model-cursor cx surface model)
```

Return the key of the row the cursor is on in the model of a name of the surface of a name, as it was when the command began, or an empty string if there is none.

Example:

```scheme
(ui-model-cursor cx "*files*" "files")
```

## `ui-model-filter!`

```scheme
(ui-model-filter! cx surface model text)
```

After the command ends, show only the rows of the model that have this text in a cell, in any case; an empty text shows them all. Rust does it, over every row.

Example:

```scheme
(ui-model-filter! cx "*procs*" "procs" "vyne")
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

## `ui-model-sort!`

```scheme
(ui-model-sort! cx surface model column descending)
```

After the command ends, sort the rows of the model by a column, from zero; numbers by value, the rest by text. The reader's S key does the same, a column at a time.

Example:

```scheme
(ui-model-sort! cx "*procs*" "procs" 1 #t)
```

## `ui-model-view!`

```scheme
(ui-model-view! cx surface model cursor open)
```

After the command ends, put the cursor of a tree's model on the row of the key cursor ("" leaves it where it is) and make exactly the rows of the keys in the list open.

Example:

```scheme
(ui-model-view! cx "*files*" "files" "a/b" (list "a"))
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

## `ui-open-hidden!`

```scheme
(ui-open-hidden! cx component name)
```

Open a surface as ui-open! does, but show it in no window: for one whose timer (ui-every-hidden!) does work in the background. ui-close! ends it.

Example:

```scheme
(ui-open-hidden! cx "clock" "*clock*")
```

## `ui-popup!`

```scheme
(ui-popup! cx component name)
```

After the command ends, open a surface of a name from the component of a name, as ui-open! does, but show it beside the cursor of the window with the keyboard, over the text, in place of in a window. It never takes the keyboard, and stays until ui-popup-close! or ui-close!. Only one is shown at a time; a second takes the place of the first. A client that cannot draw surfaces shows nothing.

Example:

```scheme
(ui-popup! cx "start-screen" "*start*")
```

## `ui-popup-beside!`

```scheme
(ui-popup-beside! cx component name above back)
```

As ui-popup!, put where asked: with above #t over the cursor's line where there is room, and not below; back is how many characters before the cursor it begins. A list in it shows the row its cursor is on as chosen (ui-model-view! puts it there), draws each row's icon before its text, and marks what ui-model-filter! matched.

Example:

```scheme
(ui-popup-beside! cx "start-screen" "*start*" #t 2)
```

## `ui-popup-close!`

```scheme
(ui-popup-close! cx)
```

After the command ends, take away the surface shown at the cursor by ui-popup!, leaving it open.

Example:

```scheme
(ui-popup-close! cx)
```

## `ui-progress`

```scheme
(ui-progress done . options)
```

Make a bar of how far something is: done is a number from 0 to 100, or #f when how far is not known (a spinner, drawn as moving text). It says the percentage in text too, so it does not rest on colour alone; 'label names it, as other elements are, and 'face is the face it is drawn in (ui-progress if not given).

Example:

```scheme
(ui-progress 40 'label "Indexing")
```

## `ui-row-button`

```scheme
(ui-row-button label left right . options)
```

Make a row of a list that takes the keyboard, as ui-button with 'flat #t does: label is what is read out, left the spans written from the left edge and right the spans against the right edge (ui-keycaps makes key caps for them), each a list of a string, a face and, if wanted, an icon. The other options are those of ui-button.

Example:

```scheme
(ui-row-button "Open" (list (list "Open" "ui-text")) (ui-keycaps "RET") 'key "open")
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

## `ui-scroll`

```scheme
(ui-scroll rows top element)
```

Make a window of this many rows onto an element taller than it, from row top (from zero). Only the parts of it that fit whole are drawn; the component keeps top in its state and changes it on the events of its own keys.

Example:

```scheme
(ui-scroll 5 0 (column (text "a") (text "b")))
```

## `ui-selection`

```scheme
(ui-selection label choices selected)
```

Make a column of toggles, one for each of a list of texts, for choosing several. selected is the list of the numbers that are chosen, from zero. The handler is given the event toggle for each flip, with ui-event-key the number of the option and ui-event-value "true" or "false". It is made of ui-toggle.

Example:

```scheme
(ui-selection "Columns" (list "name" "cpu") (list 0))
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

## `ui-split`

```scheme
(ui-split direction divide first second)
```

Make two elements side by side ('row) or one over the other ('column) with a rule between, the first taking this many columns or rows.

Example:

```scheme
(ui-split 'row 20 (text "tree") (text "detail"))
```

## `ui-stack`

```scheme
(ui-stack shown . elements)
```

Make an element that shows only one of the elements inside it, the one of this number from zero: a switcher for tabs, not layers.

Example:

```scheme
(ui-stack 1 (text "first") (text "second"))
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

## `ui-table`

```scheme
(ui-table model columns . options)
```

As ui-list, for rows of several cells: columns is a list of the names of the columns, and each row of the model ends with its other cells after the face (ui-table-row makes one). S sorts by the next column, and by the first again the other way round after the last; the handler is given the event sort with the column. Sorting and ui-model-filter! are done in Rust, over every row of the model, not only those shown.

Example:

```scheme
(ui-table "procs" (list "Name" "CPU") 'label "Processes" 'rows 12)
```

## `ui-table-row`

```scheme
(ui-table-row key . cells)
```

Make a row of a table for ui-model-set!: its key, then its cells, the first of which is the text of the row. A cell after it is text, a list of its text and a face, or a list of such lists, which is spans in their own faces (key caps beside their labels); the text of that cell is the spans' joined.

Example:

```scheme
(ui-table-row "1" "vyne" "12")
```

## `ui-task!`

```scheme
(ui-task! cx surface name command procedure)
```

As start-task!, for work that belongs to a surface: closing the surface cancels the task, so that its answer does not arrive at nothing. Returns the task's number.

Example:

```scheme
(ui-task! cx "*procs*" "processes" "procs-done" (lambda () (list "vyne")))
```

## `ui-toggle`

```scheme
(ui-toggle label checked . options)
```

Make a switch, drawn \[x] or \[ ] before its label. RET or SPC flips it at once and gives the handler the event toggle, whose ui-event-value is "true" or "false"; the handler keeps it in the state it renders from. 'key names what ui-event-key says, for telling several apart.

Example:

```scheme
(ui-toggle "Show hidden" #f)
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

## `undecorate!`

```scheme
(undecorate! cx buffer . key)
```

Take back your decorations of the buffer of a name, those of the key if given, otherwise all of yours; another owner's stay.

Example:

```scheme
(undecorate! cx "main.rs" "todo")
```
