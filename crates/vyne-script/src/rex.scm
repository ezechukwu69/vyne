;; The sessions of an installed Rex, listed and opened through its own command-line
;; tool. Rex is optional: without it the commands say so. Rex has no command that
;; attaches a terminal to a session, so a chosen session is shown in the Rex app or the
;; screen of its focused pane copied into a buffer.

;; Finds rex on the PATH, else in the app, and runs it with the script's arguments.
;; Names of sessions are arguments of the shell, never part of its script.
(define %rex-shell
  (string-append
   "r=$(command -v rex 2>/dev/null)\n"
   "if [ -z \"$r\" ]; then\n"
   "  for a in \"$HOME/Applications/Rex Beta.app\" \"/Applications/Rex Beta.app\" "
   "\"$HOME/Applications/Rex.app\" \"/Applications/Rex.app\"; do\n"
   "    p=\"$a/Contents/Helpers/Rex Server.rex/Contents/MacOS/rex\"\n"
   "    if [ -x \"$p\" ]; then r=$p; break; fi\n"
   "  done\n"
   "fi\n"
   "if [ -z \"$r\" ]; then echo 'Rex is not installed' >&2; exit 127; fi\n"))

(define (%rex-run! cx buffer script then . arguments)
  (start-process! cx buffer
                  (append (list "sh" "-c" (string-append %rex-shell script) "sh") arguments)
                  "/" then #f))

(define %rex-listing "*rex sessions*")
;; The sessions last listed, from what is shown in the question to the session's ID.
(define %rex-sessions (hash))
(define %rex-chosen #f)

(define (%rex-text cx name)
  (define id (buffer-id cx name))
  (if id (buffer-substring-of cx id 0 (buffer-size-of cx id)) ""))

;; The rows of `rex ls`: a header, then a label and an ID on each line, as pairs of
;; what the question shows and the ID.
(define (%rex-parse text)
  (define rows (if (equal? text "") (list) (cdr (split-many text "\n"))))
  (let loop ([rows rows] [found (list)])
    (if (null? rows)
        (reverse found)
        (let* ([words (split-whitespace (car rows))]
               [count (length words)])
          (loop (cdr rows)
                (if (>= count 2)
                    (cons (list (string-append (car words) " (" (list-ref words (- count 1)) ")")
                                (list-ref words (- count 1)))
                          found)
                    found))))))

; The data of a process's end; run by hand, a command has none and does nothing.
(define (%rex-ended? data) (and (list? data) (>= (length data) 4)))

(define (%rex-failed? data)
  (not (and (equal? (list-ref data 2) "exited") (equal? (list-ref data 3) "0"))))

(define (%rex-said cx name)
  (define text (trim (%rex-text cx name)))
  (if (equal? text "") "Rex did not answer" text))

(define (%rex-forget! cx name)
  (define id (buffer-id cx name))
  (when id (kill-buffer! cx id)))

(define-command "rex-sessions" "processes"
  "List the sessions of an installed Rex and ask what to do with the one chosen: show it in the Rex app, or copy the screen of its focused pane into a buffer."
  "M-x r e x - s e s s i o n s RET"
  (lambda (cx)
    (set-buffer-text! cx %rex-listing "")
    (%rex-run! cx %rex-listing "exec \"$r\" ls --color=never" "rex-sessions-listed")))

(define-command "rex-sessions-listed" "processes"
  "Ask which of the Rex sessions rex-sessions listed to use."
  "M-x r e x - s e s s i o n s - l i s t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define rows (%rex-parse (%rex-text cx %rex-listing)))
    (cond [(not (%rex-ended? data)) #f]
          [(%rex-failed? data) (message! cx (%rex-said cx %rex-listing))]
          [(null? rows) (message! cx "Rex has no sessions")]
          [else
           (set! %rex-sessions
                 (foldl (lambda (row all) (hash-insert all (car row) (cadr row))) (hash) rows))
           (prompt! cx "Rex session: " "rex-session-chosen"
                    (map (lambda (row) (list (car row))) rows))])
    (%rex-forget! cx %rex-listing)))

(define-command "rex-session-chosen" "processes"
  "Ask what to do with the Rex session chosen."
  "M-x r e x - s e s s i o n - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (when (and answer (hash-contains? %rex-sessions answer))
      (set! %rex-chosen answer)
      (prompt! cx (string-append answer ": ") "rex-session-run"
               (list (list "Show it in the Rex app") (list "Copy its screen into a buffer"))))))

(define-command "rex-session-run" "processes"
  "Do with the Rex session chosen what was told."
  "M-x r e x - s e s s i o n - r u n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define chosen %rex-chosen)
    (set! %rex-chosen #f)
    (when (and answer chosen)
      (let ([id (hash-ref %rex-sessions chosen)])
        (if (equal? answer "Show it in the Rex app")
            ;; session.select wants the whole ID, which `rex ls` shortens.
            (%rex-run! cx "*rex*"
                       (string-append
                        "id=$(\"$r\" session inspect \"$1\" --json"
                        " | sed -n 's/^  \"session_id\": \"\\(.*\\)\",$/\\1/p')\n"
                        "exec \"$r\" do session.select session_id=\"$id\"")
                       "rex-session-shown" id)
            (let ([buffer (string-append "*rex " chosen "*")])
              (set-buffer-text! cx buffer "")
              (%rex-run! cx buffer "exec \"$r\" capture -s \"$1\" --trim" "" id)
              (display-buffer cx buffer)))))))

(define-command "rex-session-shown" "processes"
  "Say whether the Rex app showed the session, or what it said."
  "M-x r e x - s e s s i o n - s h o w n RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (%rex-ended? data)
      (message! cx (if (%rex-failed? data) (%rex-said cx "*rex*") "Shown in the Rex app")))
    (%rex-forget! cx "*rex*")))
