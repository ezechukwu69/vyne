;; Compilation: a command run with its output in a buffer of its own, and the errors
;; it names to go to. The running, the colours and the keeping up with output are
;; Rust's: see docs/features/processes.md.

(define %compile-buffer "*compilation*")

(define-major-mode "compilation-mode" "Compilation"
  "Show this buffer as the output of a command, with its errors to go to."
  (list "*compilation*"))

;; The command run last and the directory it was run in, once one has been.
(define %compiled #f)
;; The line of the output whose place was gone to last.
(define %compile-at -1)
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

(%document! "run-compilation!"
            "processes"
            "cx command directory"
            "Run a command line in a directory, by the shell the compile-shell setting names, with its output shown in the buffer *compilation*, ending any that is running there. M-x recompile runs it again."
            "(run-compilation! cx \"echo hello\" \"/tmp\")")

(define (run-compilation! cx command directory)
  (%compile! cx (list (setting 'compile-shell) "-c" command) command directory)
  (set! %compiled (list command directory)))

;; Runs a program given as its words, which no shell reads, showing a line for it.
(define (%compile-program! cx program shown directory)
  (%compile! cx program shown directory)
  (set! %compiled (list shown directory program)))

(set! %lens-program %compile-program!)

(define (%compile! cx program shown directory)
  (set! %compile-at -1)
  (set-buffer-text! cx %compile-buffer
                    (string-append "In " directory "\n$ " shown "\n\n"))
  (start-process! cx
                  %compile-buffer
                  ;; Asks tools that colour only for a terminal to colour here too.
                  (append (list "/usr/bin/env" "CLICOLOR_FORCE=1" "FORCE_COLOR=1"
                                "CARGO_TERM_COLOR=always")
                          program)
                  directory
                  "compile"
                  #f)
  (display-buffer cx %compile-buffer))

;; How a compilation ended, as the command told of it is given it.
(define (%compile-ended cx data)
  (define kind (list-ref data 2))
  (define detail (list-ref data 3))
  (message! cx
            (cond [(and (equal? kind "exited") (equal? detail "0")) "Compilation finished"]
                  [(equal? kind "exited")
                   (string-append "Compilation exited with code " detail)]
                  [(equal? kind "signalled")
                   (string-append "Compilation ended by signal " detail)]
                  [else detail])))

(define-command "compile" "processes"
  "Ask for a command line and run it, in the project of this buffer or else its directory, showing its output in *compilation*; from there, where the last one ran. Errors it names can be gone to with next-error."
  "C-x p c C-g"
  (lambda (cx)
    (define data (command-data cx))
    (define answer (prompt-answer cx))
    (cond
      ;; Run by Vyne as the command it ran ends.
      [(and (not answer) (pair? data) (equal? (car data) "ended")) (%compile-ended cx data)]
      [(not answer)
       (prompt-text! cx "Compile command: " "compile"
                     (if %compiled (car %compiled) "make -k"))]
      [(equal? (trim answer) "") (message! cx "No command given")]
      [else
       ;; The output has no directory of its own: from it, the last one's is meant.
       (run-compilation! cx
                         answer
                         (if (and %compiled (equal? (buffer-name cx) %compile-buffer))
                             (cadr %compiled)
                             (or (current-project cx) (buffer-directory cx))))])))
(bind-key "C-x p c" "compile")

(define-command "recompile" "processes"
  "Run the last compile command again, in the directory it was run in."
  "M-x r e c o m p i l e RET"
  (lambda (cx)
    (cond
      [(not %compiled) (message! cx "Nothing has been compiled yet")]
      [(null? (cddr %compiled)) (run-compilation! cx (car %compiled) (cadr %compiled))]
      [else
       (%compile-program! cx (caddr %compiled) (car %compiled) (cadr %compiled))])))

(define-command "kill-compilation" "processes"
  "End the command running in *compilation*, and everything it started."
  "M-x k i l l - c o m p i l a t i o n RET"
  (lambda (cx) (kill-process! cx %compile-buffer)))

;; The places the output names, in order: lists of the line of the output from zero,
;; the file, its line and its column, the last of which may be empty.
(define (%compile-places cx)
  (define id (buffer-id cx %compile-buffer))
  (if id
      (regexp-lines (map cadr %error-patterns)
                    (buffer-substring-of cx id 0 (buffer-size-of cx id)))
      (list)))

;; Opens what a place names, in another window if the output is to stay in sight.
(define (%compile-open cx place beside)
  (define file (cadr place))
  (define line (string->number (list-ref place 2)))
  (define column (string->number (list-ref place 3)))
  (define directory (if %compiled (cadr %compiled) (buffer-directory cx)))
  (set! %compile-at (string->number (car place)))
  (when beside (use-other-window! cx))
  (open-file! cx
              (cond [(starts-with? file "/") file]
                    [(ends-with? directory "/") (string-append directory file)]
                    [else (string-append directory "/" file)]))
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
  (define place (find (%compile-places cx) %compile-at))
  (if place
      (%compile-open cx place (equal? (buffer-name cx) %compile-buffer))
      (message! cx none)))

(define-command "next-error" "processes"
  "Go to the place the next error of *compilation* names."
  "M-g e"
  (lambda (cx) (%compile-step cx %compile-after "No more errors")))
(bind-key "M-g e" "next-error")

(define-command "previous-error" "processes"
  "Go to the place the error before in *compilation* names."
  "M-g E"
  (lambda (cx) (%compile-step cx %compile-before "No errors before this one")))
(bind-key "M-g E" "previous-error")

;; The line the cursor is on, from zero.
(define (%compile-line cx)
  (line-at cx (cadr (list-ref (selections cx) (primary-selection cx)))))

;; Moves the cursor within the output to the line of a place.
(define (%compile-move cx find none)
  (if (equal? (buffer-name cx) %compile-buffer)
      (let ([place (find (%compile-places cx) (%compile-line cx))])
        (if place
            (begin
              (display-buffer cx %compile-buffer)
              (show-at-line! cx (+ 1 (string->number (car place)))))
            (message! cx none)))
      (message! cx "This is for the output in *compilation*")))

(define-command "compilation-next-error" "processes"
  "Move to the next line of *compilation* that names a place."
  "M-x c o m p i l a t i o n - n e x t - e r r o r RET"
  (lambda (cx) (%compile-move cx %compile-after "No more errors")))

(define-command "compilation-previous-error" "processes"
  "Move to the line before that names a place in *compilation*."
  "M-x c o m p i l a t i o n - p r e v i o u s - e r r o r RET"
  (lambda (cx) (%compile-move cx %compile-before "No errors before this one")))

(define-command "compile-goto-error" "processes"
  "Go to the place named on this line of *compilation*, or on the first line after it that names one, in another window."
  "M-x c o m p i l e - g o t o - e r r o r RET"
  (lambda (cx)
    (if (equal? (buffer-name cx) %compile-buffer)
        (let ([place (%compile-after (%compile-places cx)
                                     (- (%compile-line cx) 1))])
          (if place
              (%compile-open cx place #t)
              (message! cx "No place is named here or below")))
        (message! cx "This is for the output in *compilation*"))))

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
(bind-key-in "compilation-mode" "q" "quit-window")

(display-rule! 'compilation (list 'name "*compilation*") (list "popup-bottom") 30 #t)
