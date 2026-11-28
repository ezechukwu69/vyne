;; Loaded into every engine before anything else. See
;; docs/features/scheme-runtime.md.

;; Command names to their procedures.
(define %commands (hash))

(%document! "define-command"
            "commands"
            "name category description example procedure"
            "Define a command, or replace the one of its name, built-in commands included. The procedure is called with the command's context. A missing name, category, description or example is an error."
            "(define-command \"shout\" \"editing\" \"Add an exclamation mark.\" \"(shout cx)\"\n  (lambda (cx) (replace! cx (buffer-size cx) (buffer-size cx) \"!\")))")

(define (define-command name category description example procedure)
  (if (function? procedure)
      (begin
        (%declare-command! name category description example)
        (set! %commands (hash-insert %commands name procedure)))
      (error "define-command needs a procedure for" name)))

(define (%run-command name context)
  (let ([procedure (hash-try-get %commands name)])
    (if procedure
        (procedure context)
        (error "the script runtime no longer has the command" name))))
