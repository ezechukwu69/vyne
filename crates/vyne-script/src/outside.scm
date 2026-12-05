;; What programs outside the editor may do (M10): the user grants it here. The API
;; itself is the server's (vyne-server/src/outside.rs). See docs/site/outside.md.

(define-command "grant-outside-access" "outside"
  "Let a program use the editor's API: give it a name and what it may do (read, edit, run, eval). Its token is copied, for you to give to it."
  "M-x g r a n t - o u t s i d e - a c c e s s RET"
  (lambda (cx)
    (define name (prompt-answer cx))
    (if name
        (prompt-with-data! cx (string-append "What may " name " do: ")
                           "%outside-granting"
                           (list (list "read" "see commands and buffers")
                                 (list "read edit" "and edit, left unsaved")
                                 (list "read edit run" "and run command lines")
                                 (list "eval" "everything"))
                           (list name))
        (prompt-text! cx "Name of the program: " "grant-outside-access" ""))))

(define-command "%outside-granting" "outside" "Make the grant asked for."
  "M-x % o u t s i d e - g r a n t i n g RET"
  (lambda (cx)
    (define allowed (prompt-answer cx))
    (define data (command-data cx))
    (when (and allowed (pair? data))
      (define made (%outside-grant (car data) allowed))
      (cond [(equal? (car made) "token")
             (copy! cx (list (cadr made)))
             (message! cx (string-append "Granted. The token of " (car data)
                                         " is copied: it is shown to nobody again"))]
            [else (message! cx (cadr made))]))))

(define-command "revoke-outside-access" "outside"
  "Take back what a program was granted, so that its token is refused."
  "M-x r e v o k e - o u t s i d e - a c c e s s RET"
  (lambda (cx)
    (define name (prompt-answer cx))
    (if name
        (message! cx (%outside-revoke name))
        (prompt-with-data! cx "Revoke the access of: " "revoke-outside-access"
                           (map (lambda (grant) (list (car grant) (cadr grant))) (%outside-grants))
                           (list)))))

(define-command "list-outside-access" "outside"
  "Say which programs were granted access to the editor, and what each may do."
  "M-x l i s t - o u t s i d e - a c c e s s RET"
  (lambda (cx)
    (define grants (%outside-grants))
    (message! cx
              (if (null? grants)
                  "No program has been granted access; any may read"
                  (string-join (map (lambda (grant) (string-append (car grant) ": " (cadr grant))) grants)
                               "; ")))))

(define-command "undo-outside-edits" "outside"
  "Undo everything a program has edited in the open buffers, as one."
  "M-x u n d o - o u t s i d e - e d i t s RET"
  (lambda (cx)
    (define name (prompt-answer cx))
    (if name
        (agent-undo! cx (string-append "outside:" name) 1 "%outside-undone")
        (prompt-with-data! cx "Undo the edits of: " "undo-outside-edits"
                           (map (lambda (grant) (list (car grant) (cadr grant))) (%outside-grants))
                           (list)))))

(define-command "review-outside-edits" "outside"
  "Show what programs have edited, each edit with the text it took out and put in."
  "M-x r e v i e w - o u t s i d e - e d i t s RET"
  (lambda (cx)
    (if (member "*outside edits*" (buffer-names cx))
        (display-buffer cx "*outside edits*")
        (message! cx "No program has edited anything"))))

;; The same, asked by the program itself: its data is its author's name.
(define-command "%outside-undo" "outside" "Undo a program's own edits."
  "M-x % o u t s i d e - u n d o RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (pair? data)
      (agent-undo! cx (car data) 1 "%outside-undone"))))

(define-command "%outside-undone" "outside" "Say what came of undoing a program's edits."
  "M-x % o u t s i d e - u n d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (> (length data) 2)
      (message! cx
                (if (equal? (cadr data) "blocked")
                    (string-append "Cannot undo: " (caddr data) " has later changes over them")
                    (string-append "Undone in " (caddr data) " buffers"))))))

(define-command "%outside-eval" "outside" "Evaluate what a program sent."
  "M-x % o u t s i d e - e v a l RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (pair? data)
      (evaluate! cx (car data)))))
