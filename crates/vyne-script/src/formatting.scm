;; Formatting and linting with external tools: the registry and when they run. Running a
;; tool, putting its result in the buffer as minimal edits and keeping what a linter
;; found are Rust's. See docs/features/formatting.md.

;; Mode -> the argument lists to run in order, each fed what the one before printed.
;; Those the user defines come before a language server's formatting, and the defaults
;; after it.
(define %formatters (hash))
(define %default-formatters (hash))
;; Mode -> list of linters, each (list name argv pattern fix-argv-or-empty).
(define %linters (hash))
;; Buffer number -> the number of the task formatting or linting it.
(define %format-tasks (hash))
(define %lint-tasks (hash))
;; Directories said once to be untrusted, so that saving does not say it every time.
(define %tools-told (list))

(%document! "define-formatter!"
            "languages"
            "mode commands"
            "Format buffers of a major mode with these programs, each a list of its name and arguments, run in order on the text, the one before's output being the next one's input. They run in the project's directory without a shell; {file} in a word is the buffer's file and the word {edition} its Rust edition. They are used instead of a language server's formatting. An empty list takes the mode's formatters away."
            "(define-formatter! \"python-mode\" (list (list \"ruff\" \"check\" \"--fix-only\" \"--stdin-filename\" \"{file}\" \"-\") (list \"ruff\" \"format\" \"--stdin-filename\" \"{file}\" \"-\")))")

(define (define-formatter! mode commands)
  (set! %formatters (hash-insert %formatters mode commands)))

(%document! "define-linter!"
            "languages"
            "mode name command pattern fix"
            "Check buffers of a major mode with a program that reads the text on its input, in place of a linter of this name. The pattern is a regular expression tried on each line it prints, whose four groups are the line and column from one, the severity, which may be empty for a warning, and the message. The fix, if not an empty list, is a program that prints the text mended, for lint-fix. What a linter finds are diagnostics, with the linter's name as their source."
            "(define-linter! \"sh-mode\" \"shellcheck\" (list \"shellcheck\" \"-f\" \"gcc\" \"-\") \"^-:(\\\\d+):(\\\\d+): (\\\\w+): (.*)$\" (list))")

(define (define-linter! mode name command pattern fix)
  (define others (filter (lambda (one) (not (equal? (car one) name))) (%linters-of mode)))
  (set! %linters
        (hash-insert %linters mode
                     (if (null? command) others (append others (list (list name command pattern fix)))))))

(define (%linters-of mode) (or (hash-try-get %linters mode) (list)))

;; Those whose program is there; a default for a tool not installed says nothing.
(define (%linters-found mode)
  (filter (lambda (linter) (%tool-found? (car (cadr linter)))) (%linters-of mode)))

(define (%default-format mode commands)
  (set! %default-formatters (hash-insert %default-formatters mode commands)))

(%default-format "rust-mode" (list (list "rustfmt" "--edition" "{edition}" "--emit" "stdout" "-q")))
(%default-format "python-mode" (list (list "ruff" "format" "--stdin-filename" "{file}" "-")))
(%default-format "go-mode" (list (list "gofmt")))
(%default-format "sh-mode" (list (list "shfmt" "-filename" "{file}")))
(for-each (lambda (mode)
            (%default-format mode (list (list "prettier" "--stdin-filepath" "{file}"))))
          (list "javascript-mode" "typescript-mode" "tsx-mode" "vue-mode" "css-mode" "html-mode"
                "json-mode" "jsonc-mode" "yaml-mode" "markdown-mode"))

(define-linter! "python-mode" "ruff"
  (list "ruff" "check" "--stdin-filename" "{file}" "--output-format" "concise" "-")
  "^.*?:(\\d+):(\\d+): ()(.*)$"
  (list "ruff" "check" "--fix-only" "--stdin-filename" "{file}" "-"))
(define-linter! "go-mode" "gofmt"
  (list "gofmt" "-e")
  "^<standard input>:(\\d+):(\\d+): ()(.*)$"
  (list))
(define-linter! "sh-mode" "shellcheck"
  (list "shellcheck" "-f" "gcc" "-")
  "^-:(\\d+):(\\d+): (\\w+): (.*)$"
  (list))

