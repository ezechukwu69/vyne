;; Commands that say how each of their arguments is read: Vyne asks for them one after
;; another, then calls the command's function with them.

;; How one argument is read.
(struct %reader (kind label choices))

(%document! "read-text"
            "commands"
            "label"
            "Return a reader that asks for any text after a label, for define-interactive."
            "(read-text \"Name: \")")

(define (read-text label)
  (%reader "text" label (list)))

(%document! "read-number"
            "commands"
            "label"
            "Return a reader that asks for a number after a label, until one is typed, for define-interactive."
            "(read-number \"Times: \")")

(define (read-number label)
  (%reader "number" label (list)))

(%document! "read-choice"
            "commands"
            "label choices"
            "Return a reader that asks for one of a list of strings after a label, for define-interactive."
            "(read-choice \"Colour: \" (list \"red\" \"blue\"))")

(define (read-choice label choices)
  (%reader "choice" label choices))

(%document! "read-buffer"
            "commands"
            "label"
            "Return a reader that asks for the name of an open buffer after a label, for define-interactive."
            "(read-buffer \"Buffer: \")")

(define (read-buffer label)
  (%reader "buffer" label (list)))

(%document! "read-file"
            "commands"
            "label"
            "Return a reader that asks for a file after a label, completing paths, for define-interactive. The file need not exist."
            "(read-file \"File: \")")

(define (read-file label)
  (%reader "file" label (list)))

(define (%ask cx name reader values)
  (define kind (%reader-kind reader))
  (define label (%reader-label reader))
  (cond
    [(equal? kind "file") (prompt-file! cx label name (default-directory cx))]
    [(equal? kind "buffer")
     (prompt! cx label name
              (map (lambda (buffer) (%buffer-annotated cx buffer)) (buffer-names cx)))]
    [(equal? kind "choice") (prompt! cx label name (%reader-choices reader))]
    [else (prompt-text! cx label name "")])
  (%prompt-keep! cx values))

;; What was typed as the value the reader is for, or #f if it is none.
(define (%read-value reader typed)
  (if (equal? (%reader-kind reader) "number")
      (let ([number (string->number (trim typed))])
        (if (number? number) number #f))
      typed))

;; The values typed so far are kept, as strings, with the prompt that asks for the next.
(define (%read-arguments cx name readers procedure)
  (define answer (prompt-answer cx))
  (define before (if answer (command-data cx) (list)))
  (define refused
    (and answer (not (%read-value (list-ref readers (length before)) answer))))
  (define typed
    (if (and answer (not refused)) (append before (list answer)) before))
  (when refused
    (message! cx (string-append "Not a number: " answer)))
  (if (< (length typed) (length readers))
      (%ask cx name (list-ref readers (length typed)) typed)
      (apply procedure (cons cx (map %read-value readers typed)))))

(%document! "define-interactive"
            "commands"
            "name category description example readers procedure"
            "Declare a command that users can run, which asks for each of its arguments and then calls the procedure with a command's context and their values, and return the command, which bind-key takes. Each reader says how one argument is read: read-text, read-number, read-choice, read-buffer or read-file. A function not declared so, or with define-command, can be called from Scheme and is not offered to users."
            "(define-interactive 'greet 'user \"Greet someone a few times.\"\n  \"M-x greet RET Ada RET 2 RET\"\n  (list (read-text \"Name: \") (read-number \"Times: \"))\n  (lambda (cx name times)\n    (message! cx (string-append \"Hello, \" name \" x\" (to-string times)))))")

(define (define-interactive given category description example readers procedure)
  (define name (%name given))
  (unless (function? procedure)
    (error "define-interactive needs a procedure for" name))
  (for-each (lambda (reader)
              (unless (%reader? reader)
                (error "define-interactive needs readers, made with read-text and the like, for" name)))
            readers)
  (define-command name category description example
    (lambda (cx) (%read-arguments cx name readers procedure))))
