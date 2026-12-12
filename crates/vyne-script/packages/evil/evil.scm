;; Evil: Vim's way of editing, beside Emacs's. It is a package that comes with Vyne
;; (docs/site/packages.md).
;; All of it is Scheme over the public functions; word motions, bracket pairs and the
;; replaying of keys are Rust's (docs/features/evil.md).
;;
;; A state is a minor mode, so that its keys come before those of the major mode.
;; shortcut: what waits for a key, the registers and the last change are the editor's,
;; not each session's: give each session its own when two use one Vyne at once.

(define-minor-mode 'evil-normal-mode "Normal" "Vim's keys move and operate on the text.")
(define-minor-mode 'evil-insert-mode "Insert" "Keys type, until ESC.")
(define-minor-mode 'evil-visual-mode "Visual" "Motions select, and an operator takes what is selected.")
(define-minor-mode 'evil-operator-mode "Operator" "An operator waits for the motion or text object it is to work on.")
(define-minor-mode 'evil-motion-mode "Motion" "Vim's motions in a buffer that has keys of its own, such as a directory listing.")
(define-minor-mode 'evil-emacs-mode "Emacs" "Emacs's keys until C-z.")
(define-minor-mode 'evil-replace-mode "Replace" "Keys type over the text, until ESC.")

(define %evil-states
  (list "evil-normal-mode" "evil-insert-mode" "evil-visual-mode" "evil-operator-mode"
        "evil-motion-mode" "evil-emacs-mode" "evil-replace-mode"))

;; Where keys command the editor, nothing typed goes into the text, and the cursor
;; is a block.
(for-each (lambda (state)
            (set-setting-for! (list "mode" state) 'self-insert #f)
            (set-setting-for! (list "mode" state) 'cursor-shape 'block))
          (list "evil-normal-mode" "evil-visual-mode" "evil-operator-mode" "evil-motion-mode"))
;; What the status line reads in each state.
(for-each (lambda (said)
            (set-setting-for! (list "mode" (car said)) 'editing-state (car (cdr said))))
          (list (list "evil-normal-mode" "NORMAL") (list "evil-insert-mode" "INSERT")
                (list "evil-visual-mode" "VISUAL") (list "evil-operator-mode" "OPERATOR")
                (list "evil-motion-mode" "MOTION") (list "evil-emacs-mode" "EMACS")
                (list "evil-replace-mode" "REPLACE")))
(set-setting-for! (list "mode" "evil-insert-mode") 'cursor-shape 'bar)
(set-setting-for! (list "mode" "evil-replace-mode") 'self-insert #f)
(set-setting-for! (list "mode" "evil-replace-mode") 'cursor-shape 'underline)

;; The major modes whose own keys matter more than editing. Their motions are j, k
;; and the others that no listing has a use of its own for.
(define %evil-motion-modes
  (list "dired-mode" "help-mode" "server-changes-mode" "compilation-mode" "git-change-mode"
        "bookmark-list-mode" "location-list-mode" "diagnostics-mode"
        "evil-command-window-mode" "vc-status-mode" "vc-diff-mode"))
;; Those whose keys are Vim's already, or whose letters are all their own (the agenda's f
;; and b are its weeks), which are given no state.
(define %evil-stateless-modes (list "explorer-mode" "agenda-mode" "undo-history-mode"))

;; What is kept between keys.
(define %evil-pending #f)       ; the operator waiting: (list name count keys-before)
(define %evil-visual (hash))    ; buffer -> (list anchor linewise cursor), 'block after for a block
(define %evil-register #f)      ; the register named for what comes next
(define %evil-registers (hash)) ; name -> text, or a list of what each cursor took
(define %evil-macros (hash))    ; name -> keys
(define %evil-recording #f)     ; (list name keys-before)
(define %evil-last-macro #f)
(define %evil-then #f)          ; what takes the key being read
(define %evil-dot #f)           ; the keys of the last change
(define %evil-inserting #f)     ; how many keys were typed before the change under way
(define %evil-find #f)          ; the last f, t, F or T: (list kind character)
(define %evil-pattern #f)       ; the last search: (list pattern forward)
(define %evil-goal #f)          ; the column j and k keep to: (list buffer position column)
(define %evil-last-visual (hash)) ; buffer -> whether it last selected lines, or 'block
(define %evil-jumps (list))     ; places left, the latest first: (list buffer-name marker)
(define %evil-forward (list))   ; places gone back from
(define %evil-jump-number 0)
(define %evil-arriving #f)      ; the marker to go to in the buffer being shown
(define %evil-file-marks (hash)) ; capital letter -> buffer name
(define %evil-replaced (list))  ; what replace state typed over: (list position old)
(define %evil-line-before #f)   ; the line a command began on: (list buffer line text lines)
(define %evil-line-kept #f)     ; the line changed last, as it was, for U
(define %evil-changes (hash))   ; buffer -> (list changes-made steps-back)
(define %evil-change-places 50) ; how many places of changes g; goes back through
(define %evil-changed-at #f)    ; where the change under way began
(define %evil-insert-from #f)   ; where typing began: (list buffer position)
(define %evil-insert-times #f)  ; the count typing was given: (list count opens-lines)
(define %evil-inserted "")      ; what was typed last
(define %evil-once #f)          ; typing waits for one command of normal state
(define %evil-filtering #f)     ; the lines ! took: (list first last)
(define %evil-waiting #f)       ; what takes the output of the program Evil runs
(define %evil-ex-history (list)) ; the command lines entered, the latest first
(define %evil-search-history (list)) ; the searches entered, the latest first
(define %evil-window-kind ":")  ; what the command-line window lists
(define %evil-args (list))      ; the argument list: full paths
(define %evil-arg 0)            ; where in it the file opened last is
(define %evil-block-held #f)    ; the text a block gave last, which pastes as a block
(define %evil-nth #f)           ; (list cursor cursors) while a command runs at each
(define %evil-goals (list))     ; %evil-goal of each cursor
(define %evil-on-block #f)      ; whether typing began on the lines of a block

;;; States

(define (%evil-state cx)
  (define on (filter (lambda (mode) (member mode %evil-states)) (minor-modes cx)))
  (if (null? on) #f (car on)))

;; Leaves whatever state the buffer is in for another, or with #f for none. A command
;; is to call this once. After C-o, coming back to normal state is typing again.
(define (%evil-enter cx state)
  (if (and %evil-once (equal? state "evil-normal-mode"))
      (%evil-type-again cx)
      (%evil-switch cx state)))

(define (%evil-type-again cx)
  (set! %evil-once #f)
  (join-undo! cx #t)
  (set! %evil-inserting #f)
  (set! %evil-insert-from #f)
  (set! %evil-insert-times #f)
  (%evil-switch cx "evil-insert-mode"))

(define (%evil-switch cx state)
  (when (or (setting 'evil) (not state))
    ;; What is selected is kept as visual state is left, for gv and '< to find.
    (when (and (equal? (%evil-state cx) "evil-visual-mode")
               (not (equal? state "evil-visual-mode")))
      (define buffer (buffer-id cx (buffer-name cx)))
      (define visual (hash-try-get %evil-visual buffer))
      (when visual
        (define anchor (car visual))
        (define head (list-ref visual 2))
        (set-marker! cx "evil-visual-anchor" anchor)
        (set-marker! cx "evil-visual-head" head)
        (set-marker! cx "evil-mark-<" (min anchor head))
        (set-marker! cx "evil-mark->" (max anchor head))
        (set! %evil-last-visual
              (hash-insert %evil-last-visual buffer
                           (if (%evil-block? visual) 'block (cadr visual))))))
    (for-each (lambda (mode)
                (when (and (member mode %evil-states) (not (equal? mode state)))
                  (set-minor-mode! cx mode #f)))
              (minor-modes cx))
    (when state (set-minor-mode! cx state #t))))

(define (%evil-initial major)
  (cond
    [(member major %evil-stateless-modes) #f]
    [(member major %evil-motion-modes) "evil-motion-mode"]
    [else "evil-normal-mode"]))

;; Gives the buffer the state it should have, as a user comes to it.
(define (%evil-settle cx)
  (define state (%evil-state cx))
  (define wanted (%evil-initial (major-mode cx)))
  (cond
    [(not (and (setting 'evil) wanted)) (when state (%evil-enter cx #f))]
    [(not state) (%evil-enter cx wanted)]
    [(and (member state (list "evil-normal-mode" "evil-motion-mode"))
          (not (equal? state wanted)))
     (%evil-enter cx wanted)]
    [else void]))

(for-each (lambda (hook) (add-hook! hook "evil" %evil-settle))
          (list "session-started-hook" "buffer-switched-hook" "file-opened-hook"
                "wdired-mode-hook" "dired-mode-hook" "explorer-mode-hook" "help-mode-hook"
                "server-changes-mode-hook" "git-change-mode-hook" "bookmark-list-mode-hook"
                "evil-command-window-mode-hook" "diagnostics-mode-hook" "agenda-mode-hook"
                "undo-history-mode-hook"))

;;; Several cursors

;; What a command may leave changed, which each cursor's run is to find as it was.
(define (%evil-held)
  (list %evil-pending %evil-visual %evil-register %evil-registers %evil-then %evil-dot
        %evil-inserting %evil-find %evil-goal %evil-jumps %evil-forward %evil-jump-number
        %evil-line-before %evil-line-kept %evil-changes %evil-changed-at %evil-insert-from
        %evil-insert-times %evil-once %evil-block-held))

(define (%evil-hold! held)
  (define (nth at) (list-ref held at))
  (set! %evil-pending (nth 0))
  (set! %evil-visual (nth 1))
  (set! %evil-register (nth 2))
  (set! %evil-registers (nth 3))
  (set! %evil-then (nth 4))
  (set! %evil-dot (nth 5))
  (set! %evil-inserting (nth 6))
  (set! %evil-find (nth 7))
  (set! %evil-goal (nth 8))
  (set! %evil-jumps (nth 9))
  (set! %evil-forward (nth 10))
  (set! %evil-jump-number (nth 11))
  (set! %evil-line-before (nth 12))
  (set! %evil-line-kept (nth 13))
  (set! %evil-changes (nth 14))
  (set! %evil-changed-at (nth 15))
  (set! %evil-insert-from (nth 16))
  (set! %evil-insert-times (nth 17))
  (set! %evil-once (nth 18))
  (set! %evil-block-held (nth 19)))

(define (%evil-several? cx) (pair? (cdr (selections cx))))

;; Runs the procedure of a command once for each cursor, as if it were the only one,
;; and makes one change of what they all did. The main cursor's comes last, so what is
;; kept for later commands is its, but that each has its own registers and columns.
(define (%evil-each cx procedure)
  (set! %evil-nth #f)
  (if (or (not (%evil-several? cx)) (%evil-block cx))
      (procedure cx)
      (%evil-at-each cx procedure)))

(define (%evil-at-each cx procedure)
  (define held (%evil-held))
  (define goals %evil-goals)
  (define buffer (%evil-buffer cx))
  (define main (primary-selection cx))
  (define ranges (selections cx))
  (define parts (%split-cursors cx))
  (define visual
    (and (equal? (%evil-state cx) "evil-visual-mode") (hash-try-get %evil-visual buffer)))
  ;; What it left of its own: its registers, its column and where it began typing.
  (define (run nth)
    (define range (list-ref ranges nth))
    (%evil-hold! held)
    (set! %evil-nth (list nth (length parts)))
    (when (and visual (not (= nth main)))
      (set! %evil-visual
            (hash-insert %evil-visual buffer (list (car range) (cadr visual) (cadr range)))))
    (define kept (filter (lambda (goal) (and goal (equal? (cadr goal) (cadr range)))) goals))
    (when (pair? kept) (set! %evil-goal (car kept)))
    (procedure (list-ref parts nth))
    (list nth %evil-registers %evil-goal %evil-insert-from))
  (define others
    (map run (filter (lambda (nth) (not (= nth main))) (%evil-numbers 0 (- (length parts) 1)))))
  (define all
    (sort (cons (run main) others) (lambda (one other) (< (car one) (car other)))))
  (set! %evil-nth #f)
  (set! %evil-registers (%evil-pieces (list-ref held 3) (map cadr all)))
  (set! %evil-goals (map (lambda (one) (list-ref one 2)) all))
  ;; What is typed is told by the first cursor, which no other moves.
  (set! %evil-insert-from (list-ref (car all) 3))
  (%join-cursors! cx parts))

;; The registers after each cursor has had its own: one that any changed has a list of
;; what each put there.
(define (%evil-pieces before after)
  (define (changed? key)
    (pair? (filter (lambda (registers)
                     (not (equal? (hash-try-get registers key) (hash-try-get before key))))
                   after)))
  (let loop ([keys (filter changed? (hash-keys->list (car (reverse after))))] [made before])
    (if (null? keys)
        made
        (loop (cdr keys)
              (hash-insert made (car keys)
                           (map (lambda (registers)
                                  (%evil-register-text (hash-try-get registers (car keys))))
                                after))))))

;; What a register holds for the cursor a command runs at: its own piece, if as many
;; cursors took them, and otherwise all of them, a line each.
(define (%evil-register-text held)
  (cond
    [(not (pair? held)) (or held "")]
    [(and %evil-nth (= (cadr %evil-nth) (length held))) (list-ref held (car %evil-nth))]
    [else
     (let loop ([left (cdr held)] [text (car held)])
       (if (null? left)
           text
           (loop (cdr left)
                 (string-append text (if (ends-with? text "\n") "" "\n") (car left)))))]))

;; Defines a command that acts at every cursor.
(define (%evil-command name description example procedure)
  (define-command name "evil" description example
    (lambda (cx) (%evil-each cx procedure))))

;;; Places in the text

(define (%evil-buffer cx) (buffer-id cx (buffer-name cx)))
(define (%evil-point cx) (cadr (list-ref (selections cx) (primary-selection cx))))
(define (%evil-go-to cx position) (select! cx (list (list position position)) 0))
(define (%evil-bol cx position) (line-start cx (line-at cx position)))
(define (%evil-eol cx position) (line-end cx (line-at cx position)))
(define (%evil-char cx position) (buffer-substring cx position (next-grapheme cx position)))
(define (%evil-blank? text) (or (equal? text " ") (equal? text "\t")))

(define (%evil-times count procedure value)
  (if (<= count 0) value (%evil-times (- count 1) procedure (procedure value))))

(define (%evil-repeated count text)
  (if (<= count 0) "" (string-append text (%evil-repeated (- count 1) text))))

;; The last line there is something to be on: not the empty one after a final newline.
(define (%evil-last-line cx)
  (define lines (line-count cx))
  (if (and (> lines 1) (= (line-start cx (- lines 1)) (buffer-size cx)))
      (- lines 2)
      (- lines 1)))

(define (%evil-line-within cx line) (max 0 (min line (%evil-last-line cx))))

(define (%evil-first-nonblank cx line)
  (define end (line-end cx line))
  (let loop ([at (line-start cx line)])
    (if (and (< at end) (%evil-blank? (%evil-char cx at)))
        (loop (next-grapheme cx at))
        at)))

;; In normal state the cursor stays on a character.
(define (%evil-clamp cx position)
  (define end (%evil-eol cx position))
  (if (and (>= position end) (> end (%evil-bol cx position)))
      (previous-grapheme cx end)
      position))

(define (%evil-column cx position)
  (let loop ([at (%evil-bol cx position)] [column 0])
    (if (< at position) (loop (next-grapheme cx at) (+ column 1)) column)))

(define (%evil-at-column cx line column)
  (define end (line-end cx line))
  (let loop ([at (line-start cx line)] [left column])
    (if (and (> left 0) (< at end)) (loop (next-grapheme cx at) (- left 1)) at)))

;;; Counts and the keys of a change

(define (%evil-count cx) (max 1 (or (prefix-argument cx) 1)))

;; How many keys were typed before the command's own keys, its count and its register.
(define (%evil-before cx keys)
  (define line (line-at cx (%evil-point cx)))
  (set! %evil-line-before
        (list (%evil-buffer cx) line
              (buffer-substring cx (line-start cx line) (line-end cx line))
              (line-count cx)))
  (define count (prefix-argument cx))
  (- (key-count cx)
     keys
     (if count (string-length (number->string count)) 0)
     (if %evil-register 2 0)))

;; Keeps the keys typed since then as the change that . makes again.
(define (%evil-keep cx before)
  (when before (%evil-note-change cx))
  (unless (or (not before) (replaying-keys? cx))
    (define keys (keys-since cx before))
    (when keys (set! %evil-dot keys)))
  ;; A change that stays in normal state is the one command C-o waited for.
  (when (and %evil-once (equal? (%evil-state cx) "evil-normal-mode"))
    (%evil-type-again cx)))

(define (%evil-change-marker number)
  (string-append "evil-change-" (number->string (modulo number %evil-change-places))))

;; Keeps where a change was made, for g;, and the line it was on, for U.
(define (%evil-note-change cx)
  (define buffer (%evil-buffer cx))
  (define made (+ 1 (car (or (hash-try-get %evil-changes buffer) (list 0 0)))))
  (set-marker! cx (%evil-change-marker made) (or %evil-changed-at (%evil-point cx)))
  (set! %evil-changed-at #f)
  (set! %evil-changes (hash-insert %evil-changes buffer (list made 0)))
  ;; The line kept is as it was before the first change since another line's.
  (when (and %evil-line-before
             (not (and %evil-line-kept
                       (equal? (take %evil-line-kept 2) (take %evil-line-before 2)))))
    (set! %evil-line-kept %evil-line-before)))

;; Reads the next key, for the procedure.
(define (%evil-read cx then)
  (set! %evil-then then)
  (read-key! cx "evil-take-key"))

;; The character a key types, or #f.
(define (%evil-typed keys)
  (cond
    [(equal? keys "SPC") " "]
    [(equal? keys "RET") "\n"]
    [(equal? keys "TAB") "\t"]
    [(= (string-length keys) 1) keys]
    [else #f]))

;;; Registers

(define (%evil-store cx text yanking)
  (define name %evil-register)
  (set! %evil-register #f)
  (set! %evil-block-held #f)
  (unless (equal? name "_")
    (when (and yanking (not name))
      (set! %evil-registers (hash-insert %evil-registers "0" text)))
    (when (and name (not (member name (list "+" "*" "\""))))
      (define key (string-downcase name))
      (define before (%evil-register-text (hash-try-get %evil-registers key)))
      ;; A capital adds to the register.
      (set! %evil-registers
            (hash-insert %evil-registers key
                         (if (equal? name key) text (string-append before text)))))
    (if yanking (copy! cx (list text)) (kill! cx (list text) "new"))))

(define (%evil-fetch cx)
  (define name %evil-register)
  (set! %evil-register #f)
  (if (and name (not (member name (list "+" "*" "\""))))
      (let ([held (hash-try-get %evil-registers (string-downcase name))])
        (and held (%evil-register-text held)))
      (let ([pieces (kill-ring-ref cx 0)])
        (and pieces (string-join pieces "\n")))))

;;; Moving

(define (%evil-move cx target)
  (define state (%evil-state cx))
  (define visual (hash-try-get %evil-visual (%evil-buffer cx)))
  (cond
    [(and (equal? state "evil-visual-mode") (%evil-block? visual))
     (%evil-select-block cx (car visual) (%evil-clamp cx target))]
    [(and (equal? state "evil-visual-mode") visual)
     (%evil-select cx (car visual) (cadr visual)
                   (if (cadr visual) (%evil-clamp cx target) target))]
    [(and %evil-once (equal? state "evil-normal-mode"))
     (%evil-go-to cx target)
     (%evil-type-again cx)]
    [else (%evil-go-to cx (%evil-clamp cx target))]))

;; Keeps what visual state selects, and shows it.
(define (%evil-select cx anchor linewise head)
  (set! %evil-visual
        (hash-insert %evil-visual (%evil-buffer cx) (list anchor linewise head)))
  (%evil-show cx anchor head linewise))

;; Where the cursor is. Selecting lines draws it at a line's end, so the place it was
;; moved to is the one kept, unless something else has moved it since.
(define (%evil-cursor cx)
  (define actual (%evil-point cx))
  (define visual
    (and (equal? (%evil-state cx) "evil-visual-mode")
         (hash-try-get %evil-visual (%evil-buffer cx))))
  (if (and visual (cadr visual))
      (let ([kept (min (list-ref visual 2) (buffer-size cx))])
        (if (= (line-at cx kept) (line-at cx actual)) kept actual))
      actual))

;;; Blocks

(define (%evil-block? visual) (and visual (= (length visual) 4)))

;; The block selected in this buffer, as %evil-visual keeps it, or #f.
(define (%evil-block cx)
  (define visual (hash-try-get %evil-visual (%evil-buffer cx)))
  (and (equal? (%evil-state cx) "evil-visual-mode") (%evil-block? visual) visual))

;; shortcut: columns count characters, so a tab or a wide one puts a block out of
;; line on the screen.
(define (%evil-width cx line) (%evil-column cx (line-end cx line)))

;; The lines between two places, from the upper down.
(define (%evil-lines-between cx one other)
  (define a (line-at cx one))
  (define b (line-at cx other))
  (%evil-numbers (min a b) (max a b)))

;; A selection on each line of the block that reaches it, the cursor's the main one.
(define (%evil-select-block cx anchor head)
  (set! %evil-visual
        (hash-insert %evil-visual (%evil-buffer cx) (list anchor #f head 'block)))
  (define a (%evil-column cx anchor))
  (define h (%evil-column cx head))
  (define here (line-at cx head))
  (define lines
    (filter (lambda (line) (or (= line here) (> (%evil-width cx line) (min a h))))
            (%evil-lines-between cx anchor head)))
  (select! cx
           (map (lambda (line)
                  (list (%evil-at-column cx line a) (%evil-at-column cx line h)))
                lines)
           (let loop ([left lines] [at 0])
             (if (= (car left) here) at (loop (cdr left) (+ at 1))))))

;; What the block holds: (list from to) on each line that reaches into it.
(define (%evil-block-ranges cx)
  (define anchor (car (%evil-block cx)))
  (define head (%evil-point cx))
  (define a (%evil-column cx anchor))
  (define h (%evil-column cx head))
  (map (lambda (line)
         (list (%evil-at-column cx line (min a h))
               (%evil-at-column cx line (+ (max a h) 1))))
       (filter (lambda (line) (> (%evil-width cx line) (min a h)))
               (%evil-lines-between cx anchor head))))

(define (%evil-block-text cx ranges)
  (string-join (map (lambda (range) (buffer-substring cx (car range) (cadr range))) ranges)
               "\n"))

;; Keeps what a block held, to be pasted as a block.
(define (%evil-store-block cx ranges yanking)
  (define held (%evil-block-text cx ranges))
  (%evil-store cx held yanking)
  (set! %evil-block-held held))

;; Takes the ranges away, and returns where each began once they are gone.
(define (%evil-delete-ranges cx ranges)
  (let loop ([left ranges] [removed 0] [made (list)])
    (cond
      [(null? left) (reverse made)]
      [else
       (define from (car (car left)))
       (define to (cadr (car left)))
       (replace! cx from to "")
       (loop (cdr left) (+ removed (- to from)) (cons (- from removed) made))])))

;; Types on every line of a block at once.
(define (%evil-block-insert cx positions)
  (%evil-insert-each cx (if (null? positions) (list (%evil-point cx)) positions) #f)
  (set! %evil-on-block #t))

(define (%evil-block-apply cx operator)
  (define ranges (%evil-block-ranges cx))
  (define lines
    (%evil-lines-between cx (car (%evil-block cx)) (%evil-point cx)))
  (define start (if (null? ranges) (%evil-point cx) (car (car ranges))))
  (cond
    [(equal? operator "delete")
     (%evil-store-block cx ranges #f)
     (%evil-delete-ranges cx ranges)
     (%evil-changed cx start)
     (%evil-enter cx "evil-normal-mode")]
    [(equal? operator "yank")
     (%evil-store-block cx ranges #t)
     (%evil-go-to cx start)
     (%evil-enter cx "evil-normal-mode")]
    [(equal? operator "change")
     (%evil-store-block cx ranges #f)
     (%evil-block-insert cx (%evil-delete-ranges cx ranges))]
    [(member operator (list "upper" "lower" "toggle" "rot13"))
     (for-each (lambda (range)
                 (replace! cx (car range) (cadr range)
                           (%evil-recased operator
                                          (buffer-substring cx (car range) (cadr range)))))
               ranges)
     (%evil-changed cx start)
     (%evil-enter cx "evil-normal-mode")]
    ;; The others are for whole lines.
    [else
     (%evil-apply cx operator (line-start cx (car lines))
                  (line-start cx (car (reverse lines))) #t #f)]))

(define (%evil-spaces count) (%evil-repeated count " "))

;; Puts pieces, one to a line, at a column of a line and those below it, making the
;; lines and the blanks that are wanting.
(define (%evil-put-block cx pieces line column)
  (define width (apply max (map string-length pieces)))
  (define last (%evil-last-line cx))
  (define (padded piece)
    (string-append piece (%evil-spaces (- width (string-length piece)))))
  ;; Changes is (list position text) of each, the latest first.
  (let loop ([left pieces] [at line] [changes (list)] [extra ""] [first #f])
    (cond
      [(null? left)
       (define end (line-end cx last))
       (define all
         (cond
           [(equal? extra "") changes]
           [(and (pair? changes) (= (car (car changes)) end))
            (cons (list end (string-append (cadr (car changes)) extra)) (cdr changes))]
           [else (cons (list end extra) changes)]))
       (for-each (lambda (change)
                   (replace! cx (car change) (car change) (cadr change)))
                 (reverse all))
       (%evil-changed cx first)]
      [(<= at last)
       (define position (%evil-at-column cx at column))
       (define short (max 0 (- column (%evil-width cx at))))
       (define piece
         (if (< position (line-end cx at)) (padded (car left)) (car left)))
       (loop (cdr left) (+ at 1)
             (cons (list position (string-append (%evil-spaces short) piece)) changes)
             extra
             (or first (+ position short)))]
      [else
       (loop (cdr left) (+ at 1) changes
             (string-append extra "\n" (%evil-spaces column) (car left))
             (or first (+ (line-end cx last) 1 column)))])))

(define-command "evil-visual-block" "evil" "Select a block of columns, or stop selecting."
  "C-v j ESC"
  (lambda (cx)
    (define point (%evil-cursor cx))
    (define visual (hash-try-get %evil-visual (%evil-buffer cx)))
    (cond
      [(not (equal? (%evil-state cx) "evil-visual-mode"))
       (%evil-select-block cx point point)
       (%evil-enter cx "evil-visual-mode")]
      [(%evil-block? visual) (%evil-leave cx)]
      [else (%evil-select-block cx (if visual (car visual) point) point)])))

;; Where to type on each line of the block: before it, or after.
(define (%evil-block-type cx after)
  (cond
    [(%evil-block cx)
     ;; shortcut: a line that ends inside the block takes the text at its end.
     (%evil-block-insert
      cx
      (map (lambda (range) (if after (cadr range) (car range))) (%evil-block-ranges cx)))]
    ;; Or where each of several selections is.
    [(%evil-several? cx)
     (define ranges (%evil-match-ranges cx))
     (%evil-insert-each cx (map (if after cadr car) ranges) #f)]
    [else (message! cx "Select a block with C-v first")]))

(define-command "evil-block-insert" "evil" "Type before the block on each of its lines."
  "C-v j I ESC"
  (lambda (cx) (%evil-block-type cx #f)))
(define-command "evil-block-append" "evil" "Type after the block on each of its lines."
  "C-v j A ESC"
  (lambda (cx) (%evil-block-type cx #t)))

(define-command "evil-exchange-corners" "evil"
  "Move the cursor to the other corner on its line of a block, or to the other end of what is selected."
  "v O ESC"
  (lambda (cx)
    (define visual (%evil-block cx))
    (cond
      [visual
       (define anchor (car visual))
       (define head (%evil-point cx))
       (%evil-select-block
        cx
        (%evil-at-column cx (line-at cx anchor) (%evil-column cx head))
        (%evil-at-column cx (line-at cx head) (%evil-column cx anchor)))]
      [else (run-command! cx "evil-exchange-ends")])))

;; Selects from the anchor to a place, taking whole lines if linewise.
(define (%evil-show cx anchor head linewise)
  (define from (line-at cx anchor))
  (define to (line-at cx head))
  (select! cx
           (list (cond
                   [(not linewise) (list anchor head)]
                   [(>= to from) (list (line-start cx from) (line-end cx to))]
                   [else (list (line-end cx from) (line-start cx to))]))
           0))

;;; Jumps

;; Keeps where the cursor is, and returns it as a place to come back to.
(define (%evil-here cx)
  (set! %evil-jump-number (modulo (+ %evil-jump-number 1) 200))
  (define marker (string-append "evil-jump-" (number->string %evil-jump-number)))
  (set-marker! cx marker (%evil-point cx))
  (list (buffer-name cx) marker))

;; Called as the cursor is about to jump, for C-o to come back.
(define (%evil-leaving cx)
  (set! %evil-jumps (%first-of (cons (%evil-here cx) %evil-jumps) 100))
  (set! %evil-forward (list)))

(define (%evil-arrive-at cx marker)
  (define position (marker-position cx marker))
  ;; A capital mark's buffer may have been closed and its file opened again.
  (define kept
    (and (not position)
         (starts-with? marker "evil-mark-")
         (substring marker 10 (string-length marker))))
  (cond
    [position (%evil-go-to cx (%evil-clamp cx position))]
    [kept (jump-to-bookmark! cx kept "evil-marks")]))

;; Goes to a place, showing its buffer first if that is another.
(define (%evil-go-place cx place)
  (define name (car place))
  (cond
    [(equal? name (buffer-name cx)) (%evil-arrive-at cx (cadr place))]
    [(buffer-id cx name)
     (set! %evil-arriving (cadr place))
     (display-buffer cx name)
     (run-command! cx "evil-arrive")]
    [else (message! cx "That buffer is closed")]))

(define-command "evil-arrive" "evil" "Go to the place a jump into another buffer was for."
  "M-x e v i l - a r r i v e RET"
  (lambda (cx)
    (define marker %evil-arriving)
    (set! %evil-arriving #f)
    (when marker (%evil-arrive-at cx marker))))

(define-command "evil-jump-older" "evil" "Go back to where the cursor jumped from." "G C-o"
  (lambda (cx)
    (cond
      [(null? %evil-jumps) (message! cx "No older place")]
      [else
       (define place (car %evil-jumps))
       (set! %evil-jumps (cdr %evil-jumps))
       (set! %evil-forward (cons (%evil-here cx) %evil-forward))
       (%evil-go-place cx place)])))

(define-command "evil-jump-newer" "evil" "Go on again after C-o went back." "G C-o C-i"
  (lambda (cx)
    (cond
      [(null? %evil-forward) (message! cx "No newer place")]
      [else
       (define place (car %evil-forward))
       (set! %evil-forward (cdr %evil-forward))
       (set! %evil-jumps (cons (%evil-here cx) %evil-jumps))
       (%evil-go-place cx place)])))

;; A motion is given the context, where the cursor is, how often, and the count the
;; user gave or #f. It returns a list of where it goes and its kind, which says what
;; an operator takes: 'exclusive stops short of the end, 'inclusive takes the
;; character there, and 'line takes whole lines. #f is nowhere to go.
(define (%evil-go cx motion)
  (define state (%evil-state cx))
  (define point (%evil-cursor cx))
  (define given (prefix-argument cx))
  (cond
    [(and (equal? state "evil-operator-mode") %evil-pending)
     (define theirs (list-ref %evil-pending 1))
     (define total (* (%evil-count cx) (or theirs 1)))
     (define found (motion cx point total (and (or given theirs) total)))
     (if found
         (%evil-operate cx point (car found) (cadr found))
         (%evil-abandon cx))]
    [else
     (define found (motion cx point (%evil-count cx) given))
     (when found (%evil-move cx (car found)))]))

(define (%evil-motion name description example motion)
  (%evil-command name description example (lambda (cx) (%evil-go cx motion))))

;; A motion that C-o comes back from.
(define (%evil-jump-motion name description example motion)
  (%evil-command name description example
    (lambda (cx)
      (unless (equal? (%evil-state cx) "evil-operator-mode") (%evil-leaving cx))
      (%evil-go cx motion))))

(define (%evil-sideways step limit)
  (lambda (cx point count given)
    (define target
      (%evil-times count
                   (lambda (at) (if (= at (limit cx point)) at (step cx at)))
                   point))
    (list target 'exclusive)))

(%evil-motion "evil-backward-char" "Move left, no further than the start of the line." "h"
              (%evil-sideways previous-grapheme %evil-bol))
(%evil-motion "evil-forward-char" "Move right, no further than the end of the line." "l"
              (%evil-sideways next-grapheme %evil-eol))

(define (%evil-vertical cx point lines)
  (define line (line-at cx point))
  (define within (%evil-line-within cx (+ line lines)))
  ;; From the empty line after the last newline there is nowhere down.
  (define target-line (if (> lines 0) (max line within) within))
  (define buffer (%evil-buffer cx))
  (define column
    (if (and %evil-goal (equal? (car %evil-goal) buffer) (= (cadr %evil-goal) point))
        (list-ref %evil-goal 2)
        (%evil-column cx point)))
  (define target (%evil-at-column cx target-line column))
  (if (= target-line line)
      #f
      (begin
        ;; Where the cursor will be, once kept on a character.
        (set! %evil-goal (list buffer (%evil-clamp cx target) column))
        (list target 'line))))

(%evil-motion "evil-next-line" "Move down, keeping to the column." "j"
              (lambda (cx point count given) (%evil-vertical cx point count)))
(%evil-motion "evil-previous-line" "Move up, keeping to the column." "k"
              (lambda (cx point count given) (%evil-vertical cx point (- 0 count))))

;; Where the cursor goes by rows of a wrapped line, keeping how far along its row it
;; is. Where lines are not wrapped, each is a row.
(define (%evil-row-motion step)
  (lambda (cx point count given)
    (define columns
      (and (buffer-setting cx 'wrap) (window-width cx (current-window cx))))
    (define tab (or (buffer-setting cx 'tab-width) 8))
    (define (rows line) (wrapped-rows cx line columns tab))
    (define (along from to found)
      (if (< from to) (along (next-grapheme cx from) to (+ found 1)) found))
    (cond
      [(not columns) (%evil-vertical cx point (* step count))]
      [else
       (define line (line-at cx point))
       (define here (rows line))
       (define index (- (length (filter (lambda (start) (<= start point)) here)) 1))
       (define offset (along (list-ref here index) point 0))
       (let walk ([left count] [line line] [here here] [index index])
         (define further (+ index step))
         (define other (+ line step))
         (cond
           [(and (> left 0) (>= further 0) (< further (length here)))
            (walk (- left 1) line here further)]
           [(and (> left 0) (>= other 0) (<= other (%evil-last-line cx)))
            (define there (rows other))
            (walk (- left 1) other there (if (> step 0) 0 (- (length there) 1)))]
           [(= left count) #f]
           [else
            (define start (list-ref here index))
            (define end
              (if (< (+ index 1) (length here))
                  (previous-grapheme cx (list-ref here (+ index 1)))
                  (line-end cx line)))
            (list (min end
                       (%evil-times offset (lambda (at) (min end (next-grapheme cx at))) start))
                  'exclusive)]))])))

(%evil-motion "evil-next-row" "Move down a row of a wrapped line." "g j" (%evil-row-motion 1))
(%evil-motion "evil-previous-row" "Move up a row of a wrapped line." "g k" (%evil-row-motion -1))

(define (%evil-word-motion motion big kind)
  (lambda (cx point count given)
    (list (%evil-times count (lambda (at) (word-boundary cx at motion big)) point) kind)))

;; As an operator's motion, w stops at the end of the line's last word, and c takes
;; it as e does.
(define (%evil-word-ahead big)
  (lambda (cx point count given)
    (define pending
      (and (equal? (%evil-state cx) "evil-operator-mode") %evil-pending (car %evil-pending)))
    (define (ahead at) (word-boundary cx at "next" big))
    (define on-word
      (and (< point (buffer-size cx))
           (not (%evil-blank? (%evil-char cx point)))
           (not (equal? (%evil-char cx point) "\n"))))
    (cond
      [(and (equal? pending "change") on-word)
       ;; From the character before, so that the last of a word is its own end.
       (define (end at) (word-boundary cx at "end" big))
       (define first
         (cond
           [(> point 0) (end (previous-grapheme cx point))]
           [(%evil-blank? (%evil-char cx (next-grapheme cx point))) point]
           [else (end point)]))
       (list (%evil-times (- count 1) end first) 'inclusive)]
      [else
       (define target (%evil-times count ahead point))
       (define last (word-boundary cx target "previous-end" big))
       (cond
         [(and pending (< (line-at cx last) (line-at cx target)) (> (%evil-eol cx point) point))
          (list (if (> (next-grapheme cx last) point)
                    (next-grapheme cx last)
                    (%evil-eol cx point))
                'exclusive)]
         [else (list target 'exclusive)])])))

(define (%evil-pending? cx operator)
  (and (equal? (%evil-state cx) "evil-operator-mode")
       %evil-pending
       (equal? (car %evil-pending) operator)))

(%evil-command "evil-forward-word" "Move to the start of the next word." "w"
  (lambda (cx)
    ;; The second w of gww takes the line.
    (if (%evil-pending? cx "format-keep")
        (%evil-operator cx "format-keep" 1)
        (%evil-go cx (%evil-word-ahead #f)))))
(%evil-motion "evil-forward-big-word" "Move to the start of the next word, where only blanks part words." "W"
              (%evil-word-ahead #t))
(%evil-motion "evil-backward-word" "Move back to the start of a word." "b"
              (%evil-word-motion "previous" #f 'exclusive))
(%evil-motion "evil-backward-big-word" "Move back to the start of a word, where only blanks part words." "B"
              (%evil-word-motion "previous" #t 'exclusive))
(%evil-motion "evil-word-end" "Move to the end of a word." "e" (%evil-word-motion "end" #f 'inclusive))
(%evil-motion "evil-big-word-end" "Move to the end of a word, where only blanks part words." "E"
              (%evil-word-motion "end" #t 'inclusive))
(%evil-motion "evil-backward-word-end" "Move back to the end of the word before." "g e"
              (%evil-word-motion "previous-end" #f 'inclusive))
(%evil-motion "evil-backward-big-word-end"
              "Move back to the end of the word before, where only blanks part words." "g E"
              (%evil-word-motion "previous-end" #t 'inclusive))

(%evil-motion "evil-line-start" "Move to the start of the line." "0"
              (lambda (cx point count given) (list (%evil-bol cx point) 'exclusive)))
(%evil-motion "evil-first-nonblank" "Move to the first character of the line that is not blank." "^"
              (lambda (cx point count given)
                (list (%evil-first-nonblank cx (line-at cx point)) 'exclusive)))
(%evil-motion "evil-line-end" "Move to the last character of the line, or of one so many below." "$"
              (lambda (cx point count given)
                (define line (%evil-line-within cx (+ (line-at cx point) (- count 1))))
                (define end (line-end cx line))
                (if (> end (line-start cx line))
                    (list (previous-grapheme cx end) 'inclusive)
                    (list end 'exclusive))))
(%evil-motion "evil-next-line-start" "Move to the first character of the next line that is not blank." "RET"
              (lambda (cx point count given)
                (define line (%evil-line-within cx (+ (line-at cx point) count)))
                (list (%evil-first-nonblank cx line) 'line)))

(define (%evil-to-line cx line)
  (list (%evil-first-nonblank cx (%evil-line-within cx line)) 'line))

(%evil-jump-motion "evil-first-line" "Move to the first line, or to the line of a number." "g g"
              (lambda (cx point count given) (%evil-to-line cx (if given (- given 1) 0))))
(%evil-jump-motion "evil-last-line" "Move to the last line, or to the line of a number." "G"
              (lambda (cx point count given)
                (%evil-to-line cx (if given (- given 1) (%evil-last-line cx)))))

(define (%evil-half-page direction)
  (lambda (cx point count given)
    (define rows (or (window-height cx (current-window cx)) 2))
    (define lines (* direction count (max 1 (quotient rows 2))))
    (%evil-vertical cx point lines)))

(%evil-motion "evil-half-page-down" "Move down half a window of lines." "C-d" (%evil-half-page 1))
(%evil-motion "evil-half-page-up" "Move up half a window of lines." "C-u" (%evil-half-page -1))

(define (%evil-empty-line? cx line) (= (line-start cx line) (line-end cx line)))

;; The line a paragraph ends before, going one way from a line.
(define (%evil-paragraph cx line step)
  (define last (%evil-last-line cx))
  (define (inside? at) (and (>= at 0) (<= at last)))
  (define (skip at empty)
    (if (and (inside? at) (equal? (%evil-empty-line? cx at) empty)) (skip (+ at step) empty) at))
  (skip (skip (+ line step) #t) #f))

(define (%evil-paragraph-motion step)
  (lambda (cx point count given)
    (define line
      (%evil-times count
                   (lambda (at)
                     (if (and (>= at 0) (<= at (%evil-last-line cx)))
                         (%evil-paragraph cx at step)
                         at))
                   (line-at cx point)))
    (list (cond
            [(< line 0) 0]
            [(> line (%evil-last-line cx)) (buffer-size cx)]
            [else (line-start cx line)])
          'exclusive)))

(%evil-jump-motion "evil-backward-paragraph" "Move back to the empty line before a paragraph." "{"
              (%evil-paragraph-motion -1))
(%evil-jump-motion "evil-forward-paragraph" "Move on to the empty line after a paragraph." "}"
              (%evil-paragraph-motion 1))

(define %evil-brackets (list (list "(" ")") (list "[" "]") (list "{" "}")))

(define (%evil-bracket text)
  (define found
    (filter (lambda (pair) (or (equal? text (car pair)) (equal? text (cadr pair))))
            %evil-brackets))
  (if (null? found) #f (car found)))

(%evil-jump-motion "evil-matching-bracket"
              "Move to the bracket that matches the next one on the line, or as many hundredths down the file as a number says." "%"
              (lambda (cx point count given)
                (define end (%evil-eol cx point))
                (let loop ([at point])
                  (cond
                    [given
                     (define lines (+ 1 (%evil-last-line cx)))
                     (%evil-to-line cx (- (quotient (+ (* (min given 100) lines) 99) 100) 1))]
                    [(>= at end) #f]
                    [(%evil-bracket (%evil-char cx at))
                     (define pair (%evil-bracket (%evil-char cx at)))
                     (define found (enclosing-pair cx at (car pair) (cadr pair)))
                     (and found
                          (list (if (equal? (%evil-char cx at) (car pair))
                                    (- (cadr found) 1)
                                    (car found))
                                'inclusive))]
                    [else (loop (next-grapheme cx at))]))))

;; Where f, t, F or T goes: the character so often along the line.
(define (%evil-find-on-line cx point count kind wanted)
  (define forward (or (equal? kind "f") (equal? kind "t")))
  (define end (%evil-eol cx point))
  (define start (%evil-bol cx point))
  (define (step at)
    (cond
      [forward (let ([next (next-grapheme cx at)]) (if (< next end) next #f))]
      [else (if (> at start) (previous-grapheme cx at) #f)]))
  (let loop ([at (step point)] [left count])
    (cond
      [(not at) #f]
      [(and (equal? (%evil-char cx at) wanted) (= left 1))
       (cond
         [(equal? kind "f") (list at 'inclusive)]
         [(equal? kind "t") (list (previous-grapheme cx at) 'inclusive)]
         [(equal? kind "F") (list at 'exclusive)]
         [else (list (next-grapheme cx at) 'exclusive)])]
      [(equal? (%evil-char cx at) wanted) (loop (step at) (- left 1))]
      [else (loop (step at) left)])))

;; Reads the character, then moves there. The count is the one the command had.
(define (%evil-ask-find cx kind)
  (define count (prefix-argument cx))
  (%evil-read cx
              (lambda (cx keys)
                (define wanted (%evil-typed keys))
                (cond
                  [wanted
                   (set! %evil-find (list kind wanted))
                   (%evil-go-counted cx count
                                     (lambda (cx point total given)
                                       (%evil-find-on-line cx point total kind wanted)))]
                  [else (%evil-abandon cx)]))))

;; As %evil-go, for a motion whose count was given before a key it read.
(define (%evil-go-counted cx count motion)
  (%evil-go cx
            (lambda (cx point total given)
              (motion cx point (* total (or count 1)) given))))

(%evil-command "evil-find-char" "Move to a character further along the line." "f x"
  (lambda (cx) (%evil-ask-find cx "f")))
(%evil-command "evil-till-char" "Move to just before a character further along the line." "t x"
  (lambda (cx) (%evil-ask-find cx "t")))
(%evil-command "evil-find-char-backward" "Move back to a character on the line." "F x"
  (lambda (cx) (%evil-ask-find cx "F")))
(%evil-command "evil-till-char-backward" "Move back to just after a character on the line." "T x"
  (lambda (cx) (%evil-ask-find cx "T")))

(define (%evil-reversed kind)
  (cond
    [(equal? kind "f") "F"]
    [(equal? kind "F") "f"]
    [(equal? kind "t") "T"]
    [else "t"]))

(define (%evil-find-again reverse)
  (lambda (cx point count given)
    (and %evil-find
         (let* ([kind (if reverse (%evil-reversed (car %evil-find)) (car %evil-find))]
                [found (%evil-find-on-line cx point count kind (cadr %evil-find))])
           ;; t would stay put on the character it is already just before.
           (if (and found (= (car found) point))
               (%evil-find-on-line cx point (+ count 1) kind (cadr %evil-find))
               found)))))

(%evil-motion "evil-repeat-find" "Find the same character again." ";" (%evil-find-again #f))
(%evil-motion "evil-reverse-find" "Find the same character again, the other way." ","
              (%evil-find-again #t))

;;; Searching

;; Where a pattern is next, one way from a place, going round at the end.
(define (%evil-search-from cx point forward pattern)
  (define buffer (%evil-buffer cx))
  (define found
    (if forward
        (or (and (< point (buffer-size cx))
                 (search-regexp cx buffer pattern (next-grapheme cx point)))
            (search-regexp cx buffer pattern 0))
        (or (search-regexp-backward cx buffer pattern point)
            (search-regexp-backward cx buffer pattern (buffer-size cx)))))
  (if found (car found) #f))

(define (%evil-search-motion reverse)
  (lambda (cx point count given)
    (cond
      [(not %evil-pattern)
       (message! cx "Nothing has been searched for")
       #f]
      [else
       (define forward (if reverse (not (cadr %evil-pattern)) (cadr %evil-pattern)))
       (define pattern (car %evil-pattern))
       (define target
         (%evil-times count
                      (lambda (at) (and at (%evil-search-from cx at forward pattern)))
                      point))
       (cond
         [target (list target 'exclusive)]
         [else
          (message! cx (string-append "Not found: " pattern))
          #f])])))

(%evil-jump-motion "evil-search-next" "Go to the next match of the last search."
              "i a SPC a ESC / a RET n" (%evil-search-motion #f))
(%evil-jump-motion "evil-search-previous" "Go to the match before of the last search."
              "i a SPC a ESC / a RET N"
              (%evil-search-motion #t))

;; A history with a line put first.
(define (%evil-remembering line history)
  (%first-of (cons line (filter (lambda (other) (not (equal? other line))) history)) 50))

(define (%evil-ask-search cx command label forward)
  (define pattern (prompt-answer cx))
  (cond
    [(not pattern)
     (prompt-text! cx label command "")
     (count-prompt-matches! cx forward)]
    [else
     (define wanted
       (cond
         [(not (equal? pattern "")) pattern]
         [%evil-pattern (car %evil-pattern)]
         [else #f]))
     (when wanted
       (set! %evil-pattern (list wanted forward))
       (set! %evil-search-history (%evil-remembering wanted %evil-search-history)))
     (unless (equal? (%evil-state cx) "evil-operator-mode") (%evil-leaving cx))
     (%evil-go cx (%evil-search-motion #f))]))

(define-command "evil-search-forward" "evil" "Search onward for a regular expression." "/ C-g"
  (lambda (cx) (%evil-ask-search cx "evil-search-forward" "/" #t)))
(define-command "evil-search-backward" "evil" "Search back for a regular expression." "? C-g"
  (lambda (cx)
    ;; The second ? of g?? takes the line.
    (if (and (equal? (%evil-state cx) "evil-operator-mode")
             %evil-pending
             (equal? (car %evil-pending) "rot13"))
        (%evil-operator cx "rot13" 1)
        (%evil-ask-search cx "evil-search-backward" "?" #f))))

(define (%evil-digit? text)
  (and (= (string-length text) 1) (member text (list "0" "1" "2" "3" "4" "5" "6" "7" "8" "9")) #t))

;; shortcut: any character beyond ASCII counts as a letter, its punctuation too;
;; give Scheme Rust's test of what a letter is if that shows.
(define (%evil-word-char? text)
  (and (> (string-length text) 0)
       (let ([c (car (string->list text))])
         (or (%evil-digit? (substring text 0 1))
             (char=? c #\_)
             (not (char=? (char-upcase c) (char-downcase c)))
             (> (char->integer c) 127)))))

;; The kind of a character for a text object: blank, of a word, or a mark.
(define (%evil-class text big)
  (cond
    [(or (%evil-blank? text) (equal? text "\n") (equal? text "")) 0]
    [(or big (%evil-word-char? text)) 1]
    [else 2]))

;; The stretch of one class around a position, on its line.
(define (%evil-run cx point big)
  (define start (%evil-bol cx point))
  (define end (%evil-eol cx point))
  (define class (%evil-class (%evil-char cx point) big))
  (define (same? at) (= (%evil-class (%evil-char cx at) big) class))
  (list (let loop ([at point])
          (if (and (> at start) (same? (previous-grapheme cx at)))
              (loop (previous-grapheme cx at))
              at))
        (let loop ([at point])
          (if (and (< at end) (same? at)) (loop (next-grapheme cx at)) at))))

(define (%evil-search-word forward whole)
  (lambda (cx point count given)
    (cond
      [(or (= point (buffer-size cx)) (not (%evil-word-char? (%evil-char cx point))))
       (message! cx "No word at the cursor")
       #f]
      [else
       (define run (%evil-run cx point #f))
       (define word (buffer-substring cx (car run) (cadr run)))
       (define bound (if whole "\\b" ""))
       (set! %evil-pattern (list (string-append bound word bound) forward))
       ((%evil-search-motion #f) cx (if forward point (car run)) count given)])))

(%evil-jump-motion "evil-search-word-forward" "Search onward for the word at the cursor." "i a ESC *"
              (%evil-search-word #t #t))
(%evil-jump-motion "evil-search-word-backward" "Search back for the word at the cursor." "i a ESC #"
              (%evil-search-word #f #t))

;;; Sentences

;; What lies between one sentence and the next.
(define %evil-sentence-end "[.!?][)\\]\"']*[ \t\n]+|\n[ \t]*\n\\s*")

;; Where the next sentence starts after a position, or the end of the text.
(define (%evil-sentence-after cx point)
  (define buffer (%evil-buffer cx))
  (define found (search-regexp cx buffer %evil-sentence-end point))
  (if found (cadr found) (buffer-size cx)))

;; Where the sentence starts that is before a position.
(define (%evil-sentence-before cx point)
  (define buffer (%evil-buffer cx))
  (let loop ([before point])
    (define found (search-regexp-backward cx buffer %evil-sentence-end before))
    (cond
      [(not found) 0]
      [(< (cadr found) point) (cadr found)]
      [else (loop (car found))])))

(%evil-jump-motion "evil-forward-sentence" "Move on to the start of the next sentence." ")"
              (lambda (cx point count given)
                (list (%evil-times count (lambda (at) (%evil-sentence-after cx at)) point)
                      'exclusive)))
(%evil-jump-motion "evil-backward-sentence" "Move back to the start of a sentence." "("
              (lambda (cx point count given)
                (list (%evil-times count (lambda (at) (%evil-sentence-before cx at)) point)
                      'exclusive)))

;;; Operators

(define (%evil-abandon cx)
  (set! %evil-pending #f)
  (set! %evil-register #f)
  (%evil-enter cx "evil-normal-mode"))

;; What an operator takes from a place to where a motion goes.
(define (%evil-operate cx point target kind)
  (define operator (car %evil-pending))
  (define before (list-ref %evil-pending 2))
  (define start (min point target))
  (define end (max point target))
  (set! %evil-pending #f)
  (cond
    [(equal? kind 'line) (%evil-apply cx operator start end #t before)]
    [(equal? kind 'inclusive)
     (%evil-apply cx operator start (next-grapheme cx end) #f before)]
    ;; One that ends where a later line starts ends with the line before.
    [(and (> (line-at cx end) (line-at cx start)) (= end (%evil-bol cx end)))
     (define last (line-end cx (- (line-at cx end) 1)))
     (%evil-apply cx operator start last
                  (<= start (%evil-first-nonblank cx (line-at cx start))) before)]
    [else (%evil-apply cx operator start end #f before)]))

;; Does an operator to a stretch, or with linewise to the lines it touches. Before is
;; how many keys had been typed when the change began, or #f to not keep it.
(define (%evil-comment cx start end)
  (define sides (%comment-sides cx))
  (define first (line-at cx start))
  (cond
    [sides
     (%toggle-comments cx (%lines-between first (line-at cx end)) (car sides) (cadr sides))
     (%evil-go-to cx (line-start cx first))]
    [else (message! cx "This buffer has no comment syntax")]))

(define (%evil-apply cx operator start end linewise before)
  (unless (equal? operator "yank") (set! %evil-changed-at start))
  (cond
    [(equal? operator "delete")
     (%evil-delete cx start end linewise)
     (%evil-keep cx before)
     (%evil-enter cx "evil-normal-mode")]
    [(equal? operator "change") (%evil-change cx start end linewise before)]
    [(equal? operator "yank")
     (%evil-yank cx start end linewise)
     (%evil-enter cx "evil-normal-mode")]
    [(equal? operator "filter")
     (define last (if (and (not linewise) (> end start)) (previous-grapheme cx end) end))
     (%evil-enter cx "evil-normal-mode")
     (%evil-ask-filter cx (line-at cx start) (line-at cx last))]
    [else
     (cond
       [(equal? operator "comment")
        ;; A stretch that ends where it starts a line has nothing of that line.
        (%evil-comment cx start
                       (if (and (not linewise) (> end start)) (previous-grapheme cx end) end))]
       [(equal? operator "indent") (%evil-shift cx start end #t)]
       [(equal? operator "outdent") (%evil-shift cx start end #f)]
       [(equal? operator "reindent") (%evil-reindent cx start end)]
       [(equal? operator "format") (%evil-format cx start end #f)]
       [(equal? operator "format-keep") (%evil-format cx start end #t)]
       [else (%evil-recase cx operator start end linewise)])
     (%evil-keep cx before)
     (%evil-enter cx "evil-normal-mode")]))

(define (%evil-lines-text cx first last)
  (string-append (buffer-substring cx (line-start cx first) (line-end cx last)) "\n"))

(define (%evil-delete cx start end linewise)
  (cond
    [linewise
     (define first (line-at cx start))
     (define last (line-at cx end))
     (define size (buffer-size cx))
     (define from (line-start cx first))
     (define to (if (< (+ last 1) (line-count cx)) (line-start cx (+ last 1)) size))
     ;; The last line, with no newline after it, takes the one before it.
     (define unended (and (= to size) (< (line-start cx (- (line-count cx) 1)) size)))
     ;; Where the line that moves up starts, told before the change.
     (define indented
       (cond
         [(< to size) (- (%evil-first-nonblank cx (+ last 1)) to)]
         [(> first 0) (%evil-first-nonblank cx (- first 1))]
         [else 0]))
     (%evil-store cx (%evil-lines-text cx first last) #f)
     (replace! cx (if (and unended (> from 0)) (- from 1) from) to "")
     (%evil-go-to cx (if (< to size) (+ from indented) indented))]
    [(< start end)
     (define back
       (if (and (>= end (%evil-eol cx end)) (> start (%evil-bol cx start)))
           (previous-grapheme cx start)
           start))
     (%evil-store cx (buffer-substring cx start end) #f)
     (replace! cx start end "")
     (%evil-go-to cx back)]
    [else (set! %evil-register #f)]))

(define (%evil-change cx start end linewise before)
  (cond
    [linewise
     (define first (line-at cx start))
     (define last (line-at cx end))
     ;; One line stays, indented as the first was.
     (define from (%evil-first-nonblank cx first))
     (%evil-store cx (%evil-lines-text cx first last) #f)
     (replace! cx from (line-end cx last) "")
     (%evil-insert cx from before)]
    [else
     (when (< start end)
       (%evil-store cx (buffer-substring cx start end) #f)
       (replace! cx start end ""))
     (%evil-insert cx start before)]))

(define (%evil-yank cx start end linewise)
  (cond
    [linewise
     (define first (line-at cx start))
     (%evil-store cx (%evil-lines-text cx first (line-at cx end)) #t)
     (define point (%evil-point cx))
     (%evil-go-to cx (if (= (line-at cx point) first) (%evil-clamp cx point) start))]
    [else
     (%evil-store cx (buffer-substring cx start end) #t)
     (%evil-go-to cx start)]))

;; The characters of a line that outdenting takes away.
(define (%evil-outdent-end cx line unit)
  (define start (line-start cx line))
  (define text (buffer-substring cx start (line-end cx line)))
  (define (spaces at left)
    (if (and (> left 0) (< at (line-end cx line)) (equal? (%evil-char cx at) " "))
        (spaces (+ at 1) (- left 1))
        at))
  (cond
    [(starts-with? text unit) (+ start (text-size cx unit))]
    [(starts-with? text "\t") (+ start 1)]
    [else (spaces start (string-length unit))]))

(define (%evil-shift cx start end deeper)
  (define unit (buffer-setting cx 'indent-unit))
  (define first (line-at cx start))
  (define last (line-at cx end))
  ;; Where the first line's text will start, told before the changes.
  (define from (line-start cx first))
  (define indented (- (%evil-first-nonblank cx first) from))
  (define cursor
    (cond
      [(%evil-empty-line? cx first) from]
      [deeper (+ from indented (text-size cx unit))]
      [else (+ from (- indented (- (%evil-outdent-end cx first unit) from)))]))
  (let loop ([line first])
    (when (<= line last)
      (cond
        [(%evil-empty-line? cx line) void]
        [deeper (replace! cx (line-start cx line) (line-start cx line) unit)]
        [else (replace! cx (line-start cx line) (%evil-outdent-end cx line unit) "")])
      (loop (+ line 1))))
  (%evil-go-to cx cursor))

;; Gives the lines the indentation the syntax says.
(define (%evil-reindent cx start end)
  (define first (line-at cx start))
  (define found
    (syntax-indentation cx first (line-at cx end) (buffer-setting cx 'indent-unit)))
  (cond
    [(not found) (message! cx "This buffer has no syntax")]
    [else
     (define from (line-start cx first))
     ;; Where the first line's text will start, told before the changes.
     (define cursor
       (if (and (pair? found) (= (car (car found)) from))
           (+ from (text-size cx (list-ref (car found) 2)))
           (%evil-first-nonblank cx first)))
     (for-each (lambda (change)
                 (replace! cx (car change) (cadr change) (list-ref change 2)))
               found)
     (%evil-go-to cx cursor)]))

(define (%evil-words line)
  (filter (lambda (word) (not (equal? word "")))
          (split-many (string-join (split-many line "\t") " ") " ")))

(define (%evil-leading line)
  (let loop ([at 0])
    (if (and (< at (string-length line))
             (%evil-blank? (substring line at (+ at 1))))
        (loop (+ at 1))
        (substring line 0 at))))

;; Words as lines of at most so many characters, each begun with the indentation.
(define (%evil-wrap indentation words width)
  (let loop ([words (cdr words)] [line (string-append indentation (car words))] [made (list)])
    (cond
      [(null? words) (reverse (cons line made))]
      [(<= (+ (string-length line) 1 (string-length (car words))) width)
       (loop (cdr words) (string-append line " " (car words)) made)]
      [else
       (loop (cdr words) (string-append indentation (car words)) (cons line made))])))

;; The lines with each paragraph filled; blank lines part them and stay.
(define (%evil-fill lines width)
  (define (blank? line) (null? (%evil-words line)))
  (let loop ([lines lines] [made (list)])
    (cond
      [(null? lines) made]
      [(blank? (car lines)) (loop (cdr lines) (append made (list (car lines))))]
      [else
       (define indentation (%evil-leading (car lines)))
       (let gather ([left lines] [words (list)])
         (if (and (pair? left) (not (blank? (car left))))
             (gather (cdr left) (append words (%evil-words (car left))))
             (loop left (append made (%evil-wrap indentation words width)))))])))

;; shortcut: comment leaders are not kept, and no language server is asked.
(define (%evil-format cx start end keep)
  (define from (%evil-bol cx start))
  (define to (%evil-eol cx end))
  ;; As Vim with textwidth unset: the window's width, but no more than 79.
  (define width (min 79 (or (window-width cx (current-window cx)) 79)))
  (define filled
    (%evil-fill (split-many (buffer-substring cx from to) "\n") width))
  (define text (string-join filled "\n"))
  (define after (+ from (text-size cx text)))
  (define point (%evil-point cx))
  (replace! cx from to text)
  (cond
    [keep (%evil-go-to cx (min point after))]
    [else
     (define last (car (reverse filled)))
     (%evil-go-to cx (+ (- after (text-size cx last))
                        (text-size cx (%evil-leading last))))]))

(define (%evil-toggled text)
  (list->string
   (map (lambda (c)
          (if (char=? c (char-upcase c)) (char-downcase c) (char-upcase c)))
        (string->list text))))

(define (%evil-rot13-char c)
  (define code (char->integer c))
  (define (turned base) (integer->char (+ base (modulo (+ (- code base) 13) 26))))
  (cond
    [(and (>= code 65) (<= code 90)) (turned 65)]
    [(and (>= code 97) (<= code 122)) (turned 97)]
    [else c]))

(define (%evil-recase cx operator start end linewise)
  (define from (if linewise (%evil-bol cx start) start))
  (define to (if linewise (%evil-eol cx end) end))
  (replace! cx from to (%evil-recased operator (buffer-substring cx from to)))
  (%evil-go-to cx from))

(define (%evil-recased operator text)
  (cond
    [(equal? operator "upper") (string-upcase text)]
    [(equal? operator "lower") (string-downcase text)]
    [(equal? operator "rot13") (list->string (map %evil-rot13-char (string->list text)))]
    [else (%evil-toggled text)]))

;; Takes so many lines from the cursor's, as dd does.
(define (%evil-on-lines cx operator count before)
  (define line (line-at cx (%evil-point cx)))
  (define last (%evil-line-within cx (+ line (- count 1))))
  (%evil-apply cx operator (line-start cx line) (line-start cx last) #t before))

;; The selection of visual state: its ends in order, and whether it takes lines.
(define (%evil-selected cx)
  (define visual (hash-try-get %evil-visual (%evil-buffer cx)))
  (define head (%evil-cursor cx))
  (define anchor (if visual (car visual) head))
  (list (min anchor head)
        (if (and visual (cadr visual))
            (max anchor head)
            (next-grapheme cx (max anchor head)))
        (and visual (cadr visual))))

;; A place on the last line of what is selected. Selecting lines ends on the cursor's
;; place; selecting characters, after the last of them.
(define (%evil-selected-last cx chosen)
  (if (list-ref chosen 2)
      (cadr chosen)
      (max (car chosen) (previous-grapheme cx (cadr chosen)))))

;; An operator's key: it waits for a motion, takes lines if pressed again, and takes
;; the selection at once in visual state. Keys is how many it is bound to.
(define (%evil-operator cx operator keys)
  (define state (%evil-state cx))
  (cond
    [(equal? state "evil-operator-mode")
     (cond
       [(and %evil-pending
             (or (equal? (car %evil-pending) operator)
                 ;; The second c of gcc is c's key.
                 (and (equal? (car %evil-pending) "comment") (equal? operator "change"))))
        (define count (* (%evil-count cx) (or (list-ref %evil-pending 1) 1)))
        (define before (list-ref %evil-pending 2))
        (define pending (car %evil-pending))
        (set! %evil-pending #f)
        (%evil-on-lines cx pending count before)]
       [else (%evil-abandon cx)])]
    [(%evil-block cx) (%evil-block-apply cx operator)]
    [(equal? state "evil-visual-mode")
     (define chosen (%evil-selected cx))
     (%evil-apply cx operator (car chosen) (cadr chosen) (list-ref chosen 2) #f)]
    [else
     (set! %evil-pending (list operator (prefix-argument cx) (%evil-before cx keys)))
     (%evil-enter cx "evil-operator-mode")]))

(define (%evil-operator-command name operator keys example description)
  (%evil-command name description example
    (lambda (cx) (%evil-operator cx operator keys))))

(%evil-operator-command "evil-delete" "delete" 1 "d d"
                        "Delete what the motion after it covers, or the line if pressed again.")
(%evil-operator-command "evil-change" "change" 1 "c w ESC"
                        "Delete what the motion after it covers and type in its place.")
(%evil-operator-command "evil-yank" "yank" 1 "y y" "Copy what the motion after it covers.")
(%evil-operator-command "evil-indent" "indent" 1 "> >"
                        "Indent the lines the motion after it covers by one step.")
(%evil-operator-command "evil-outdent" "outdent" 1 "< <"
                        "Take a step of indentation from the lines the motion after it covers.")
(%evil-operator-command "evil-comment" "comment" 2 "g c c"
                        "Make the lines the motion after it covers comments, or take their comments off.")
(%evil-operator-command "evil-lowercase" "lower" 2 "g u w"
                        "Make what the motion after it covers small letters.")
(%evil-operator-command "evil-uppercase" "upper" 2 "g U w"
                        "Make what the motion after it covers capitals.")
(%evil-operator-command "evil-switch-case" "toggle" 2 "g ~ w"
                        "Change the case of what the motion after it covers.")
(%evil-operator-command "evil-rot13" "rot13" 2 "g ? w"
                        "Turn each letter the motion after it covers thirteen places on (ROT13).")
(%evil-operator-command "evil-reindent" "reindent" 1 "= ="
                        "Indent the lines the motion after it covers as the syntax says.")
(%evil-operator-command "evil-format" "format" 2 "g q q"
                        "Fill the paragraphs the motion after it covers to the window's width.")
(%evil-operator-command "evil-format-keep" "format-keep" 2 "g w w"
                        "Fill as g q does, leaving the cursor where it was.")

(%evil-operator-command "evil-filter" "filter" 1 "! ! C-g"
                        "Ask for a command and put what it prints in place of the lines the motion after it covers.")

(%evil-command "evil-format-again" "Fill the line, as the second q of g q q." "g q q"
  (lambda (cx)
    (if (%evil-pending? cx "format")
        (%evil-operator cx "format" 1)
        (%evil-abandon cx))))

;;; Text objects

;; Each returns a list of a start, an end and whether it takes lines, or #f.

(define (%evil-word-object cx point big outer)
  (define run (%evil-run cx point big))
  (define start (car run))
  (define end (cadr run))
  (define line-end* (%evil-eol cx point))
  (define (blank-at? at) (%evil-blank? (%evil-char cx at)))
  (cond
    [(not outer) (list start end #f)]
    ;; Blanks take the word after them.
    [(and (< point line-end*) (blank-at? point))
     (list start (if (< end line-end*) (cadr (%evil-run cx end big)) end) #f)]
    [(and (< end line-end*) (blank-at? end)) (list start (cadr (%evil-run cx end big)) #f)]
    [(and (> start (%evil-bol cx point)) (blank-at? (previous-grapheme cx start)))
     (list (car (%evil-run cx (previous-grapheme cx start) big)) end #f)]
    [else (list start end #f)]))

(define (%evil-quote-object cx point mark outer)
  (define end (%evil-eol cx point))
  (define places
    (let loop ([at (%evil-bol cx point)] [found '()] [escaped #f])
      (cond
        [(>= at end) (reverse found)]
        [else
         (define here (%evil-char cx at))
         (loop (next-grapheme cx at)
               (if (and (equal? here mark) (not escaped)) (cons at found) found)
               (and (equal? here "\\") (not escaped)))])))
  ;; The first pair that does not end before the cursor.
  (let loop ([left places])
    (cond
      [(or (null? left) (null? (cdr left))) #f]
      [(< (cadr left) point) (loop (cdr (cdr left)))]
      [outer (list (car left) (next-grapheme cx (cadr left)) #f)]
      [else (list (next-grapheme cx (car left)) (cadr left) #f)])))

(define (%evil-bracket-object cx point open close outer)
  (define found (enclosing-pair cx point open close))
  (cond
    [(not found) #f]
    [outer (list (car found) (cadr found) #f)]
    [else
     (define start (+ (car found) 1))
     (define end (- (cadr found) 1))
     (define first (line-at cx start))
     (define last (line-at cx end))
     ;; Brackets that end their line and begin their last hold lines.
     (if (and (> last (+ first 1))
              (= start (line-end cx first))
              (= end (%evil-first-nonblank cx last)))
         (list (line-start cx (+ first 1)) (line-start cx (- last 1)) #t)
         (list start end #f))]))

(define (%evil-paragraph-object cx point outer)
  (define line (line-at cx point))
  (define empty (%evil-empty-line? cx line))
  (define last (%evil-last-line cx))
  (define (edge at step same)
    (define next (+ at step))
    (if (and (>= next 0) (<= next last) (equal? (%evil-empty-line? cx next) same))
        (edge next step same)
        at))
  (define first (edge line -1 empty))
  (define ends (edge line 1 empty))
  (define with-after (if (and outer (< ends last)) (edge ends 1 (not empty)) ends))
  (list (line-start cx first) (line-start cx with-after) #t))

(define (%evil-syntax-object cx point name outer)
  (define found (syntax-object cx name (not outer) point point))
  (if found (list (car found) (cadr found) #f) #f))

;; an takes the part of the syntax around what is selected, in the one around that.
(define (%evil-node-object cx outer)
  (define chosen
    (if (equal? (%evil-state cx) "evil-visual-mode")
        (%evil-selected cx)
        (list (%evil-point cx) (%evil-point cx) #f)))
  (define found (and outer (syntax-enclosing cx (car chosen) (cadr chosen))))
  (if found (list (car found) (cadr found) #f) #f))

(define (%evil-sentence-object cx point outer)
  (define start (%evil-sentence-before cx (next-grapheme cx point)))
  (define next (%evil-sentence-after cx point))
  (define end
    (if outer
        next
        (let loop ([at next])
          (if (and (> at start)
                   (member (%evil-char cx (previous-grapheme cx at)) (list " " "\t" "\n")))
              (loop (previous-grapheme cx at))
              at))))
  (list start end #f))

(define (%evil-object cx point key outer)
  (define (brackets open close) (%evil-bracket-object cx point open close outer))
  (cond
    [(equal? key "w") (%evil-word-object cx point #f outer)]
    [(equal? key "W") (%evil-word-object cx point #t outer)]
    [(member key (list "\"" "'" "`")) (%evil-quote-object cx point key outer)]
    [(member key (list "(" ")" "b")) (brackets "(" ")")]
    [(member key (list "[" "]")) (brackets "[" "]")]
    [(member key (list "{" "}" "B")) (brackets "{" "}")]
    [(member key (list "<" ">")) (brackets "<" ">")]
    [(equal? key "t")
     (define found (enclosing-tag cx point (not outer)))
     (and found (list (car found) (cadr found) #f))]
    [(equal? key "p") (%evil-paragraph-object cx point outer)]
    [(equal? key "s") (%evil-sentence-object cx point outer)]
    [(equal? key "n") (%evil-node-object cx outer)]
    [(equal? key "f") (%evil-syntax-object cx point "function" outer)]
    [(equal? key "c") (%evil-syntax-object cx point "class" outer)]
    [else #f]))

(define (%evil-take-object cx outer)
  (%evil-read
   cx
   (lambda (cx keys)
     (define found (%evil-object cx (%evil-point cx) (or (%evil-typed keys) "") outer))
     (define state (%evil-state cx))
     (cond
       [(and (equal? state "evil-operator-mode") %evil-pending)
        (cond
          [found
           (define operator (car %evil-pending))
           (define before (list-ref %evil-pending 2))
           (set! %evil-pending #f)
           (%evil-apply cx operator (car found) (cadr found) (list-ref found 2) before)]
          [else (%evil-abandon cx)])]
       [(and found (equal? state "evil-visual-mode"))
        (define start (car found))
        (define last (if (list-ref found 2) (cadr found) (previous-grapheme cx (cadr found))))
        (%evil-select cx start (list-ref found 2) (max start last))]
       [else void]))))

(%evil-command "evil-inner-object"
  "Take what is within the word, quotes, brackets, paragraph, function or class named next." "d i w"
  (lambda (cx) (%evil-take-object cx #f)))
(%evil-command "evil-outer-object"
  "Take the whole of the word, quotes, brackets, paragraph, function or class named next." "d a w"
  (lambda (cx) (%evil-take-object cx #t)))

;;; Insert state

;; Goes into insert state at a place, as part of a change that began so many keys ago.
(define (%evil-insert cx position before)
  (%evil-insert-each cx (list position) before))

(define (%evil-insert-each cx positions before)
  (define position (car positions))
  (select! cx (map (lambda (at) (list at at)) positions) 0)
  (when (setting 'evil)
    ;; The change and what is typed are undone as one.
    (join-undo! cx #t)
    (set! %evil-inserting (and (not (replaying-keys? cx)) before)))
  (set! %evil-once #f)
  (set! %evil-on-block #f)
  (set! %evil-insert-from (list (%evil-buffer cx) position))
  (set! %evil-insert-times #f)
  (%evil-enter cx "evil-insert-mode"))

(define (%evil-insert-command name description example place)
  (%evil-command name description example
    (lambda (cx)
      (define before (%evil-before cx 1))
      (%evil-insert cx (place cx (%evil-point cx)) before)
      (set! %evil-insert-times (list (%evil-count cx) #f)))))

(%evil-insert-command "evil-insert" "Type before the cursor." "i ESC" (lambda (cx point) point))
(%evil-insert-command "evil-append" "Type after the cursor." "a ESC"
                      (lambda (cx point)
                        (if (< point (%evil-eol cx point)) (next-grapheme cx point) point)))
(%evil-insert-command "evil-insert-line" "Type before the line's first character that is not blank."
                      "I ESC"
                      (lambda (cx point) (%evil-first-nonblank cx (line-at cx point))))
(%evil-insert-command "evil-append-line" "Type at the end of the line." "A ESC"
                      (lambda (cx point) (%evil-eol cx point)))

(define (%evil-indentation cx line)
  (buffer-substring cx (line-start cx line) (%evil-first-nonblank cx line)))

(%evil-command "evil-open-below" "Start a line below this one and type on it." "o ESC"
  (lambda (cx)
    (define before (%evil-before cx 1))
    (define line (line-at cx (%evil-point cx)))
    (define end (line-end cx line))
    (define indentation (%evil-indentation cx line))
    (define at (+ end 1 (text-size cx indentation)))
    (replace! cx end end (string-append "\n" indentation))
    (%evil-insert cx at before)
    (set! %evil-insert-times (list (%evil-count cx) #t))))

(%evil-command "evil-open-above" "Start a line above this one and type on it." "O ESC"
  (lambda (cx)
    (define before (%evil-before cx 1))
    (define line (line-at cx (%evil-point cx)))
    (define start (line-start cx line))
    (define indentation (%evil-indentation cx line))
    (define at (+ start (text-size cx indentation)))
    (replace! cx start start (string-append indentation "\n"))
    (%evil-insert cx at before)
    (set! %evil-insert-times (list (%evil-count cx) #t))))

(define (%evil-ahead cx point count)
  (define end (%evil-eol cx point))
  (%evil-times count (lambda (at) (if (< at end) (next-grapheme cx at) at)) point))

(%evil-command "evil-substitute" "Delete the character at the cursor and type in its place."
  "s ESC"
  (lambda (cx)
    (define point (%evil-point cx))
    (if (equal? (%evil-state cx) "evil-visual-mode")
        (%evil-operator cx "change" 1)
        (%evil-change cx point (%evil-ahead cx point (%evil-count cx)) #f (%evil-before cx 1)))))

(%evil-command "evil-substitute-line" "Delete the line's text and type in its place." "S ESC"
  (lambda (cx) (%evil-on-lines cx "change" (%evil-count cx) (%evil-before cx 1))))

(define (%evil-to-end cx operator)
  (define point (%evil-point cx))
  (define line (%evil-line-within cx (+ (line-at cx point) (- (%evil-count cx) 1))))
  (%evil-apply cx operator point (line-end cx line) #f (%evil-before cx 1)))

(%evil-command "evil-delete-to-end" "Delete to the end of the line." "D"
  (lambda (cx) (%evil-to-end cx "delete")))
(%evil-command "evil-change-to-end" "Delete to the end of the line and type there." "C ESC"
  (lambda (cx) (%evil-to-end cx "change")))
(%evil-command "evil-yank-line" "Copy the line." "M-x e v i l - y a n k - l i n e RET"
  (lambda (cx) (%evil-on-lines cx "yank" (%evil-count cx) #f)))
(%evil-command "evil-yank-to-end" "Copy to the end of the line." "Y"
  (lambda (cx) (%evil-to-end cx "yank")))

(%evil-command "evil-delete-char" "Delete the character at the cursor." "x"
  (lambda (cx)
    (define point (%evil-point cx))
    (cond
      [(equal? (%evil-state cx) "evil-visual-mode") (%evil-operator cx "delete" 1)]
      [else
       (define before (%evil-before cx 1))
       (%evil-delete cx point (%evil-ahead cx point (%evil-count cx)) #f)
       (%evil-keep cx before)])))

(%evil-command "evil-delete-char-backward" "Delete the character before the cursor." "X"
  (lambda (cx)
    (define point (%evil-point cx))
    (define start (%evil-bol cx point))
    (define from
      (%evil-times (%evil-count cx)
                   (lambda (at) (if (> at start) (previous-grapheme cx at) at))
                   point))
    (when (< from point)
      (define before (%evil-before cx 1))
      (%evil-store cx (buffer-substring cx from point) #f)
      (replace! cx from point "")
      (%evil-go-to cx from)
      (%evil-keep cx before))))

(%evil-command "evil-replace-char" "Put the character typed next in place of the one at the cursor."
  "r x"
  (lambda (cx)
    (define count (%evil-count cx))
    (define before (%evil-before cx 1))
    (%evil-read
     cx
     (lambda (cx keys)
       (define typed (%evil-typed keys))
       (define point (%evil-point cx))
       (define end (%evil-ahead cx point count))
       (define there
         (let loop ([at point] [found 0])
           (if (< at end) (loop (next-grapheme cx at) (+ found 1)) found)))
       (when (and typed (= there count))
         (define text (%evil-repeated count typed))
         (define at (+ point (- (text-size cx text) (text-size cx typed))))
         (replace! cx point end text)
         (%evil-go-to cx at)
         (%evil-keep cx before))))))

(%evil-command "evil-invert-char" "Change the case of the character at the cursor and move on." "~"
  (lambda (cx)
    (define point (%evil-point cx))
    (cond
      [(equal? (%evil-state cx) "evil-visual-mode") (%evil-operator cx "toggle" 2)]
      [else
       (define end (%evil-ahead cx point (%evil-count cx)))
       (when (< point end)
         (define before (%evil-before cx 1))
         (define old (buffer-substring cx point end))
         (define text (%evil-toggled old))
         (define after (+ point (text-size cx text)))
         ;; On the character after, or on the last changed if the line ends there.
         (define cursor
           (if (< end (%evil-eol cx point))
               after
               (- after (text-size cx (substring text (- (string-length text) 1)
                                                 (string-length text))))))
         (replace! cx point end text)
         (%evil-go-to cx cursor)
         (%evil-keep cx before))])))

(define (%evil-join-lines cx line last spaced before)
  (when (< line last)
    (define first-end (line-end cx line))
    ;; From the bottom up, so that the places above stay as they were.
    (let loop ([at (- last 1)])
      (when (>= at line)
        (define end (line-end cx at))
        (define next
          (if spaced (%evil-first-nonblank cx (+ at 1)) (line-start cx (+ at 1))))
        (define bare
          (or (not spaced)
              (= next (line-end cx (+ at 1)))
              (equal? (%evil-char cx next) ")")
              (%evil-empty-line? cx at)
              (%evil-blank? (%evil-char cx (previous-grapheme cx end)))))
        (replace! cx end next (if bare "" " "))
        (loop (- at 1))))
    (%evil-go-to cx first-end)
    (%evil-keep cx before)))

(define (%evil-join cx spaced)
  (cond
    [(equal? (%evil-state cx) "evil-visual-mode")
     (define chosen (%evil-selected cx))
     (define line (line-at cx (car chosen)))
     (define last (%evil-line-within cx (max (+ line 1) (line-at cx (cadr chosen)))))
     (%evil-join-lines cx line last spaced #f)
     (%evil-enter cx "evil-normal-mode")]
    [else
     (define line (line-at cx (%evil-point cx)))
     (define last (%evil-line-within cx (+ line (max 1 (- (%evil-count cx) 1)))))
     (%evil-join-lines cx line last spaced (%evil-before cx (if spaced 1 2)))]))

(%evil-command "evil-join" "Join the line below onto this one, with one space between." "J"
  (lambda (cx) (%evil-join cx #t)))
(%evil-command "evil-join-bare" "Join the line below onto this one as it is." "g J"
  (lambda (cx) (%evil-join cx #f)))

;;; Pasting

(define (%evil-paste cx after past)
  (define state (%evil-state cx))
  (define count (%evil-count cx))
  (define before (%evil-before cx (if past 2 1)))
  (define held (%evil-fetch cx))
  (cond
    [(not held) (message! cx "Nothing to paste")]
    [(%evil-block cx)
     ;; Over each line of the block goes its line of what was held, or all of it
     ;; if that is one line.
     (define ranges (%evil-block-ranges cx))
     (define pieces (split-many held "\n"))
     (%evil-store-block cx ranges #f)
     (let loop ([left ranges] [lines pieces])
       (when (pair? left)
         (replace! cx (car (car left)) (cadr (car left))
                   (%evil-repeated count
                                   (cond
                                     [(null? (cdr pieces)) held]
                                     [(pair? lines) (car lines)]
                                     [else ""])))
         (loop (cdr left) (if (pair? lines) (cdr lines) lines))))
     (when (pair? ranges) (%evil-changed cx (car (car ranges))))
     (%evil-enter cx "evil-normal-mode")]
    [(and %evil-block-held (equal? held %evil-block-held)
          (not (equal? state "evil-visual-mode")))
     (define point (%evil-point cx))
     (define step (if (and after (< point (%evil-eol cx point))) 1 0))
     (%evil-put-block cx
                      (map (lambda (piece) (%evil-repeated count piece))
                           (split-many held "\n"))
                      (line-at cx point)
                      (+ (%evil-column cx point) step))]
    [else
     (define text (%evil-repeated count held))
     (define linewise (ends-with? held "\n"))
     (define point (%evil-point cx))
     (define (last-size inserted)
       (text-size cx (substring inserted (- (string-length inserted) 1) (string-length inserted))))
     (define (blanks inserted)
       (let loop ([left (string->list inserted)] [found 0])
         (if (and (pair? left) (or (char=? (car left) #\space) (char=? (car left) #\tab)))
             (loop (cdr left) (+ found 1))
             found)))
     (define (put from to inserted cursor)
       (replace! cx from to inserted)
       (%evil-go-to cx cursor))
     (cond
       [(equal? state "evil-visual-mode")
        (define chosen (%evil-selected cx))
        (define lines (list-ref chosen 2))
        (define from (if lines (%evil-bol cx (car chosen)) (car chosen)))
        (define to (if lines (%evil-eol cx (cadr chosen)) (cadr chosen)))
        (define inserted
          (if (and lines linewise) (substring text 0 (- (string-length text) 1)) text))
        (%evil-store cx (buffer-substring cx from to) #f)
        (put from to inserted from)
        (%evil-enter cx "evil-normal-mode")]
       [(not linewise)
        (define at
          (if (and after (< point (%evil-eol cx point))) (next-grapheme cx point) point))
        (define end (+ at (text-size cx text)))
        (put at at text (if past end (- end (last-size text))))
        (%evil-keep cx before)]
       [else
        (define line (+ (line-at cx point) (if after 1 0)))
        (cond
          [(< line (line-count cx))
           (define at (line-start cx line))
           (put at at text (if past (+ at (text-size cx text)) (+ at (blanks text))))]
          [else
           (define size (buffer-size cx))
           (define inserted
             (string-append "\n" (substring text 0 (- (string-length text) 1))))
           (put size size inserted (+ size 1 (blanks text)))])
        (%evil-keep cx before)])]))

(%evil-command "evil-paste-after" "Put in what was last deleted or copied, after the cursor."
  "y y p"
  (lambda (cx) (%evil-paste cx #t #f)))
(%evil-command "evil-paste-before" "Put in what was last deleted or copied, before the cursor."
  "y y P"
  (lambda (cx) (%evil-paste cx #f #f)))
(%evil-command "evil-paste-after-past"
  "Put in what was last deleted or copied after the cursor, which goes after it." "y y g p"
  (lambda (cx) (%evil-paste cx #t #t)))
(%evil-command "evil-paste-before-past"
  "Put in what was last deleted or copied before the cursor, which goes after it." "y y g P"
  (lambda (cx) (%evil-paste cx #f #t)))
(command-reads-clipboard! "evil-paste-after-past")
(command-reads-clipboard! "evil-paste-before-past")
(command-reads-clipboard! "evil-paste-after")
(command-reads-clipboard! "evil-paste-before")

;;; Repeating, registers and macros

(define-command "evil-repeat" "evil" "Make the last change again, as often as a number given first says."
  "x ."
  (lambda (cx)
    (define count (prefix-argument cx))
    (cond
      [(not %evil-dot) (message! cx "No change to repeat")]
      [(not count) (feed-keys! cx %evil-dot)]
      [else
       ;; The new count takes the place of the one the change was given.
       (define keys
         (let loop ([left (split-many %evil-dot " ")])
           (if (and (pair? left) (%evil-digit? (car left))) (loop (cdr left)) left)))
       (define digits
         (map (lambda (c) (list->string (list c))) (string->list (number->string count))))
       (feed-keys! cx (string-join (append digits keys) " "))])))

(define (%evil-register-name keys)
  (define name (%evil-typed keys))
  (and name (not (member name (list " " "\n" "\t"))) name))

(define-command "evil-use-register" "evil"
  "Name the register the next deletion, copy or paste is to use." "\" a"
  (lambda (cx)
    (%evil-read cx (lambda (cx keys) (set! %evil-register (%evil-register-name keys))))))

(define-command "evil-record-macro" "evil"
  "Record the keys typed into the register named next, or stop recording." "q a q"
  (lambda (cx)
    (cond
      [%evil-recording
       (define keys (keys-since cx (cadr %evil-recording)))
       (define name (car %evil-recording))
       (set! %evil-recording #f)
       (cond
         [keys
          ;; The q that stops it is not part of it.
          (define typed (split-many keys " "))
          (define kept (take typed (max 0 (- (length typed) 1))))
          (set! %evil-macros (hash-insert %evil-macros name (string-join kept " ")))
          (set! %evil-last-macro name)
          (message! cx (string-append "Recorded @" name))]
         [else (message! cx "Too many keys were typed to record them")])]
      [else
       (%evil-read cx
                   (lambda (cx keys)
                     (cond
                       [(member keys (list ":" "/" "?")) (%evil-command-window cx keys)]
                       [else
                        (define name (%evil-register-name keys))
                        (when name
                          (set! %evil-recording (list name (key-count cx)))
                          (message! cx (string-append "Recording @" name)))])))])))

(define-command "evil-play-macro" "evil"
  "Type again the keys recorded in the register named next; @ plays the last one again." "@ C-g"
  (lambda (cx)
    (define count (%evil-count cx))
    ;; In visual state the macro is typed on each line selected.
    (define lines
      (and (equal? (%evil-state cx) "evil-visual-mode")
           (let ([chosen (%evil-selected cx)])
             (%evil-numbers (line-at cx (car chosen))
                            (line-at cx (%evil-selected-last cx chosen))))))
    (%evil-read
     cx
     (lambda (cx keys)
       (define asked (%evil-register-name keys))
       (define name (if (equal? asked "@") %evil-last-macro asked))
       (define macro (and name (hash-try-get %evil-macros name)))
       (when lines (%evil-leave cx))
       (cond
         [(equal? asked ":") (run-command! cx "evil-ex-again")]
         [(and macro lines)
          (set! %evil-last-macro name)
          (unless (equal? macro "") (%evil-feed-normal cx lines macro))]
         [macro
          (set! %evil-last-macro name)
          (unless (equal? macro "")
            (feed-keys! cx (trim (%evil-repeated (min count 1000) (string-append macro " ")))))]
         [else (message! cx "Nothing is recorded there")])))))

(define-command "evil-replay-macro" "evil" "Play again the macro played or recorded last."
  "q a x q Q"
  (lambda (cx)
    (define macro (and %evil-last-macro (hash-try-get %evil-macros %evil-last-macro)))
    (cond
      [(and macro (not (equal? macro "")))
       (feed-keys! cx (trim (%evil-repeated (min (%evil-count cx) 1000)
                                            (string-append macro " "))))]
      [else (message! cx "No macro has been recorded")])))

(%evil-command "evil-take-key"
  "Take the key a command of Evil's asked for." "M-x e v i l - t a k e - k e y RET"
  (lambda (cx)
    (define data (command-data cx))
    (define then %evil-then)
    (when (and then (pair? data))
      (set! %evil-then #f)
      (then cx (car data)))))

;;; Visual state and the rest

(define (%evil-visual-key cx linewise)
  (define buffer (%evil-buffer cx))
  (define point (%evil-cursor cx))
  (define visual (hash-try-get %evil-visual buffer))
  (cond
    [(not (equal? (%evil-state cx) "evil-visual-mode"))
     (%evil-select cx point linewise point)
     (%evil-enter cx "evil-visual-mode")]
    ;; The same key again leaves; the other changes what is taken.
    [(and visual (not (%evil-block? visual)) (equal? (cadr visual) linewise))
     (%evil-leave cx)]
    [else (%evil-select cx (if visual (car visual) point) linewise point)]))

(%evil-command "evil-visual" "Select character by character, or stop selecting." "v ESC"
  (lambda (cx) (%evil-visual-key cx #f)))
(%evil-command "evil-visual-line" "Select whole lines, or stop selecting." "V ESC"
  (lambda (cx) (%evil-visual-key cx #t)))

(%evil-command "evil-exchange-ends" "Move the cursor to the other end of what is selected."
  "v o ESC"
  (lambda (cx)
    (define buffer (%evil-buffer cx))
    (define visual (hash-try-get %evil-visual buffer))
    (cond
      [(%evil-block? visual) (%evil-select-block cx (%evil-point cx) (car visual))]
      [visual (%evil-select cx (%evil-cursor cx) (cadr visual) (car visual))])))

(define (%evil-leave cx)
  (%evil-go-to cx (%evil-clamp cx (%evil-cursor cx)))
  (%evil-enter cx "evil-normal-mode"))

(define-command "evil-escape" "evil"
  "Give up an operator or a selection, and with nothing to give up leave only the main one of several cursors."
  "ESC"
  (lambda (cx)
    (define state (%evil-state cx))
    (set! %evil-then #f)
    (cond
      [(equal? state "evil-operator-mode") (%evil-abandon cx)]
      [(equal? state "evil-visual-mode") (%evil-each cx %evil-leave)]
      [else
       (set! %evil-register #f)
       (when (%evil-several? cx) (%evil-go-to cx (%evil-point cx)))])))

;; What has been typed since typing began, up to the cursor.
(define (%evil-typed-since cx point)
  (if (and %evil-insert-from
           (equal? (car %evil-insert-from) (%evil-buffer cx))
           (<= (cadr %evil-insert-from) point))
      (buffer-substring cx (cadr %evil-insert-from) point)
      ""))

;; What a count before i, a or o has still to type.
(define (%evil-copies cx typed)
  (cond
    [(not (and %evil-insert-times %evil-insert-from)) ""]
    [else
     (define one
       (if (cadr %evil-insert-times)
           (string-append
            "\n" (%evil-indentation cx (line-at cx (cadr %evil-insert-from))) typed)
           typed))
     (%evil-repeated (- (min (car %evil-insert-times) 1000) 1) one)]))

(define-command "evil-leave-insert" "evil" "Leave insert state for normal state." "i ESC"
  (lambda (cx)
    ;; Every cursor has typed the same, and the first one's place is sure. One cursor is
    ;; left after typing on the lines of a block.
    (define typed (%evil-typed-since cx (cadr (car (selections cx)))))
    (define more (%evil-copies cx typed))
    (define (leave cx) (%evil-leave-typing cx typed more))
    (if %evil-on-block (leave cx) (%evil-each cx leave))))

(define (%evil-leave-typing cx typed more)
  (define point (%evil-point cx))
  (define end (+ point (text-size cx more)))
  (unless (equal? typed "") (set! %evil-inserted typed))
  (set-marker! cx "evil-mark-^" end)
  (cond
    [(not (equal? more ""))
     (define length (string-length more))
     (set! %evil-changed-at (- end (text-size cx (substring more (- length 1) length))))
     (replace! cx point point more)
     (%evil-go-to cx %evil-changed-at)]
    [(> point (%evil-bol cx point))
     (set! %evil-changed-at (previous-grapheme cx point))
     (%evil-go-to cx %evil-changed-at)]
    [else
     (set! %evil-changed-at point)
     (%evil-go-to cx point)])
  (set! %evil-insert-from #f)
  (set! %evil-insert-times #f)
  (join-undo! cx #f)
  (%evil-keep cx %evil-inserting)
  (set! %evil-inserting #f)
  (%evil-enter cx "evil-normal-mode"))

;; The commands that select matches work on characters, where visual state's selections
;; take the one at the cursor too.
(define (%evil-match-ranges cx)
  (if (equal? (%evil-state cx) "evil-visual-mode")
      (map (lambda (range)
             (list (apply min range) (next-grapheme cx (apply max range))))
           (selections cx))
      (%selected-ranges cx)))

(define (%evil-take-matches cx ranges main)
  (define state (%evil-state cx))
  (cond
    [(member state (list "evil-normal-mode" "evil-visual-mode" "evil-motion-mode"))
     (define shown
       (map (lambda (range) (list (car range) (previous-grapheme cx (cadr range)))) ranges))
     (define chosen (list-ref shown main))
     (set! %evil-visual
           (hash-insert %evil-visual (%evil-buffer cx) (list (car chosen) #f (cadr chosen))))
     (%select-ranges cx shown main)
     (unless (equal? state "evil-visual-mode") (%evil-enter cx "evil-visual-mode"))]
    [else (%select-ranges cx ranges main)]))

(define-command "evil-cursor-on-each-line" "evil"
  "Put a cursor on every line that is selected, in the column of the cursor."
  "i a RET b ESC V k C-x c l"
  (lambda (cx)
    (define chosen (%evil-selected cx))
    (define point (%evil-cursor cx))
    (define column (%evil-column cx point))
    (define first (line-at cx (car chosen)))
    (define lines (%evil-numbers first (line-at cx (%evil-selected-last cx chosen))))
    (%select-ranges cx
                    (map (lambda (line)
                           (define at (%evil-clamp cx (%evil-at-column cx line column)))
                           (list at at))
                         lines)
                    (- (line-at cx point) first))
    (%evil-enter cx "evil-normal-mode")))

(define-command "evil-cancel" "evil"
  "Give up the operator waiting, as a key it cannot take does." "d Q"
  (lambda (cx)
    (set! %evil-then #f)
    (%evil-abandon cx)))

(define-command "evil-use-emacs-keys" "evil" "Use Emacs's keys in this buffer, or Evil's again."
  "C-z C-z"
  (lambda (cx)
    (%evil-enter cx
                 (if (equal? (%evil-state cx) "evil-emacs-mode")
                     (%evil-initial (major-mode cx))
                     "evil-emacs-mode"))))

(define-command "evil-refresh" "evil" "Read the listing the buffer shows again."
  "M-x e v i l - r e f r e s h RET"
  (lambda (cx)
    (define command (hash-try-get %reloads (or (major-mode cx) "")))
    (if command
        (run-command! cx command)
        (message! cx "Nothing to read again here"))))

;; Gives every buffer the state it should have, or takes Vim's states from them all.
(define (%evil-everywhere cx on)
  (set! %evil-pending #f)
  (set! %evil-then #f)
  (set! %evil-inserting #f)
  (set! %evil-once #f)
  (join-undo! cx #f)
  (for-each
   (lambda (name)
     (define buffer (buffer-id cx name))
     (cond
       [on
        (define state (%evil-initial (buffer-major-mode cx buffer)))
        (when state (set-minor-mode-of! cx buffer state #t))]
       [else
        (for-each (lambda (state) (set-minor-mode-of! cx buffer state #f)) %evil-states)]))
   (buffer-names cx)))

(define-command "evil-mode" "evil"
  "Turn Vim's way of editing on everywhere, or off again for Emacs's keys."
  "M-x e v i l - m o d e RET"
  (lambda (cx)
    (define on (not (setting 'evil)))
    (set-setting! 'evil on)
    (%evil-everywhere cx on)
    (message! cx (if on "Evil on" "Evil off"))))

;; Enabled or disabled while Vyne runs, Evil takes effect in the buffers there are.
(add-hook! 'evil-load-hook "evil"
           (lambda (cx) (when (setting 'evil) (%evil-everywhere cx #t))))
(add-hook! 'evil-unload-hook "evil"
           (lambda (cx)
             (%match-selecting! #f #f)
             (%evil-everywhere cx #f)))
(%match-selecting! %evil-match-ranges %evil-take-matches)

;;; More motions

(%evil-motion "evil-previous-line-start"
              "Move to the first character of the line before that is not blank." "-"
              (lambda (cx point count given)
                (define line (line-at cx point))
                (and (> line 0)
                     (list (%evil-first-nonblank cx (max 0 (- line count))) 'line))))
(%evil-motion "evil-line-down" "Move to the first character of this line, or of one so many below."
              "_"
              (lambda (cx point count given)
                (%evil-to-line cx (+ (line-at cx point) (- count 1)))))
(%evil-motion "evil-column" "Move to the column of a number on the line." "|"
              (lambda (cx point count given)
                (list (%evil-at-column cx (line-at cx point) (- count 1)) 'exclusive)))
(%evil-motion "evil-last-nonblank" "Move to the last character of the line that is not blank." "g _"
              (lambda (cx point count given)
                (define line (%evil-line-within cx (+ (line-at cx point) (- count 1))))
                (define start (line-start cx line))
                (let loop ([at (line-end cx line)])
                  (cond
                    [(<= at start) (list start 'inclusive)]
                    [(%evil-blank? (%evil-char cx (previous-grapheme cx at)))
                     (loop (previous-grapheme cx at))]
                    [else (list (previous-grapheme cx at) 'inclusive)]))))

;; The first line the window shows, the last, and how many it can.
(define (%evil-window cx)
  (define window (current-window cx))
  (define first (or (window-first-line cx window) 0))
  (define rows (max 1 (or (window-height cx window) 1)))
  (list first (%evil-line-within cx (+ first rows -1)) rows))

(%evil-jump-motion "evil-window-top" "Move to the first line the window shows." "H"
              (lambda (cx point count given)
                (define shown (%evil-window cx))
                (%evil-to-line cx (min (cadr shown) (+ (car shown) (- count 1))))))
(%evil-jump-motion "evil-window-middle" "Move to the line in the middle of the window." "M"
              (lambda (cx point count given)
                (define shown (%evil-window cx))
                (%evil-to-line cx (quotient (+ (car shown) (cadr shown)) 2))))
(%evil-jump-motion "evil-window-bottom" "Move to the last line the window shows." "L"
              (lambda (cx point count given)
                (define shown (%evil-window cx))
                (%evil-to-line cx (max (car shown) (- (cadr shown) (- count 1))))))

(define (%evil-page direction)
  (lambda (cx point count given)
    (define rows (list-ref (%evil-window cx) 2))
    (%evil-vertical cx point (* direction count (max 1 (- rows 2))))))

(%evil-motion "evil-page-down" "Move down a window of lines." "C-f" (%evil-page 1))
(%evil-motion "evil-page-up" "Move up a window of lines." "C-b" (%evil-page -1))

;; Scrolls so many lines on, taking the cursor along only as far as keeps it shown.
(define (%evil-scroll cx by)
  (define shown (%evil-window cx))
  (define rows (list-ref shown 2))
  (define point (%evil-cursor cx))
  (define line (line-at cx point))
  (define row (- line (car shown) by))
  (define kept (max 0 (min row (- rows 1))))
  (unless (= row kept)
    (define target (%evil-line-within cx (+ line (- kept row))))
    (%evil-move cx (%evil-at-column cx target (%evil-column cx point))))
  (show-cursor-at! cx kept))

(define-command "evil-scroll-down" "evil" "Scroll a line further down the text." "C-e"
  (lambda (cx) (%evil-scroll cx (%evil-count cx))))
(define-command "evil-scroll-up" "evil" "Scroll a line back up the text." "C-y"
  (lambda (cx) (%evil-scroll cx (- 0 (%evil-count cx)))))

;; Puts the cursor's line at a row of the window, and with first on its first
;; character that is not blank.
(define (%evil-place-line cx where first)
  (define rows (list-ref (%evil-window cx) 2))
  (when first
    (%evil-move cx (%evil-first-nonblank cx (line-at cx (%evil-cursor cx)))))
  (show-cursor-at! cx (cond [(equal? where "top") 0]
                            [(equal? where "middle") (quotient rows 2)]
                            [else (- rows 1)])))

(define (%evil-placing name description example where first)
  (define-command name "evil" description example
    (lambda (cx) (%evil-place-line cx where first))))

(%evil-placing "evil-line-to-top" "Scroll so that the cursor's line is at the top." "z t" "top" #f)
(%evil-placing "evil-line-to-middle" "Scroll so that the cursor's line is in the middle." "z z"
               "middle" #f)
(%evil-placing "evil-line-to-bottom" "Scroll so that the cursor's line is at the bottom." "z b"
               "bottom" #f)
(%evil-placing "evil-first-to-top"
               "Scroll the cursor's line to the top, and go to its first character." "z RET" "top" #t)
(%evil-placing "evil-first-to-middle"
               "Scroll the cursor's line to the middle, and go to its first character." "z ."
               "middle" #t)
(%evil-placing "evil-first-to-bottom"
               "Scroll the cursor's line to the bottom, and go to its first character." "z -"
               "bottom" #t)

;; Where the next or last line is that starts with a bracket, or the end of the text
;; that way.
(define (%evil-section pattern forward)
  (lambda (cx point count given)
    (define buffer (%evil-buffer cx))
    (define (step at)
      (define found
        (if forward
            (search-regexp cx buffer pattern (next-grapheme cx (%evil-eol cx at)))
            (search-regexp-backward cx buffer pattern (%evil-bol cx at))))
      (cond
        [found (car found)]
        [forward (line-start cx (%evil-last-line cx))]
        [else 0]))
    (list (%evil-times count step point) 'exclusive)))

(%evil-jump-motion "evil-next-section" "Move to the next line that starts with {." "] ]"
                   (%evil-section "(?m)^\\{" #t))
(%evil-jump-motion "evil-previous-section" "Move back to a line that starts with {." "[ ["
                   (%evil-section "(?m)^\\{" #f))
(%evil-jump-motion "evil-next-section-end" "Move to the next line that starts with }." "] ["
                   (%evil-section "(?m)^\\}" #t))
(%evil-jump-motion "evil-previous-section-end" "Move back to a line that starts with }." "[ ]"
                   (%evil-section "(?m)^\\}" #f))

;; The marker lines of a merge conflict, as Git writes them; with none that way the
;; cursor stays.
(define %evil-conflict-marker "(?m)^(<{7}|={7}|>{7}|\\|{7})( |$)")

(define (%evil-conflict forward)
  (lambda (cx point count given)
    (define buffer (%evil-buffer cx))
    (define (step at)
      (define found
        (if forward
            (search-regexp cx buffer %evil-conflict-marker (next-grapheme cx (%evil-eol cx at)))
            (search-regexp-backward cx buffer %evil-conflict-marker (%evil-bol cx at))))
      (if found (car found) at))
    (list (%evil-times count step point) 'exclusive)))

(%evil-jump-motion "evil-next-conflict" "Move to the next marker line of a merge conflict."
                   "] n" (%evil-conflict #t))
(%evil-jump-motion "evil-previous-conflict"
                   "Move back to the marker line of a merge conflict before the cursor."
                   "[ n" (%evil-conflict #f))

;; The bracket that opens or closes what holds the cursor, and so many further out.
(define (%evil-unmatched open close back)
  (lambda (cx point count given)
    (define (out at)
      (and at
           (let* ([own (if back open close)]
                  [from (cond
                          [(not (equal? (%evil-char cx at) own)) at]
                          [(and back (> at 0)) (previous-grapheme cx at)]
                          [back #f]
                          [else (next-grapheme cx at)])]
                  [found (and from (enclosing-pair cx from open close))])
             (and found (if back (car found) (- (cadr found) 1))))))
    (define target (%evil-times count out point))
    (and target (list target 'exclusive))))

(%evil-jump-motion "evil-open-paren" "Move back to the ( that holds the cursor." "[ ("
                   (%evil-unmatched "(" ")" #t))
(%evil-jump-motion "evil-open-brace" "Move back to the { that holds the cursor." "[ {"
                   (%evil-unmatched "{" "}" #t))
(%evil-jump-motion "evil-close-paren" "Move on to the ) that holds the cursor." "] )"
                   (%evil-unmatched "(" ")" #f))
(%evil-jump-motion "evil-close-brace" "Move on to the } that holds the cursor." "] }"
                   (%evil-unmatched "{" "}" #f))

(%evil-jump-motion "evil-search-part-forward"
                   "Search onward for the word at the cursor, within other words too." "i a ESC g *"
                   (%evil-search-word #t #f))
(%evil-jump-motion "evil-search-part-backward"
                   "Search back for the word at the cursor, within other words too." "i a ESC g #"
                   (%evil-search-word #f #f))

;; A text as a pattern that matches only it.
(define (%evil-literal text)
  (apply string-append
         (map (lambda (c)
                (cond
                  [(char=? c #\newline) "\\n"]
                  [(member (list->string (list c))
                           (list "\\" "." "+" "*" "?" "(" ")" "|" "[" "]" "{" "}" "^" "$"))
                   (list->string (list #\\ c))]
                  [else (list->string (list c))]))
              (string->list text))))

(define (%evil-search-selected cx forward)
  (define chosen (%evil-selected cx))
  (define start (car chosen))
  (define pattern (%evil-literal (buffer-substring cx start (cadr chosen))))
  (set! %evil-pattern (list pattern forward))
  (define found (%evil-search-from cx (if forward (%evil-point cx) start) forward pattern))
  (%evil-leaving cx)
  (%evil-go-to cx (%evil-clamp cx (or found start)))
  (%evil-enter cx "evil-normal-mode"))

(define-command "evil-search-selection-forward" "evil" "Search onward for what is selected."
  "v e *"
  (lambda (cx) (%evil-search-selected cx #t)))
(define-command "evil-search-selection-backward" "evil" "Search back for what is selected."
  "v e #"
  (lambda (cx) (%evil-search-selected cx #f)))

;;; Marks

;; The name of a mark's marker, and whether it is one of a file's.
(define (%evil-mark-name key) (string-append "evil-mark-" key))

(define (%evil-capital? key)
  (and (equal? (string-upcase key) key) (not (equal? (string-downcase key) key))))

(define-command "evil-set-mark" "evil" "Mark the cursor's place by the letter typed next." "m a"
  (lambda (cx)
    (%evil-read
     cx
     (lambda (cx keys)
       (define key (%evil-register-name keys))
       (when key
         (set-marker! cx (%evil-mark-name key) (%evil-point cx))
         (when (%evil-capital? key)
           (set! %evil-file-marks (hash-insert %evil-file-marks key (buffer-name cx)))
           ;; One in a buffer of no file lasts as long as the buffer does.
           (unless (set-bookmark! cx key "evil-marks")
             (delete-bookmark! key "evil-marks"))))))))

;; Where in the buffer a mark kept from earlier is, if it is of this file: on the
;; line that now agrees with what was about it.
(define (%evil-kept-position cx kept)
  (and (equal? (list-ref kept 1) (buffer-path cx))
       (let ([line (- (%bookmark-line cx (string->number (list-ref kept 2)) (list-ref kept 4))
                      1)])
         (%evil-clamp cx (min (+ (line-start cx line) (string->number (list-ref kept 3)))
                              (line-end cx line))))))

;; A mark no longer kept, or kept no longer under that letter, is forgotten.
(add-hook! "bookmark-removed-hook" "evil-marks"
  (lambda (cx)
    (when (equal? (car %bookmark-removed) "evil-marks")
      (set! %evil-file-marks (hash-remove %evil-file-marks (cadr %bookmark-removed))))))

;; Takes away the capital marks whose letters are given.
(define (%evil-ex-delete-marks cx argument)
  (define letters
    (filter (lambda (letter) (not (equal? letter " ")))
            (map (lambda (c) (list->string (list c))) (string->list argument))))
  (cond
    [(or (null? letters) (not (null? (filter (lambda (one) (not (%evil-capital? one))) letters))))
     (message! cx "Name the capital marks to take away, as in :delmarks A B")]
    [else
     (for-each (lambda (letter)
                 (when (delete-bookmark! letter "evil-marks")
                   (%bookmark-removed! cx "evil-marks" letter)))
               letters)
     (%bookmark-lists-again! cx)]))

;; Marks kept from earlier are put back in a file as it is opened, to move with its
;; text as those set in this run do.
(add-hook! "file-opened-hook" "evil-marks"
  (lambda (cx)
    (for-each (lambda (kept)
                (define key (car kept))
                (define position (%evil-kept-position cx kept))
                (when position
                  (set-marker! cx (%evil-mark-name key) position)
                  (set! %evil-file-marks
                        (hash-insert %evil-file-marks key (buffer-name cx)))))
              (bookmarks "evil-marks"))))

;; A capital mark is kept as it was when set; saving its file keeps where it has got
;; to since.
(add-hook! "file-saved-hook" "evil-marks"
  (lambda (cx)
    (for-each (lambda (kept)
                (define key (car kept))
                (define position
                  (and (equal? (hash-try-get %evil-file-marks key) (buffer-name cx))
                       (marker-position cx (%evil-mark-name key))))
                (when position (set-bookmark! cx key "evil-marks" position)))
              (bookmarks "evil-marks"))))

;; Goes to the mark typed next: its line's first character, or the very place.
(define (%evil-to-mark cx exact)
  (define count (prefix-argument cx))
  (%evil-read
   cx
   (lambda (cx keys)
     (define key (%evil-register-name keys))
     (define operating (equal? (%evil-state cx) "evil-operator-mode"))
     (define (motion position)
       (lambda (cx point total given)
         (if exact
             (list position 'exclusive)
             (list (%evil-first-nonblank cx (line-at cx position)) 'line))))
     (cond
       [(not key) (%evil-abandon cx)]
       [(member key (list "'" "`"))
        (cond
          [(null? %evil-jumps) (message! cx "No older place") (%evil-abandon cx)]
          [else
           (define place (car %evil-jumps))
           (%evil-leaving cx)
           (%evil-go-place cx place)])]
       [else
        (define capital (%evil-capital? key))
        ;; The open buffer a capital mark was set in, this run.
        (define named (and capital (hash-try-get %evil-file-marks key)))
        (define here (equal? named (buffer-name cx)))
        (define other (and named (not here) (buffer-id cx named) named))
        (define kept (and capital (not other) (find-bookmark key "evil-marks")))
        (define position
          (if capital
              (or (and here (marker-position cx (%evil-mark-name key)))
                  (and kept (%evil-kept-position cx kept)))
              (marker-position cx (%evil-mark-name key))))
        (cond
          [(and other (not operating))
           (%evil-leaving cx)
           (%evil-go-place cx (list other (%evil-mark-name key)))]
          [position
           (unless operating (%evil-leaving cx))
           (%evil-go cx (motion position))]
          [(and kept (not operating))
           (%evil-leaving cx)
           (unless (jump-to-bookmark! cx key "evil-marks")
             (message! cx "The file of that mark is gone"))]
          [else
           (message! cx "Mark not set")
           (when operating (%evil-abandon cx))])]))))

(define-command "evil-goto-mark-line" "evil"
  "Go to the line of the mark named next; ' goes back to where the cursor jumped from." "m a ' a"
  (lambda (cx) (%evil-to-mark cx #f)))
(define-command "evil-goto-mark" "evil"
  "Go to the place of the mark named next; ` goes back to where the cursor jumped from." "m a ` a"
  (lambda (cx) (%evil-to-mark cx #t)))

(define-command "evil-reselect" "evil" "Select again what was selected last." "v ESC g v"
  (lambda (cx)
    (define anchor (marker-position cx "evil-visual-anchor"))
    (define head (marker-position cx "evil-visual-head"))
    (cond
      [(and anchor head)
       (define linewise (hash-try-get %evil-last-visual (%evil-buffer cx)))
       (if (equal? linewise 'block)
           (%evil-select-block cx anchor head)
           (%evil-select cx anchor linewise head))
       (%evil-enter cx "evil-visual-mode")]
      [else (message! cx "Nothing has been selected")])))

(define-command "evil-insert-resume" "evil" "Type again where typing last ended." "i ESC g i"
  (lambda (cx)
    (define before (%evil-before cx 2))
    (define place (marker-position cx "evil-mark-^"))
    (%evil-insert cx (or place (%evil-point cx)) before)))

(%evil-command "evil-insert-start" "Type at the very start of the line." "g I ESC"
  (lambda (cx)
    (define before (%evil-before cx 2))
    (%evil-insert cx (%evil-bol cx (%evil-point cx)) before)))

;;; What is selected, as lines

(define (%evil-on-selected-lines cx operator)
  (define chosen (%evil-selected cx))
  (%evil-apply cx operator (car chosen) (%evil-selected-last cx chosen) #t #f))

(define (%evil-selected-lines name operator description example)
  (%evil-command name description example
    (lambda (cx) (%evil-on-selected-lines cx operator))))

(%evil-selected-lines "evil-change-lines" "change"
                      "Delete the lines that are selected and type in their place." "v C ESC")
(%evil-selected-lines "evil-delete-lines" "delete" "Delete the lines that are selected." "v X")
(%evil-selected-lines "evil-yank-lines" "yank" "Copy the lines that are selected." "v Y")

;; A character for each of a stretch's, but for its newlines.
(define (%evil-typed-over cx from to typed)
  (let loop ([at from] [made '()])
    (if (< at to)
        (loop (next-grapheme cx at)
              (cons (if (equal? (%evil-char cx at) "\n") "\n" typed) made))
        (apply string-append (reverse made)))))

(%evil-command "evil-replace-selection"
  "Put the character typed next in place of each that is selected." "v r x"
  (lambda (cx)
    (%evil-read
     cx
     (lambda (cx keys)
       (define typed (%evil-typed keys))
       (when typed
         (define chosen (%evil-selected cx))
         (define lines (list-ref chosen 2))
         (define from (if lines (%evil-bol cx (car chosen)) (car chosen)))
         (define to (if lines (%evil-eol cx (cadr chosen)) (cadr chosen)))
         (define ranges (if (%evil-block cx) (%evil-block-ranges cx) (list (list from to))))
         (for-each (lambda (range)
                     (replace! cx (car range) (cadr range)
                               (%evil-typed-over cx (car range) (cadr range) typed)))
                   ranges)
         (%evil-go-to cx (if (null? ranges) from (car (car ranges)))))
       (%evil-enter cx "evil-normal-mode")))))

;;; Replace state

(define (%evil-overtype cx before)
  (lambda (cx keys)
    (define typed (%evil-typed keys))
    (define point (%evil-point cx))
    (cond
      [typed
       (define over (and (< point (%evil-eol cx point)) (not (equal? typed "\n"))))
       (define end (if over (next-grapheme cx point) point))
       (set! %evil-replaced
             (cons (list point (buffer-substring cx point end) (text-size cx typed))
                   %evil-replaced))
       (replace! cx point end typed)
       (%evil-go-to cx (+ point (text-size cx typed)))
       (%evil-read cx (%evil-overtype cx before))]
      [(equal? keys "DEL")
       (cond
         ;; Puts back what the last character typed over.
         [(pair? %evil-replaced)
          (define last (car %evil-replaced))
          (set! %evil-replaced (cdr %evil-replaced))
          (replace! cx (car last) (+ (car last) (list-ref last 2)) (cadr last))
          (%evil-go-to cx (car last))]
         [(> point (%evil-bol cx point)) (%evil-go-to cx (previous-grapheme cx point))]
         [else void])
       (%evil-read cx (%evil-overtype cx before))]
      [else
       (when (> point (%evil-bol cx point))
         (%evil-go-to cx (previous-grapheme cx point)))
       (join-undo! cx #f)
       (%evil-keep cx before)
       (%evil-enter cx "evil-normal-mode")])))

(define-command "evil-replace-state" "evil" "Type over the text, until ESC." "R x ESC"
  (lambda (cx)
    (define before (%evil-before cx 1))
    (join-undo! cx #t)
    ;; It types over at one cursor only.
    (%evil-go-to cx (%evil-point cx))
    (set! %evil-replaced (list))
    (%evil-enter cx "evil-replace-mode")
    (%evil-read cx (%evil-overtype cx before))))

;;; Numbers and empty lines

(%evil-command "evil-increment" "Add one, or as much as a number says, to the number at or after the cursor."
  "i 1 ESC C-a"
  (lambda (cx)
    (define point (%evil-point cx))
    (define end (%evil-eol cx point))
    (define buffer (%evil-buffer cx))
    (define found
      (let loop ([from (%evil-bol cx point)])
        (define found (search-regexp cx buffer "-?[0-9]+" from))
        (cond
          [(or (not found) (> (cadr found) end)) #f]
          [(> (cadr found) point) found]
          [else (loop (cadr found))])))
    (cond
      [found
       (define before (%evil-before cx 1))
       (define number (string->number (buffer-substring cx (car found) (cadr found))))
       (define text (number->string (+ number (%evil-count cx))))
       (replace! cx (car found) (cadr found) text)
       (%evil-go-to cx (+ (car found) (- (text-size cx text) 1)))
       (%evil-keep cx before)]
      [else (message! cx "No number on the line")])))

(%evil-command "evil-blank-below" "Put an empty line below the cursor's." "] SPC"
  (lambda (cx)
    (define point (%evil-point cx))
    (define end (%evil-eol cx point))
    (replace! cx end end (%evil-repeated (%evil-count cx) "\n"))
    (%evil-go-to cx point)))

(%evil-command "evil-blank-above" "Put an empty line above the cursor's." "[ SPC"
  (lambda (cx)
    (define point (%evil-point cx))
    (define start (%evil-bol cx point))
    (define count (%evil-count cx))
    (replace! cx start start (%evil-repeated count "\n"))
    (%evil-go-to cx (+ point count))))

(define-command "evil-character-code" "evil" "Say what the character at the cursor is by number."
  "i a ESC g a"
  (lambda (cx)
    (define point (%evil-point cx))
    (cond
      [(< point (buffer-size cx))
       (define c (car (string->list (%evil-char cx point))))
       (message! cx (string-append "The character is number "
                                   (number->string (char->integer c))))]
      [else (message! cx "No character here")])))

;; A path as typed, from the buffer's directory if it says no more.
(define (%evil-path cx path)
  (if (or (starts-with? path "/") (starts-with? path "~"))
      path
      (string-append (default-directory cx) path)))

(define-command "evil-open-file" "evil" "Show the file named at the cursor." "g f"
  (lambda (cx)
    (define buffer (%evil-buffer cx))
    (define point (%evil-point cx))
    (define end (%evil-eol cx point))
    (define found
      (let loop ([from (%evil-bol cx point)])
        (define found (search-regexp cx buffer "[^ \\t\\n\"'`()<>\\[\\]{},;]+" from))
        (cond
          [(or (not found) (> (car found) end)) #f]
          [(> (cadr found) point) found]
          [else (loop (cadr found))])))
    (cond
      [found
       (%evil-leaving cx)
       (open-file! cx (%evil-path cx (buffer-substring cx (car found) (cadr found))))]
      [else (message! cx "No file name at the cursor")])))

;;; Places a language server knows

(define (%evil-definition cx command)
  (%evil-leaving cx)
  (cond
    [(language-server-buffer? cx) (run-command! cx command)]
    ;; Without a server, as Vim does it: the first place the word is.
    [else
     (define point (%evil-point cx))
     (if (and (< point (buffer-size cx)) (%evil-word-char? (%evil-char cx point)))
         (let* ([run (%evil-run cx point #f)]
                [word (buffer-substring cx (car run) (cadr run))]
                [pattern (string-append "\\b" word "\\b")]
                [found (search-regexp cx (%evil-buffer cx) pattern 0)])
           (set! %evil-pattern (list pattern #t))
           (when found (%evil-go-to cx (car found))))
         (message! cx "No word at the cursor"))]))

(define-command "evil-go-to-definition" "evil"
  "Go to the definition of what is at the cursor, or without a language server the first place the word is."
  "i a ESC g d"
  (lambda (cx) (%evil-definition cx "go-to-definition")))
(define-command "evil-go-to-declaration" "evil"
  "Go to the declaration of what is at the cursor, or without a language server the first place the word is."
  "i a ESC g D"
  (lambda (cx) (%evil-definition cx "go-to-declaration")))

;;; Folds

(define-command "evil-open-fold" "evil" "Show what is folded at the cursor's line." "z o"
  (lambda (cx)
    (define open (%fold-at (folds cx) (line-at cx (%evil-point cx))))
    (when open
      (set-folds! cx (filter (lambda (fold) (not (equal? fold open))) (folds cx))))))

(define-command "evil-close-fold" "evil" "Fold away the part of the syntax at the cursor's line." "z c"
  (lambda (cx)
    (unless (%fold-at (folds cx) (line-at cx (%evil-point cx)))
      (run-command! cx "toggle-fold"))))

;;; Windows

(define (%evil-toward name side example)
  (define-command name "evil"
    (string-append "Go to the window " (if (member side (list "left" "right")) "to the " "")
                   side (if (member side (list "left" "right")) "." " this one."))
    example
    (lambda (cx) (select-window-beside! cx side))))

(%evil-toward "evil-window-left" "left" "C-w v C-w h")
(%evil-toward "evil-window-down" "below" "C-w s C-w j")
(%evil-toward "evil-window-up" "above" "C-w s C-w k")
(%evil-toward "evil-window-right" "right" "C-w v C-w l")

(define-command "evil-window-previous" "evil" "Go to the window before this one." "C-w v C-w W"
  (lambda (cx) (other-window! cx -1)))

(define (%evil-resizing name description example side sign)
  (define-command name "evil" description example
    (lambda (cx) (resize-window! cx side (* sign (%evil-count cx))))))

(%evil-resizing "evil-window-taller" "Make the window a line taller." "C-w s C-w +" "below" 1)
(%evil-resizing "evil-window-shorter" "Make the window a line shorter." "C-w s C-w -" "below" -1)
(%evil-resizing "evil-window-wider" "Make the window wider." "C-w v C-w >" "right" 1)
(%evil-resizing "evil-window-narrower" "Make the window narrower." "C-w v C-w <" "right" -1)

;;; Keys of insert state

(define (%evil-delete-back cx to)
  (define point (%evil-point cx))
  (when (< to point)
    (replace! cx to point "")
    (%evil-go-to cx to)))

(%evil-command "evil-delete-word-before" "Delete the word before the cursor." "i C-w ESC"
  (lambda (cx)
    (define point (%evil-point cx))
    (define start (%evil-bol cx point))
    (cond
      [(> point start) (%evil-delete-back cx (max start (word-boundary cx point "previous" #f)))]
      [(> point 0) (%evil-delete-back cx (previous-grapheme cx point))]
      [else void])))

(%evil-command "evil-delete-line-before"
  "Delete what is before the cursor on its line, its indentation last." "i C-u ESC"
  (lambda (cx)
    (define point (%evil-point cx))
    (define start (%evil-bol cx point))
    (define text (%evil-first-nonblank cx (line-at cx point)))
    (cond
      [(> point text) (%evil-delete-back cx text)]
      [(> point start) (%evil-delete-back cx start)]
      [(> point 0) (%evil-delete-back cx (previous-grapheme cx point))]
      [else void])))

(%evil-command "evil-insert-indent" "Indent the line by one step as you type." "i C-t ESC"
  (lambda (cx)
    (define point (%evil-point cx))
    (define unit (buffer-setting cx 'indent-unit))
    (define start (%evil-bol cx point))
    (replace! cx start start unit)
    (%evil-go-to cx (+ point (text-size cx unit)))))

(%evil-command "evil-insert-outdent" "Take a step of indentation from the line as you type."
  "i C-d ESC"
  (lambda (cx)
    (define point (%evil-point cx))
    (define line (line-at cx point))
    (define start (line-start cx line))
    (define end (%evil-outdent-end cx line (buffer-setting cx 'indent-unit)))
    (replace! cx start end "")
    (%evil-go-to cx (max start (- point (- end start))))))

(define (%evil-type cx text)
  (define point (%evil-point cx))
  (replace! cx point point text)
  (%evil-go-to cx (+ point (text-size cx text))))

(%evil-command "evil-insert-register" "Type what the register named next holds."
  "i a ESC y y i C-r \" ESC"
  (lambda (cx)
    (%evil-read cx
                (lambda (cx keys)
                  (define name (%evil-register-name keys))
                  (when name
                    (set! %evil-register name)
                    (define held (%evil-fetch cx))
                    (if held
                        (%evil-type cx held)
                        (message! cx "Nothing is in that register")))))))

;; The character so many lines away, in the cursor's column.
(define (%evil-copy-from cx by)
  (define point (%evil-point cx))
  (define line (+ (line-at cx point) by))
  (when (and (>= line 0) (< line (line-count cx)))
    (define at (%evil-at-column cx line (%evil-column cx point)))
    (when (< at (line-end cx line))
      (%evil-type cx (%evil-char cx at)))))

(%evil-command "evil-copy-above" "Type the character above the cursor." "i C-y ESC"
  (lambda (cx) (%evil-copy-from cx -1)))
(%evil-command "evil-copy-below" "Type the character below the cursor." "i C-e ESC"
  (lambda (cx) (%evil-copy-from cx 1)))
(command-reads-clipboard! "evil-insert-register")

;;; The leader keys

;; The states whose keys the leader keys lead from.
(define %evil-leader-states
  (list "evil-normal-mode" "evil-visual-mode" "evil-motion-mode"))

;; A key that leads to others can run nothing by itself.
(define (%evil-free-key key)
  (for-each (lambda (state) (unbind-key-in state key)) %evil-leader-states))

;; What follows the leader as Evil loads, each with its command.
(define %evil-leader-defaults
  (list
   (list "SPC" "project-find-file") (list ":" "execute-extended-command")
   (list "," "switch-to-buffer") (list "e" "explorer")
   (list "b b" "switch-to-buffer") (list "b d" "kill-buffer")
   (list "b n" "next-buffer") (list "b p" "previous-buffer")
   (list "c a" "code-actions") (list "c f" "format-buffer")
   (list "c r" "rename-symbol") (list "c s" "imenu")
   (list "f d" "dired") (list "f f" "find-file") (list "f s" "save-buffer")
   (list "f S" "save-some-buffers") (list "f w" "write-file")
   (list "g d" "show-change") (list "g n" "next-change")
   (list "g p" "previous-change") (list "g u" "revert-change")
   (list "h b" "describe-bindings") (list "h f" "describe-function")
   (list "h k" "describe-key") (list "h m" "describe-mode")
   (list "h v" "describe-variable") (list "h x" "describe-command")
   (list "p b" "project-switch-buffer") (list "p c" "compile")
   (list "p d" "project-find-dir") (list "p f" "project-find-file")
   (list "p p" "project-switch-project")
   (list "q q" "save-buffers-kill-client")
   (list "w h" "evil-window-left") (list "w j" "evil-window-down")
   (list "w k" "evil-window-up") (list "w l" "evil-window-right")
   (list "w o" "delete-other-windows") (list "w q" "evil-window-quit")
   (list "w s" "split-window-below") (list "w v" "split-window-right")
   (list "w w" "other-window") (list "w =" "balance-windows")))

;; The leader the defaults are under, those no mapping of your own has taken the
;; place of, and whether you have mapped anything under that leader.
(define %evil-leader-at "SPC")
(define %evil-leader-kept %evil-leader-defaults)
(define %evil-leader-mapped #f)

(define (%evil-bind-led keys command)
  (for-each (lambda (state) (bind-key-in state keys command)) %evil-leader-states))

(define (%evil-bind-default default)
  (%evil-bind-led (string-append %evil-leader-at " " (car default)) (cadr default)))

(define (%evil-unbind-default default)
  (%evil-free-key (string-append %evil-leader-at " " (car default))))

;; Whether two key sequences cannot both be bound: the same, or one begins the other.
(define (%evil-overlaps? one other)
  (or (equal? one other)
      (starts-with? one (string-append other " "))
      (starts-with? other (string-append one " "))))

;; Takes the defaults along to a leader the setting has come to name.
;; shortcut: of the keys left behind only Space gets its motion back, which is enough
;; while the leader is changed once, in the init file.
(define (%evil-follow-leader)
  (define leader (setting 'evil-leader))
  (unless (equal? leader %evil-leader-at)
    (for-each %evil-unbind-default %evil-leader-kept)
    (when (and (equal? %evil-leader-at "SPC") (not %evil-leader-mapped))
      (bind-key-in "evil-normal-mode" "SPC" "evil-forward-char")
      (bind-key-in "evil-visual-mode" "SPC" "evil-forward-char"))
    (set! %evil-leader-at leader)
    (set! %evil-leader-mapped #f)
    (%evil-free-key leader)
    (for-each %evil-bind-default %evil-leader-kept)))

(%document! "evil-leader-bind"
            "keys"
            "keys command"
            "Bind keys after Vim's leader key, which the evil-leader setting names as this is called, in normal, visual and motion state, to a command given as bind-key takes it. Any of Evil's own leader keys that these overlap is taken away, and if the setting names another leader than before, the rest move to it."
            "(evil-leader-bind \"f f\" \"find-file\")")

(define (evil-leader-bind keys command)
  (%evil-follow-leader)
  (define (apart? default) (not (%evil-overlaps? (car default) keys)))
  (for-each (lambda (default) (unless (apart? default) (%evil-unbind-default default)))
            %evil-leader-kept)
  (set! %evil-leader-kept (filter apart? %evil-leader-kept))
  (set! %evil-leader-mapped #t)
  (%evil-free-key %evil-leader-at)
  (%evil-bind-led (string-append %evil-leader-at " " keys) command))

(%document! "evil-local-leader-bind"
            "keys"
            "mode keys command"
            "Bind keys after Vim's local leader key, which the evil-local-leader setting names as this is called, in the buffers of a mode, to a command given as bind-key takes it. If Evil has a use of its own for that key, it loses it in every buffer."
            "(evil-local-leader-bind \"rust-mode\" \"r\" \"compile\")")

(define (evil-local-leader-bind mode keys command)
  (%evil-follow-leader)
  (define leader (setting 'evil-local-leader))
  ;; A state's keys come before a mode's, so no state may hold the key.
  (%evil-free-key leader)
  (bind-key-in mode (string-append leader " " keys) command))

;;; Programs, :global, :normal, the argument list and the command-line window

(define %evil-filter-buffer "*evil-filter*")
;; Written before a program's output, and gone from a buffer that lost its start.
(define %evil-filter-begun "evil-filter\n")

;; Runs a program, giving it a text if there is one, for evil-filtered to take what
;; it prints. Waiting is (list kind buffer version first last).
(define (%evil-run-through cx command input waiting)
  (set! %evil-waiting waiting)
  (set-buffer-text! cx %evil-filter-buffer %evil-filter-begun)
  (start-process-with-input! cx %evil-filter-buffer command
                             (project-directory cx)
                             "evil-filtered" #f)
  (when input (send-to-process! cx %evil-filter-buffer input #f))
  (end-process-input! cx %evil-filter-buffer))

(define (%evil-shell command) (list (setting 'compile-shell) "-c" command))

(define (%evil-waiting-for cx kind first last)
  (define buffer (%evil-buffer cx))
  (list kind buffer (buffer-version cx buffer) first last))

;; Whether a text has what a process's buffer does not keep.
(define (%evil-unprintable? text)
  (pair? (filter (lambda (c)
                   (define code (char->integer c))
                   (and (or (< code 32) (and (>= code 127) (< code 160)))
                        (not (= code 9))
                        (not (= code 10))))
                 (string->list text))))

;; Puts in place of lines what a command prints when it is given them.
(define (%evil-filter cx lines command)
  (define text (%evil-lines-text cx (car lines) (cadr lines)))
  (cond
    [(equal? command "") (message! cx "Give the command to run the lines through")]
    [(%evil-unprintable? text)
     (message! cx "These lines hold control characters, which would be lost")]
    [else
     (%evil-run-through cx (%evil-shell command) text
                        (%evil-waiting-for cx "filter" (car lines) (cadr lines)))]))

;; :read, which adds after a line what a file holds or a command prints.
(define (%evil-ex-read cx line argument forced)
  (define printed (or forced (starts-with? argument "!")))
  (define wanted
    (if (starts-with? argument "!")
        (trim (substring argument 1 (string-length argument)))
        argument))
  (define file (buffer-file cx (%evil-buffer cx)))
  (cond
    [(and printed (equal? wanted "")) (message! cx "Give the command to run")]
    [(and (equal? wanted "") (not file)) (message! cx "No file name")]
    [else
     (%evil-run-through
      cx
      (if printed
          (%evil-shell wanted)
          (list "/bin/cat" "--" (if (equal? wanted "") file (%evil-path cx wanted))))
      #f
      (%evil-waiting-for cx "read" line line))]))

(define (%evil-take-filtered cx first last output)
  (define from (line-start cx first))
  (define size (buffer-size cx))
  (define ended (< (+ last 1) (line-count cx)))
  (define to (if ended (line-start cx (+ last 1)) size))
  (define gone (equal? output ""))
  ;; A last line with no newline after it keeps none, and takes the one before it
  ;; when nothing comes in its place.
  (define bare (and (not ended) (not gone)))
  (define start (if (and gone (not ended) (> from 0)) (- from 1) from))
  (replace! cx start to
            (if bare (substring output 0 (- (string-length output) 1)) output))
  (%evil-changed cx
                 (cond
                   [(not gone) (+ from (text-size cx (%evil-leading output)))]
                   [ended from]
                   [else (line-start cx (max 0 (- first 1)))])))

(define (%evil-take-read cx after output)
  (unless (equal? output "")
    (define within (< (+ after 1) (line-count cx)))
    (define at (if within (line-start cx (+ after 1)) (buffer-size cx)))
    (replace! cx at at
              (if within
                  output
                  (string-append "\n" (substring output 0 (- (string-length output) 1)))))
    (%evil-changed cx (+ at (if within 0 1) (text-size cx (%evil-leading output))))))

;; Leaves the cursor where a change not made by keys began, for g; to find.
(define (%evil-changed cx position)
  (%evil-go-to cx position)
  (set! %evil-line-before #f)
  (set! %evil-changed-at position)
  (%evil-note-change cx))

(define-command "evil-filtered" "evil" "Take what a program Evil ran has printed."
  "M-x e v i l - f i l t e r e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define waiting %evil-waiting)
    (define output (buffer-id cx %evil-filter-buffer))
    (when (and waiting output (pair? data) (equal? (car data) "ended"))
      (set! %evil-waiting #f)
      (define text (buffer-substring-of cx output 0 (buffer-size-of cx output)))
      (define buffer (list-ref waiting 1))
      (cond
        [(not (and (equal? (list-ref data 2) "exited") (equal? (list-ref data 3) "0")))
         (message! cx "The command failed; what it printed is in *evil-filter*")]
        [else
         (cond
           [(not (starts-with? text %evil-filter-begun))
            (message! cx "The output was too long to take")]
           [(not (equal? (%evil-buffer cx) buffer))
            (message! cx "Its buffer is not the one shown, so nothing was changed")]
           [(not (equal? (buffer-version cx buffer) (list-ref waiting 2)))
            (message! cx "The text changed meanwhile, so nothing was changed")]
           [else
            ;; Between the line written first and the one that says how it ended.
            (define made
              (substring text (string-length %evil-filter-begun)
                         (- (string-length text) (string-length "\nFinished\n"))))
            (define first (list-ref waiting 3))
            (cond
              [(equal? (car waiting) "filter")
               (define count (+ 1 (- (list-ref waiting 4) first)))
               (%evil-take-filtered cx first (list-ref waiting 4) made)
               (message! cx (string-append (number->string count) " lines filtered"))]
              [else
               (%evil-take-read cx first made)
               (message! cx "Lines read")])])
         (kill-buffer! cx output)]))))

(define (%evil-ask-filter cx first last)
  (set! %evil-filtering (list first last))
  (prompt-text! cx "!" "evil-filter-run" ""))

(define-command "evil-filter-run" "evil"
  "Run the lines ! took through the command typed, putting what it prints in their place."
  "M-x e v i l - f i l t e r - r u n RET"
  (lambda (cx)
    (define command (prompt-answer cx))
    (when (and command %evil-filtering (not (equal? (trim command) "")))
      (%evil-filter cx %evil-filtering (trim command)))))

;; Keys as feed-keys! takes them, for the characters of a text.
(define (%evil-keys-of text)
  (string-join (map (lambda (c)
                      (cond
                        [(char=? c #\space) "SPC"]
                        [(char=? c #\tab) "TAB"]
                        [else (list->string (list c))]))
                    (string->list text))
               " "))

;; Types keys in normal state: at the cursor with #f, or else at the start of each
;; of the lines, from the last up so that the numbers above stay true.
;; shortcut: each change is its own undo step.
(define (%evil-feed-normal cx lines keys)
  (define fed
    (if lines
        (trim (apply string-append
                     (map (lambda (line)
                            (string-append
                             "ESC " (%evil-keys-of (number->string (+ line 1))) " G 0 "
                             keys " ESC "))
                          (reverse lines))))
        (string-append keys " ESC")))
  (if (> (length (split-many fed " ")) 10000)
      (message! cx "That is more keys than can be typed at once")
      (feed-keys! cx fed)))

(define (%evil-numbers first last)
  (if (> first last) (list) (cons first (%evil-numbers (+ first 1) last))))

(define (%evil-ex-normal cx range argument)
  (define lines
    (and (or range %evil-ex-range)
         (%evil-ex-lines cx range (%evil-here-lines cx))))
  (if (equal? argument "")
      (message! cx "Give the keys to type, as in :normal dd")
      (%evil-feed-normal cx
                         (and lines (%evil-numbers (car lines) (cadr lines)))
                         (%evil-keys-of argument))))

;; The numbers from first to last that are not in a list that rises.
(define (%evil-others first last numbers)
  (cond
    [(> first last) (list)]
    [(and (pair? numbers) (= first (car numbers)))
     (%evil-others (+ first 1) last (cdr numbers))]
    [else (cons first (%evil-others (+ first 1) last numbers))]))

;; Rising numbers as stretches that follow on: (list first last) of each.
(define (%evil-stretches numbers)
  (let loop ([left numbers] [made (list)])
    (cond
      [(null? left) (reverse made)]
      [(and (pair? made) (= (car left) (+ (cadr (car made)) 1)))
       (loop (cdr left) (cons (list (car (car made)) (car left)) (cdr made)))]
      [else (loop (cdr left) (cons (list (car left) (car left)) made))])))

(define (%evil-delete-numbered cx numbers)
  (define size (buffer-size cx))
  (define latest (car (reverse numbers)))
  (%evil-store cx (%evil-lines-text cx latest latest) #f)
  (let loop ([left (%evil-stretches numbers)] [removed 0])
    (define first (car (car left)))
    (define last (cadr (car left)))
    (define from (line-start cx first))
    (define to (if (< (+ last 1) (line-count cx)) (line-start cx (+ last 1)) size))
    (define unended (and (= to size) (< (line-start cx (- (line-count cx) 1)) size)))
    (define start (if (and unended (> from 0)) (- from 1) from))
    (replace! cx start to "")
    (cond
      [(pair? (cdr left)) (loop (cdr left) (+ removed (- to start)))]
      [else
       (%evil-changed cx
                      (- (cond
                           [(< to size) from]
                           [(> first 0) (line-start cx (- first 1))]
                           [else 0])
                         removed))])))

(define (%evil-substitute-numbered cx numbers pattern replacement flags)
  (define chars (string->list flags))
  (define used (if (member #\i chars) (string-append "(?i)" pattern) pattern))
  (define every (if (member #\g chars) #t #f))
  (let loop ([left numbers] [grown 0] [count 0] [at #f])
    (cond
      [(pair? left)
       (define start (line-start cx (car left)))
       (define end (line-end cx (car left)))
       (define old (buffer-substring cx start end))
       (define done (replace-regexp-lines old used replacement every))
       (define made (string->number (cadr done)))
       (cond
         [(= made 0) (loop (cdr left) grown count at)]
         [else
          (replace! cx start end (car done))
          (loop (cdr left)
                (+ grown (- (text-size cx (car done)) (text-size cx old)))
                (+ count made)
                (+ start grown))])]
      [at
       (%evil-changed cx at)
       (message! cx (string-append (number->string count) " substitutions"))]
      [else (message! cx (string-append "Pattern not found: " pattern))])))

;; Does the command that follows :g's pattern to the lines it picked.
(define (%evil-global-do cx numbers pattern command)
  (define parts (%evil-ex-parts command))
  (define entry (%evil-ex-entry (list-ref parts 1)))
  (define name (if entry (car entry) ""))
  (define argument (list-ref parts 3))
  (define characters (string->list argument))
  (cond
    [(equal? name "delete") (%evil-delete-numbered cx numbers)]
    [(equal? name "normal")
     (if (equal? argument "")
         (message! cx "Give the keys to type, as in :g/old/normal dd")
         (%evil-feed-normal cx numbers (%evil-keys-of argument)))]
    [(and (equal? name "substitute") (pair? characters)
          (not (%evil-letter? (car characters))))
     (define delimiter (car characters))
     (define first (%evil-delimited (cdr characters) delimiter))
     (define second (%evil-delimited (cadr first) delimiter))
     (%evil-substitute-numbered cx numbers
                                (if (equal? (car first) "") pattern (car first))
                                (car second)
                                (trim (list->string (cadr second))))]
    [else (message! cx "Only d, s/old/new/ and normal can follow :g")]))

(define (%evil-ex-global cx lines argument others)
  (define characters (string->list argument))
  (cond
    [(or (null? characters) (%evil-letter? (car characters))
         (%evil-numeral? (car characters)))
     (message! cx "Give :g a pattern, as in :g/old/d")]
    [else
     (define split (%evil-delimited (cdr characters) (car characters)))
     (define pattern
       (cond
         [(not (equal? (car split) "")) (car split)]
         [%evil-pattern (car %evil-pattern)]
         [else #f]))
     (cond
       [(not pattern) (message! cx "Nothing has been searched for")]
       [else
        (define first (car lines))
        (define last (cadr lines))
        (define found
          (regexp-lines (list pattern)
                        (buffer-substring cx (line-start cx first) (line-end cx last))))
        (define matched
          (map (lambda (one) (+ first (string->number (car one)))) found))
        (define numbers (if others (%evil-others first last matched) matched))
        (cond
          ;; As many as regexp-lines returns, so there may be more.
          [(>= (length found) 10000) (message! cx "Too many lines match for :g")]
          [(null? numbers) (message! cx (string-append "Pattern not found: " pattern))]
          [else
           (set! %evil-pattern (list pattern #t))
           (%evil-global-do cx numbers pattern
                            (trim (list->string (cadr split))))])])]))

;; Opens the file so far along the argument list.
(define (%evil-arg-go cx at)
  (cond
    [(null? %evil-args) (message! cx "The argument list is empty")]
    [(< at 0) (message! cx "There is no file before the first")]
    [(>= at (length %evil-args)) (message! cx "There is no file after the last")]
    [else
     (set! %evil-arg at)
     (%evil-ex-open cx (list-ref %evil-args at) #f)]))

;; :args, which sets the argument list, or says what is in it.
(define (%evil-ex-args cx argument)
  (cond
    [(not (equal? argument ""))
     (set! %evil-args
           (map (lambda (name) (%evil-path cx name))
                (filter (lambda (name) (not (equal? name ""))) (split-many argument " "))))
     (%evil-arg-go cx 0)]
    [(null? %evil-args) (message! cx "The argument list is empty")]
    [else
     (message! cx
               (let loop ([left %evil-args] [at 0] [made (list)])
                 (if (null? left)
                     (string-join (reverse made) " ")
                     (loop (cdr left) (+ at 1)
                           (cons (if (= at %evil-arg)
                                     (string-append "[" (car left) "]")
                                     (car left))
                                 made)))))]))

(define-command "evil-next-file" "evil" "Open the next file of the argument list." "] a"
  (lambda (cx) (%evil-arg-go cx (+ %evil-arg (%evil-count cx)))))
(define-command "evil-previous-file" "evil" "Open the file before in the argument list." "[ a"
  (lambda (cx) (%evil-arg-go cx (- %evil-arg (%evil-count cx)))))
(define-command "evil-first-file" "evil" "Open the first file of the argument list." "[ A"
  (lambda (cx) (%evil-arg-go cx 0)))
(define-command "evil-final-file" "evil" "Open the last file of the argument list." "] A"
  (lambda (cx) (%evil-arg-go cx (max 0 (- (length %evil-args) 1)))))

(define %evil-window-buffer "*command-line*")

(define-major-mode "evil-command-window-mode" "Command lines"
  "Run again a command line or a search entered before, with RET."
  (list "*command-line*"))

;; q:, q/ and q?: what was entered, the latest first.
;; shortcut: a line is chosen, not edited.
(define (%evil-command-window cx kind)
  (define history (if (equal? kind ":") %evil-ex-history %evil-search-history))
  (cond
    [(null? history) (message! cx "Nothing has been entered yet")]
    [else
     (set! %evil-window-kind kind)
     (set-buffer-text! cx %evil-window-buffer (string-join history "\n"))
     (display-buffer cx %evil-window-buffer)]))

(define-command "evil-command-window-run" "evil"
  "Run the line of the command-line window in the buffer shown before."
  "M-x e v i l - c o m m a n d - w i n d o w - r u n RET"
  (lambda (cx)
    (when (equal? (buffer-name cx) %evil-window-buffer)
      (define line (line-at cx (%evil-point cx)))
      (define entered (buffer-substring cx (line-start cx line) (line-end cx line)))
      (unless (equal? entered "")
        (show-previous-buffer! cx)
        (cond
          [(equal? %evil-window-kind ":")
           (set! %evil-ex-last entered)
           (run-command! cx "evil-ex-again")]
          [else
           (set! %evil-pattern (list entered (equal? %evil-window-kind "/")))
           (run-command! cx "evil-search-next")])))))

(define-command "evil-command-window-close" "evil"
  "Leave the command-line window for the buffer shown before."
  "M-x e v i l - c o m m a n d - w i n d o w - c l o s e RET"
  (lambda (cx)
    (when (equal? (buffer-name cx) %evil-window-buffer)
      (show-previous-buffer! cx))))

(bind-key-in "evil-command-window-mode" "RET" "evil-command-window-run")
(bind-key-in "evil-command-window-mode" "q" "evil-command-window-close")

;;; The command line

;; Each command of Vim's that : takes: its name, the shortest way to write it, what
;; its argument names, and what it does.
(define %evil-ex-commands
  (list (list "write" "w" "file" "Save the buffer, or write it to a file.")
        (list "wq" "wq" "file" "Save the buffer and close the window.")
        (list "wqall" "wqa" #f "Save every changed file and leave.")
        (list "wall" "wa" #f "Save every changed file.")
        (list "quit" "q" #f "Close the window, or leave from the last.")
        (list "qall" "qa" #f "Leave Vyne.")
        (list "xit" "x" "file" "Save the buffer if it changed, and close the window.")
        (list "xall" "xa" #f "Save every changed file and leave.")
        (list "update" "up" "file" "Save the buffer if it has changed.")
        (list "saveas" "sav" "file" "Write the buffer to a file, and edit that from now on.")
        (list "edit" "e" "file" "Open a file, or read the buffer's again.")
        (list "buffer" "b" "buffer" "Show a buffer.")
        (list "buffers" "buffers" #f "Choose a buffer.")
        (list "ls" "ls" #f "Choose a buffer.")
        (list "files" "files" #f "Choose a buffer.")
        (list "bnext" "bn" #f "Show the next buffer.")
        (list "bprevious" "bp" #f "Show the buffer before.")
        (list "bdelete" "bd" "buffer" "Close a buffer.")
        (list "split" "sp" "file" "Divide the window, one part above the other.")
        (list "vsplit" "vs" "file" "Divide the window, side by side.")
        (list "close" "clo" #f "Close the window.")
        (list "only" "on" #f "Close the other windows.")
        (list "tabedit" "tabe" "file" "Open a file in a tab.")
        (list "tabnew" "tabnew" "file" "Open a tab, with a file if one is named.")
        (list "tabnext" "tabn" #f "Go to the next tab.")
        (list "tabprevious" "tabp" #f "Go to the tab before.")
        (list "tabclose" "tabc" #f "Close the tab.")
        (list "substitute" "s" #f "Replace what a pattern matches: s/pattern/text/g.")
        (list "delete" "d" #f "Delete lines.")
        (list "yank" "y" #f "Copy lines.")
        (list "join" "j" #f "Join lines.")
        (list "undo" "u" #f "Undo the last change.")
        (list "redo" "red" #f "Make again what was undone.")
        (list "undolist" "undol" #f "List the states of the text, those typed over after an undo too.")
        (list "earlier" "ea" #f "Go back so many states of the text, or so long: :earlier 5m.")
        (list "later" "lat" #f "Go on so many states of the text, or so long: :later 10s.")
        (list "set" "se" "setting" "Change a setting.")
        (list "colorscheme" "colo" "theme" "Draw with a theme.")
        (list "help" "h" "command" "Describe a command.")
        (list "make" "mak" #f "Compile, as make with these arguments.")
        (list "cnext" "cn" #f "Go to the next error.")
        (list "cprevious" "cp" #f "Go to the error before.")
        (list "copen" "cope" #f "Show the output of the last compilation.")
        (list "lopen" "lop" #f "Show the window's location list.")
        (list "lclose" "lcl" #f "Close the location list.")
        (list "lnext" "lne" #f "Go to the next place of the location list.")
        (list "lprevious" "lp" #f "Go to the place before.")
        (list "lfirst" "lfir" #f "Go to the first place.")
        (list "llast" "lla" #f "Go to the last place.")
        (list "ll" "ll" #f "Go to the place of a number: ll 3.")
        (list "lgrep" "lgr" #f "List where a text is in the project.")
        (list "lvimgrep" "lv" #f "As lgrep, with /text/.")
        (list "lbuffer" "lb" #f "List the places this buffer's lines name.")
        (list "ldiagnostics" "ldi" #f "List what is wrong in this buffer.")
        (list "tag" "ta" #f "Go to a tag of the tags file.")
        (list "tselect" "ts" #f "Choose among the places of a tag.")
        (list "tags" "tags" #f "Show the tag stack.")
        (list "tnext" "tn" #f "Go to the next matching tag.")
        (list "tprevious" "tp" #f "Go to the matching tag before.")
        (list "tfirst" "tf" #f "Go to the first matching tag.")
        (list "tlast" "tl" #f "Go to the last matching tag.")
        (list "pop" "po" #f "Go back from the latest tag.")
        (list "pwd" "pw" #f "Say which directory file names are asked in.")
        (list "nohlsearch" "noh" #f "Stop showing what was searched for.")
        (list "marks" "marks" #f "List the capital marks, to go to, rename or take away.")
        (list "delmarks" "delm" #f "Take capital marks away: :delmarks A B.")
        (list "bookmarks" "bookm" #f "List the bookmarks, to go to, rename or take away.")
        (list "read" "r" "file" "Add a file, or with ! what a command prints, after a line.")
        (list "global" "g" #f "Do d, s or normal to the lines a pattern matches: g/old/d.")
        (list "vglobal" "v" #f "As global, to the lines the pattern does not match.")
        (list "normal" "norm" #f "Type keys in normal state, on each line of a range.")
        (list "args" "ar" "file" "Set the argument list to files, or say what is in it.")
        (list "next" "n" #f "Open the next file of the argument list.")
        (list "previous" "prev" #f "Open the file before in the argument list.")
        (list "Next" "N" #f "Open the file before in the argument list.")
        (list "first" "fir" #f "Open the first file of the argument list.")
        (list "last" "la" #f "Open the last file of the argument list.")))

(define (%evil-ex-entry word)
  (define found
    (filter (lambda (entry)
              (and (starts-with? (car entry) word) (starts-with? word (cadr entry))))
            %evil-ex-commands))
  (define exact (filter (lambda (entry) (equal? (cadr entry) word)) found))
  (cond
    [(pair? exact) (car exact)]
    [(pair? found) (car found)]
    [else #f]))

(define %evil-ex-range #f)      ; the lines selected as : was pressed: (list first last)
(define %evil-ex-last #f)       ; the last command line run
(define %evil-substitution #f)  ; the last :s: (list pattern replacement flags)

(define (%evil-letter? c) (not (char=? (char-upcase c) (char-downcase c))))
(define (%evil-numeral? c) (and (%evil-digit? (list->string (list c))) #t))

;; The characters at the front that pass a test, and those after them.
(define (%evil-span characters test)
  (let loop ([left characters] [taken '()])
    (if (and (pair? left) (test (car left)))
        (loop (cdr left) (cons (car left) taken))
        (list (list->string (reverse taken)) left))))

;; An address at the front of a command line: what it says and the characters after
;; it, or #f. It says a number, "." or "$" or a mark, and what is added to that.
(define (%evil-ex-address characters)
  (define (offset base left)
    (let loop ([left left] [add 0])
      (cond
        [(and (pair? left) (or (char=? (car left) #\+) (char=? (car left) #\-)))
         (define sign (if (char=? (car left) #\+) 1 -1))
         (define digits (%evil-span (cdr left) %evil-numeral?))
         (define by (if (equal? (car digits) "") 1 (string->number (car digits))))
         (loop (cadr digits) (+ add (* sign by)))]
        [else (list (list base add) left)])))
  (cond
    [(null? characters) #f]
    [(%evil-numeral? (car characters))
     (define digits (%evil-span characters %evil-numeral?))
     (offset (string->number (car digits)) (cadr digits))]
    [(or (char=? (car characters) #\.) (char=? (car characters) #\$))
     (offset (list->string (list (car characters))) (cdr characters))]
    [(and (char=? (car characters) #\') (pair? (cdr characters)))
     (offset (list->string (list #\' (cadr characters))) (cdr (cdr characters)))]
    [(or (char=? (car characters) #\+) (char=? (car characters) #\-))
     (offset "." characters)]
    [else #f]))

;; The parts of a command line: the range it begins with or #f, the word that names
;; the command, whether ! follows, and what follows that.
(define (%evil-ex-parts line)
  (define characters (string->list (trim-start line)))
  (define (after-colons left)
    (if (and (pair? left) (char=? (car left) #\:)) (after-colons (cdr left)) left))
  (define begun (after-colons characters))
  (define ranged
    (cond
      [(and (pair? begun) (char=? (car begun) #\%))
       (list (list (list 1 0) (list "$" 0)) (cdr begun))]
      [else
       (define first (%evil-ex-address begun))
       (cond
         [(not first) (list #f begun)]
         [(and (pair? (cadr first)) (char=? (car (cadr first)) #\,))
          (define second (%evil-ex-address (cdr (cadr first))))
          (if second
              (list (list (car first) (car second)) (cadr second))
              (list (list (car first) (car first)) (cdr (cadr first))))]
         [else (list (list (car first) (car first)) (cadr first))])]))
  (define named (%evil-span (cadr ranged) %evil-letter?))
  (define word
    (if (and (equal? (car named) "") (pair? (cadr named))
             (member (car (cadr named)) (list #\! #\&)))
        (list->string (list (car (cadr named))))
        (car named)))
  (define left
    (if (equal? word (car named)) (cadr named) (cdr (cadr named))))
  (define forced (and (pair? left) (char=? (car left) #\!) (not (equal? word "!"))))
  (define rest (list->string (if forced (cdr left) left)))
  (list (car ranged) word forced (if (equal? word "!") (trim rest) (trim rest))))

;; The line, from zero, that an address names.
(define (%evil-ex-line cx address)
  (define base (car address))
  (define here (line-at cx (%evil-point cx)))
  (define line
    (cond
      [(number? base) (- base 1)]
      [(equal? base ".") here]
      [(equal? base "$") (%evil-last-line cx)]
      [else
       (define position
         (marker-position cx (%evil-mark-name (substring base 1 (string-length base)))))
       (if position (line-at cx position) here)]))
  (%evil-line-within cx (+ line (cadr address))))

;; The first and last line a command is for: those of its range, those selected as
;; the command line was opened, or else the one given.
(define (%evil-ex-lines cx range otherwise)
  (cond
    [range
     (define first (%evil-ex-line cx (car range)))
     (define last (%evil-ex-line cx (cadr range)))
     (list (min first last) (max first last))]
    [%evil-ex-range %evil-ex-range]
    [else otherwise]))

(define (%evil-here-lines cx)
  (define line (line-at cx (%evil-point cx)))
  (list line line))

;; What stands between delimiters: the text up to the next one and the characters
;; after it. A backslash before the delimiter makes it part of the text.
(define (%evil-delimited characters delimiter)
  (let loop ([left characters] [taken '()])
    (cond
      [(null? left) (list (list->string (reverse taken)) '())]
      [(char=? (car left) delimiter) (list (list->string (reverse taken)) (cdr left))]
      [(and (char=? (car left) #\\) (pair? (cdr left)))
       (loop (cdr (cdr left))
             (if (char=? (cadr left) delimiter)
                 (cons delimiter taken)
                 (cons (cadr left) (cons (car left) taken))))]
      [else (loop (cdr left) (cons (car left) taken))])))

(define (%evil-replace cx lines pattern replacement flags)
  (define first (car lines))
  (define last (cadr lines))
  (define from (line-start cx first))
  (define to (line-end cx last))
  (define chars (string->list flags))
  (define used (if (member #\i chars) (string-append "(?i)" pattern) pattern))
  (define done
    (replace-regexp-lines (buffer-substring cx from to) used replacement
                          (if (member #\g chars) #t #f)))
  (define text (car done))
  (define count (string->number (cadr done)))
  (set! %evil-pattern (list used #t))
  (cond
    [(= count 0) (message! cx (string-append "Pattern not found: " pattern))]
    [else
     (replace! cx from to text)
     (define made (split-many text "\n"))
     (define end (list-ref made (- (length made) 1)))
     ;; To the start of the last line there now is.
     (%evil-go-to cx (+ from (- (text-size cx text) (text-size cx end))))
     (when (> count 1)
       (message! cx (string-append (number->string count) " substitutions")))]))

;; :s, whose argument is what follows the name. With nothing, the last one again.
(define (%evil-ex-substitute cx lines argument again)
  (define characters (string->list argument))
  (define (letters? text)
    (null? (filter (lambda (c) (not (member c (list #\g #\i)))) (string->list text))))
  (cond
    [(and (pair? characters) (not (%evil-letter? (car characters)))
          (not (%evil-numeral? (car characters))) (not (char=? (car characters) #\&)))
     (define delimiter (car characters))
     (define pattern (%evil-delimited (cdr characters) delimiter))
     (define replacement (%evil-delimited (cadr pattern) delimiter))
     (define flags (trim (list->string (cadr replacement))))
     (define wanted
       (cond
         [(not (equal? (car pattern) "")) (car pattern)]
         [%evil-pattern (car %evil-pattern)]
         [else #f]))
     (cond
       [(not (letters? flags)) (message! cx "The flags of :s are g and i")]
       [(not wanted) (message! cx "Nothing has been searched for")]
       [else
        (set! %evil-substitution (list wanted (car replacement) flags))
        (%evil-replace cx lines wanted (car replacement) flags)])]
    [else
     (define flags
       (trim (if (starts-with? argument "&")
                 (substring argument 1 (string-length argument))
                 argument)))
     (cond
       [(not %evil-substitution) (message! cx "Nothing has been replaced yet")]
       [(not (letters? flags)) (message! cx "The flags of :s are g and i")]
       [else
        (%evil-replace cx lines (car %evil-substitution) (cadr %evil-substitution)
                       (if (or again (starts-with? argument "&"))
                           (string-append (list-ref %evil-substitution 2) flags)
                           flags))])]))

(define (%evil-unsaved cx)
  (%unsaved cx (map (lambda (name) (buffer-id cx name)) (buffer-names cx))))

(define (%evil-last-window? cx) (null? (cdr (window-ids cx))))

(define (%evil-quit cx forced)
  (define here (buffer-id cx (buffer-name cx)))
  (cond
    [(not (%evil-last-window? cx)) (delete-window! cx)]
    [(and (not forced) (pair? (%evil-unsaved cx)))
     (message! cx "No write since last change (add ! to override)")]
    [else (disconnect! cx)]))

;; Closes the window of a buffer that is saved, or being left as it is.
(define (%evil-close-saved cx)
  (define id (buffer-id cx (buffer-name cx)))
  (cond
    [(not (%evil-last-window? cx)) (delete-window! cx)]
    [(pair? (filter (lambda (other) (not (equal? other id))) (%evil-unsaved cx)))
     (message! cx "Other buffers have unsaved changes (:wqa saves them)")]
    [else (disconnect! cx)]))

;; The buffer whose window closes once it is written: (list buffer keys-typed).
(define %evil-closing #f)

;; Saves, then closes the window. The closing waits for the file to be written, so
;; that a save that fails or asks something leaves the window. A key typed meanwhile
;; gives the closing up.
(define (%evil-write-quit cx)
  (define id (buffer-id cx (buffer-name cx)))
  (cond
    [(not (buffer-modified? cx id)) (%evil-close-saved cx)]
    [(not (buffer-file cx id)) (message! cx "No file name")]
    [else
     (set! %evil-closing (list id (key-count cx)))
     (save! cx)]))

(add-hook! "file-saved-hook" "evil-close"
           (lambda (cx)
             (define waiting %evil-closing)
             (when (and waiting (equal? (car waiting) (buffer-id cx (buffer-name cx))))
               (set! %evil-closing #f)
               (when (= (cadr waiting) (key-count cx))
                 (%evil-close-saved cx)))))

(define (%evil-write cx argument forced)
  (cond
    [(not (equal? argument ""))
     (define path (%evil-path cx argument))
     (if forced
         (write-file-anyway! cx path)
         (write-file! cx path "write-file"))]
    [(not (buffer-file cx (buffer-id cx (buffer-name cx)))) (message! cx "No file name")]
    [forced (save-anyway! cx)]
    [else (save! cx)]))

;; The buffer a name or number names: the one of the name, or the only one that
;; holds it, or #f.
(define (%evil-buffer-named cx text)
  (define names (buffer-names cx))
  (define holding (filter (lambda (name) (string-contains? name text)) names))
  (define number (string->number text))
  (cond
    [(member text names) text]
    [(and number (> number 0) (<= number (length names))) (list-ref names (- number 1))]
    [(and (pair? holding) (null? (cdr holding))) (car holding)]
    [else #f]))

(define (%evil-ex-buffer cx argument)
  (define name (and (not (equal? argument "")) (%evil-buffer-named cx argument)))
  (cond
    [(equal? argument "") (run-command! cx "switch-to-buffer")]
    [name (display-buffer cx name)]
    [else (message! cx (string-append "No buffer matches " argument))]))

(define (%evil-ex-delete-buffer cx argument forced)
  (define name
    (if (equal? argument "") (buffer-name cx) (%evil-buffer-named cx argument)))
  (define id (and name (buffer-id cx name)))
  (cond
    [(not id) (message! cx (string-append "No buffer matches " argument))]
    [forced (discard-buffer! cx id (buffer-version cx id))]
    [else (%kill-buffer cx id)]))

;; What Vim calls settings of Vyne's: each name, then the setting and the values that
;; the name alone and the name after no give it.
(define %evil-options
  (list (list (list "number" "nu") 'line-numbers 'absolute 'off)
        (list (list "relativenumber" "rnu") 'line-numbers 'relative 'absolute)
        (list (list "wrap") 'wrap #t #f)
        (list (list "list") 'show-whitespace #t #f)
        (list (list "cursorline" "cul") 'cursorline 'row 'off)
        (list (list "tabstop" "ts") 'tab-width #f #f)
        (list (list "shiftwidth" "sw") 'indent-unit #f #f)
        (list (list "scrolloff" "so") 'scroll-margin #f #f)))

(define (%evil-option name)
  (define found
    (filter (lambda (option) (member name (car option))) %evil-options))
  (cond
    [(pair? found) (car found)]
    [(member name (setting-names)) (list (list name) (string->symbol name) #t #f)]
    [else #f]))

(define (%evil-set-one cx text)
  (define parts (split-many text "="))
  (define asked (car parts))
  (define query (ends-with? asked "?"))
  (define bare (if query (substring asked 0 (- (string-length asked) 1)) asked))
  (define plain (%evil-option bare))
  (define negated
    (and (not plain) (starts-with? bare "no")
         (%evil-option (substring bare 2 (string-length bare)))))
  (define option (or plain negated))
  (cond
    [(not option) (message! cx (string-append "Unknown setting: " bare))]
    [query
     (message! cx (string-append bare " = " (to-string (setting (cadr option)))))]
    [(pair? (cdr parts))
     (define value (string-join (cdr parts) "="))
     (define number (string->number value))
     (set-setting! (cadr option)
                   (cond
                     [(and (equal? (cadr option) 'indent-unit) number)
                      (%evil-repeated number " ")]
                     [number number]
                     [(member value (list "true" "#t")) #t]
                     [(member value (list "false" "#f")) #f]
                     [(symbol? (setting (cadr option))) (string->symbol value)]
                     [else value]))]
    [negated (set-setting! (cadr option) (list-ref option 3))]
    [(boolean? (setting (cadr option))) (set-setting! (cadr option) #t)]
    [(member (list-ref option 2) (list #t #f))
     (message! cx (string-append bare " = " (to-string (setting (cadr option)))))]
    [else (set-setting! (cadr option) (list-ref option 2))]))

(define (%evil-ex-theme cx name)
  (cond
    [(equal? name "") (run-command! cx "load-theme")]
    [(member name (theme-names))
     (define look (car (hash-ref %themes name)))
     (set-setting! (if (equal? look "light") 'theme-light 'theme-dark) name)]
    [else (message! cx (string-append "No theme named " name))]))

(define (%evil-ex-help cx topic)
  (define page (and (not (equal? topic "")) (%command-page cx topic)))
  (cond
    [(equal? topic "") (run-command! cx "describe-bindings")]
    [page (show-documentation! cx page)]
    [else (message! cx (string-append "There is no command " topic))]))

(define (%evil-ex-lines-command cx lines operator)
  (%evil-apply cx operator (line-start cx (car lines)) (line-start cx (cadr lines)) #t #f))

(define (%evil-ex-open cx argument split)
  (when split (split-window! cx split))
  (unless (equal? argument "")
    (%evil-leaving cx)
    (open-file! cx (%evil-path cx argument))))

;; Does what a command of the table says.
;;; Location lists and the tag stack

;; Vim keeps one list a window: window number -> (list items index). An item is a place
;; as a language server's answers give one: file, line from one, column, text.
(define %evil-loclists (hash))
;; The window whose list the buffer of the list shows.
(define %evil-loclist-owner #f)
(define %evil-loclist-buffer "*location list*")

(define-major-mode "location-list-mode" "Locations"
  "Show this buffer as a list of places, gone to with RET."
  (list "*location list*"))

(define (%evil-loclist-window cx)
  (if (and (equal? (buffer-name cx) %evil-loclist-buffer) %evil-loclist-owner)
      %evil-loclist-owner
      (current-window cx)))

(define (%evil-loclist cx) (hash-try-get %evil-loclists (%evil-loclist-window cx)))

(define (%evil-loclist-show cx)
  (define kept (%evil-loclist cx))
  (cond
    [(not kept) (message! cx "No location list")]
    [else
     (set! %evil-loclist-owner (%evil-loclist-window cx))
     (set! %line-clicks (hash-insert %line-clicks %evil-loclist-buffer %evil-loclist-click))
     (set-buffer-text! cx %evil-loclist-buffer
                       (string-join (map (lambda (item) (%place-label cx item)) (car kept)) "\n"))
     (display-buffer cx %evil-loclist-buffer)]))

;; Goes to the item of an index, which the list then counts from.
(define (%evil-loclist-go cx index)
  (define kept (%evil-loclist cx))
  (cond
    [(not kept) (message! cx "No location list")]
    [(or (< index 0) (>= index (length (car kept)))) (message! cx "No more items")]
    [else
     (define items (car kept))
     (define item (list-ref items index))
     (set! %evil-loclists
           (hash-insert %evil-loclists (%evil-loclist-window cx) (list items index)))
     (%evil-leaving cx)
     (when (equal? (buffer-name cx) %evil-loclist-buffer) (use-other-window! cx))
     (%go-to-found cx item)
     (message! cx (string-append "(" (number->string (+ index 1)) " of "
                                 (number->string (length items)) ") " (list-ref item 3)))]))

(define (%evil-loclist-step cx by)
  (define kept (%evil-loclist cx))
  (if kept
      (%evil-loclist-go cx (+ (cadr kept) by))
      (message! cx "No location list")))

(define (%evil-loclist-last cx)
  (define kept (%evil-loclist cx))
  (%evil-loclist-go cx (if kept (- (length (car kept)) 1) 0)))

;; A list for this window; then goes to its first item, or shows it.
(define (%evil-loclist-fill cx items show)
  (cond
    [(null? items) (message! cx "Nothing found")]
    [else
     (set! %evil-loclists
           (hash-insert %evil-loclists (%evil-loclist-window cx) (list items -1)))
     (if show (%evil-loclist-show cx) (%evil-loclist-go cx 0))]))

(define (%evil-loclist-click cx data)
  (%evil-loclist-go cx (if (null? data)
                           (line-at cx (%evil-point cx))
                           (string->number (car data)))))

(define-command "evil-location-open" "evil"
  "Go to the place the line of the location list names." "M-x e v i l - l o c a t i o n - o p e n RET"
  (lambda (cx)
    (if (equal? (buffer-name cx) %evil-loclist-buffer)
        (%evil-loclist-click cx (list))
        (message! cx "This is for the location list"))))

(define-command "evil-location-next" "evil" "Go to the next place of the window's location list."
  "] l"
  (lambda (cx) (%evil-loclist-step cx (%evil-count cx))))
(define-command "evil-location-previous" "evil"
  "Go to the place before in the window's location list." "[ l"
  (lambda (cx) (%evil-loclist-step cx (- (%evil-count cx)))))
(define-command "evil-location-first" "evil" "Go to the first place of the window's location list."
  "[ L"
  (lambda (cx) (%evil-loclist-go cx 0)))
(define-command "evil-location-last" "evil" "Go to the last place of the window's location list."
  "] L"
  (lambda (cx) (%evil-loclist-last cx)))

(define (%evil-loclist-close cx)
  (define shown
    (filter (lambda (window) (equal? (window-buffer cx window) %evil-loclist-buffer))
            (window-ids cx)))
  (cond
    [(null? shown) (message! cx "The location list is not shown")]
    [else (select-window! cx (car shown)) (run-command! cx "quit-window")]))

;; The places a search of the project finds, as :lgrep's list.
(define (%evil-loclist-grep cx text)
  (define root (project-directory cx))
  (define root/ (if (ends-with? root "/") root (string-append root "/")))
  (%evil-loclist-fill
   cx
   (map (lambda (hit)
          (list (string-append root/ (list-ref hit 0))
                (string->number (list-ref hit 1))
                (string->number (list-ref hit 2))
                (trim-start (list-ref hit 4))))
        (%project-grep root text (list) 1000))
   #f))

;; The places the lines of this buffer name, as a compilation's output does.
(define (%evil-loclist-from-buffer cx)
  (define name (buffer-name cx))
  (define ran (%compiled-in name))
  (define directory (if ran (cadr ran) (buffer-directory cx)))
  (%evil-loclist-fill
   cx
   (map (lambda (place)
          (define within
            (%compile-join directory (if (> (length place) 4) (list-ref place 4) "")))
          (define column (string->number (list-ref place 3)))
          (list (%compile-join within (cadr place))
                (string->number (list-ref place 2))
                (if column (max 0 (- column 1)) 0)
                (string-append (cadr place) ":" (list-ref place 2))))
        (%compile-places-of cx name))
   #t))

(define (%evil-loclist-diagnostics cx)
  (define file (buffer-path cx))
  (if file
      (%evil-loclist-fill
       cx
       (map (lambda (one)
              (define line (line-at cx (car one)))
              (list file (+ line 1) (- (car one) (line-start cx line)) (%diagnostic-line one)))
            (diagnostics cx))
       #t)
      (message! cx "This buffer has no file")))

;; The tag stack: (list name place) for each jump, the latest first; and the matches of
;; the name last looked up, with which of them is shown.
(define %evil-tag-stack (list))
(define %evil-tag-matches (list))
(define %evil-tag-at 0)
(define %evil-tag-asked "")

;; The word the cursor is on, or #f.
(define (%evil-word-here cx)
  (define point (%evil-point cx))
  (and (< point (buffer-size cx))
       (%evil-word-char? (%evil-char cx point))
       (let ([run (%evil-run cx point #f)])
         (buffer-substring cx (car run) (cadr run)))))

(define (%evil-tags-of cx name)
  (map (lambda (one) (list (car one) (string->number (cadr one)) 0 (caddr one)))
       (%tags (buffer-directory cx) name)))

(define (%evil-tag-show cx at)
  (cond
    [(null? %evil-tag-matches) (message! cx "No tag has been looked up")]
    [(< at 0) (message! cx "At the first matching tag")]
    [(>= at (length %evil-tag-matches)) (message! cx "There is no further matching tag")]
    [else
     (set! %evil-tag-at at)
     (%go-to-found cx (list-ref %evil-tag-matches at))
     (when (> (length %evil-tag-matches) 1)
       (message! cx (string-append "Tag " (number->string (+ at 1)) " of "
                                   (number->string (length %evil-tag-matches)))))]))

;; Remembers where the cursor is for C-t, then shows the first of a name's places.
(define (%evil-tag-take cx name places)
  (cond
    [(null? places) (message! cx (string-append "Tag not found: " name))]
    [else
     (%evil-leaving cx)
     (set! %evil-tag-stack (%first-of (cons (list name (%evil-here cx)) %evil-tag-stack) 100))
     (set! %evil-tag-matches places)
     (%evil-tag-show cx 0)]))

(define-command "evil-tag-jump" "evil"
  "Go to the definition of what is at the cursor, as the language server says or a tags file does, and keep where you were for C-t."
  "i a ESC C-]"
  (lambda (cx)
    (define name (or (%evil-word-here cx) ""))
    (cond
      [(language-server-buffer? cx)
       (set! %evil-tag-asked name)
       (ask-language-server! cx "definition" "evil-tag-answered")]
      [(equal? name "") (message! cx "No word at the cursor")]
      [else
       (define places (%evil-tags-of cx name))
       (cond
         [(pair? places) (%evil-tag-take cx name places)]
         [else
          (set! %evil-tag-stack (cons (list name (%evil-here cx)) %evil-tag-stack))
          (%evil-definition cx "go-to-definition")])])))

(define-command "evil-tag-answered" "evil" "Go to what a language server answered C-] with."
  "M-x e v i l - t a g - a n s w e r e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (if (null? data)
        (message! cx "This is for C-]")
        (%evil-tag-take cx %evil-tag-asked (%places (cdr data))))))

(define-command "evil-tag-pop" "evil" "Go back to where the latest tag was jumped to from."
  "i a ESC C-t"
  (lambda (cx)
    (cond
      [(null? %evil-tag-stack) (message! cx "At bottom of tag stack")]
      [else
       (define place (cadr (car %evil-tag-stack)))
       (set! %evil-tag-stack (cdr %evil-tag-stack))
       (%evil-go-place cx place)])))

(define-command "evil-tag-next" "evil" "Go to the next place that matches the latest tag." "] t"
  (lambda (cx) (%evil-tag-show cx (+ %evil-tag-at (%evil-count cx)))))
(define-command "evil-tag-previous" "evil" "Go to the place before that matches the latest tag."
  "[ t"
  (lambda (cx) (%evil-tag-show cx (- %evil-tag-at (%evil-count cx)))))
(define-command "evil-tag-first" "evil" "Go to the first place that matches the latest tag." "[ T"
  (lambda (cx) (%evil-tag-show cx 0)))
(define-command "evil-tag-last" "evil" "Go to the last place that matches the latest tag." "] T"
  (lambda (cx) (%evil-tag-show cx (- (length %evil-tag-matches) 1))))

(define-command "evil-tag-choose" "evil" "Choose among the places that match a tag."
  "M-x e v i l - t a g - c h o o s e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define places (%places (command-data cx)))
    (define chosen
      (filter (lambda (place) (equal? (%place-label cx place) answer)) places))
    (if (null? chosen)
        (message! cx "Give a tag's name, as in :tselect main")
        (%evil-tag-take cx %evil-tag-asked (cons (car chosen)
                                  (filter (lambda (one) (not (equal? one (car chosen)))) places))))))

(define (%evil-tag-select cx name)
  (define places (%evil-tags-of cx name))
  (cond
    [(null? places) (message! cx (string-append "Tag not found: " name))]
    [else
     (set! %evil-tag-asked name)
     (prompt-with-data!
      cx "Tag: " "evil-tag-choose"
      (map (lambda (place) (%place-label cx place)) places)
      (let loop ([left places])
        (if (null? left)
            (list)
            (append (list (list-ref (car left) 0)
                          (number->string (list-ref (car left) 1))
                          "0"
                          (list-ref (car left) 3))
                    (loop (cdr left))))))]))

(define (%evil-tag-list cx)
  (cond
    [(null? %evil-tag-stack) (message! cx "The tag stack is empty")]
    [else
     (set-buffer-text!
      cx "*tags*"
      (string-join
       (let loop ([left (reverse %evil-tag-stack)] [number 1])
         (if (null? left)
             (list)
             (cons (string-append (number->string number) "  " (car (car left))
                                  "  from " (car (cadr (car left))))
                   (loop (cdr left) (+ number 1)))))
       "\n"))
     (display-buffer cx "*tags*")]))

;; The text between the slashes of :lvimgrep /text/, or the argument as it is.
(define (%evil-unslashed text)
  (if (and (> (string-length text) 2) (starts-with? text "/") (ends-with? text "/"))
      (substring text 1 (- (string-length text) 1))
      text))

(define (%evil-ex-places cx name argument)
  (define (wanted run)
    (if (equal? argument "")
        (message! cx (string-append "Give it something, as in :" name " main"))
        (run)))
  (cond
    [(equal? name "lopen") (%evil-loclist-show cx)]
    [(equal? name "lclose") (%evil-loclist-close cx)]
    [(equal? name "lnext") (%evil-loclist-step cx 1)]
    [(equal? name "lprevious") (%evil-loclist-step cx -1)]
    [(equal? name "lfirst") (%evil-loclist-go cx 0)]
    [(equal? name "llast") (%evil-loclist-last cx)]
    [(equal? name "ll")
     (define number (string->number argument))
     (define kept (%evil-loclist cx))
     (%evil-loclist-go cx (cond [number (- number 1)]
                                [kept (max 0 (cadr kept))]
                                [else 0]))]
    [(member name (list "lgrep" "lvimgrep"))
     (wanted (lambda () (%evil-loclist-grep cx (%evil-unslashed argument))))]
    [(equal? name "lbuffer") (%evil-loclist-from-buffer cx)]
    [(equal? name "ldiagnostics") (%evil-loclist-diagnostics cx)]
    [(equal? name "tag")
     (wanted (lambda () (%evil-tag-take cx argument (%evil-tags-of cx argument))))]
    [(equal? name "tselect") (wanted (lambda () (%evil-tag-select cx argument)))]
    [(equal? name "tags") (%evil-tag-list cx)]
    [(equal? name "tnext") (%evil-tag-show cx (+ %evil-tag-at 1))]
    [(equal? name "tprevious") (%evil-tag-show cx (- %evil-tag-at 1))]
    [(equal? name "tfirst") (%evil-tag-show cx 0)]
    [(equal? name "tlast") (%evil-tag-show cx (- (length %evil-tag-matches) 1))]
    [(equal? name "pop") (run-command! cx "evil-tag-pop")]))

(define %evil-place-commands
  (list "lopen" "lclose" "lnext" "lprevious" "lfirst" "llast" "ll" "lgrep" "lvimgrep" "lbuffer"
        "ldiagnostics" "tag" "tselect" "tags" "tnext" "tprevious" "tfirst" "tlast" "pop"))

;; :earlier and :later: so many states, or with s, m, h or d after the number so long.
(define (%evil-ex-time cx argument way)
  (define said (trim argument))
  (define last (if (equal? said "") "" (substring said (- (string-length said) 1) (string-length said))))
  (define unit (assoc last (list (list "s" 1) (list "m" 60) (list "h" 3600) (list "d" 86400))))
  (define number
    (string->number (if unit (substring said 0 (- (string-length said) 1)) (if (equal? said "") "1" said))))
  (cond
    [(not (and number (integer? number) (exact? number)))
     (message! cx "Give a number of states, or a time such as 10s, 5m, 2h or 1d")]
    [unit (undo-to! cx "seconds" (* way number (cadr unit)))]
    [else (undo-to! cx "steps" (* way number))]))

(define (%evil-ex-do cx name range forced argument)
  (define (lines) (%evil-ex-lines cx range (%evil-here-lines cx)))
  (cond
    [(equal? name "write") (%evil-write cx argument forced)]
    [(or (equal? name "wq") (equal? name "xit"))
     (if (equal? argument "")
         (%evil-write-quit cx)
         (%evil-write cx argument forced))]
    [(or (equal? name "wqall") (equal? name "xall"))
     ;; shortcut: leaves without waiting for the writes. One that fails leaves its
     ;; buffer unsaved in the server; wait for them if that proves to be missed.
     (for-each (lambda (id) (save-buffer-by-id! cx id)) (%evil-unsaved cx))
     (disconnect! cx)]
    [(equal? name "wall")
     (for-each (lambda (id) (save-buffer-by-id! cx id)) (%evil-unsaved cx))]
    [(equal? name "update")
     (when (or (not (equal? argument ""))
               (buffer-modified? cx (buffer-id cx (buffer-name cx))))
       (%evil-write cx argument forced))]
    [(equal? name "saveas")
     (if (equal? argument "")
         (message! cx "No file name")
         (%evil-write cx argument forced))]
    [(equal? name "pwd") (message! cx (default-directory cx))]
    [(equal? name "marks") (%show-bookmark-list! cx "evil-marks")]
    [(equal? name "delmarks") (%evil-ex-delete-marks cx argument)]
    [(equal? name "bookmarks") (%show-bookmark-list! cx "bookmarks")]
    [(member name %evil-place-commands) (%evil-ex-places cx name argument)]
    [(equal? name "copen")
     (if (buffer-id cx %compile-last)
         (display-buffer cx %compile-last)
         (message! cx "Nothing has been compiled"))]
    [(equal? name "quit") (%evil-quit cx forced)]
    [(equal? name "qall")
     (if (and (not forced) (pair? (%evil-unsaved cx)))
         (message! cx "No write since last change (add ! to override)")
         (disconnect! cx))]
    [(equal? name "edit")
     (cond
       [(not (equal? argument "")) (%evil-ex-open cx argument #f)]
       [forced (revert! cx)]
       [else (run-command! cx "revert-buffer")])]
    [(equal? name "buffer") (%evil-ex-buffer cx argument)]
    [(member name (list "buffers" "ls" "files")) (run-command! cx "switch-to-buffer")]
    [(equal? name "bnext") (run-command! cx "next-buffer")]
    [(equal? name "bprevious") (run-command! cx "previous-buffer")]
    [(equal? name "bdelete") (%evil-ex-delete-buffer cx argument forced)]
    [(equal? name "split") (%evil-ex-open cx argument "below")]
    [(equal? name "vsplit") (%evil-ex-open cx argument "right")]
    [(equal? name "close") (delete-window! cx)]
    [(equal? name "only") (delete-other-windows! cx)]
    [(member name (list "tabedit" "tabnew"))
     (if (equal? argument "")
         (run-command! cx "find-file")
         (%evil-ex-open cx argument #f))]
    [(equal? name "tabnext") (run-command! cx "tab-next")]
    [(equal? name "tabprevious") (run-command! cx "tab-previous")]
    [(equal? name "tabclose") (run-command! cx "tab-close")]
    [(equal? name "substitute") (%evil-ex-substitute cx (lines) argument #f)]
    [(equal? name "delete") (%evil-ex-lines-command cx (lines) "delete")]
    [(equal? name "yank") (%evil-ex-lines-command cx (lines) "yank")]
    [(equal? name "join")
     (define chosen (lines))
     (%evil-join-lines cx (car chosen)
                       (%evil-line-within cx (max (cadr chosen) (+ (car chosen) 1)))
                       #t #f)]
    [(equal? name "undo") (undo! cx)]
    [(equal? name "redo") (redo! cx)]
    [(equal? name "undolist") (run-command! cx "undo-history")]
    [(equal? name "earlier") (%evil-ex-time cx argument -1)]
    [(equal? name "later") (%evil-ex-time cx argument 1)]
    [(equal? name "set")
     (if (equal? argument "")
         (message! cx "Give the setting's name, as in :set nonumber")
         (for-each (lambda (one) (%evil-set-one cx one))
                   (filter (lambda (one) (not (equal? one ""))) (split-many argument " "))))]
    [(equal? name "colorscheme") (%evil-ex-theme cx argument)]
    [(equal? name "help") (%evil-ex-help cx argument)]
    [(equal? name "make")
     (run-compilation! cx (trim (string-append "make " argument))
                       (project-directory cx))]
    [(equal? name "cnext") (run-command! cx "next-error")]
    [(equal? name "cprevious") (run-command! cx "previous-error")]
    [(equal? name "read")
     ;; Line 0 is before the first.
     (define line
       (if (and range (equal? (cadr range) (list 0 0))) -1 (cadr (lines))))
     (%evil-ex-read cx line argument forced)]
    [(member name (list "global" "vglobal"))
     (%evil-ex-global cx (%evil-ex-lines cx range (list 0 (%evil-last-line cx))) argument
                      (or forced (equal? name "vglobal")))]
    [(equal? name "normal") (%evil-ex-normal cx range argument)]
    [(equal? name "args") (%evil-ex-args cx argument)]
    [(equal? name "next") (%evil-arg-go cx (+ %evil-arg 1))]
    [(member name (list "previous" "Next")) (%evil-arg-go cx (- %evil-arg 1))]
    [(equal? name "first") (%evil-arg-go cx 0)]
    [(equal? name "last") (%evil-arg-go cx (max 0 (- (length %evil-args) 1)))]
    [else void]))

;; The command of Vyne's a command line names, or #f.
(define (%evil-ex-named line commands)
  (define word (car (split-many (trim line) " ")))
  (and (member word commands) word))

;; Runs a command line.
(define (%evil-ex-command cx name)
  (when %evil-ex-range
    ;; The cursor at the start, where Vim leaves it.
    (select! cx
             (list (list (line-end cx (cadr %evil-ex-range))
                         (line-start cx (car %evil-ex-range))))
             0))
  (run-command! cx name))

(define (%evil-ex-run cx line)
  (define parts (%evil-ex-parts line))
  (define range (list-ref parts 0))
  (define word (list-ref parts 1))
  (define forced (list-ref parts 2))
  (define argument (list-ref parts 3))
  (define named (%evil-ex-named line (map car (command-list cx))))
  (define entry (%evil-ex-entry word))
  (cond
    [(equal? (trim line) "") void]
    ;; A name with a - is Vyne's, whatever it begins as.
    [(and named (string-contains? named "-")) (%evil-ex-command cx named)]
    ;; With a range, :! runs those lines through the command.
    [(and (equal? word "!") (or range %evil-ex-range))
     (%evil-filter cx (%evil-ex-lines cx range (%evil-here-lines cx)) argument)]
    [(equal? word "!")
     (run-compilation! cx argument (project-directory cx))]
    [(equal? word "&")
     (%evil-ex-substitute cx (%evil-ex-lines cx range (%evil-here-lines cx)) argument #f)]
    [(and (equal? word "") (equal? argument "") (or range %evil-ex-range))
     (define lines (%evil-ex-lines cx range (%evil-here-lines cx)))
     (%evil-leaving cx)
     (%evil-go-to cx (%evil-first-nonblank cx (cadr lines)))]
    [entry (%evil-ex-do cx (car entry) range forced argument)]
    [named (%evil-ex-command cx named)]
    [else (message! cx (string-append "Not an editor command: " (trim line)))])
  (set! %evil-ex-range #f))

;; The files whose path begins as typed, as it would be typed on.
(define (%evil-ex-files directory typed)
  (define parts (split-many typed "/"))
  (define start (list-ref parts (- (length parts) 1)))
  (define before
    (substring typed 0 (- (string-length typed) (string-length start))))
  (define where
    (cond
      [(starts-with? before "/") before]
      [else (string-append directory before)]))
  (with-handler
   (lambda (_) (list))
   (let* ([listing (car (list-directory where))]
          [entries (listing-entries listing)])
     (%forget-listing listing)
     (%first-of
      (map (lambda (entry)
             (define kind (cadr entry))
             (define name (car entry))
             (list (string-append before name (if (equal? kind "directory") "/" "")) kind))
           (filter (lambda (entry)
                     (and (starts-with? (car entry) start)
                          (or (starts-with? start ".") (not (starts-with? (car entry) ".")))))
                   entries))
      200))))

;; What may come after the command of a line, each with a note: a list of what to
;; write and the note.
(define (%evil-ex-arguments entry typed commands buffers directory)
  (define kind (list-ref entry 2))
  (define (beginning names note)
    (map (lambda (name) (list name note))
         (%first-of (filter (lambda (name) (starts-with? name typed)) names) 200)))
  (cond
    [(equal? kind "file") (%evil-ex-files directory typed)]
    [(equal? kind "buffer") (beginning buffers "buffer")]
    [(equal? kind "setting")
     (beginning (sort (append (map (lambda (option) (car (car option))) %evil-options)
                              (setting-names))
                      string<?)
                "setting")]
    [(equal? kind "theme") (beginning (theme-names) "theme")]
    [(equal? kind "command") (beginning (map car commands) "command")]
    [else (list)]))

;; What the command line offers for what is typed: the line itself first if it can be
;; run, so that RET runs what was typed, and what it may go on to.
(define (%evil-ex-candidates input commands buffers directory)
  (define parts (%evil-ex-parts input))
  (define word (list-ref parts 1))
  (define argument (list-ref parts 3))
  (define entry (%evil-ex-entry word))
  (define named (%evil-ex-named input (map car commands)))
  (define spaced (string-contains? (trim-start input) " "))
  (define (about name)
    (define found (assoc name commands))
    (if found (cadr found) ""))
  (define offered
    (cond
      [(equal? (trim input) "")
       (map (lambda (entry) (list (car entry) (list-ref entry 3) "command")) %evil-ex-commands)]
      ;; What is after the last space is completed.
      [spaced
       (cond
         [entry
          (define words (split-many input " "))
          (define typed (list-ref words (- (length words) 1)))
          (define head (substring input 0 (- (string-length input) (string-length typed))))
          (map (lambda (found) (list (string-append head (car found)) (cadr found)))
               (%evil-ex-arguments entry typed commands buffers directory))]
         [else (list)])]
      [(equal? word "") (list)]
      [else
       ;; The command's name, after any range it begins with.
       (define typed (trim-start input))
       (define head (substring typed 0 (max 0 (- (string-length typed) (string-length word)))))
       (define ours
         (if (ends-with? typed word)
             (map (lambda (entry)
                    (list (string-append head (car entry)) (list-ref entry 3) "command"))
                  (filter (lambda (entry) (starts-with? (car entry) word)) %evil-ex-commands))
             (list)))
       ;; Vyne's commands, as M-x has them: those that begin as typed, then those
       ;; that hold it.
       (define (matching test)
         (filter (lambda (command)
                   (and (test (car command)) (not (%evil-ex-entry (car command)))))
                 commands))
       (define begun (matching (lambda (name) (starts-with? name typed))))
       (define holding
         (matching (lambda (name)
                     (and (string-contains? name typed) (not (starts-with? name typed))))))
       (define theirs
         (map (lambda (command) (list (car command) (cadr command) "command"))
              (%first-of (append begun holding) 100)))
       (append ours theirs)]))
  (define runs
    (or (equal? (trim input) "")
        named
        entry
        (member word (list "!" "&"))
        (and (equal? word "") (list-ref parts 0))))
  (define others (filter (lambda (found) (not (equal? (car found) input))) offered))
  (define own
    (list input
          (cond
            [(equal? (trim input) "") ""]
            [(and named (string-contains? named "-")) (about named)]
            [entry (list-ref entry 3)]
            [named (about named)]
            [else ""])))
  (cond
    [(or runs (null? others)) (cons own others)]
    [else (append others (list own))]))

(define %evil-ex-offering #f) ; what finds the open command line's candidates

(define (%evil-ex-source cx)
  (define commands (command-list cx))
  (define buffers (buffer-names cx))
  (define directory (default-directory cx))
  (lambda (input) (%evil-ex-candidates input commands buffers directory)))

(define-command "evil-ex" "evil"
  "Type a command line, as after : in Vim, with what it may be offered as you type."
  ": n o h RET"
  (lambda (cx)
    (define line (prompt-answer cx))
    (cond
      [line
       (unless (equal? (trim line) "")
         (set! %evil-ex-last line)
         (set! %evil-ex-history (%evil-remembering line %evil-ex-history)))
       (%evil-ex-run cx line)]
      [else
       (define visual (equal? (%evil-state cx) "evil-visual-mode"))
       (cond
         [visual
          (define chosen (%evil-selected cx))
          (set! %evil-ex-range
                (list (line-at cx (car chosen))
                      (line-at cx (%evil-selected-last cx chosen))))
          (%evil-leave cx)]
         [else (set! %evil-ex-range #f)])
       (set! %evil-ex-offering (%evil-ex-source cx))
       (prompt! cx (if visual ":'<,'>" ":") "evil-ex" %evil-ex-offering)
       (set-history-order! cx #f)
       ;; A line typed and entered before anything is offered is run as it is.
       (accept-any-input! cx)])))

(define-command "evil-ex-again" "evil" "Run the last command line again."
  "M-x e v i l - e x - a g a i n RET"
  (lambda (cx)
    ;; Not the lines selected for a command line that was given up.
    (set! %evil-ex-range #f)
    (if %evil-ex-last
        (%evil-ex-run cx %evil-ex-last)
        (message! cx "No command line has been run"))))

(define-command "evil-substitute-again" "evil" "Replace on this line what was last replaced."
  "i a a ESC : s / a / b RET &"
  (lambda (cx) (%evil-ex-substitute cx (%evil-here-lines cx) "" #t)))
(define-command "evil-substitute-everywhere" "evil"
  "Replace on every line what was last replaced." "i a a ESC : s / a / b RET g &"
  (lambda (cx) (%evil-ex-substitute cx (list 0 (%evil-last-line cx)) "" #t)))

(define-command "evil-last-buffer" "evil" "Show the buffer this window showed before."
  "C-^"
  (lambda (cx) (show-previous-buffer! cx)))

(define-command "evil-write-quit" "evil" "Save the buffer if it changed, and close the window."
  "Z Z"
  (lambda (cx) (%evil-write-quit cx)))
(define-command "evil-quit-without-saving" "evil" "Close the window without saving." "Z Q"
  (lambda (cx) (%evil-quit cx #t)))
(define-command "evil-window-quit" "evil" "Close the window, or leave from the last."
  "C-w v C-w q"
  (lambda (cx) (%evil-quit cx #f)))

;; The keys of the command line, beside those of every prompt.

(define (%evil-prompt-text cx) (buffer-substring cx 0 (buffer-size cx)))

(define-command "evil-ex-complete" "evil"
  "Write on the command line what is offered next after what is there."
  ": w r TAB C-g"
  (lambda (cx)
    (define at (prompt-selected cx))
    (define input (%evil-prompt-text cx))
    ;; A candidate the user has moved to is taken as it is shown. Otherwise they are
    ;; found anew, as those shown may be for what was typed before.
    (define moved (and at (> at 0)))
    (define candidates
      (cond
        [moved (or (prompt-candidates cx) (list))]
        [%evil-ex-offering (map car (%evil-ex-offering input))]
        [else (list)]))
    (define chosen (and moved (< at (length candidates)) (list-ref candidates at)))
    (define others (filter (lambda (one) (not (equal? one input))) candidates))
    (define taken
      (cond
        [(and chosen (not (equal? chosen input))) chosen]
        [(pair? others) (car others)]
        [else #f]))
    (when taken
      (define entry (%evil-ex-entry taken))
      (replace! cx 0 (buffer-size cx)
                ;; A name that takes an argument is ready for it.
                (if (and entry (equal? (car entry) taken) (list-ref entry 2))
                    (string-append taken " ")
                    taken)))))

(define-command "evil-ex-delete" "evil"
  "Delete the character before the cursor, or close an empty command line." ": DEL"
  (lambda (cx)
    (if (equal? (%evil-prompt-text cx) "")
        (close-prompt! cx)
        (run-command! cx "minibuffer-backward-delete"))))

(define-command "evil-ex-clear" "evil" "Empty the command line." ": w C-u C-g"
  (lambda (cx) (replace! cx 0 (buffer-size cx) "")))

(define-command "evil-ex-delete-word" "evil" "Delete the word at the end of the command line."
  ": w C-w C-g"
  (lambda (cx)
    (define size (buffer-size cx))
    (when (> size 0)
      (replace! cx (word-boundary cx size "previous" #f) size ""))))

(define-command "evil-ex-leave" "evil" "Close the command line or the search." ": ESC"
  (lambda (cx) (close-prompt! cx)))

;;; Diagnostics, errors, buffers and changes

(define (%evil-never a b) #f)

(define-command "evil-first-diagnostic" "evil" "Go to the first diagnostic of the buffer." "[ D"
  (lambda (cx) (%to-diagnostic cx (diagnostics cx) %evil-never)))
(define-command "evil-final-diagnostic" "evil" "Go to the last diagnostic of the buffer." "] D"
  (lambda (cx) (%to-diagnostic cx (reverse (diagnostics cx)) %evil-never)))

(define-command "evil-line-diagnostics" "evil" "Say what is wrong on the cursor's line."
  "C-w d C-w C-d"
  (lambda (cx)
    (define line (line-at cx (%evil-point cx)))
    (define here
      (filter (lambda (one)
                (and (<= (line-at cx (car one)) line) (>= (line-at cx (cadr one)) line)))
              (diagnostics cx)))
    (message! cx (if (null? here)
                     "No diagnostics on this line"
                     (string-join (map %diagnostic-line here) "; ")))))

(define (%evil-error-of cx pick)
  (define places (%compile-places cx))
  (if (null? places)
      (message! cx "No more errors")
      (%compile-open cx (pick places) (%compilation? (buffer-name cx)))))

(define-command "evil-first-error" "evil" "Go to the first place the compilation names." "[ Q"
  (lambda (cx) (%evil-error-of cx car)))
(define-command "evil-final-error" "evil" "Go to the last place the compilation names." "] Q"
  (lambda (cx) (%evil-error-of cx (lambda (places) (car (reverse places))))))

(define-command "evil-first-buffer" "evil" "Show the buffer opened first." "[ B"
  (lambda (cx) (display-buffer cx (car (buffer-names cx)))))
(define-command "evil-final-buffer" "evil" "Show the buffer opened last." "] B"
  (lambda (cx) (display-buffer cx (car (reverse (buffer-names cx))))))

;; shortcut: changes made with Emacs's keys are not seen, and a change that adds or
;; takes lines leaves nothing to put back.
(define-command "evil-undo-line" "evil"
  "Put the line changed last back as it was; U again undoes that." "x U"
  (lambda (cx)
    (define kept %evil-line-kept)
    (cond
      [(and kept
            (equal? (car kept) (%evil-buffer cx))
            (= (list-ref kept 3) (line-count cx)))
       (define line (cadr kept))
       (define start (line-start cx line))
       (define end (line-end cx line))
       (set! %evil-line-kept
             (list (car kept) line (buffer-substring cx start end) (line-count cx)))
       (replace! cx start end (list-ref kept 2))
       (%evil-go-to cx start)]
      [else (message! cx "No line to put back")])))

;; Goes so many changes back, or on if fewer than none.
(define (%evil-change-step cx by)
  (define buffer (%evil-buffer cx))
  (define kept (or (hash-try-get %evil-changes buffer) (list 0 0)))
  (define made (car kept))
  (define back (+ (cadr kept) by))
  (cond
    [(< back 1) (message! cx "At the newest change")]
    [(> back (min made %evil-change-places)) (message! cx "At the oldest change")]
    [else
     (define at (marker-position cx (%evil-change-marker (+ (- made back) 1))))
     (set! %evil-changes (hash-insert %evil-changes buffer (list made back)))
     (when at (%evil-go-to cx (%evil-clamp cx at)))]))

(define-command "evil-older-change" "evil" "Go to where the change before was made." "x g ;"
  (lambda (cx) (%evil-change-step cx (%evil-count cx))))
(define-command "evil-newer-change" "evil" "Go on again after g; went back." "x g ; g ,"
  (lambda (cx) (%evil-change-step cx (- 0 (%evil-count cx)))))

;; The match of the last search that holds the cursor, or else the next one that way.
(define (%evil-match cx forward)
  (define buffer (%evil-buffer cx))
  (define pattern (car %evil-pattern))
  (define point (%evil-cursor cx))
  (define size (buffer-size cx))
  (define behind
    (search-regexp-backward cx buffer pattern
                            (if (< point size) (next-grapheme cx point) size)))
  (cond
    [(and behind (> (cadr behind) point)) behind]
    [forward (or (search-regexp cx buffer pattern point) (search-regexp cx buffer pattern 0))]
    [else (or behind (search-regexp-backward cx buffer pattern size))]))

(define (%evil-take-match cx forward)
  (define state (%evil-state cx))
  (define operating (and (equal? state "evil-operator-mode") %evil-pending))
  (define found (and %evil-pattern (%evil-match cx forward)))
  (cond
    [(not (and found (< (car found) (cadr found))))
     (message! cx (if %evil-pattern
                      (string-append "Not found: " (car %evil-pattern))
                      "Nothing has been searched for"))
     (when operating (%evil-abandon cx))]
    [operating (%evil-operate cx (car found) (cadr found) 'exclusive)]
    [else
     (%evil-select cx (car found) #f (previous-grapheme cx (cadr found)))
     (unless (equal? state "evil-visual-mode") (%evil-enter cx "evil-visual-mode"))]))

(define-command "evil-next-match" "evil" "Select the match of the last search at or after the cursor."
  "i a ESC / a RET g n"
  (lambda (cx) (%evil-take-match cx #t)))
(define-command "evil-previous-match" "evil"
  "Select the match of the last search at or before the cursor." "i a ESC / a RET g N"
  (lambda (cx) (%evil-take-match cx #f)))

(define-command "evil-insert-last" "evil" "Type again what was typed last." "i C-a ESC"
  (lambda (cx)
    (if (equal? %evil-inserted "")
        (message! cx "Nothing has been typed yet")
        (%evil-type cx %evil-inserted))))

;; shortcut: a command of the : line leaves normal state rather than typing again.
(define-command "evil-insert-once" "evil" "Give normal state one command, then type again."
  "i C-o l ESC"
  (lambda (cx)
    (join-undo! cx #f)
    (set! %evil-inserting #f)
    (set! %evil-insert-times #f)
    (set! %evil-once #t)
    (%evil-go-to cx (%evil-clamp cx (%evil-point cx)))
    (%evil-switch cx "evil-normal-mode")))

;;; Keys

(define (%evil-bind states keys command)
  (for-each (lambda (state) (bind-key-in state keys command)) states))

(define (%evil-bind-all states bindings)
  (for-each (lambda (binding) (%evil-bind states (car binding) (cadr binding))) bindings))

(define %evil-moving
  (list "evil-normal-mode" "evil-visual-mode" "evil-operator-mode"))
(define %evil-reading (cons "evil-motion-mode" %evil-moving))
(define %evil-commanding (list "evil-normal-mode" "evil-visual-mode"))
(define %evil-normal (list "evil-normal-mode"))
(define %evil-windowing (cons "evil-motion-mode" %evil-commanding))

;; What an operator cannot take gives it up. These come first, so that the keys bound
;; after them are what they do. g, [ and ] are left out, as they begin longer keys.
(for-each (lambda (code)
            (define key (list->string (list (integer->char code))))
            (unless (member key (list "g" "[" "]"))
              (bind-key-in "evil-operator-mode" key "evil-cancel")))
          (range 33 127))
(bind-key-in "evil-operator-mode" "C-g" "evil-cancel")

;; In every state that reads, listings among them.
(%evil-bind-all
 %evil-reading
 (list (list "j" "evil-next-line") (list "k" "evil-previous-line")
       (list "g g" "evil-first-line") (list "G" "evil-last-line")
       (list "C-d" "evil-half-page-down") (list "C-u" "evil-half-page-up")
       (list "C-f" "evil-page-down") (list "C-b" "evil-page-up")
       (list "/" "evil-search-forward") (list "?" "evil-search-backward")
       (list "0" "evil-line-start")))

(%evil-bind-all
 %evil-moving
 (list (list "h" "evil-backward-char") (list "l" "evil-forward-char")
       (list "w" "evil-forward-word") (list "W" "evil-forward-big-word")
       (list "b" "evil-backward-word") (list "B" "evil-backward-big-word")
       (list "e" "evil-word-end") (list "E" "evil-big-word-end")
       (list "g e" "evil-backward-word-end") (list "g E" "evil-backward-big-word-end")
       (list "^" "evil-first-nonblank") (list "$" "evil-line-end")
       (list "g ^" "evil-first-nonblank") (list "g $" "evil-line-end")
       (list "g 0" "evil-line-start") (list "g _" "evil-last-nonblank")
       (list "g j" "evil-next-row") (list "g k" "evil-previous-row")
       (list "=" "evil-reindent") (list "g q" "evil-format")
       (list "g w" "evil-format-keep")
       (list "|" "evil-column") (list "_" "evil-line-down")
       (list "RET" "evil-next-line-start") (list "+" "evil-next-line-start")
       (list "-" "evil-previous-line-start")
       (list "DEL" "evil-backward-char")
       (list "C-n" "evil-next-line") (list "C-p" "evil-previous-line")
       (list "C-j" "evil-next-line")
       (list "<down>" "evil-next-line") (list "<up>" "evil-previous-line")
       (list "<left>" "evil-backward-char") (list "<right>" "evil-forward-char")
       (list "<home>" "evil-line-start") (list "<end>" "evil-line-end")
       (list "<prior>" "evil-page-up") (list "<next>" "evil-page-down")
       (list "H" "evil-window-top") (list "M" "evil-window-middle")
       (list "L" "evil-window-bottom")
       (list "{" "evil-backward-paragraph") (list "}" "evil-forward-paragraph")
       (list "(" "evil-backward-sentence") (list ")" "evil-forward-sentence")
       (list "] ]" "evil-next-section") (list "[ [" "evil-previous-section")
       (list "] n" "evil-next-conflict") (list "[ n" "evil-previous-conflict")
       (list "] [" "evil-next-section-end") (list "[ ]" "evil-previous-section-end")
       (list "[ (" "evil-open-paren") (list "[ {" "evil-open-brace")
       (list "] )" "evil-close-paren") (list "] }" "evil-close-brace")
       (list "%" "evil-matching-bracket")
       (list "f" "evil-find-char") (list "t" "evil-till-char")
       (list "F" "evil-find-char-backward") (list "T" "evil-till-char-backward")
       (list ";" "evil-repeat-find") (list "," "evil-reverse-find")
       (list "n" "evil-search-next") (list "N" "evil-search-previous")
       (list "*" "evil-search-word-forward") (list "#" "evil-search-word-backward")
       (list "g *" "evil-search-part-forward") (list "g #" "evil-search-part-backward")
       (list "'" "evil-goto-mark-line") (list "`" "evil-goto-mark")
       (list "d" "evil-delete") (list "c" "evil-change") (list "y" "evil-yank")
       (list ">" "evil-indent") (list "<" "evil-outdent")
       (list "g u" "evil-lowercase") (list "g U" "evil-uppercase")
       (list "g ~" "evil-switch-case") (list "g c" "evil-comment")
       (list "g ?" "evil-rot13") (list "g n" "evil-next-match")
       (list "g N" "evil-previous-match") (list "!" "evil-filter")
       (list "ESC" "evil-escape")))

;; Pressed again, these take the line.
(for-each (lambda (binding) (bind-key-in "evil-operator-mode" (car binding) (cadr binding)))
          (list (list "u" "evil-lowercase") (list "U" "evil-uppercase")
                (list "q" "evil-format-again")
                (list "~" "evil-switch-case") (list "i" "evil-inner-object")
                (list "a" "evil-outer-object")))

(%evil-bind-all
 %evil-commanding
 (list (list "x" "evil-delete-char") (list "s" "evil-substitute")
       (list "<delete>" "evil-delete-char")
       (list "p" "evil-paste-after") (list "P" "evil-paste-before")
       (list "g p" "evil-paste-after-past") (list "g P" "evil-paste-before-past")
       (list "v" "evil-visual") (list "V" "evil-visual-line")
       (list "C-v" "evil-visual-block")
       (list "g v" "evil-reselect") (list "g J" "evil-join-bare")
       (list "~" "evil-invert-char") (list "\"" "evil-use-register")
       (list "C-e" "evil-scroll-down") (list "C-y" "evil-scroll-up")
       (list "z t" "evil-line-to-top") (list "z z" "evil-line-to-middle")
       (list "z b" "evil-line-to-bottom") (list "z RET" "evil-first-to-top")
       (list "z ." "evil-first-to-middle") (list "z -" "evil-first-to-bottom")
       (list "z a" "toggle-fold") (list "z o" "evil-open-fold")
       (list "z c" "evil-close-fold") (list "z R" "unfold-all")
       (list "z M" "fold-all")
       ;; What Neovim maps by default, with the language server and the lists.
       (list "g x" "follow-link") (list "g O" "imenu")
       (list "g r a" "code-actions") (list "g r n" "rename-symbol")
       (list "g r r" "find-references") (list "g r i" "go-to-implementation")
       (list "g r t" "go-to-type-definition") (list "g r x" "run-code-lens")
       (list "g d" "evil-go-to-definition") (list "g D" "evil-go-to-declaration")
       (list "g f" "evil-open-file") (list "g a" "evil-character-code")
       (list "[ d" "previous-diagnostic") (list "] d" "next-diagnostic")
       (list "[ s" "previous-misspelling") (list "] s" "next-misspelling")
       (list "z =" "spell-correct") (list "z g" "spell-add-word")
       (list "z G" "spell-ignore-word")
       (list "[ q" "previous-error") (list "] q" "next-error")
       (list "[ b" "previous-buffer") (list "] b" "next-buffer")
       (list "[ c" "previous-change") (list "] c" "next-change")
       (list "[ SPC" "evil-blank-above") (list "] SPC" "evil-blank-below")
       (list "[ D" "evil-first-diagnostic") (list "] D" "evil-final-diagnostic")
       (list "[ Q" "evil-first-error") (list "] Q" "evil-final-error")
       (list "[ B" "evil-first-buffer") (list "] B" "evil-final-buffer")
       (list "[ a" "evil-previous-file") (list "] a" "evil-next-file")
       (list "[ A" "evil-first-file") (list "] A" "evil-final-file")
       (list "[ l" "evil-location-previous") (list "] l" "evil-location-next")
       (list "[ L" "evil-location-first") (list "] L" "evil-location-last")
       (list "[ t" "evil-tag-previous") (list "] t" "evil-tag-next")
       (list "[ T" "evil-tag-first") (list "] T" "evil-tag-last")
       ;; These keep Emacs's own meaning from editing by surprise.
       (list "C-k" "evil-escape") (list "C-l" "evil-escape")))

(%evil-bind-all
 %evil-normal
 (list (list "i" "evil-insert") (list "a" "evil-append")
       (list "I" "evil-insert-line") (list "A" "evil-append-line")
       (list "o" "evil-open-below") (list "O" "evil-open-above")
       (list "S" "evil-substitute-line") (list "D" "evil-delete-to-end")
       (list "C" "evil-change-to-end") (list "Y" "evil-yank-to-end")
       (list "X" "evil-delete-char-backward") (list "r" "evil-replace-char")
       (list "R" "evil-replace-state")
       (list "J" "evil-join") (list "." "evil-repeat")
       (list "q" "evil-record-macro") (list "@" "evil-play-macro")
       (list "Q" "evil-replay-macro")
       (list "&" "evil-substitute-again") (list "g &" "evil-substitute-everywhere")
       (list "Z Z" "evil-write-quit") (list "Z Q" "evil-quit-without-saving")
       (list "g i" "evil-insert-resume") (list "g I" "evil-insert-start")
       (list "K" "describe-at-cursor")
       (list "C-a" "evil-increment")
       (list "C-]" "evil-tag-jump") (list "C-t" "evil-tag-pop")
       (list "C-i" "evil-jump-newer") (list "TAB" "evil-jump-newer")
       (list "C-^" "evil-last-buffer")
       (list "u" "undo") (list "C-r" "undo-redo") (list "U" "evil-undo-line")
       (list "g ;" "evil-older-change") (list "g ," "evil-newer-change")
       (list "g -" "undo-earlier") (list "g +" "undo-later")))

(%evil-bind-all
 %evil-windowing
 (list (list ":" "evil-ex") (list "m" "evil-set-mark")
       (list "C-o" "evil-jump-older")
       (list "g t" "tab-next") (list "g T" "tab-previous")
       (list "C-w s" "split-window-below") (list "C-w v" "split-window-right")
       (list "C-w C-s" "split-window-below") (list "C-w C-v" "split-window-right")
       (list "C-w w" "other-window") (list "C-w C-w" "other-window")
       (list "C-w W" "evil-window-previous")
       (list "C-w h" "evil-window-left") (list "C-w C-h" "evil-window-left")
       (list "C-w <left>" "evil-window-left")
       (list "C-w j" "evil-window-down") (list "C-w C-j" "evil-window-down")
       (list "C-w <down>" "evil-window-down")
       (list "C-w k" "evil-window-up") (list "C-w C-k" "evil-window-up")
       (list "C-w <up>" "evil-window-up")
       (list "C-w l" "evil-window-right") (list "C-w C-l" "evil-window-right")
       (list "C-w <right>" "evil-window-right")
       (list "C-w q" "evil-window-quit") (list "C-w C-q" "evil-window-quit")
       (list "C-w c" "delete-window")
       (list "C-w o" "delete-other-windows") (list "C-w C-o" "delete-other-windows")
       (list "C-w +" "evil-window-taller") (list "C-w -" "evil-window-shorter")
       (list "C-w >" "evil-window-wider") (list "C-w <" "evil-window-narrower")
       (list "C-w _" "maximize-window-vertically")
       (list "C-w |" "maximize-window-horizontally")
       (list "C-w u" "popup-window") (list "C-w D" "dock-popup")
       (list "C-w H" "popup-to-left") (list "C-w J" "popup-to-bottom")
       (list "C-w K" "popup-to-top") (list "C-w L" "popup-to-right")
       (list "C-w =" "balance-windows")
       (list "C-w d" "evil-line-diagnostics") (list "C-w C-d" "evil-line-diagnostics")))

;; Elsewhere Space is the leader key.
(bind-key-in "evil-operator-mode" "SPC" "evil-forward-char")
(for-each %evil-bind-default %evil-leader-defaults)

;; In visual state these take what is selected.
(for-each (lambda (binding) (bind-key-in "evil-visual-mode" (car binding) (cadr binding)))
          (list (list "i" "evil-inner-object") (list "a" "evil-outer-object")
                (list "o" "evil-exchange-ends") (list "O" "evil-exchange-corners")
                (list "I" "evil-block-insert") (list "A" "evil-block-append")
                (list "u" "evil-lowercase") (list "U" "evil-uppercase")
                (list "J" "evil-join") (list "r" "evil-replace-selection")
                (list "S" "evil-change-lines") (list "R" "evil-change-lines")
                (list "C" "evil-change-lines") (list "X" "evil-delete-lines")
                (list "D" "evil-delete-lines") (list "Y" "evil-yank-lines")
                (list "*" "evil-search-selection-forward")
                (list "#" "evil-search-selection-backward") (list "@" "evil-play-macro")
                (list "C-x c l" "evil-cursor-on-each-line")))

(for-each (lambda (digit)
            (%evil-bind %evil-reading digit "digit-argument"))
          (list "1" "2" "3" "4" "5" "6" "7" "8" "9"))

(for-each (lambda (binding) (bind-key-in "evil-insert-mode" (car binding) (cadr binding)))
          (list (list "ESC" "evil-leave-insert") (list "C-[" "evil-leave-insert")
                (list "C-h" "delete-backward-char") (list "C-w" "evil-delete-word-before")
                (list "C-u" "evil-delete-line-before") (list "C-t" "evil-insert-indent")
                (list "C-d" "evil-insert-outdent") (list "C-r" "evil-insert-register")
                (list "C-y" "evil-copy-above") (list "C-e" "evil-copy-below")
                (list "C-j" "newline-and-indent") (list "C-n" "complete")
                (list "C-p" "complete") (list "C-s" "signature-help")
                (list "C-a" "evil-insert-last") (list "C-o" "evil-insert-once")))

(bind-key-in "evil-visual-mode" "C-g" "evil-escape")
(bind-key-in "evil-motion-mode" "g r" "evil-refresh")
(bind-key-in "location-list-mode" "RET" "evil-location-open")
(bind-key-in "location-list-mode" "q" "quit-window")
(display-rule! 'location-list (list "name" "*location list*") (list "popup-bottom") 30 #t)
(bind-key-in "evil-motion-mode" "C-z" "evil-use-emacs-keys")
(bind-key-in "evil-emacs-mode" "C-z" "evil-use-emacs-keys")
(%evil-bind %evil-commanding "C-z" "evil-use-emacs-keys")

;; The command line, whose keys come before those of every prompt.
(for-each (lambda (binding) (bind-key-in "prompt:evil-ex" (car binding) (cadr binding)))
          (list (list "TAB" "evil-ex-complete") (list "ESC" "evil-ex-leave")
                (list "C-[" "evil-ex-leave") (list "DEL" "evil-ex-delete")
                (list "C-w" "evil-ex-delete-word") (list "C-u" "evil-ex-clear")
                (list "<up>" "minibuffer-previous-answer")
                (list "<down>" "minibuffer-next-answer")))
(bind-key-in "prompt:evil-search-forward" "ESC" "evil-ex-leave")
(bind-key-in "prompt:evil-search-backward" "ESC" "evil-ex-leave")
