;; Query replace, as Emacs has it: M-% for text and C-M-% for a regular expression.
;; The matches and what replaces them are found by query-replace-matches, in Rust. The
;; answers are noted as they are given and the buffer is changed once, when the run
;; ends, so that all of it is one undo step and C-g leaves the buffer as it was.

;; What a run holds: the pattern, replacement, whether it is a regular expression, the
;; end of the text it is for, where the next match is looked for from, the matches
;; answered so far, newest first, each as (start end replacement replaced), and the
;; match asked about now.
(define %replace-run #f)
;; What was typed before the run starts: regexp, the region's ends or #f, then the pattern.
(define %replace-draft #f)

(define (%replace-text cx) (buffer-substring cx 0 (buffer-size cx)))

(define (%replace-ask-for cx regexp)
  (define region (and (mark-active? cx) (%region cx)))
  (define point (cadr (list-ref (selections cx) (primary-selection cx))))
  (set! %replace-draft (list regexp (and region (car region)) point #f))
  (prompt-text! cx (if regexp "Query replace regexp: " "Query replace: ")
                "query-replace-pattern" ""))

(define-command "query-replace" "search"
  "Replace the matches of some text with another, asking about each: y or SPC replaces it, n or DEL leaves it, ! replaces this and all the rest, . replaces this and stops, ^ goes back to the match before, u takes back the last replacement, q or RET stops. With a region, only in it. C-g stops with nothing changed."
  "a SPC a M-< M-% a RET b RET y y"
  (lambda (cx) (%replace-ask-for cx #f)))
(bind-key "M-%" "query-replace")

(define-command "query-replace-regexp" "search"
  "Replace the matches of a regular expression with a text in which \\& is what was matched and \\1 to \\9 are its groups, asking about each as query-replace does."
  "a 1 b 2 M-< C-M-% [ 0 - 9 ] RET < \\ & > RET !"
  (lambda (cx) (%replace-ask-for cx #t)))
(bind-key "C-M-%" "query-replace-regexp")

(define-command "query-replace-pattern" "search" "Take the text to replace."
  "M-x q u e r y - r e p l a c e - p a t t e r n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (cond
      [(or (not %replace-draft) (not answer)) #f]
      [(equal? answer "") (message! cx "Nothing to replace")]
      [else
       (set! %replace-draft
             (list (car %replace-draft) (cadr %replace-draft) (caddr %replace-draft) answer))
       (prompt-text! cx
                     (string-append "Query replace " (if (car %replace-draft) "regexp " "")
                                    answer " with: ")
                     "query-replace-begin" "")])))

(define-command "query-replace-begin" "search" "Start stepping through the matches."
  "M-x q u e r y - r e p l a c e - b e g i n RET"
  (lambda (cx)
    (define replacement (prompt-answer cx))
    (define draft %replace-draft)
    (when (and draft replacement)
      (set! %replace-draft #f)
      (let ([region (cadr draft)])
      (set-mark-active! cx #f)
      (set! %replace-run
            (hash "pattern" (list-ref draft 3)
                  "replacement" replacement
                  "regexp" (car draft)
                  "limit" (if region (cadr region) (buffer-size cx))
                  "from" (if region (car region) (caddr draft))
                  "steps" (list)
                  "at" #f))
      (%replace-step cx)))))

(define (%replace-get key) (hash-ref %replace-run key))
(define (%replace-put! key value)
  (set! %replace-run (hash-insert %replace-run key value)))

(define (%replace-count)
  (length (filter (lambda (step) (list-ref step 3)) (%replace-get "steps"))))

;; The matches from a place, three strings each, as a list of (start end replacement).
(define (%replace-found cx every)
  (define flat
    (query-replace-matches (%replace-text cx) (%replace-get "pattern") (%replace-get "replacement")
                           (%replace-get "from") (%replace-get "limit") (%replace-get "regexp")
                           every))
  (let loop ([left flat] [found (list)])
    (if (null? left)
        (reverse found)
        (loop (cdr (cdr (cdr left)))
              (cons (list (string->number (car left)) (string->number (cadr left)) (caddr left))
                    found)))))

;; Ends the run: the answers that said to replace are made, as one undo step.
(define (%replace-finish cx)
  (define steps (reverse (%replace-get "steps")))
  (undecorate! cx (buffer-name cx) "query-replace")
  (for-each (lambda (step)
              (when (list-ref step 3)
                (replace! cx (car step) (cadr step) (caddr step))))
            steps)
  (define count (%replace-count))
  (set! %replace-run #f)
  (message! cx (string-append "Replaced " (number->string count)
                              (if (= count 1) " occurrence" " occurrences"))))

;; Asks about the next match, or ends the run if there is none.
(define (%replace-step cx)
  (define found (%replace-found cx #f))
  (cond
    [(null? found) (%replace-finish cx)]
    [else
     (define match (car found))
     (%replace-put! "at" match)
     (select! cx (list (list (cadr match) (cadr match))) 0)
     (decorate-range! cx (buffer-name cx) "query-replace" (car match) (cadr match) 'lazy-highlight)
     (message! cx (string-append "Query replacing " (%replace-get "pattern") " with "
                                 (%replace-get "replacement")
                                 ": (y n ! . q ^ u, ? for help)"))
     (read-key! cx "query-replace-key")]))

(define (%replace-answer! cx replaced)
  (define match (%replace-get "at"))
  (%replace-put! "steps" (cons (list (car match) (cadr match) (caddr match) replaced)
                               (%replace-get "steps")))
  (%replace-put! "from" (cadr match)))

;; Takes back steps until one that replaced is gone, or only the last with all #f.
(define (%replace-back! cx only-replaced)
  (define steps (%replace-get "steps"))
  (cond
    [(null? steps) (message! cx "No previous match") (read-key! cx "query-replace-key")]
    [else
     (define gone
       (if only-replaced
           (let loop ([left steps])
             (cond [(null? left) #f]
                   [(list-ref (car left) 3) (cdr left)]
                   [else (loop (cdr left))]))
           (cdr steps)))
     (cond
       [(not gone) (message! cx "No replacement to take back") (read-key! cx "query-replace-key")]
       [else
        (define target (if only-replaced (car (filter (lambda (s) (list-ref s 3)) steps)) (car steps)))
        (%replace-put! "steps" gone)
        (%replace-put! "from" (car target))
        (%replace-step cx)])]))

(define-command "query-replace-key" "search" "Take the answer to a question of query-replace."
  "M-x q u e r y - r e p l a c e - k e y RET"
  (lambda (cx)
    (define data (command-data cx))
    (define key (and (pair? data) (car data)))
    (when (and %replace-run key)
      (cond
        [(member key (list "y" "SPC")) (%replace-answer! cx #t) (%replace-step cx)]
        [(member key (list "n" "DEL")) (%replace-answer! cx #f) (%replace-step cx)]
        [(equal? key ".") (%replace-answer! cx #t) (%replace-finish cx)]
        [(member key (list "q" "RET")) (%replace-finish cx)]
        [(equal? key "!")
         (for-each (lambda (match)
                     (%replace-put! "steps" (cons (append match (list #t)) (%replace-get "steps"))))
                   (%replace-found cx #t))
         (%replace-finish cx)]
        [(equal? key "^") (%replace-back! cx #f)]
        [(equal? key "u") (%replace-back! cx #t)]
        [else
         (message! cx "y or SPC replaces, n or DEL skips, ! replaces the rest, . replaces and stops, ^ goes back, u takes back the last, q or RET stops")
         (read-key! cx "query-replace-key")]))))
