;; Transient menus: a panel of keys that stays open while its switches and options are
;; set, until an action is chosen. The core shows the panel and says which key was
;; chosen; all else is here. See docs/features/menus.md.

;; Menus by name: lists of a title and groups. A group is a list of a title and then
;; its entries.
(define %menus (hash))

(struct %entry (kind keys description what danger))

(define (%make-entry kind keys description what)
  (define written (%check-keys keys))
  (define parts (split-many written " "))
  (cond [(equal? (trim description) "") (error "a menu entry needs a description:" keys)]
        [(or (member (car parts) (list "?" "DEL" "C-x" "M-p" "M-n")) (member "C-g" parts))
         (error "a menu keeps a first ?, DEL, C-x, M-p or M-n, and C-g, for itself:" keys)]
        [else (%entry kind written description what "")]))

;; Of two entries whose keys are the same, or start the same way, one could not be
;; chosen.
(define (%check-apart entries)
  (unless (null? entries)
    (let ([first (string-append (%entry-keys (car entries)) " ")])
      (for-each (lambda (other)
                  (define second (string-append (%entry-keys other) " "))
                  (when (or (starts-with? first second) (starts-with? second first))
                    (error "these keys of a menu get in each other's way:"
                           (%entry-keys (car entries))
                           (%entry-keys other))))
                (cdr entries)))
    (%check-apart (cdr entries))))

(define (%check-groups groups)
  (%check-apart (apply append (map cdr groups))))

(%document! "menu-switch"
            "menus"
            "keys description argument"
            "Return a menu entry that is on or off. While it is on, the argument is among those given to the menu's actions."
            "(menu-switch \"- v\" \"Say more\" \"verbose\")")

(define (menu-switch keys description argument)
  (%make-entry "switch" keys description argument))

(%document! "menu-option"
            "menus"
            "keys description argument"
            "Return a menu entry that holds a value the user types. While it has one, the argument followed by the value is among those given to the menu's actions. Choosing it again clears it."
            "(menu-option \"- m\" \"Message\" \"message=\")")

(define (menu-option keys description argument)
  (%make-entry "option" keys description argument))

(%document! "menu-action"
            "menus"
            "keys description procedure"
            "Return a menu entry that closes the menu and calls a procedure with a command's context and the arguments of the switches and options that are set, in the order the menu lists them."
            "(menu-action \"c\" \"Count\" (lambda (cx arguments) (message! cx (to-string (length arguments)))))")

(define (menu-action keys description procedure)
  (if (function? procedure)
      (%make-entry "action" keys description procedure)
      (error "menu-action needs a procedure for" keys)))

(%document! "menu-destructive"
            "menus"
            "entry . note"
            "Return the menu entry marked as one that destroys something, which a menu shows with its label in the error colour and the note beside it (\"asks first\" if none is given). Say \"asks first\" only of an action that asks before it does anything."
            "(menu-destructive (menu-action \"k\" \"Drop\" (lambda (cx arguments) (message! cx \"dropped\"))))")

(define (menu-destructive entry . note)
  (%entry (%entry-kind entry) (%entry-keys entry) (%entry-description entry) (%entry-what entry)
          (if (null? note) "asks first" (car note))))

(%document! "menu-unavailable"
            "menus"
            "entry why"
            "Return the menu entry as one that cannot act now: the menu draws it muted with why beside it, and its keys say why and leave the menu open."
            "(menu-unavailable (menu-action \"p\" \"Pause\" (lambda (cx arguments) (message! cx \"paused\"))) \"nothing runs\")")

(define (menu-unavailable entry why)
  (%entry "off" (%entry-keys entry) (%entry-description entry) why ""))

(%document! "menu-submenu"
            "menus"
            "keys description name"
            "Return a menu entry that goes to the menu of a name. DEL there comes back."
            "(menu-submenu \"h\" \"Help\" 'help-menu)")

(define (menu-submenu keys description name)
  (%make-entry "submenu" keys description (%name name)))

