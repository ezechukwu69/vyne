;; Compilation: a command run with its output in a buffer of its own, and the errors
;; it names to go to. The running, the colours and the keeping up with output are
;; Rust's: see docs/features/processes.md.

;; What Helix's catalogue declared is past (see %origin in prelude.scm).
(set! %origin "vyne")

(define %compile-buffer "*compilation*")

;; *compilation*, and *2 compilation* and so on, which end the same way.
(define-major-mode "compilation-mode" "Compilation"
  "Show this buffer as the output of a command, with its errors to go to."
  (list "*compilation*"))

;; %compilations, what ran in each compilation's buffer, is in prelude.scm.
;; The buffer of the compilation run last.
(define %compile-last %compile-buffer)
;; For each compilation, the line of its output whose place was gone to last.
(define %compile-ats (hash))
;; Whether the compilation being asked for is to read what is typed to it.
(define %compile-with-input #f)
;; What finds the places output names: lists of a name and a pattern.
(define %error-patterns (list))

(%document! "define-error-pattern!"
            "processes"
            "name pattern"
            "Find places in the output of compile with a regular expression, and highlight them there, in place of any of this name. Its first group is the file, its second the line, counted from one, and a third, if there is one, the column. It is tried on each line, and the first pattern defined that fits a line counts."
            "(define-error-pattern! \"lua\" \"^lua: ([^:]+):([0-9]+):\")")

(define (define-error-pattern! name pattern)
  ;; The file, the line and any column are shown as places to click. The first of
  ;; these says if it is not a pattern, or lacks a group, before anything is kept.
  (define (show part group)
    (font-lock! (string-append "compile-" part "-" name)
                (list "mode" "compilation-mode")
                pattern
                "compile-place"
                group))
  (show "file" 1)
  (show "line" 2)
  (remove-font-lock! (string-append "compile-column-" name))
  ;; A pattern need not have a third group.
  (with-handler (lambda (_) #f) (show "column" 3))
  (set! %error-patterns
        (append (filter (lambda (one) (not (equal? (car one) name))) %error-patterns)
                (list (list name pattern)))))

;; Rust, whose places are on lines of their own, and where a program panicked.
(define-error-pattern! "rust" "^\\s*--> (.+?):(\\d+):(\\d+)")
(define-error-pattern! "rust-panic" "panicked at ([^\\s:]+\\.\\w+):(\\d+):(\\d+)")
(define-error-pattern! "python" "^\\s*File \"([^\"]+)\", line (\\d+)")
;; TypeScript's compiler and Microsoft's.
(define-error-pattern! "parentheses" "^\\s*([^\\s(][^(]*?\\.\\w+)\\((\\d+),(\\d+)\\)")
;; A JavaScript stack.
(define-error-pattern! "stack" "^\\s*at (?:.*\\()?([^\\s()]+\\.\\w+):(\\d+):(\\d+)\\)?")
(define-error-pattern! "dart"
  "^\\s*(?:error|warning|info) [-•] ([^\\s:]+\\.\\w+):(\\d+):(\\d+)")
;; C compilers, Go, search tools and much else.
(define-error-pattern! "plain" "^\\s*([^\\s:()'\"]+\\.\\w+):(\\d+)(?::(\\d+))?\\b")

;; Whether a buffer holds a compilation's output.
(define (%compilation? name) (hash-contains? %compilations name))

;; The compilation a command is about: the one whose output it is in, else the last.
(define (%compile-current cx)
  (if (%compilation? (buffer-name cx)) (buffer-name cx) %compile-last))

;; Where a new compilation goes: the output it is asked for from, else the first of
;; *compilation*, *2 compilation* and so on that has nothing running.
(define (%compile-free cx)
  (define (from count)
    (define name
      (if (= count 1)
          %compile-buffer
          (string-append "*" (number->string count) " compilation*")))
    (if (process-running? cx name) (from (+ count 1)) name))
  (if (%compilation? (buffer-name cx)) (buffer-name cx) (from 1)))

(%document! "run-compilation!"
            "processes"
            "cx command directory"
            "Run a command line in a directory, by the shell the compile-shell setting names, with its output shown in the buffer *compilation*, or if a command is still running there in *2 compilation* and so on. Run from such a buffer, it ends any command running there and runs in it. M-x recompile runs it again."
            "(run-compilation! cx \"echo hello\" \"/tmp\")")

(define (run-compilation! cx command directory)
  (%compile! cx (%compile-free cx) (list command directory #f #f)))

;; By compilation buffer: what to do once its command exits with 0, done once.
(define %compile-then (hash))

(%document! "run-compilation-then!"
            "processes"
            "cx command directory proceed"
            "Run a command line as run-compilation! does, and once it exits with 0, call proceed with a command's context. If it fails or is ended, proceed is not called."
            "(run-compilation-then! cx \"true\" \"/tmp\" (lambda (cx) (message! cx \"built\")))")

(define (run-compilation-then! cx command directory proceed)
  (define name (%compile-free cx))
  (%compile! cx name (list command directory #f #f))
  (set! %compile-then (hash-insert %compile-then name proceed)))

;; By compilation buffer: what to call with how it ended however it did, done once.
(define %compile-finally (hash))

;; Runs a command line into the buffer of a name, and when it ends, however it does,
;; calls finally with a command's context, "exited" or "signalled", and the code.
(define (%compile-finally! cx name command directory finally)
  (%compile! cx name (list command directory #f #f))
  (set! %compile-finally (hash-insert %compile-finally name finally)))

;; Runs a program given as its words, which no shell reads, showing a line for it.
(define (%compile-program! cx program shown directory)
  (%compile! cx (%compile-free cx) (list shown directory program #f)))

;; The same, and once it exits with 0, calls proceed with a context and the buffer's name.
(define (%compile-program-then! cx program shown directory proceed)
  (define name (%compile-free cx))
  (%compile! cx name (list shown directory program #f))
  (set! %compile-then
        (hash-insert %compile-then name (lambda (cx) (proceed cx name)))))

(set! %lens-program %compile-program!)

;; What the projects' commands use.
(set! %project-last-command
      (lambda ()
        (define last (%compiled-in %compile-last))
        (and last (car last))))
(set! %project-run! run-compilation!)

;; Runs what a compilation is to run, as %compilations keeps it, into a buffer.
(define (%compile! cx name ran)
  (define shown (car ran))
  (define directory (cadr ran))
  (define program (or (caddr ran) (list (setting 'compile-shell) "-c" shown)))
  (define start (if (list-ref ran 3) start-process-with-input! start-process!))
  (set! %compilations (hash-insert %compilations name ran))
  (set! %compile-last name)
  (set! %compile-ats (hash-insert %compile-ats name -1))
  (set! %line-clicks (hash-insert %line-clicks name %compile-click))
  (set-buffer-text! cx name (string-append "In " directory "\n$ " shown "\n\n"))
  (start cx
         name
         ;; Asks tools that colour only for a terminal to colour here too.
         (append (list "/usr/bin/env" "CLICOLOR_FORCE=1" "FORCE_COLOR=1"
                       "CARGO_TERM_COLOR=always")
                 program)
         directory
         "compile"
         #f)
  (display-buffer cx name))

;; How a compilation ended, as the command told of it is given it.
(define (%compile-ended cx data)
  (define name (list-ref data 1))
  (define kind (list-ref data 2))
  (define detail (list-ref data 3))
  (define then (hash-try-get %compile-then name))
  (set! %compile-then (hash-insert %compile-then name #f))
  (define finally (hash-try-get %compile-finally name))
  (set! %compile-finally (hash-insert %compile-finally name #f))
  (define said
    (cond [(and (equal? kind "exited") (equal? detail "0")) "Compilation finished"]
          [(equal? kind "exited") (string-append "Compilation exited with code " detail)]
          [(equal? kind "signalled") (string-append "Compilation ended by signal " detail)]
          [else detail]))
  (message! cx (if (equal? name %compile-buffer) said (string-append name ": " said)))
  (when (and then (equal? kind "exited") (equal? detail "0"))
    (then cx))
  (when (function? finally) (finally cx kind detail)))

(define-command "compile" "processes"
  "Ask for a command line and run it, in the project of this buffer or else its directory, showing its output in *compilation*, or in *2 compilation* and so on while one runs there; from a compilation's output, where it ran and in its place. With C-u, what is typed with i in the output is given it to read. Errors it names can be gone to with next-error."
  "C-x p c C-g"
  (lambda (cx)
    (define data (command-data cx))
    (define answer (prompt-answer cx))
    (define here (%compiled-in (%compile-current cx)))
    (cond
      ;; Run by Vyne as the command it ran ends.
      [(and (not answer) (pair? data) (equal? (car data) "ended")) (%compile-ended cx data)]
      [(not answer)
       (set! %compile-with-input (and (prefix-argument cx) #t))
       (prompt-text! cx
                     (if %compile-with-input "Compile with input: " "Compile command: ")
                     "compile"
                     (if here (car here) "make -k"))]
      [(equal? (trim answer) "") (message! cx "No command given")]
      [else
       ;; The output has no directory of its own: from it, its compilation's is meant.
       (let ([directory (if (%compilation? (buffer-name cx))
                            (cadr here)
                            (project-directory cx))])
         (%compile! cx (%compile-free cx) (list answer directory #f %compile-with-input)))])))
(bind-key "C-x p c" "compile")

;; What ran in a compilation's buffer, or #f.
(define (%compiled-in name) (hash-try-get %compilations name))

(define-command "recompile" "processes"
  "Run a compilation again, in the directory and the buffer it ran in: the one whose output this is, or else the last."
  "M-x r e c o m p i l e RET"
  (lambda (cx)
    (define name (%compile-current cx))
    (define ran (%compiled-in name))
    (if ran
        (%compile! cx name ran)
        (message! cx "Nothing has been compiled yet"))))

(define-command "kill-compilation" "processes"
  "End the command running in this compilation's output, or else in the last one's, and everything it started."
  "M-x k i l l - c o m p i l a t i o n RET"
  (lambda (cx) (kill-process! cx (%compile-current cx))))

;; Typing to a compilation, which C-u C-x p c starts to read input.
(define-command "compilation-send-input" "processes"
  "Ask for a line and give it, with a line break, to the command running in this compilation's output, or else in the last one's, showing it there too. The command must have been started with C-u C-x p c."
  "M-x c o m p i l a t i o n - s e n d - i n p u t RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (if answer
        (send-to-process! cx (%compile-current cx) (string-append answer "\n") #t)
        (prompt-text! cx "Send: " "compilation-send-input" ""))))

(define-command "compilation-end-input" "processes"
  "Tell the command running in this compilation's output, or else in the last one's, that there is nothing more for it to read."
  "M-x c o m p i l a t i o n - e n d - i n p u t RET"
  (lambda (cx) (end-process-input! cx (%compile-current cx))))

;; What make says as it goes into a directory and out again, as make -C and recursive
;; makefiles do: whether it enters, then the directory.
(define %make-directory-pattern
  "^\\S*make(?:\\[\\d+\\])?: (Entering|Leaving) directory [`'‘\"](.*?)['’\"]\\s*$")

;; Gives each place the directory make was in at its line, or "" if none: places and
;; moves are as regexp-lines returns them, in order of line.
(define (%compile-in-directories places moves stack done)
  (cond
    [(null? places) (reverse done)]
    [(and (pair? moves)
          (< (string->number (car (car moves))) (string->number (car (car places)))))
     (%compile-in-directories
      places
      (cdr moves)
      (cond [(equal? (cadr (car moves)) "Entering")
             (cons (%compile-join (if (null? stack) "" (car stack)) (caddr (car moves)))
                   stack)]
            [(null? stack) stack]
            [else (cdr stack)])
      done)]
    [else
     (%compile-in-directories
      (cdr places)
      moves
      stack
      (cons (append (car places) (list (if (null? stack) "" (car stack)))) done))]))

;; The places a compilation's output names, in order: lists of the line of the output
;; from zero, the file, its line, its column, which may be empty, and the directory
;; make was in there, or "".
(define (%compile-places-of cx name)
  (define id (buffer-id cx name))
  (if id
      (let ([text (buffer-substring-of cx id 0 (buffer-size-of cx id))])
        (%compile-in-directories (regexp-lines (map cadr %error-patterns) text)
                                 (regexp-lines (list %make-directory-pattern) text)
                                 (list)
                                 (list)))
      (list)))

;; Those of the compilation the command is about.
(define (%compile-places cx) (%compile-places-of cx (%compile-current cx)))

;; One path within another, unless it is whole by itself.
(define (%compile-join directory file)
  (cond [(or (starts-with? file "/") (equal? directory "")) file]
        [(ends-with? directory "/") (string-append directory file)]
        [else (string-append directory "/" file)]))

;; Opens what a place of the current compilation names, in another window if the
;; output is to stay in sight.
(define (%compile-open cx place beside)
  (define name (%compile-current cx))
  (define ran (%compiled-in name))
  (define file (cadr place))
  (define line (string->number (list-ref place 2)))
  (define column (string->number (list-ref place 3)))
  ;; What the output names is on the machine the command ran on.
  (define base (if ran (cadr ran) (buffer-directory cx)))
  (define directory
    (%compile-join base (%remote-file base (if (> (length place) 4) (list-ref place 4) ""))))
  (set! %compile-ats (hash-insert %compile-ats name (string->number (car place))))
  (when beside (use-other-window! cx))
  (open-file! cx (%compile-join directory (%remote-file base file)))
  (if column
      (show-at-place! cx line (max 0 (- column 1)))
      (show-at-line! cx line)))

;; The first of some places that comes after a line of the output, or #f.
(define (%compile-after places line)
  (define found
    (filter (lambda (place) (> (string->number (car place)) line)) places))
  (if (null? found) #f (car found)))

;; The last that comes before it, or #f.
(define (%compile-before places line)
  (define found
    (filter (lambda (place) (< (string->number (car place)) line)) places))
  (if (null? found) #f (car (reverse found))))

(define (%compile-step cx find none)
  (define at (or (hash-try-get %compile-ats (%compile-current cx)) -1))
  (define place (find (%compile-places cx) at))
  (if place
      (%compile-open cx place (%compilation? (buffer-name cx)))
      (message! cx none)))

(define-command "next-error" "processes"
  "Go to the place the next error of a compilation names: the one whose output this is, or else the last one run."
  "M-g e"
  (lambda (cx) (%compile-step cx %compile-after "No more errors")))
(bind-key "M-g e" "next-error")

(define-command "previous-error" "processes"
  "Go to the place the error before in a compilation names: the one whose output this is, or else the last one run."
  "M-g E"
  (lambda (cx) (%compile-step cx %compile-before "No errors before this one")))
(bind-key "M-g E" "previous-error")

;; The line the cursor is on, from zero.
(define (%compile-line cx)
  (line-at cx (cadr (list-ref (selections cx) (primary-selection cx)))))

;; Moves the cursor within the output to the line of a place.
(define (%compile-move cx find none)
  (if (%compilation? (buffer-name cx))
      (let ([place (find (%compile-places cx) (%compile-line cx))])
        (if place
            (show-at-line! cx (+ 1 (string->number (car place))))
            (message! cx none)))
      (message! cx "This is for the output of a compilation")))

(define-command "compilation-next-error" "processes"
  "Move to the next line of a compilation's output that names a place."
  "M-x c o m p i l a t i o n - n e x t - e r r o r RET"
  (lambda (cx) (%compile-move cx %compile-after "No more errors")))

(define-command "compilation-previous-error" "processes"
  "Move to the line before that names a place in a compilation's output."
  "M-x c o m p i l a t i o n - p r e v i o u s - e r r o r RET"
  (lambda (cx) (%compile-move cx %compile-before "No errors before this one")))

(define-command "compile-goto-error" "processes"
  "Go to the place named on this line of a compilation's output, or on the first line after it that names one, in another window."
  "M-x c o m p i l e - g o t o - e r r o r RET"
  (lambda (cx)
    (if (%compilation? (buffer-name cx))
        (let ([place (%compile-after (%compile-places cx)
                                     (- (%compile-line cx) 1))])
          (if place
              (%compile-open cx place #t)
              (message! cx "No place is named here or below")))
        (message! cx "This is for the output of a compilation"))))

;; A click on a place goes to it, as RET on its line does.
(define (%compile-click cx data)
  (define line (if (null? data) (%compile-line cx) (string->number (car data))))
  (define here
    (filter (lambda (place) (= (string->number (car place)) line)) (%compile-places cx)))
  (if (null? here)
      (message! cx "No place is named on this line")
      (%compile-open cx (car here) #t)))
(set! %line-clicks (hash-insert %line-clicks %compile-buffer %compile-click))

(bind-key-in "compilation-mode" "RET" "compile-goto-error")
(bind-key-in "compilation-mode" "n" "compilation-next-error")
(bind-key-in "compilation-mode" "p" "compilation-previous-error")
(bind-key-in "compilation-mode" "g" "recompile")
(bind-key-in "compilation-mode" "k" "kill-compilation")
(bind-key-in "compilation-mode" "i" "compilation-send-input")
(bind-key-in "compilation-mode" "C-c C-d" "compilation-end-input")
(bind-key-in "compilation-mode" "q" "quit-window")

(display-rule! 'compilation (list 'pattern "compilation\\*$") (list "popup-bottom") 30 #t)
