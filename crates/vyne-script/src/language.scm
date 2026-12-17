;; Language servers: which there are, and the commands for what they say. The editor
;; runs them in Rust (docs/features/language-servers.md).

(%document! "define-language-server!"
            "languages"
            "name command modes roots [files options]"
            "Declare a language server, in place of any of its name. The command is a list of the program and its arguments; an empty list takes the server away. Modes is a list of lists, each a major mode's name and what the protocol calls its language. Roots lists the files that mark a project's root, the first found above a file winning. Files, if given and not empty, is a regular expression a file's whole path must match. Options are the server's initialization options, written in JSON, in which ${package-of:program} stands for the directory of the package that a program on the path is part of. A server runs with all of your permissions, and may run a project's own code."
            "(define-language-server! \"zls\" (list \"zls\") (list (list \"zig-mode\" \"zig\")) (list \"build.zig\"))")

(define (define-language-server! name command modes roots . rest)
  (%note-origin! "server" name)
  (%declare-language-server!
   name
   command
   modes
   roots
   (if (null? rest) "" (car rest))
   (if (or (null? rest) (null? (cdr rest))) "" (cadr rest))))

(%document! "define-language-server-group!"
            "languages"
            "name servers"
            "Declare language servers, by name, as alternatives for one language, in the order they are tried, in place of any group of the name. Declare the servers first. Only the first whose program is on the path runs; the setting NAME-language-server names one outright, and NAME-language-servers-together, if true, runs every one found. Define both settings with define-setting for a group of your own. The command list-language-servers says which ran and why."
            "(define-language-server-group! \"python\" (list \"pyrefly\" \"ty\"))")

(define (define-language-server-group! name servers)
  (%declare-language-server-group! name servers))

(%document! "forward-server-requests!"
            "languages"
            "name notification partner command reply"
            "Have another server answer what a declared one cannot. When the server named sends the notification, holding a list of one list of a number, a command and its argument, run the partner's command with the last two, and send the server the reply with the number and the body of what came of it, or with nothing if the partner cannot say. Declaring the server again ends this."
            "(forward-server-requests! \"vue\" \"tsserver/request\" \"typescript-vue\" \"typescript.tsserverRequest\" \"tsserver/response\")")

(define (forward-server-requests! name notification partner command reply)
  (%forward-server-requests! name notification partner command reply))

(%document! "set-language-server-settings!"
            "languages"
            "name settings"
            "Set what a declared language server is told is set, written in JSON as the server's own documentation names the settings, in place of anything set before; an empty string sets nothing. The server is given it as it starts and whenever it asks, and one that is running is started again. Declare the server first: declaring it again drops its settings."
            "(set-language-server-settings! \"gopls\" \"{\\\"gopls\\\": {\\\"staticcheck\\\": true}}\")")

(define (set-language-server-settings! name settings)
  (%set-language-server-settings! name settings))

(%document! "override-language-server-settings!"
            "languages"
            "name settings"
            "Set some of a language server's settings over what is set for it, as JSON: objects are gone into, and everything else replaces. They stay if the server is declared or its settings set again; an empty string takes them away. The server is started again."
            "(override-language-server-settings! \"gopls\" \"{\\\"gopls\\\": {\\\"gofumpt\\\": true}}\")")

(define (override-language-server-settings! name settings)
  (%override-language-server-settings! name settings))

(%document! "set-language-server-trace!"
            "languages"
            "name level"
            "Ask a declared language server to report its working, which goes into the log of what servers say: the level is messages, or verbose for more with each; an empty string asks for nothing. The server is started again. It stays if the server is declared again."
            "(set-language-server-trace! \"gopls\" \"messages\")")

(define (set-language-server-trace! name level)
  (%set-language-server-trace! name level))