(%document! "define-menu"
            "menus"
            "name title description groups"
            "Define a menu, or replace the one of its name, with the command of its name that opens it, which is returned. Each group is a list of a heading and then its entries, made with menu-switch, menu-option, menu-action and menu-submenu. In every menu ? shows what the next key chosen is, DEL goes back from a submenu, and C-g leaves."
            "(define-menu 'greet-menu \"Greet\" \"Choose a greeting.\"\n  (list (list \"How\"\n              (menu-switch \"- l\" \"Loudly\" \"loud\")\n              (menu-action \"g\" \"Greet\"\n                (lambda (cx arguments)\n                  (message! cx (if (null? arguments) \"hello\" \"HELLO\")))))))")

(define (define-menu given title description groups)
  (define name (%name given))
  (%check-groups groups)
  (set! %menus (hash-insert %menus name (list title groups)))
  (define-command name "menus" description (%typed-command name)
    (lambda (cx) (%menu-command cx name))))

(%document! "add-menu-entry!"
            "menus"
            "name heading entry"
            "Add an entry to the menu of a name, under a heading, which is added if the menu has none of it. An entry of the same keys there is replaced. A menu there is none of is an error."
            "(add-menu-entry! 'help-menu \"Find\"\n  (menu-action \"u\" \"Undo\" (lambda (cx arguments) (undo! cx))))")

(define (add-menu-entry! given heading entry)
  (define name (%name given))
  (define menu (hash-try-get %menus name))
  (if menu
      (let* ([others (lambda (entries)
                       (filter (lambda (other)
                                 (not (equal? (%entry-keys other) (%entry-keys entry))))
                               entries))]
             [groups (map (lambda (group) (cons (car group) (others (cdr group))))
                          (car (cdr menu)))]
             [found (assoc heading groups)]
             [added (if found
                        (map (lambda (group)
                               (if (equal? (car group) heading)
                                   (append group (list entry))
                                   group))
                             groups)
                        (append groups (list (list heading entry))))])
        (%check-groups added)
        (set! %menus (hash-insert %menus name (list (car menu) added))))
      (error "there is no menu named" name)))

;; The state of an open menu, as the strings the core keeps: the names of the menu
;; shown and those it was reached through, joined by tabs; whether help was asked for;
;; then each value set, as its menu, keys and value joined by tabs.

(define (%joined parts) (string-join parts "\t"))
(define (%parts text) (split-many text "\t"))

(define (%entries-of name)
  (define menu (hash-try-get %menus name))
  (if menu
      (apply append (map cdr (car (cdr menu))))
      (error "there is no menu named" name)))

