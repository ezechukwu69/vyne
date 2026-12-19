;; Syntax: grammars of your own, and what a grammar's tree lets you do: list its
;; symbols, move over parts such as functions and select them. Rust parses, queries
;; and builds; see docs/site/syntax.md.

;; Grammars of your own.

(%document! "grammar-names"
            "syntax"
            ""
            "Return the names of the grammars there are: those built in and those loaded since Vyne started."
            "(grammar-names)")

(%document! "%load-grammar!"
            "internal"
            "name library queries symbol"
            "Load a grammar from a compiled library: see load-grammar!."
            "(lambda () (%load-grammar! \"zig\" \"/tmp/zig.dylib\" \"/tmp/queries\" \"\"))")

(%document! "%load-built-grammar!"
            "internal"
            "directory name from revision subdirectory"
            "Load the grammar built before under a directory from this source, and return whether there was one: see grammar-source!."
            "(lambda () (%load-built-grammar! \"/tmp/grammars\" \"zig\" \"/tmp/tree-sitter-zig\" \"\" \"\"))")

(%document! "%install-grammar!"
            "internal"
            "directory name from revision subdirectory"
            "Fetch, compile and load a grammar, which takes as long as git and the compiler do: see install-grammar."
            "(lambda () (%install-grammar! \"/tmp/grammars\" \"zig\" \"/tmp/tree-sitter-zig\" \"\" \"\"))")

(%document! "%add-syntax-query!"
            "internal"
            "name kind query"
            "Add patterns to a grammar's query of a kind: see syntax-query!."
            "(%add-syntax-query! \"rust\" \"highlights\" \"(identifier) @name\")")

(%document! "%default-grammar-directory"
            "internal"
            ""
            "Return where grammars are built unless grammar-directory says otherwise."
            "(%default-grammar-directory)")

(define (%grammar-directory)
  (define own (setting 'grammar-directory))
  (if (equal? own "") (%default-grammar-directory) own))

(%document! "load-grammar!"
            "syntax"
            "name library queries . symbol"
            "Load a grammar from a compiled Tree-sitter library, with a directory of its queries: highlights.scm, and outline.scm, textobjects.scm and indents.scm if there are those. Both are named by their whole paths. The library's function is tree_sitter_ and the name, unless another is given. It takes the place of any grammar of its name until Vyne stops. A grammar is native code, which runs with all of your permissions: load only one you trust."
            "(lambda () (load-grammar! \"zig\" \"~/grammars/zig.dylib\" \"~/grammars/zig/queries\"))")

(define (load-grammar! name library queries . symbol)
  (%note-origin! "grammar" (%name name))
  (%load-grammar! (%name name) library queries (if (null? symbol) "" (car symbol))))

;; Where the grammars declared come from, by name: a list of the directory or address,
;; the revision and the subdirectory. And those not yet built.
(define %grammar-sources (hash))
(define %grammars-wanted (list))

(%document! "grammar-source!"
            "syntax"
            "name from . revision-and-subdirectory"
            "Say where a grammar comes from: a directory by its whole path, or the address of a Git repository, then if wanted the tag or commit to build and the directory within the source that holds the grammar. One built before is loaded at once; one not yet built is fetched and compiled beside the editor when a session starts, and M-x install-grammar builds it at any time. Its code runs with all of your permissions: name only sources you trust, and a commit to keep what you run the same."
            "(lambda ()\n  (grammar-source! \"zig\" \"https://github.com/tree-sitter-grammars/tree-sitter-zig\" \"v1.1.2\"))")

(define (grammar-source! name from . more)
  (define written (%name name))
  (%note-origin! "grammar" written)
  (define source
    (list from
          (if (null? more) "" (car more))
          (if (or (null? more) (null? (cdr more))) "" (cadr more))))
  (set! %grammar-sources (hash-insert %grammar-sources written source))
  (set! %grammars-wanted
        (filter (lambda (other) (not (equal? other written))) %grammars-wanted))
  (unless (%load-built-grammar! (%grammar-directory)
                                written
                                (car source)
                                (cadr source)
                                (caddr source))
    (set! %grammars-wanted (cons written %grammars-wanted))
    (add-hook! "session-started-hook" "install-grammars" %install-wanted-grammars)))

;; Builds a grammar beside the editor, and says when it is there.
(define (%install-beside cx name source)
  (define directory (%grammar-directory))
  (message! cx (string-append "Installing the grammar " name "..."))
  (start-task! cx
               (string-append "grammar " name)
               "grammar-installed"
               (lambda ()
                 (%install-grammar! directory
                                    name
                                    (car source)
                                    (cadr source)
                                    (caddr source))
                 name)))

;; Each is tried once of itself; what fails is said, and can be asked for again.
(define (%install-wanted-grammars cx)
  (define wanted %grammars-wanted)
  (set! %grammars-wanted (list))
  (for-each (lambda (name)
              (%install-beside cx name (hash-try-get %grammar-sources name)))
            wanted))

(define-command "grammar-installed" "syntax"
  "Say that a grammar has been installed: what the task that installs one runs."
  "M-x g r a m m a r - i n s t a l l e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (unless (null? data)
      (message! cx (string-append "Installed the grammar " (car data))))))