(define-setting 'format-on-save #f)
(define-setting 'lint-on-save #t)
(define-setting 'lint-on-idle #f)
(define-setting 'tool-seconds 20)
(document-setting! 'format-on-save
  "When true, saving a buffer then formats it and saves it again, without waiting.")
(document-setting! 'lint-on-save "When true, saving a buffer runs the linters of its mode.")
(document-setting! 'lint-on-idle
  "When true, the linters of the mode run once you pause, over the text as it is. Each is given a second.")
(document-setting! 'tool-seconds
  "How long a formatter or linter may run before it is ended, in seconds.")

;;; Trust: a tool may run code its configuration in the project names.

(define (%tools-root cx) (project-directory cx))

(define (%formatting-trusted? root) (equal? (project-data root "trust-tools") "yes"))

(define-command "trust-project-tools" "languages"
  "Let formatters and linters run in this project, where their configuration may run the project's own code. Remembered between runs."
  "M-x t r u s t - p r o j e c t - t o o l s RET"
  (lambda (cx)
    (project-data-set! (%tools-root cx) "trust-tools" "yes")
    (message! cx (string-append "Tools may run in " (%tools-root cx)))))

(define-command "distrust-project-tools" "languages"
  "Run no formatter or linter in this project until it is trusted again."
  "M-x d i s t r u s t - p r o j e c t - t o o l s RET"
  (lambda (cx)
    (project-data-remove! (%tools-root cx) "trust-tools")
    (message! cx (string-append "Tools may not run in " (%tools-root cx)))))

;; Whether the tools may run here, asking from a command the user gave, which is then
;; run again with the answer; says nothing and returns #f otherwise.
(define (%tools-allowed cx command)
  (define root (%tools-root cx))
  (define answer (prompt-answer cx))
  (cond
    [(%formatting-trusted? root) #t]
    [(equal? answer "yes") (project-data-set! root "trust-tools" "yes") #t]
    [answer (message! cx "Nothing was run") #f]
    [else
     (prompt-with-data! cx (string-append "Run formatters and linters in " root
                                          ", whose configuration may run its code? ")
                        command (list "no" "yes") (list))
     (set-history-order! cx #f)
     #f]))

;; The same without asking, for hooks.
(define (%tools-quietly cx)
  (define root (%tools-root cx))
  (cond
    [(%formatting-trusted? root) #t]
    [else
     (unless (member root %tools-told)
       (set! %tools-told (cons root %tools-told))
       (message! cx (string-append "Not linting or formatting: M-x trust-project-tools lets tools run in "
                                   root)))
     #f]))

;;; Running

(define (%tool-first-line text)
  (define lines (filter (lambda (line) (not (equal? (trim line) ""))) (split-many text "\n")))
  (if (null? lines) "" (car lines)))

;; Runs the commands one after the other, for a task: (list "ok" text) or
;; (list "error" why).
(define (%tool-chain commands directory file text seconds)
  (with-handler
    (lambda (failure) (list "error" (to-string failure)))
    (let loop ([left commands] [text text])
      (if (null? left)
          (list "ok" text)
          (let* ([ran (%run-tool (car left) directory file text seconds)]
                 [code (car ran)])
            (cond
              [(equal? code "0") (loop (cdr left) (cadr ran))]
              [(equal? code "failed") (list "error" (caddr ran))]
              [else
               (list "error"
                     (string-append (car (car left)) " exited with " code ": "
                                    (%tool-first-line (caddr ran))))]))))))

;; The mode's own formatters, or else, with no server, the defaults; or an empty list.
(define (%formatter-commands cx)
  (define mode (major-mode cx))
  (define theirs (or (hash-try-get %formatters mode) (list)))
  (cond
    [(pair? theirs) theirs]
    [(language-server-buffer? cx) (list)]
    [else (or (hash-try-get %default-formatters mode) (list))]))

;; The whole lines the selection touches, as (list start end), or #f without one.
(define (%tool-selected cx)
  (and (mark-active? cx)
       (let* ([one (list-ref (selections cx) (primary-selection cx))]
              [from (min (car one) (cadr one))]
              [to (max (car one) (cadr one))])
         (and (< from to)
              (list (line-start cx (line-at cx from))
                    (let ([end (line-end cx (line-at cx (- to 1)))])
                      (min (buffer-size cx) (+ end 1))))))))

;; Starts a task that runs commands over the buffer, or its selected lines, and puts
;; the result in it.
(define (%format-run cx commands save)
  (define id (buffer-id cx (buffer-name cx)))
  (define version (buffer-version cx id))
  (define text (buffer-substring cx 0 (buffer-size cx)))
  (define part (and (not save) (%tool-selected cx)))
  (define before (if part (buffer-substring cx 0 (car part)) ""))
  (define after (if part (buffer-substring cx (cadr part) (buffer-size cx)) ""))
  (define given (if part (buffer-substring cx (car part) (cadr part)) text))
  (define directory (%tools-root cx))
  (define file (or (buffer-path cx) (string-append directory "/" (buffer-name cx))))
  (define seconds (buffer-setting cx 'tool-seconds))
  (define running (hash-try-get %format-tasks id))
  (when running (cancel-task! cx running))
  (set! %format-tasks
        (hash-insert
         %format-tasks id
         (start-task!
          cx "format" "%format-answered"
          (lambda ()
            (define ran (%tool-chain commands directory file given seconds))
            (if (equal? (car ran) "ok")
                (list "ok" (number->string id) (number->string version) (if save "save" "")
                      (string-append before (cadr ran) after))
                ran))))))

(define-command "%format-answered" "languages" "Put what a formatter made in its buffer."
  "M-x % f o r m a t - a n s w e r e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(null? data) #f]
      [(equal? (car data) "error") (message! cx (cadr data))]
      [else (apply-formatted! cx (string->number (list-ref data 1))
                              (string->number (list-ref data 2))
                              (list-ref data 4)
                              (equal? (list-ref data 3) "save")
                              "%format-applied")])))

(define-command "%format-applied" "languages" "Say what came of formatting."
  "M-x % f o r m a t - a p p l i e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(null? data) #f]
      [(equal? (cadr data) "stale")
       (message! cx "Not formatted: the text changed while the formatter ran")]
      [(equal? (cadr data) "refused") (message! cx "The buffer cannot be changed")]
      [else
       (message! cx (if (equal? (cadr data) "done") "Formatted" "Already formatted"))
       ;; The save of formatted text runs no hooks, and what was linted is gone.
       (when (equal? (cadr data) "done") (%lint-on-save cx))])))

(define-command "format-buffer" "languages"
  "Lay out this buffer, or the lines selected, with the formatters of its mode, or else as its language server says, or with the mode's default formatter."
  "C-c c f"
  (lambda (cx)
    (define commands (%formatter-commands cx))
    (cond
      [(pair? commands)
       (when (%tools-allowed cx "format-buffer") (%format-run cx commands #f))]
      [(language-server-buffer? cx) (format-with-server! cx)]
      [else (message! cx "No formatter for this mode, and no language server")])))
(bind-key "C-c c f" "format-buffer")

(define (%lint-on-save cx)
  (when (and (equal? (buffer-setting cx 'lint-on-save) #t)
             (pair? (%linters-found (major-mode cx)))
             (%tools-quietly cx))
    (%lint-start cx)))

(add-hook! "file-saved-hook" "formatting"
  (lambda (cx)
    (when (buffer-path cx)
      (when (equal? (buffer-setting cx 'format-on-save) #t)
        (define commands (%formatter-commands cx))
        (cond
          [(pair? commands) (when (%tools-quietly cx) (%format-run cx commands #t))]
          [(language-server-buffer? cx) (format-with-server-and-save! cx)]
          [else #f]))
      (%lint-on-save cx))))

;;; Linting

;; What the lines a linter printed say, as set-linter-diagnostics! takes them.
(define (%lint-findings pattern printed)
  (map (lambda (found)
         (list (list-ref found 1) (list-ref found 2) (list-ref found 3) (list-ref found 4) ""))
       (%lint-lines pattern printed)))

;; Runs one linter: (list name findings), or a message in place of them.
(define (%lint-one linter directory file text seconds)
  (with-handler
    (lambda (failure) (list (car linter) (to-string failure)))
    (let ([ran (%run-tool (cadr linter) directory file text seconds)])
      (define found
        (%lint-findings (caddr linter) (string-append (cadr ran) "\n" (caddr ran))))
      ;; A linter that fails and names nothing did not check the text.
      (cond
        [(equal? (car ran) "failed") (list (car linter) (caddr ran))]
        [(and (null? found) (not (equal? (car ran) "0")))
         (list (car linter)
               (string-append (car linter) " exited with " (car ran) ": "
                              (%tool-first-line (caddr ran))))]
        [else (list (car linter) found)]))))

;; A task's result is strings: for each linter its name, "found" and how many findings
;; with five strings each, or "error" and why.
(define (%lint-flat one)
  (if (string? (cadr one))
      (list (car one) "error" (cadr one))
      (append (list (car one) "found" (number->string (length (cadr one))))
              (apply append (cadr one)))))

(define (%lint-start cx)
  (define id (buffer-id cx (buffer-name cx)))
  (define version (buffer-version cx id))
  (define text (buffer-substring cx 0 (buffer-size cx)))
  (define directory (%tools-root cx))
  (define file (or (buffer-path cx) (string-append directory "/" (buffer-name cx))))
  (define seconds (buffer-setting cx 'tool-seconds))
  (define linters (%linters-found (major-mode cx)))
  (define running (hash-try-get %lint-tasks id))
  (when running (cancel-task! cx running))
  (set! %lint-tasks
        (hash-insert
         %lint-tasks id
         (start-task!
          cx "lint" "%lint-answered"
          (lambda ()
            (append (list (number->string id) (number->string version))
                    (apply append
                           (map (lambda (linter)
                                  (%lint-flat (%lint-one linter directory file text seconds)))
                                linters))))))))

(define-command "%lint-answered" "languages" "Keep what linters found."
  "M-x % l i n t - a n s w e r e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (unless (null? data)
      (define id (string->number (car data)))
      (define version (string->number (cadr data)))
      (let loop ([left (cddr data)])
        (unless (null? left)
          (define source (car left))
          (cond
            [(equal? (cadr left) "error")
             (message! cx (list-ref left 2))
             (loop (list-tail left 3))]
            [else
             (define count (string->number (list-ref left 2)))
             (define-values (found rest) (%lint-take (list-tail left 3) count (list)))
             (set-linter-diagnostics! cx id version source found)
             (loop rest)]))))))

;; The first count findings, of five strings each, and what follows them.
(define (%lint-take strings count taken)
  (if (= count 0)
      (values (reverse taken) strings)
      (%lint-take (list-tail strings 5) (- count 1)
                  (cons (list (list-ref strings 0) (list-ref strings 1) (list-ref strings 2)
                              (list-ref strings 3) (list-ref strings 4))
                        taken))))

(define-command "lint-buffer" "languages"
  "Run the linters of this buffer's mode over its text."
  "M-x l i n t - b u f f e r RET"
  (lambda (cx)
    (cond
      [(null? (%linters-of (major-mode cx))) (message! cx "No linter for this mode")]
      [(null? (%linters-found (major-mode cx)))
       (message! cx "No linter of this mode is installed")]
      [(%tools-allowed cx "lint-buffer") (%lint-start cx)])))

(define-command "lint-fix" "languages"
  "Mend this buffer with what the linters of its mode can fix by themselves."
  "M-x l i n t - f i x RET"
  (lambda (cx)
    (define fixes
      (filter (lambda (fix) (pair? fix))
              (map (lambda (linter) (list-ref linter 3)) (%linters-of (major-mode cx)))))
    (cond
      [(null? fixes) (message! cx "No linter of this mode can fix anything")]
      [(%tools-allowed cx "lint-fix") (%format-run cx fixes #f)])))

;; Beside typing, so it never waits, and with a second for each linter, as a hook that
;; takes more than two is turned off.
(add-hook! "idle-hook" "linting"
  (lambda (cx)
    (when (and (equal? (buffer-setting cx 'lint-on-idle) #t)
               (pair? (%linters-of (major-mode cx)))
               (%formatting-trusted? (%tools-root cx)))
      (define id (buffer-id cx (buffer-name cx)))
      (define directory (%tools-root cx))
      (define file (or (buffer-path cx) (string-append directory "/" (buffer-name cx))))
      (define text (buffer-substring cx 0 (buffer-size cx)))
      (for-each (lambda (linter)
                  (define ran (%lint-one linter directory file text 1))
                  (unless (string? (cadr ran))
                    (set-linter-diagnostics! cx id (buffer-version cx id) (car ran) (cadr ran))))
                (%linters-found (major-mode cx))))))

;;; One list of what is wrong, from servers and linters

(define %diagnostics-buffer "*diagnostics*")
(define %diagnostics-model "diagnostics")

(define (%diagnostic-mark severity)
  (cond [(equal? severity "error") (list "✖" "error")]
        [(equal? severity "warning") (list "▲" "warning")]
        [else (list "●" "muted")]))

;; "name:line", the name by its last part.
(define (%diagnostic-where one)
  (define parts (split-many (list-ref one 0) "/"))
  (string-append (list-ref parts (- (length parts) 1)) ":" (list-ref one 1)))

;; The six strings of each diagnostic as lists.
(define (%diagnostic-rows strings)
  (if (null? strings)
      (list)
      (cons (list (list-ref strings 0) (list-ref strings 1) (list-ref strings 2)
                  (list-ref strings 3) (list-ref strings 4) (list-ref strings 5))
            (%diagnostic-rows (list-tail strings 6)))))

(define (%diagnostic-kind severity)
  (cond [(equal? severity "error") "errors"]
        [(equal? severity "warning") "warnings"]
        [else "info"]))

(define (%diagnostics-fill! cx rows hidden)
  ;; The keys of the rows shown, in order, for the cursor to go by.
  (set! %diagnostics-keys
        (let loop ([left rows] [number 0])
          (cond [(null? left) (list)]
                [(member (%diagnostic-kind (list-ref (car left) 3)) hidden)
                 (loop (cdr left) (+ number 1))]
                [else (cons (number->string number) (loop (cdr left) (+ number 1)))])))
  (ui-model-set!
   cx %diagnostics-buffer %diagnostics-model
   (let loop ([left rows] [number 0])
     (cond
       [(null? left) (list)]
       [(member (%diagnostic-kind (list-ref (car left) 3)) hidden)
        (loop (cdr left) (+ number 1))]
       [else
        (define one (car left))
        (define mark (%diagnostic-mark (list-ref one 3)))
        (cons (list (number->string number) "" (car mark) "" #f (cadr mark)
                    (list (%diagnostic-where one) "ui-text")
                    (list (%tool-first-line (list-ref one 4)) "ui-text")
                    (list (list-ref one 5) "ui-muted"))
              (loop (cdr left) (+ number 1)))])))
  (%diagnostics-step! cx 0))

(define %diagnostics-keys (list))

;; Moves the cursor of the list by so many rows, putting it on the first if it is on none.
(define (%diagnostics-step! cx step)
  (unless (null? %diagnostics-keys)
    (define on (ui-model-cursor cx %diagnostics-buffer %diagnostics-model))
    (define here
      (let loop ([left %diagnostics-keys] [n 0])
        (cond [(null? left) #f]
              [(equal? (car left) on) n]
              [else (loop (cdr left) (+ n 1))])))
    (define to (if here (max 0 (min (- (length %diagnostics-keys) 1) (+ here step))) 0))
    (ui-model-view! cx %diagnostics-buffer %diagnostics-model (list-ref %diagnostics-keys to)
                    (list))))

(define-command "diagnostics-next" "languages"
  "Move the cursor of the list of diagnostics to the next one."
  "M-x d i a g n o s t i c s - n e x t RET"
  (lambda (cx) (%diagnostics-step! cx 1)))

(define-command "diagnostics-previous" "languages"
  "Move the cursor of the list of diagnostics to the one before."
  "M-x d i a g n o s t i c s - p r e v i o u s RET"
  (lambda (cx) (%diagnostics-step! cx -1)))

(define-component "diagnostics-list"
  (lambda (state)
    (define rows (hash-ref state 'rows))
    (define hidden (hash-ref state 'hidden))
    (define (filtering kind)
      (ui-toggle kind (not (member kind hidden)) 'key kind))
    (framed
     (list 'border 'none 'padding 1)
     (row (list 'gap 3)
          (text "Diagnostics" 'face 'ui-heading)
          (text (string-append (number->string (length rows)) " in the project") 'face 'ui-muted)
          (filtering "errors") (filtering "warnings") (filtering "info"))
     (ui-table %diagnostics-model (list "" "Where" "Message" "Source")
               'label "Diagnostics"
               'rows (max 1 (min 24 (length rows)))
               'on-activate "diagnostics-open"
               'focus #t)
     (row (list 'gap 1)
          (text (ui-keycaps "RET")) (text "go" 'face 'ui-muted)
          (text (ui-keycaps "n p")) (text "next / prev" 'face 'ui-muted)
          (text (ui-keycaps "f")) (text "format buffer" 'face 'ui-muted)
          (text (ui-keycaps ".")) (text "quick fix" 'face 'ui-muted)
          (text (ui-keycaps "P")) (text "whole project" 'face 'ui-muted))))
  (lambda (state event)
    (define cx (ui-event-context))
    (cond
      [(equal? (ui-event-name event) "toggle")
       (define kind (ui-event-key event))
       (define hidden
         (if (equal? (ui-event-value event) "true")
             (filter (lambda (one) (not (equal? one kind))) (hash-ref state 'hidden))
             (cons kind (hash-ref state 'hidden))))
       (%diagnostics-fill! cx (hash-ref state 'rows) hidden)
       (hash-insert state 'hidden hidden)]
      [else state]))
  (hash 'rows (list) 'hidden (list)))

;; The diagnostics of the list as it was last filled, for its commands.
(define %diagnostics-shown (list))

(define-command "list-diagnostics" "languages"
  "List everything language servers and linters say is wrong, in the open buffers and in files a server reports that are not open, to go to. The list follows what they say while it is open."
  "C-c !"
  (lambda (cx) (ask-all-diagnostics! cx "%diagnostics-listed")))
(bind-key "C-c !" "list-diagnostics")

(define-command "list-project-diagnostics" "languages"
  "Ask the language servers for what is wrong in the whole project, not only in the files open, and list it with the rest, a file after another. A server that cannot give it says so; the list fills as the others answer."
  "M-x l i s t - p r o j e c t - d i a g n o s t i c s RET"
  (lambda (cx)
    (ask-project-diagnostics! cx)
    (ask-all-diagnostics! cx "%diagnostics-listed")))

(define-command "%diagnostics-listed" "languages" "Show the list of diagnostics."
  "M-x % d i a g n o s t i c s - l i s t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (unless (null? data)
      (define rows (%diagnostic-rows (cdr data)))
      (set! %diagnostics-shown rows)
      (ui-open! cx "diagnostics-list" %diagnostics-buffer)
      (ui-set-state! cx %diagnostics-buffer (hash 'rows rows 'hidden (list)))
      (%diagnostics-fill! cx rows (list))
      (display-buffer cx %diagnostics-buffer))))

;; Where the cursor of the list is among the rows shown, or 0.
(define (%diagnostics-at cx)
  (define on (ui-model-cursor cx %diagnostics-buffer %diagnostics-model))
  (let loop ([left %diagnostics-keys] [n 0])
    (cond [(null? left) 0]
          [(equal? (car left) on) n]
          [else (loop (cdr left) (+ n 1))])))

;; Fills the list again with what is wrong now, with the same kinds hidden and the
;; cursor on the same diagnostic, or else as near to where it was.
(define-command "%diagnostics-refreshed" "languages"
  "Fill the list of diagnostics again with what is wrong now."
  "M-x % d i a g n o s t i c s - r e f r e s h e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define state (ui-state %diagnostics-buffer))
    (define rows (if (null? data) (list) (%diagnostic-rows (cdr data))))
    (when (and state (not (null? data)) (not (equal? rows %diagnostics-shown)))
      (define at (%diagnostics-at cx))
      (define was (and (< at (length %diagnostics-keys))
                       (list-ref %diagnostics-shown
                                 (string->number (list-ref %diagnostics-keys at)))))
      (set! %diagnostics-shown rows)
      (ui-set-state! cx %diagnostics-buffer (hash-insert state 'rows rows))
      (%diagnostics-fill! cx rows (hash-ref state 'hidden))
      (unless (null? %diagnostics-keys)
        (define same (let loop ([left rows] [number 0])
                       (cond [(null? left) #f]
                             [(equal? (car left) was) (number->string number)]
                             [else (loop (cdr left) (+ number 1))])))
        (ui-model-view! cx %diagnostics-buffer %diagnostics-model
                        (if (and same (member same %diagnostics-keys))
                            same
                            (list-ref %diagnostics-keys (min at (- (length %diagnostics-keys) 1))))
                        (list))))))

;; Only while a window shows the list, as what is wrong changes with much typing.
(define (%diagnostics-refresh! cx)
  (when (member %diagnostics-buffer
                (map (lambda (window) (window-buffer cx window)) (window-ids cx)))
    (ask-all-diagnostics! cx "%diagnostics-refreshed")))

(add-hook! "diagnostics-changed-hook" "diagnostics-list" %diagnostics-refresh!)
;; What changed while the list was away is there when it is back.
(add-hook! "buffer-switched-hook" "diagnostics-list" %diagnostics-refresh!)

;; The diagnostic of the row the cursor is on, or #f.
(define (%diagnostic-chosen cx)
  (define data (command-data cx))
  ;; The row activated, or else the one the cursor of the list is on, for the keys.
  (define key (if (> (length data) 1)
                  (list-ref data 1)
                  (ui-model-cursor cx %diagnostics-buffer %diagnostics-model)))
  (define number (and key (string->number key)))
  (and number (< number (length %diagnostics-shown)) (list-ref %diagnostics-shown number)))

;; Goes to a diagnostic's place in another window.
(define (%diagnostics-go! cx one)
  (use-other-window! cx)
  (if (starts-with? (car one) "/")
      (open-file! cx (car one))
      (display-buffer cx (car one)))
  (show-at-place! cx (string->number (cadr one)) (string->number (caddr one)))
  (message! cx (%tool-first-line (list-ref one 4))))

(define-command "diagnostics-open" "languages"
  "Go to the place of the diagnostic of the row the cursor is on, in another window."
  "M-x d i a g n o s t i c s - o p e n RET"
  (lambda (cx)
    (define one (%diagnostic-chosen cx))
    (if one
        (%diagnostics-go! cx one)
        (message! cx "No diagnostic is chosen"))))

(define-major-mode "diagnostics-mode" "Diagnostics"
  "Show this buffer as the list of diagnostics."
  (list %diagnostics-buffer))

;; Goes to the chosen diagnostic and runs a command there.
(define (%diagnostics-there cx command)
  (define one (%diagnostic-chosen cx))
  (cond [one (%diagnostics-go! cx one)
             ;; Queued after the move, so it acts where the diagnostic is.
             (run-command! cx command)]
        [else (message! cx "No diagnostic is chosen")]))

(define-command "diagnostics-format" "languages"
  "Go to the diagnostic of the row the cursor is on and format its buffer."
  "M-x d i a g n o s t i c s - f o r m a t RET"
  (lambda (cx) (%diagnostics-there cx "format-buffer")))

(define-command "diagnostics-fix" "languages"
  "Go to the diagnostic of the row the cursor is on and choose from what the language server offers there."
  "M-x d i a g n o s t i c s - f i x RET"
  (lambda (cx) (%diagnostics-there cx "code-actions")))

(for-each
 (lambda (binding) (bind-key-in "diagnostics-mode" (car binding) (cadr binding)))
 (list (list "n" "diagnostics-next")
       (list "p" "diagnostics-previous")
       (list "f" "diagnostics-format")
       (list "." "diagnostics-fix")
       (list "g" "list-diagnostics")
       (list "P" "list-project-diagnostics")
       (list "q" "quit-window")))

(define-reload! "diagnostics-mode" "list-diagnostics")

(display-rule! 'diagnostics (list "name" "*diagnostics*") (list "panel-right") (list "columns" 66) #t)
