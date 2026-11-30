;; Evil: Vim's way of editing, beside Emacs's. It comes with Vyne until packages do.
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

(define %evil-states
  (list "evil-normal-mode" "evil-insert-mode" "evil-visual-mode" "evil-operator-mode"
        "evil-motion-mode" "evil-emacs-mode"))

;; Where keys command the editor, nothing typed goes into the text, and the cursor
;; is a block.
(for-each (lambda (state)
            (set-setting-for! (list "mode" state) 'self-insert #f)
            (set-setting-for! (list "mode" state) 'cursor-shape 'block))
          (list "evil-normal-mode" "evil-visual-mode" "evil-operator-mode" "evil-motion-mode"))
(set-setting-for! (list "mode" "evil-insert-mode") 'cursor-shape 'bar)

;; The major modes whose own keys matter more than editing. Their motions are j, k
;; and the others that no listing has a use of its own for.
(define %evil-motion-modes (list "dired-mode" "help-mode" "server-changes-mode" "compilation-mode"))
;; Those whose keys are Vim's already, which are given no state.
(define %evil-stateless-modes (list "explorer-mode"))

;; What is kept between keys.
(define %evil-pending #f)       ; the operator waiting: (list name count keys-before)
(define %evil-visual (hash))    ; buffer -> (list anchor linewise cursor)
(define %evil-register #f)      ; the register named for what comes next
(define %evil-registers (hash)) ; name -> text
(define %evil-macros (hash))    ; name -> keys
(define %evil-recording #f)     ; (list name keys-before)
(define %evil-last-macro #f)
(define %evil-then #f)          ; what takes the key being read
(define %evil-dot #f)           ; the keys of the last change
(define %evil-inserting #f)     ; how many keys were typed before the change under way
(define %evil-find #f)          ; the last f, t, F or T: (list kind character)
(define %evil-pattern #f)       ; the last search: (list pattern forward)
(define %evil-goal #f)          ; the column j and k keep to: (list buffer position column)

;;; States

(define (%evil-state cx)
  (define on (filter (lambda (mode) (member mode %evil-states)) (minor-modes cx)))
  (if (null? on) #f (car on)))

;; Leaves whatever state the buffer is in for another, or with #f for none. A command
;; is to call this once.
(define (%evil-enter cx state)
  (when (or (setting 'evil) (not state))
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
                "server-changes-mode-hook"))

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
  (define count (prefix-argument cx))
  (- (key-count cx)
     keys
     (if count (string-length (number->string count)) 0)
     (if %evil-register 2 0)))

;; Keeps the keys typed since then as the change that . makes again.
(define (%evil-keep cx before)
  (unless (or (not before) (replaying-keys? cx))
    (define keys (keys-since cx before))
    (when keys (set! %evil-dot keys))))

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
  (unless (equal? name "_")
    (when (and name (not (member name (list "+" "*" "\""))))
      (define key (string-downcase name))
      (define before (or (hash-try-get %evil-registers key) ""))
      ;; A capital adds to the register.
      (set! %evil-registers
            (hash-insert %evil-registers key
                         (if (equal? name key) text (string-append before text)))))
    (if yanking (copy! cx (list text)) (kill! cx (list text) "new"))))

(define (%evil-fetch cx)
  (define name %evil-register)
  (set! %evil-register #f)
  (if (and name (not (member name (list "+" "*" "\""))))
      (hash-try-get %evil-registers (string-downcase name))
      (let ([pieces (kill-ring-ref cx 0)])
        (and pieces (string-join pieces "\n")))))

;;; Moving

(define (%evil-move cx target)
  (define state (%evil-state cx))
  (define visual (hash-try-get %evil-visual (%evil-buffer cx)))
  (cond
    [(and (equal? state "evil-visual-mode") visual)
     (%evil-select cx (car visual) (cadr visual)
                   (if (cadr visual) (%evil-clamp cx target) target))]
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
  (define-command name "evil" description example (lambda (cx) (%evil-go cx motion))))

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

(%evil-motion "evil-forward-word" "Move to the start of the next word." "w" (%evil-word-ahead #f))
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

(%evil-motion "evil-first-line" "Move to the first line, or to the line of a number." "g g"
              (lambda (cx point count given) (%evil-to-line cx (if given (- given 1) 0))))
(%evil-motion "evil-last-line" "Move to the last line, or to the line of a number." "G"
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

(%evil-motion "evil-backward-paragraph" "Move back to the empty line before a paragraph." "{"
              (%evil-paragraph-motion -1))
(%evil-motion "evil-forward-paragraph" "Move on to the empty line after a paragraph." "}"
              (%evil-paragraph-motion 1))

(define %evil-brackets (list (list "(" ")") (list "[" "]") (list "{" "}")))

(define (%evil-bracket text)
  (define found
    (filter (lambda (pair) (or (equal? text (car pair)) (equal? text (cadr pair))))
            %evil-brackets))
  (if (null? found) #f (car found)))

(%evil-motion "evil-matching-bracket" "Move to the bracket that matches the next one on the line." "%"
              (lambda (cx point count given)
                (define end (%evil-eol cx point))
                (let loop ([at point])
                  (cond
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

(define-command "evil-find-char" "evil" "Move to a character further along the line." "f x"
  (lambda (cx) (%evil-ask-find cx "f")))
(define-command "evil-till-char" "evil" "Move to just before a character further along the line." "t x"
  (lambda (cx) (%evil-ask-find cx "t")))
(define-command "evil-find-char-backward" "evil" "Move back to a character on the line." "F x"
  (lambda (cx) (%evil-ask-find cx "F")))
(define-command "evil-till-char-backward" "evil" "Move back to just after a character on the line." "T x"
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

(%evil-motion "evil-search-next" "Go to the next match of the last search."
              "i a SPC a ESC / a RET n" (%evil-search-motion #f))
(%evil-motion "evil-search-previous" "Go to the match before of the last search."
              "i a SPC a ESC / a RET N"
              (%evil-search-motion #t))

(define (%evil-ask-search cx command label forward)
  (define pattern (prompt-answer cx))
  (cond
    [(not pattern) (prompt-text! cx label command "")]
    [else
     (define wanted
       (cond
         [(not (equal? pattern "")) pattern]
         [%evil-pattern (car %evil-pattern)]
         [else #f]))
     (when wanted (set! %evil-pattern (list wanted forward)))
     (%evil-go cx (%evil-search-motion #f))]))

(define-command "evil-search-forward" "evil" "Search onward for a regular expression." "/ C-g"
  (lambda (cx) (%evil-ask-search cx "evil-search-forward" "/" #t)))
(define-command "evil-search-backward" "evil" "Search back for a regular expression." "? C-g"
  (lambda (cx) (%evil-ask-search cx "evil-search-backward" "?" #f)))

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

(define (%evil-search-word forward)
  (lambda (cx point count given)
    (cond
      [(or (= point (buffer-size cx)) (not (%evil-word-char? (%evil-char cx point))))
       (message! cx "No word at the cursor")
       #f]
      [else
       (define run (%evil-run cx point #f))
       (define word (buffer-substring cx (car run) (cadr run)))
       (set! %evil-pattern (list (string-append "\\b" word "\\b") forward))
       ((%evil-search-motion #f) cx (if forward point (car run)) count given)])))

(%evil-motion "evil-search-word-forward" "Search onward for the word at the cursor." "i a ESC *"
              (%evil-search-word #t))
(%evil-motion "evil-search-word-backward" "Search back for the word at the cursor." "i a ESC #"
              (%evil-search-word #f))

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
(define (%evil-apply cx operator start end linewise before)
  (cond
    [(equal? operator "delete")
     (%evil-delete cx start end linewise)
     (%evil-keep cx before)
     (%evil-enter cx "evil-normal-mode")]
    [(equal? operator "change") (%evil-change cx start end linewise before)]
    [(equal? operator "yank")
     (%evil-yank cx start end linewise)
     (%evil-enter cx "evil-normal-mode")]
    [else
     (cond
       [(equal? operator "indent") (%evil-shift cx start end #t)]
       [(equal? operator "outdent") (%evil-shift cx start end #f)]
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

(define (%evil-toggled text)
  (list->string
   (map (lambda (c)
          (if (char=? c (char-upcase c)) (char-downcase c) (char-upcase c)))
        (string->list text))))

(define (%evil-recase cx operator start end linewise)
  (define from (if linewise (%evil-bol cx start) start))
  (define to (if linewise (%evil-eol cx end) end))
  (define text (buffer-substring cx from to))
  (replace! cx from to
            (cond
              [(equal? operator "upper") (string-upcase text)]
              [(equal? operator "lower") (string-downcase text)]
              [else (%evil-toggled text)]))
  (%evil-go-to cx from))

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

;; An operator's key: it waits for a motion, takes lines if pressed again, and takes
;; the selection at once in visual state. Keys is how many it is bound to.
(define (%evil-operator cx operator keys)
  (define state (%evil-state cx))
  (cond
    [(equal? state "evil-operator-mode")
     (cond
       [(and %evil-pending (equal? (car %evil-pending) operator))
        (define count (* (%evil-count cx) (or (list-ref %evil-pending 1) 1)))
        (define before (list-ref %evil-pending 2))
        (set! %evil-pending #f)
        (%evil-on-lines cx operator count before)]
       [else (%evil-abandon cx)])]
    [(equal? state "evil-visual-mode")
     (define chosen (%evil-selected cx))
     (%evil-apply cx operator (car chosen) (cadr chosen) (list-ref chosen 2) #f)]
    [else
     (set! %evil-pending (list operator (prefix-argument cx) (%evil-before cx keys)))
     (%evil-enter cx "evil-operator-mode")]))

(define (%evil-operator-command name operator keys example description)
  (define-command name "evil" description example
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
(%evil-operator-command "evil-lowercase" "lower" 2 "g u w"
                        "Make what the motion after it covers small letters.")
(%evil-operator-command "evil-uppercase" "upper" 2 "g U w"
                        "Make what the motion after it covers capitals.")
(%evil-operator-command "evil-switch-case" "toggle" 2 "g ~ w"
                        "Change the case of what the motion after it covers.")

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
    [(equal? key "p") (%evil-paragraph-object cx point outer)]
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

(define-command "evil-inner-object" "evil"
  "Take what is within the word, quotes, brackets, paragraph, function or class named next." "d i w"
  (lambda (cx) (%evil-take-object cx #f)))
(define-command "evil-outer-object" "evil"
  "Take the whole of the word, quotes, brackets, paragraph, function or class named next." "d a w"
  (lambda (cx) (%evil-take-object cx #t)))

;;; Insert state

;; Goes into insert state at a place, as part of a change that began so many keys ago.
(define (%evil-insert cx position before)
  (%evil-go-to cx position)
  (when (setting 'evil)
    ;; The change and what is typed are undone as one.
    (join-undo! cx #t)
    (set! %evil-inserting (and (not (replaying-keys? cx)) before)))
  (%evil-enter cx "evil-insert-mode"))

(define (%evil-insert-command name description example place)
  (define-command name "evil" description example
    (lambda (cx)
      (define before (%evil-before cx 1))
      (%evil-insert cx (place cx (%evil-point cx)) before))))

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

(define-command "evil-open-below" "evil" "Start a line below this one and type on it." "o ESC"
  (lambda (cx)
    (define before (%evil-before cx 1))
    (define line (line-at cx (%evil-point cx)))
    (define end (line-end cx line))
    (define indentation (%evil-indentation cx line))
    (define at (+ end 1 (text-size cx indentation)))
    (replace! cx end end (string-append "\n" indentation))
    (%evil-insert cx at before)))

(define-command "evil-open-above" "evil" "Start a line above this one and type on it." "O ESC"
  (lambda (cx)
    (define before (%evil-before cx 1))
    (define line (line-at cx (%evil-point cx)))
    (define start (line-start cx line))
    (define indentation (%evil-indentation cx line))
    (define at (+ start (text-size cx indentation)))
    (replace! cx start start (string-append indentation "\n"))
    (%evil-insert cx at before)))

(define (%evil-ahead cx point count)
  (define end (%evil-eol cx point))
  (%evil-times count (lambda (at) (if (< at end) (next-grapheme cx at) at)) point))

(define-command "evil-substitute" "evil" "Delete the character at the cursor and type in its place."
  "s ESC"
  (lambda (cx)
    (define point (%evil-point cx))
    (if (equal? (%evil-state cx) "evil-visual-mode")
        (%evil-operator cx "change" 1)
        (%evil-change cx point (%evil-ahead cx point (%evil-count cx)) #f (%evil-before cx 1)))))

(define-command "evil-substitute-line" "evil" "Delete the line's text and type in its place." "S ESC"
  (lambda (cx) (%evil-on-lines cx "change" (%evil-count cx) (%evil-before cx 1))))

(define (%evil-to-end cx operator)
  (define point (%evil-point cx))
  (define line (%evil-line-within cx (+ (line-at cx point) (- (%evil-count cx) 1))))
  (%evil-apply cx operator point (line-end cx line) #f (%evil-before cx 1)))

(define-command "evil-delete-to-end" "evil" "Delete to the end of the line." "D"
  (lambda (cx) (%evil-to-end cx "delete")))
(define-command "evil-change-to-end" "evil" "Delete to the end of the line and type there." "C ESC"
  (lambda (cx) (%evil-to-end cx "change")))
(define-command "evil-yank-line" "evil" "Copy the line." "Y"
  (lambda (cx) (%evil-on-lines cx "yank" (%evil-count cx) #f)))

(define-command "evil-delete-char" "evil" "Delete the character at the cursor." "x"
  (lambda (cx)
    (define point (%evil-point cx))
    (cond
      [(equal? (%evil-state cx) "evil-visual-mode") (%evil-operator cx "delete" 1)]
      [else
       (define before (%evil-before cx 1))
       (%evil-delete cx point (%evil-ahead cx point (%evil-count cx)) #f)
       (%evil-keep cx before)])))

(define-command "evil-delete-char-backward" "evil" "Delete the character before the cursor." "X"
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

(define-command "evil-replace-char" "evil" "Put the character typed next in place of the one at the cursor."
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

(define-command "evil-invert-char" "evil" "Change the case of the character at the cursor and move on." "~"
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

(define-command "evil-join" "evil" "Join the line below onto this one, with one space between." "J"
  (lambda (cx)
    (define before (%evil-before cx 1))
    (define line (line-at cx (%evil-point cx)))
    (define last (%evil-line-within cx (+ line (max 1 (- (%evil-count cx) 1)))))
    (when (< line last)
      (define first-end (line-end cx line))
      ;; From the bottom up, so that the places above stay as they were.
      (let loop ([at (- last 1)])
        (when (>= at line)
          (define end (line-end cx at))
          (define next (%evil-first-nonblank cx (+ at 1)))
          (define bare
            (or (= next (line-end cx (+ at 1)))
                (equal? (%evil-char cx next) ")")
                (%evil-empty-line? cx at)
                (%evil-blank? (%evil-char cx (previous-grapheme cx end)))))
          (replace! cx end next (if bare "" " "))
          (loop (- at 1))))
      (%evil-go-to cx first-end)
      (%evil-keep cx before))))

;;; Pasting

(define (%evil-paste cx after)
  (define state (%evil-state cx))
  (define count (%evil-count cx))
  (define before (%evil-before cx 1))
  (define held (%evil-fetch cx))
  (cond
    [(not held) (message! cx "Nothing to paste")]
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
        (put at at text (- (+ at (text-size cx text)) (last-size text)))
        (%evil-keep cx before)]
       [else
        (define line (+ (line-at cx point) (if after 1 0)))
        (cond
          [(< line (line-count cx))
           (define at (line-start cx line))
           (put at at text (+ at (blanks text)))]
          [else
           (define size (buffer-size cx))
           (define inserted
             (string-append "\n" (substring text 0 (- (string-length text) 1))))
           (put size size inserted (+ size 1 (blanks text)))])
        (%evil-keep cx before)])]))

(define-command "evil-paste-after" "evil" "Put in what was last deleted or copied, after the cursor."
  "y y p"
  (lambda (cx) (%evil-paste cx #t)))
(define-command "evil-paste-before" "evil" "Put in what was last deleted or copied, before the cursor."
  "y y P"
  (lambda (cx) (%evil-paste cx #f)))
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
          (message! cx (string-append "Recorded @" name))]
         [else (message! cx "Too many keys were typed to record them")])]
      [else
       (%evil-read cx
                   (lambda (cx keys)
                     (define name (%evil-register-name keys))
                     (when name
                       (set! %evil-recording (list name (key-count cx)))
                       (message! cx (string-append "Recording @" name)))))])))

(define-command "evil-play-macro" "evil"
  "Type again the keys recorded in the register named next; @ plays the last one again." "@ C-g"
  (lambda (cx)
    (define count (%evil-count cx))
    (%evil-read
     cx
     (lambda (cx keys)
       (define asked (%evil-register-name keys))
       (define name (if (equal? asked "@") %evil-last-macro asked))
       (define macro (and name (hash-try-get %evil-macros name)))
       (cond
         [macro
          (set! %evil-last-macro name)
          (unless (equal? macro "")
            (feed-keys! cx (trim (%evil-repeated (min count 1000) (string-append macro " ")))))]
         [else (message! cx "Nothing is recorded there")])))))

(define-command "evil-take-key" "evil"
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
    [(and visual (equal? (cadr visual) linewise)) (%evil-leave cx)]
    [else (%evil-select cx (if visual (car visual) point) linewise point)]))

(define-command "evil-visual" "evil" "Select character by character, or stop selecting." "v ESC"
  (lambda (cx) (%evil-visual-key cx #f)))
(define-command "evil-visual-line" "evil" "Select whole lines, or stop selecting." "V ESC"
  (lambda (cx) (%evil-visual-key cx #t)))

(define-command "evil-exchange-ends" "evil" "Move the cursor to the other end of what is selected."
  "v o ESC"
  (lambda (cx)
    (define buffer (%evil-buffer cx))
    (define visual (hash-try-get %evil-visual buffer))
    (when visual
      (%evil-select cx (%evil-cursor cx) (cadr visual) (car visual)))))

(define (%evil-leave cx)
  (%evil-go-to cx (%evil-clamp cx (%evil-cursor cx)))
  (%evil-enter cx "evil-normal-mode"))

(define-command "evil-escape" "evil" "Give up an operator or a selection." "ESC"
  (lambda (cx)
    (define state (%evil-state cx))
    (set! %evil-then #f)
    (cond
      [(equal? state "evil-operator-mode") (%evil-abandon cx)]
      [(equal? state "evil-visual-mode") (%evil-leave cx)]
      [else (set! %evil-register #f)])))

(define-command "evil-leave-insert" "evil" "Leave insert state for normal state." "i ESC"
  (lambda (cx)
    (define point (%evil-point cx))
    (when (> point (%evil-bol cx point))
      (%evil-go-to cx (previous-grapheme cx point)))
    (join-undo! cx #f)
    (%evil-keep cx %evil-inserting)
    (set! %evil-inserting #f)
    (%evil-enter cx "evil-normal-mode")))

(define-command "evil-cancel" "evil"
  "Give up the operator waiting, as a key it cannot take does." "d q"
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
    (define major (major-mode cx))
    (if (equal? major "dired-mode")
        (run-command! cx "dired-revert")
        (message! cx "Nothing to read again here"))))

(define-command "evil-mode" "evil"
  "Turn Vim's way of editing on everywhere, or off again for Emacs's keys."
  "M-x e v i l - m o d e RET"
  (lambda (cx)
    (define on (not (setting 'evil)))
    (set-setting! 'evil on)
    (set! %evil-pending #f)
    (set! %evil-then #f)
    (set! %evil-inserting #f)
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
     (buffer-names cx))
    (message! cx (if on "Evil on" "Evil off"))))

;;; Keys

(define (%evil-bind states keys command)
  (for-each (lambda (state) (bind-key-in state keys command)) states))

(define %evil-moving
  (list "evil-normal-mode" "evil-visual-mode" "evil-operator-mode"))
(define %evil-reading (cons "evil-motion-mode" %evil-moving))
(define %evil-commanding (list "evil-normal-mode" "evil-visual-mode"))
(define %evil-normal (list "evil-normal-mode"))

;; What an operator cannot take gives it up. These come first, so that the keys bound
;; after them are what they do. g is left out, as it begins longer keys.
(for-each (lambda (code)
            (define key (list->string (list (integer->char code))))
            (unless (equal? key "g")
              (bind-key-in "evil-operator-mode" key "evil-cancel")))
          (range 33 127))
(bind-key-in "evil-operator-mode" "C-g" "evil-cancel")

(for-each (lambda (binding) (%evil-bind %evil-reading (car binding) (cadr binding)))
          (list (list "j" "evil-next-line") (list "k" "evil-previous-line")
                (list "g g" "evil-first-line") (list "G" "evil-last-line")
                (list "C-d" "evil-half-page-down") (list "C-u" "evil-half-page-up")
                (list "/" "evil-search-forward") (list "?" "evil-search-backward")
                (list "0" "evil-line-start") (list ":" "execute-extended-command")))

(for-each (lambda (binding) (%evil-bind %evil-moving (car binding) (cadr binding)))
          (list (list "h" "evil-backward-char") (list "l" "evil-forward-char")
                (list "w" "evil-forward-word") (list "W" "evil-forward-big-word")
                (list "b" "evil-backward-word") (list "B" "evil-backward-big-word")
                (list "e" "evil-word-end") (list "E" "evil-big-word-end")
                (list "g e" "evil-backward-word-end") (list "g E" "evil-backward-big-word-end")
                (list "^" "evil-first-nonblank") (list "$" "evil-line-end")
                (list "RET" "evil-next-line-start") (list "SPC" "evil-forward-char")
                (list "DEL" "evil-backward-char")
                (list "{" "evil-backward-paragraph") (list "}" "evil-forward-paragraph")
                (list "%" "evil-matching-bracket")
                (list "f" "evil-find-char") (list "t" "evil-till-char")
                (list "F" "evil-find-char-backward") (list "T" "evil-till-char-backward")
                (list ";" "evil-repeat-find") (list "," "evil-reverse-find")
                (list "n" "evil-search-next") (list "N" "evil-search-previous")
                (list "*" "evil-search-word-forward") (list "#" "evil-search-word-backward")
                (list "d" "evil-delete") (list "c" "evil-change") (list "y" "evil-yank")
                (list ">" "evil-indent") (list "<" "evil-outdent")
                (list "g u" "evil-lowercase") (list "g U" "evil-uppercase")
                (list "g ~" "evil-switch-case") (list "ESC" "evil-escape")))

;; Pressed again, these take the line.
(for-each (lambda (binding) (bind-key-in "evil-operator-mode" (car binding) (cadr binding)))
          (list (list "u" "evil-lowercase") (list "U" "evil-uppercase")
                (list "~" "evil-switch-case") (list "i" "evil-inner-object")
                (list "a" "evil-outer-object")))

(for-each (lambda (binding) (%evil-bind %evil-commanding (car binding) (cadr binding)))
          (list (list "x" "evil-delete-char") (list "s" "evil-substitute")
                (list "p" "evil-paste-after") (list "P" "evil-paste-before")
                (list "v" "evil-visual") (list "V" "evil-visual-line")
                (list "~" "evil-invert-char") (list "\"" "evil-use-register")
                (list "C-z" "evil-use-emacs-keys")))

(for-each (lambda (binding) (%evil-bind %evil-normal (car binding) (cadr binding)))
          (list (list "i" "evil-insert") (list "a" "evil-append")
                (list "I" "evil-insert-line") (list "A" "evil-append-line")
                (list "o" "evil-open-below") (list "O" "evil-open-above")
                (list "S" "evil-substitute-line") (list "D" "evil-delete-to-end")
                (list "C" "evil-change-to-end") (list "Y" "evil-yank-line")
                (list "X" "evil-delete-char-backward") (list "r" "evil-replace-char")
                (list "J" "evil-join") (list "." "evil-repeat")
                (list "q" "evil-record-macro") (list "@" "evil-play-macro")
                (list "u" "undo") (list "C-r" "undo-redo")
                (list "z z" "recenter-top-bottom")))

(for-each (lambda (binding) (bind-key-in "evil-visual-mode" (car binding) (cadr binding)))
          (list (list "i" "evil-inner-object") (list "a" "evil-outer-object")
                (list "o" "evil-exchange-ends") (list "u" "evil-lowercase")
                (list "U" "evil-uppercase")))

(for-each (lambda (digit)
            (%evil-bind %evil-reading digit "digit-argument"))
          (list "1" "2" "3" "4" "5" "6" "7" "8" "9"))

(bind-key-in "evil-insert-mode" "ESC" "evil-leave-insert")
(bind-key-in "evil-visual-mode" "C-g" "evil-escape")
(bind-key-in "evil-motion-mode" "g r" "evil-refresh")
(bind-key-in "evil-motion-mode" "C-z" "evil-use-emacs-keys")
(bind-key-in "evil-emacs-mode" "C-z" "evil-use-emacs-keys")
