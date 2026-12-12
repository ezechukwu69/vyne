;; Loaded into every engine before anything else. See
;; docs/features/scheme-runtime.md.

;; What this version of the functions Vyne gives Scheme is called.
(%document! "vyne-api-version"
            "commands"
            ""
            "Return the number of the version of the functions Vyne gives Scheme. It goes up when something version 1 promised is removed or changes what it does, so that code can tell. Version 1 is stable: it keeps the names and arguments of the functions that are not internal, the commands, settings, faces, modes and hooks; names beginning with % may change at any time."
            "(vyne-api-version)")

(define (vyne-api-version)
  1)

;; A name may be given as a symbol, such as 'line-numbers, or as a string. Names are
;; kept, and returned, as strings.
(define (%name name)
  (if (symbol? name) (symbol->string name) name))

;; The directory listings, by buffer name, which is the directory ending with /: for
;; each, its listing's number (0 while the first is on its way), its text and whether
;; its names are being edited (see dired.scm).
(define %dired (hash))

(%document! "default-directory"
            "files"
            "cx"
            "Return the directory file names are asked in, ending with /: the one a directory listing shows, the one at the cursor in the explorer, and otherwise that of the buffer's file, as buffer-directory says."
            "(default-directory cx)")

;; What ran in each compilation's buffer: the command line shown, the directory, the
;; program's words if no shell read them or else #f, and whether it reads input.
(define %compilations (hash))

(define (default-directory cx)
  (define ran (hash-try-get %compilations (buffer-name cx)))
  (cond
    [(hash-try-get %dired (buffer-name cx)) (buffer-name cx)]
    ;; A compilation has no file: it is in the directory it was run in.
    [ran (if (ends-with? (cadr ran) "/") (cadr ran) (string-append (cadr ran) "/"))]
    [else (or (%explorer-directory cx) (buffer-directory cx))]))

