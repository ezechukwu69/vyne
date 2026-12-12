;; Registers, which hold a text or a place under a character, and keyboard macros. Evil
;; keeps its own in the same ones: what "a y copies, C-x r i a inserts, and Q plays what
;; C-x ( recorded.

;; Name -> a text, a list of what each cursor took, or a place: (list 'place buffer's
;; name, its file's path or #f, line).
(define %registers (hash))

(define (%set-registers! registers) (set! %registers registers))

(define (%keep-register! name held)
  (set! %registers (hash-insert %registers name held)))

(define (%place-held? held) (and (pair? held) (equal? (car held) 'place)))

;; What several cursors took as one text: a line each.
(define (%lines-of pieces)
  (foldl (lambda (piece text)
           (string-append text (if (ends-with? text "\n") "" "\n") piece))
         (car pieces)
         (cdr pieces)))

;; What the next key, which names a register, is for.
(define %register-then #f)

(define (%with-register! cx asking then)
  (set! %register-then then)
  (message! cx asking)
  (read-key! cx "register-take-key"))

(define-command "register-take-key" "killing"
  "Take the key that names the register a command asked for."
  "M-x r e g i s t e r - t a k e - k e y RET"
  (lambda (cx)
    (define data (command-data cx))
    (define then %register-then)
    (set! %register-then #f)
    (when (and then (pair? data))
      (if (= (string-length (car data)) 1)
          (then cx (car data))
          (message! cx (string-append "A register is named by one character, not " (car data)))))))

(define-command "copy-to-register" "killing"
  "Keep the text of the region in the register named by the key typed next. After C-u, remove it from the buffer too."
  "a b C-SPC C-a C-x r s a"
  (lambda (cx)
    (define taking (prefix-argument cx))
    (if (%chosen-ranges cx)
        (%with-register!
         cx "Copy to register: "
         (lambda (cx name)
           (define ranges (%merged (%chosen-ranges cx)))
           (define pieces
             (map (lambda (range) (buffer-substring cx (car range) (cadr range))) ranges))
           (%keep-register! name (if (null? (cdr pieces)) (car pieces) pieces))
           (when taking
             (for-each (lambda (range) (replace! cx (car range) (cadr range) "")) ranges))
           (%end-selecting! cx)
           (message! cx (string-append "Copied to register " name))))
        (%no-region cx))))
(bind-key "C-x r s" "copy-to-register")

(define-command "insert-register" "killing"
  "Insert the text in the register named by the key typed next at every cursor, replacing selections, and mark where it begins."
  "a b C-SPC C-a C-x r s a C-e C-x r i a"
  (lambda (cx)
    (%with-register!
     cx "Insert register: "
     (lambda (cx name)
       (define held (hash-try-get %registers name))
       (define cursors (selections cx))
       (cond
         [(or (not held) (%place-held? held))
          (message! cx (string-append "Register " name " holds no text"))]
         [(and (pair? held) (= (length held) (length cursors))) (%put-pieces! cx held)]
         [else
          (define text (if (pair? held) (%lines-of held) held))
          (%put-pieces! cx (map (lambda (cursor) text) cursors))])))))
(bind-key "C-x r i" "insert-register")

;;; Places

(define (%register-marker name) (string-append "register-" name))

(define-command "point-to-register" "killing"
  "Keep the cursor's place in the register named by the key typed next, for jump-to-register."
  "a C-x r SPC a"
  (lambda (cx)
    (%with-register!
     cx "Point to register: "
     (lambda (cx name)
       (define point (list-ref (%heads cx) (primary-selection cx)))
       (set-marker! cx (%register-marker name) point)
       (%keep-register! name
                        (list 'place (buffer-name cx) (buffer-path cx) (line-at cx point)))
       (message! cx (string-append "Place kept in register " name))))))
(bind-key "C-x r SPC" "point-to-register")

;; The register whose place the buffer now shown is to be at.
(define %register-arriving #f)

(define (%go-to-register! cx name)
  (define position (marker-position cx (%register-marker name)))
  (when position
    (push-mark! cx (%heads cx))
    (set-mark-active! cx #f)
    (select! cx (list (list position position)) 0)))

(define-command "jump-to-register" "killing"
  "Go to the place in the register named by the key typed next, showing its buffer or opening its file again."
  "a C-x r SPC a C-x r j a"
  (lambda (cx)
    (%with-register!
     cx "Jump to register: "
     (lambda (cx name)
       (define held (hash-try-get %registers name))
       (cond
         [(not (%place-held? held))
          (message! cx (string-append "Register " name " holds no place"))]
         [(equal? (cadr held) (buffer-name cx)) (%go-to-register! cx name)]
         [(buffer-id cx (cadr held))
          (set! %register-arriving name)
          (display-buffer cx (cadr held))
          (run-command! cx "register-arrive")]
         ;; Its marker went when its buffer was closed: the line it was set on is known.
         [(caddr held)
          (open-file! cx (caddr held))
          (show-at-line! cx (+ 1 (list-ref held 3)))]
         [else (message! cx "The buffer of that place is closed")])))))
(bind-key "C-x r j" "jump-to-register")

(define-command "register-arrive" "killing"
  "Go to the place jump-to-register showed this buffer for."
  "M-x r e g i s t e r - a r r i v e RET"
  (lambda (cx)
    (define name %register-arriving)
    (set! %register-arriving #f)
    (when name (%go-to-register! cx name))))

;;; Keyboard macros

;; Name -> keys, as feed-keys! takes them. One that is a command is under "M-x " and its
;; name, apart from those under a register's.
(define %macros (hash))
(define %macro-recording #f) ; (list name keys-typed-before)
(define %last-macro #f)      ; the name of the one recorded or played last

;; The name of the one recorded by C-x (, which no register has.
(define %macro-unnamed "")

(define (%start-macro! cx name)
  (set! %macro-recording (list name (key-count cx))))

(define (%keep-macro! name keys)
  (set! %macros (hash-insert %macros name keys))
  (set! %last-macro name))

;; Ends recording, leaving out the keys that did so: those of `stops` it ends with, or a
;; command run by name. Returns the name, or #f if it was too long to keep.
(define (%end-macro! cx stops)
  (define keys (keys-since cx (cadr %macro-recording)))
  (define name (car %macro-recording))
  (set! %macro-recording #f)
  (define typed (if keys (split-many keys " ") (list)))
  (define (without stop)
    (define left (- (length typed) (length (split-many stop " "))))
    (and (>= left 0)
         (equal? (string-join (list-tail typed left) " ") stop)
         (take typed left)))
  (define stopped (filter (lambda (kept) kept) (map without stops)))
  (cond
    [(not keys) (message! cx "Too many keys were typed to record them") #f]
    [else
     (define kept
       (if (pair? stopped)
           (car stopped)
           (let loop ([left (reverse typed)])
             (cond
               [(null? left) typed]
               [(equal? (car left) "M-x") (reverse (cdr left))]
               [else (loop (cdr left))]))))
     (%keep-macro! name (string-join kept " "))
     name]))

(define (%play-macro! cx name count)
  (define keys (hash-try-get %macros name))
  (set! %last-macro name)
  (unless (equal? keys "")
    (feed-keys! cx (trim (%repeated (min count 1000) (string-append keys " "))))))

(define-command "start-kbd-macro" "keys"
  "Record the keys you type from now on as a keyboard macro, until end-kbd-macro."
  "C-x ( a C-x )"
  (lambda (cx)
    (cond
      [(replaying-keys? cx) #f]
      [%macro-recording (message! cx "A macro is being recorded already: C-x ) ends it")]
      [else
       (%start-macro! cx %macro-unnamed)
       (message! cx "Recording a macro: C-x ) ends it")])))
(bind-key "C-x (" "start-kbd-macro")

(define-command "end-kbd-macro" "keys"
  "End the keyboard macro being recorded, for call-last-kbd-macro to play."
  "C-x ( a C-x )"
  (lambda (cx)
    (cond
      [(not %macro-recording) (message! cx "No macro is being recorded")]
      [(%end-macro! cx (command-keys cx "end-kbd-macro"))
       (message! cx "Macro recorded: C-x e plays it")])))
(bind-key "C-x )" "end-kbd-macro")

(define-command "call-last-kbd-macro" "keys"
  "Play the keyboard macro recorded or played last, as many times as the argument says. Then e alone plays it again. While one is being recorded, end it first."
  "C-x ( a C-x ) C-u 3 C-x e e"
  (lambda (cx)
    (when %macro-recording
      (%end-macro! cx (command-keys cx "call-last-kbd-macro")))
    (cond
      [(not %last-macro) (message! cx "No macro has been recorded")]
      [else
       (%play-macro! cx %last-macro (max 0 (or (prefix-argument cx) 1)))
       (run-after-keys! cx "offer-kbd-macro")])))
(bind-key "C-x e" "call-last-kbd-macro")

(define-command "offer-kbd-macro" "keys"
  "Have e alone play the last keyboard macro again, if it is the next key."
  "M-x o f f e r - k b d - m a c r o RET"
  (lambda (cx) (offer-key! cx "e" "call-last-kbd-macro")))

(%document! "define-kbd-macro!"
            "keys"
            "name keys"
            "Make a command of a name that plays keys, written as bind-key reads them, as many times as its argument says. In your init file it keeps a macro for good; name-last-kbd-macro shows the line to put there."
            "(define-kbd-macro! \"comment-out\" \"C-a / / SPC C-n\")")

(define (define-kbd-macro! name keys)
  (define held (string-append "M-x " name))
  (set! %macros (hash-insert %macros held keys))
  (define-command name "keys"
    (string-append "Play the keyboard macro " keys ".")
    (string-append "M-x " (string-join (map (lambda (c) (list->string (list c)))
                                            (string->list name))
                                       " ")
                   " RET")
    (lambda (cx) (%play-macro! cx held (max 0 (or (prefix-argument cx) 1))))))

(define-command "name-last-kbd-macro" "keys"
  "Make a command, under a name you type, of the keyboard macro recorded or played last. It lasts as long as this run of Vyne; what it says is the line that keeps it in your init file."
  "C-x ( a C-x ) C-x C-k n a g a i n RET"
  (lambda (cx)
    (define name (prompt-answer cx))
    (define keys (and %last-macro (hash-try-get %macros %last-macro)))
    (cond
      [(not keys) (message! cx "No macro has been recorded")]
      [(not name) (prompt-text! cx "Name for the last macro: " "name-last-kbd-macro" "")]
      [(or (equal? (trim name) "") (> (length (split-many name " ")) 1))
       (message! cx "The name of a command is one word")]
      ;; command-names leaves these out, so they are not found below.
      [(starts-with? name "%") (message! cx "Names beginning with % are Vyne's own")]
      [(and (member name (command-names cx)) (not (hash-contains? %macros (string-append "M-x " name))))
       (message! cx (string-append "There is a command called " name " already"))]
      [else
       (define-kbd-macro! name keys)
       (message! cx (string-append "(define-kbd-macro! " (%written name) " " (%written keys) ")"))])))
(bind-key "C-x C-k n" "name-last-kbd-macro")
