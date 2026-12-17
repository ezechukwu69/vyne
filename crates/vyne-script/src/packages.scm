;; Packages: Git commits named in packages.lock. Rust checks, fetches and writes
;; (packages.rs); these commands ask, and decide what the lockfile is to hold. See
;; docs/features/packages.md.
;;
;; A row is a line of the lockfile as a list: name, on or off, commit, address and
;; branch or tag, each - for none. A row of %package-status goes on with how the
;; package stands and the names it requires.

(define %package-buffer "*packages*")
(define-major-mode "packages-mode" "Packages"
  "Show this buffer as the list of packages." (list %package-buffer))

;; Rows fetched, and those still to be agreed to, while a package waits for what it
;; requires: #f, or a list of the two.
(define %package-waiting #f)

(define (%package-row-name row) (list-ref row 0))
(define (%package-row-state row) (list-ref row 1))
(define (%package-row-commit row) (list-ref row 2))
(define (%package-row-url row) (list-ref row 3))
(define (%package-row-track row) (list-ref row 4))

(define (%package-named rows name)
  (let ([found (filter (lambda (row) (equal? (%package-row-name row) name)) rows)])
    (if (null? found) #f (car found))))

(define (%package-short commit)
  (if (> (string-length commit) 7) (substring commit 0 7) commit))

(define (%package-with-state row state)
  (list (%package-row-name row)
        state
        (%package-row-commit row)
        (%package-row-url row)
        (%package-row-track row)))

;; The rows with those of the same names replaced by the new ones.
(define (%package-merge rows new)
  (append (filter (lambda (row) (not (%package-named new (%package-row-name row)))) rows)
          new))

(define (%package-busy? cx)
  (define busy (filter (lambda (task) (equal? (cadr task) "packages")) (running-tasks)))
  (unless (null? busy)
    (message! cx "A package operation is under way: try again when it has ended"))
  (not (null? busy)))

;; Asks before anything is fetched, naming each package and where it is from. The
;; command named gets the answer, and the rows as its data. Refusing comes first, so
;; that RET alone fetches nothing.
(define (%package-confirm cx command rows)
  (define shown
    (string-join
     (cons "Packages run as you, with all your permissions: they can do anything you can.\n"
           (map (lambda (row)
                  (string-append (%package-row-name row) "  " (%package-row-url row)
                                 (if (equal? (%package-row-track row) "-")
                                     ""
                                     (string-append "  " (%package-row-track row)))
                                 (if (equal? (%package-row-commit row) "-")
                                     ""
                                     (string-append "  at " (%package-row-commit row)))))
                rows))
     "\n"))
  (prompt-with-data!
   cx
   (string-append "Packages run as you. Fetch "
                  (string-join (map (lambda (row)
                                      (string-append (%package-row-name row)
                                                     " (" (%package-row-url row) ")"))
                                    rows)
                               ", ")
                  "? ")
   command
   (list (list "no" "fetch nothing" "" "" shown)
         (list "yes" "fetch and load" "" "" shown))
   (map (lambda (row) (string-join row " ")) rows))
  (set-history-order! cx #f))

;; Fetches rows beside the editor. What it comes to is, for each, a line "lock" and
;; the row with its commit, then a line "need", the name and a requirement.
(define (%package-fetch-rows rows)
  (let loop ([rows rows] [said (list)])
    (if (null? rows)
        said
        (let* ([row (car rows)]
               [name (%package-row-name row)]
               [found (%package-fetch! name
                                       (%package-row-url row)
                                       (%package-row-track row)
                                       (%package-row-commit row))]
               [pinned (list name
                             (%package-row-state row)
                             (car found)
                             (%package-row-url row)
                             (%package-row-track row))])
          (loop (cdr rows)
                (append said
                        (list (string-append "lock " (string-join pinned " ")))
                        (map (lambda (need) (string-append "need " name " " need))
                             (cdr found))))))))

(define (%package-start cx rows)
  (message! cx "Fetching packages...")
  (start-task! cx "packages" "package-fetched" (lambda () (%package-fetch-rows rows))))

;; The answer to a confirmation: fetches the rows kept with it if it was yes.
(define (%package-answered cx answer)
  (cond
    [(not (equal? answer "yes"))
     (set! %package-waiting #f)
     (message! cx "Nothing fetched")]
    [(%package-busy? cx) #f]
    [else (%package-start cx (map split-whitespace (command-data cx)))]))

;; What a requirement, (requirer name address branch), comes to beside the rows
;; fetched and wanted and the status of those there are: #f if one of them meets it,
;; a row to be fetched, or a string saying why it cannot be met.
(define (%package-need need rows status)
  (define requirer (list-ref need 0))
  (define name (list-ref need 1))
  (define url (list-ref need 2))
  (define found (or (%package-named rows name) (%package-named status name)))
  (define (cannot why)
    (string-append requirer " needs " name ", which " why))
  (cond
    [(and found (equal? (%package-row-state found) "off")) (cannot "is off")]
    [(and found
          (not (equal? url "-"))
          (not (equal? (%package-row-url found) "-"))
          (not (equal? (%package-row-url found) url)))
     (cannot (string-append "is from " (%package-row-url found) ", not " url))]
    [found #f]
    [(equal? url "-") (cannot "it gives no address for")]
    [else (list name "on" "-" url (list-ref need 3))]))

(define (%package-listed rows)
  (string-join (map (lambda (row)
                      (string-append (%package-row-name row)
                                     " (" (%package-short (%package-row-commit row)) ")"))
                    rows)
               ", "))

;; When a change to packages.lock takes effect: as the command ends, but not in safe
;; start, which loads nothing.
(define (%package-when)
  (if (%package-safe?) ", from the next normal start" ""))

;; Writes the lockfile with the rows fetched, and says which it changed. They are
;; loaded as the command ends.
(define (%package-lock-rows! cx fetched)
  (define held (%package-lock))
  (define changed
    (filter (lambda (row) (not (member row held))) fetched))
  (%package-write-lock! (%package-merge held fetched))
  (set! %package-waiting #f)
  (message! cx
            (if (null? changed)
                (string-append "Fetched " (%package-listed fetched)
                               ", as packages.lock names them" (%package-when))
                (string-append "Installed " (%package-listed changed) (%package-when)))))

;; Whatever was fetched is written only once all it requires is there: a requirement
;; not yet there is named, and fetched only when agreed to.
(define (%package-came cx lines)
  (define words (map split-whitespace lines))
  (define (of kind)
    (map cdr (filter (lambda (line) (equal? (car line) kind)) words)))
  (define fetched
    (%package-merge (if %package-waiting (car %package-waiting) (list)) (of "lock")))
  (define status (%package-status))
  (let loop ([needs (of "need")] [wanted (list)] [problems (list)])
    (if (null? needs)
        (cond
          [(not (null? problems))
           (set! %package-waiting #f)
           (message! cx (string-append "Nothing installed: " (string-join (reverse problems) "; ")))]
          [(null? wanted) (%package-lock-rows! cx fetched)]
          [else
           (set! %package-waiting (list fetched (reverse wanted)))
           (message! cx
                     (string-append
                      "Nothing is installed yet: also needed is "
                      (string-join (map (lambda (row)
                                          (string-append (%package-row-name row)
                                                         " (" (%package-row-url row) ")"))
                                        (reverse wanted))
                                   ", ")
                      ". M-x package-continue fetches it."))])
        (let* ([need (car needs)]
               ;; Those just fetched or wanted count before those there are.
               [found (%package-need need (append fetched wanted) status)])
          (cond
            [(string? found) (loop (cdr needs) wanted (cons found problems))]
            [found (loop (cdr needs) (cons found wanted) problems)]
            [else (loop (cdr needs) wanted problems)])))))

(define-command "package-fetched" "packages"
  "Write down the packages a fetch brought: what the task that fetches them runs."
  "M-x p a c k a g e - f e t c h e d RET"
  (lambda (cx)
    (define lines (command-data cx))
    (unless (null? lines)
      (%package-came cx lines))))

(define-command "package-install" "packages"
  "Fetch a package from a Git repository and add it to packages.lock, after asking. Give its name and address, then if wanted a branch or tag. It is loaded as soon as it is fetched."
  "M-x p a c k a g e - i n s t a l l RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (cond
      [(not answer)
       (prompt-text! cx "Install package (name address [branch or tag]): " "package-install" "")]
      ;; An answer to the confirmation comes with the rows asked about.
      [(not (null? (command-data cx))) (%package-answered cx answer)]
      [else
       (define words (split-whitespace answer))
       (cond
         [(or (< (length words) 2) (> (length words) 3))
          (message! cx "Give a name and an address, then if wanted a branch or tag")]
         [else
          (define name (car words))
          (define held (%package-named (%package-lock) name))
          (if (and held (not (equal? (%package-row-url held) "-")))
              (message! cx (string-append name " is in packages.lock already: see package-update"))
              (begin
                (set! %package-waiting #f)
                (%package-confirm cx "package-install"
                                  (list (list name "on" "-" (cadr words)
                                              (if (= (length words) 3) (list-ref words 2) "-"))))))])])))

(define-command "package-continue" "packages"
  "Fetch what a package being installed requires, after asking, and then install them together."
  "M-x p a c k a g e - c o n t i n u e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (cond
      [answer (%package-answered cx answer)]
      [%package-waiting (%package-confirm cx "package-continue" (cadr %package-waiting))]
      [else (message! cx "No package waits for another")])))

(define-command "package-sync" "packages"
  "Fetch the commits packages.lock names that are not here, after asking, and pin the lines that name none: how another machine gets the same packages."
  "M-x p a c k a g e - s y n c RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (if answer
        (%package-answered cx answer)
        (let ([rows (map (lambda (row) (list (list-ref row 0) (list-ref row 1) (list-ref row 2)
                                             (list-ref row 3) (list-ref row 4)))
                         (filter (lambda (row)
                                   (and (equal? (%package-row-state row) "on")
                                        (not (equal? (%package-row-url row) "-"))
                                        (equal? (list-ref row 5) "not installed")))
                                 (%package-status)))])
          (set! %package-waiting #f)
          (if (null? rows)
              (message! cx "Nothing to fetch: every package packages.lock names is here")
              (%package-confirm cx "package-sync" rows))))))

(define-command "package-update" "packages"
  "Move a package, or all of them, to the newest commit of the branch or tag followed, after asking. package-rollback brings the old commits back."
  "M-x p a c k a g e - u p d a t e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define rows
      (filter (lambda (row) (not (equal? (%package-row-url row) "-"))) (%package-lock)))
    (cond
      [(not answer)
       (if (null? rows)
           (message! cx "No package has an address to update from")
           (prompt! cx "Update package: " "package-update"
                    (cons "all" (map %package-row-name rows))))]
      [(not (null? (command-data cx))) (%package-answered cx answer)]
      [else
       (define chosen
         (if (equal? answer "all")
             rows
             (filter (lambda (row) (equal? (%package-row-name row) answer)) rows)))
       (set! %package-waiting #f)
       (if (null? chosen)
           (message! cx (string-append "No package to update is named " answer))
           (%package-confirm cx "package-update"
                             (map (lambda (row)
                                    (list (%package-row-name row) (%package-row-state row) "-"
                                          (%package-row-url row) (%package-row-track row)))
                                  chosen)))])))

;; The packages that are on and require the one of a name.
(define (%package-needing name status)
  (map %package-row-name
       (filter (lambda (row)
                 (and (equal? (%package-row-state row) "on")
                      (member name (list-tail row 6))))
               status)))

(define-command "package-remove" "packages"
  "Take a package out of packages.lock, unless one that is on requires it, and take back its commands, keys and hooks at once; its functions and settings stay until Vyne restarts. package-rollback brings it back."
  "M-x p a c k a g e - r e m o v e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define held (%package-lock))
    (cond
      [(not answer)
       (if (null? held)
           (message! cx "packages.lock names no package")
           (prompt! cx "Remove package: " "package-remove" (map %package-row-name held)))]
      [(%package-busy? cx) #f]
      [(not (%package-named held answer))
       (message! cx (string-append "packages.lock names no package " answer))]
      [else
       (define needing (%package-needing answer (%package-status)))
       (if (null? needing)
           (begin
             ;; Writing removes the checkouts no lockfile names, as those waiting.
             (set! %package-waiting #f)
             (%package-write-lock!
              (filter (lambda (row) (not (equal? (%package-row-name row) answer))) held))
             (message! cx (string-append "Removed " answer (%package-when)
                                         (if (%package-safe?)
                                             ""
                                             "; its functions and settings stay until restart")
                                         " (M-x package-rollback brings it back)")))
           (message! cx (string-append answer " is needed by " (string-join needing ", "))))])))

;; Turns a package on or off in the lockfile. One that comes with Vyne has no line
;; there unless it is off.
(define (%package-turn cx command state)
  (define answer (prompt-answer cx))
  (define there (%package-status))
  (define (own? row)
    (and (equal? (%package-row-url row) "-") (equal? (%package-row-commit row) "-")))
  (cond
    [(not answer)
     (define others
       (filter (lambda (row) (not (equal? (%package-row-state row) state))) there))
     (if (null? others)
         (message! cx (string-append "Every package is " state " already"))
         (prompt! cx (string-append "Turn " state " package: ") command
                  (map %package-row-name others)))]
    [(%package-busy? cx) #f]
    [(not (%package-named there answer))
     (message! cx (string-append "There is no package " answer))]
    ;; In safe start this is how a broken package is got past, whatever needs it.
    [(and (equal? state "off")
          (not (%package-safe?))
          (not (null? (%package-needing answer there))))
     (message! cx (string-append answer " is needed by "
                                 (string-join (%package-needing answer there) ", ")))]
    [else
     (define row (%package-named there answer))
     (define held
       (filter (lambda (held) (not (equal? (%package-row-name held) answer))) (%package-lock)))
     (define line (%package-with-state (list answer state (list-ref row 2) (list-ref row 3)
                                             (list-ref row 4))
                                       state))
     (set! %package-waiting #f)
     (%package-write-lock!
      (if (and (equal? state "on") (own? row)) held (append held (list line))))
     (message! cx (string-append answer " is " state (%package-when)
                                 (if (and (equal? state "off") (not (%package-safe?)))
                                     "; its functions and settings stay until restart"
                                     "")))]))

(define-command "package-disable" "packages"
  "Turn a package off in packages.lock, unless one that is on requires it, and take back its commands, keys and hooks at once; its functions and settings stay until Vyne restarts. Works in safe start, to get past a broken package."
  "M-x p a c k a g e - d i s a b l e RET"
  (lambda (cx) (%package-turn cx "package-disable" "off")))

(define-command "package-enable" "packages"
  "Turn a package on again, and load it."
  "M-x p a c k a g e - e n a b l e RET"
  (lambda (cx) (%package-turn cx "package-enable" "on")))

(define-command "package-rollback" "packages"
  "Put packages.lock back as it was before the last change to it. Doing it again redoes the change."
  "M-x p a c k a g e - r o l l b a c k RET"
  (lambda (cx)
    (cond
      [(%package-busy? cx) #f]
      [(%package-rollback!)
       (set! %package-waiting #f)
       (message! cx (string-append "packages.lock is as it was before its last change"
                                  (%package-when)))]
      [else (message! cx "There is nothing to roll back")])))

;; The list is a table, as the other lists are: one row to a package, its name the key.
(define %package-columns (list "" "Name" "Version" "API" "Source" "State"))

;; A section's heading, as the version control package draws its own: a blue bold line that
;; opens and closes the table under it.
(define (%package-section name open count)
  (ui-link (string-append (if open "▾ " "▸ ") name " (" (number->string count) ")")
           (string-append "section:" name)))

(define (%package-section-table model open rows)
  (if (and open (> rows 0))
      (framed (list 'border 'rounded)
              (ui-table model %package-columns 'label model 'rows (max 1 (min 16 rows))))
      (spacer 0)))

;; Whether the checked updates (each a list of the kind, the name and the detail) name a package.
(define (%package-updating? updates row)
  (not (null? (filter (lambda (words) (equal? (list-ref words 1) (%package-row-name row))) updates))))

;; The cells of a row that the columns show, as the places they have in it: the mark, then the
;; name, version, API, source and state.
(define %package-slots (list 2 6 7 8 9 10))

(define (%package-cell-text cell) (if (pair? cell) (car cell) cell))

(define (%package-pad-cell cell width)
  (define text (%package-cell-text cell))
  (define padded (string-append text (make-string (max 0 (- width (string-length text))) #\space)))
  (if (pair? cell) (cons padded (cdr cell)) padded))

;; How wide each column is over every row of every table, and two more, which are the room
;; between columns: tables size their columns by their own rows, so the lists are padded to
;; the same widths and their columns stand under each other.
(define (%package-widths rows)
  (map (lambda (slot)
         (+ 2 (foldl (lambda (row widest)
                       (max widest (string-length (%package-cell-text (list-ref row slot)))))
                     0 rows)))
       %package-slots))

(define (%package-pad-row row widths)
  (define (width-of slot)
    (let find ([slots %package-slots] [widths widths])
      (cond [(null? slots) #f]
            [(= (car slots) slot) (car widths)]
            [else (find (cdr slots) (cdr widths))])))
  (map (lambda (slot)
         (define width (width-of slot))
         (if width (%package-pad-cell (list-ref row slot) width) (list-ref row slot)))
       (range 0 (length row))))

;; The three lists of packages: those with an update, those that are on and those that are not.
(define (%package-fill! cx rows updates update-rows)
  (define (listed on?)
    (map (lambda (row) (%package-table-row row (%packages-loaded)))
         (filter (lambda (row)
                   (and (eq? on? (equal? (%package-row-state row) "on"))
                        (not (%package-updating? updates row))))
                 rows)))
  (define on (listed #t))
  (define off (listed #f))
  (define widths (%package-widths (append update-rows (append on off))))
  (define (padded rows) (map (lambda (row) (%package-pad-row row widths)) rows))
  (ui-model-set! cx %package-buffer "packages-updates" (padded update-rows))
  (ui-model-set! cx %package-buffer "packages" (padded on))
  (ui-model-set! cx %package-buffer "packages-off" (padded off)))

(define-component "package-list"
  (lambda (state)
    (define rows (hash-ref state 'rows))
    (define closed (hash-ref state 'closed))
    (define updates (hash-ref state 'updates))
    ;; A package with an update is listed under the updates only.
    (define quiet (filter (lambda (r) (not (%package-updating? updates r))) rows))
    (define on (filter (lambda (r) (equal? (%package-row-state r) "on")) quiet))
    (define off (filter (lambda (r) (not (equal? (%package-row-state r) "on"))) quiet))
    (define (open? name) (not (member name closed)))
    (framed
     (list 'border 'none 'padding 1)
     (row (list 'gap 2)
          (text "Packages" 'face 'ui-heading)
          (text (string-append (number->string (length rows)) " installed · "
                               (number->string (length (filter (lambda (r) (equal? (%package-row-state r) "on")) rows)))
                               " on · "
                               (number->string (length (%packages-loaded))) " loaded · plugin API "
                               (number->string (vyne-api-version)))
                'face 'ui-muted))
     (spacer 1)
     (if (%package-safe?)
         (text "Safe start: no package is loaded." 'face 'ui-heading)
         (spacer 0))
     (if (null? updates) (spacer 0) (%package-section "Updates available" (open? "Updates available") (length updates)))
     (if (null? updates) (spacer 0) (%package-section-table "packages-updates" (open? "Updates available") (length updates)))
     (if (null? rows) (text "No packages." 'face 'ui-muted) (%package-section "Installed" (open? "Installed") (length on)))
     (%package-section-table "packages" (open? "Installed") (length on))
     (if (null? off) (spacer 0) (%package-section "Off" (open? "Off") (length off)))
     (%package-section-table "packages-off" (open? "Off") (length off))
     ;; The actions, as the design's menu has them: a card with its title and how to leave it,
     ;; each action as its key as a cap and what it does, the one that removes in red.
     (framed (list 'border 'rounded 'padding 1 'width 60)
             (apply column (list 'gap 0)
                    (row (list 'gap 1)
                         (text "Packages" 'face 'ui-heading)
                         (ui-fill)
                         (text (ui-keycaps "C-g") 'face 'ui-muted)
                         (text "leave   " 'face 'ui-muted)
                         (text (ui-keycaps "?") 'face 'ui-muted)
                         (text "help for an entry" 'face 'ui-muted))
                    (text "Actions" 'face 'ui-muted)
                    (map (lambda (action)
                           (ui-row-button (list-ref action 2)
                                     (append (ui-keycaps (list-ref action 1))
                                             (list (list (list-ref action 2) (if (equal? (list-ref action 0) "remove") "error" "ui-text"))
                                                   (list (if (equal? (list-ref action 0) "remove") "  asks first" "") "ui-muted")))
                                     (list)
                                     'key (list-ref action 0)))
                         (list (list "install" "i" "install a package")
                               (list "update" "u" "update the package at point")
                               (list "enable" "e" "enable one")
                               (list "disable" "d" "disable one")
                               (list "remove" "x" "remove the package at point")
                               (list "rollback" "z" "roll packages.lock back")))))))
  (lambda (state event)
    (define cx (ui-event-context))
    (define commands
      (hash "install" "package-install" "update" "package-update" "enable" "package-enable"
            "disable" "package-disable" "remove" "package-remove" "rollback" "package-rollback"))
    (define key (let ([k (ui-event-key event)]) (if (equal? k "") (ui-event-value event) k)))
    (cond
      [(not (equal? (ui-event-name event) "activate")) state]
      [(hash-try-get commands key) (run-command! cx (hash-ref commands key)) state]
      [(starts-with? key "section:")
       (define name (substring key 8 (string-length key)))
       (define closed (hash-ref state 'closed))
       (hash-insert state 'closed
                    (if (member name closed)
                        (filter (lambda (n) (not (equal? n name))) closed)
                        (cons name closed)))]
      [else state]))
  (hash 'rows (list) 'closed (list) 'updates (list)))

(define (%package-table-row row loaded)
  (define name (%package-row-name row))
  (define on (equal? (%package-row-state row) "on"))
  (define url (%package-row-url row))
  (define commit (%package-row-commit row))
  (define state (cond [(not on) "disabled"]
                      [(member name loaded) "enabled"]
                      [else "enabled, not loaded"]))
  ;; The mark and the state are in the colours of the design: green when it runs, quiet when off.
  (list name "" (if on "✓" "○") "" #f (if on "success" "muted")
        name
        (if (equal? commit "-") "—" (%package-short commit))
        (number->string (vyne-api-version))
        (if (equal? url "-") "built in" (%package-url-short url))
        ;; A package that is not as it should be says how, where the state goes.
        (let ([how (list-ref row 5)])
          (if (starts-with? how "broken")
              (list how "error")
              (list state (cond [(not on) "muted"] [(member name loaded) "success"] [else "warning"]))))))

;; An address without its scheme, as the list shows it.
(define (%package-url-short url)
  (cond [(starts-with? url "https://") (substring url 8 (string-length url))]
        [(starts-with? url "http://") (substring url 7 (string-length url))]
        [else url]))

(define-command "package-list" "packages"
  "Show every package: whether it is on, its commit, how it stands and where it is from."
  "M-x p a c k a g e - l i s t RET"
  (lambda (cx)
    (define rows (%package-status))
    (ui-open! cx "package-list" %package-buffer)
    (ui-set-state! cx %package-buffer (hash 'rows rows 'closed (list) 'updates (list)))
    (%package-fill! cx rows (list) (list))
    (display-buffer cx %package-buffer)
    ;; Whether newer commits are there is asked of the remotes beside the editor, never in it.
    (unless (%package-safe?)
      (start-task! cx "package-updates" "package-checked"
                   ;; A server that keeps no packages has no remotes to ask, and no updates.
                   (lambda () (with-handler (lambda (failure) (list)) (%package-updates)))))))

;; "2 (needs it)" from "it needs API 2; this Vyne has 1": the API a package wants.
(define (%package-needed-api why)
  (define words (split-many why " "))
  (define after (member "API" words))
  (if (and after (pair? (cdr after)))
      (string-append (car (split-many (cadr after) ";")) " (not this Vyne's)")
      why))

;; An update's row, as the list shows it: the commits it goes between, and where it stands.
(define (%package-update-row row kind detail)
  (define blocked (equal? kind "blocked"))
  (list (%package-row-name row) "" (if blocked "✕" "▲") "" #f (if blocked "error" "warning")
        (%package-row-name row)
        (if blocked "—" (string-append (%package-short (%package-row-commit row)) " → " (%package-short detail)))
        (if blocked (%package-needed-api detail) (number->string (vyne-api-version)))
        (%package-url-short (%package-row-url row))
        (list (if blocked "blocked" "update") (if blocked "error" "warning"))))

(define-command "package-checked" "packages"
  "Show the packages that have a newer commit, or one that wants another API: what the task that asks the remotes runs."
  "M-x p a c k a g e - c h e c k e d RET"
  (lambda (cx)
    (define found (map (lambda (line) (split-many line " ")) (command-data cx)))
    (define rows (%package-status))
    (define pairs
      (filter (lambda (pair) (car pair))
              (map (lambda (words)
                     (cons (%package-named rows (list-ref words 1)) words))
                   found)))
    (unless (null? pairs)
      (with-handler
       (lambda (failure) #f)
       (begin
         (%package-fill! cx rows (map cdr pairs)
                         (map (lambda (pair)
                                (define words (cdr pair))
                                (%package-update-row (car pair) (car words)
                                                     (string-join (list-tail words 2) " ")))
                              pairs))
         (ui-update! cx %package-buffer
                     (lambda (state) (hash-insert state 'updates (map cdr pairs)))))))))

(%document! "loaded-packages"
            "packages"
            ""
            "Return the names of the packages loaded, those that come with Vyne among them."
            "(loaded-packages)")

(define (loaded-packages)
  (%packages-loaded))