;; Set by the explorer, which is loaded later: the folder at its cursor, or #f in
;; any other buffer.
(define %explorer-directory (lambda (cx) #f))

;; A path asked for in the explorer opens beside it, as one picked in it does.
(define (%leave-explorer! cx)
  (when (equal? (buffer-name cx) "*explorer*") (use-other-window! cx)))

;; By session, whether the directory it is opening from a listing or with a dired
;; command is to be shown as a listing, whatever directory-view says.
(define %dired-wanting (hash))

(define (%dired-want! cx)
  (set! %dired-wanting (hash-insert %dired-wanting (%session cx) #t)))

;; Forgets the wish, and returns whether there was one. Commands that open something
;; else call it, as the wish may be for a path that turned out to be a file.
;; shortcut: a script that opens a directory with open-file! just after a dired
;; command was given a file gets a listing; clear it by event if that matters.
(define (%dired-wanted? cx)
  (define wanted (hash-contains? %dired-wanting (%session cx)))
  (set! %dired-wanting (hash-remove %dired-wanting (%session cx)))
  wanted)

;; The package whose file is being loaded, or #f, and for each package what takes
;; back the commands and hooks it added, the latest first. Rust says which package
;; loads, and asks for it to be taken back (loading.rs).
(define %loading-package #f)
(define %package-undos (hash))

(define (%package-loading! name)
  (set! %loading-package name))

(define (%package-note! undo)
  (when %loading-package
    (set! %package-undos
          (hash-insert %package-undos %loading-package
                       (cons undo (or (hash-try-get %package-undos %loading-package) (list)))))))

(define (%package-take-back! name)
  (for-each (lambda (undo) (undo)) (or (hash-try-get %package-undos name) (list)))
  (set! %package-undos (hash-remove %package-undos name)))

;; Command names to their procedures.
(define %commands (hash))

(%document! "define-command"
            "commands"
            "name category description example procedure"
            "Define a command, or replace the one of its name, built-in commands included, and return the command, which bind-key takes. The procedure is called with the command's context. A command of the category prompts is for use in a prompt, and is not offered to users by name. A missing name, category, description or example is an error."
            "(define-command 'shout 'editing \"Add an exclamation mark.\" \"(shout cx)\"\n  (lambda (cx) (replace! cx (buffer-size cx) (buffer-size cx) \"!\")))")

;; A command as a value, which bind-key takes beside a command's name. It holds only
;; the name, so a key runs whatever command has the name when it is pressed. Each of
;; Vyne's own commands is one under its name, such as undo (see runtime.rs), except
;; newline, which is Scheme's own procedure.
(struct %command (name))

(define (%name-of command)
  (cond [(string? command) command]
        [(symbol? command) (symbol->string command)]
        [(%command? command) (%command-name command)]
        [else
         (error "a key needs a command, such as undo, or a command's name in quotes, as for \"newline\" (Scheme's own newline is not the command), not"
                command)]))

(define (define-command name category description example procedure)
  (if (function? procedure)
      (let* ([key (%name name)]
             [before (hash-try-get %commands key)])
        (%declare-command! name category description example)
        (%package-note!
         (lambda ()
           ;; One defined again since is left as it is.
           (when (equal? (hash-try-get %commands key) procedure)
             (set! %commands
                   (if before
                       (hash-insert %commands key before)
                       (hash-remove %commands key))))))
        (set! %commands (hash-insert %commands key procedure))
        (%command (%name name)))
      (error "define-command needs a procedure for" name)))

(%document! "define-reload!"
            "modes"
            "mode command"
            "Record that buffers of a major mode are read again by a command, which reload-view and reload-all-views then run in such a buffer, as the user would. Defining it again for a mode replaces the command; a package that defines one loses it when it is unloaded."
            "(define-reload! \"dired-mode\" \"dired-revert\")")

;; Major modes to the names of their reload commands.
(define %reloads (hash))

(define (define-reload! mode command)
  (let* ([key (%name mode)]
         [now (%name command)]
         [before (hash-try-get %reloads key)])
    (%package-note!
     (lambda ()
       ;; One defined again since is left as it is.
       (when (equal? (hash-try-get %reloads key) now)
         (set! %reloads
               (if before (hash-insert %reloads key before) (hash-remove %reloads key))))))
    (set! %reloads (hash-insert %reloads key now))))

(%document! "define-documented"
            "commands"
            "(name . arguments) category description example body ..."
            "Define a function and document it, for help, in one form. A form without an example is an error. It is understood at the top level of the init file and of code evaluated while Vyne runs, not inside other forms except begin, nor in files they load."
            "(define-documented (greeting name)\n  \"user\" \"Return a greeting.\" \"(greeting \\\"Ada\\\")\"\n  (string-append \"Hello, \" name))")

(%document! "define-helper-command"
            "commands"
            "name helper category description example interactive"
            "Declare a command that runs a Rust helper of the core, which does not wait for Scheme, and return the command, which bind-key takes. A missing name, category, description or example is an error; a helper the core does not have is reported by the core."
            "(define-helper-command \"forward-too\" \"forward-char\" \"movement\"\n  \"Move every cursor forward one character.\" \"a C-b M-x forward-too\" #t)")

(define (define-helper-command name helper category description example interactive)
  (%declare-helper-command! name helper category description example interactive)
  (%command (%name name)))

(%document! "bind-key"
            "keys"
            "keys command"
            "Bind a key sequence, written as in Emacs, to a command, replacing what the same sequence ran. The command is given as itself or as its name in quotes. Each of Vyne's own commands is a value under its name, such as undo, except newline, which is Scheme's procedure: write \"newline\". For a command of your own, give what define-command returned, or the name. A name may be of a command not yet defined. The key runs whichever command has that name when it is pressed, so defining the command again changes what the key does. A sequence that cannot be read, or a command that is neither of these, is an error; a sequence that overlaps a longer or shorter binding is reported by the core. A name beginning with +, such as \"+project\", runs nothing: it names the prefix the keys are, which the key hints then show, and bind-key-in names those of a keymap."
            "(bind-key \"C-c u\" undo)")

(define (bind-key keys command)
  (%bind-key! keys (%name-of command)))

(%document! "bind-key-in"
            "keys"
            "keymap keys command"
            "Bind a key sequence in a keymap other than the global one, to a command given as bind-key takes it. The keys of the \"minibuffer\" keymap apply while a prompt is open, before the global ones."
            "(bind-key-in 'minibuffer \"C-j\" minibuffer-accept)")

(define (bind-key-in keymap keys command)
  (%bind-key-in! keymap keys (%name-of command)))

(%document! "unbind-key-in"
            "commands"
            "keymap keys"
            "Take back what a key sequence runs in a keymap other than the global one, so that it does what the keymaps looked in after it say, and so that longer sequences beginning with it can be bound. A sequence that runs nothing there is left alone."
            "(unbind-key-in 'minibuffer \"C-j\")")

(define (unbind-key-in keymap keys)
  (%bind-key-in! keymap keys ""))

(%document! "prompt!"
            "prompts"
            "cx label command candidates"
            "Ask the user to choose among candidates. Each is a string, or a list of a string and then, each only if wanted, a note shown beside it, what kind of thing it is, which clients may mark it with (command, file, directory or buffer), the keys that do what choosing it does, a preview, text in lines that a client may show beside the list while the candidate is selected, and, if the preview is text of the buffer, the position where it begins there, written in digits, so that it is shown in the colours of its syntax, a heading, and a word to narrow by. Those with the same heading are listed together under it, the headings in the order first given; give an empty string for a position there is none of. Typing a letter and a space leaves those whose word to narrow by, or else heading, begins with that letter, and matches what follows among them. In place of the list there may be a source: a procedure that is given the input and returns such a list. It runs beside commands, as a task does, and again once the input has changed; all that it returns is offered, in its order. When one is chosen the command named is run, and prompt-answer gives it the choice."
            "(prompt! cx \"Colour: \" \"pick-colour\"\n  (list \"red\" (list \"blue\" \"calm\") (list \"undo\" \"Undo.\" \"command\" \"C-/\")))")

;; The sources of the prompts that are open or about to be, by number.
(define %sources (hash))
;; The procedures of the matching styles scripts define, by name, and the names in the
;; order first defined.
(define %matching-styles (hash))
(define %matching-style-names (list))

(%document! "define-matching-style"
            "prompts"
            "name procedure"
            "Define a way of matching a prompt's input, or replace the one of its name. The procedure takes what was typed and the list of the candidates' texts, and returns those that match, the best first, each one it was given and once. It runs beside typing, and is given 2 seconds. The matching-style setting and set-matching-style! take its name."
            "(define-matching-style 'ending\n  (lambda (typed candidates)\n    (filter (lambda (candidate) (ends-with? candidate typed)) candidates)))")

(define (define-matching-style name procedure)
  (unless (function? procedure)
    (error "define-matching-style needs a procedure for" name))
  (define written (%name name))
  (%declare-matching-style! written)
  (unless (hash-contains? %matching-styles written)
    (set! %matching-style-names (append %matching-style-names (list written))))
  (set! %matching-styles (hash-insert %matching-styles written procedure)))

(%document! "set-matching-style!"
            "prompts"
            "cx name"
            "Match the input of a prompt in the way named: words (every word, in any order), prefix, substring, regexp, flex (the characters in order, with any between) or a style of define-matching-style. It is for the prompt the same command asks, or else the one the command runs in, in place of the matching-style setting. With neither, the command says there is no prompt."
            "(begin (prompt! cx \"Colour: \" \"pick-colour\" (list \"red\"))\n       (set-matching-style! cx \"flex\"))")

(define (set-matching-style! cx name)
  (define written (%name name))
  (%set-matching-style! cx written (hash-contains? %matching-styles written)))

;; The procedures of scripts' completion sources, by name, and the names in the order
;; first defined.
(define %completion-sources (hash))
(define %completion-source-names (list))

(%document! "define-completion-source!"
            "completion"
            "name procedure"
            "Offer more completions, or replace the source of this name. The procedure takes the word being typed and returns the candidates for it, each a string, or a list of a string and a note shown beside it. It is asked once for each word, runs beside typing as a task does, and those it returns that begin with what has been typed are offered."
            "(define-completion-source! 'greetings\n  (lambda (word) (list \"hello\" (list \"howdy\" \"informal\"))))")

(define (define-completion-source! name procedure)
  (unless (function? procedure)
    (error "define-completion-source! needs a procedure for" name))
  (define written (%name name))
  (%declare-completion-source!)
  (unless (hash-contains? %completion-sources written)
    (set! %completion-source-names (append %completion-source-names (list written))))
  (set! %completion-sources (hash-insert %completion-sources written procedure)))

;; Those of their sources of snippets, kept the same way.
(define %snippet-sources (hash))
(define %snippet-source-names (list))

(%document! "define-snippet-source!"
            "completion"
            "name procedure"
            "Offer snippets as completions, or replace the source of this name. The procedure takes the word being typed and the major mode of its buffer, such as \"rust-mode\", and returns the snippets for them, each a list of the word that offers it, its body, and perhaps a note shown beside it. A body is written as language servers write snippets: ${1:name} is a place to fill in, which TAB goes between in the order of their numbers, and $0 is where to end up. It is asked once for each word, as define-completion-source! asks."
            "(define-snippet-source! 'loops\n  (lambda (word mode)\n    (if (equal? mode \"rust-mode\")\n        (list (list \"for\" \"for ${1:item} in ${2:items} {\\n\\t$0\\n}\"))\n        (list))))")

(define (define-snippet-source! name procedure)
  (unless (function? procedure)
    (error "define-snippet-source! needs a procedure for" name))
  (define written (%name name))
  (%declare-completion-source!)
  (unless (hash-contains? %snippet-sources written)
    (set! %snippet-source-names (append %snippet-source-names (list written))))
  (set! %snippet-sources (hash-insert %snippet-sources written procedure)))

;; A snippet as the candidate the core takes: its kind says that the preview is the
;; body.
(define (%snippet-candidate snippet)
  (unless (and (list? snippet) (>= (length snippet) 2) (<= (length snippet) 3))
    (error "a snippet is a list of a word, a body and perhaps a note, which this is not"
           snippet))
  (list (car snippet)
        (if (null? (cddr snippet)) "" (list-ref snippet 2))
        "snippet"
        ""
        (cadr snippet)))

;; The procedures of the font lock rules that have one, by the rules' names.
(define %lock-procedures (hash))

(define (%candidate-list candidates)
  (map (lambda (candidate)
         (if (string? candidate) (list candidate) candidate))
       candidates))

(define (prompt! cx label command candidates)
  (if (function? candidates)
      (let ([source (%source-number!)])
        (%prompt-source! cx label command source)
        (set! %sources (hash-insert %sources source candidates)))
      (%prompt! cx label command (%candidate-list candidates))))

(%document! "prompt-with-data!"
            "prompts"
            "cx label command candidates data"
            "As prompt!, and keep a list of strings, which command-data gives the command that is run with the answer. It carries what the question was about, which another user's question cannot overwrite."
            "(prompt-with-data! cx \"Sure? \" \"confirmed\" (list \"no\" \"yes\") (list \"notes.txt\"))")

(define (prompt-with-data! cx label command candidates data)
  (prompt! cx label command candidates)
  (%prompt-keep! cx data))

;; Modes: what a buffer is edited as. The core keeps which are on in each buffer, and
;; looks keys up in their keymaps, so that no key waits for Scheme.

;; The modes declared, each with its description and its kind, "major", "minor" or
;; "input": for help to offer them by name.
(define %modes (hash))

(define (%define-mode name title description major)
  (%declare-mode! name title description major)
  (set! %modes
        (hash-insert %modes name (list description (if major "major" "minor")))))

;; One of the modes the core puts a session's keys in for a while.
(define (%define-input-mode name title description)
  (%declare-input-mode! name title description)
  (set! %modes (hash-insert %modes name (list description "input"))))

(%document! "define-major-mode"
            "modes"
            "name title description files"
            "Define a major mode, or replace the one of its name, with the command of its name that edits a buffer in it, which is returned. A buffer has one major mode. The title is what the status line shows. The files are patterns: a file's whole name, * and an ending, or * for whatever nothing else matches; buffers that match get the mode. Keys bound in the keymap of the mode's name apply in its buffers."
            "(define-major-mode 'ini-mode \"INI\" \"Edit this buffer as an INI file.\" (list \"*.ini\"))")

;; Who declared each language, server, debugger and grammar, for vyne health: "vyne",
;; "helix" while its catalogue loads, and "yours" for what is loaded after Vyne.
(define %origin "vyne")
(define %origins (hash))
(define (%note-origin! kind name)
  (set! %origins (hash-insert %origins (string-append kind " " name) %origin)))
;; Each major mode, newest first: its name, title and patterns of files.
(define %major-modes (list))

(define (define-major-mode given title description files)
  (define name (%name given))
  (%note-origin! "mode" name)
  (set! %major-modes
        (cons (list name title files)
              (filter (lambda (mode) (not (equal? (car mode) name))) %major-modes)))
  (%define-mode name title description #t)
  (for-each (lambda (pattern) (%declare-mode-files! pattern name)) files)
  (define-command name "modes" description (%typed-command name)
    (lambda (cx) (set-major-mode! cx name))))

(%document! "define-minor-mode"
            "modes"
            "name title description"
            "Define a minor mode, or replace the one of its name, with the command of its name that turns it on and off in a buffer, which is returned. Any number can be on in a buffer. The title is what the status line shows. Keys bound in the keymap of the mode's name apply where it is on, before those of modes turned on earlier and of the major mode."
            "(define-minor-mode 'focus-mode \"Focus\" \"Keep to the task.\")")

(define (define-minor-mode given title description)
  (define name (%name given))
  (%define-mode name title description #f)
  (define-command name "modes" description (%typed-command name)
    (lambda (cx) (toggle-minor-mode! cx name))))

(%document! "documentation-source!"
            "help"
            "mode entries"
            "Say what to show at the cursor in buffers of a major mode while a call of one of some names is typed. Each entry is a list of a name and the line to show for it, which may be empty to show nothing. An entry replaces the one of its name. In scheme-mode every documented function has one already."
            "(documentation-source! 'toml-mode (list (list \"version\" \"version: the release, as text\")))")

(define (documentation-source! mode entries)
  (for-each (lambda (entry) (%declare-hint! mode (car entry) (car (cdr entry))))
            entries))

(%document! "file-mode!"
            "modes"
            "pattern mode"
            "Edit files that match a pattern in the major mode of a name, in place of any mode given for the same pattern before. A pattern is a file's whole name, * and an ending, or *."
            "(file-mode! \"*.conf\" 'text-mode)")

(define (file-mode! pattern mode)
  (%declare-mode-files! pattern mode))

;; Each hook's name to what it runs: lists of a name and a procedure, in order.
(define %hooks (hash))

(define (%hooked hook)
  (or (hash-try-get %hooks (%name hook)) (list)))

(define (%hooked-but hook name)
  (filter (lambda (entry) (not (equal? (car entry) (%name name)))) (%hooked hook)))

(%document! "add-hook!"
            "modes"
            "hook name procedure"
            "Run a procedure, given a command's context, each time a hook runs, in place of one added to it under the same name before. Vyne runs these hooks by itself, and hook-data says what they are about. <mode>-hook: a window first shows a buffer in which the mode has been turned on. <mode>-exit-hook: the same once it has been turned off. session-started-hook: a client attaches. buffer-switched-hook: the buffer you are on has changed, whether your window shows another or you have moved to a window or popup that does. buffer-killed-hook: you have killed a buffer. diagnostics-changed-hook: what language servers or linters say is wrong has changed, in a buffer or in a file that is not open: see ask-all-diagnostics!. It runs in every attached session, once however many changes came before it was free. file-opened-hook: a window first shows a file just opened. before-save-hook: before the buffer you are in is saved by a command such as save-buffer, with its edits saved too. file-saved-hook: a buffer has been written to its file, if a window shows it, or else when one next does; a save that hooks ask for runs neither. directory-changed-hook: a directory a buffer watches has changed and a window shows the buffer: see watch-directories!. browser-visited-hook: a web address has been opened in Vyne's browser or the system's, or a page has gone to one, with hook-data giving it. debug-event-hook: a debug adapter sent an event other than output, or its session ended, with the session's number, the event's name (\"ended\" for the end) and its body as JSON (or why it ended); it runs in the session that last started, focused, asked or stopped it, or another if that one has ended: see debug-request!. The input modes minibuffer, isearch, universal-argument and completion have the two hooks of a mode, run on coming into a prompt, a search, an argument or the completions offered for a word, with the prompt's input as the buffer in a prompt, and after leaving, once no prompt or search is open. A hook of completion's runs as a command does, so keys wait for it. What a procedure does is done as a command's is; if one fails, none of that run's edits happen. status-hook sets the status line: add to it with define-status-segment!. Four more hooks follow typing: text-changed-hook, after the text you look at has changed; cursor-moved-hook, after your cursor has moved, your window has scrolled (the wheel moves no cursor) or it shows another buffer; post-command-hook, after a command you gave has finished, told the last one's name if several have; and idle-hook, once you pause. These run beside typing, which never waits for them, over the text as it was when each run began, one run of a hook at a time. Only their edits and messages are kept, the edits only if the text has not changed since, and those edits set off neither of the first two. A hook that fails three times running, takes more than two seconds or asks for anything else is turned off until it is added to again."
            "(add-hook! 'scheme-mode-hook 'greet\n  (lambda (cx) (message! cx \"Scheme\")))")

(define (add-hook! hook name procedure)
  (if (function? procedure)
      (begin
        (%declare-hook! hook)
        (%package-note! (lambda () (remove-hook! hook name)))
        (set! %hooks
              (hash-insert %hooks (%name hook)
                           (append (%hooked-but hook name)
                                   (list (list (%name name) procedure))))))
      (error "add-hook! needs a procedure for" name)))

(%document! "remove-hook!"
            "modes"
            "hook name"
            "Stop running what was added to a hook under a name. If there is nothing of that name, nothing happens."
            "(remove-hook! 'scheme-mode-hook 'greet)")

(define (remove-hook! hook name)
  (set! %hooks (hash-insert %hooks (%name hook) (%hooked-but hook name))))

(%document! "run-hooks!"
            "modes"
            "cx hook"
            "Run what has been added to a hook, in the order added. Vyne runs its own hooks by itself; this is for hooks of yours."
            "(run-hooks! cx 'my-hook)")

(define (run-hooks! cx hook)
  (for-each (lambda (entry) ((car (cdr entry)) cx)) (%hooked hook)))

(define (%run-hooks hooks context)
  (for-each (lambda (hook)
              (set! %hook-data (cdr hook))
              (run-hooks! context (car hook)))
            hooks)
  (set! %hook-data (list)))

;; What the hook of Vyne's that is running is about.
(define %hook-data (list))

(%document! "hook-data"
            "modes"
            "cx"
            "Return what the hook Vyne is running is about, as a list of strings: for buffer-switched-hook, the name of the buffer you came from, or an empty string if it has gone; for buffer-killed-hook, the buffer's name and then its file's path, or an empty string; for post-command-hook, the name of the last command run; for other hooks, an empty list. Outside a hook of Vyne's it is the empty list."
            "(hook-data cx)")

(define (hook-data cx)
  (or (%beside-data cx) %hook-data))

;; Where buffers are shown is decided here and nowhere else in Scheme.

(define %display %show-buffer!)

(%document! "display-buffer"
            "buffers"
            "cx name"
            "Show the buffer of a name where the display function puts it, which unless replaced is where the display rules say. Commands that show a buffer by name do it with this, so that one function decides for all of them. The window is chosen by the display rules: see display-rule!. A file being opened follows those rules but is not shown through this function."
            "(display-buffer cx \"*scratch*\")")

(define (display-buffer cx name)
  (if (not (null? (hash-keys->list %predicates)))
      (%matched-rules! cx (%matching-rules cx name))
      #f)
  (%display cx name))

;; Display rules: the core keeps them, so that what it shows by itself follows them.
;; The procedures of those that match by one stay here, by the rule's name.
(define %predicates (hash))

(define (%matching-rules cx name)
  (filter (lambda (rule) ((hash-get %predicates rule) cx name))
          (hash-keys->list %predicates)))

(%document! "display-rule!"
            "windows"
            "name match places size focus"
            "Declare where buffers are shown, in place of the rule of the same name, or before every other rule if there is none; the first rule that matches a buffer counts. The match is (list \"any\"), (list \"name\" name), (list \"pattern\" regular-expression), (list \"mode\" mode) or a procedure given a command's context and the buffer's name, which only display-buffer asks. The places are tried in order until one can be done: \"this-window\", \"reuse-window\" (one already showing the buffer), \"other-window\", \"split-below\" and \"split-right\"; the last three use a window already showing the buffer if there is one. Besides those, one place may be \"workspace:NAME\": the buffer is then shown in the workspace of that name, which is made if there is none, and you are taken to it; a buffer nobody asked for just then is only added to that workspace. The size says how much room a new window gets: a number is a percent of the room it divides, (list 'lines n) that many lines of text for one above or below the others, (list 'columns n) that many columns of text for one beside them, (list 'lines n 'columns m) whichever of the two fits where it is put, both for a floating popup, whose percent is of the lines, and #f the usual share. A size counted the other way from where the window is put, or in columns before a client has said how wide it is, leaves the usual share. With focus true the keyboard goes to the window."
            "(display-rule! 'help-below (list 'name \"*help*\") (list 'split-below) 30 #f)")

;; A rule's size as the core reads it.
(define (%size-written size)
  (cond
    [(not size) ""]
    [(list? size)
     (cond
       [(null? size) ""]
       [else
        (string-append (%name (car size))
                       " "
                       (number->string (car (cdr size)))
                       " "
                       (%size-written (cdr (cdr size))))])]
    [else (number->string size)]))

(define (display-rule! name match places size focus)
  (cond
    [(function? match)
     (%declare-display-rule! name "predicate" "" places (%size-written size) focus)
     (set! %predicates (hash-insert %predicates (%name name) match))]
    [else
     (%declare-display-rule! name
                             (car match)
                             (if (null? (cdr match)) "" (car (cdr match)))
                             places
                             (%size-written size)
                             focus)
     (set! %predicates (hash-remove %predicates (%name name)))]))

(%document! "remove-display-rule!"
            "windows"
            "name"
            "Remove the display rule of a name. If there is none, nothing happens."
            "(remove-display-rule! 'help-below)")

(define (remove-display-rule! name)
  (%remove-display-rule! name)
  (set! %predicates (hash-remove %predicates (%name name))))

;; The rule that is looked at last, which a rule of the same name replaces.
(display-rule! "default" (list "any") (list "this-window") #f #t)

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
  (set! %hook-data (list))
  (let ([procedure (hash-try-get %commands name)])
    (if procedure
        (begin
          (%remember-answer! name context)
          (procedure context))
        (error "the script runtime no longer has the command" name))))

;; The answers given to each command's prompts, the latest first. They outlast the
;; server only if the setting save-history is on, which the core sees to.
(define %answers (hash))

(define (%past-answers name)
  (or (hash-try-get %answers name) (list)))

(define (%first-hundred answers)
  (if (> (length answers) 100) (take answers 100) answers))

;; Takes in what an earlier run kept, behind what has been answered since. Each entry
;; is a command's name followed by its answers.
(define (%restore-answers! kept)
  (for-each
    (lambda (entry)
      (define name (car entry))
      (define now (%past-answers name))
      (define earlier
        (filter (lambda (answer) (not (member answer now))) (cdr entry)))
      (set! %answers
            (hash-insert %answers name (%first-hundred (append now earlier)))))
    kept))

(define (%forget-answers!)
  (set! %answers (hash)))

(define (%keep-answer! name answer)
  (define others
    (filter (lambda (past) (not (equal? past answer))) (%past-answers name)))
  (set! %answers
        (hash-insert %answers name (%first-hundred (cons answer others)))))

(%document! "prompt-history"
            "prompts"
            "name"
            "Return the texts kept under a name, the latest first, as a list of strings. The answers to a command's prompts are kept under the command's name; a script may keep a list of its own under any other. They outlast the server only if the setting save-history is on."
            "(prompt-history \"my-package-urls\")")

(define (prompt-history name) (%past-answers name))

(%document! "prompt-history-add!"
            "prompts"
            "cx name text"
            "Keep a text first in the list kept under a name, in the place of the same text if it was there, and have it kept between runs as the answers to prompts are. An empty text is not kept."
            "(prompt-history-add! cx \"my-package-urls\" \"https://example.com\")")

(define (prompt-history-add! cx name text)
  (unless (equal? text "")
    (%keep-answer! name text)
    (%remember! cx name text)))

(define (%remember-answer! name context)
  (define answer (prompt-answer context))
  (when (and answer (not (equal? answer "")))
    (%keep-answer! name answer)))
