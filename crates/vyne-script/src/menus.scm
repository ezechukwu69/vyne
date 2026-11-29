;; Transient menus: a panel of keys that stays open while its switches and options are
;; set, until an action is chosen. The core shows the panel and says which key was
;; chosen; all else is here. See docs/features/menus.md.

;; Menus by name: lists of a title and groups. A group is a list of a title and then
;; its entries.
(define %menus (hash))

(struct %entry (kind keys description what))

(define (%make-entry kind keys description what)
  (define written (%check-keys keys))
  (define parts (split-many written " "))
  (cond [(equal? (trim description) "") (error "a menu entry needs a description:" keys)]
        [(or (member (car parts) (list "?" "DEL")) (member "C-g" parts))
         (error "a menu keeps a first ? or DEL, and C-g, for itself:" keys)]
        [else (%entry kind written description what)]))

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

(%document! "menu-submenu"
            "menus"
            "keys description name"
            "Return a menu entry that goes to the menu of a name. DEL there comes back."
            "(menu-submenu \"h\" \"Help\" \"help-menu\")")

(define (menu-submenu keys description name)
  (%make-entry "submenu" keys description name))

(%document! "define-menu"
            "menus"
            "name title description groups"
            "Define a menu, or replace the one of its name, with the command of its name that opens it, which is returned. Each group is a list of a heading and then its entries, made with menu-switch, menu-option, menu-action and menu-submenu. In every menu ? shows what the next key chosen is, DEL goes back from a submenu, and C-g leaves."
            "(define-menu \"greet-menu\" \"Greet\" \"Choose a greeting.\"\n  (list (list \"How\"\n              (menu-switch \"- l\" \"Loudly\" \"loud\")\n              (menu-action \"g\" \"Greet\"\n                (lambda (cx arguments)\n                  (message! cx (if (null? arguments) \"hello\" \"HELLO\")))))))")

(define (define-menu name title description groups)
  (%check-groups groups)
  (set! %menus (hash-insert %menus name (list title groups)))
  (define-command name "menus" description (%typed-command name)
    (lambda (cx) (%menu-command cx name))))

(%document! "add-menu-entry!"
            "menus"
            "name heading entry"
            "Add an entry to the menu of a name, under a heading, which is added if the menu has none of it. An entry of the same keys there is replaced. A menu there is none of is an error."
            "(add-menu-entry! \"help-menu\" \"Find\"\n  (menu-action \"u\" \"Undo\" (lambda (cx arguments) (undo! cx))))")

(define (add-menu-entry! name heading entry)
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
  (cond [(not value) #f]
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
              [(or (equal? kind "switch") (equal? kind "option")) (%entry-what entry)]
              [else ""])
        (if set "set" "")))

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
  (define own
    (append
      (list (list "Menu" "?" (if help "Choose a key to hear what it is" "What a key is") "" help))
      (if (null? (cdr stack)) (list) (list (list "Menu" "DEL" "Back" "" "")))))
  (%open-menu! cx command (car menu) (append entries (map %flag own))
               (append (list (%joined stack) (if help "help" "")) values)))

;; The core takes a string where a menu's own entries have a boolean.
(define (%flag entry)
  (if (equal? (list-ref entry 4) #t)
      (append (take entry 4) (list "set"))
      (if (equal? (list-ref entry 4) #f)
          (append (take entry 4) (list ""))
          entry)))

(define (%entry-help entry)
  (define kind (%entry-kind entry))
  (string-append
    (%entry-keys entry) ": " (%entry-description entry)
    (cond [(equal? kind "switch") (string-append " (a switch: " (%entry-what entry) ")")]
          [(equal? kind "option") (string-append " (takes a value: " (%entry-what entry) ")")]
          [(equal? kind "submenu") " (a menu)"]
          [else " (an action)"])))

(define (%menu-choose cx command keys stack help values)
  (define name (car stack))
  (define found
    (filter (lambda (entry) (equal? (%entry-keys entry) keys)) (%entries-of name)))
  (cond
    [(equal? keys "?") (%menu-open cx command stack (not help) values)]
    [(equal? keys "DEL") (%menu-open cx command (cdr stack) #f values)]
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
         [(equal? kind "submenu")
          (%menu-open cx command (cons (%entry-what entry) stack) #f values)]
         [else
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
      (%menu-open cx name (list name) #f (list))
      (let* ([keys (car told)]
             [stack (%parts (list-ref told 1))]
             [help (equal? (list-ref told 2) "help")]
             [values (drop told 3)])
        (if answer
            (%menu-open cx name stack #f
                        (cons (%joined (list (car stack) keys answer))
                              (%without-value values (car stack) keys)))
            (%menu-choose cx name keys stack help values)))))
