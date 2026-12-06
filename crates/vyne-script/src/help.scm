;; Help: finding out from C-h what commands, functions, keys, modes and settings do.
;; See docs/features/help.md.

(define %help-buffer "*help*")
;; The pages help has shown: the one shown now first, then those before it.
(define %help-pages (list))
;; The pages gone back from, the latest first.
(define %help-ahead (list))
(define %help-kept 50)

(%document! "function-names"
            "help"
            ""
            "Return the names of the functions that have documentation: Vyne's own and those described with %document!, in order."
            "(length (function-names))")

(%document! "function-documentation"
            "help"
            "name"
            "Return what documents the function of a name, as a list of its category, the names of its arguments, its description and an example, or #f if it has none."
            "(function-documentation \"car\")")

(%document! "setting-names"
            "help"
            ""
            "Return the names of the settings, in order."
            "(car (setting-names))")

;; In a page, a name to be shown as a link stands between these two characters, which
;; no text of help holds otherwise.
(define %link-start (string (integer->char 57344)))
(define %link-end (string (integer->char 57345)))

(define (%link name)
  (string-append %link-start name %link-end))

;; A page without its marks, and where in it, in bytes, the links are.
(define (%unmarked cx page)
  (define parts (split-many page %link-start))
  (let loop ([parts (cdr parts)]
             [pieces (list (car parts))]
             [at (text-size cx (car parts))]
             [links (list)])
    (if (null? parts)
        (list (apply string-append (reverse pieces)) (reverse links))
        (let* ([split (split-many (car parts) %link-end)]
               [name (car split)]
               [rest (string-join (cdr split) "")]
               [end (+ at (text-size cx name))])
          (loop (cdr parts)
                (cons rest (cons name pieces))
                (+ end (text-size cx rest))
                (cons (list at end) links))))))