(%document! "disable-language-server-features!"
            "languages"
            "name features"
            "Have a language server go without parts of the protocol, in place of any given before: a list of experimental, progress, configuration, workspace-folders, diagnostics, code-lens, completion, signature-help, hover, highlights, code-action, rename, format, commands, definition, declaration, type-definition, implementation, references, symbols, did-save, call-hierarchy, type-hierarchy, document-links, monikers, pull-diagnostics, will-save, semantic-tokens, folding-ranges, selection-ranges, on-type-formatting, linked-editing and inlay-hints. An empty list brings all back. The server is started again."
            "(disable-language-server-features! \"gopls\" (list \"code-lens\"))")

(define (disable-language-server-features! name features)
  (%disable-language-server-features! name features))

(define-language-server! "rust-analyzer" (list "rust-analyzer")
  (list (list "rust-mode" "rust"))
  (list "Cargo.lock" "Cargo.toml" "rust-project.json"))

(define-language-server! "typescript" (list "typescript-language-server" "--stdio")
  (list (list "typescript-mode" "typescript")
        (list "tsx-mode" "typescriptreact")
        (list "javascript-mode" "javascript"))
  (list "tsconfig.json" "jsconfig.json" "package.json" ".git"))

(define %python-modes (list (list "python-mode" "python")))
(define %python-roots (list "pyproject.toml" "pyrightconfig.json" "setup.py" "requirements.txt" ".git"))
(define-language-server! "ty" (list "ty" "server") %python-modes (append (list "ty.toml") %python-roots))
(define-language-server! "pyrefly" (list "pyrefly" "lsp") %python-modes
  (append (list "pyrefly.toml") %python-roots))
(define-language-server! "basedpyright" (list "basedpyright-langserver" "--stdio") %python-modes
  %python-roots)
(define-language-server! "pyright" (list "pyright-langserver" "--stdio") %python-modes %python-roots)

