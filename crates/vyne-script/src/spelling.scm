;; Spelling: Rust reads Hunspell dictionaries and checks words (spell.rs); this says which
;; text is checked and when, marks the misspellings, moves between them and mends them.
;; See docs/site/spelling.md.

(%document! "%spell-check"
            "internal"
            "language text scopes"
            "Return where the words of a text that the dictionary of a language lacks start and end, as a flat list of positions, counting bytes. Scopes, if not empty, are the starts and ends of the stretches of the text to check, in a flat list. At most 3,000 words are checked. The language is en_US, which comes with Vyne, or the path of a Hunspell dictionary's .aff or .dic file."
            "(%spell-check \"en_US\" \"a quik fox\" (list))")

(%document! "%spell-suggest"
            "internal"
            "language word"
            "Return what a word may have been meant as in the dictionary of a language, best first, at most nine."
            "(%spell-suggest \"en_US\" \"quik\")")

(%document! "%spell-add-word!"
            "internal"
            "word"
            "Keep a word in the personal dictionary, a file in the state directory, and accept it in every language."
            "(lambda () (%spell-add-word! \"vyne\"))")

(%document! "%spell-ignore-word!"
            "internal"
            "word"
            "Accept a word in every language until Vyne stops."
            "(lambda () (%spell-ignore-word! \"vyne\"))")