(font-lock! "help-headings" (list "name" %help-buffer) "^[A-Z][A-Za-z ]*:$" 'help-heading)

(define (%help-show cx page)
  (define plain (%unmarked cx page))
  (%set-linked-text! cx %help-buffer (car plain) (car (cdr plain)))
  (display-buffer cx %help-buffer))

;; Higher than other popups at the bottom, as there is more to read.
(display-rule! "help" (list "name" %help-buffer) (list "popup-bottom") 40 #t)

(%document! "show-documentation!"
            "help"
            "cx text"
            "Show a text in the *help* buffer, which is displayed as display-buffer says, and keep it among the pages that help-back goes back through."
            "(show-documentation! cx \"shout adds an exclamation mark.\")")

(define (show-documentation! cx text)
  (if (or (null? %help-pages) (not (equal? text (car %help-pages))))
      (begin
        (set! %help-pages (%first-of (cons text %help-pages) %help-kept))
        (set! %help-ahead (list)))
      #f)
  (%help-show cx text))

;; How many characters help puts on a line of prose.
(define %help-width 78)

;; The words in lines no longer than a width, as far as they allow.
(define (%lines words line lines width)
  (cond [(null? words) (reverse (cons line lines))]
        [(equal? line "") (%lines (cdr words) (car words) lines width)]
        [(<= (+ (string-length line) 1 (string-length (car words))) width)
         (%lines (cdr words) (string-append line " " (car words)) lines width)]
        [else (%lines (cdr words) (car words) (cons line lines) width)]))

(define (%filled text)
  (string-join (%lines (split-many text " ") "" (list) %help-width) "\n"))

;; The description up to the end of its first sentence.
(define (%first-sentence text)
  (define parts (split-many text ". "))
  (if (null? (cdr parts)) text (string-append (car parts) ".")))

;; What there is to say of the command of a name, or #f.
(define (%command-page cx name)
  (define about (command-documentation cx name))
  (and about
       (let ([description (list-ref about 0)]
             [category (list-ref about 1)]
             [example (list-ref about 2)]
             [offered (equal? (list-ref about 3) "yes")]
             [keys (list-ref about 4)])
         (string-append
           (%link name) " is a command (" category ")"
           (if offered "" ", which M-x does not offer") ".\n\n"
           (%filled description) "\n\n"
           "Keys: " (if (equal? keys "") "none" keys) "\n\n"
           "Example:\n\n" (%indented example) "\n"))))

;; What there is to say of the function of a name, or #f.
(define (%function-page name)
  (define about (function-documentation name))
  (and about
       (let ([category (list-ref about 0)]
             [arguments (list-ref about 1)]
             [description (list-ref about 2)]
             [example (list-ref about 3)])
         (string-append
           (%link name) " is a function (" category ").\n\n"
           "  (" name (if (equal? arguments "") "" " ") arguments ")\n\n"
           (%filled description) "\n\n"
           "Example:\n\n" (%indented example) "\n"))))

(define (%describe-name cx name)
  (define pages
    (filter (lambda (page) page) (list (%command-page cx name) (%function-page name))))
  (show-documentation!
    cx
    (if (null? pages)
        (string-append
          name " has no description.\n\n"
          "Either there is nothing of that name, or it was made with define alone.\n"
          "Commands made with define-command have one.\n")
        (string-join pages "\n"))))

;; A candidate for a name help can describe.
(define (%help-candidate cx name)
  (define command (command-documentation cx name))
  (define function (if command #f (function-documentation name)))
  (list name
        (cond [command (list-ref command 0)]
              [function (%first-sentence (list-ref function 2))]
              [else ""])
        (if command "command" "")
        (if command (list-ref command 4) "")))

;; Names in order, with Vyne's own parts, whose names begin with %, after the rest.
(define (%ordered names)
  (define (own? name) (starts-with? name "%"))
  (define sorted (sort names string<?))
  (append (filter (lambda (name) (not (own? name))) sorted) (filter own? sorted)))

;; The names of the commands and of the functions, each once, in order.
(define (%help-names cx)
  (define commands (command-names cx))
  (define functions
    (filter (lambda (name) (not (command-documentation cx name))) (function-names)))
  (%ordered (append commands functions)))

(define-command "describe-function" "help"
  "Describe a function or command chosen by name: what it takes and does, and an example."
  "C-h f u n d o RET"
  (lambda (cx)
    (define name (prompt-answer cx))
    (if name
        (%describe-name cx name)
        (prompt! cx "Describe function: " "describe-function"
                 (map (lambda (name) (%help-candidate cx name)) (%help-names cx))))))
(bind-key "C-h f" "describe-function")

(define-command "describe-command" "help"
  "Describe a command chosen by name: what it does, its keys and an example."
  "C-h x u n d o RET"
  (lambda (cx)
    (define name (prompt-answer cx))
    (if name
        (show-documentation!
          cx (or (%command-page cx name) (string-append "There is no command " name ".\n")))
        (prompt! cx "Describe command: " "describe-command"
                 (map (lambda (name) (%help-candidate cx name))
                      (sort (command-names cx) string<?))))))
(bind-key "C-h x" "describe-command")

(define-command "describe-key" "help"
  "Describe the command that a key sequence runs, typed after this one."
  "C-h k C-f"
  (lambda (cx)
    (define told (command-data cx))
    (if (null? told)
        (begin
          (message! cx "Describe key: ")
          (read-key-sequence! cx "describe-key"))
        (let ([keys (car told)]
              [name (car (cdr told))])
          (if (equal? name "")
              (message! cx (string-append keys " is undefined"))
              (show-documentation!
                cx
                (string-append keys " runs " (%link name) ".\n\n"
                               (or (%command-page cx name)
                                   "No command of that name is defined.\n"))))))))
(bind-key "C-h k" "describe-key")

(define (%mentions? text part)
  (string-contains? (string-downcase text) (string-downcase part)))

(define (%apropos-line name description)
  (string-append
    "  " (%link name) "\n" (%indented (%indented (%filled description))) "\n"))

(define (%apropos cx part)
  (define commands
    (filter (lambda (name)
              (or (%mentions? name part)
                  (%mentions? (list-ref (command-documentation cx name) 0) part)))
            (sort (command-names cx) string<?)))
  (define functions
    (filter (lambda (name)
              (or (%mentions? name part)
                  (%mentions? (list-ref (function-documentation name) 2) part)))
            (%ordered (function-names))))
  (string-append
    "Names and descriptions that mention \"" part "\". RET on a name describes it.\n"
    "\nCommands:\n\n"
    (apply string-append
           (map (lambda (name)
                  (%apropos-line name (list-ref (command-documentation cx name) 0)))
                commands))
    "\nFunctions:\n\n"
    (apply string-append
           (map (lambda (name)
                  (%apropos-line
                    name (%first-sentence (list-ref (function-documentation name) 2))))
                functions))))

(define-command "apropos" "help"
  "List the commands and functions whose name or description mentions what is typed."
  "C-h a u n d o RET"
  (lambda (cx)
    (define part (prompt-answer cx))
    (if part
        (show-documentation! cx (%apropos cx part))
        (prompt-text! cx "Apropos: " "apropos" ""))))
(bind-key "C-h a" "apropos")

(define (%padded text width)
  (if (< (string-length text) width)
      (%padded (string-append text " ") width)
      text))

;; A line for a binding: its keys, then the command they run.
(define (%binding-line binding)
  (string-append
    (%padded (car binding) 14) " " (%link (car (cdr binding))) "\n"))

;; The keys a mode's keymap binds, each with the command it runs.
(define (%mode-keys cx name)
  (define bindings
    (sort (keymap-bindings cx name)
          (lambda (one other) (string<? (car one) (car other)))))
  (if (null? bindings)
      "      Binds no keys of its own.\n"
      (apply string-append
             (map (lambda (binding)
                    (string-append "      " (%binding-line binding)))
                  bindings))))

(define (%mode-lines cx name)
  ;; An input mode has no command of its name to describe or to lead to.
  (define about (command-documentation cx name))
  (define mode (hash-try-get %modes name))
  (string-append
    "  " (if about (%link name) name) "\n"
    (%indented (%indented (%indented (%filled (cond [about (list-ref about 0)]
                                                   [mode (list-ref mode 0)]
                                                   [else ""])))))
    "\n\n"
    (%mode-keys cx name)))

(define (%buffer-modes-page cx)
  (define major (major-mode cx))
  (define minor (minor-modes cx))
  (string-append
    "Modes of " (buffer-name cx) " and their keys. RET on a name describes it.\n"
    "\nMajor mode:\n\n"
    (if major (%mode-lines cx major) "  none\n")
    "\nMinor modes:\n\n"
    (if (null? minor)
        "  none\n"
        (string-join (map (lambda (name) (%mode-lines cx name)) minor) "\n"))
    "\nWhere two of these bind the same keys, a minor mode comes first.\n"
    "C-h b lists all the keys in effect. C-u C-h m describes a mode you name.\n"))

(define (%named-mode-page cx name)
  (define mode (hash-try-get %modes name))
  (if mode
      (string-append
        name (if (equal? (list-ref mode 1) "input") " is an " " is a ") (list-ref mode 1)
        (if (equal? (list-ref mode 1) "input")
            " mode: Vyne puts your keys in it for a while.\n\n"
            " mode. RET on a name describes it.\n\n")
        (%mode-lines cx name))
      (string-append "No mode is named " name ".\n")))

(define (%mode-choices)
  (map (lambda (name)
         (list name (%first-sentence (list-ref (hash-ref %modes name) 0)) "command"))
       (%ordered (hash-keys->list %modes))))

(define-command "describe-mode" "help"
  "Describe the modes on in the buffer and list the keys each binds. After C-u, describe a mode chosen by name."
  "C-h m"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [chosen (show-documentation! cx (%named-mode-page cx chosen))]
      [(prefix-argument cx)
       (prompt! cx "Describe mode: " "describe-mode" (%mode-choices))]
      [else (show-documentation! cx (%buffer-modes-page cx))])))
(bind-key "C-h m" "describe-mode")

(define-command "describe-bindings" "help"
  "List the keys in effect in the buffer and the commands they run, except those of prompts and searches."
  "C-h b"
  (lambda (cx)
    (define bindings
      (sort (key-bindings cx) (lambda (one other) (string<? (car one) (car other)))))
    (show-documentation!
      cx
      (string-append
        "Keys in " (buffer-name cx) ". RET on a command describes it.\n\n"
        (apply string-append
               (map (lambda (binding) (string-append "  " (%binding-line binding)))
                    bindings))))))
(bind-key "C-h b" "describe-bindings")

(define (%written value)
  (cond [(string? value) (string-append "\"" value "\"")]
        [(equal? value #t) "#t"]
        [(equal? value #f) "#f"]
        [(symbol? value) (string-append "'" (symbol->string value))]
        [else (to-string value)]))

(define (%about-setting name)
  (or (setting-documentation name) "A setting with no description."))

(define-command "describe-variable" "help"
  "Describe a setting chosen by name: what it is, its value and how to change it."
  "C-h v f o n t - s i z e RET"
  (lambda (cx)
    (define name (prompt-answer cx))
    (if name
        (let ([value (%written (setting name))])
          (show-documentation!
            cx
            (string-append
              name " is a setting.\n\n"
              (%filled (%about-setting name)) "\n\n"
              "Value: " value "\n\n"
              "To change it, in your init file or with M-:\n\n"
              "  (set-setting! \"" name "\" " value ")\n")))
        (prompt! cx "Describe setting: " "describe-variable"
                 (map (lambda (name) (list name (%about-setting name)))
                      (sort (setting-names) string<?))))))
(bind-key "C-h v" "describe-variable")

;; What may not be part of a name.
(define %not-in-names
  (list " " "\t" "(" ")" "[" "]" "\"" "'" "`" "," ";" ":"))

(define (%in-name? text)
  (not (member text %not-in-names)))

;; Where the name that reaches a position starts, no further back than a limit.
(define (%name-start cx position limit)
  (if (> position limit)
      (let ([before (previous-grapheme cx position)])
        (if (%in-name? (buffer-substring cx before position))
            (%name-start cx before limit)
            position))
      position))

(define (%name-end cx position limit)
  (if (< position limit)
      (let ([after (next-grapheme cx position)])
        (if (%in-name? (buffer-substring cx position after))
            (%name-end cx after limit)
            position))
      position))

;; The name around the cursor, or just before it, or "".
(define (%name-at-point cx)
  (define head
    (car (cdr (list-ref (selections cx) (primary-selection cx)))))
  (define line (line-at cx head))
  (define name
    (buffer-substring cx
                      (%name-start cx head (line-start cx line))
                      (%name-end cx head (line-end cx line))))
  ;; A sentence may end right after a name.
  (if (and (> (string-length name) 1) (ends-with? name "."))
      (substring name 0 (- (string-length name) 1))
      name))

(define (%describe-at-point cx)
  (define name (%name-at-point cx))
  (if (equal? name "")
      (message! cx "No name at the cursor")
      (%describe-name cx name)))

(define %documentation-buffer "*documentation*")
;; Over the bottom, while the code above keeps the keyboard.
(display-rule! "documentation" (list "name" %documentation-buffer)
               (list "popup-bottom") 30 #f)

;; Shows what a language server says of the cursor, which is Markdown: all of it in a
;; buffer of its own, and the line that says what it is about below the windows.
(define (%show-told cx told)
  (define line (markdown-line cx told))
  (if line
      (begin
        (set-markdown-text! cx %documentation-buffer told)
        (display-buffer cx %documentation-buffer)
        (message! cx line))
      (message! cx "Nothing is said of this")))

;; The buffer Markdown is read formatted in, and the number of the one it was last
;; made from.
(define %markdown-preview "*markdown preview*")
(display-rule! "markdown-preview" (list "name" %markdown-preview)
               (list "split-right" "split-below" "popup-bottom") #f #f)
(define %previewed #f)

(define-command "markdown-preview" "help"
  "Show the Markdown of this buffer formatted, in another window, and again each time the buffer is saved."
  "M-x m a r k d o w n - p r e v i e w RET"
  (lambda (cx)
    (set! %previewed (buffer-id cx (buffer-name cx)))
    (set-markdown-text! cx %markdown-preview (buffer-substring cx 0 (buffer-size cx)))
    (display-buffer cx %markdown-preview)))
(bind-key-in "markdown-mode" "C-c C-p" "markdown-preview")

(add-hook! "file-saved-hook" "markdown-preview"
  (lambda (cx)
    (when (and (equal? (buffer-id cx (buffer-name cx)) %previewed)
               (buffer-id cx %markdown-preview))
      (refresh-markdown-text! cx %markdown-preview
                              (buffer-substring cx 0 (buffer-size cx))))))

(define-command "describe-symbol-at-point" "help"
  "Describe the command or function whose name is at the cursor. In a buffer a language server serves, show what the server says of what is at the cursor."
  "u n d o C-h ."
  (lambda (cx)
    (define data (command-data cx))
    (cond [(pair? data) (%show-told cx (cadr data))]
          [(language-server-buffer? cx)
           (ask-language-server! cx "hover" "describe-symbol-at-point")]
          [else (%describe-at-point cx)])))
(bind-key "C-h ." "describe-symbol-at-point")

;; What a language server says of the cursor, beside it.
(define (%tell-beside cx told)
  (if (markdown-line cx told)
      (show-markdown-at-cursor! cx told)
      (message! cx "Nothing is said of this")))

;; What help knows of the name at the cursor, beside it, as plain text.
(define (%describe-beside cx)
  (define name (%name-at-point cx))
  (define pages
    (filter (lambda (page) page) (list (%command-page cx name) (%function-page name))))
  (cond [(equal? name "") (message! cx "No name at the cursor")]
        [(null? pages) (message! cx (string-append name " has no description"))]
        [else (show-markdown-at-cursor!
                cx
                (string-append "~~~text\n"
                               (car (%unmarked cx (string-join pages "\n")))
                               "\n~~~"))]))

(define-command "describe-at-cursor" "help"
  "Show what is at the cursor in a box beside it, until the next key: what a language server says of it, or else what help says of the name."
  "u n d o C-h p"
  (lambda (cx)
    (define data (command-data cx))
    (cond [(pair? data) (%tell-beside cx (cadr data))]
          [(language-server-buffer? cx)
           (ask-language-server! cx "hover" "describe-at-cursor")]
          [else (%describe-beside cx)])))
(bind-key "C-h p" "describe-at-cursor")

(define-command "describe-call" "help"
  "Describe the function whose call is being typed at the cursor."
  "M-x s c h e m e - m o d e RET ( r e p l a c e ! SPC C-c C-d"
  (lambda (cx)
    (define name (called-name cx))
    (if name
        (%describe-name cx name)
        (message! cx "No documented call at the cursor"))))
(bind-key-in "scheme-mode" "C-c C-d" "describe-call")

(define (%apropos-commands cx part)
  (define commands
    (filter (lambda (name)
              (or (%mentions? name part)
                  (%mentions? (list-ref (command-documentation cx name) 0) part)))
            (sort (command-names cx) string<?)))
  (string-append
    "Commands whose name or description mentions \"" part "\". RET on a name describes it.\n\n"
    (apply string-append
           (map (lambda (name)
                  (%apropos-line name (list-ref (command-documentation cx name) 0)))
                commands))))

(define-command "apropos-command" "help"
  "List the commands whose name or description mentions what is typed."
  "M-x a p r o p o s - c o m m a n d RET"
  (lambda (cx)
    (define part (prompt-answer cx))
    (if part
        (show-documentation! cx (%apropos-commands cx part))
        (prompt-text! cx "Apropos command: " "apropos-command" ""))))

(define (%runs name)
  (lambda (cx arguments) (run-command! cx name)))

(define-menu "help-menu" "Help" "Choose from a menu what to ask help about."
  (list
    (list "Describe"
          (menu-action "f" "A function or command" (%runs "describe-function"))
          (menu-action "k" "What a key does" (%runs "describe-key"))
          (menu-action "m" "The buffer's modes" (%runs "describe-mode"))
          (menu-action "b" "The keys in effect" (%runs "describe-bindings"))
          (menu-action "v" "A setting" (%runs "describe-variable")))
    (list "Find"
          (menu-switch "- c" "Commands only" "commands")
          (menu-action "a" "What mentions a word"
                       (lambda (cx arguments)
                         (run-command! cx (if (member "commands" arguments)
                                              "apropos-command"
                                              "apropos")))))))
(bind-key "C-h C-h" "help-menu")

(define-major-mode "help-mode" "Help" "Read what help says." (list "*help*"))

(define-command "help-follow" "help"
  "In help, describe the command or function whose name is at the cursor."
  "C-h x u n d o RET RET"
  (lambda (cx) (%describe-at-point cx)))
(bind-key-in "help-mode" "RET" "help-follow")

(%document! "definition-source"
            "help"
            "name"
            "Return where the command or function of a name is defined and the source of the definition, as a list of two strings, or #f if there is none to show: Vyne's own Scheme, what the init file and evaluated code define at their top level, and the Rust of the helpers."
            "(car (definition-source \"display-buffer\"))")

(define (%source-page name)
  (define source (definition-source name))
  (and source
       (string-append
         (%link name) " is defined in " (car source) ":\n\n" (car (cdr source)) "\n"
         (if (definition-place name) "\no opens the file there.\n" ""))))

(define-command "help-source" "help"
  "In help, show the source of the command or function whose name is at the cursor."
  "C-h x u n d o RET s"
  (lambda (cx)
    (define name (%name-at-point cx))
    (define page (and (not (equal? name "")) (%source-page name)))
    (cond [page (show-documentation! cx page)]
          [(equal? name "") (message! cx "No name at the cursor")]
          [else (message! cx (string-append "No source to show for " name))])))
(bind-key-in "help-mode" "s" "help-source")

;; Shows the file of a place that definition-place gave, at its line.
(define (%open-place! cx place)
  (define file (list-ref place 1))
  (if (equal? (car place) "vyne")
      (let ([buffer (string-append "*source: " file "*")])
        (set-buffer-text! cx buffer (vyne-source file))
        (display-buffer cx buffer))
      (open-file! cx file))
  (show-at-line! cx (string->number (list-ref place 2))))

(define-command "help-open-source" "help"
  "In help, open the file where the command or function whose name is at the cursor is defined, at that line. Vyne's own files open as copies that cannot be changed."
  "C-h x u n d o RET o"
  (lambda (cx)
    (define name (%name-at-point cx))
    (define place (and (not (equal? name "")) (definition-place name)))
    (cond [place (%open-place! cx place)]
          [(equal? name "") (message! cx "No name at the cursor")]
          [else (message! cx (string-append "No file to open for " name))])))
(bind-key-in "help-mode" "o" "help-open-source")

(define-command "help-back" "help"
  "Go back to the page help showed before this one."
  "C-h x u n d o RET C-h x y a n k RET l"
  (lambda (cx)
    (if (or (null? %help-pages) (null? (cdr %help-pages)))
        (message! cx "No page before this one")
        (begin
          (set! %help-ahead (cons (car %help-pages) %help-ahead))
          (set! %help-pages (cdr %help-pages))
          (%help-show cx (car %help-pages))))))
(bind-key-in "help-mode" "l" "help-back")

(define-command "help-forward" "help"
  "Go forward again to the page gone back from."
  "C-h x u n d o RET C-h x y a n k RET l r"
  (lambda (cx)
    (if (null? %help-ahead)
        (message! cx "No page after this one")
        (let ([page (car %help-ahead)])
          (set! %help-ahead (cdr %help-ahead))
          (set! %help-pages (cons page %help-pages))
          (%help-show cx page)))))
(bind-key-in "help-mode" "r" "help-forward")

(define-command "help-quit" "help"
  "Leave help: close a window made for it, or show what the window showed before."
  "C-h b q"
  (lambda (cx) (quit-window! cx)))
(bind-key-in "help-mode" "q" "help-quit")
