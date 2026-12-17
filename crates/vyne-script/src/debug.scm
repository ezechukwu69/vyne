;; Debugging through the Debug Adapter Protocol. Talking to adapters, matching their
;; answers to requests, starting them up and breakpoints that follow edits are Rust's:
;; see docs/m16-debugging-plan.md. This is what the user sees: adapters, per-project
;; configurations, commands, the panel and the hooks.

;;; JSON, which adapters speak.

;; A value of a JSON object, going down through names, or #f where there is none.
(define (%dap-get object . names)
  (let loop ([value object] [names names])
    (cond [(null? names) (if (void? value) #f value)]
          [(not (hash? value)) #f]
          [else (loop (hash-try-get value (string->symbol (car names))) (cdr names))])))

;; A JSON array as a list.
(define (%dap-list value)
  (cond [(vector? value) (vector->list value)]
        [(list? value) value]
        [else (list)]))

;; Text parsed as JSON, or #f.
(define (%dap-parse text)
  (with-handler (lambda (_) #f) (string->jsexpr text)))

(define (%json-string text)
  (define (escape character)
    (cond [(equal? character #\") "\\\""]
          [(equal? character #\\) "\\\\"]
          [(equal? character #\newline) "\\n"]
          [(equal? character #\tab) "\\t"]
          [(equal? character #\return) "\\r"]
          [else (string character)]))
  (string-append "\"" (apply string-append (map escape (string->list text))) "\""))

;; A number as text, whole ones without the .0 that JSON's numbers come with.
(define (%number-text value)
  (define text (number->string value))
  (if (and (ends-with? text ".0") (integer? value))
      (substring text 0 (- (string-length text) 2))
      text))

;; A value as JSON text: tables are objects, lists arrays, and #t, #f, numbers and
;; text are themselves.
(define (%json value)
  (cond [(string? value) (%json-string value)]
        [(symbol? value) (%json-string (symbol->string value))]
        [(equal? value #t) "true"]
        [(equal? value #f) "false"]
        [(void? value) "null"]
        [(number? value) (%number-text value)]
        [(vector? value) (%json (vector->list value))]
        [(list? value) (string-append "[" (string-join (map %json value) ",") "]")]
        [(hash? value)
         (define (pair key)
           (string-append (%json-string (if (symbol? key) (symbol->string key) key))
                          ":" (%json (hash-ref value key))))
         (string-append "{" (string-join (map pair (hash-keys->list value)) ",") "}")]
        [else "null"]))

;; Text with each of the names given replaced by its value.
(define (%replace-all text from to)
  (define size (string-length from))
  (let loop ([at 0] [kept ""] [start 0])
    (cond [(> (+ at size) (string-length text))
           (string-append kept (substring text start (string-length text)))]
          [(equal? (substring text at (+ at size)) from)
           (loop (+ at size) (string-append kept (substring text start at) to) (+ at size))]
          [else (loop (+ at 1) kept start)])))

;; The fourth of a list.
(define (%fourth items) (list-ref items 3))

;;; Adapters.

;; By name: the command, or (list "tcp" host port); the major modes; a pattern of file
;; names, or ""; and the arguments of the configuration made when a project has none.
(define %debug-adapters (hash))

(%document! "define-debug-adapter!"
            "debugging"
            "name command modes . options"
            "Declare a debug adapter, in place of any of this name: the command that runs it, talking on its standard input and output, or (list \"tcp\" host port) to connect to one already listening; the major modes it debugs; and, if wanted, a regular expression a file's path must match (\"\" for any) and the arguments, in JSON, of the configuration used where a project has none, in which ${workspaceFolder}, ${workspaceFolderBasename}, ${file}, ${fileBasename} and ${fileDirname} are filled in. Only your own Scheme declares adapters: a project's files never name a program to run."
            "(define-debug-adapter! \"lldb\" (list \"lldb-dap\") (list \"rust-mode\" \"c-mode\") \"\" \"{\\\"program\\\": \\\"${workspaceFolder}/target/debug/${workspaceFolderBasename}\\\"}\")")

(define (define-debug-adapter! name command modes . options)
  (define pattern (if (pair? options) (car options) ""))
  (define defaults (if (and (pair? options) (pair? (cdr options))) (cadr options) "{}"))
  (%note-origin! "debugger" name)
  (set! %debug-adapters (hash-insert %debug-adapters name (list command modes pattern defaults))))

(%document! "debug-adapters"
            "debugging"
            ""
            "Return the names of the debug adapters declared."
            "(debug-adapters)")

(define (debug-adapters) (hash-keys->list %debug-adapters))

;; Those Vyne knows of. None is run until a configuration names it and you start it.
(define-debug-adapter! "lldb" (list "lldb-dap") (list "rust-mode" "c-mode" "c++-mode") ""
  "{\"name\": \"Launch\", \"type\": \"lldb\", \"request\": \"launch\", \"program\": \"${workspaceFolder}/target/debug/${workspaceFolderBasename}\", \"cwd\": \"${workspaceFolder}\"}")
(define-debug-adapter! "python" (list "python3" "-m" "debugpy.adapter") (list "python-mode") ""
  "{\"name\": \"This file\", \"type\": \"python\", \"request\": \"launch\", \"program\": \"${file}\", \"cwd\": \"${workspaceFolder}\"}")
(define-debug-adapter! "dart" (list "dart" "debug_adapter") (list "dart-mode") ""
  "{\"name\": \"This file\", \"type\": \"dart\", \"request\": \"launch\", \"program\": \"${file}\", \"cwd\": \"${workspaceFolder}\"}")
(define-debug-adapter! "flutter" (list "flutter" "debug-adapter") (list "dart-mode") ""
  "{\"name\": \"Flutter app\", \"type\": \"flutter\", \"request\": \"launch\", \"program\": \"lib/main.dart\", \"cwd\": \"${workspaceFolder}\"}")

;;; Configurations.

;; Those declared in Scheme: lists of the project's root ("" for every project), the
;; name, the adapter, launch or attach, and the arguments in JSON.
(define %debug-configurations (list))

(%document! "define-debug-configuration!"
            "debugging"
            "project name adapter request arguments"
            "Offer a launch or attach configuration to debug-start in the project of this root, or in every project with \"\": its name, the adapter, \"launch\" or \"attach\", and the arguments the adapter is given, in JSON, with ${workspaceFolder} and the like filled in as for define-debug-adapter!. A project's .vyne-launch.json and .vscode/launch.json are offered as well."
            "(define-debug-configuration! \"\" \"Attach to 4711\" \"dart\" \"attach\" \"{\\\"vmServiceUri\\\": \\\"ws://127.0.0.1:4711/ws\\\"}\")")

(define (define-debug-configuration! project name adapter request arguments)
  (define (other one) (not (and (equal? (car one) project) (equal? (cadr one) name))))
  (set! %debug-configurations
        (append (filter other %debug-configurations)
                (list (list project name adapter request arguments)))))

;; Fills in the names of places in a configuration's text.
(define (%debug-expand text root file)
  (define directory (if file (%parent-directory file) root))
  (define pairs
    (list (list "${workspaceFolderBasename}" (project-name root))
          (list "${workspaceFolder}" root)
          (list "${fileBasename}" (if file (%base-name file) ""))
          (list "${fileDirname}" directory)
          (list "${file}" (or file ""))))
  (let loop ([text text] [pairs pairs])
    (if (null? pairs)
        text
        (loop (%replace-all text (car (car pairs)) (cadr (car pairs))) (cdr pairs)))))

(define (%parent-directory path)
  (let loop ([at (- (string-length path) 1)])
    (cond [(<= at 0) "/"]
          [(equal? (string-ref path at) #\/) (substring path 0 at)]
          [else (loop (- at 1))])))

(define (%base-name path)
  (define parent (%parent-directory path))
  (substring path (min (string-length path) (+ (string-length parent) 1)) (string-length path)))

;; The configurations of a project's file, in VS Code's launch.json shape.
(define (%debug-file-configurations root path)
  (define text (%loose-json (string-append root "/" path)))
  (define parsed (and text (%dap-parse text)))
  (define all (%dap-list (%dap-get parsed "configurations")))
  (define (made one)
    (define name (%dap-get one "name"))
    (define adapter (%dap-get one "type"))
    (and (string? name) (string? adapter)
         ;; The sixth marks it as the project's own, which is asked about before it runs.
         (list root name adapter (or (%dap-get one "request") "launch") (%json one) path)))
  (filter (lambda (one) one) (map made all)))

;; Every configuration of a project, for a file in it or #f: its own files first, then
;; those declared, then one for each adapter of the file's major mode.
(define (%debug-configurations-of cx root file)
  (define mode (major-mode cx))
  (define (for-mode name)
    (define adapter (hash-ref %debug-adapters name))
    (and (member mode (cadr adapter))
         (or (equal? (caddr adapter) "") (and file (pair? (regexp-lines (list (caddr adapter)) file))))
         (list root (string-append name ": default") name "launch" (%fourth adapter))))
  (append (%debug-file-configurations root ".vyne-launch.json")
          (%debug-file-configurations root ".vscode/launch.json")
          (filter (lambda (one) (or (equal? (car one) "") (equal? (car one) root)))
                  %debug-configurations)
          (filter (lambda (one) one) (map for-mode (debug-adapters)))))

;;; Sessions.

;; The configuration each project ran last, for debug-restart.
(define %debug-last (hash))

(%document! "debug-start!"
            "debugging"
            "cx name adapter request arguments"
            "Start a debug session of this name in the project the command is in, with the adapter declared by this name, sending it \"launch\" or \"attach\" with these arguments in JSON. Return the session's number. Its output goes to the buffer *debug name*, and it becomes the session the project has in focus."
            "(lambda (cx) (debug-start! cx \"app\" \"lldb\" \"launch\" \"{\\\"program\\\": \\\"/tmp/app\\\"}\"))")

(define (debug-start! cx name adapter request arguments)
  (%debug-start-in! cx name adapter request arguments (project-directory cx) (buffer-path cx)))

;; Starts a session in a project, for a file of it or #f.
(define (%debug-start-in! cx name adapter request arguments root file)
  (define found (hash-try-get %debug-adapters adapter))
  (define expanded (%debug-expand arguments root file))
  ;; Before it says anything, so that what it failed with is this project's too.
  (when found (%debug-remember! name root))
  (cond
    [(not found) (error (string-append "No debug adapter is called " adapter))]
    [(and (pair? (car found)) (equal? (car (car found)) "tcp"))
     (define reach (car found))
     (%debug-connect! cx name adapter (cadr reach) (caddr reach) root request expanded)]
    [else (%debug-launch! cx name adapter (car found) root request expanded)]))

;; Starts a configuration, a list as %debug-configurations-of makes them, asking first
;; if it is from the project's own file and the project is not trusted.
(define (%debug-run! cx configuration)
  (define from (and (> (length configuration) 5) (list-ref configuration 5)))
  (define root (car configuration))
  (if (and from (not (%project-tools-trusted? root)))
      (%ask-project-trust cx root "debug--trust" configuration
                          (string-append root "/" from "\n\n" (list-ref configuration 4)))
      (%debug-start-configuration! cx configuration)))

(define-command "debug--trust" "debugging"
  "Answer whether a project may run what it configures, then start the configuration."
  "M-x d e b u g - - t r u s t RET"
  (lambda (cx)
    (when (equal? (prompt-answer cx) "yes")
      (define configuration (command-data cx))
      (%trust-tools! (%project-state) (car configuration) #t)
      (%debug-start-configuration! cx configuration))))

;; A configuration with "vyneBuild" runs that command line in the project first, as a
;; compilation, and starts only if it succeeds.
(define (%debug-start-configuration! cx configuration)
  (define root (project-directory cx))
  (define file (buffer-path cx))
  (define build (%dap-get (%dap-parse (list-ref configuration 4)) "vyneBuild"))
  ;; Where it was asked from, as the compilation may end with another buffer current.
  (define (start cx)
    (%debug-start-in! cx (cadr configuration) (caddr configuration) (%fourth configuration)
                      (list-ref configuration 4) root file)
    (message! cx (string-append "Starting " (cadr configuration))))
  (set! %debug-last (hash-insert %debug-last root configuration))
  (if (and (string? build) (not (equal? (trim build) "")))
      (run-compilation-then! cx build root start)
      (start cx)))

;; Builds what a Debug lens of the language server names, as a compilation, and only if
;; that succeeds starts the program it made under lldb, with the launch the lens gave.
;; debug-restart starts the program again, without building it.
(define (%debug-lens cx directory shown launch program)
  (define file (buffer-path cx))
  (define name (or (%dap-get (%dap-parse launch) "name") "Debug"))
  (%compile-program-then!
   cx program shown directory
   (lambda (cx buffer)
     (define id (buffer-id cx buffer))
     (define started (%cargo-launch (buffer-substring-of cx id 0 (buffer-size-of cx id)) launch))
     (cond
       [(equal? started "") (message! cx "The build made no program to debug")]
       [else
        (set! %debug-last (hash-insert %debug-last directory
                                       (list directory name "lldb" "launch" started)))
        (%debug-start-in! cx name "lldb" "launch" started directory file)
        (message! cx (string-append "Starting " name))]))))

(set! %lens-debug %debug-lens)

;; The session a command acts on: the one in focus in its project, or #f.
(define (%debug-current cx)
  (debug-focused cx (%debug-root cx)))

;; The project of each panel, by its name.
(define %debug-surfaces (hash))

;; The project of each session's output and console, by buffer name, kept after the
;; session ends.
(define %debug-printed (hash))

(define (%debug-remember! name root)
  (define (kept all kind) (hash-insert all (string-append kind name "*") root))
  (set! %debug-printed (kept (kept %debug-printed "*debug ") "*debug console ")))

;; The project a command is about: that of the panel, the session's output or its
;; console it is run in, which have no directory of their own, else the buffer's.
(define (%debug-root cx)
  (define name (buffer-name cx))
  (or (hash-try-get %debug-surfaces name)
      (hash-try-get %debug-printed name)
      (project-directory cx)))

;; A session's list, as debug-sessions gives it, or #f.
(define (%debug-session cx id)
  (define found (filter (lambda (one) (equal? (car one) id)) (debug-sessions cx)))
  (and (pair? found) (car found)))

;; Calls a procedure with the session in focus, or says there is none.
(define (%with-debug cx proceed)
  (define id (%debug-current cx))
  (if id (proceed id) (message! cx "No debug session in this project")))

;; By session: the thread chosen with debug-switch-thread, which counts until the
;; session stops again.
(define %debug-chosen-thread (hash))

;; The thread chosen, else the one a session stopped in, or 1.
(define (%debug-thread cx id)
  (define one (%debug-session cx id))
  (or (hash-ref-or %debug-chosen-thread id #f) (and one (list-ref one 5)) 1))

;;; Panel and what it shows.

;; By session: the frames of its stack, each its id, name, path and line, and the
;; frame chosen.
(define %debug-frames (hash))
(define %debug-frame (hash))
;; By request number: the row of variables an answer is for, or the watch.
(define %debug-asked (hash))
;; By project: the expressions watched, and what each came to.
(define %debug-watches (hash))
(define %debug-watched (hash))

(define (%debug-surface root)
  (define name (string-append "*debug: " (project-name root) "*"))
  (set! %debug-surfaces (hash-insert %debug-surfaces name root))
  name)

;; The project of the panel a row's command came from, as command-data names it, or #f.
(define (%debug-panel-root cx)
  (define data (command-data cx))
  (and (pair? data) (hash-ref-or %debug-surfaces (car data) #f)))

;; Calls a procedure with the session in focus in the project of a panel's row and the
;; row's key, doing nothing when run other than from a panel.
(define (%with-panel-row cx proceed)
  (define root (%debug-panel-root cx))
  (define data (command-data cx))
  (define id (and root (debug-focused cx root)))
  (when (and root (>= (length data) 2))
    (proceed root id (cadr data))))

;; Beside the code, as the design draws it, not in place of it.
(display-rule! 'debug-panel (list 'pattern "^\\*debug: ") (list 'panel-right) 38 #t)
;; A session's console is under the code it debugs, as the design has it, and keeps the typing where it was.
(display-rule! 'debug-console (list 'pattern "^\\*debug console ") (list 'panel-bottom) (list 'lines 8) #f)

;; A section of the panel as the design draws it: a bold heading with a mark, a rule over it,
;; no box.
(define (%debug-section title . children)
  (apply framed (list 'border 'none)
         (separator)
         (text (string-append "▾ " title) 'face 'ui-heading)
         children))

;; The rows of each list are few, so that all five sections fit a window of thirty rows.
(define-component "debug"
  (lambda (state)
    ;; The section with the keyboard always shows which row it is on.
    (column (list 'gap 0 'cursor-on-focus #t)
      (text (hash-ref state 'title) 'face 'ui-heading)
      (%debug-section "Sessions"
        (ui-list "sessions" 'label "Debug sessions" 'rows 2 'on-activate "debug-focus-session"))
      (%debug-section "Call stack"
        (ui-list "stack" 'label "Call stack" 'rows 4 'on-activate "debug-go-to-frame"))
      (%debug-section "Variables"
        (ui-tree "variables" 'label "Variables" 'rows 6 'on-expand "debug-expand-variable"
                 'activate-opens #t))
      (%debug-section "Watches"
        (ui-table "watches" (list "Expression" "Value") 'label "Watches" 'rows 3)
        (if (hash-ref state 'watching) (spacer 0) (text "w adds a watch" 'face 'ui-muted)))
      (%debug-section "Breakpoints"
        (ui-list "breakpoints" 'label "Breakpoints" 'rows 3 'on-activate "debug-go-to-breakpoint")
        (if (hash-ref state 'breaking) (spacer 0) (text "C-c d b sets one in the code" 'face 'ui-muted)))))
  #f
  (hash 'title "Debugging" 'watching #f 'breaking #f))

;; Whether the panel of a project is open.
(define (%debug-shown? cx root)
  (and (buffer-id cx (%debug-surface root)) #t))

;; Draws the sessions and breakpoints of a project in its panel, if it is open.
(define (%debug-refresh! cx root)
  (when (%debug-shown? cx root) (%debug-draw! cx root)))

;; As %debug-refresh!, for a panel that is open or that this command opens.
(define (%debug-draw! cx root)
    (define surface (%debug-surface root))
    (define focused (debug-focused cx root))
    (define (session-row one)
      (list (number->string (car one)) ""
            (string-append (if (equal? (car one) focused) "▶ " "  ")
                           (cadr one) "  " (caddr one) " · " (list-ref one 4))))
    (define mine (filter (lambda (one) (equal? (%fourth one) root)) (debug-sessions cx)))
    (ui-model-set! cx surface "sessions" (map session-row mine))
    (define (breakpoint-row one)
      (define where (string-append (car one) ":" (number->string (cadr one))))
      (define condition (list-ref one 2))
      (define log (list-ref one 4))
      (list where ""
            (string-append (%base-name (car one)) ":" (number->string (cadr one))
                           (if (equal? condition "") "" (string-append "  if " condition))
                           (if (equal? log "") "" (string-append "  log " log)))))
    (define here (filter (lambda (one) (starts-with? (car one) root)) (debug-breakpoints cx)))
    (ui-model-set! cx surface "breakpoints" (map breakpoint-row here))
    (define watched (hash-ref-or %debug-watched root (list)))
    (ui-model-set! cx surface "watches"
                   (map (lambda (one) (ui-table-row (car one) (car one) (cadr one))) watched))
    (ui-set-state! cx surface
                   (hash 'title (string-append "Debugging " (project-name root))
                         'watching (pair? watched) 'breaking (pair? here))))

(define (%debug-frame-row frame)
  (list (%number-text (car frame)) ""
        (string-append (cadr frame) "  " (%base-name (caddr frame)) ":"
                       (%number-text (%fourth frame)))))

;; Fills the stack and variables of a panel with those of a session that had stopped
;; before they were last drawn, or empties them: a stop draws them only in a panel
;; already open.
(define (%debug-draw-stop! cx root id)
  (define surface (%debug-surface root))
  (define one (and id (%debug-session cx id)))
  (define frames (if (and one (equal? (list-ref one 4) "stopped"))
                     (hash-ref-or %debug-frames id (list))
                     (list)))
  (ui-model-set! cx surface "stack" (map %debug-frame-row frames))
  (ui-model-set! cx surface "variables" (list))
  (define frame (and (pair? frames) (hash-ref-or %debug-frame id #f)))
  (when frame
    (debug-request! cx id "scopes" (%json (hash 'frameId frame)) "debug--scopes")
    (%debug-ask-watches! cx id)))

(define (hash-ref-or table key default)
  (define found (hash-try-get table key))
  ;; A name with none, which may come as #f.
  (if (or (void? found) (not found)) default found))

;; What a session's answer gave a command: the session, the command, whether it
;; succeeded, the body parsed, and the request's number.
(define (%debug-answer cx)
  (define data (command-data cx))
  (and (= (length data) 5) (%debug-answer-of data)))

(define (%debug-answer-of data)
  (list (string->number (car data)) (cadr data) (equal? (caddr data) "true")
        (if (equal? (caddr data) "true") (%dap-parse (%fourth data)) (%fourth data))
        (string->number (list-ref data 4))))

(define-command "debug--stack" "debugging" "Take the stack of a session that stopped." "M-x d e b u g - - s t a c k RET"
  (lambda (cx)
    (define answer (%debug-answer cx))
    (define id (and answer (car answer)))
    (define one (and id (%debug-session cx id)))
    (when (and one (caddr answer)) (let ()
      (define root (%fourth one))
      (define (frame value)
        ;; Numbers come as 7.0, which the key of a row chosen does not equal.
        (list (string->number (%number-text (or (%dap-get value "id") 0)))
              (or (%dap-get value "name") "?")
              (or (%dap-get value "source" "path") "")
              ;; JSON gives whole numbers as 2.0, which show-at-line! does not take.
              (string->number (%number-text (or (%dap-get value "line") 0)))))
      (define frames (map frame (%dap-list (%dap-get (%fourth answer) "stackFrames"))))
      (set! %debug-frames (hash-insert %debug-frames id frames))
      (when (pair? frames)
        (%debug-choose-frame! cx id (car frames)))
      (when (%debug-shown? cx root)
        (ui-model-set! cx (%debug-surface root) "stack" (map %debug-frame-row frames)))))))

;; Shows a frame's place and asks for its variables and the watches in it.
(define (%debug-choose-frame! cx id frame)
  (set! %debug-frame (hash-insert %debug-frame id (car frame)))
  (%debug-clear-values! cx id)
  (set! %debug-inline (hash-insert %debug-inline id (list (caddr frame) (%fourth frame))))
  (unless (equal? (caddr frame) "")
    ;; Beside, so that stepping with the panel's keys leaves the keyboard there.
    (open-file-beside! cx (caddr frame))
    (show-at-line! cx (%fourth frame)))
  (debug-request! cx id "scopes" (%json (hash 'frameId (car frame))) "debug--scopes")
  (%debug-ask-watches! cx id))

(define-command "debug--scopes" "debugging" "Take the scopes of a frame." "M-x d e b u g - - s c o p e s RET"
  (lambda (cx)
    (define answer (%debug-answer cx))
    (define one (and answer (%debug-session cx (car answer))))
    (when (and one (caddr answer)) (let ()
      (define scopes (%dap-list (%dap-get (%fourth answer) "scopes")))
      (define (row scope)
        (define reference (or (%dap-get scope "variablesReference") 0))
        (list (%number-text reference) "" (or (%dap-get scope "name") "?") "" (> reference 0)))
      (when (%debug-shown? cx (%fourth one))
        (ui-model-set! cx (%debug-surface (%fourth one)) "variables" (map row scopes)))
      (%debug-ask-values! cx (car answer) scopes)))))

(define-command "debug-expand-variable" "debugging"
  "In the debugging panel, ask the session in focus for the variables under the row opened."
  "M-x d e b u g - e x p a n d - v a r i a b l e RET"
  (lambda (cx)
    (%with-panel-row cx
      (lambda (root id key)
        (define reference (string->number key))
        (when (and id reference (> reference 0))
          (%debug-expand! cx id reference key))))))

(define (%debug-expand! cx id reference key)
  (define token (debug-request! cx id "variables" (%json (hash 'variablesReference reference))
                                "debug--variables"))
  (set! %debug-asked (hash-insert %debug-asked token key)))

(define-command "debug--variables" "debugging" "Take the variables under a row." "M-x d e b u g - - v a r i a b l e s RET"
  (lambda (cx)
    (define answer (%debug-answer cx))
    (define parent (and answer (hash-ref-or %debug-asked (list-ref answer 4) #f)))
    (define one (and answer (%debug-session cx (car answer))))
    (when (and one parent (caddr answer) (%debug-shown? cx (%fourth one))) (let ()
      (define (row variable)
        (define reference (or (%dap-get variable "variablesReference") 0))
        (define name (or (%dap-get variable "name") "?"))
        (list (if (> reference 0) (%number-text reference) (string-append parent "/" name))
              parent
              (string-append name " = " (or (%dap-get variable "value") ""))
              "" (> reference 0)))
      (ui-model-add! cx (%debug-surface (%fourth one)) "variables"
                     (map row (%dap-list (%dap-get (%fourth answer) "variables"))))))))

;;; Inline values.

(define %debug-inline-values #t)

(%document! "debug-inline-values!"
            "debugging"
            "on"
            "Say whether a stop shows the values of the local variables of the frame shown at the end of the lines up to the stop where their names are in the code, not its comments or strings, as x = 3, until the program runs on: #t, as at first, or #f."
            "(debug-inline-values! #f)")

(define (debug-inline-values! on) (set! %debug-inline-values on))

;; By session: the file and line of the frame shown while the session is stopped, else #f.
(define %debug-inline (hash))
;; By session: the buffers that have its values.
(define %debug-inline-buffers (hash))
;; The lines each side of the stop that are looked at, and the longest note and line.
(define %debug-inline-around 25)
(define %debug-inline-note 300)
(define %debug-inline-scan 400)

;; Takes the values away, and forgets the stop, so that answers still to come are dropped.
(define (%debug-clear-values! cx id)
  (set! %debug-inline (hash-insert %debug-inline id #f))
  (for-each (lambda (name) (when (buffer-id cx name) (undecorate! cx name 'debug-value)))
            (hash-ref-or %debug-inline-buffers id (list)))
  (set! %debug-inline-buffers (hash-insert %debug-inline-buffers id (list))))

;; Asks for the variables of the first scope that is cheap, the locals.
(define (%debug-ask-values! cx id scopes)
  (define cheap (filter (lambda (scope) (not (%dap-get scope "expensive"))) scopes))
  (when (and %debug-inline-values (hash-ref-or %debug-inline id #f) (pair? cheap))
    (define reference (%dap-get (car cheap) "variablesReference"))
    (when (and reference (> reference 0))
      (debug-request! cx id "variables" (%json (hash 'variablesReference reference)) "debug--values"))))

(define (%debug-word-char? character)
  (define code (char->integer character))
  (or (and (>= code 48) (<= code 57)) (and (>= code 65) (<= code 90))
      (and (>= code 97) (<= code 122)) (= code 95) (> code 127)))

;; Whether a name is in a text as a word of its own.
(define (%debug-mentions? text name)
  (define size (string-length name))
  (define end (string-length text))
  (let loop ([at 0])
    (cond [(> (+ at size) end) #f]
          [(and (equal? (substring text at (+ at size)) name)
                (or (= at 0) (not (%debug-word-char? (string-ref text (- at 1)))))
                (or (= (+ at size) end) (not (%debug-word-char? (string-ref text (+ at size))))))
           #t]
          [else (loop (+ at 1))])))

;; The code of a line without what it says: strings blanked, and cut at a comment (// or #).
(define (%debug-code-of text)
  (define end (string-length text))
  (let loop ([at 0] [quoted #f] [kept (list)])
    (if (>= at end)
        (list->string (reverse kept))
        (let ([character (string-ref text at)])
          (cond [(and quoted (char=? character #\\)) (loop (+ at 2) #t (cons #\space kept))]
                [(char=? character #\") (loop (+ at 1) (not quoted) (cons #\space kept))]
                [quoted (loop (+ at 1) #t (cons #\space kept))]
                [(or (char=? character #\#)
                     (and (char=? character #\/) (< (+ at 1) end) (char=? (string-ref text (+ at 1)) #\/)))
                 (list->string (reverse kept))]
                [else (loop (+ at 1) #f (cons character kept))])))))

(define (%debug-short text limit)
  (if (> (string-length text) limit) (string-append (substring text 0 limit) "…") text))

;; The name and number of the open buffer of a file, or #f.
(define (%debug-buffer-of cx path)
  (define (of name)
    (define id (buffer-id cx name))
    (and id (equal? (buffer-file cx id) path) (list name id)))
  (define found (filter (lambda (one) one) (map of (buffer-names cx))))
  (and (pair? found) (car found)))

(define-command "debug--values" "debugging" "Show the values of the locals of a stop at the ends of the lines near it."
  "M-x d e b u g - - v a l u e s RET"
  (lambda (cx)
    (define answer (%debug-answer cx))
    (define id (and answer (car answer)))
    (define place (and id (hash-ref-or %debug-inline id #f)))
    ;; Of the file's buffer, which need not be the one with the keyboard.
    (define found (and place (%debug-buffer-of cx (car place))))
    (when (and found (caddr answer) %debug-inline-values) (let ()
      (define name (car found))
      (define buffer (cadr found))
      (define (pair-of variable)
        (list (or (%dap-get variable "name") "")
              (%debug-short (or (%dap-get variable "value") "") 40)))
      (define all (filter (lambda (one) (not (equal? (car one) "")))
                          (map pair-of (%dap-list (%dap-get (%fourth answer) "variables")))))
      (define stop (max 0 (- (string->number (%number-text (cadr place))) 1)))
      (define first (max 0 (- stop %debug-inline-around)))
      ;; Only lines that have run: below the stop, a value is not yet the line's.
      (define last stop)
      (for-each
        (lambda (line)
          (define span (buffer-line-range-of cx buffer line))
          (define text (if span
                           (%debug-code-of
                             (%debug-short (buffer-substring-of cx buffer (car span) (cadr span))
                                           %debug-inline-scan))
                           ""))
          (define here (filter (lambda (one) (%debug-mentions? text (car one))) all))
          (when (pair? here)
            (decorate-line! cx name 'debug-value line 'end
                            (%debug-short (string-append "  " (string-join (map (lambda (one) (string-append (car one) " = " (cadr one))) here) "  "))
                                          %debug-inline-note)
                            'ui-muted)))
        (range first (+ last 1)))
      (set! %debug-inline-buffers
            (hash-insert %debug-inline-buffers id (list name)))))))

;; Evaluates a project's watches in the frame chosen.
(define (%debug-ask-watches! cx id)
  (define one (%debug-session cx id))
  (when one (let ()
    (define frame (hash-ref-or %debug-frame id #f))
    (for-each
      (lambda (expression)
        (define token (debug-request! cx id "evaluate"
                                      (%json (if frame
                                                 (hash 'expression expression 'context "watch" 'frameId frame)
                                                 (hash 'expression expression 'context "watch")))
                                      "debug--watch"))
        (set! %debug-asked (hash-insert %debug-asked token expression)))
      (hash-ref-or %debug-watches (%fourth one) (list))))))

(define-command "debug--watch" "debugging" "Take what a watch came to." "M-x d e b u g - - w a t c h RET"
  (lambda (cx)
    (define answer (%debug-answer cx))
    (define expression (and answer (hash-ref-or %debug-asked (list-ref answer 4) #f)))
    (define one (and answer (%debug-session cx (car answer))))
    (when (and one expression) (let ()
      (define root (%fourth one))
      (define value (if (caddr answer) (or (%dap-get (%fourth answer) "result") "") (%fourth answer)))
      (define others (filter (lambda (kept) (not (equal? (car kept) expression)))
                             (hash-ref-or %debug-watched root (list))))
      (set! %debug-watched (hash-insert %debug-watched root (append others (list (list expression value)))))
      (%debug-refresh! cx root)))))

;; What a session's events do.
(define (%debug-on-event cx)
  (define data (hook-data cx))
  (define id (string->number (car data)))
  (define event (cadr data))
  (define one (%debug-session cx id))
  ;; One attached to with debug-connect is learnt of here.
  (when one (%debug-remember! (cadr one) (%fourth one)))
  (cond
    [(equal? event "stopped")
     (%debug-clear-values! cx id)
     (define body (%dap-parse (caddr data)))
     (set! %debug-chosen-thread (hash-insert %debug-chosen-thread id #f))
     (define thread (or (%dap-get body "threadId") (%debug-thread cx id)))
     (debug-request! cx id "stackTrace" (%json (hash 'threadId thread 'startFrame 0 'levels 50))
                     "debug--stack")
     (message! cx (string-append "Stopped: " (or (%dap-get body "reason") "paused")))]
    [(member event (list "continued" "terminated" "exited")) (%debug-clear-values! cx id)]
    [(equal? event "ended")
     (%debug-clear-values! cx id)
     (message! cx (string-append "Debug session ended: " (caddr data)))]
    [(equal? event "flutter.appStarted") (message! cx "The Flutter app has started")])
  (%debug-refresh! cx (if one (%fourth one) (project-directory cx))))

(add-hook! "debug-event-hook" "debug" %debug-on-event)

;;; Breakpoints, kept with the project.

;; Kept for each project, under project-data, as JSON: the file, line, condition, log
;; message and hit condition of each of its breakpoints. Those of a file in no project
;; are not kept.
(define (%debug-keep-breakpoints! cx all)
  (define (root-of one) (project-root (car one)))
  (define roots
    (let loop ([wanted (append (known-projects) (map root-of all))] [found (list)])
      (cond [(null? wanted) (reverse found)]
            [(or (not (car wanted)) (member (car wanted) found)) (loop (cdr wanted) found)]
            [else (loop (cdr wanted) (cons (car wanted) found))])))
  (for-each
    (lambda (root)
      (define mine (filter (lambda (one) (equal? (root-of one) root)) all))
      ;; Unset project-state-directory: nowhere to keep them.
      (with-handler (lambda (_) #f)
        (if (null? mine)
            (project-data-remove! root "debug-breakpoints")
            (project-data-set! root "debug-breakpoints"
                               (%json (map (lambda (one) (take one 5)) mine))))))
    roots))

;; Takes the breakpoints kept, once, in the first command after Vyne starts.
(define %debug-loaded #f)
(define (%debug-load-breakpoints! cx)
  (unless %debug-loaded
    (%debug-take-kept! cx)))

(define (%debug-take-kept! cx)
    (define kept
      (apply append (map (lambda (root)
                    (%dap-list (%dap-parse (or (project-data root "debug-breakpoints") "[]"))))
                  (known-projects))))
    (define by-file (hash))
    (set! %debug-loaded #t)
    (for-each
      (lambda (one)
        (define parts (%dap-list one))
        (when (= (length parts) 5)
          ;; JSON gives whole numbers as 3.0.
          (let ([line (string->number (%number-text (cadr parts)))])
            (set! by-file (hash-insert by-file (car parts)
                                       (append (hash-ref-or by-file (car parts) (list))
                                               (list (cons line (cddr parts)))))))))
      kept)
    (for-each (lambda (path) (debug-set-breakpoints! cx path (hash-ref by-file path)))
              (hash-keys->list by-file)))

(add-hook! "session-started-hook" "debug-breakpoints" %debug-load-breakpoints!)

;; The line of the cursor, from one.
(define (%debug-line cx)
  (+ 1 (line-at cx (car (cdr (list-ref (selections cx) (primary-selection cx)))))))

;; Sets the breakpoint of the cursor's line to these, or with #f takes it away.
(define (%debug-set-here! cx made)
  (define path (buffer-path cx))
  (define line (%debug-line cx))
  (if (not path)
      (message! cx "This buffer has no file")
      (begin (let ()
        (define others (filter (lambda (one) (and (equal? (car one) path) (not (= (cadr one) line))))
                               (debug-breakpoints cx)))
        (define kept (map cdr others))
        (define now (if made (cons (cons line made) kept) kept))
        (define elsewhere (filter (lambda (one) (not (equal? (car one) path))) (debug-breakpoints cx)))
        (debug-set-breakpoints! cx path now)
        ;; Kept at once, so that one taken away stays away.
        (%debug-keep-breakpoints! cx (append elsewhere (map (lambda (one) (cons path one)) now)))
        (%debug-refresh! cx (project-directory cx))))))

(define (%debug-here? cx)
  (define path (buffer-path cx))
  (define line (%debug-line cx))
  (pair? (filter (lambda (one) (and (equal? (car one) path) (= (cadr one) line)))
                 (debug-breakpoints cx))))

(add-hook! "file-saved-hook" "debug-breakpoints"
  ;; Where they are now that lines may have moved.
  (lambda (cx) (%debug-keep-breakpoints! cx (debug-breakpoints cx))))

;;; Commands.

(define-command "debug-start" "debugging"
  "Choose a launch or attach configuration of this project and start debugging with it: the project's .vyne-launch.json and .vscode/launch.json, those declared with define-debug-configuration!, and one for each adapter of the buffer's major mode."
  "C-c d d"
  (lambda (cx)
    (define root (project-directory cx))
    (define all (%debug-configurations-of cx root (buffer-path cx)))
    (define answer (prompt-answer cx))
    (cond
      [answer
       (define chosen (filter (lambda (one) (equal? (cadr one) answer)) all))
       (if (pair? chosen)
           (%debug-run! cx (car chosen))
           (message! cx (string-append "No configuration is called " answer)))]
      [(null? all) (message! cx "No debug configuration or adapter for this buffer")]
      [else
       (prompt! cx "Debug: " "debug-start"
                (map (lambda (one) (list (cadr one) (string-append (caddr one) " " (%fourth one))))
                     all))])))

(define-command "debug-connect" "debugging"
  "Attach to a debug adapter already listening on a host and port, on this machine or another, asking for host:port and the adapter it is."
  "C-c d c C-g"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(and answer (pair? data))
       (define at (%last-colon answer))
       (define port (and at (string->number (substring answer (+ at 1) (string-length answer)))))
       (if (not port)
           (message! cx "Give host:port, such as 127.0.0.1:4711")
           (%debug-connect! cx answer (car data) (substring answer 0 at) port
                            (project-directory cx) "attach" "{}"))]
      [answer
       (prompt-text! cx "Host and port: " "debug-connect" "")
       (%prompt-keep! cx (list answer))]
      [else (prompt! cx "Adapter: " "debug-connect" (debug-adapters))])))

(define (%last-colon text)
  (let loop ([at (- (string-length text) 1)])
    (cond [(< at 0) #f]
          [(equal? (string-ref text at) #\:) at]
          [else (loop (- at 1))])))

(define-command "debug-restart" "debugging"
  "Stop the debug session in focus and start the configuration this project ran last again."
  "C-c d R"
  (lambda (cx)
    (define last (hash-ref-or %debug-last (%debug-root cx) #f))
    (when (%debug-current cx) (debug-stop! cx (%debug-current cx)))
    (if last (%debug-run! cx last) (message! cx "Nothing was debugged here yet"))))

(define-command "debug-stop" "debugging" "End the debug session in focus." "C-c d q"
  (lambda (cx) (%with-debug cx (lambda (id) (debug-stop! cx id)))))

;; A command that sends a request about the thread a session stopped in.
(define (%debug-stepper name request keys what)
  (define-command name "debugging" what keys
    (lambda (cx)
      (%with-debug cx
        (lambda (id)
          (%debug-clear-values! cx id)
          (debug-request! cx id request (%json (hash 'threadId (%debug-thread cx id))) ""))))))

(%debug-stepper "debug-continue" "continue" "C-c d SPC" "Let the program in the session in focus run on.")
(%debug-stepper "debug-pause" "pause" "C-c d P" "Pause the program in the session in focus.")
(%debug-stepper "debug-next" "next" "C-c d n" "Step over the line the session in focus stopped at.")
(%debug-stepper "debug-step-in" "stepIn" "C-c d i" "Step into what the line the session stopped at calls.")
(%debug-stepper "debug-step-out" "stepOut" "C-c d u" "Run until the function the session stopped in returns.")

(define-command "debug-toggle-breakpoint" "debugging"
  "Put a breakpoint on the cursor's line, or take away the one there."
  "C-c d b"
  (lambda (cx)
    (%debug-set-here! cx (if (%debug-here? cx) #f (list "" "" "")))))

(define-command "debug-conditional-breakpoint" "debugging"
  "Put a breakpoint on the cursor's line that stops only where an expression holds."
  "C-c d B C-g"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (if answer
        (%debug-set-here! cx (list answer "" ""))
        (prompt-text! cx "Stop where: " "debug-conditional-breakpoint" ""))))

(define-command "debug-log-point" "debugging"
  "Put a log point on the cursor's line: a message, with expressions in braces, printed each time it is passed, without stopping."
  "C-c d l C-g"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (if answer
        (%debug-set-here! cx (list "" "" answer))
        (prompt-text! cx "Log: " "debug-log-point" ""))))

(define-command "debug-exception-breakpoints" "debugging"
  "Choose the exceptions to stop at in this project, as filters the adapter names, such as raised or uncaught, separated by spaces."
  "C-c d e C-g"
  (lambda (cx)
    (define root (project-directory cx))
    (define answer (prompt-answer cx))
    (if answer
        (debug-set-exception-filters! cx root
          (filter (lambda (word) (not (equal? word ""))) (%debug-words answer)))
        (prompt-text! cx "Stop at exceptions: " "debug-exception-breakpoints"
                      (string-join (debug-exception-filters cx root) " ")))))

(define (%debug-words text)
  (let loop ([chars (string->list text)] [word (list)] [words (list)])
    (define (done) (if (null? word) words (cons (list->string (reverse word)) words)))
    (cond [(null? chars) (reverse (done))]
          [(equal? (car chars) #\space) (loop (cdr chars) (list) (done))]
          [else (loop (cdr chars) (cons (car chars) word) words)])))

(define-command "debug-switch-session" "debugging"
  "Choose the debug session of this project that commands act on."
  "C-c d s"
  (lambda (cx)
    (define root (%debug-root cx))
    (define mine (filter (lambda (one) (equal? (%fourth one) root)) (debug-sessions cx)))
    (define answer (prompt-answer cx))
    (cond
      [answer
       (define chosen (filter (lambda (one) (equal? (cadr one) answer)) mine))
       (when (pair? chosen)
         (debug-focus! cx (car (car chosen)))
         (message! cx (string-append "Debugging " answer)))]
      [(null? mine) (message! cx "No debug session in this project")]
      [else (prompt! cx "Session: " "debug-switch-session"
                     (map (lambda (one) (list (cadr one) (list-ref one 4))) mine))])))

;; The threads the last answer listed, as the prompt's text and the thread's id, and
;; the session they are of.
(define %debug-threads (list))
(define %debug-threads-of #f)

(define-command "debug-switch-thread" "debugging"
  "Choose the thread of the session in focus whose stack is shown and which steps act on, until the session stops again."
  "C-c d t"
  (lambda (cx)
    (%with-debug cx (lambda (id) (debug-request! cx id "threads" "" "debug--threads")))))

(define-command "debug--threads" "debugging" "Ask which of the threads a session listed to choose."
  "M-x d e b u g - - t h r e a d s RET"
  (lambda (cx)
    (define answer (%debug-answer cx))
    (when (and answer (caddr answer)) (let ()
      (define (row thread)
        (list (string-append (or (%dap-get thread "name") "?") " ("
                             (%number-text (%dap-get thread "id")) ")")
              (%dap-get thread "id")))
      (set! %debug-threads (map row (%dap-list (%dap-get (%fourth answer) "threads"))))
      (set! %debug-threads-of (car answer))
      (if (null? %debug-threads)
          (message! cx "The session has no threads")
          (prompt! cx "Thread: " "debug-thread-chosen"
                   (map (lambda (one) (list (car one))) %debug-threads)))))))

(define-command "debug-thread-chosen" "debugging" "Show the stack of the thread chosen, and step it."
  "M-x d e b u g - t h r e a d - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define id %debug-threads-of)
    (define found (filter (lambda (one) (equal? (car one) answer)) %debug-threads))
    (when (and id (pair? found)) (let ([thread (cadr (car found))])
      (set! %debug-chosen-thread (hash-insert %debug-chosen-thread id thread))
      (debug-request! cx id "stackTrace" (%json (hash 'threadId thread 'startFrame 0 'levels 50))
                      "debug--stack")
      (message! cx (string-append "Thread " answer))))))

(define-command "debug-focus-session" "debugging"
  "In the debugging panel, put in focus the session of the row chosen."
  "M-x d e b u g - f o c u s - s e s s i o n RET"
  (lambda (cx)
    (%with-panel-row cx
      (lambda (root id key)
        (define chosen (string->number key))
        (when chosen
          (debug-focus! cx chosen)
          (%debug-refresh! cx root)
          (%debug-draw-stop! cx root chosen))))))

(define-command "debug-go-to-frame" "debugging"
  "In the debugging panel, go to the place of the frame of the row chosen, and show its variables."
  "M-x d e b u g - g o - t o - f r a m e RET"
  (lambda (cx)
    (%with-panel-row cx
      (lambda (root id key)
        (define frame (string->number key))
        (define found (filter (lambda (one) (equal? (car one) frame))
                              (if id (hash-ref-or %debug-frames id (list)) (list))))
        (when (pair? found) (%debug-choose-frame! cx id (car found)))))))

(define-command "debug-go-to-breakpoint" "debugging"
  "In the debugging panel, go to the breakpoint of the row chosen."
  "M-x d e b u g - g o - t o - b r e a k p o i n t RET"
  (lambda (cx)
    (%with-panel-row cx
      (lambda (root id key)
        (define at (%last-colon key))
        (when at
          (open-file-beside! cx (substring key 0 at))
          (show-at-line! cx (string->number (substring key (+ at 1) (string-length key)))))))))

(define-command "debug-add-watch" "debugging"
  "Watch an expression in this project: it is evaluated each time the session in focus stops, and shown in the debugging panel."
  "C-c d w C-g"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (%debug-root cx))
    (cond
      [answer
       (set! %debug-watches
             (hash-insert %debug-watches root
                          (append (hash-ref-or %debug-watches root (list)) (list answer))))
       (when (%debug-current cx) (%debug-ask-watches! cx (%debug-current cx)))
       (%debug-refresh! cx root)]
      [else (prompt-text! cx "Watch: " "debug-add-watch" "")])))

(define-command "debug-evaluate" "debugging"
  "Evaluate an expression in the frame the session in focus stopped in, as its debug console does, and say what it came to."
  "C-c d : C-g"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(and (not answer) (= (length data) 5))
       (define told (%debug-answer cx))
       (message! cx (if (caddr told) (or (%dap-get (%fourth told) "result") "") (%fourth told)))]
      [answer
       (%with-debug cx
         (lambda (id)
           (define frame (hash-ref-or %debug-frame id #f))
           (debug-request! cx id "evaluate"
                           (%json (if frame
                                      (hash 'expression answer 'context "repl" 'frameId frame)
                                      (hash 'expression answer 'context "repl")))
                           "debug-evaluate")))]
      [else (prompt-text! cx "Evaluate: " "debug-evaluate" "")])))

;; By session: what its console holds, each expression typed and what it came to.
(define %debug-console-text (hash))

;; The session the console last typed to.
(define %debug-console-of #f)

(define (%debug-console-name cx id)
  (string-append "*debug console " (cadr (%debug-session cx id)) "*"))

(define (%debug-console-add! cx id text)
  (define all (string-append (or (hash-try-get %debug-console-text id) "") text))
  (set! %debug-console-text (hash-insert %debug-console-text id all))
  (refresh-buffer-text-at! cx (%debug-console-name cx id) all 1000000))

(define-command "debug-console" "debugging"
  "Type expressions to the session in focus, one after another, as its debug console takes them: each is evaluated in the frame it stopped in, and it and what it came to are kept in the buffer *debug console name*. C-g ends the typing."
  "C-c d C C-g"
  (lambda (cx)
    (define answer (prompt-answer cx))
    ;; Typed from the console, which is in no project, the session it is of is meant.
    (define (with proceed)
      (if (and answer %debug-console-of (%debug-session cx %debug-console-of))
          (proceed %debug-console-of)
          (%with-debug cx proceed)))
    (with
      (lambda (id)
        (set! %debug-console-of id)
        (cond
          [answer
           (define frame (hash-ref-or %debug-frame id #f))
           (%debug-console-add! cx id (string-append "> " answer "\n"))
           (debug-request! cx id "evaluate"
                           (%json (if frame
                                      (hash 'expression answer 'context "repl" 'frameId frame)
                                      (hash 'expression answer 'context "repl")))
                           "debug--console")]
          [else
           (%debug-console-add! cx id "")
           (display-buffer cx (%debug-console-name cx id))
           (prompt-text! cx "Debug> " "debug-console" "")])))))

(define-command "debug--console" "debugging" "Put what an expression came to in the console, and ask for the next."
  "M-x d e b u g - - c o n s o l e RET"
  (lambda (cx)
    (define told (%debug-answer cx))
    (when (and told (%debug-session cx (car told)))
      (%debug-console-add! cx (car told)
                           (string-append (if (caddr told)
                                              (or (%dap-get (%fourth told) "result") "")
                                              (%fourth told))
                                          "\n"))
      (prompt-text! cx "Debug> " "debug-console" ""))))

(define-major-mode "debug-panel-mode" "Debug"
  "Keys of the debugging panel: c continue, n over, i into, o out, r restart, q stop, w watch, 1 to 5 go to a section, C-g goes back to the code."
  (list))

;; By project: the window debug-panel was last run from, which C-g goes back to.
(define %debug-came-from (hash))

(define-command "debug-panel" "debugging"
  "Go to the debugging panel of this project, showing it if it is not: its sessions, the stack and variables of the one in focus, watches and breakpoints."
  "C-c d p"
  (lambda (cx)
    (define root (%debug-root cx))
    (define surface (%debug-surface root))
    (define new (not (%debug-shown? cx root)))
    (unless (starts-with? (buffer-name cx) "*debug: ")
      (set! %debug-came-from (hash-insert %debug-came-from root (current-window cx))))
    ;; The panel's name has the project's in it, so its mode is declared as it is made.
    (%declare-mode-files! surface "debug-panel-mode")
    (ui-open! cx "debug" surface)
    (%debug-draw! cx root)
    (when new
      (%debug-draw-stop! cx root (debug-focused cx root))
      (ui-focus! cx surface "stack"))))

(define-command "debug-panel-leave" "debugging"
  "Go from the debugging panel back to the window of code you came from."
  "C-c d p C-g"
  (lambda (cx)
    (define (code? window)
      (define name (window-buffer cx window))
      (and name (not (starts-with? name "*debug"))))
    (define came (hash-ref-or %debug-came-from (%debug-root cx) #f))
    (define windows (filter code? (if came (cons came (window-ids cx)) (window-ids cx))))
    (if (pair? windows)
        (select-window! cx (car windows))
        (message! cx "No window of code to go back to"))))

;; A command that gives a section of the panel the keyboard.
(define (%debug-section-command name model key what)
  (define-command name "debugging" what (string-append "C-c d p " key)
    (lambda (cx) (ui-focus! cx (%debug-surface (%debug-root cx)) model))))

(%debug-section-command "debug-panel-sessions" "sessions" "1" "In the debugging panel, go to the sessions.")
(%debug-section-command "debug-panel-stack" "stack" "2" "In the debugging panel, go to the call stack.")
(%debug-section-command "debug-panel-variables" "variables" "3" "In the debugging panel, go to the variables.")
(%debug-section-command "debug-panel-watches" "watches" "4" "In the debugging panel, go to the watches.")
(%debug-section-command "debug-panel-breakpoints" "breakpoints" "5" "In the debugging panel, go to the breakpoints.")

;; Whether a buffer holds what a session printed.
(define (%debug-output-name? name)
  (and (starts-with? name "*debug ") (not (starts-with? name "*debug console "))))

(define-status-segment! "follow" 'right 6)

(define-command "debug-toggle-follow" "debugging"
  "Turn following the output on or off, for this buffer of a session's output or console, or else the output of the session in focus: while on, as at first, its windows go to the end as text arrives; while off they stay where you are reading."
  "C-c d f"
  (lambda (cx)
    (if (starts-with? (buffer-name cx) "*debug ")
        (toggle-buffer-follow! cx (buffer-name cx))
        (%with-debug cx
          (lambda (id) (toggle-buffer-follow! cx (list-ref (%debug-session cx id) 7)))))))

(define-command "debug-output" "debugging"
  "Show the output of the debug session in focus: what the program and the adapter printed."
  "C-c d o"
  (lambda (cx)
    (%with-debug cx
      (lambda (id) (display-buffer cx (list-ref (%debug-session cx id) 7))))))

;; The buffers of the pane at the bottom: those of the session in focus, or with none,
;; those of the sessions this project had.
(define (%debug-pane-names cx)
  (define id (%debug-current cx))
  (define root (%debug-root cx))
  (if id
      (list (list-ref (%debug-session cx id) 7) (%debug-console-name cx id))
      (filter (lambda (name) (equal? (hash-try-get %debug-printed name) root))
              (buffer-names cx))))

(define-command "debug-toggle-console" "debugging"
  "Show the output of the debug session in focus in a panel at the bottom, or put that panel away if it shows it or the session's console. It comes back at the size it was closed with."
  "C-c d O"
  (lambda (cx)
    (define names (%debug-pane-names cx))
    (if (null? names)
        (message! cx "No debug session in this project")
        (toggle-bottom-panel! cx names))))

;;; Flutter.

;; Sends a Flutter session of the project a custom request: hotReload or hotRestart,
;; as the Flutter SDK's adapter names them (packages/flutter_tools/lib/src/
;; debug_adapters/flutter_adapter.dart), with why, "save" or "manual".
(define (%flutter-request! cx request reason)
  (define root (%debug-root cx))
  (define mine (filter (lambda (one) (and (equal? (%fourth one) root) (equal? (caddr one) "flutter")))
                       (debug-sessions cx)))
  (for-each (lambda (one) (debug-request! cx (car one) request (%json (hash 'reason reason)) ""))
            mine)
  (pair? mine))

(define %flutter-reload-on-save #t)

(%document! "flutter-reload-on-save!"
            "debugging"
            "on"
            "Say whether saving a Dart file hot reloads the Flutter apps being debugged in its project: #t, as at first, or #f."
            "(flutter-reload-on-save! #f)")

(define (flutter-reload-on-save! on) (set! %flutter-reload-on-save on))

(add-hook! "file-saved-hook" "flutter-hot-reload"
  (lambda (cx)
    (define path (buffer-path cx))
    (when (and path (ends-with? path ".dart") %flutter-reload-on-save)
      (%flutter-request! cx "hotReload" "save"))))

(define-command "flutter-hot-reload" "debugging"
  "Hot reload the Flutter apps being debugged in this project." "C-c d r"
  (lambda (cx)
    (unless (%flutter-request! cx "hotReload" "manual")
      (message! cx "No Flutter app is being debugged here"))))

(define-command "flutter-hot-restart" "debugging"
  "Hot restart the Flutter apps being debugged in this project, losing their state." "C-c d S"
  (lambda (cx)
    (unless (%flutter-request! cx "hotRestart" "manual")
      (message! cx "No Flutter app is being debugged here"))))

(for-each (lambda (pair) (bind-key (car pair) (cadr pair)))
          (list (list "C-c d d" "debug-start") (list "C-c d c" "debug-connect")
                (list "C-c d R" "debug-restart") (list "C-c d q" "debug-stop")
                (list "C-c d SPC" "debug-continue") (list "C-c d P" "debug-pause")
                (list "C-c d n" "debug-next") (list "C-c d i" "debug-step-in")
                (list "C-c d u" "debug-step-out") (list "C-c d b" "debug-toggle-breakpoint")
                (list "C-c d B" "debug-conditional-breakpoint") (list "C-c d l" "debug-log-point")
                (list "C-c d e" "debug-exception-breakpoints") (list "C-c d s" "debug-switch-session")
                (list "C-c d t" "debug-switch-thread")
                (list "C-c d C" "debug-console")
                (list "C-c d w" "debug-add-watch") (list "C-c d :" "debug-evaluate")
                (list "C-c d p" "debug-panel") (list "C-c d o" "debug-output")
                (list "C-c d f" "debug-toggle-follow") (list "C-c d O" "debug-toggle-console")
                (list "C-c d r" "flutter-hot-reload") (list "C-c d S" "flutter-hot-restart")))

;; The panel's own keys, those of the design first. TAB, RET and SPC are every surface's.
(for-each (lambda (pair) (bind-key-in "debug-panel-mode" (car pair) (cadr pair)))
          (list (list "c" "debug-continue") (list "n" "debug-next") (list "i" "debug-step-in")
                (list "o" "debug-step-out") (list "r" "debug-restart") (list "q" "debug-stop")
                (list "w" "debug-add-watch") (list "C-g" "debug-panel-leave")
                (list "1" "debug-panel-sessions") (list "2" "debug-panel-stack")
                (list "3" "debug-panel-variables") (list "4" "debug-panel-watches")
                (list "5" "debug-panel-breakpoints")))

(define-key-row! (lambda (cx) (starts-with? (buffer-name cx) "*debug: "))
  (list (list "c" "continue") (list "n" "over") (list "i" "into") (list "o" "out")
        (list "r" "restart") (list "q" "stop") (list "w" "watch") (list "RET" "go, open")
        (list "TAB" "next") (list "1-5" "section") (list "C-g" "code")))

(define-key-row! (lambda (cx) (%debug-output-name? (buffer-name cx)))
  (list (list "C-c d O" "pane") (list "C-c d f" "follow") (list "C-c d p" "panel")))

(define-key-row! (lambda (cx) (starts-with? (buffer-name cx) "*debug console "))
  (list (list "C-c d O" "pane") (list "C-c d f" "follow") (list "C-c d p" "panel")))