(define (%value-of values name keys)
  (define found
    (filter (lambda (value)
              (let ([parts (%parts value)])
                (and (equal? (car parts) name) (equal? (list-ref parts 1) keys))))
            values))
  (if (null? found) #f (list-ref (%parts (car found)) 2)))

(define (%without-value values name keys)
  (filter (lambda (value)
            (let ([parts (%parts value)])
              (not (and (equal? (car parts) name) (equal? (list-ref parts 1) keys)))))
          values))

;; What an entry that is set passes to actions, or #f.
(define (%argument values name entry)
  (define value (%value-of values name (%entry-keys entry)))
  (cond [(or (not value) (equal? (%entry-kind entry) "off")) #f]
        [(equal? (%entry-kind entry) "option")
         (string-append (%entry-what entry) value)]
        [else (%entry-what entry)]))

(define (%shown values name heading entry)
  (define kind (%entry-kind entry))
  (define set (%argument values name entry))
  (list heading
        (%entry-keys entry)
        (%entry-description entry)
        (cond [set set]
              [(member kind (list "switch" "option" "off")) (%entry-what entry)]
              [else ""])
        (cond [set "set"] [(equal? kind "off") "off"] [else ""])
        (%entry-danger entry)))

;; Menus' saved defaults: each name to lists of keys and a value, joined by tabs.
(define %menu-defaults (hash))

(define (%restore-menu-defaults! kept)
  (for-each (lambda (menu)
              (set! %menu-defaults (hash-insert %menu-defaults (car menu) (cdr menu))))
            kept))

;; The values a menu starts with: the saved defaults of every menu.
(define (%default-values)
  (apply append
         (map (lambda (name)
                (map (lambda (item) (string-append name "\t" item))
                     (hash-ref %menu-defaults name)))
              (hash-keys->list %menu-defaults))))

;; What is set in the menu of a name, as lists of keys and a value, joined by tabs, in
;; the order the menu lists its entries.
(define (%set-in values name)
  (define items
    (map (lambda (entry)
           (define keys (%entry-keys entry))
           (define value (%value-of values name keys))
           (if value (string-append keys "\t" value) #f))
         (%entries-of name)))
  (filter (lambda (item) item) items))

;; The sets of arguments a menu's actions have been given, the latest first, are kept
;; as the answers to prompts are, each one text with a line for each argument.
(define (%history-name name) (string-append "menu:" name))

(define (%use-menu! cx name values)
  (define used (string-join (%set-in values name) "\n"))
  (unless (equal? used "")
    (%keep-answer! (%history-name name) used)
    (%remember! cx (%history-name name) used)))

(define (%place-of item items)
  (cond [(null? items) #f]
        [(equal? item (car items)) 0]
        [else (let ([later (%place-of item (cdr items))])
                (if later (+ later 1) #f))]))

;; The values with the menu of a name set as it was used one step further back, or
;; with older -1 one step later: from what is set now, if it was used so. #f where
;; there is no further to go.
(define (%recalled values name older)
  (define past (%past-answers (%history-name name)))
  (define now (string-join (%set-in values name) "\n"))
  (define here (%place-of now past))
  (define wanted (if here (+ here older) (if (> older 0) 0 -1)))
  (define others
    (filter (lambda (value) (not (equal? (car (%parts value)) name))) values))
  (cond [(and (>= wanted 0) (< wanted (length past)))
         (append (map (lambda (item) (string-append name "\t" item))
                      (split-many (list-ref past wanted) "\n"))
                 others)]
        ;; Later than the latest is nothing set.
        [(and here (= wanted -1)) others]
        [else #f]))

(define (%save-menu-defaults! cx name values)
  (define items (%set-in values name))
  (set! %menu-defaults
        (if (null? items)
            (hash-remove %menu-defaults name)
            (hash-insert %menu-defaults name items)))
  (%save-defaults! cx name items)
  (define title (car (hash-ref %menus name)))
  (message! cx (if (null? items)
                   (string-append title " has no defaults now")
                   (string-append "Saved as the defaults of " title))))

;; The keys a menu has besides its entries', each with what it does.
(define %own-keys
  (list (list "C-x s" "save as defaults")
        (list "M-p" "used before")
        (list "M-n" "used after")))

(define (%menu-open cx command stack help values)
  (define name (car stack))
  (%entries-of name)
  (define menu (hash-try-get %menus name))
  (define entries
    (apply append
           (map (lambda (group)
                  (map (lambda (entry) (%shown values name (car group) entry))
                       (cdr group)))
                (car (cdr menu)))))
  (define settable
    (filter (lambda (entry)
              (member (%entry-kind entry) (list "switch" "option")))
            (%entries-of name)))
  (define own
    (append
      ;; The core needs the entry; a client leaves it out while help is off, as the header says it.
      (list (list "Menu" "?" (if help "choose a key to hear what it is" "help for an entry") "" help))
      (if (null? (cdr stack)) (list) (list (list "Menu" "DEL" "back" "" "")))
      (if (null? settable)
          (list)
          (map (lambda (key) (list "Menu" (car key) (car (cdr key)) "" "")) %own-keys))))
  (%open-menu! cx command (car menu) (append entries (map %flag own))
               (append (list (%joined stack) (if help "help" "")) values)))

;; The core takes a string where a menu's own entries have a boolean.
(define (%flag entry)
  (if (equal? (list-ref entry 4) #t)
      (append (take entry 4) (list "set" ""))
      (if (equal? (list-ref entry 4) #f)
          (append (take entry 4) (list "" ""))
          (if (= (length entry) 5) (append entry (list "")) entry))))

(define (%entry-help entry)
  (define kind (%entry-kind entry))
  (string-append
    (%entry-keys entry) ": " (%entry-description entry)
    (cond [(equal? kind "switch") (string-append " (a switch: " (%entry-what entry) ")")]
          [(equal? kind "option") (string-append " (takes a value: " (%entry-what entry) ")")]
          [(equal? kind "submenu") " (a menu)"]
          [(equal? kind "off") (string-append " (not now: " (%entry-what entry) ")")]
          [else " (an action)"])))

(define (%menu-choose cx command keys stack help values)
  (define name (car stack))
  (define found
    (filter (lambda (entry) (equal? (%entry-keys entry) keys)) (%entries-of name)))
  (cond
    [(equal? keys "?") (%menu-open cx command stack (not help) values)]
    [(equal? keys "DEL") (%menu-open cx command (cdr stack) #f values)]
    [(and help (assoc keys %own-keys))
     (message! cx (string-append keys ": " (car (cdr (assoc keys %own-keys)))))
     (%menu-open cx command stack #f values)]
    [(equal? keys "C-x s")
     (%save-menu-defaults! cx name values)
     (%menu-open cx command stack #f values)]
    [(member keys (list "M-p" "M-n"))
     (define recalled (%recalled values name (if (equal? keys "M-p") 1 -1)))
     (unless recalled
       (message! cx (if (equal? keys "M-p") "Nothing used before" "Nothing used after")))
     (%menu-open cx command stack #f (or recalled values))]
    [(null? found) (%menu-open cx command stack #f values)]
    [help
     (message! cx (%entry-help (car found)))
     (%menu-open cx command stack #f values)]
    [else
     (let* ([entry (car found)]
            [kind (%entry-kind entry)]
            [set (%value-of values name keys)])
       (cond
         [(equal? kind "switch")
          (%menu-open cx command stack #f
                      (if set
                          (%without-value values name keys)
                          (cons (%joined (list name keys "on")) values)))]
         [(equal? kind "option")
          (if set
              (%menu-open cx command stack #f (%without-value values name keys))
              (begin
                (prompt-text! cx (string-append (%entry-description entry) ": ") command "")
                (%prompt-keep! cx (append (list keys (%joined stack) "") values))))]
         [(equal? kind "off")
          (message! cx (string-append (%entry-description entry) ": " (%entry-what entry)))
          (%menu-open cx command stack #f values)]
         [(equal? kind "submenu")
          (%menu-open cx command (cons (%entry-what entry) stack) #f values)]
         [else
          (%use-menu! cx name values)
          ((%entry-what entry)
           cx
           (filter (lambda (argument) argument)
                   (map (lambda (other) (%argument values name other))
                        (%entries-of name))))]))]))

;; What a menu's command does: opens the menu, or goes on with it once a key has been
;; chosen in it or an option's value typed.
(define (%menu-command cx name)
  (define told (command-data cx))
  (define answer (prompt-answer cx))
  (if (null? told)
      (%menu-open cx name (list name) #f (%default-values))
      (let* ([keys (car told)]
             [stack (%parts (list-ref told 1))]
             [help (equal? (list-ref told 2) "help")]
             [values (drop told 3)])
        (if answer
            (%menu-open cx name stack #f
                        (cons (%joined (list (car stack) keys answer))
                              (%without-value values (car stack) keys)))
            (%menu-choose cx name keys stack help values)))))

;; A menu made anew each time it is opened, for entries that depend on what is shown: the
;; command of its name calls this, with a procedure that returns the groups.
(define (%menu-fresh cx name title groups)
  (when (null? (command-data cx))
    (let ([made (groups)])
      (%check-groups made)
      (set! %menus (hash-insert %menus name (list title made)))))
  (%menu-command cx name))
