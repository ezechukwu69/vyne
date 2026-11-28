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

(%document! "bind-key-in"
            "keys"
            "keymap keys command"
            "Bind a key sequence in a keymap other than the global one. The keys of the \"minibuffer\" keymap apply while a prompt is open, before the global ones."
            "(bind-key-in \"minibuffer\" \"C-j\" \"minibuffer-accept\")")

(define (bind-key-in keymap keys command)
  (%bind-key-in! keymap keys command))

(%document! "prompt!"
            "prompts"
            "cx label command candidates"
            "Ask the user to choose among candidates, each a string, or a list of a string and a note shown beside it. When one is chosen the command named is run, and prompt-answer gives it the choice."
            "(prompt! cx \"Colour: \" \"pick-colour\" (list \"red\" (list \"blue\" \"calm\")))")

(define (prompt! cx label command candidates)
  (%prompt! cx label command
            (map (lambda (candidate)
                   (if (string? candidate) (list candidate) candidate))
                 candidates)))

(%document! "prompt-with-data!"
            "prompts"
            "cx label command candidates data"
            "As prompt!, and keep a list of strings, which command-data gives the command that is run with the answer. It carries what the question was about, which another user's question cannot overwrite."
            "(prompt-with-data! cx \"Sure? \" \"confirmed\" (list \"no\" \"yes\") (list \"notes.txt\"))")

(define (prompt-with-data! cx label command candidates data)
  (prompt! cx label command candidates)
  (%prompt-keep! cx data))

;; Where buffers are shown is decided here and nowhere else in Scheme.

(define %display %show-buffer!)

(%document! "display-buffer"
            "buffers"
            "cx name"
            "Show the buffer of a name where the display function puts it, which unless replaced is the window the command was run in. Commands that show a buffer by name do it with this, so that one function decides for all of them. A file being opened is not yet shown through it."
            "(display-buffer cx \"*scratch*\")")

(define (display-buffer cx name)
  (%display cx name))

(%document! "display-buffer-function"
            "buffers"
            ""
            "Return the procedure display-buffer calls, which takes a command's context and a buffer's name."
            "(display-buffer-function)")

(define (display-buffer-function)
  %display)

(%document! "set-display-buffer-function!"
            "buffers"
            "procedure"
            "Replace the procedure display-buffer calls. To add to what is done now, keep the present procedure and call it: calling display-buffer from the new one would never end."
            "(let ([show (display-buffer-function)])\n  (set-display-buffer-function!\n    (lambda (cx name)\n      (message! cx name)\n      (show cx name))))")

(define (set-display-buffer-function! procedure)
  (if (function? procedure)
      (set! %display procedure)
      (error "set-display-buffer-function! needs a procedure, not" procedure)))

(define (%run-command name context)
  (let ([procedure (hash-try-get %commands name)])
    (if procedure
        (procedure context)
        (error "the script runtime no longer has the command" name))))
