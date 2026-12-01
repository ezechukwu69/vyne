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
;; Rust keeps the state too; this copy is what the procedures are given.
(define %ui-of (hash))
(define %ui-states (hash))

(%document! "define-component"
            "ui"
            "name render . more"
            "Declare a component of a name, in the place of one of the same name. The procedure render is given a state and returns a tree of elements made by text, column, row, framed, spacer, separator or canvas. It is run when a surface is opened and each time its state is set, in the command that does it, so it should not wait; it may not change anything. The first state is the optional second of the rest, a table made by hash, #f for none; a handler for events is the first of the rest and is kept for the elements that can send them. Surfaces already open from a component of this name are drawn again with the new procedure and keep their state, when their next state is set."
            "(define-component \"clock\"\n  (lambda (state) (text (string-append \"It is \" (hash-ref state 'time))))\n  #f\n  (hash 'time \"noon\"))")

(define (define-component name render . more)
  (define called (%name name))
  (unless (function? render)
    (error "a component needs a procedure that makes its tree, not" render))
  (define handler (if (pair? more) (car more) #f))
  (define initial (if (and (pair? more) (pair? (cdr more))) (car (cdr more)) (hash)))
  (set! %ui-components (hash-insert %ui-components called (list render handler initial))))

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
  (define made (%ui-component (%name component)))
  (define state (car (cdr (cdr made))))
  (define tree (%ui-render made state))
  (set! %ui-of (hash-insert %ui-of name (%name component)))
  (set! %ui-states (hash-insert %ui-states name state))
  ;; The line a client that cannot draw surfaces shows in its place.
  (set-buffer-text! cx name (string-append name ": a surface, which this client cannot draw"))
  (%ui-open! cx name (%name component) state tree)
  (display-buffer cx name))

(%document! "ui-set-state!"
            "ui"
            "cx name state"
            "After the command ends, give the surface of a name a new state and draw it again from the tree its component makes of it. A state that is over its limit of a megabyte, or a tree over its limits (5,000 elements, 16 levels, 256 KiB of text), is refused with an error naming which, and the surface keeps what it had."
            "(ui-set-state! cx \"*clock*\" (hash 'time \"one\"))")

(define (ui-set-state! cx name state)
  (define called (hash-try-get %ui-of name))
  (unless called
    (error "there is no surface named" name))
  (define tree (%ui-render (%ui-component called) state))
  (%ui-update! cx name state tree)
  (set! %ui-states (hash-insert %ui-states name state)))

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

(%document! "ui-close!"
            "ui"
            "cx name"
            "After the command ends, end the surface of a name and close its buffer, with the windows that showed it showing what they showed before. A name with no surface is left alone."
            "(ui-close! cx \"*clock*\")")

(define (ui-close! cx name)
  (if (hash-try-get %ui-of name)
      (begin
        (set! %ui-of (hash-remove %ui-of name))
        (set! %ui-states (hash-remove %ui-states name))
        (%ui-close! cx name)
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
            "Make an element of text. The content is a string, or a list of spans, each a list of a string and the name of a face, to write in different faces. Options are names each followed by a value: 'face for the face of a string, 'wrap #t to wrap at the edge instead of cutting the line with an ellipsis. Text is shown in the faces of the theme: ui-text unless another is named."
            "(text \"Processes\" 'face 'ui-heading)")

(define (text content . options)
  (define given
    (if (string? content)
        (list (list "text" content))
        (list (list "spans" (map (lambda (span) (list (car span) (%name (car (cdr span))))) content)))))
  (%ui-node "text" (append given (%ui-options options)) (list)))

(%document! "column"
            "ui"
            "options-or-element . elements"
            "Make an element that puts the elements inside it one under another. The first argument may be a list of options before them: 'gap n for rows left between them, 'align 'start, 'center or 'end for where each is across."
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
            "Make an element that draws a border round the elements inside it, put one under another. Options: 'title for text set in the top edge, 'border for 'line (the default), 'rounded or 'none, 'padding n for cells inside the border."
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
            "Make a drawing in data coordinates, for a chart or a graph. Options: 'bounds a list of xmin ymin xmax ymax, whole numbers (scale to thousandths where you need them), 'label the text read out when it takes the keyboard, which it must have, and 'rows how many rows it has, 8 if not given. The items are made by canvas-line, canvas-points, canvas-rect, canvas-area, canvas-text and canvas-axes, drawn in order, the later over the earlier, each in a named face. The graphical client paints it with shapes; the terminal client uses the Kitty graphics protocol where the terminal has it (VYNE_CANVAS=kitty, braille or text overrides), else braille dots, else a line of text saying what it is. At most 512 items and 4,096 points to an item."
            "(canvas (list 'bounds (list 0 0 100 10) 'label \"CPU use\" 'rows 6)\n  (canvas-axes 'ui-border 4 2)\n  (canvas-line 'ui-progress 0 2 50 8 100 4))")

(define (canvas options . items)
  (%ui-node "canvas" (append (%ui-options options) (list (list "items" items))) (list)))

(%document! "canvas-line"
            "ui"
            "face x y x y . more"
            "An item of canvas: a line through two or more points, each given as an x and a y."
            "(canvas-line 'ui-progress 0 2 50 8 100 4)")

(define (canvas-line face . points)
  (cons "line" (cons (%name face) points)))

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
