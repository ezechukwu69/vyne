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

(%document! "define-helper-command"
            "commands"
            "name helper category description example interactive"
            "Declare a command that runs a Rust helper of the core, which does not wait for Scheme. A missing name, category, description or example is an error; a helper the core does not have is reported by the core."
            "(define-helper-command \"forward-too\" \"forward-char\" \"movement\"\n  \"Move every cursor forward one character.\" \"a C-b M-x forward-too\" #t)")

(define (define-helper-command name helper category description example interactive)
  (%declare-helper-command! name helper category description example interactive))

(%document! "bind-key"
            "keys"
            "keys command"
            "Bind a key sequence, written as in Emacs, to a command, replacing what the same sequence ran. A sequence that cannot be read is an error; one that overlaps a longer or shorter binding is reported by the core."
            "(bind-key \"C-c u\" \"undo\")")

(define (bind-key keys command)
  (%bind-key! keys command))

(define (%run-command name context)
  (let ([procedure (hash-try-get %commands name)])
    (if procedure
        (procedure context)
        (error "the script runtime no longer has the command" name))))