(define-setting 'spell-check #f)
(define-setting 'spell-language "en_US")
(define-setting 'spell-scopes "comment string")
(document-setting! 'spell-check
  "When true, the words in sight that the dictionary lacks are underlined in face misspelling once you pause. Which text is checked is spell-scopes.")
(document-setting! 'spell-language
  "The dictionary: en_US, which comes with Vyne, or the path of a Hunspell dictionary's .aff or .dic file, with its pair beside it. Another language is the one you give a mode or a buffer with set-setting-for!.")
(document-setting! 'spell-scopes
  "What is checked, as words separated by spaces: all, the whole buffer, or the names of the parts of its syntax, such as comment and string, for a buffer with a grammar. See syntax-capture-names.")

;; Plain text is for reading, and so is checked, as the setting says.
(for-each (lambda (mode)
            (set-setting-for! (list 'mode mode) 'spell-check #t)
            (set-setting-for! (list 'mode mode) 'spell-scopes "all"))
          (list 'text-mode 'markdown-mode 'git-commit-mode))

(define (%spell-on? cx) (equal? (buffer-setting cx 'spell-check) #t))

(define %spell-off "Spelling is off in this buffer: M-x toggle-spell-check")

;; Flat lists of numbers as lists of pairs.
(define (%spell-pairs flat)
  (if (null? flat)
      (list)
      (cons (list (car flat) (cadr flat)) (%spell-pairs (cddr flat)))))

;; The stretches of syntax from..to that the scopes name, as a flat list of where each
;; starts and ends counting from `from`; #f for the whole of it.
(define (%spell-scopes cx from to)
  (define names
    (filter (lambda (name) (not (equal? name "")))
            (split-many (buffer-setting cx 'spell-scopes) " ")))
  (if (member "all" names)
      #f
      (let loop ([left names] [kept (list)])
        (if (null? left)
            kept
            (let ([found (syntax-captures cx (car left))])
              (loop (cdr left)
                    (if found
                        (foldl (lambda (one kept)
                                 (if (and (> (cadr one) from) (< (car one) to))
                                     (append kept (list (- (max (car one) from) from)
                                                        (- (min (cadr one) to) from)))
                                     kept))
                               kept
                               found)
                        kept)))))))

;; Where the checked words from..to that are wrong start and end, as a flat list.
(define (%spell-find cx from to)
  (define scopes (%spell-scopes cx from to))
  (if (and scopes (null? scopes))
      (list)
      (map (lambda (at) (+ at from))
           (%spell-check (buffer-setting cx 'spell-language)
                         (buffer-substring cx from to)
                         (or scopes (list))))))

;; The lines of the buffer from first to last.
(define (%spell-lines cx first last)
  (%spell-pairs (%spell-find cx (line-start cx first) (line-end cx last))))

;; Mark what is wrong in sight, in place of what was marked. The words are those the
;; window shows, so that what is done is the same for a buffer of any size.
(define (%spell-refresh! cx)
  (define name (buffer-name cx))
  (define top (or (window-first-line cx (current-window cx)) 0))
  (define last (min (- (line-count cx) 1) (+ top (window-lines cx))))
  (%ui-undecorate! cx name "spelling" "")
  (for-each (lambda (one)
              (%ui-decorate! cx name "spelling" (string-append "w" (number->string (car one)))
                             "range" 0 (car one) (cadr one) "" "misspelling" ""))
            (%spell-lines cx top last)))

;; Beside typing, so it never waits. An error is said once, as another hook of the pause
;; would be turned off by a third.
(define %spell-said #f)
(add-hook! "idle-hook" "spelling"
  (lambda (cx)
    (when (%spell-on? cx)
      (with-handler
       (lambda (failure)
         (define why (to-string failure))
         (unless (equal? why %spell-said)
           (set! %spell-said why)
           (message! cx (string-append "Spelling: " why))))
       (%spell-refresh! cx)))))

;; The first mistake that starts after a place, or #f, looking at a screenful and a bit
;; of lines at a time.
(define %spell-chunk 200)

(define (%spell-after cx head)
  (define last (- (line-count cx) 1))
  (let loop ([from (max 0 (line-at cx (max head 0)))])
    (if (> from last)
        #f
        (let* ([to (min last (+ from (- %spell-chunk 1)))]
               [found (filter (lambda (one) (> (car one) head)) (%spell-lines cx from to))])
          (if (null? found) (loop (+ to 1)) (car found))))))

(define (%spell-before cx head)
  (let loop ([to (line-at cx (min head (buffer-size cx)))])
    (if (< to 0)
        #f
        (let* ([from (max 0 (- to (- %spell-chunk 1)))]
               [found (filter (lambda (one) (< (car one) head)) (%spell-lines cx from to))])
          (if (null? found) (loop (- from 1)) (car (reverse found)))))))

;; The mistake the cursor is in, or else the next on its line.
(define (%spell-at cx)
  (define head (%syntax-head cx))
  (define line (line-at cx head))
  (define found (%spell-lines cx line line))
  (define within (filter (lambda (one) (and (<= (car one) head) (<= head (cadr one)))) found))
  (define after (filter (lambda (one) (> (car one) head)) found))
  (cond [(pair? within) (car within)]
        [(pair? after) (car after)]
        [else #f]))

(define (%spell-go! cx one wrapped)
  (unless (mark-active? cx) (push-mark! cx (list (%syntax-head cx))))
  (%syntax-move cx (car one))
  (message! cx (string-append (if wrapped "Wrapped: " "")
                              (buffer-substring cx (car one) (cadr one)))))

(define-command "next-misspelling" "spelling"
  "Go to the next word the dictionary lacks in this buffer, going round at the end, and say it."
  "M-g w"
  (lambda (cx)
    (cond
      [(not (%spell-on? cx)) (message! cx %spell-off)]
      [else
       (define head (%syntax-head cx))
       (define next (%spell-after cx head))
       (define first (and (not next) (%spell-after cx -1)))
       (cond [next (%spell-go! cx next #f)]
             [first (%spell-go! cx first #t)]
             [else (message! cx "No misspelling in this buffer")])])))
(bind-key "M-g w" "next-misspelling")

(define-command "previous-misspelling" "spelling"
  "Go to the misspelled word before the cursor, going round at the start, and say it."
  "M-g W"
  (lambda (cx)
    (cond
      [(not (%spell-on? cx)) (message! cx %spell-off)]
      [else
       (define head (%syntax-head cx))
       (define previous (%spell-before cx head))
       (define last (and (not previous) (%spell-before cx (+ (buffer-size cx) 1))))
       (cond [previous (%spell-go! cx previous #f)]
             [last (%spell-go! cx last #t)]
             [else (message! cx "No misspelling in this buffer")])])))
(bind-key "M-g W" "previous-misspelling")

(define-command "toggle-spell-check" "spelling"
  "Check the spelling of this buffer as you pause, or stop. What is checked and in which language are the settings spell-scopes and spell-language."
  "M-x t o g g l e - s p e l l - c h e c k RET"
  (lambda (cx)
    (define now (%spell-on? cx))
    (set-setting-for! (list 'buffer (buffer-name cx)) 'spell-check (not now))
    (cond
      [now
       (%ui-undecorate! cx (buffer-name cx) "spelling" "")
       (message! cx "Spelling off in this buffer")]
      [else
       (%spell-refresh! cx)
       (message! cx "Spelling on in this buffer")])))

(define (%spell-add-label word) (string-append "Add " word " to the dictionary"))
(define (%spell-ignore-label word) (string-append "Ignore " word " until Vyne stops"))

;; What is offered for a word: its corrections, then what to do with the word itself.
(define (%spell-menu cx word)
  (append
   (map (lambda (one) (list one "" "" "" "" "" "Corrections" ""))
        (%spell-suggest (buffer-setting cx 'spell-language) word))
   (list (list (%spell-add-label word) "" "" "" "" "" "The word" "")
         (list (%spell-ignore-label word) "" "" "" "" "" "The word" ""))))

(define-command "spell-correct" "spelling"
  "Choose what to put in place of the misspelled word at the cursor, or the next on its line, or add it to the dictionary, or ignore it."
  "M-$"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not (%spell-on? cx)) (message! cx %spell-off)]
      [(and answer (pair? data))
       (define start (string->number (car data)))
       (define end (string->number (cadr data)))
       (define word (caddr data))
       (cond
         [(equal? answer (%spell-add-label word))
          (%spell-add-word! word)
          (%spell-refresh! cx)
          (message! cx (string-append "Added " word))]
         [(equal? answer (%spell-ignore-label word))
          (%spell-ignore-word! word)
          (%spell-refresh! cx)
          (message! cx (string-append "Ignoring " word))]
         [(equal? (buffer-substring cx start end) word)
          (replace! cx start end answer)]
         [else (message! cx "The text there has changed")])]
      [else
       (define one (%spell-at cx))
       (cond
         [(not one) (message! cx "No misspelled word at the cursor")]
         [else
          (define word (buffer-substring cx (car one) (cadr one)))
          (prompt-with-data! cx (string-append "Correct " word " to: ") "spell-correct"
                             (%spell-menu cx word)
                             (list (number->string (car one)) (number->string (cadr one)) word))
          (set-history-order! cx #f)])])))
(bind-key "M-$" "spell-correct")

;; Keep or ignore the word at the cursor, as the menu of spell-correct does.
(define (%spell-keep! cx keep message-start)
  (cond
    [(not (%spell-on? cx)) (message! cx %spell-off)]
    [else
     (define one (%spell-at cx))
     (cond
       [(not one) (message! cx "No misspelled word at the cursor")]
       [else
        (define word (buffer-substring cx (car one) (cadr one)))
        (keep word)
        (%spell-refresh! cx)
        (message! cx (string-append message-start word))])]))

(define-command "spell-add-word" "spelling"
  "Keep the misspelled word at the cursor, or the next on its line, in your dictionary, which is a file in Vyne's state directory, so that it is right from now on in every buffer and run."
  "M-x s p e l l - a d d - w o r d RET"
  (lambda (cx) (%spell-keep! cx %spell-add-word! "Added ")))

(define-command "spell-ignore-word" "spelling"
  "Accept the misspelled word at the cursor, or the next on its line, until Vyne stops, without keeping it."
  "M-x s p e l l - i g n o r e - w o r d RET"
  (lambda (cx) (%spell-keep! cx %spell-ignore-word! "Ignoring ")))
