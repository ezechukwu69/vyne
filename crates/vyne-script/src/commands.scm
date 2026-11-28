;; Vyne's built-in commands and their Emacs keys. Each command's example is a key
;; sequence that shows it at work. See docs/features/scheme-runtime.md.

;; Typing, moving and deleting run Rust helpers, so that those keys never wait for
;; Scheme. Defining one of these names again with define-command replaces it.
(define (built-in name category description example)
  (define-helper-command name name category description example #t))

;; Typing is not offered in the command menu: picked there, it would insert nothing.
(define-helper-command "self-insert-command" "self-insert-command"
  "editing"
  "Insert the typed text at every cursor, replacing selections."
  "a"
  #f)

(built-in "newline" "editing"
  "Break the line at every cursor."
  "a RET b")
(bind-key "RET" "newline")

(built-in "delete-backward-char" "editing"
  "Delete the character before every cursor, or the selections."
  "a b DEL")
(bind-key "DEL" "delete-backward-char")

(built-in "delete-char" "editing"
  "Delete the character after every cursor, or the selections."
  "a b C-b C-d")
(bind-key "C-d" "delete-char")
(bind-key "<delete>" "delete-char")

(built-in "forward-char" "movement"
  "Move every cursor forward one character."
  "a C-b C-f")
(bind-key "C-f" "forward-char")
(bind-key "<right>" "forward-char")

(built-in "backward-char" "movement"
  "Move every cursor back one character."
  "a b C-b")
(bind-key "C-b" "backward-char")
(bind-key "<left>" "backward-char")

(built-in "next-line" "movement"
  "Move every cursor down one line."
  "a RET b M-< C-n")
(bind-key "C-n" "next-line")
(bind-key "<down>" "next-line")

(built-in "previous-line" "movement"
  "Move every cursor up one line."
  "a RET b C-p")
(bind-key "C-p" "previous-line")
(bind-key "<up>" "previous-line")

(built-in "move-beginning-of-line" "movement"
  "Move every cursor to the start of its line."
  "a b C-a")
(bind-key "C-a" "move-beginning-of-line")
(bind-key "<home>" "move-beginning-of-line")

(built-in "move-end-of-line" "movement"
  "Move every cursor to the end of its line."
  "a b C-a C-e")
(bind-key "C-e" "move-end-of-line")
(bind-key "<end>" "move-end-of-line")

(built-in "beginning-of-buffer" "movement"
  "Move to the start of the buffer."
  "a b M-<")
(bind-key "M-<" "beginning-of-buffer")

(built-in "end-of-buffer" "movement"
  "Move to the end of the buffer."
  "a M-< M->")
(bind-key "M->" "end-of-buffer")

;; The rest are written here.

(define-command "undo" "editing"
  "Undo your latest change in this buffer."
  "a C-/"
  (lambda (cx) (undo! cx)))
(bind-key "C-/" "undo")
(bind-key "C-_" "undo")
(bind-key "C-x u" "undo")

(define-command "undo-redo" "editing"
  "Redo the change you last undid in this buffer."
  "a C-/ C-M-_"
  (lambda (cx) (redo! cx)))
(bind-key "C-M-_" "undo-redo")

(define-command "save-buffer" "files"
  "Save the buffer to its file."
  "a C-x C-s"
  (lambda (cx) (save! cx)))
(bind-key "C-x C-s" "save-buffer")

(define-command "save-buffer-anyway" "files"
  "Save the buffer to its file even if the file has changed on disk."
  "a C-x M-s"
  (lambda (cx) (save-anyway! cx)))
(bind-key "C-x M-s" "save-buffer-anyway")

(define-command "recover-this-file" "files"
  "Put back the unsaved changes an earlier run of the server kept for this file."
  "C-x M-r"
  (lambda (cx) (recover! cx)))
(bind-key "C-x M-r" "recover-this-file")

(define-command "discard-recovery-data" "files"
  "Remove the unsaved changes an earlier run of the server kept for this file."
  "C-x M-k"
  (lambda (cx) (discard-recovery! cx)))
(bind-key "C-x M-k" "discard-recovery-data")

(define-command "view-echo-area-messages" "buffers"
  "Show the messages buffer, which keeps what the message area has said."
  "C-h e"
  (lambda (cx) (display-buffer cx "*messages*")))
(bind-key "C-h e" "view-echo-area-messages")

;; Shows the buffer that many places after this one in the list of buffers, which
;; is in the order they were opened and wraps around.
(define (%show-neighbouring-buffer cx step)
  (define names (buffer-names cx))
  (define here (buffer-name cx))
  (define (place rest at)
    (if (equal? (car rest) here) at (place (cdr rest) (+ at 1))))
  (if (member here names)
      (let ([there (+ (place names 0) step (length names))])
        (display-buffer cx (list-ref names (modulo there (length names)))))
      ;; A prompt's input is none of them.
      (message! cx "A prompt has no neighbouring buffer")))

(define-command "next-buffer" "buffers"
  "Show the buffer opened after this one, or the first after the last."
  "C-x <right>"
  (lambda (cx) (%show-neighbouring-buffer cx 1)))
(bind-key "C-x <right>" "next-buffer")

(define-command "previous-buffer" "buffers"
  "Show the buffer opened before this one, or the last before the first."
  "C-x <left>"
  (lambda (cx) (%show-neighbouring-buffer cx -1)))
(bind-key "C-x <left>" "previous-buffer")

;; Commands that ask something run again with the answer.

(define-command "execute-extended-command" "commands"
  "Run a command chosen by name."
  "M-x"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (run-command! cx chosen)
        (prompt! cx "M-x " "execute-extended-command" (command-list cx)))))
(bind-key "M-x" "execute-extended-command")

(define-command "switch-to-buffer" "buffers"
  "Show a buffer chosen by name."
  "C-x b RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (define here (buffer-name cx))
    (if chosen
        (display-buffer cx chosen)
        ;; The others first, so that RET alone goes to another buffer.
        (prompt! cx "Switch to buffer: " "switch-to-buffer"
                 (append (filter (lambda (name) (not (equal? name here))) (buffer-names cx))
                         (list here))))))
