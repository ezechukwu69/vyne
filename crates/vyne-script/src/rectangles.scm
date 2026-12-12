;; Rectangles: the columns between two corners, taken out of every line between them.

;;; Columns, which Evil's blocks share.

;; shortcut: columns count characters, so a tab or a wide one puts a rectangle out of
;; line on the screen; count cells once a script can ask how wide a character is.
(define (%column-at cx position)
  (let loop ([at (line-start cx (line-at cx position))] [column 0])
    (if (< at position) (loop (next-grapheme cx at) (+ column 1)) column)))

(define (%at-column cx line column)
  (define end (line-end cx line))
  (let loop ([at (line-start cx line)] [left column])
    (if (and (> left 0) (< at end)) (loop (next-grapheme cx at) (- left 1)) at)))

(define (%line-width cx line) (%column-at cx (line-end cx line)))

;; The last line there is something to be on: not the empty one after a final newline.
(define (%last-line cx)
  (define lines (line-count cx))
  (if (and (> lines 1) (= (line-start cx (- lines 1)) (buffer-size cx)))
      (- lines 2)
      (- lines 1)))

(define (%repeated count text)
  (if (<= count 0) "" (string-append text (%repeated (- count 1) text))))

(define (%spaces count) (%repeated count " "))

;; Puts pieces, one to a line, at a column of a line and those below it, making the
;; lines and the blanks that are wanting. Returns where the first begins and the last
;; ends, once they are there.
(define (%put-block! cx pieces line column)
  (define width (apply max (map string-length pieces)))
  (define last (%last-line cx))
  (define (padded piece)
    (string-append piece (%spaces (- width (string-length piece)))))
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
       (list first
             (foldl (lambda (change end) (+ end (text-size cx (cadr change))))
                    (car (car all))
                    all))]
      [(<= at last)
       (define position (%at-column cx at column))
       (define short (max 0 (- column (%line-width cx at))))
       (define piece
         (if (< position (line-end cx at)) (padded (car left)) (car left)))
       (loop (cdr left) (+ at 1)
             (cons (list position (string-append (%spaces short) piece)) changes)
             extra
             (or first (+ position short)))]
      [else
       (loop (cdr left) (+ at 1) changes
             (string-append extra "\n" (%spaces column) (car left))
             (or first (+ (line-end cx last) 1 column)))])))

;;; The commands

;; The rectangle killed or copied last, a string for each line, or a block of Evil's.
(define %rectangle (list))

(define (%keep-rectangle! pieces) (set! %rectangle pieces))

;; The rectangle between the corners of the region: its first column, the one after its
;; last, and (list line from to) for each line, where what the line has of it is. With
;; several, what goes round them all. #f, saying so, without a region.
(define (%region-rectangle cx)
  (define region (%chosen-ranges cx))
  (cond
    [(not region) (%no-region cx) #f]
    [else
     (define columns (map (lambda (at) (%column-at cx at)) (apply append region)))
     (define left (apply min columns))
     (define right (apply max columns))
     (list left
           right
           (map (lambda (line)
                  (list line (%at-column cx line left) (%at-column cx line right)))
                (%lines-between (line-at cx (car (car region)))
                                (line-at cx (cadr (car (reverse region)))))))]))

(define (%rectangle-pieces cx rectangle)
  (map (lambda (row) (buffer-substring cx (cadr row) (caddr row))) (caddr rectangle)))

;; Puts something else in place of what each line has of the rectangle: what `made` gives
;; for that text and for how many columns short of the rectangle the line is.
(define (%change-rectangle! cx rectangle made)
  (define on (line-at cx (list-ref (%heads cx) (primary-selection cx))))
  (let loop ([left (caddr rectangle)] [moved 0] [cursor #f])
    (cond
      [(null? left)
       (select! cx (list (list cursor cursor)) 0)
       (%end-selecting! cx)]
      [else
       (define line (car (car left)))
       (define from (cadr (car left)))
       (define to (caddr (car left)))
       (define new
         (made (buffer-substring cx from to)
               (max 0 (- (car rectangle) (%line-width cx line)))))
       (replace! cx from to new)
       (define after (+ moved (- (text-size cx new) (- to from))))
       (loop (cdr left) after (if (<= line on) (+ to after) cursor))])))

(define (%rectangle-command name keys description example procedure)
  (define-command name "killing" description example
    (lambda (cx)
      (define rectangle (%region-rectangle cx))
      (when rectangle (procedure cx rectangle))))
  (bind-key keys name))

(%rectangle-command "kill-rectangle" "C-x r k"
  "Remove the columns between the mark and the cursor from every line between them, keeping them for yank-rectangle."
  "a b C-SPC C-a C-x r k"
  (lambda (cx rectangle)
    (%keep-rectangle! (%rectangle-pieces cx rectangle))
    (%change-rectangle! cx rectangle (lambda (text short) ""))))

(%rectangle-command "copy-rectangle-as-kill" "C-x r M-w"
  "Keep the columns between the mark and the cursor of every line between them for yank-rectangle, without removing them."
  "a b C-SPC C-a C-x r M-w"
  (lambda (cx rectangle)
    (%keep-rectangle! (%rectangle-pieces cx rectangle))
    (%end-selecting! cx)))

(%rectangle-command "delete-rectangle" "C-x r d"
  "Remove the columns between the mark and the cursor from every line between them, without keeping them."
  "a b C-SPC C-a C-x r d"
  (lambda (cx rectangle)
    (%change-rectangle! cx rectangle (lambda (text short) ""))))

(%rectangle-command "open-rectangle" "C-x r o"
  "Put blanks in the columns between the mark and the cursor on every line between them, moving what is there to the right."
  "a b C-SPC C-a C-x r o"
  (lambda (cx rectangle)
    (define blanks (%spaces (- (cadr rectangle) (car rectangle))))
    ;; A line that has nothing there is left without blanks at its end.
    (%change-rectangle! cx rectangle
                        (lambda (text short)
                          (if (equal? text "") "" (string-append blanks text))))))

(%rectangle-command "clear-rectangle" "C-x r c"
  "Put blanks over the columns between the mark and the cursor on every line between them."
  "a b C-SPC C-a C-x r c"
  (lambda (cx rectangle)
    (%change-rectangle! cx rectangle
                        (lambda (text short) (%spaces (string-length text))))))

(%rectangle-command "string-rectangle" "C-x r t"
  "Put a text you type in place of the columns between the mark and the cursor on every line between them. With the two in one column, it goes in there."
  "a b C-SPC C-a C-x r t x RET"
  (lambda (cx rectangle)
    (define answer (prompt-answer cx))
    (if answer
        (%change-rectangle! cx rectangle
                            (lambda (text short) (string-append (%spaces short) answer)))
        (prompt-text! cx "String rectangle: " "string-rectangle" ""))))

(define-command "yank-rectangle" "killing"
  "Insert the rectangle killed or copied last with its corner at the cursor, a line of it on each line from there down, and mark where it begins."
  "a b C-SPC C-a C-x r k C-x r y"
  (lambda (cx)
    (define point (list-ref (%heads cx) (primary-selection cx)))
    (cond
      [(null? %rectangle) (message! cx "No rectangle has been killed")]
      [else
       (define put
         (%put-block! cx %rectangle (line-at cx point) (%column-at cx point)))
       (push-mark! cx (list (car put)))
       (set-mark-active! cx #f)
       (select! cx (list (list (cadr put) (cadr put))) 0)])))
(bind-key "C-x r y" "yank-rectangle")
