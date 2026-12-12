;; What is there for each language: its grammar, language servers and debuggers.
;; Scheme says what is declared and by whom; Rust looks for the programs and writes it
;; out, for M-x language-health here and for vyne health in the terminal.

;; Plain rows of strings, each starting with what it is of (see health.rs). The servers
;; are as language-servers gives them, the choices as language-server-choices does.
(define (%health-facts servers choices)
  (define (origin kind name)
    (or (hash-try-get %origins (string-append kind " " name)) "vyne"))
  (define languages (map car %language-modes))
  (define (debugger name)
    (define entry (hash-ref %debug-adapters name))
    (define command (car entry))
    (append (list "debugger" name (origin "debugger" name) (string-join (cadr entry) " "))
            (map to-string command)))
  (define (grammar name)
    (define source (%grammar-source name))
    (append (list "grammar" name (origin "grammar" name)) (if source source (list))))
  (append
   (map (lambda (mode)
          (define name (car mode))
          (list "mode" name (cadr mode) (origin "mode" name)
                (or (hash-try-get %mode-grammars name) "")
                (string-join (caddr mode) " ")
                (if (member name languages) "language" "")))
        %major-modes)
   (map (lambda (row)
          (append (list "server" (car row) (origin "server" (car row))) (cdr row)))
        servers)
   (map (lambda (line) (list "group" line)) choices)
   (map debugger (debug-adapters))
   (map grammar
        (%health-grammar-names (hash-values->list %mode-grammars) (hash-keys->list %grammar-sources)))
   (list (list "grammars" (%grammar-directory) (if (setting 'grammar-fetching) "fetch" "")))))

;; The grammars modes ask for, and those declared besides.
(define (%health-grammar-names asked declared)
  (let loop ([left (append declared asked)] [seen (hash)] [found (list)])
    (cond
      [(null? left) found]
      [(or (equal? (car left) "") (hash-contains? seen (car left)))
       (loop (cdr left) seen found)]
      [else (loop (cdr left) (hash-insert seen (car left) #t) (cons (car left) found))])))

(define-command "language-health" "languages"
  "List each language with its Tree-sitter grammar, its language servers and its debuggers, and whether each is installed, those of your own first. vyne health says the same in a terminal."
  "M-x l a n g u a g e - h e a l t h RET"
  (lambda (cx)
    (define facts (%health-facts (language-servers cx) (language-server-choices cx)))
    (set-buffer-text! cx "*language-health*" "Looking for each program...\n")
    (display-buffer cx "*language-health*")
    ;; Beside the editor: it asks Python and Xcode, which can take seconds to answer.
    (start-task! cx "language health" "%language-health-read" (lambda () (%health-report facts)))))

(define-command "%language-health-read" "languages" "Show what language-health found."
  "M-x % l a n g u a g e - h e a l t h - r e a d RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (pair? data) (set-buffer-text! cx "*language-health*" (car data)))))