;; Of these, the first whose program is on the path runs.
(define-language-server-group! "python" (list "ty" "pyrefly" "basedpyright" "pyright"))
(define-setting 'python-language-server "")
(define-setting 'python-language-servers-together #f)
(document-setting! 'python-language-server
                   "The Python language server to run: ty, pyrefly, basedpyright or pyright. Empty runs the first of them that is on the path, in the order they were declared with define-language-server-group!.")
(document-setting! 'python-language-servers-together
                   "Whether every Python language server that is on the path runs, not only the first. They then each report what they find.")

(define-language-server! "gopls" (list "gopls")
  (list (list "go-mode" "go") (list "go-mod-mode" "go.mod") (list "go-work-mode" "go.work"))
  (list "go.work" "go.mod" ".git"))

(define-language-server! "clangd" (list "clangd")
  (list (list "c-mode" "c") (list "c++-mode" "cpp"))
  (list "compile_commands.json" "compile_flags.txt" ".clangd" ".git"))

(define-language-server! "dart" (list "dart" "language-server")
  (list (list "dart-mode" "dart"))
  (list "pubspec.yaml" ".git"))

(define-language-server! "bash" (list "bash-language-server" "start")
  (list (list "sh-mode" "shellscript"))
  (list ".git"))

;; The servers of the web's formats lay a file out only if asked to as they start.
(define-language-server! "html" (list "vscode-html-language-server" "--stdio")
  (list (list "html-mode" "html"))
  (list "package.json" ".git")
  ""
  "{\"provideFormatter\": true}")

(define-language-server! "css" (list "vscode-css-language-server" "--stdio")
  (list (list "css-mode" "css"))
  (list "package.json" ".git")
  ""
  "{\"provideFormatter\": true}")

;; Asked for its settings and given none, each of these finds nothing wrong, as an
;; editor that has them gives them with their defaults.
(set-language-server-settings! "html"
  "{\"html\": {\"validate\": {\"scripts\": true, \"styles\": true}}, \"css\": {\"validate\": true}, \"javascript\": {\"validate\": true}}")
(set-language-server-settings! "css"
  "{\"css\": {\"validate\": true}, \"scss\": {\"validate\": true}, \"less\": {\"validate\": true}}")

(define-language-server! "json" (list "vscode-json-language-server" "--stdio")
  (list (list "json-mode" "json") (list "jsonc-mode" "jsonc"))
  (list "package.json" ".git")
  ""
  "{\"provideFormatter\": true}")

(define-language-server! "yaml" (list "yaml-language-server" "--stdio")
  (list (list "yaml-mode" "yaml"))
  (list ".git"))

(define-language-server! "taplo" (list "taplo" "lsp" "stdio")
  (list (list "toml-mode" "toml"))
  (list "taplo.toml" ".taplo.toml" ".git"))

;; Vue's server reads the templates and styles, and has a TypeScript server of its
;; own do the rest, through a plugin that comes with Vue's server.
(define-language-server! "vue" (list "vue-language-server" "--stdio")
  (list (list "vue-mode" "vue"))
  (list "tsconfig.json" "jsconfig.json" "package.json" ".git"))

(define-language-server! "typescript-vue" (list "typescript-language-server" "--stdio")
  (list (list "vue-mode" "vue"))
  (list "tsconfig.json" "jsconfig.json" "package.json" ".git")
  ""
  "{\"plugins\": [{\"name\": \"@vue/typescript-plugin\", \"location\": \"${package-of:vue-language-server}\", \"languages\": [\"vue\"]}]}")

(forward-server-requests! "vue" "tsserver/request" "typescript-vue"
                          "typescript.tsserverRequest" "tsserver/response")

;; Goes to the first of these that begins past the cursor, the way that is wanted, or
;; else round to the first, and says what it is.
(define (%to-diagnostic cx found later?)
  (cond
    [(null? found) (message! cx "No diagnostics in this buffer")]
    [else
     (define head (%syntax-head cx))
     (define past (filter (lambda (one) (later? (car one) head)) found))
     (define one (car (if (null? past) found past)))
     (unless (mark-active? cx)
       (push-mark! cx (list head)))
     (%syntax-move cx (car one))
     (message! cx (%diagnostic-line one))]))

;; A diagnostic on one line: how bad it is, and what it says first.
(define (%diagnostic-line one)
  (define said (list-ref one 3))
  (define lines (split-many said "\n"))
  (string-append (list-ref one 2) ": " (car lines)))

(define-command "next-diagnostic" "languages"
  "Go to the next thing a language server says is wrong in this buffer, going round at the end, and show it."
  "M-g n"
  (lambda (cx) (%to-diagnostic cx (diagnostics cx) >)))
(bind-key "M-g n" "next-diagnostic")

(define-command "previous-diagnostic" "languages"
  "Go to what a language server says is wrong before the cursor, going round at the start, and show it."
  "M-g p"
  (lambda (cx) (%to-diagnostic cx (reverse (diagnostics cx)) <)))
(bind-key "M-g p" "previous-diagnostic")

(define-command "toggle-inline-diagnostics" "languages"
  "Change how what language servers say is written in this buffer's text: at the end of lines, then on rows of their own under the lines pointing at their columns, then not at all. Margin symbols and underlines stay."
  "M-x t o g g l e - i n l i n e - d i a g n o s t i c s RET"
  (lambda (cx)
    (define where (list 'buffer (buffer-name cx)))
    (define shown (buffer-setting cx 'inline-diagnostics))
    (define style (buffer-setting cx 'inline-diagnostics-style))
    (cond
      ((and shown (not (equal? style 'under)))
       (set-setting-for! where 'inline-diagnostics-style 'under)
       (message! cx "Inline diagnostics under the lines"))
      (shown
       (set-setting-for! where 'inline-diagnostics #f)
       (message! cx "Inline diagnostics off"))
      (else
       (set-setting-for! where 'inline-diagnostics-style 'end)
       (set-setting-for! where 'inline-diagnostics #t)
       (message! cx "Inline diagnostics on")))))

(define (%run-lens cx lens)
  (message! cx (string-append "Asked for: " (list-ref lens 1)))
  (run-code-lens! cx (list-ref lens 2)))

(define (%choose-lens cx data)
  (define answer (prompt-answer cx))
  (define line
    (if (null? data) (line-at cx (%syntax-head cx)) (string->number (car data))))
  (define here (filter (lambda (lens) (= (car lens) line)) (code-lenses cx)))
  (cond
    [answer
     (define chosen
       (filter (lambda (lens) (equal? (list-ref lens 1) answer)) here))
     (if (null? chosen)
         (message! cx "That is not offered here now")
         (%run-lens cx (car chosen)))]
    [(null? here) (message! cx "No code lens on this line")]
    [(null? (cdr here)) (%run-lens cx (car here))]
    [else
     (prompt-with-data! cx "Run: " "run-code-lens"
                        (map (lambda (lens) (list-ref lens 1)) here)
                        (list (number->string line)))
     (set-history-order! cx #f)]))

;; What a click on a line does in the buffers that have their own, by buffer name.
(define %line-clicks (hash))

;; The line of a click that was on a heading of a diff and nothing offered, or #f.
(define (%clicked-heading cx data)
  (define line
    (and (pair? data) (null? (cdr data)) (string->number (car data))))
  (and line
       (not (prompt-answer cx))
       (null? (filter (lambda (lens) (= (car lens) line)) (code-lenses cx)))
       (starts-with? (buffer-substring cx (line-start cx line) (line-end cx line)) "▾ ")
       line))

;; Runs a program a lens names. Given by compile.scm, which is loaded after this.
(define %lens-program #f)
;; Builds and debugs a program a lens names. Given by debug.scm.
(define %lens-debug #f)

(define-command "run-code-lens" "languages"
  "Run what the language server offers on the cursor's line, such as listing where something is used, choosing if there are several."
  "C-c c l"
  (lambda (cx)
    ;; A click and a choice say which line; what a lens names comes as places.
    (define data (command-data cx))
    (cond
      [(and (pair? data) (equal? (car data) "places"))
       (%choose-place cx "run-code-lens" data "No places found")]
      ;; A lens that runs a program: the directory, the line shown, and its words.
      [(and (pair? data) (equal? (car data) "run"))
       (%lens-program cx (cdr (cddr data)) (caddr data) (cadr data))]
      ;; A lens that debugs a program: the directory, the build's line shown, the
      ;; launch of what it makes, and the words of the build.
      [(and (pair? data) (equal? (car data) "debug"))
       (%lens-debug cx (cadr data) (caddr data) (cadddr data) (list-tail data 4))]
      ;; A click on a diff's heading comes as one on what is offered beside a line.
      [(%clicked-heading cx data) => (lambda (line) (%toggle-diff-section cx line))]
      [(hash-try-get %line-clicks (buffer-name cx)) => (lambda (click) (click cx data))]
      [else (%choose-lens cx data)])))
(bind-key "C-c c l" "run-code-lens")

(define-command "answer-language-server" "languages"
  "Choose among what a language server offers with a question it asks. One asked while carrying out something of yours comes to you by itself; run this for one asked at another time, or one you left."
  "M-x a n s w e r - l a n g u a g e - s e r v e r RET"
  (lambda (cx)
    ;; The number of the question, what is asked, and what is offered.
    (define data (command-data cx))
    (define answer (prompt-answer cx))
    (cond
      [(null? data) (ask-language-server-question! cx)]
      [answer
       (unless (member answer (cddr data))
         (message! cx "That was not offered, so none was chosen"))
       (answer-language-server! cx (string->number (car data)) answer)]
      [else
       (prompt-with-data! cx (string-append (cadr data) " ") "answer-language-server"
                          (cddr data) data)
       (set-history-order! cx #f)])))

(define-command "toggle-code-lenses" "languages"
  "Show what language servers offer beside this buffer's lines, or stop."
  "M-x t o g g l e - c o d e - l e n s e s RET"
  (lambda (cx)
    (define shown (buffer-setting cx 'code-lenses))
    (set-setting-for! (list 'buffer (buffer-name cx)) 'code-lenses (not shown))
    (message! cx (if shown "Code lenses off" "Code lenses on"))))

(define-command "toggle-inlay-hints" "languages"
  "Write what the language server would say of this buffer's code at the ends of its lines, such as the types of names, or stop."
  "M-x t o g g l e - i n l a y - h i n t s RET"
  (lambda (cx)
    (define shown (buffer-setting cx 'inlay-hints))
    (set-setting-for! (list 'buffer (buffer-name cx)) 'inlay-hints (not shown))
    (message! cx (if shown "Inlay hints off" "Inlay hints on"))))

(define-command "signature-help" "languages"
  "Show the signature of the function being called at the cursor. Again, where the name has several, show the next."
  "C-c c s"
  (lambda (cx) (show-signature! cx)))
(bind-key "C-c c s" "signature-help")

(define-command "rename-symbol" "languages"
  "Give what is at the cursor another name everywhere the language server finds it. The files changed are left unsaved; undo is for each by itself."
  "C-c c r"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [answer
       (if (equal? answer "")
           (message! cx "A name cannot be empty")
           (rename-symbol! cx answer))]
      [(null? data) (ask-language-server! cx "prepare-rename" "rename-symbol")]
      [else (prompt-text! cx "Rename to: " "rename-symbol" (cadr data))])))
(bind-key "C-c c r" "rename-symbol")

;; What a server offers, in the strings an answer is given as: each a list of its
;; title, number, kind and note.
(define (%offers strings)
  (if (null? strings)
      (list)
      (cons (list (cadr strings) (string->number (car strings))
                  (list-ref strings 2) (list-ref strings 3))
            (%offers (list-tail strings 4)))))

;; An offer as the menu lists it: under a heading for its kind, which a word narrows
;; the list to, and marked with it.
(define (%offer-candidate offer)
  (define kind (list-ref offer 2))
  (define heading
    (cond [(equal? kind "fix") "Quick fixes"]
          [(equal? kind "refactor") "Refactorings"]
          [(equal? kind "source") "Source actions"]
          [else "Other actions"]))
  (list (car offer) (list-ref offer 3) kind "" "" "" heading kind))

(define-command "code-actions" "languages"
  "Choose from what the language server offers to do at the cursor, such as fixing what is wrong there. Files it changes are left unsaved."
  "C-c c a"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(null? data) (ask-language-server! cx "code-actions" "code-actions")]
      [else
       (define offers (%offers (cdr data)))
       (cond
         [answer
          (define chosen (filter (lambda (one) (equal? (car one) answer)) offers))
          (if (null? chosen)
              (message! cx "That is not offered here now")
              (run-code-action! cx (cadr (car chosen))))]
         [(null? offers) (message! cx "Nothing is offered here")]
         [else
          (prompt-with-data! cx "Code action: " "code-actions"
                             (map %offer-candidate offers) data)
          (set-history-order! cx #f)])])))
(bind-key "C-c c a" "code-actions")

;; The places in the strings an answer is given as: each a list of its path, line,
;; column and what the line reads.
(define (%places strings)
  (if (null? strings)
      (list)
      (cons (list (list-ref strings 0)
                  (string->number (list-ref strings 1))
                  (string->number (list-ref strings 2))
                  (list-ref strings 3))
            (%places (list-tail strings 4)))))

;; What a place is offered as: where it is, from this buffer's directory if it is
;; under that, and what it reads.
(define (%place-label cx place)
  (define path (car place))
  (define from (buffer-directory cx))
  (string-append
    (if (starts-with? path from)
        (substring path (string-length from) (string-length path))
        path)
    ":" (number->string (list-ref place 1))
    ":" (number->string (+ 1 (list-ref place 2)))
    "  " (list-ref place 3)))

;; Where a place is, from the project's root if it is under that, with its line and
;; column.
(define (%place-where cx place)
  (define path (car place))
  (define from (let ([root (project-directory cx)])
                 (if (ends-with? root "/") root (string-append root "/"))))
  (string-append
    (if (starts-with? path from)
        (substring path (string-length from) (string-length path))
        path)
    ":" (number->string (list-ref place 1))
    ":" (number->string (+ 1 (list-ref place 2)))))

;; As many columns as the lines of code are set to begin at, at the most.
(define %place-column 60)

;; What each place is offered as: where it is, and what it reads there, the lines
;; begun at one column where the places are short enough.
(define (%place-labels cx places)
  (define wheres (map (lambda (place) (%place-where cx place)) places))
  (define width
    (let widest ([left wheres] [so-far 0])
      (cond [(null? left) so-far]
            [(> (string-length (car left)) %place-column) (widest (cdr left) so-far)]
            [else (widest (cdr left) (max so-far (string-length (car left))))])))
  (map (lambda (where place)
         (string-append
           where
           (make-string (max 0 (- width (string-length where))) #\space)
           "  "
           (trim-start (list-ref place 3))))
       wheres
       places))

;; The name of the file being gone to and the project it is gone to from, until it is
;; opened, which tells whether it is a library's.
;; shortcut: one for every session; the latest jump has it.
(define %jumping-to #f)

(define (%go-to-found cx place)
  ;; One open already is not opened, and is not to be waited for.
  (define open
    (filter (lambda (name) (equal? (buffer-file cx (buffer-id cx name)) (car place)))
            (buffer-names cx)))
  (set! %jumping-to
        (and (setting 'read-only-libraries)
             (null? open)
             (list (project-name (car place)) (current-project cx))))
  (%go-to-place cx place))

;; What a package manager or a toolchain keeps, or what is outside the project it was
;; reached from. A file already open is left as it is.
(add-hook! "file-opened-hook" "libraries"
  (lambda (cx)
    (define file (buffer-file cx (buffer-id cx (buffer-name cx))))
    ;; The first file opened after a jump is the one it was for, or none is.
    (define wanted %jumping-to)
    (set! %jumping-to #f)
    (when (and wanted file (equal? (project-name file) (car wanted)))
      (define root (cadr wanted))
      (when (or (pair? (filter (lambda (part) (string-contains? file part))
                               (list "/node_modules/" "/.cargo/registry/" "/.cargo/git/"
                                     "/.rustup/toolchains/" "/go/pkg/mod/" "/site-packages/"
                                     "/dist-packages/" "/.pub-cache/" "/usr/include/"
                                     "/usr/lib/" "/Library/Developer/" "/nix/store/")))
                (and root (not (starts-with? file (string-append root "/")))))
        (set-buffer-read-only! cx #t)
        (message! cx "A library's file, opened read-only: C-x C-q lets you change it")))))

;; Goes to the only place an answer's data names, or has one of several chosen for
;; the command, which is run again with the choice.
(define (%choose-place cx command data none)
  (define answer (prompt-answer cx))
  (define places (%places (cdr data)))
  (cond
    [answer
     (define chosen
       (let find ([labels (%place-labels cx places)] [left places])
         (cond [(null? left) #f]
               [(equal? (car labels) answer) (car left)]
               [else (find (cdr labels) (cdr left))])))
     (if chosen
         (%go-to-found cx chosen)
         (message! cx "That is not one of the places"))]
    [(null? places) (message! cx none)]
    [(null? (cdr places)) (%go-to-found cx (car places))]
    [else
     (prompt-with-data! cx "Go to: " command
                        (map (lambda (label) (list label "" "location")) (%place-labels cx places))
                        data)
     (set-history-order! cx #f)]))

;; A command that asks a server for places, then chooses among them.
(define (%going question command none)
  (lambda (cx)
    (define data (command-data cx))
    (if (null? data)
        (ask-language-server! cx question command)
        (%choose-place cx command data none))))

(define-command "go-to-definition" "languages"
  "Go to where what is at the cursor is defined, as the language server says, choosing if there are several. go-back returns."
  "M-."
  (%going "definition" "go-to-definition" "No definition found"))
(bind-key "M-." "go-to-definition")

;; The places of the references last found, which the search package lists to be edited.
(define %references-found (list))

(define-command "find-references" "languages"
  "List the places the language server finds what is at the cursor used, in a buffer like project search's results, to go to one or to edit and change in every file at once (C-c C-c asks first). Without that package, choose one from a menu. go-back returns."
  "M-?"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(null? data) (ask-language-server! cx "references" "find-references")]
      [(and (not (prompt-answer cx))
            (> (length data) 5)
            (command-category cx "project-references-list"))
       (set! %references-found (%places (cdr data)))
       (run-command! cx "project-references-list")]
      [else (%choose-place cx "find-references" data "No references found")])))
(bind-key "M-?" "find-references")

(define-command "go-to-declaration" "languages"
  "Go to where what is at the cursor is declared, as the language server says."
  "M-x g o - t o - d e c l a r a t i o n RET"
  (%going "declaration" "go-to-declaration" "No declaration found"))

(define-command "go-to-type-definition" "languages"
  "Go to where the type of what is at the cursor is defined, as the language server says."
  "M-x g o - t o - t y p e - d e f i n i t i o n RET"
  (%going "type-definition" "go-to-type-definition" "No type definition found"))

(define-command "go-to-implementation" "languages"
  "Go to what implements what is at the cursor, as the language server says."
  "M-x g o - t o - i m p l e m e n t a t i o n RET"
  (%going "implementation" "go-to-implementation" "No implementation found"))

(define-command "find-callers" "languages"
  "List where what is at the cursor is called from, as the language server says, and go to the one chosen. go-back returns."
  "M-x f i n d - c a l l e r s RET"
  (%going "incoming-calls" "find-callers" "No callers found"))

(define-command "find-callees" "languages"
  "List what the function at the cursor calls, as the language server says, and go to the one chosen. go-back returns."
  "M-x f i n d - c a l l e e s RET"
  (%going "outgoing-calls" "find-callees" "No calls found"))

(define-command "find-supertypes" "languages"
  "List the types that the type at the cursor is a kind of, as the language server says, and go to the one chosen."
  "M-x f i n d - s u p e r t y p e s RET"
  (%going "supertypes" "find-supertypes" "No supertypes found"))

(define-command "find-subtypes" "languages"
  "List the types that are a kind of the type at the cursor, as the language server says, and go to the one chosen."
  "M-x f i n d - s u b t y p e s RET"
  (%going "subtypes" "find-subtypes" "No subtypes found"))

(define-command "follow-document-link" "languages"
  "Go to the file that the link at the cursor leads to, as the language server says. A link that leads elsewhere is only shown."
  "M-x f o l l o w - d o c u m e n t - l i n k RET"
  (%going "document-link" "follow-document-link" "No link at the cursor"))

(define-command "show-moniker" "languages"
  "Show the name that what is at the cursor goes by between projects, as the language server says."
  "M-x s h o w - m o n i k e r RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond [(null? data) (ask-language-server! cx "moniker" "show-moniker")]
          [(equal? (cadr data) "") (message! cx "No moniker found")]
          [else (message! cx (cadr data))])))

(define (%pairs-selected found)
  (if (null? found)
      (list)
      (cons (list (string->number (car found)) (string->number (cadr found)))
            (%pairs-selected (cdr (cdr found))))))

(define (%holding all at index)
  (cond [(null? all) 0]
        [(and (<= (car (car all)) at) (<= at (cadr (car all)))) index]
        [else (%holding (cdr all) at (+ index 1))]))

(define-command "select-linked-names" "languages"
  "Select the name at the cursor together with those the language server says are edited with it, such as the two tags of an element, so that typing changes them all."
  "M-x s e l e c t - l i n k e d - n a m e s RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(null? data)
       (ask-language-server! cx "linked-ranges" "select-linked-names")]
      [(null? (cdr data)) (message! cx "Nothing here is edited together")]
      [else
       (define found (%pairs-selected (cdr data)))
       (define head
         (cadr (list-ref (selections cx) (primary-selection cx))))
       (select! cx found (%holding found head 0))])))

(define-command "go-back" "languages"
  "Return to where you were before the last go-to-definition, find-references or other going to a place a language server named."
  "M-,"
  (lambda (cx)
    (if (null? %places-left)
        (message! cx "Nowhere to go back to")
        (let ([place (car %places-left)])
          (set! %places-left (cdr %places-left))
          (%show-place cx place)))))
(bind-key "M-," "go-back")

(display-rule! "language-server-log" (list "name" "*language-server-log*")
               (list "popup-bottom") #f #t)

(define-command "view-language-server-log" "languages"
  "Show what language servers have logged, the latest at the end."
  "M-x v i e w - l a n g u a g e - s e r v e r - l o g RET"
  (lambda (cx)
    (if (buffer-id cx "*language-server-log*")
        (display-buffer cx "*language-server-log*")
        (message! cx "No language server has logged anything"))))

(define-command "list-language-servers" "languages"
  "List the language servers declared as alternatives for a language, which of them run, and why."
  "M-x l i s t - l a n g u a g e - s e r v e r s RET"
  (lambda (cx)
    (define lines (language-server-choices cx))
    (set-buffer-text! cx "*language-servers*"
      (string-append
        "Language servers with alternatives\n\n"
        (if (null? lines)
            "No language has several servers declared.\n"
            (apply string-append (map (lambda (line) (string-append line "\n")) lines)))
        "\nThis buffer: "
        (if (null? (buffer-language-servers cx))
            "no server\n"
            (string-append (car (buffer-language-servers cx))
              (apply string-append (map (lambda (name) (string-append ", " name))
                                        (cdr (buffer-language-servers cx))))
              "\n"))))
    (display-buffer cx "*language-servers*")))

(define-command "lsp-restart" "languages"
  "Stop the language servers of this buffer and start them again, as after one has been left stopped."
  "M-x l s p - r e s t a r t RET"
  (lambda (cx) (restart-language-servers! cx)))

;; What is asked of a language server is under C-c c, besides the keys Emacs has
;; for definitions, references and what is wrong.
(bind-key "C-c c k" "describe-at-cursor")
(bind-key "C-c c A" "answer-language-server")
(bind-key "C-c c L" "toggle-code-lenses")
(bind-key "C-c c h" "toggle-inlay-hints")
(bind-key "C-c c e" "toggle-inline-diagnostics")
(bind-key "C-c c d" "go-to-declaration")
(bind-key "C-c c t" "go-to-type-definition")
(bind-key "C-c c i" "go-to-implementation")
(bind-key "C-c c c" "find-callers")
(bind-key "C-c c C" "find-callees")
(bind-key "C-c c p" "find-supertypes")
(bind-key "C-c c P" "find-subtypes")
(bind-key "C-c c o" "follow-document-link")
(bind-key "C-c c m" "show-moniker")
(bind-key "C-c c n" "select-linked-names")
(bind-key "C-c c g" "view-language-server-log")
(bind-key "C-c c R" "lsp-restart")

;; What the next file declares comes from Helix (see %origin in prelude.scm).
(set! %origin "helix")