;; Where a grammar comes from: declared with grammar-source!, or else Vyne's catalogue
;; of Helix's languages. False if neither knows it.
(define (%grammar-source name)
  (or (hash-try-get %grammar-sources name)
      (let ([found (%catalogued-grammar name)]) (and (not (null? found)) found))))

;; The grammars being built because a file wanted them, so each is built once.
(define %grammars-building (list))

;; A file of a language whose grammar is not there yet: load it if it was built
;; before, or else build it beside the editor.
(define (%grammar-for-file cx)
  (define name (buffer-setting cx 'grammar))
  (define source (and (not (equal? name ""))
                      (not (member name (grammar-names)))
                      (not (member name %grammars-building))
                      (%grammar-source name)))
  (when source
    (unless (or (%load-built-grammar! (%grammar-directory) name
                                      (car source) (cadr source) (caddr source))
                (not (setting 'grammar-fetching)))
      (set! %grammars-building (cons name %grammars-building))
      (%install-beside cx name source))))

(add-hook! "file-opened-hook" "grammar" %grammar-for-file)

(define-command "install-grammar" "syntax"
  "Fetch and compile a grammar, beside the editor, and load it. Give the name of one declared with grammar-source! or of Vyne's catalogue, which a file of its language fetches by itself, or a name, then a directory or repository address, then if wanted a revision (- for the default) and a subdirectory."
  "M-x i n s t a l l - g r a m m a r RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (cond
      [(not answer)
       (prompt-text! cx "Install grammar (name [source [revision [subdirectory]]]): "
                     "install-grammar" "")]
      [else
       (define words (split-whitespace answer))
       (define (word at)
         (if (< at (length words))
             (let ([found (list-ref words at)]) (if (equal? found "-") "" found))
             ""))
       (cond
         [(null? words) (message! cx "No grammar named")]
         [(> (length words) 1)
          (%install-beside cx (word 0) (list (word 1) (word 2) (word 3)))]
         [(%grammar-source (word 0))
          (%install-beside cx (word 0) (%grammar-source (word 0)))]
         [else
          (message! cx (string-append "No source is declared for " (word 0)
                                      ": give a directory or address after the name"))])])))

(%document! "syntax-query!"
            "syntax"
            "grammar kind query"
            "Add patterns to one of a grammar's queries until Vyne stops. The kind is highlights, symbols, objects or indents. A highlights pattern captures a part under any name, and the part is then drawn in the face syntax. and that name, if a theme or set-face! gives it one; later patterns count before earlier ones. A symbols pattern captures each as @item with @name and perhaps @context: see imenu. An objects pattern captures a part as @thing.around and what is within it as @thing.inside. An indents pattern captures as @indent a part whose later lines go one step further in, up to what it captures as @end."
            "(syntax-query! \"rust\" 'highlights \"(macro_invocation macro: (identifier) @macro.call)\")\n(set-face! 'syntax.macro.call 'foreground \"#c678dd\" 'bold)")

(define (syntax-query! grammar kind query)
  (%add-syntax-query! (%name grammar) (%name kind) query))

;; Symbols.

;; Each symbol with the text that offers it: the names of those it is within, and its
;; own, with a number after one offered already.
(define (%labelled-symbols symbols)
  (let loop ([left symbols] [around (list)] [seen (hash)] [found (list)])
    (if (null? left)
        (reverse found)
        (let* ([symbol (car left)]
               [depth (list-ref symbol 2)]
               [outer (let trim ([around around])
                        (if (> (length around) depth) (trim (cdr around)) around))]
               [around (cons (car symbol) outer)]
               [path (string-join (reverse around) " / ")]
               [count (+ 1 (or (hash-try-get seen path) 0))]
               [label (if (= count 1)
                          path
                          (string-append path " <" (number->string count) ">"))])
          (loop (cdr left)
                around
                (hash-insert seen path count)
                (cons (list label symbol) found))))))

;; The first lines of a symbol, shown while it is selected.
(define (%symbol-preview cx symbol)
  (define first (line-at cx (list-ref symbol 3)))
  (define last (min (line-at cx (list-ref symbol 4)) (+ first 15)))
  (list (buffer-substring cx (line-start cx first) (line-end cx last))
        (number->string (line-start cx first))))

(define (%symbol-candidate cx entry grouped)
  (define symbol (cadr entry))
  (define line (+ 1 (line-at cx (list-ref symbol 5))))
  (define preview (%symbol-preview cx symbol))
  (list (car entry)
        (string-append (cadr symbol) ", line " (number->string line))
        (cadr symbol)
        ""
        (car preview)
        (cadr preview)
        (if grouped (cadr symbol) "")
        (cadr symbol)))

;; Moves the cursor, or the end of the selection from the mark if it is on.
(define (%syntax-move cx position)
  (define primary (list-ref (selections cx) (primary-selection cx)))
  (if (mark-active? cx)
      (select! cx (list (list (car primary) position)) 0)
      (select! cx (list (list position position)) 0)))

;; The symbols in the strings a language server's answer is given as, in the form
;; %syntax-symbols gives them, but with each starting where its name does: a server
;; counts the comments above one as part of it, and a preview is to show the code.
(define (%told-symbols data)
  (if (or (null? data) (not (equal? (car data) "symbols")))
      (list)
      (let loop ([left (cdr data)] [found (list)])
        (if (null? left)
            (reverse found)
            (loop (list-tail left 6)
                  (cons (cons (car left)
                              (cons (cadr left)
                                    (map (lambda (at) (string->number (list-ref left at)))
                                         (list 2 5 4 5))))
                        found))))))

;; The entries to choose among: those a server told the command, or else those the
;; grammar finds, which may be none. Where the buffer has neither, #f.
(define (%buffer-symbols cx data)
  (define told (%told-symbols data))
  (define symbols (if (null? told) (%syntax-symbols cx) told))
  (and symbols (%labelled-symbols symbols)))

;; Why a buffer without them has none.
(define (%no-symbols data)
  (if (and (pair? data) (equal? (car data) "failed"))
      (cadr data)
      "This buffer has no syntax"))

;; The places left by going to others, the latest first.
;; shortcut: one list for every session, kept by line and column, which edits move
;; away from; keep marks of each session's own once the core has marks in files.
(define %places-left (list))

(define (%here cx)
  (define head (%syntax-head cx))
  (define line (line-at cx head))
  (list (buffer-path cx) (+ line 1) (- head (line-start cx line))))

;; Goes to a place, a list of its path, line and column, keeping where it was.
(define (%go-to-place cx place)
  (when (buffer-path cx)
    (set! %places-left (cons (%here cx) %places-left)))
  (unless (mark-active? cx)
    (push-mark! cx (list (%syntax-head cx))))
  (%show-place cx place))

(define (%show-place cx place)
  (open-file! cx (list-ref place 0))
  (show-at-place! cx (list-ref place 1) (list-ref place 2)))

;; The place a symbol found in the project reads as, a list of its path, line and
;; column: "name  path:line:column", the path from the buffer's directory if it is
;; under that. Else #f.
(define (%project-place cx answer)
  (define parts (split-many answer "  "))
  (and (pair? (cdr parts))
       (let* ([where (reverse (split-many (car (reverse parts)) ":"))]
              [column (and (> (length where) 2) (string->number (car where)))]
              [line (and column (string->number (cadr where)))])
         (and line
              (let ([path (string-join (reverse (cddr where)) ":")])
                (list (if (starts-with? path "/")
                          path
                          (string-append (buffer-directory cx) path))
                      line
                      (- column 1)))))))

(define-command "imenu" "movement"
  "Go to a symbol of this buffer, such as a function or a heading, chosen from them all, marking where the cursor was. Each is shown within those that hold it, and its first lines beside the list. A letter and a space narrow the list to the kinds that begin with it: f for functions. With C-u, those of each kind are listed under a heading. In a buffer a language server serves, they are the server's, and the grammar's if it gives none; and what is typed is also searched for in the whole project, whose symbols are listed after them."
  "M-g i RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and (not answer) (null? data) (language-server-buffer? cx))
        ;; The command is run again with what the server says.
        (ask-language-server! cx "symbols" "imenu")
        (%choose-symbol cx answer data))))

(define (%choose-symbol cx answer data)
  ;; Where the server could not list the buffer's, it is not asked about the project.
  (define served
    (and (language-server-buffer? cx)
         (not (and (pair? data) (equal? (car data) "failed")))))
  (define entries (%buffer-symbols cx data))
  (cond
    [answer
     (define found
       (filter (lambda (entry) (equal? (car entry) answer)) (or entries (list))))
     (define place (and (null? found) (%project-place cx answer)))
     (cond
       [(pair? found)
        (unless (mark-active? cx)
          (push-mark! cx (list (%syntax-head cx))))
        (%syntax-move cx (list-ref (cadr (car found)) 5))]
       [place (%go-to-place cx place)]
       [else (message! cx "That symbol is no longer there")])]
    ;; A server may find some in the project where the buffer has none.
    [(and (not served) (not entries)) (message! cx (%no-symbols data))]
    [(and (not served) (null? entries)) (message! cx "No symbols here")]
    [else
     (define candidates
       (map (lambda (entry) (%symbol-candidate cx entry (prefix-argument cx)))
            (or entries (list))))
     ;; A server's list is kept, as it would not be there to choose from.
     (define label (if (null? candidates) "Symbol in the project: " "Symbol: "))
     (if (null? (%told-symbols data))
         (prompt! cx label "imenu" candidates)
         (prompt-with-data! cx label "imenu" candidates data))
     (when served
       (%prompt-search-symbols! cx))
     (set-history-order! cx #f)]))
(bind-key "M-g i" "imenu")

;; Moving over parts.

(define (%syntax-head cx)
  (cadr (list-ref (selections cx) (primary-selection cx))))

(define (%syntax-go cx name backward)
  (define found (syntax-captures cx name))
  (cond
    [(not found) (message! cx "This buffer has no syntax")]
    [else
     (define head (%syntax-head cx))
     (define starts (map car found))
     (define beyond
       (if backward
           (reverse (filter (lambda (start) (< start head)) starts))
           (filter (lambda (start) (> start head)) starts)))
     (if (null? beyond)
         (message! cx (string-append (if backward "No earlier " "No further ") name))
         (%syntax-move cx (car beyond)))]))

(define (%syntax-motion command name backward keys)
  (define-command command "movement"
    (string-append "Move to the start of the "
                   (if backward "previous " "next ")
                   name
                   ", as the buffer's grammar finds them.")
    (string-append keys)
    (lambda (cx) (%syntax-go cx name backward)))
  (bind-key keys command))

(%syntax-motion "next-function" "function" #f "M-g f")
(%syntax-motion "previous-function" "function" #t "M-g F")
(bind-key "C-M-a" "previous-function")
(%syntax-motion "next-class" "class" #f "M-g k")
(%syntax-motion "previous-class" "class" #t "M-g K")
(%syntax-motion "next-comment" "comment" #f "M-g ;")
(%syntax-motion "previous-comment" "comment" #t "M-g :")

;; Asks for a name among those given, then calls a procedure with it.
(define (%with-name cx command label names use)
  (define answer (prompt-answer cx))
  (cond
    [answer (use answer)]
    [(not names) (message! cx "This buffer has no syntax")]
    [(null? names) (message! cx "Its grammar names no such parts")]
    [else (prompt! cx label command names)]))

(define (%syntax-capture-motion command backward keys)
  (define-command command "movement"
    (string-append "Move to the start of the "
                   (if backward "previous" "next")
                   " part of a name, chosen from those the buffer's grammar captures.")
    (string-append keys " RET")
    (lambda (cx)
      (%with-name cx command
                  (if backward "Previous: " "Next: ")
                  (and (not (prompt-answer cx)) (syntax-capture-names cx))
                  (lambda (name) (%syntax-go cx name backward)))))
  (bind-key keys command))

(%syntax-capture-motion "next-syntax-capture" #f "M-g ]")
(%syntax-capture-motion "previous-syntax-capture" #t "M-g [")

;; Selecting parts. The cursor is left at the start, which keeps it in sight.

(define (%syntax-select cx name inner)
  (define primary (list-ref (selections cx) (primary-selection cx)))
  (define start (min (car primary) (cadr primary)))
  (define end (max (car primary) (cadr primary)))
  (if (not (syntax-grammar cx))
      (message! cx "This buffer has no syntax")
      (let ([found (syntax-object cx name inner start end)])
        (if found
            (select! cx (list (list (cadr found) (car found))) 0)
            (message! cx (string-append "No " name " here"))))))

(define (%syntax-selecting name inner keys)
  (define command
    (string-append "select-" (if inner "inner-" "around-") name))
  (define-command command "selections"
    (string-append "Select "
                   (if inner "what is within the " "the whole ")
                   name
                   " at the cursor, or else the next. Again selects the one around that.")
    keys
    (lambda (cx) (%syntax-select cx name inner)))
  (bind-key keys command))

(%syntax-selecting "function" #f "M-s a f")
(%syntax-selecting "function" #t "M-s i f")
(%syntax-selecting "class" #f "M-s a k")
(%syntax-selecting "class" #t "M-s i k")
(%syntax-selecting "comment" #f "M-s a ;")
(%syntax-selecting "comment" #t "M-s i ;")
(bind-key "C-M-h" "select-around-function")

(define (%syntax-selecting-named command inner keys)
  (define-command command "selections"
    (string-append "Select "
                   (if inner "what is within " "the whole of ")
                   "a part chosen from those the buffer's grammar names, at the cursor or else the next.")
    (string-append keys " RET")
    (lambda (cx)
      (%with-name cx command
                  (if inner "Select inner: " "Select around: ")
                  (and (not (prompt-answer cx)) (syntax-object-names cx))
                  (lambda (name) (%syntax-select cx name inner)))))
  (bind-key keys command))

(%syntax-selecting-named "select-around" #f "M-s a o")
(%syntax-selecting-named "select-inner" #t "M-s i o")

;; Growing the selection by the syntax, and taking it back.

;; For each buffer's number, the selections each expansion left and found, the latest
;; first, and the version of the text they are of.
(define %expansions (hash))

(define (%expanded cx range)
  (define start (min (car range) (cadr range)))
  (define end (max (car range) (cadr range)))
  (define found (syntax-enclosing cx start end))
  (if found (list (cadr found) (car found)) range))

(define (%grow cx after)
  (define id (buffer-id cx (buffer-name cx)))
  (define version (buffer-version cx id))
  (define before (selections cx))
  (cond
    [(equal? before after) (message! cx "Nothing larger")]
    [else
     (define kept (hash-try-get %expansions id))
     (define earlier
       (if (and kept
                (equal? (car kept) version)
                (equal? (car (car (cadr kept))) before))
           (cadr kept)
           (list)))
     (set! %expansions
           (hash-insert %expansions id
                        (list version (cons (list after before) earlier))))
     (select! cx after (primary-selection cx))]))

;; The first of the stretches a server named, the smallest first, that holds a
;; selection and more, or else the selection as it is.
(define (%expanded-among range found)
  (define start (min (car range) (cadr range)))
  (define end (max (car range) (cadr range)))
  (cond
    [(null? found) range]
    [else
     (define from (string->number (car found)))
     (define to (string->number (cadr found)))
     (if (and (<= from start) (<= end to) (< (- end start) (- to from)))
         (list to from)
         (%expanded-among range (cdr (cdr found))))]))

;; Selections with the one at an index changed.
(define (%changed-at all index change)
  (cond
    [(null? all) all]
    [(= index 0) (cons (change (car all)) (cdr all))]
    [else (cons (car all) (%changed-at (cdr all) (- index 1) change))]))

(define-command "expand-selection" "selections"
  "Grow every selection to the part of the syntax around it. In a buffer without syntax the language server is asked what is around the cursor, and the primary selection grows."
  "C-="
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(syntax-grammar cx)
       (%grow cx (map (lambda (range) (%expanded cx range)) (selections cx)))]
      [(not (null? data))
       (%grow cx (%changed-at (selections cx)
                              (primary-selection cx)
                              (lambda (range) (%expanded-among range (cdr data)))))]
      [(language-server-buffer? cx)
       (ask-language-server! cx "selections" "expand-selection")]
      [else (message! cx "This buffer has no syntax")])))
(bind-key "C-=" "expand-selection")

(define-command "contract-selection" "selections"
  "Take back the last expand-selection."
  "C-= C-M-="
  (lambda (cx)
    (define id (buffer-id cx (buffer-name cx)))
    (define kept (hash-try-get %expansions id))
    (if (and kept
             (equal? (car kept) (buffer-version cx id))
             (not (null? (cadr kept)))
             (equal? (car (car (cadr kept))) (selections cx)))
        (let ([last (car (cadr kept))])
          (set! %expansions
                (hash-insert %expansions id (list (car kept) (cdr (cadr kept)))))
          (select! cx (cadr last) (primary-selection cx)))
        (message! cx "Nothing to take back"))))
(bind-key "C-M-=" "contract-selection")

;; Folding: showing a part's first line in place of all of them.

;; The smallest fold of those given that is under the cursor's line or, failing that,
;; the smallest that holds it.
(define (%fold-at folds line)
  (define (size fold) (- (cadr fold) (car fold)))
  (define (smallest folds)
    (if (null? folds)
        #f
        (car (sort folds (lambda (a b) (< (size a) (size b)))))))
  (or (smallest (filter (lambda (fold) (= (car fold) line)) folds))
      (smallest (filter (lambda (fold) (and (< (car fold) line) (<= line (cadr fold))))
                        folds))))

;; What is folded under a line that shows: the outermost, as more may be folded in it.
(define (%folded-at cx line)
  (define found
    (filter (lambda (fold) (and (<= (car fold) line) (<= line (cadr fold)))) (folds cx)))
  (if (null? found) #f (car found)))

(define (%open-fold! cx fold)
  (set-folds! cx (filter (lambda (other) (not (equal? other fold))) (folds cx))))

;; Folds in order, the outer of two before the inner, with those made by hand.
(define (%with-made cx parts)
  (define made (made-folds cx))
  (if (null? made)
      parts
      (%fold-set (append made (filter (lambda (part) (not (member part made))) parts)))))

;; The last line there is something to be on: not the empty one after a final newline.
(define (%last-line cx)
  (define lines (line-count cx))
  (if (and (> lines 1) (= (line-start cx (- lines 1)) (buffer-size cx)))
      (- lines 2)
      (- lines 1)))

;; Folds a line and those after it under that line as one made by hand, or says why not.
(define (%make-fold! cx first last)
  ;; A last line that others are folded under stands for them too.
  (define shut (%folded-at cx last))
  (if (> last first)
      (make-folds! cx (list (list first (if shut (cadr shut) last))))
      (message! cx "Nothing to fold: one line has none to hide under it")))

;; Those of the folds, in order, that no earlier one holds.
(define (%outermost folds)
  (if (null? folds)
      (list)
      (let ([last (cadr (car folds))])
        (cons (car folds)
              (%outermost
               (filter (lambda (fold) (> (car fold) last)) (cdr folds)))))))

(define (%lines-of cx found)
  (if (null? found)
      (list)
      (cons (list (line-at cx (string->number (car found)))
                  (line-at cx (string->number (cadr found))))
            (%lines-of cx (cdr (cdr found))))))

;; Calls act with the parts that may be folded away: those of the syntax or, in a
;; buffer without it, those a language server names, which the command is run again
;; with, or failing both the lines that are indented under another.
;; The folds made by hand are among them.
(define (%with-folds cx command act)
  (define parts (syntax-folds cx))
  (define data (command-data cx))
  (define (given parts) (act (%with-made cx parts)))
  (cond
    [(and parts (pair? parts)) (given parts)]
    [(not (null? data)) (given (%lines-of cx (cdr data)))]
    [(and (not parts) (language-server-buffer? cx))
     (ask-language-server! cx "folds" command)]
    [else (given (indent-folds cx))]))

;; Whether %with-folds is about to ask a language server, which may not know of folds:
;; those made by hand do not wait for it.
(define (%asks-for-folds? cx)
  (and (null? (command-data cx)) (language-server-buffer? cx) (not (syntax-grammar cx))))

(define-command "toggle-fold" "syntax"
  "Show what is folded under the cursor's line, or else fold away the part of the syntax or the fold made by hand that starts on it, or the smallest that holds it, such as a function. In a buffer without syntax the language server says what the parts are, and without one the lines indented under another are the parts."
  "C-c @ C-c"
  (lambda (cx)
    (define line (line-at cx (%syntax-head cx)))
    (define shut (%folded-at cx line))
    (define made (and (%asks-for-folds? cx) (%fold-at (made-folds cx) line)))
    (define (close part) (set-folds! cx (cons part (folds cx))))
    (cond
      [shut (%open-fold! cx shut)]
      [made (close made)]
      [else
       (%with-folds cx "toggle-fold"
                    (lambda (parts)
                      (define part (%fold-at parts line))
                      (if part (close part) (message! cx "Nothing to fold here"))))])))
(bind-key "C-c @ C-c" "toggle-fold")

(define-command "fold-all" "syntax"
  "Fold away every outermost part of the syntax, such as each function and type of the file, and every fold made by hand."
  "C-c @ C-M-h"
  (lambda (cx)
    (when (%asks-for-folds? cx) (set-folds! cx (append (made-folds cx) (folds cx))))
    (%with-folds cx "fold-all"
                 (lambda (parts)
                   (if (null? parts)
                       (message! cx "Nothing to fold here")
                       (let ([made (made-folds cx)])
                         (set-folds! cx (append made (%outermost
                                                      (filter (lambda (part) (not (member part made)))
                                                              parts))))))))))
(bind-key "C-c @ C-M-h" "fold-all")

(define-command "unfold-all" "syntax"
  "Show every line the window has folded away of the buffer."
  "C-c @ C-M-s"
  (lambda (cx) (set-folds! cx (list))))
(bind-key "C-c @ C-M-s" "unfold-all")

(define-command "fold-region" "syntax"
  "Fold away the lines of the region under its first, whatever the syntax says, or with an argument that many lines from the cursor's. The window remembers the fold: opened, toggle-fold on any of its lines closes it again, until forget-fold."
  "RET RET M-< C-u 2 C-c @ C-r"
  (lambda (cx)
    (define argument (prefix-argument cx))
    (define region (and (%selected? cx) (%region-lines cx)))
    (define first (line-at cx (%syntax-head cx)))
    (cond
      [region
       (for-each (lambda (lines) (%make-fold! cx (car lines) (cadr lines))) region)
       (select! cx (map (lambda (s) (list (cadr s) (cadr s))) (selections cx))
                (primary-selection cx))
       (set-mark-active! cx #f)]
      [argument (%make-fold! cx first (min (%last-line cx) (+ first (- argument 1))))]
      [else (message! cx "Nothing to fold: select lines, or say how many with an argument")])))
(bind-key "C-c @ C-r" "fold-region")

(define-command "forget-fold" "syntax"
  "Forget the fold made by hand at the cursor, the one closed under its line or else the smallest that holds it, and show its lines. The text is not changed."
  "RET RET M-< C-u 2 C-c @ C-r C-c @ C-d"
  (lambda (cx)
    (define line (line-at cx (%syntax-head cx)))
    (define made (made-folds cx))
    (define shut (%folded-at cx line))
    (define fold (if (member shut made) shut (%fold-at made line)))
    (if fold
        (forget-folds! cx (list fold))
        (message! cx "No fold made by hand here"))))
(bind-key "C-c @ C-d" "forget-fold")

(define-command "forget-all-folds" "syntax"
  "Forget every fold made by hand in the window, and show their lines. The text is not changed."
  "RET RET M-< C-u 2 C-c @ C-r C-c @ C-M-d"
  (lambda (cx)
    (define made (made-folds cx))
    (if (null? made)
        (message! cx "No folds made by hand in this window")
        (forget-folds! cx made))))
(bind-key "C-c @ C-M-d" "forget-all-folds")

;; Folds in the order of their first lines, the outer before the inner, as a set to
;; compare.
(define (%fold-set folds)
  (sort folds (lambda (a b) (if (= (car a) (car b)) (> (cadr a) (cadr b)) (< (car a) (car b))))))

(define-command "fold-cycle" "syntax"
  "Go through three states, one after another: every outermost part of the syntax folded away, then those inside them, one level down, folded so that the outer ones show, then everything shown. From any other state, fold every outermost part."
  "C-c @ C-M-c"
  (lambda (cx)
    (%with-folds
     cx "fold-cycle"
     (lambda (parts)
       (define outer (%with-made cx (%outermost parts)))
       (define inner (%outermost (filter (lambda (part) (not (member part outer))) parts)))
       (define now (%fold-set (folds cx)))
       (cond
         [(null? parts) (message! cx "Nothing to fold here")]
         [(equal? now (%fold-set outer))
          (set-folds! cx (if (null? inner) (list) inner))]
         [(and (pair? now) (equal? now (%fold-set inner))) (set-folds! cx (list))]
         [else (set-folds! cx outer)])))))
(bind-key "C-c @ C-M-c" "fold-cycle")

;; Where a pattern is found in this buffer, from a position on.
(define (%found-from cx pattern from)
  (define id (buffer-id cx (buffer-name cx)))
  (define found (search-regexp cx id pattern from))
  (if found (cons (car found) (%found-from cx pattern (cadr found))) (list)))

;; Where the changed parts of a diff begin: its lines of "@@", as diff writes them, and
;; the headings Vyne's own diffs have in their place.
(define (%diff-parts cx) (%found-from cx "(?m:^(@@ |▾ lines? ))" 0))

;; Goes to the first of these that begins past the cursor, the way that is wanted, or
;; else round to the first.
(define (%to-diff cx found later?)
  (cond
    [(null? found) (message! cx "No differences in this buffer")]
    [else
     (define head (%syntax-head cx))
     (define past (filter (lambda (at) (later? at head)) found))
     (unless (mark-active? cx)
       (push-mark! cx (list head)))
     (%syntax-move cx (car (if (null? past) found past)))]))

(define-command "next-diff" "movement"
  "Go to the heading of the next changed part of a diff, going round at the end. M-n in the buffer *server changes* and in a .diff file."
  "M-x n e x t - d i f f RET"
  (lambda (cx) (%to-diff cx (%diff-parts cx) >)))

(define-command "previous-diff" "movement"
  "Go to the changed part of a diff before the cursor, going round at the start. M-p in the buffer *server changes* and in a .diff file."
  "M-x p r e v i o u s - d i f f RET"
  (lambda (cx) (%to-diff cx (reverse (%diff-parts cx)) <)))

(for-each (lambda (mode)
            (bind-key-in mode "M-n" "next-diff")
            (bind-key-in mode "M-p" "previous-diff"))
          (list "diff-mode" "server-changes-mode"))

;; Folding a diff Vyne wrote.

;; A fold for each heading, over the lines up to the next heading of a file or, for the
;; heading of a changed part, of either kind: its line, its last line and whether it is
;; of a changed part.
(define (%diff-folds cx)
  (define parts
    (%found-from cx "(?m:^▾ lines? [0-9]+(–[0-9]+)?(   .*)?$)" 0))
  (define (part? at) (if (member at parts) #t #f))
  (define size (buffer-size cx))
  ;; The empty line after the last newline is under no heading.
  (define end
    (let ([line (line-at cx size)])
      (if (= size (line-start cx line)) (- line 1) line)))
  (define (fold at rest)
    (define later
      (if (part? at) rest (filter (lambda (other) (not (part? other))) rest)))
    (list (line-at cx at)
          (if (null? later) end (- (line-at cx (car later)) 1))
          (part? at)))
  (let loop ([headings (%found-from cx "(?m:^▾ )" 0)])
    (if (null? headings)
        (list)
        (cons (fold (car headings) (cdr headings)) (loop (cdr headings))))))

;; Folds away what is under the heading on a line, or the last one above it, or shows it
;; again. Returns whether there is such a heading.
(define (%toggle-diff-section cx line)
  (define section (%fold-at (%diff-folds cx) line))
  (cond
    [(not section) #f]
    [else
     (define folded (folds cx))
     (define kept
       (filter (lambda (fold) (not (equal? (car fold) (car section)))) folded))
     (set-folds! cx (if (= (length kept) (length folded))
                        (cons (list (car section) (cadr section)) folded)
                        kept))
     #t]))

(define-command "toggle-diff-section" "movement"
  "Fold away what is under the heading of a diff at or above the cursor, or show it again: one changed part, or on a file's heading the whole file. TAB in the buffer *server changes*, where a click on a heading does the same."
  "M-x t o g g l e - d i f f - s e c t i o n RET"
  (lambda (cx)
    (unless (%toggle-diff-section cx (line-at cx (%syntax-head cx)))
      (message! cx "No heading of a diff here"))))

(define-command "toggle-diff-compact" "movement"
  "Make a diff compact, by folding away every changed part under its heading, or if anything is folded show all of it again. C-c C-f in the buffer *server changes*."
  "M-x t o g g l e - d i f f - c o m p a c t RET"
  (lambda (cx)
    (define parts (filter (lambda (fold) (list-ref fold 2)) (%diff-folds cx)))
    (cond
      [(not (null? (folds cx))) (set-folds! cx (list))]
      [(null? parts) (message! cx "No heading of a diff here")]
      [else
       (set-folds! cx (map (lambda (fold) (list (car fold) (cadr fold))) parts))])))
(bind-key-in "server-changes-mode" "TAB" "toggle-diff-section")
(bind-key-in "server-changes-mode" "C-c C-f" "toggle-diff-compact")
