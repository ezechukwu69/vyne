;; What is done with whole lines: filling paragraphs, sorting, and listing those that
;; match.

;; The stretches of a name in the syntax that hold a line: those over several lines, and
;; with `whole` those that have their line to themselves.
(define (%stretches-at cx name line whole)
  (define (alone? range)
    (define first (line-at cx (car range)))
    (and whole
         (= first (line-at cx (cadr range)))
         (equal? (trim (buffer-substring cx (line-start cx first) (line-end cx first)))
                 (trim (buffer-substring cx (car range) (cadr range))))))
  (filter (lambda (range)
            (and (<= (car range) (line-end cx line))
                 (> (cadr range) (line-start cx line))
                 (or (< (line-at cx (car range)) (line-at cx (cadr range))) (alone? range))))
          (or (syntax-captures cx name) (list))))

;; What begins each line of a comment at a line, as fill-lines! is told of it. A mark that
;; opens a comment which another closes is not to be repeated.
(define (%comment-mark cx line)
  (define sides (%comment-sides cx))
  (define starred
    (filter (lambda (range)
              (starts-with? (buffer-substring cx (car range) (cadr range)) "/*"))
            (%stretches-at cx "comment" line #t)))
  (cond
    [(or (pair? starred) (and sides (equal? (trim (car sides)) "/*"))) "/*"]
    [(and sides (%blank? (cadr sides))) (trim (car sides))]
    [else ""]))

(define (%fill-lines! cx first last)
  (fill-lines! cx first last (buffer-setting cx 'fill-column) (buffer-setting cx 'tab-width)
               (%comment-mark cx first)))

(define %prose-modes
  (list "text-mode" "markdown-mode" "rmarkdown-mode" "org-mode" "git-commit-mode"))

;; The lines to fill for one: its paragraph, or as much of it as the comment or string
;; that holds the line has. #f in code, and where there is no paragraph.
(define (%prose-lines cx line)
  (define mark (%comment-mark cx line))
  (define found (paragraph-lines cx line mark))
  (cond
    [(not found) #f]
    [else
     (define on (max line (car found)))
     (define text (trim-start (buffer-substring cx (line-start cx on) (line-end cx on))))
     (define around
       (append (%stretches-at cx "comment" on #t) (%stretches-at cx "string" on #f)))
     (cond
       [(or (member (major-mode cx) %prose-modes)
            (not (syntax-captures cx "comment"))
            (and (not (member mark (list "" "/*"))) (starts-with? text mark)))
        found]
       [(null? around) #f]
       [else
        (list (max (car found) (line-at cx (car (car around))))
              (min (cadr found) (line-at cx (cadr (car around)))))])]))

(define (%fill-paragraphs! cx fill!)
  (define region
    (and (pair? (filter %chosen? (map %in-order (selections cx))))
         (%region-lines cx)))
  (define paragraphs (map (lambda (head) (%prose-lines cx (line-at cx head))) (%heads cx)))
  (define chosen (or region (%merged-lines (filter (lambda (one) one) paragraphs))))
  (if (null? chosen)
      (message! cx "No text to fill here: select the lines to fill code")
      (for-each (lambda (lines) (fill! (car lines) (cadr lines))) chosen))
  (%end-selecting! cx))

(define (%lay-out! cx layout)
  (%fill-paragraphs! cx
                     (lambda (first last)
                       (fill-lines-as! cx first last layout (buffer-setting cx 'tab-width)
                                       (%comment-mark cx first)))))

(define-command "fill-paragraph" "editing"
  "Break the lines of the paragraph at each cursor, or of those of the region, anew, so that none goes past the column fill-column says. Comment marks, quotation marks and the indentation of lists are kept. In code only comments, and strings over several lines, are filled, unless a region says which lines."
  "o n e RET t w o M-q"
  (lambda (cx) (%fill-paragraphs! cx (lambda (first last) (%fill-lines! cx first last)))))
(bind-key "M-q" "fill-paragraph")

(define-command "fill-paragraph-sentences" "editing"
  "Put each sentence of the paragraph at each cursor, or of those of the region, on a line of its own, whatever the width, keeping comment marks, quotation marks and the indentation of lists. A sentence ends in a full stop, ! or ? before a word that does not begin in a small letter, but not after an initial or an abbreviation such as e.g. or Dr."
  "M-x f i l l - p a r a g r a p h - s e n t e n c e s RET"
  (lambda (cx) (%lay-out! cx "sentences")))

(define-command "unfill-paragraph" "editing"
  "Join the lines of the paragraph at each cursor, or of those of the region, into one, keeping comment marks, quotation marks and the indentation of lists."
  "M-x u n f i l l - p a r a g r a p h RET"
  (lambda (cx) (%lay-out! cx "joined")))

(define-command "sort-lines" "editing"
  "Put the lines of the region in order, by their characters; after C-u, in the opposite order."
  "M-x s o r t - l i n e s RET"
  (lambda (cx)
    (define region (%region-lines cx))
    (define down (prefix-argument cx))
    (cond
      [(not region) (%no-region cx)]
      [else
       (for-each
        (lambda (lines)
          (define from (line-start cx (car lines)))
          (define to (line-end cx (cadr lines)))
          (define before (split-many (buffer-substring cx from to) "\n"))
          (define sorted (sort before string<?))
          (define after (if down (reverse sorted) sorted))
          (unless (equal? before after) (replace! cx from to (string-join after "\n"))))
        region)
       ;; They take as much room as before, so every place is still there.
       (%select-at cx (%heads cx))
       (%end-selecting! cx)])))

(define-command "delete-duplicate-lines" "editing"
  "Remove from the lines of the region, or of the buffer if there is no region, each that an earlier one repeats, keeping the first of each, in order."
  "M-x d e l e t e - d u p l i c a t e - l i n e s RET"
  (lambda (cx)
    (define count (line-count cx))
    ;; The empty line after the last line break is no line to repeat.
    (define whole
      (list (list 0 (if (and (> count 1) (= (line-start cx (- count 1)) (buffer-size cx)))
                        (- count 2)
                        (- count 1)))))
    (define removed 0)
    (for-each
     (lambda (lines)
       (define from (line-start cx (car lines)))
       (define to (line-end cx (cadr lines)))
       (define before (split-many (buffer-substring cx from to) "\n"))
       (define after
         (let loop ([left before] [seen (hash)] [kept (list)])
           (cond
             [(null? left) (reverse kept)]
             [(hash-contains? seen (car left)) (loop (cdr left) seen kept)]
             [else (loop (cdr left) (hash-insert seen (car left) #t) (cons (car left) kept))])))
       (unless (= (length before) (length after))
         (set! removed (+ removed (- (length before) (length after))))
         (replace! cx from to (string-join after "\n"))))
     ;; From the end, so that the lines of the ranges before keep their numbers.
     (reverse (or (%region-lines cx) whole)))
    (%end-selecting! cx)
    (message! cx (string-append "Removed " (number->string removed) " duplicate lines"))))

;;; Lines that match, laid out as the results of a project search are.

(define %occur-name "*occur*")
(define %occur-most 10000)

(define-major-mode "occur-mode" "Occur"
  "Show this buffer as a list of the lines of another that match."
  (list %occur-name))
(set-setting-for! (list 'mode 'occur-mode) 'line-numbers 'off)
(font-lock! "occur-title" (list "mode" "occur-mode") "^Lines matching .*$" 'muted)
(font-lock! "occur-number" (list "mode" "occur-mode") "^ +[0-9]+  " 'muted)

;; The pattern, the number and name of the buffer looked through, and the lines found,
;; as matching-lines gives them.
(define %occur-of (list "" 0 ""))
(define %occur-lines (list))

;; A regular expression that matches a text as it is.
(define (%regexp-of text)
  (apply string-append
         (map (lambda (c)
                (define one (list->string (list c)))
                (if (string-contains? "\\.+*?()|[]{}^$" one) (string-append "\\" one) one))
              (string->list text))))

;; Looks through the buffer of a number and name, and lists what it finds.
(define (%occur! cx pattern buffer name)
  (define found (matching-lines cx buffer pattern %occur-most))
  (define count (length found))
  (define (number line) (number->string (+ 1 (string->number (car line)))))
  (define wide
    (foldl (lambda (line wide) (max wide (string-length (number line)))) 4 found))
  (define (padded line)
    (string-append (%spaces (+ 2 (- wide (string-length (number line))))) (number line) "  "))
  (set! %occur-of (list pattern buffer name))
  (set! %occur-lines found)
  (cond
    [(null? found) (message! cx (string-append "No line matches " pattern))]
    [else
     (refresh-buffer-text-faced-at!
      cx %occur-name
      (string-join
       (cons (string-append "Lines matching \"" pattern "\" in " name " · "
                            (number->string count) (if (= count 1) " line" " lines")
                            (if (= count %occur-most) " · more not shown" ""))
             (map (lambda (line) (string-append (padded line) (cadr line))) found))
       "\n")
      1
      (let loop ([left found] [at 1] [specs (list)])
        (if (null? left)
            (reverse specs)
            (loop (cdr left) (+ at 1)
                  (cons (%occur-faces (string-length (padded (car left))) (caddr (car left)))
                        (cons (number->string at) specs))))))]))

;; Where a line's matches are once so much is before it, each with its face.
(define (%occur-faces before matches)
  (let loop ([left (split-many matches " ")] [faces (list)])
    (if (or (null? left) (null? (cdr left)))
        (string-join (reverse faces) " ")
        (loop (cddr left)
              (cons (string-append (number->string (+ before (string->number (car left)))) " "
                                   (number->string (+ before (string->number (cadr left))))
                                   " lazy-highlight")
                    faces)))))

(define-command "occur" "searching"
  "List the lines of the buffer that a regular expression you type matches; with text selected, that text is there to begin with. Capitals count only if you type one."
  "o n e M-s o o n e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define main (%in-order (list-ref (selections cx) (primary-selection cx))))
    (cond
      [(not answer)
       (define text (buffer-substring cx (car main) (cadr main)))
       (prompt-text! cx "List lines matching: " "occur"
                     (if (> (length (split-many text "\n")) 1) "" (%regexp-of text)))]
      [(equal? answer "") (message! cx "Type what the lines are to match")]
      [else
       (%occur! cx answer (buffer-id cx (buffer-name cx)) (buffer-name cx))
       (when (pair? %occur-lines)
         (use-other-window! cx)
         (display-buffer cx %occur-name)
         (show-at-line! cx 2))])))
(bind-key "M-s o" "occur")

(define (%occur-go! cx other)
  (define line (- (line-at cx (car (%heads cx))) 1))
  (define name (caddr %occur-of))
  (cond
    [(or (< line 0) (>= line (length %occur-lines))) (message! cx "Not on a line that matches")]
    [(not (equal? (buffer-id cx name) (cadr %occur-of))) (message! cx "That buffer is closed")]
    [else
     (define found (list-ref %occur-lines line))
     (when other (use-other-window! cx))
     (display-buffer cx name)
     ;; shortcut: the line is where it was when they were listed, until g lists them anew.
     (show-at-place! cx (+ 1 (string->number (car found)))
                     (string->number (or (car (split-many (caddr found) " ")) "0")))]))

(define-command "occur-open" "searching" "Go to this line of the list in its buffer."
  "o n e M-s o o n e RET RET"
  (lambda (cx) (%occur-go! cx #f)))
(define-command "occur-open-other-window" "searching"
  "Show this line of the list in its buffer, in another window."
  "o n e M-s o o n e RET o"
  (lambda (cx) (%occur-go! cx #t)))

(define-command "occur-refresh" "searching"
  "List again the lines that match, as the buffer is now."
  "o n e M-s o o n e RET g"
  (lambda (cx)
    (if (buffer-id cx (caddr %occur-of))
        (%occur! cx (car %occur-of) (cadr %occur-of) (caddr %occur-of))
        (message! cx "That buffer is closed"))))
(define-reload! "occur-mode" "occur-refresh")

(for-each (lambda (binding) (bind-key-in "occur-mode" (car binding) (cadr binding)))
          (list (list "RET" "occur-open")
                (list "o" "occur-open-other-window")
                (list "n" "next-line")
                (list "p" "previous-line")
                (list "g" "occur-refresh")
                (list "q" "quit-window")))
