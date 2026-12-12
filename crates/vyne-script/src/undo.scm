;; The undo history as a whole: text undone and then typed over is kept on a branch that
;; undo and redo do not reach. undo-earlier and undo-later step through every state in the
;; order it was made, and undo-history lists them beside what each looked like.

(define-command "undo-earlier" "editing"
  "Go to the state the text was in before this one was made, whether or not undo reaches it: what you undid and then typed over comes back. An argument goes back as many states."
  "a C-/ b M-_"
  (lambda (cx) (undo-to! cx "steps" (- 0 (or (prefix-argument cx) 1)))))
(bind-key "M-_" "undo-earlier")

(define-command "undo-later" "editing"
  "Go to the state of the text made after this one, as undo-earlier goes to the one made before. An argument goes on as many states."
  "a C-/ M-+"
  (lambda (cx) (undo-to! cx "steps" (or (prefix-argument cx) 1))))
(bind-key "M-+" "undo-later")

;;; The list, after the design's stashes: the states, and what the one chosen holds beside.

(define %undo-name "*undo history*")
(define %undo-model "undo history")

(define-major-mode "undo-history-mode" "Undo history"
  "Show this buffer as a list of the states of a text."
  (list %undo-name))
(display-rule! 'undo-history (list 'name %undo-name) (list 'this-window) #f #t)
(set-setting-for! (list 'mode 'undo-history-mode) 'line-numbers 'off)

;; The name and number of the buffer whose states are listed, and the states, as
;; undo-states! tells them.
(define %undo-of (list "" 0))
(define %undo-states (list))

(define (%undo-rows strings)
  (if (< (length strings) 6)
      (list)
      (cons (take strings 6) (%undo-rows (list-tail strings 6)))))

;; A change's text on one line, with its line breaks shown.
(define (%undo-line text)
  (define shown (string-replace (string-replace text "\n" "⏎") "\t" " "))
  (if (> (string-length shown) 34) (string-append (substring shown 0 33) "…") shown))

(define (%undo-row one now)
  (define reach (list-ref one 2))
  (define inserted (list-ref one 4))
  (define removed (list-ref one 5))
  (define here (equal? reach "now"))
  (ui-table-row
   (list-ref one 0)
   (if here "●" " ")
   (list (if (equal? (list-ref one 1) "")
             "before"
             (vc-blame-age now (string->number (list-ref one 1))))
         'ui-muted)
   ;; Before the change, which is what a narrow window may cut short.
   (list (string-append (if (equal? reach "") "other branch" reach)
                        (if (equal? (list-ref one 3) "1") "  saved" ""))
         (if here 'ui-text 'ui-muted))
   (cond
     [(equal? (list-ref one 1) "") (list "the text as it was" 'ui-muted)]
     [else
      (append (if (equal? removed "")
                  (list)
                  (list (list (string-append "− " (%undo-line removed) "  ") 'error)))
              (if (equal? inserted "")
                  (list)
                  (list (list (string-append "+ " (%undo-line inserted)) 'success))))])))

(define (%undo-count)
  (define count (length %undo-states))
  (string-append (number->string count) (if (= count 1) " state" " states")))

(define (%undo-pane lines)
  (map (lambda (line)
         (define sign (substring line 0 1))
         (define said (substring line 1 (string-length line)))
         (text (string-append (cond [(equal? sign "+") "+ "] [(equal? sign "-") "− "] [else "  "])
                              (string-replace said "\t" "    "))
               'face
               (cond [(equal? sign "+") 'diff-added] [(equal? sign "-") 'diff-removed] [else 'ui-text])))
       lines))

(define-component "undo-history"
  (lambda (state)
    (define (cap key label)
      (list (text (%ui-keycaps key)) (text label 'face 'ui-muted)))
    (framed
     (list 'border 'none 'full #t)
     (framed (list 'border 'none 'padding 1)
             (row (list 'gap 2)
                  (text " Undo history" 'face 'ui-heading)
                  (text (string-append (car %undo-of) "  ·  " (%undo-count)) 'face 'ui-muted)))
     (ui-split
      'row (hash-ref state 'divide)
      (framed (list 'border 'none 'padding 1 'grow #t)
              (row (list 'grow #t)
                   (spacer 1)
                   (ui-table %undo-model (list "" "" "" "")
                             'label "Undo history"
                             'rows 1
                             'grow #t
                             'on-activate "undo-history-take"
                             'on-select "undo-history-show"
                             'focus #t)))
      (framed (list 'border 'none 'padding 1 'background 'agenda-panel)
              (row (list 'gap 0)
                   (spacer 1)
                   (apply column (cons (list 'gap 0) (%undo-pane (hash-ref state 'lines)))))))
     (framed (list 'border 'none 'background 'agenda-panel)
             (separator)
             (apply row
                    (append
                     (list (list 'gap 1) (spacer 1))
                     (cap "RET" "take")
                     (cap "g" "read again")
                     (cap "q" "leave as it was")
                     (list (%ui-grow)
                           (text (string-append " " (%undo-count) " ") 'face 'chip-muted)
                           (text "Undo history " 'face 'ui-muted)))))))
  (lambda (state event) state)
  (hash 'lines (list) 'divide 88))

(define-command "undo-history" "editing"
  "List the states your changes have brought this buffer's text through, the newest first, with how undo reaches each, and show what the one at the cursor looked like beside them, with what its change did. Those you undid and then typed over are on another branch, and are there too. RET takes the text to the state at the cursor, g reads the list again, and q leaves the text as it is."
  "a C-x U q"
  (lambda (cx)
    (define name (buffer-name cx))
    (unless (equal? name %undo-name)
      (set! %undo-of (list name (buffer-id cx name))))
    (undo-states! cx (cadr %undo-of) "undo-history-read")))
(bind-key "C-x U" "undo-history")

(define-command "undo-history-read" "editing"
  "Show the states of a text that undo-states! has told of, or what one of them looked like."
  "M-x u n d o - h i s t o r y - r e a d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define what (if (pair? data) (car data) ""))
    (cond
      [(equal? what "undo-states")
       (set! %undo-states (%undo-rows (cddr data)))
       (define now (quotient (vc-now-ms) 1000))
       (define here
         (filter (lambda (one) (equal? (list-ref one 2) "now")) %undo-states))
       (define at (car (if (null? here) (car %undo-states) (car here))))
       (ui-open! cx "undo-history" %undo-name)
       (ui-model-set! cx %undo-name %undo-model
                      (map (lambda (one) (%undo-row one now)) %undo-states))
       (ui-model-view! cx %undo-name %undo-model at (list))
       (display-buffer cx %undo-name)
       (%undo-show! cx at)]
      [(equal? what "undo-text")
       (define lines
         (if (equal? (caddr data) "blocked")
             (list (string-append " Changes by " (cadddr data) " are in the way"))
             (cdddr data)))
       (define width (or (window-width cx (current-window cx)) 150))
       ;; The states need about 50 columns; the text has what a narrow window leaves.
       (ui-set-state! cx %undo-name
                      (hash 'lines lines 'divide (max 50 (min 88 (quotient (* width 55) 100)))))]
      [else void])))

(define (%undo-show! cx state)
  (undo-text! cx (cadr %undo-of) (string->number state) "undo-history-read"))

;; The state of the row the cursor is on, or #f.
(define (%undo-at cx)
  (define data (command-data cx))
  (if (> (length data) 1)
      (list-ref data 1)
      (ui-model-cursor cx %undo-name %undo-model)))

(define-command "undo-history-show" "editing"
  "Show what the state of the text that the cursor moved to looked like."
  "M-x u n d o - h i s t o r y - s h o w RET"
  (lambda (cx)
    (define state (and (equal? (buffer-name cx) %undo-name) (%undo-at cx)))
    (when state (%undo-show! cx state))))

(define-command "undo-history-next" "editing"
  "Move the cursor to the next row of the undo history, the state made before."
  "a C-x U n q"
  (lambda (cx) (feed-keys! cx "<down>")))

(define-command "undo-history-previous" "editing"
  "Move the cursor to the row before it in the undo history, the state made after."
  "a C-x U p q"
  (lambda (cx) (feed-keys! cx "<up>")))

;; The state chosen, until the buffer it is of is shown again.
(define %undo-taking #f)

(define-command "undo-history-take" "editing"
  "Take the text to the state at the cursor of the list, and close the list."
  "a C-/ C-x U <up> RET"
  (lambda (cx)
    (define state (and (equal? (buffer-name cx) %undo-name) (%undo-at cx)))
    (cond
      [(not state) (message! cx "No state is chosen")]
      [else
       (display-buffer cx (car %undo-of))
       (set! %undo-taking state)
       (run-command! cx "undo-history-taken")])))

(define-command "undo-history-taken" "editing"
  "Take the text to the state chosen, once its buffer is shown again."
  "M-x u n d o - h i s t o r y - t a k e n RET"
  (lambda (cx)
    (define state %undo-taking)
    (set! %undo-taking #f)
    (when (and state (equal? (buffer-name cx) (car %undo-of)))
      (undo-to! cx "state" (string->number state)))))

(for-each
 (lambda (binding) (bind-key-in "undo-history-mode" (car binding) (cadr binding)))
 (list (list "RET" "undo-history-take")
       (list "n" "undo-history-next")
       (list "j" "undo-history-next")
       (list "p" "undo-history-previous")
       (list "k" "undo-history-previous")
       (list "g" "undo-history")
       (list "q" "quit-window")))

(define-reload! "undo-history-mode" "undo-history")