(bind-key "C-x b" "switch-to-buffer")

(define-command "find-file" "files"
  "Show a file chosen by its path, creating it when first saved if it is not there."
  "C-x C-f C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (open-file! cx chosen)
        (prompt-file! cx "Find file: " "find-file" (buffer-directory cx)))))
(bind-key "C-x C-f" "find-file")

;; The keys of a prompt. Choosing runs Rust helpers, so that it never waits.
(define (in-prompt name description example)
  (define-helper-command name name "prompts" description example #f))

(in-prompt "minibuffer-accept"
  "Answer the prompt with the selected candidate; on a directory, go into it."
  "C-x b RET")
(bind-key-in "minibuffer" "RET" "minibuffer-accept")

(in-prompt "minibuffer-accept-input"
  "Answer the prompt with the input as it is, whatever is selected."
  "C-x C-f x M-RET")
(bind-key-in "minibuffer" "M-RET" "minibuffer-accept-input")

(in-prompt "minibuffer-next-candidate"
  "Select the next candidate."
  "C-x b C-n C-g")
(bind-key-in "minibuffer" "C-n" "minibuffer-next-candidate")
(bind-key-in "minibuffer" "<down>" "minibuffer-next-candidate")

(in-prompt "minibuffer-previous-candidate"
  "Select the previous candidate."
  "C-x b C-p C-g")
(bind-key-in "minibuffer" "C-p" "minibuffer-previous-candidate")
(bind-key-in "minibuffer" "<up>" "minibuffer-previous-candidate")

(in-prompt "minibuffer-insert-candidate"
  "Make the input the selected candidate."
  "C-x b TAB C-g")
(bind-key-in "minibuffer" "TAB" "minibuffer-insert-candidate")

;; The mark and the kill ring. The region is what is selected, or else what lies
;; between each cursor and its mark.

(define (%heads cx)
  (map (lambda (selection) (list-ref selection 1)) (selections cx)))

(define (%select-at cx positions)
  (define primary (min (primary-selection cx) (- (length positions) 1)))
  (select! cx (map (lambda (at) (list at at)) positions) primary))

;; The marks and cursors that belong together: all of them if there are as many of
;; one as of the other, and otherwise the primary ones.
(define (%paired cx marks)
  (define heads (%heads cx))
  (define (nth list index) (list-ref list (min index (- (length list) 1))))
  (if (= (length marks) (length heads))
      (map list marks heads)
      (list (list (nth marks (primary-selection cx))
                  (nth heads (primary-selection cx))))))

;; Each pair of positions in order, or #f if there is no region.
(define (%region cx)
  (define (ordered pair)
    (list (apply min pair) (apply max pair)))
  (define chosen (selections cx))
  (cond
    [(not (equal? (filter (lambda (s) (not (= (car s) (cadr s)))) chosen) '()))
     (map ordered chosen)]
    [(mark cx) (map ordered (%paired cx (mark cx)))]
    [else #f]))

;; Ranges in order, with those that overlap made one.
(define (%merged ranges)
  (define (join done rest)
    (cond
      [(null? rest) (reverse done)]
      [(and (pair? done) (< (car (car rest)) (cadr (car done))))
       (join (cons (list (car (car done))
                         (max (cadr (car done)) (cadr (car rest))))
                   (cdr done))
             (cdr rest))]
      [else (join (cons (car rest) done) (cdr rest))]))
  (join '() (sort ranges (lambda (a b) (< (car a) (car b))))))

(define (%texts cx ranges)
  (map (lambda (range) (buffer-substring cx (car range) (cadr range))) ranges))

;; Where a position is once the ranges, which do not overlap, are gone.
(define (%after-removing ranges at)
  (define (gone range)
    (max 0 (- (min at (cadr range)) (car range))))
  (- at (apply + (map gone ranges))))

;; Removes the ranges, keeping their text, and leaves cursors with nothing
;; selected. Killing again at once adds to the kill.
(define (%kill cx ranges direction)
  (define merged (%merged ranges))
  (define heads (%heads cx))
  (for-each (lambda (range) (replace! cx (car range) (cadr range) "")) merged)
  (kill! cx (%texts cx merged) (if (last-command-killed? cx) direction "new"))
  (%select-at cx (map (lambda (at) (%after-removing merged at)) heads)))

;; Whether the primary cursor is at the start of its region, so that the region
;; goes before a kill made just now.
(define (%backward? cx)
  (define primary (list-ref (selections cx) (primary-selection cx)))
  (define marks (mark cx))
  (cond
    [(not (= (car primary) (cadr primary))) (< (cadr primary) (car primary))]
    [marks (let ([pair (car (%paired cx marks))])
             (< (cadr pair) (car pair)))]
    [else #f]))

(define (%no-region cx)
  (message! cx "The mark is not set, so there is no region"))

(define-command "set-mark-command" "editing"
  "Mark the places of the cursors, and select from them as you move; again, to stop."
  "C-SPC"
  (lambda (cx)
    (define heads (%heads cx))
    (if (and (mark-active? cx) (equal? (mark cx) heads))
        (set-mark-active! cx #f)
        (begin
          (set-mark! cx heads)
          (set-mark-active! cx #t)))
    (%select-at cx heads)))
(bind-key "C-SPC" "set-mark-command")
;; What a terminal sends for C-SPC.
(bind-key "C-@" "set-mark-command")

(define-command "exchange-point-and-mark" "editing"
  "Put the cursor where the mark is and the mark where the cursor was, selecting between."
  "C-SPC C-x C-x"
  (lambda (cx)
    (define marks (mark cx))
    (if marks
        (let ([pairs (%paired cx marks)])
          (set-mark! cx (map cadr pairs))
          (set-mark-active! cx #t)
          (select! cx
                   (map (lambda (pair) (list (cadr pair) (car pair))) pairs)
                   (min (primary-selection cx) (- (length pairs) 1))))
        (message! cx "No mark is set in this buffer"))))
(bind-key "C-x C-x" "exchange-point-and-mark")

(define-command "mark-whole-buffer" "editing"
  "Select the whole buffer, with the cursor at its start."
  "C-x h"
  (lambda (cx)
    (set-mark! cx (list (buffer-size cx)))
    (set-mark-active! cx #t)
    (select! cx (list (list (buffer-size cx) 0)) 0)))
(bind-key "C-x h" "mark-whole-buffer")

(define-command "kill-region" "killing"
  "Remove the region, keeping it to be yanked."
  "C-x h C-w"
  (lambda (cx)
    (define region (%region cx))
    (if region
        (%kill cx region (if (%backward? cx) "before" "after"))
        (%no-region cx))))
(bind-key "C-w" "kill-region")

(define-command "kill-ring-save" "killing"
  "Keep a copy of the region to be yanked."
  "C-x h M-w"
  (lambda (cx)
    (define region (%region cx))
    (if region
        (begin
          (copy! cx (%texts cx (%merged region)))
          (set-mark-active! cx #f)
          (%select-at cx (%heads cx)))
        (%no-region cx))))
(bind-key "M-w" "kill-ring-save")

(define (%blank? text)
  (equal? (trim text) ""))

(define-command "kill-line" "killing"
  "Remove the rest of the line, or the line break if only blanks are left before it."
  "a C-a C-k"
  (lambda (cx)
    (define (to-kill at)
      (define line (line-at cx at))
      (define end (line-end cx line))
      (list at
            (if (and (< (+ line 1) (line-count cx))
                     (%blank? (buffer-substring cx at end)))
                (line-start cx (+ line 1))
                end)))
    (define ranges (map to-kill (%heads cx)))
    (if (equal? (filter (lambda (r) (< (car r) (cadr r))) ranges) '())
        (message! cx "End of buffer")
        (%kill cx ranges "after"))))
(bind-key "C-k" "kill-line")

(define-command "kill-word" "killing"
  "Remove from each cursor to the end of the word after it."
  "a C-a M-d"
  (lambda (cx)
    (define ranges (map (lambda (at) (list at (next-word cx at))) (%heads cx)))
    (if (equal? (filter (lambda (r) (< (car r) (cadr r))) ranges) '())
        (message! cx "End of buffer")
        (%kill cx ranges "after"))))
(bind-key "M-d" "kill-word")

(define-command "backward-kill-word" "killing"
  "Remove from each cursor back to the start of the word before it."
  "a M-DEL"
  (lambda (cx)
    (define ranges (map (lambda (at) (list (previous-word cx at) at)) (%heads cx)))
    (if (equal? (filter (lambda (r) (< (car r) (cadr r))) ranges) '())
        (message! cx "Beginning of buffer")
        (%kill cx ranges "before"))))
(bind-key "M-DEL" "backward-kill-word")

(define-command "yank" "killing"
  "Insert the latest kill at every cursor, replacing selections, and mark where it begins."
  "a C-a C-k C-y"
  (lambda (cx)
    (define pieces (kill-ring-ref cx 0))
    (define (place chosen pieces moved starts ends)
      (if (null? chosen)
          (begin
            (set-mark! cx (reverse starts))
            (set-mark-active! cx #f)
            (%select-at cx (reverse ends))
            (yanked! cx 0))
          (let* ([from (apply min (car chosen))]
                 [to (apply max (car chosen))]
                 [size (text-size cx (car pieces))]
                 [start (+ from moved)])
            (replace! cx from to (car pieces))
            (place (cdr chosen) (cdr pieces) (+ moved (- size (- to from)))
                   (cons start starts) (cons (+ start size) ends)))))
    (if pieces
        (place (selections cx) pieces 0 '() '())
        (message! cx "The kill ring is empty"))))
(bind-key "C-y" "yank")

(define-command "yank-pop" "killing"
  "Replace what was just yanked with the kill before it, going round to the latest."
  "a C-a C-k C-y M-y"
  (lambda (cx)
    (define back (last-command-yanked cx))
    (define marks (mark cx))
    (define end (car (%heads cx)))
    (cond
      [(not back) (message! cx "The command before was not a yank")]
      [(> (length (selections cx)) 1)
       (message! cx "Only one cursor can go through the kills")]
      ;; Only what was yanked is replaced, not what others typed since.
      [(not (and marks
                 (<= (car marks) end)
                 (equal? (buffer-substring cx (car marks) end)
                         (car (kill-ring-ref cx back)))))
       (message! cx "The yanked text has changed")]
      [else
       (let* ([next (modulo (+ back 1) (kill-ring-length cx))]
              [piece (car (kill-ring-ref cx next))]
              [start (car marks)])
         (replace! cx start end piece)
         (set-mark! cx (list start))
         (%select-at cx (list (+ start (text-size cx piece))))
         (yanked! cx next))])))
(bind-key "M-y" "yank-pop")

;; Moving by words and by windows, and inserting a tab, run directly in the core.
(built-in "forward-word" "movement"
  "Move every cursor to the end of the word after it." "a C-a M-f")
(bind-key "M-f" "forward-word")

(built-in "backward-word" "movement"
  "Move every cursor to the start of the word before it." "a M-b")
(bind-key "M-b" "backward-word")

(built-in "scroll-up-command" "movement"
  "Show the text further down, keeping two lines in view." "a RET b RET c M-< C-v")
(bind-key "C-v" "scroll-up-command")
(bind-key "<next>" "scroll-up-command")

(built-in "scroll-down-command" "movement"
  "Show the text further up, keeping two lines in view."
  "a RET b RET c M-< C-v M-v")
(bind-key "M-v" "scroll-down-command")
(bind-key "<prior>" "scroll-down-command")

(built-in "insert-tab" "editing"
  "Insert a tab at every cursor." "TAB")
(bind-key "TAB" "insert-tab")

(define-command "keyboard-quit" "session"
  "Cancel: drop extra cursors and selections."
  "C-g"
  (lambda (cx)
    ;; The head of the primary selection stays, as the only cursor.
    (define primary (list-ref (selections cx) (primary-selection cx)))
    (define head (list-ref primary 1))
    ;; So does its mark, where each cursor has one.
    (define marks (mark cx))
    (if (and marks (= (length marks) (length (selections cx))))
        (set-mark! cx (list (list-ref marks (primary-selection cx))))
        #f)
    (select! cx (list (list head head)) 0)
    (set-mark-active! cx #f)
    (message! cx "Quit")))
(bind-key "C-g" "keyboard-quit")

(define-command "save-buffers-kill-client" "session"
  "Disconnect this client. The server keeps running."
  "C-x C-c"
  (lambda (cx) (disconnect! cx)))
(bind-key "C-x C-c" "save-buffers-kill-client")
