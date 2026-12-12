;; Several cursors at once. The commands that move and edit act at every one of them,
;; and what they change is undone as one step: see docs/features/text-model.md.

;; The most places selected at once by a command that selects every one.
(define %most-cursors 10000)

;; The selections, each as its start and end.
(define (%selected-ranges cx)
  (map (lambda (range) (list (apply min range) (apply max range))) (selections cx)))

(define (%select-ranges cx ranges main)
  (set-mark-active! cx #f)
  (select! cx ranges main))

;; How the commands below, and those on rectangles and registers, read what is selected,
;; select matches, and are done with what was selected. Evil's states, where
;; a selection takes the character at the cursor, have their own ways.
(define %read-ranges %selected-ranges)
(define %take-ranges %select-ranges)

(define (%unmark! cx) (set-mark-active! cx #f))
(define %end-selecting! %unmark!)

(define (%match-selecting! read take end)
  (set! %read-ranges (or read %selected-ranges))
  (set! %take-ranges (or take %select-ranges))
  (set! %end-selecting! (or end %unmark!)))

(define (%chosen? range)
  (< (car range) (cadr range)))

;; What is selected, or else the region of each cursor. #f without either.
(define (%chosen-ranges cx)
  (define chosen (filter %chosen? (%read-ranges cx)))
  (if (pair? chosen) chosen (%region cx)))

;; The text to look for, whether only whole words of it count, and the range it was
;; taken from: the main selection or, with nothing selected, the word at the main
;; cursor. #f where there is none.
(define (%sought cx)
  (define main (list-ref (%read-ranges cx) (primary-selection cx)))
  (define word (word-at cx (cadr main)))
  (define range (if (%chosen? main) main word))
  (and range
       (list (buffer-substring cx (car range) (cadr range))
             (equal? range word)
             range)))

;; The first match of those sought, looking one way from the end of a range and on from
;; the other end of the buffer, that is none of the ranges taken. #f if there is none.
(define (%next-match cx sought taken forward)
  (define size (buffer-size cx))
  (define limit (if forward 1 -1))
  (define (look start end)
    (define found (text-matches cx (car sought) start end (cadr sought) limit))
    (and (not (null? found)) (car found)))
  (define (taken? found)
    (not (null? (filter (lambda (range)
                          (and (< (car found) (cadr range)) (< (car range) (cadr found))))
                        taken))))
  (let loop ([at (if forward (cadr (caddr sought)) (car (caddr sought)))] [wrapped #f])
    (define found (if forward (look at size) (look 0 at)))
    (cond
      [(and found (not (taken? found)))
       found]
      [found (loop (if forward (cadr found) (car found)) wrapped)]
      [wrapped #f]
      [else (loop (if forward 0 size) #t)])))

;; Selects the next match that way as well, as the main selection. Without skip, what
;; was the main selection stays selected.
(define (%add-match cx forward skip)
  (define sought (%sought cx))
  (cond
    [(not sought) (message! cx "There is no word here")]
    [else
     (define chosen (%read-ranges cx))
     (define main (primary-selection cx))
     (define others
       (append (take chosen main) (drop chosen (+ main 1))))
     (define found (%next-match cx sought (cons (caddr sought) others) forward))
     (define kept (if (and skip found) others (append others (list (caddr sought)))))
     (unless found (message! cx "No other match"))
     (define all (if found (append kept (list found)) kept))
     (%take-ranges cx all (- (length all) 1))]))

(define-command "add-next-match" "selections"
  "Select the next place that has the selected text too, or with nothing selected the word at the cursor and the next place that has it. What you type then goes to all of them. Whole words are looked for when a whole word is selected, and capitals count."
  "a b SPC a b SPC a b C-a M-n M-n"
  (lambda (cx) (%add-match cx #t #f)))
(bind-key "M-n" "add-next-match")

(define-command "add-previous-match" "selections"
  "Select the place before that has the selected text too, as add-next-match does the next."
  "a b SPC a b M-p"
  (lambda (cx) (%add-match cx #f #f)))
(bind-key "M-p" "add-previous-match")

(define-command "skip-match" "selections"
  "Leave the match last selected out, and select the next one in its place."
  "a b SPC a b SPC a b C-a M-n M-'"
  (lambda (cx) (%add-match cx #t #t)))
(bind-key "M-'" "skip-match")

;; Selects the matches found in a range, the one at the cursor, or else the nearest
;; after it, as the main one.
(define (%select-matches cx text words start end)
  (define found (text-matches cx text start end words %most-cursors))
  (define at (cadr (list-ref (%read-ranges cx) (primary-selection cx))))
  (cond
    [(null? found) (message! cx (string-append "No match for " text))]
    [else
     (define before (length (filter (lambda (range) (< (cadr range) at)) found)))
     (%take-ranges cx found (min before (- (length found) 1)))
     (when (= (length found) %most-cursors)
       (message! cx
                 (string-append "Only the first " (number->string %most-cursors)
                                " matches are selected")))]))

(define-command "select-all-matches" "selections"
  "Select every place in the buffer that has the selected text or, with nothing selected, the word at the cursor, as add-next-match does one at a time."
  "a b SPC a b SPC a b C-x c a"
  (lambda (cx)
    (define sought (%sought cx))
    (if sought
        (%select-matches cx (car sought) (cadr sought) 0 (buffer-size cx))
        (message! cx "There is no word here"))))
(bind-key "C-x c a" "select-all-matches")

(define-command "select-matches-in-region" "selections"
  "Ask for a text and select every place in the region that has it, or in the buffer without a region."
  "a , b , c C-x h C-x c r , RET"
  (lambda (cx)
    (define asked (command-data cx))
    (define answer (prompt-answer cx))
    (cond
      [(not answer)
       (prompt-text! cx "Select each: " "select-matches-in-region" "")]
      [(equal? answer "") (message! cx "Nothing to look for")]
      [else
       (define chosen (filter %chosen? (%read-ranges cx)))
       (define range
         (if (null? chosen)
             (list 0 (buffer-size cx))
             (list (car (car chosen)) (cadr (car (reverse chosen))))))
       (%select-matches cx answer #f (car range) (cadr range))])))
(bind-key "C-x c r" "select-matches-in-region")

(%built-in "add-cursor-below" "selections"
  "Add a cursor on the line below the last one, in the same column. An argument adds as many."
  "a RET b RET c M-< C-M-n C-M-n")
(bind-key "C-M-n" "add-cursor-below")

(%built-in "add-cursor-above" "selections"
  "Add a cursor on the line above the first one, in the same column. An argument adds as many."
  "a RET b RET c C-M-p C-M-p")
(bind-key "C-M-p" "add-cursor-above")

(%built-in "add-cursor-on-each-line" "selections"
  "Put a cursor on every line of the region, in the column of the cursor."
  "a RET b RET c C-x h C-x c l")
(bind-key "C-x c l" "add-cursor-on-each-line")
