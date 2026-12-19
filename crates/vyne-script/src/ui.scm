;; Plugin user interface: components that make trees of elements, and surfaces that a
;; window shows. See docs/features/ui.md and docs/m20-plugin-ui-plan.md.
;;
;; A component is a procedure from a state to a tree. A surface is one instance of it,
;; held by a buffer that holds no text, so display rules, panels, tabs and workspaces
;; place it as they place any buffer. The state is data (flags, whole numbers, text,
;; lists and tables) and Rust keeps it; the procedures stay here.

(%document! "ui-schema-version"
            "ui"
            ""
            "Return the number of the version of the elements a component may make: what each kind of element is called and what its attributes mean. It goes up only when one of those changes what it did."
            "(ui-schema-version)")

(define (ui-schema-version)
  1)

;; The components defined, by name: a list of the render procedure, the handler (or #f)
;; and the first state.
(define %ui-components (hash))

;; The component each open surface was made from, and the state it has, by surface name.
;; Rust keeps the state too; this copy is what the procedures are given. Who made each
;; component (the package being loaded, or user) and so owns its surfaces.
(define %ui-of (hash))
(define %ui-owners (hash))
(define %ui-component-owners (hash))
(define %ui-states (hash))

(%document! "define-component"
            "ui"
            "name render . more"
            "Declare a component of a name, in the place of one of the same name. The procedure render is given a state and returns a tree of elements made by text, column, row, framed, spacer, separator, canvas or image. It is run when a surface is opened and each time its state is set, in the command that does it, so it should not wait; it may not change anything. The first state is the optional second of the rest, a table made by hash, #f for none; a handler for events is the first of the rest and is kept for the elements that can send them. Surfaces already open from a component of this name are drawn again with the new procedure and keep their state, when their next state is set. A picture pasted while a surface is shown (Cmd-V in the window, with no text on the clipboard) is kept in ~/.vyne/pasted, and the command its outermost element names by 'on-paste-image is given the surface's name, an empty key, the event paste-image and the picture's path by command-data; with none, the echo area says nothing here takes it."
            "(define-component \"clock\"\n  (lambda (state) (text (string-append \"It is \" (hash-ref state 'time))))\n  #f\n  (hash 'time \"noon\"))")

(define (define-component name render . more)
  (define called (%name name))
  (unless (function? render)
    (error "a component needs a procedure that makes its tree, not" render))
  (define handler (if (pair? more) (car more) #f))
  (define initial (if (and (pair? more) (pair? (cdr more))) (car (cdr more)) (hash)))
  (define owner (or %loading-package "user"))
  (set! %ui-component-owners (hash-insert %ui-component-owners called owner))
  (set! %ui-components (hash-insert %ui-components called (list render handler initial)))
  ;; An unloaded package takes its components back.
  (%package-note! (lambda ()
                    (set! %ui-components (hash-remove %ui-components called))
                    (set! %ui-component-owners (hash-remove %ui-component-owners called)))))

(define (%ui-component called)
  (define found (hash-try-get %ui-components called))
  (if found
      found
      (error "there is no component named" called)))

;; The tree a component makes of a state.
(define (%ui-render component state)
  ((car component) state))

(%document! "ui-open!"
            "ui"
            "cx component name"
            "After the command ends, open a surface of a name from the component of a name, in the state the component began with, and show it where the display rules say, as display-buffer does a buffer: panel-left and the like apply. The name is also that of the buffer that holds it. Opening a name that is open again draws it afresh from the first state. A surface is not given the keyboard unless the command was run by the user and a display rule asks for it. At most 64 surfaces are open at once for the user."
            "(ui-open! cx \"clock\" \"*clock*\")")

(define (ui-open! cx component name)
  (ui-open-hidden! cx component name)
  (display-buffer cx name))

(%document! "ui-open-hidden!"
            "ui"
            "cx component name"
            "Open a surface as ui-open! does, but show it in no window: for one whose timer (ui-every-hidden!) does work in the background. ui-close! ends it."
            "(ui-open-hidden! cx \"clock\" \"*clock*\")")

(define (ui-open-hidden! cx component name)
  (define made (%ui-component (%name component)))
  (define state (car (cdr (cdr made))))
  (define tree (%ui-render made state))
  (define owner (or (hash-try-get %ui-component-owners (%name component)) "user"))
  (set! %ui-of (hash-insert %ui-of name (%name component)))
  (set! %ui-owners (hash-insert %ui-owners name owner))
  (set! %ui-states (hash-insert %ui-states name state))
  ;; The line a client that cannot draw surfaces shows in its place.
  (set-buffer-text! cx name (string-append name ": a surface, which this client cannot draw"))
  (%ui-open! cx name owner (%name component) state tree))

(%document! "ui-set-state!"
            "ui"
            "cx name state"
            "After the command ends, give the surface of a name a new state and draw it again from the tree its component makes of it. A state that is over its limit of a megabyte, or a tree over its limits (5,000 elements, 16 levels, 256 KiB of text), is refused with an error naming which, and the surface keeps what it had."
            "(ui-set-state! cx \"*clock*\" (hash 'time \"one\"))")

(define (ui-set-state! cx name state)
  (define called (hash-try-get %ui-of name))
  (unless called
    (error "there is no surface named" name))
  ;; A render that fails leaves the surface as it was, tells the user, and the third
  ;; in a row stops it.
  (define tree
    (with-handler
     (lambda (failure) (%ui-failed! cx name (to-string failure)) #f)
     (%ui-render (%ui-component called) state)))
  (when tree
    (%ui-update! cx name state tree)
    (set! %ui-states (hash-insert %ui-states name state))))

(%document! "ui-state"
            "ui"
            "name"
            "Return the state of the surface of a name as it was last set in this session, or #f if there is none."
            "(ui-state \"*clock*\")")

(define (ui-state name)
  (hash-try-get %ui-states name))

(%document! "ui-update!"
            "ui"
            "cx name procedure"
            "As ui-set-state!, with the state the procedure makes of the one the surface has."
            "(ui-update! cx \"*clock*\" (lambda (state) (hash-insert state 'time \"two\")))")

(define (ui-update! cx name procedure)
  (define state (ui-state name))
  (unless state
    (error "there is no surface named" name))
  (ui-set-state! cx name (procedure state)))

;; The tasks a surface started, by its name, to be cancelled when it closes.
(define %ui-tasks (hash))

(%document! "ui-close!"
            "ui"
            "cx name"
            "After the command ends, end the surface of a name and close its buffer, with the windows that showed it showing what they showed before. A name with no surface is left alone."
            "(ui-close! cx \"*clock*\")")

(define (ui-close! cx name)
  (if (hash-try-get %ui-of name)
      (begin
        (set! %ui-of (hash-remove %ui-of name))
        (set! %ui-owners (hash-remove %ui-owners name))
        (set! %ui-states (hash-remove %ui-states name))
        (%ui-close! cx name)
        (%ui-every! cx name 0 "")
        (for-each (lambda (task) (cancel-task! cx task))
                  (or (hash-try-get %ui-tasks name) (list)))
        (set! %ui-tasks (hash-remove %ui-tasks name))
        (let ([id (buffer-id cx name)])
          (if id (kill-buffer! cx id) #f)))
      #f))

;;; Elements. Each makes a node: ("%node" kind attributes children), which Rust reads.

(define (%ui-node kind attributes children)
  (list "%node" kind attributes children))

(define (%ui-node? value)
  (and (list? value) (pair? value) (equal? (car value) "%node")))

;; Options as 'name value 'name value, in attributes as lists of a name and a value.
(define (%ui-options options)
  (cond
    [(null? options) (list)]
    [(null? (cdr options)) (error "options are names each followed by a value, not" options)]
    [else (cons (list (%name (car options)) (car (cdr options)))
                (%ui-options (cdr (cdr options))))]))

;; Arguments that begin with a list of options, or do not, as the elements inside.
(define (%ui-attributes parts)
  (if (and (pair? parts) (not (%ui-node? (car parts))) (list? (car parts)))
      (%ui-options (car parts))
      (list)))

(define (%ui-children parts)
  (if (and (pair? parts) (not (%ui-node? (car parts))) (list? (car parts)))
      (cdr parts)
      parts))

(%document! "text"
            "ui"
            "content . options"
            "Make an element of text. The content is a string, or a list of spans, each a list of a string and the name of a face, to write in different faces. A span may have a third item, the name of an icon (agent, board, branch, buffer, code, command, commit, config, directory, error, file, fix, function, image, logo, module, refactor, text, type, value or warning): the window draws it in the place of the string, as wide as the string is, and a terminal writes the string. Options are names each followed by a value: 'face for the face of a string, 'wrap #t to wrap at the edge instead of cutting the line with an ellipsis. Text is shown in the faces of the theme: ui-text unless another is named."
            "(text \"Processes\" 'face 'ui-heading)")

(define (text content . options)
  (define given
    (if (string? content)
        (list (list "text" content))
        (list (list "spans" (map (lambda (span) (cons (car span) (map %name (cdr span)))) content)))))
  (%ui-node "text" (append given (%ui-options options)) (list)))

(%document! "column"
            "ui"
            "options-or-element . elements"
            "Make an element that puts the elements inside it one under another. The first argument may be a list of options before them: 'gap n for rows left between them, 'align 'start, 'center or 'end for where each is across, and 'follow #t, which on the outermost element of a surface keeps its end in view when it is taller than its window, as a chat does, 'wheel #t, which on the outermost element gives the component's handler the wheel over its window as the event wheel, whose ui-event-value is how many lines, less than 0 for up, and 'inset n, which on the outermost element stands it n columns in from the edge of its window."
            "(column (list 'gap 1) (text \"one\") (text \"two\"))")

(define (column . parts)
  (%ui-node "column" (%ui-attributes parts) (%ui-children parts)))

(%document! "row"
            "ui"
            "options-or-element . elements"
            "Make an element that puts the elements inside it side by side. Its options are those of column; 'gap is in columns."
            "(row (list 'gap 2) (text \"name\") (text \"cpu\"))")

(define (row . parts)
  (%ui-node "row" (%ui-attributes parts) (%ui-children parts)))

(%document! "framed"
            "ui"
            "options-or-element . elements"
            "Make an element that draws a border round the elements inside it, put one under another. Options: 'title for text set in the top edge, 'border for 'line (the default), 'rounded or 'none, 'padding n for cells inside the border, 'face for the face whose colour the border is drawn in (the border colour if not given), 'grow #t to take a share of the width the others of its row leave (cards side by side), 'width n for how many columns it takes (all there are if not given), which a column with 'align 'center centres."
            "(framed (list 'title \"Load\" 'border 'rounded) (text \"fine\"))")

(define (framed . parts)
  (%ui-node "box" (%ui-attributes parts) (%ui-children parts)))

(%document! "spacer"
            "ui"
            "size"
            "Make an element of blank cells: a number of columns in a row, or of rows in a column."
            "(row (text \"a\") (spacer 2) (text \"b\"))")

(define (spacer size)
  (%ui-node "spacer" (list (list "size" size)) (list)))

(%document! "separator"
            "ui"
            ""
            "Make an element that draws a line across the room it has, along a column or a row."
            "(column (text \"a\") (separator) (text \"b\"))")

(define (separator)
  (%ui-node "separator" (list) (list)))

(%document! "canvas"
            "ui"
            "options . items"
            "Make a drawing in data coordinates, for a chart or a graph. Options: 'bounds a list of xmin ymin xmax ymax, whole numbers (scale to thousandths where you need them), 'label the text read out when it takes the keyboard, which it must have, and 'rows how many rows it has, 8 if not given, 'grid n to make n data units a column across and a row up, drawn from the top left and not stretched to the room it has (a client that paints shapes; a terminal stretches), and 'otherwise an element sent in its place to a client that draws in cells, such as the terminal: the canvas then goes only to a client that paints shapes, where its 'label is what is read out, and every other client gets the element. The items are made by canvas-line, canvas-dashed, canvas-points, canvas-rect, canvas-box, canvas-area, canvas-text and canvas-axes, drawn in order, the later over the earlier, each in a named face. The graphical client paints it with shapes; the terminal client uses the Kitty graphics protocol where the terminal has it (VYNE_CANVAS=kitty, braille or text overrides), else braille dots, else a line of text saying what it is. At most 512 items and 4,096 points to an item."
            "(canvas (list 'bounds (list 0 0 100 10) 'label \"CPU use\" 'rows 6)\n  (canvas-axes 'ui-border 4 2)\n  (canvas-line 'ui-progress 0 2 50 8 100 4))")

(define (canvas options . items)
  (define otherwise (member 'otherwise options))
  (define rest (let strip ([left options])
                 (cond [(null? left) (list)]
                       [(eq? (car left) 'otherwise) (strip (cddr left))]
                       [else (cons (car left) (cons (cadr left) (strip (cddr left))))])))
  (%ui-node "canvas" (append (%ui-options rest) (list (list "items" items)))
            (if otherwise (list (cadr otherwise)) (list))))

(%document! "image"
            "ui"
            "options"
            "Make a picture from a file: a PNG, JPEG, GIF, WebP or BMP. Options: 'path the absolute name of the file, 'label the text read out when it takes the keyboard, which it must have, and 'rows how many rows it has, 12 if not given. It is drawn whole, in its own shape, within the room it has. The window draws it; the terminal client sends a PNG to a terminal that speaks the Kitty graphics protocol (VYNE_CANVAS=kitty or text overrides), and otherwise writes a line naming the file with its format and size. A file over 32 MiB or 64 million pixels is not loaded, and the element says so. A client that cannot draw pictures is sent a line of text."
            "(image (list 'path \"/home/me/logo.png\" 'label \"The logo\" 'rows 8))")

(define (image options)
  (%ui-node "image" (%ui-options options) (list)))

(%document! "browser"
            "ui"
            "options"
            "Make a web page, for browsing: it is not a way to build interface, which components are for. Options: 'url the address to show, 'label the text read out when it takes the keyboard, which it must have, 'rows how many rows it has (all the room if not given), 'script a piece of JavaScript to run in the page and 'serial a number that says which script it is: it runs once each time the serial changes, not again when the surface is drawn again. The page reports back with events, which only an option that names a command receives, given the surface's name, the element's key, the event and its value by command-data: 'on-message gets what the page sends with window.vyne.postMessage(text) (text under 64 KiB; the page is not trusted, so check it), 'on-navigated the address after each load, 'on-title the page's title when it changes and 'on-link the address of a link that was chosen. Changing 'url from the one last shown makes the page go there. Only a window with a web view shows a page (a client says so by declaring browser); any other client is sent a line naming the address."
            "(browser (list 'url \"https://example.com\" 'label \"Example\" 'on-navigated \"note-address\"))")

(define (browser options)
  (%ui-node "browser" (%ui-options options) (list)))

(%document! "canvas-line"
            "ui"
            "face x y x y . more"
            "An item of canvas: a line through two or more points, each given as an x and a y."
            "(canvas-line 'ui-progress 0 2 50 8 100 4)")

(define (canvas-line face . points)
  (cons "line" (cons (%name face) points)))

(%document! "canvas-dashed"
            "ui"
            "face x y x y . more"
            "An item of canvas: a dashed line through two or more points, each given as an x and a y. A terminal draws it as canvas-line does."
            "(canvas-dashed 'ui-muted 0 2 50 8)")

(define (canvas-dashed face . points)
  (cons "dashed" (cons (%name face) points)))

(%document! "canvas-box"
            "ui"
            "face x0 y0 x1 y1 fill width dashed"
            "An item of canvas: a box with rounded corners, its border width (0 to 4) in face, dashed if dashed is #t, and filled with the background of the face fill, or not filled if fill is #f: a card of a graph. A terminal draws its outline."
            "(canvas-box 'ui-border 0 0 180 50 'raised 1 #f)")

(define (canvas-box face x0 y0 x1 y1 fill width dashed)
  (list "box" (%name face) x0 y0 x1 y1 (if fill (%name fill) "") width (if dashed 1 0)))

(%document! "canvas-points"
            "ui"
            "face . points"
            "An item of canvas: a dot at each point, given as an x and a y each."
            "(canvas-points 'ui-link 10 3 20 7)")

(define (canvas-points face . points)
  (cons "points" (cons (%name face) points)))

(%document! "canvas-rect"
            "ui"
            "face x0 y0 x1 y1"
            "An item of canvas: a filled rectangle, such as a bar of a chart."
            "(canvas-rect 'ui-progress 10 0 20 6)")

(define (canvas-rect face x0 y0 x1 y1)
  (list "rect" (%name face) x0 y0 x1 y1))

(%document! "canvas-area"
            "ui"
            "face baseline x y x y . more"
            "An item of canvas: the space between a line through two or more points and a horizontal baseline, filled."
            "(canvas-area 'ui-progress 0 0 10 4 20 7)")

(define (canvas-area face baseline . points)
  (cons "area" (cons (%name face) (cons baseline points))))

(%document! "canvas-text"
            "ui"
            "face x y label"
            "An item of canvas: a label written from a point. A terminal writes it on its cells, so it is placed on the nearest."
            "(canvas-text 'ui-muted 5 9 \"peak\")")

(define (canvas-text face x y label)
  (list "text" (%name face) x y label))

(%document! "canvas-axes"
            "ui"
            "face xticks yticks"
            "An item of canvas: rules along the left and bottom edges, with this many ticks on each."
            "(canvas-axes 'ui-border 4 2)")

(define (canvas-axes face xticks yticks)
  (list "axes" (%name face) xticks yticks))
;;; Lists and trees, which show the rows of a model that Rust keeps.

(%document! "ui-list"
            "ui"
            "model . options"
            "Make an element that shows the rows of the model of a name, one a line, with a cursor that keys move (C-n and C-p, the arrows, C-v and M-v, M-< and M->), RET to activate a row. The element has a label, as every element that can take the keyboard must: 'label \"text\" (read out when it takes the keyboard), 'rows how many lines it has, 10 if not given, 'on-activate and 'on-select the name of a command to run for the event, given the surface's name, the row's key and the event by command-data. Without an 'on-activate, the component's handler is given the event."
            "(ui-list \"procs\" 'label \"Processes\" 'rows 12)")

(define (ui-list model . options)
  (%ui-node "list" (append (list (list "model" model)) (%ui-options options)) (list)))

(%document! "ui-tree"
            "ui"
            "model . options"
            "As ui-list, for rows that have a parent: a row with children shows as closed or open, which C-f and right (open), C-b and left (close) and SPC change. Opening a row gives the component's handler the event expand, in which it loads the children with ui-model-add!, if they are not there; the same names of options apply, and 'on-expand and 'on-collapse name commands."
            "(ui-tree \"files\" 'label \"Files\" 'rows 20)")

(define (ui-tree model . options)
  (%ui-node "tree" (append (list (list "model" model)) (%ui-options options)) (list)))

(%document! "ui-model-set!"
            "ui"
            "cx surface model rows"
            "After the command ends, replace the rows of the model of a name of the surface of a name with rows, each a list of a key (text, unique in the model), the key of its parent (\"\" for none), the text, and optionally an icon, whether it has children (#t or #f) and a face. At most 50,000 rows at a time, a million in all; a batch past that is refused."
            "(ui-model-set! cx \"*files*\" \"files\" (list (list \"a\" \"\" \"src\" \"\" #t)))")

(define (ui-model-set! cx surface model rows)
  (%ui-rows! cx surface model rows #f))

(%document! "ui-model-add!"
            "ui"
            "cx surface model rows"
            "As ui-model-set!, but keeping the rows there: a row of a key that is already there takes its place."
            "(ui-model-add! cx \"*files*\" \"files\" (list (list \"a/b\" \"a\" \"main.rs\")))")

(define (ui-model-add! cx surface model rows)
  (%ui-rows! cx surface model rows #t))

(%document! "ui-model-remove!"
            "ui"
            "cx surface model keys"
            "After the command ends, take the rows of these keys, and those under them, out of the model."
            "(ui-model-remove! cx \"*files*\" \"files\" (list \"a\"))")

(define (ui-model-remove! cx surface model keys)
  (%ui-remove-rows! cx surface model keys))

;; Opens a surface for a popup: no window shows it.
(%document! "ui-popup!"
            "ui"
            "cx component name"
            "After the command ends, open a surface of a name from the component of a name, as ui-open! does, but show it beside the cursor of the window with the keyboard, over the text, in place of in a window. It never takes the keyboard, and stays until ui-popup-close! or ui-close!. Only one is shown at a time; a second takes the place of the first. A client that cannot draw surfaces shows nothing."
            "(ui-popup! cx \"start-screen\" \"*start*\")")

(define (ui-popup! cx component name)
  (ui-popup-beside! cx component name #f 0))

(%document! "ui-popup-beside!"
            "ui"
            "cx component name above back"
            "As ui-popup!, put where asked: with above #t over the cursor's line where there is room, and not below; back is how many characters before the cursor it begins. A list in it shows the row its cursor is on as chosen (ui-model-view! puts it there), draws each row's icon before its text, and marks what ui-model-filter! matched."
            "(ui-popup-beside! cx \"start-screen\" \"*start*\" #t 2)")

(define (ui-popup-beside! cx component name above back)
  (define made (%ui-component (%name component)))
  (define state (car (cdr (cdr made))))
  (define tree (%ui-render made state))
  (define owner (or (hash-try-get %ui-component-owners (%name component)) "user"))
  (set! %ui-of (hash-insert %ui-of name (%name component)))
  (set! %ui-owners (hash-insert %ui-owners name owner))
  (set! %ui-states (hash-insert %ui-states name state))
  (set-buffer-text! cx name (string-append name ": a surface, which this client cannot draw"))
  (%ui-open! cx name owner (%name component) state tree)
  (%ui-popup! cx name above back))

(%document! "ui-popup-close!"
            "ui"
            "cx"
            "After the command ends, take away the surface shown at the cursor by ui-popup!, leaving it open."
            "(ui-popup-close! cx)")

(define (ui-popup-close! cx)
  (%ui-popup! cx "" #f 0))

;; The model's cursor key, or "" when there is none. Read at the time of the command.
(%document! "ui-model-cursor"
            "ui"
            "cx surface model"
            "Return the key of the row the cursor is on in the model of a name of the surface of a name, as it was when the command began, or an empty string if there is none."
            "(ui-model-cursor cx \"*files*\" \"files\")")

(define (ui-model-cursor cx surface model)
  (%ui-cursor cx surface model))

(%document! "ui-model-view!"
            "ui"
            "cx surface model cursor open"
            "After the command ends, put the cursor of a tree's model on the row of the key cursor (\"\" leaves it where it is) and make exactly the rows of the keys in the list open."
            "(ui-model-view! cx \"*files*\" \"files\" \"a/b\" (list \"a\"))")

(define (ui-model-view! cx surface model cursor open)
  (%ui-view! cx surface model cursor open))

(%document! "ui-focus!"
            "ui"
            "cx surface model"
            "After the command ends, give the keyboard of the surface of a name to the list, tree or table that shows the model of a name, or to the field or other control whose 'key it is, with its cursor on the first row if it is on none. A surface whose root has 'cursor-on-focus #t shows its cursor in the element with the keyboard alone, and puts it on the first row there when TAB brings the keyboard or the rows are replaced."
            "(ui-focus! cx \"*files*\" \"files\")")

(define (ui-focus! cx surface model)
  (%ui-focus! cx surface model))

;;; Tables and progress.

(%document! "ui-table"
            "ui"
            "model columns . options"
            "As ui-list, for rows of several cells: columns is a list of the names of the columns, and each row of the model ends with its other cells after the face (ui-table-row makes one). S sorts by the next column, and by the first again the other way round after the last; the handler is given the event sort with the column. Sorting and ui-model-filter! are done in Rust, over every row of the model, not only those shown."
            "(ui-table \"procs\" (list \"Name\" \"CPU\") 'label \"Processes\" 'rows 12)")

(define (ui-table model columns . options)
  (%ui-node "table"
            (append (list (list "model" model) (list "columns" columns)) (%ui-options options))
            (list)))

(%document! "ui-table-row"
            "ui"
            "key . cells"
            "Make a row of a table for ui-model-set!: its key, then its cells, the first of which is the text of the row. A cell after it is text, a list of its text and a face, or a list of such lists, which is spans in their own faces (key caps beside their labels); the text of that cell is the spans' joined."
            "(ui-table-row \"1\" \"vyne\" \"12\")")

(define (ui-table-row key first . cells)
  (append (list key "" first "" #f "") cells))

(%document! "ui-progress"
            "ui"
            "done . options"
            "Make a bar of how far something is: done is a number from 0 to 100, or #f when how far is not known (a spinner, drawn as moving text). It says the percentage in text too, so it does not rest on colour alone; 'label names it, as other elements are, and 'face is the face it is drawn in (ui-progress if not given)."
            "(ui-progress 40 'label \"Indexing\")")

(define (ui-progress done . options)
  (%ui-node "progress" (append (list (list "done" done)) (%ui-options options)) (list)))

(%document! "ui-model-filter!"
            "ui"
            "cx surface model text"
            "After the command ends, show only the rows of the model that have this text in a cell, in any case; an empty text shows them all. Rust does it, over every row."
            "(ui-model-filter! cx \"*procs*\" \"procs\" \"vyne\")")

(define (ui-model-filter! cx surface model text)
  (%ui-filter! cx surface model text))

(%document! "ui-model-sort!"
            "ui"
            "cx surface model column descending"
            "After the command ends, sort the rows of the model by a column, from zero; numbers by value, the rest by text. The reader's S key does the same, a column at a time."
            "(ui-model-sort! cx \"*procs*\" \"procs\" 1 #t)")

(define (ui-model-sort! cx surface model column descending)
  (%ui-sort! cx surface model column descending))

(%document! "ui-every!"
            "ui"
            "cx surface seconds event"
            "Give the component's handler the event of a name (as text) every so many seconds while a window shows the surface, as a way to keep a clock or a chart up to date: at least one second, and none runs while nothing shows it. 0 ends it. The handler runs as for any event, within the same limits, and three refused renders in a row stop the surface. Its (ui-event-context) is the session showing the surface that last had a key."
            "(ui-every! cx \"*clock*\" 1 \"tick\")")

(define (ui-every! cx surface seconds event)
  (%ui-every! cx surface seconds event))

(%document! "ui-every-hidden!"
            "ui"
            "cx surface seconds event"
            "As ui-every!, but the event comes while no window shows the surface too, in the first session then: for a surface opened with ui-open-hidden!."
            "(ui-every-hidden! cx \"*clock*\" 1 \"tick\")")

(define (ui-every-hidden! cx surface seconds event)
  (%ui-every-hidden! cx surface seconds event))

(%document! "ui-task!"
            "ui"
            "cx surface name command procedure"
            "As start-task!, for work that belongs to a surface: closing the surface cancels the task, so that its answer does not arrive at nothing. Returns the task's number."
            "(ui-task! cx \"*procs*\" \"processes\" \"procs-done\" (lambda () (list \"vyne\")))")

(define (ui-task! cx surface name command procedure)
  (define id (start-task! cx name command procedure))
  (set! %ui-tasks
        (hash-insert %ui-tasks surface (cons id (or (hash-try-get %ui-tasks surface) (list)))))
  id)

;;; Controls: elements that take keys of their own. Each has a label, which is read out
;;; when it takes the keyboard (TAB and M-TAB move between them), and gives the
;;; component's handler an event; the value is ui-event-value.

(%document! "ui-button"
            "ui"
            "label . options"
            "Make a button, drawn [ label ]. RET or SPC on it gives the handler the event activate, or runs the command that 'on-activate names. 'cap is a key written before the label as a key cap, and 'face the face whose colour a button's border and text take. 'variant is primary (filled in the accent, the face ui-button-primary), danger (filled in the error colour, ui-button-danger) or ghost (no border or fill, ui-button-ghost); a 'face given wins. With 'flat #t it is a row of a list instead, without a border: 'spans (a list of spans, each a string, a face and, if wanted, an icon, as in text) is written from the left, 'right (spans too, such as key caps or a state) against the right edge, and the whole width is highlighted while it has the keyboard; a flat button in a row takes the width the others leave, unless 'fit #t keeps it to its content. With 'click-only #t it is for the mouse: a click does what RET would, but it never takes the keyboard (TAB passes it), so a mode's keys stay the mode's."
            "(ui-button \"Refresh\" 'on-activate \"refresh-procs\")")

(define (ui-button label . options)
  (%ui-node "button" (append (list (list "label" label)) (%ui-options options)) (list)))

(%document! "ui-row-button"
            "ui"
            "label left right . options"
            "Make a row of a list that takes the keyboard, as ui-button with 'flat #t does: label is what is read out, left the spans written from the left edge and right the spans against the right edge (ui-keycaps makes key caps for them), each a list of a string, a face and, if wanted, an icon. The other options are those of ui-button."
            "(ui-row-button \"Open\" (list (list \"Open\" \"ui-text\")) (ui-keycaps \"RET\") 'key \"open\")")

(define (ui-row-button label left right . options)
  (apply ui-button label 'flat #t 'spans left 'right right options))

(define %ui-flat ui-row-button)

(%document! "ui-fill"
            "ui"
            ""
            "Make nothing that takes the width the others of its row leave, to put what follows it at the end of the row."
            "(row (text \"name\") (ui-fill) (text \"cpu\"))")

(define (ui-fill) (framed (list 'border 'none)))

(define (%ui-grow) (ui-fill))

(%document! "ui-keycaps"
            "ui"
            "keys"
            "Make spans, for text or the sides of ui-row-button: a key cap for each key of a space-separated chord such as \"C-x C-f\", each in the face vc-keycap. Show the keys that an element takes beside it, as the design does."
            "(text (ui-keycaps \"C-x C-f\"))")

(define (ui-keycaps keys)
  (apply append
         (map (lambda (key) (list (list (string-append " " key " ") "vc-keycap") (list " " "ui-text")))
              (split-many keys " "))))

(define (%ui-keycaps keys) (ui-keycaps keys))

(%document! "ui-chip"
            "ui"
            "label . options"
            "Make a chip: a short word in a colour behind it, such as a state. 'tone is success, warning, info, error or muted (the default) and picks the face chip-success and so on; 'face names a face instead. The label is drawn with a space at each end, and in the colour as well as the word, so that it does not rest on colour alone."
            "(ui-chip \"running\" 'tone 'info)")

(define (ui-chip label . options)
  (define given (%ui-options options))
  (define (option name otherwise)
    (let ([found (filter (lambda (pair) (equal? (car pair) name)) given)])
      (if (null? found) otherwise (car (cdr (car found))))))
  (define tone (option "tone" "muted"))
  (text (list (list (string-append " " label " ")
                    (option "face" (string-append "chip-" (%name tone)))))))

(%document! "ui-card"
            "ui"
            "options . elements"
            "Make a card: a rounded border with padding round the elements inside it, put one under another, on the card colour (the face ui-card). The first argument is a list of options, those of framed ('title, 'face, 'grow, 'width), which may be empty."
            "(ui-card (list 'title \"Load\") (text \"fine\"))")

(define (ui-card options . elements)
  (apply framed (append (list (append (list 'border 'rounded 'padding 1) options)) elements)))

(%document! "ui-link"
            "ui"
            "label target . options"
            "Make a link, drawn label followed by an arrow, in the colour of links. RET or SPC on it, or a click, gives the handler the event activate, whose ui-event-value is the target (an address, a file name, or any text the handler understands), or runs the command that 'on-activate names; the command can read the target with command-data, as the fourth of its four items. It takes the keyboard as a button does and has the label read out."
            "(ui-link \"The guide\" \"https://example.com/guide\" 'on-activate \"open-link\")")

(define (ui-link label target . options)
  (%ui-node "link" (append (list (list "label" label) (list "target" target)) (%ui-options options)) (list)))

(%document! "set-linked-text!"
            "ui"
            "cx name parts"
            "As set-buffer-text!, from a list of parts, each a string or a ui-link, written one after another. The text is ordinary text: it can be moved in, searched and copied. A link's label is underlined in the colour of links; a click on it, or follow-text-link with the cursor on it, runs the command its 'on-activate names, which can read the target with command-data as the fourth of its four items. A link without 'on-activate is an error."
            "(set-linked-text! cx \"*notes*\" (list \"See \" (ui-link \"undo\" \"undo\" 'on-activate \"help-follow\") \".\"))")

;; An attribute of an element as ui-link makes it, or #f.
(define (%ui-attribute node name)
  (define found
    (filter (lambda (pair) (equal? (car pair) name)) (list-ref node 2)))
  (if (null? found) #f (car (cdr (car found)))))

(define (set-linked-text! cx name parts)
  (let loop ([parts parts] [pieces (list)] [at 0] [links (list)] [follows (list)])
    (if (null? parts)
        (%set-linked-text! cx name (apply string-append (reverse pieces))
                           (reverse links) (reverse follows))
        (let* ([part (car parts)]
               [link (%ui-node? part)]
               [text (if link (%ui-attribute part "label") part)]
               [end (+ at (text-size cx text))])
          (if (and link (not (%ui-attribute part "on-activate")))
              (error "a link in a text needs 'on-activate, naming the command it runs" text)
              (loop (cdr parts)
                    (cons text pieces)
                    end
                    (if link (cons (list at end) links) links)
                    (if link
                        (cons (list (%ui-attribute part "target")
                                    (%name (%ui-attribute part "on-activate")))
                              follows)
                        follows)))))))

(define-command "follow-text-link" "ui"
  "Run the command of the link at the cursor, in a text written with set-linked-text!."
  "M-x f o l l o w - t e x t - l i n k RET"
  (lambda (cx) (%follow-link! cx)))

(%document! "ui-toggle"
            "ui"
            "label checked . options"
            "Make a switch, drawn [x] or [ ] before its label. RET or SPC flips it at once and gives the handler the event toggle, whose ui-event-value is \"true\" or \"false\"; the handler keeps it in the state it renders from. 'key names what ui-event-key says, for telling several apart."
            "(ui-toggle \"Show hidden\" #f)")

(define (ui-toggle label checked . options)
  (%ui-node "toggle" (append (list (list "label" label) (list "checked" checked)) (%ui-options options)) (list)))

(%document! "ui-field"
            "ui"
            "label value . options"
            "Make a line of text to type in, drawn label: [value]. 'placeholder is text shown dimmed while it is empty, in place of the label, which is still what is read out. 'focus #t gives it the keyboard when it starts asking for it, as any control can ask; asking again each render does not take it back from where TAB moved it. The field has a caret, drawn where the next character goes: typing inserts at it and DEL takes the character before it, <delete> or C-d the one after; the left and right arrows (C-b, C-f) move it by a character, and Home and End (C-a, C-e) to the start and end of the line. C-n or TAB away are taken while it has the keyboard; each change of the text gives the handler the event input, whose ui-event-value is all the text, and RET gives submit. 'rows n makes it n lines tall: RET (and S-RET and C-j) then breaks the line instead of submitting, long lines wrap at the width, the up and down arrows (C-p, C-n) move the caret between lines, and the field scrolls to keep the caret in view; a field of one row scrolls sideways. A paste (the system's, C-y, which yanks here even where a mode uses it for more, or any command that yanks, as Evil's p run by name) goes in at the caret, its lines joined by spaces in a field of one row. 'width is how many columns it shows, 20 if not given; 'rows is how many lines, 1 if not given; 'grow #t makes it take the width its column gives it, or its share of what the rest of its row leaves, and 'width is then the least. With 'list \"model\", the field drives the list or tree of that model while it has the keyboard: C-n, C-p, the arrows, C-v and M-v move its cursor and RET activates its row (the first one if none is chosen), so that typing narrows and the choice is made without leaving the field. A list narrowed with ui-model-filter! shows what matched in the accent colour. The text stays text: it is not a buffer, so it has no undo, search or selection (use a buffer for more than a line), and it holds at most 4,096 bytes."
            "(ui-field \"Filter\" \"\" 'width 24)")

(define (ui-field label value . options)
  (%ui-node "field" (append (list (list "label" label) (list "value" value)) (%ui-options options)) (list)))

(%document! "ui-choice"
            "ui"
            "label options selected . options"
            "Make a choice of one among a list of texts, drawn label: ‹ option ›. The arrows and C-n and C-p move it, and the handler is given the event choose, whose ui-event-value is the number of the option from zero. selected is the number now chosen. With 'hide-label #t only ‹ option › is drawn, for a label put over it as a text; the label is still what is read out."
            "(ui-choice \"Sort by\" (list \"name\" \"cpu\") 0)")

(define (ui-choice label choices selected . options)
  (%ui-node "choice"
            (append (list (list "label" label) (list "options" choices) (list "selected" selected))
                    (%ui-options options))
            (list)))

(%document! "ui-selection"
            "ui"
            "label choices selected"
            "Make a column of toggles, one for each of a list of texts, for choosing several. selected is the list of the numbers that are chosen, from zero. The handler is given the event toggle for each flip, with ui-event-key the number of the option and ui-event-value \"true\" or \"false\". It is made of ui-toggle."
            "(ui-selection \"Columns\" (list \"name\" \"cpu\") (list 0))")

(define (ui-selection label choices selected)
  (apply column
         (cons (text label 'face "ui-heading")
               (map (lambda (n)
                      (ui-toggle (list-ref choices n) (and (member n selected) #t)
                                 'key (number->string n)))
                    (range 0 (length choices))))))

(%document! "ui-grid"
            "ui"
            "columns . elements"
            "Make an element that puts the elements inside it in rows of this many, each column as wide as the room allows, each row as tall as its tallest. The first argument may instead be a list of options, with 'columns and 'gap."
            "(ui-grid 2 (text \"a\") (text \"b\") (text \"c\") (text \"d\"))")

(define (ui-grid columns . parts)
  (define options (if (number? columns) (list 'columns columns) columns))
  (%ui-node "grid" (%ui-options options) parts))

(%document! "ui-stack"
            "ui"
            "shown . elements"
            "Make an element that shows only one of the elements inside it, the one of this number from zero: a switcher for tabs, not layers."
            "(ui-stack 1 (text \"first\") (text \"second\"))")

(define (ui-stack shown . parts)
  (%ui-node "stack" (list (list "shown" shown)) parts))

(%document! "ui-scroll"
            "ui"
            "rows top element"
            "Make a window of this many rows onto an element taller than it, from row top (from zero). Only the parts of it that fit whole are drawn; the component keeps top in its state and changes it on the events of its own keys."
            "(ui-scroll 5 0 (column (text \"a\") (text \"b\")))")

(define (ui-scroll rows top child)
  (%ui-node "scroll" (list (list "rows" rows) (list "top" top)) (list child)))

(%document! "ui-split"
            "ui"
            "direction divide first second"
            "Make two elements side by side ('row) or one over the other ('column) with a rule between, the first taking this many columns or rows."
            "(ui-split 'row 20 (text \"tree\") (text \"detail\"))")

(define (ui-split direction divide first second)
  (%ui-node "split" (list (list "direction" (%name direction)) (list "divide" divide)) (list first second)))

;;; Decorations: marks on text that is not changed, with an owner and a key.

(define (%ui-owner) (or %loading-package "user"))

(%document! "decorate-line!"
            "ui"
            "cx buffer key line kind text face . command"
            "Draw on a line of the buffer of a name, from zero, once the command ends: kind is 'gutter (a mark beside the line, which gives way to a diagnostic's), 'end (text after the line's), 'margin (text before the line's own, written within it, which a window that wraps its lines does not show), 'below (a row of its own after the line) or 'above (a row before it, which names a command, if given, that the click on it runs; a client that does not lay such a row out writes it after the line). Calling it again with the same key and line replaces it. The decoration belongs to the package that is loading, else to you, and goes with it; at most 5,000 a buffer."
            "(decorate-line! cx \"main.rs\" \"todo\" 3 'gutter \"●\" 'warning)")

(define (decorate-line! cx buffer key line kind text face . command)
  (%ui-decorate! cx buffer (%ui-owner) (%name key) (%name kind) line 0 0 text (%name face)
                 (if (null? command) "" (car command))))

(%document! "decorate-range!"
            "ui"
            "cx buffer key start end face"
            "Put a face over bytes start up to end of the buffer of a name, once the command ends, under selections; the same key replaces it. Owner and limits as decorate-line!."
            "(decorate-range! cx \"main.rs\" \"todo\" 10 14 'warning)")

(define (decorate-range! cx buffer key start end face)
  (%ui-decorate! cx buffer (%ui-owner) (%name key) "range" 0 start end "" (%name face) ""))

(%document! "undecorate!"
            "ui"
            "cx buffer . key"
            "Take back your decorations of the buffer of a name, those of the key if given, otherwise all of yours; another owner's stay."
            "(undecorate! cx \"main.rs\" \"todo\")")

(define (undecorate! cx buffer . key)
  (%ui-undecorate! cx buffer (%ui-owner) (if (null? key) "" (%name (car key)))))

(%document! "decorate-hover!"
            "ui"
            "cx buffer key start end text"
            "Show text (Markdown, at most 4,096 bytes) beside the cursor while it is within bytes start up to end of the buffer of a name; the same key replaces it. It grows and shrinks with the text as a range does. Owner and limits as decorate-line!."
            "(decorate-hover! cx \"main.rs\" \"todo\" 10 14 \"Left for later\")")

(define (decorate-hover! cx buffer key start end text)
  (%ui-decorate! cx buffer (%ui-owner) (%name key) "hover" 0 start end text "" ""))

;;; Items of the status line that can be clicked, and the context menu.

;; The command of each clickable status item: name -> (owner command).
(define %ui-segment-commands (hash))

(define (hash-filter-owner table owner)
  (foldl (lambda (name kept)
           (if (equal? (car (hash-ref table name)) owner) kept (hash-insert kept name (hash-ref table name))))
         (hash)
         (hash-keys->list table)))

(%document! "segment-action!"
            "status"
            "cx name label command"
            "Make the status, tab or workspace item of a name something that can be clicked, or chosen from the keyboard with status-items: it runs the command of a name, and the label is what a reader who cannot see the item is told it is. The command is run with no more than the context; it belongs to the package that is loading, else to you."
            "(segment-action! cx \"clock\" \"Clock\" \"show-clock\")")

(define (segment-action! cx name label command)
  (set! %ui-segment-commands
        (hash-insert %ui-segment-commands name (list (%ui-owner) command label)))
  (%ui-segment-action! cx name (%ui-owner) label))

(define-command "status-item-run" "ui"
  "Run the command of the clickable status item of the name it is given. Vyne runs it for a click; to use it from the keyboard use status-items."
  "M-x s t a t u s - i t e m - r u n RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (pair? data)
      (define found (hash-try-get %ui-segment-commands (car data)))
      (when found (run-command! cx (car (cdr found)))))))

(define-command "status-items" "ui"
  "Choose one of the status items that can be clicked and run what a click would, so that nothing needs the mouse."
  "M-x s t a t u s - i t e m s RET"
  (lambda (cx)
    (define names (hash-keys->list %ui-segment-commands))
    (if (null? names)
        (message! cx "no status item can be clicked")
        (prompt! cx "Status item: " "status-item-chosen"
                 (map (lambda (name)
                        (list (list-ref (hash-ref %ui-segment-commands name) 2) name))
                      names)))))

(define-command "status-item-chosen" "ui"
  "Run the status item that status-items had chosen."
  "M-x s t a t u s - i t e m - c h o s e n RET"
  (lambda (cx)
    (define label (prompt-answer cx))
    (when label
      (for-each
       (lambda (name)
         (when (equal? (list-ref (hash-ref %ui-segment-commands name) 2) label)
           (run-command! cx (car (cdr (hash-ref %ui-segment-commands name))))))
       (hash-keys->list %ui-segment-commands)))))

;; The entries of the context menu: (owner where title command).
(define %ui-context-entries (list))

(%document! "define-context-entry!"
            "ui"
            "where title command"
            "Add an entry to the context menu, which context-menu shows in the completion interface: where is 'text (everywhere), the name of a major mode, a buffer's name, or the kind of a surface's element ('list, 'tree, 'table, 'button, 'toggle, 'field or 'choice), for while that element has the keyboard. Choosing it runs the command. An entry of the same title and place is replaced. It belongs to the package that is loading, else to you."
            "(define-context-entry! 'text \"Format buffer\" \"format-buffer\")")

(define (define-context-entry! where title command)
  (define place (%name where))
  (set! %ui-context-entries
        (append (filter (lambda (entry)
                          (not (and (equal? (list-ref entry 1) place) (equal? (list-ref entry 2) title))))
                        %ui-context-entries)
                (list (list (%ui-owner) place title command)))))

(define-command "context-menu" "ui"
  "List the entries of the context menu that apply here, in the completion interface, and run the one chosen. A right click runs it too."
  "C-c C-SPC"
  (lambda (cx)
    (define here (buffer-name cx))
    (define mode (%name (major-mode cx)))
    (define element (%ui-focused-kind cx))
    (define applies
      (filter (lambda (entry)
                (define place (list-ref entry 1))
                (or (equal? place "text") (equal? place mode) (equal? place here)
                    (equal? place element)))
              %ui-context-entries))
    (if (null? applies)
        (message! cx "no context menu entries here")
        (prompt! cx "Do: " "context-menu-run"
                 (map (lambda (entry) (list (list-ref entry 2))) applies)))))

(bind-key "C-c C-SPC" "context-menu")

(define-command "context-menu-run" "ui"
  "Run the context menu entry context-menu had chosen."
  "M-x c o n t e x t - m e n u - r u n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (when answer
      (define found (filter (lambda (entry) (equal? (list-ref entry 2) answer)) %ui-context-entries))
      (unless (null? found) (run-command! cx (list-ref (car found) 3))))))

;; An event: (surface-name key event-name value).
(%document! "ui-event-surface" "ui" "event"
            "Return the name of the surface an event of a handler came from."
            "(ui-event-surface (list \"*procs*\" \"row-1\" \"activate\" \"\"))")
(define (ui-event-surface event) (list-ref event 0))

(%document! "ui-event-key" "ui" "event"
            "Return the key of the row an event happened to, or an empty string."
            "(ui-event-key (list \"*procs*\" \"row-1\" \"activate\" \"\"))")
(define (ui-event-key event) (list-ref event 1))

(%document! "ui-event-name" "ui" "event"
            "Return what happened, as text: activate, expand, collapse, toggle, sort, input, submit or choose, or tick for a timer. A handler is given no other, since selecting is too frequent."
            "(ui-event-name (list \"*procs*\" \"row-1\" \"activate\" \"\"))")
(define (ui-event-name event) (list-ref event 2))

(%document! "ui-event-value" "ui" "event"
            "Return the value an event carries: the text of a field, \"true\" or \"false\" for a toggle, the number of an option of a choice; an empty string for those of lists and trees."
            "(ui-event-value (list \"*procs*\" \"row-1\" \"activate\" \"\"))")
(define (ui-event-value event) (list-ref event 3))

;; The context of the command that is running the handler, for a handler that fills a
;; model or runs a command: #f when no handler is running.
(define %ui-event-cx #f)

(%document! "ui-event-context" "ui" ""
            "Return the context (cx) of the command that is running the component's handler, for what only a command can do, such as ui-model-set! or prompt!. It is good only while the handler runs: do not keep it."
            "(let ([cx (ui-event-context)]) (when cx (ui-model-filter! cx \"*procs*\" \"procs\" \"vyne\")))")
(define (ui-event-context) %ui-event-cx)

(define-command "ui-event" "ui"
  "Give the handler of a component an event of one of its surface's elements: a row activated, a node opened or closed. Vyne runs it for what the user does; it does nothing for a component with no handler."
  "M-x u i - e v e n t RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (= (length data) 4))
      (define called (hash-try-get %ui-of (car data)))
      (when called
        (define handler (car (cdr (%ui-component called))))
        (when handler
          (define state (ui-state (car data)))
          (set! %ui-event-cx cx)
          (define made (handler state data))
          (set! %ui-event-cx #f)
          (ui-set-state! cx (car data) made))))))

;; Closes every surface a package made, before its unload hook runs. Rust asks for it
;; (loading.rs) so that a package that is turned off leaves no element behind.
(define (%ui-package-unload! cx package)
  (%ui-forget-owner! cx package)
  (set! %ui-context-entries
        (filter (lambda (entry) (not (equal? (car entry) package))) %ui-context-entries))
  (set! %ui-segment-commands
        (hash-filter-owner %ui-segment-commands package))
  (for-each
   (lambda (name)
     (when (equal? (hash-try-get %ui-owners name) package)
       (ui-close! cx name)))
   (hash-keys->list %ui-owners)))
