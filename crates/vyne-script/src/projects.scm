;; Projects: the directory the files of one piece of work are under, what is done
;; within it, and its settings (docs/features/projects.md). Rust finds roots, lists
;; files and keeps what is known and trusted; nothing a project holds is run or
;; evaluated.

;; The procedures asked for a root before the files that mark one, each in a list
;; after its name, in the order first added.
(define %project-finders (list))

(%document! "add-project-finder!"
            "projects"
            "name procedure"
            "Find projects of a kind of your own, or replace the finder of its name. The procedure is given an absolute path and returns the root of the project it is in, an absolute path of a directory, or #f. Finders are asked in the order added, before Vyne looks for version control and markers."
            "(add-project-finder! 'homes\n  (lambda (path) (if (starts-with? path \"/srv/site/\") \"/srv/site\" #f)))")

(define (add-project-finder! name procedure)
  (unless (function? procedure)
    (error "add-project-finder! needs a procedure for" name))
  (define written (%name name))
  (define entry (list written procedure))
  (set! %project-finders
        (if (%project-entry %project-finders written)
            (map (lambda (old) (if (equal? (car old) written) entry old)) %project-finders)
            (append %project-finders (list entry)))))

;; The one of a list of lists that begins with a name, or #f.
(define (%project-entry entries name)
  (cond [(null? entries) #f]
        [(equal? (car (car entries)) name) (car entries)]
        [else (%project-entry (cdr entries) name)]))

(define (%project-markers)
  (filter (lambda (name) (not (or (equal? name "") (string-contains? name "/"))))
          (map trim (split-many (setting 'project-markers) ","))))

;; A directory's path without a / at its end, but for the root of all.
(define (%without-slash path)
  (if (and (ends-with? path "/") (not (equal? path "/")))
      (%without-slash (substring path 0 (- (string-length path) 1)))
      path))

;; The path of a name within a directory; a name that is a whole path is itself.
(define (%project-path root name)
  (cond [(starts-with? name "/") name]
        [(ends-with? root "/") (string-append root name)]
        [else (string-append root "/" name)]))

(%document! "project-root"
            "projects"
            "path"
            "Return the root of the project that an absolute path is in, without a / at its end, or #f. A finder of add-project-finder! counts first. Otherwise it is the nearest directory, from the path up, that holds .git, .hg, .jj, .svn or .vyne-project or was added with add-project!, or if none does, the nearest that holds a file the project-markers setting names. Only what is on disk is looked at; nothing is run."
            "(project-root \"/home/ada/work/notes.txt\")")

(define (project-root path)
  (let loop ([finders %project-finders])
    (if (null? finders)
        (%marked-root path (%project-markers) (%added-projects (%project-state)))
        (let ([found ((car (cdr (car finders))) path)])
          (if found (%without-slash found) (loop (cdr finders)))))))

(%document! "current-project"
            "projects"
            "cx"
            "Return the root of the project of the directory file names are asked in, as default-directory says it, or #f."
            "(current-project cx)")

(define (current-project cx)
  (project-root (default-directory cx)))

(%document! "project-name"
            "projects"
            "root"
            "Return what a project is called: the last part of its root."
            "(project-name \"/home/ada/work\")")

(define (project-name root)
  (define parts (split-many (%without-slash root) "/"))
  (define last (list-ref parts (- (length parts) 1)))
  (if (equal? last "") root last))

;; What a buffer is of: its file, or the directory it lists.
(define (%buffer-place cx name)
  (or (buffer-file cx (buffer-id cx name))
      (and (hash-try-get %dired name) name)))

(%document! "project-buffers"
            "projects"
            "cx root"
            "Return the names of the buffers whose file, or the directory they list, is in the project of this root, and not in one inside it."
            "(project-buffers cx \"/home/ada/work\")")

(define (project-buffers cx root)
  (define wanted (%without-slash root))
  (filter (lambda (name)
            (define place (%buffer-place cx name))
            (and place (equal? (project-root place) wanted)))
          (buffer-names cx)))

;; Where a program for the buffer should run.
(%document! "project-directory"
            "projects"
            "cx"
            "Return the root of the current project, or if there is none the directory of the buffer, as buffer-directory says. This is where a program run for the buffer, such as a compiler, a formatter or a debugger, should run."
            "(project-directory cx)")

(define (project-directory cx)
  (or (current-project cx) (buffer-directory cx)))

(%document! "open-projects"
            "projects"
            "cx"
            "Return the roots of the projects that have a buffer, each once, in the order of buffer-names."
            "(open-projects cx)")

(define (open-projects cx)
  (let loop ([names (buffer-names cx)] [found (list)])
    (if (null? names)
        (reverse found)
        (let* ([place (%buffer-place cx (car names))]
               [root (and place (project-root place))])
          (loop (cdr names)
                (if (and root (not (member root found))) (cons root found) found))))))

;; What is kept for projects: data, which lasts, and state, which lasts as long as
;; Vyne runs.

;; The same project is the same string.
(define (%project-key root) (%without-slash root))

(%document! "project-data"
            "projects"
            "root name"
            "Return the text kept for a project under a name, or #f. What is kept is Vyne's own, in the state directory, from one run to the next: not the project's, so nothing in it is a project's to run. Use it for what you set for a project, such as debug configurations."
            "(project-data \"/home/ada/work\" \"debug-configs\")")

(define (project-data root name)
  (%project-data (%project-state) (%project-key root) name))

(%document! "project-data-set!"
            "projects"
            "root name text"
            "Keep text for a project under a name, from one run of Vyne to the next. Neither the name nor the text holds a NUL character. Forgetting the project takes it away."
            "(project-data-set! \"/home/ada/work\" \"debug-configs\" \"run\ntest\")")

(define (project-data-set! root name text)
  (%project-data-set! (%project-state) (%project-key root) name text))

(%document! "project-data-remove!"
            "projects"
            "root name"
            "Take what is kept for a project under a name away, if anything is."
            "(project-data-remove! \"/home/ada/work\" \"debug-configs\")")

(define (project-data-remove! root name)
  (%project-data-remove! (%project-state) (%project-key root) name))

(%document! "project-data-keys"
            "projects"
            "root"
            "Return the names that text is kept under for a project, sorted."
            "(project-data-keys \"/home/ada/work\")")

(define (project-data-keys root)
  (%project-data-keys (%project-state) (%project-key root)))

;; By root, a hash of what is held for it.
(define %project-memory (hash))

(%document! "project-state"
            "projects"
            "root name"
            "Return the value held for a project under a name, or #f. Held values last as long as Vyne runs and are shared by every client of the server; use project-data for what is to be kept."
            "(project-state \"/home/ada/work\" 'adapter)")

(define (project-state root name)
  (define held (hash-try-get %project-memory (%project-key root)))
  (and held (hash-try-get held name)))

(%document! "project-state-set!"
            "projects"
            "root name value"
            "Hold any value for a project under a name while Vyne runs."
            "(project-state-set! \"/home/ada/work\" 'adapter 3)")

(define (project-state-set! root name value)
  (define key (%project-key root))
  (define held (or (hash-try-get %project-memory key) (hash)))
  (set! %project-memory (hash-insert %project-memory key (hash-insert held name value))))

(%document! "project-state-remove!"
            "projects"
            "root name"
            "Stop holding what a project has under a name."
            "(project-state-remove! \"/home/ada/work\" 'adapter)")

(define (project-state-remove! root name)
  (define key (%project-key root))
  (define held (hash-try-get %project-memory key))
  (when held
    (set! %project-memory (hash-insert %project-memory key (hash-remove held name)))))

;; The projects known.

;; The most that are remembered.
(define %projects-kept 200)

(%document! "known-projects"
            "projects"
            ""
            "Return the roots of the projects known, the one a file was opened in last first. They are kept from one run of Vyne to the next, in the directory the project-state-directory setting names."
            "(known-projects)")

(define (known-projects)
  (%kept-projects (%project-state)))

(define (%projects-but root known)
  (filter (lambda (other) (not (equal? other root))) known))

(%document! "remember-project!"
            "projects"
            "root"
            "Put a project first among those known, which holds up to 200."
            "(lambda () (remember-project! \"/home/ada/work\"))")

(define (remember-project! root)
  (define wanted (%without-slash root))
  (define known (known-projects))
  (unless (and (not (null? known)) (equal? (car known) wanted))
    (define all (cons wanted (%projects-but wanted known)))
    (%keep-projects! (%project-state)
                     (if (> (length all) %projects-kept) (take all %projects-kept) all))))

(%document! "add-project!"
            "projects"
            "path"
            "Make the directory at a whole path a project, its root as a .vyne-project file in it would, and put it first among those known. It stays one from one run of Vyne to the next until forget-project!. Return its root, without a / at its end; a path that is not a directory there is an error."
            "(lambda () (add-project! \"/home/ada/notes\"))")

(define (add-project! path)
  (define root (%add-project! (%project-state) path))
  (remember-project! root)
  root)

(%document! "forget-project!"
            "projects"
            "root"
            "Take a project out of those known, and out of those added with add-project!, trust its settings file and tools no longer, take back the settings it gave and what was kept or held for it with project-data and project-state."
            "(lambda () (forget-project! \"/home/ada/work\"))")

(define (forget-project! root)
  (define wanted (%without-slash root))
  (%project-settings-drop! wanted)
  (%project-data-drop! (%project-state) wanted)
  (set! %project-memory (hash-remove %project-memory wanted))
  (set! %project-declined (hash-remove %project-declined wanted))
  (%distrust-settings! (%project-state) wanted)
  (%trust-tools! (%project-state) wanted #f)
  (%drop-added-project! (%project-state) wanted)
  (%keep-projects! (%project-state) (%projects-but wanted (known-projects))))

;; Prompts for what is in a project. The project of a question goes with it as the
;; command's data, as the buffer the answer comes in may be of another.

;; The most files or directories offered at once.
(define %project-offered 200)

(define (%project-candidates found kind)
  (define paths (car found))
  (define all (list-ref found 1))
  (define note
    (cond [(list-ref found 2)
           "Not every file of this project is listed: there are too many"]
          [(> all (length paths))
           (string-append (number->string (length paths)) " of "
                          (number->string all) " shown")]
          [else ""]))
  ;; What there is to say, beside the first.
  (if (null? paths)
      paths
      (cons (list (car paths) note kind)
            (map (lambda (path) (list path "" kind)) (cdr paths)))))

;; The source of a prompt for a project's files or directories. The project is listed
;; the first time it is asked, beside the editor, and once for the prompt.
(define (%project-source cx root directories)
  (define listing (%new-listing!))
  (define style (symbol->string (setting 'matching-style)))
  (lambda (input)
    (define found
      (%project-matches listing root directories input style %project-offered))
    (define candidates (%project-candidates found (if directories "directory" "file")))
    ;; The root itself, which RET alone then chooses.
    (if (and directories (equal? input ""))
        (cons (list "./" "" "directory") candidates)
        candidates)))

(define (%ask-project-path cx root label command directories)
  (%prompt-mark-changes! cx root)
  (prompt-with-data! cx
                     (string-append label (project-name root) ": ")
                     command
                     (%project-source cx root directories)
                     (list root)))

(define (%ask-project-file cx root)
  (%ask-project-path cx root "Find file in " "project-find-file" #f))

(define (%ask-project-directory cx root)
  (%ask-project-path cx root "Find directory in " "project-find-dir" #t))

(define (%ask-project-buffer cx root)
  (define here (buffer-name cx))
  (define names (project-buffers cx root))
  (define others (filter (lambda (name) (not (equal? name here))) names))
  (if (null? names)
      (message! cx (string-append "No buffer is of " (project-name root)))
      (prompt-with-data!
       cx
       (string-append "Switch to buffer in " (project-name root) ": ")
       "project-switch-buffer"
       (map (lambda (name) (%buffer-annotated cx name))
            ;; The others first, so that RET alone goes to another buffer.
            (if (member here names) (append others (list here)) others))
       (list root))))

(define (%project-show-dired cx root)
  (%leave-explorer! cx)
  (%dired-show! cx root))

(define (%ask-project-kill cx root)
  (define names (project-buffers cx root))
  (if (null? names)
      (message! cx (string-append "No buffer is of " (project-name root)))
      (begin
        (prompt-with-data!
         cx
         (string-append "Kill " (number->string (length names)) " buffers of "
                        (project-name root) "? ")
         "project-kill-buffers"
         ;; Refusing comes first, so that RET alone kills nothing.
         (list "no" (list "yes" "those with unsaved changes are kept" "" ""
                          (string-join names "\n")))
         (list root))
        (set-history-order! cx #f))))

(define (%project-kill cx root)
  (define unsaved 0)
  (for-each (lambda (name)
              (define id (buffer-id cx name))
              (if (and (buffer-file cx id) (buffer-modified? cx id))
                  (set! unsaved (+ unsaved 1))
                  (kill-buffer! cx id)))
            (project-buffers cx root))
  (when (> unsaved 0)
    (message! cx (string-append "Kept " (number->string unsaved)
                                " with unsaved changes"))))

;; What switching to a project offers to do there: lists of a name, a description and
;; a procedure given a command's context and the root.
(define %project-commands (list))

(%document! "define-project-command!"
            "projects"
            "name description procedure"
            "Add something to offer once a project is chosen with project-switch-project, or replace what has its name. The procedure is given the command's context and the project's root. It may ask, open files and do what other commands do."
            "(define-project-command! 'readme \"Open the project's README.md.\"\n  (lambda (cx root) (open-file! cx (string-append root \"/README.md\"))))")

(define (define-project-command! name description procedure)
  (unless (function? procedure)
    (error "define-project-command! needs a procedure for" name))
  (define written (%name name))
  (define entry (list written description procedure))
  (set! %project-commands
        (if (%project-entry %project-commands written)
            (map (lambda (old) (if (equal? (car old) written) entry old)) %project-commands)
            (append %project-commands (list entry)))))

(define-project-command! "find-file" "Open a file of the project." %ask-project-file)
(define-project-command! "find-directory" "List a directory of the project."
  %ask-project-directory)
(define-project-command! "switch-buffer" "Show a buffer of the project."
  %ask-project-buffer)
(define-project-command! "dired" "List the project's root." %project-show-dired)
(define-project-command! "kill-buffers" "Close the project's buffers." %ask-project-kill)

;; Runs a procedure on the root of the current project, or says there is none.
(define (%in-project cx procedure)
  (define root (current-project cx))
  (if root
      (procedure cx root)
      (message! cx (string-append (default-directory cx) " is in no project"))))

(define-command "project-find-file" "projects"
  "Open a file of the current project, chosen from all that its .gitignore files do not leave out."
  "C-x p f C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [chosen (%dired-wanted? cx)
              (%leave-explorer! cx)
              (open-file! cx (%project-path (car (command-data cx)) chosen))]
      [else (%in-project cx %ask-project-file)])))
(bind-key "C-x p f" "project-find-file")

(define-command "project-find-dir" "projects"
  "List a directory chosen from those of the current project."
  "C-x p d C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (%project-show-dired cx (%project-path (car (command-data cx))
                                               (if (equal? chosen "./") "" chosen)))
        (%in-project cx %ask-project-directory))))
(bind-key "C-x p d" "project-find-dir")

(define-command "project-switch-buffer" "projects"
  "Show a buffer chosen from those of the current project."
  "C-x p b C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (display-buffer cx chosen)
        (%in-project cx %ask-project-buffer))))
(bind-key "C-x p b" "project-switch-buffer")

(define-command "project-dired" "projects"
  "List the root of the current project."
  "C-x p D"
  (lambda (cx) (%in-project cx %project-show-dired)))
(bind-key "C-x p D" "project-dired")

(define-command "project-kill-buffers" "projects"
  "Close every buffer of the current project but those with unsaved changes, once you agree."
  "C-x p k C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [(not chosen) (%in-project cx %ask-project-kill)]
      [(equal? chosen "yes") (%project-kill cx (car (command-data cx)))]
      [else #f])))
(bind-key "C-x p k" "project-kill-buffers")

;; Commands that run a program in the project's root.

;; The project the question being asked is about, as the answer comes in a command's
;; run where prompt-text! gives no data.
(define %project-run-root #f)

;; Set by compile.scm, which is loaded later: the command of the last compilation, or
;; #f, and a way to run a command line in a directory.
(define %project-last-command (lambda () #f))
(define %project-run! (lambda (cx command directory) #f))

(define (%ask-project-run cx root compile)
  (set! %project-run-root root)
  (define last (and compile (%project-last-command)))
  (prompt-text! cx
                (string-append (if compile "Compile in " "Run in ") (project-name root) ": ")
                "project-run-command"
                (cond [last last] [compile "make -k"] [else ""])))

(define-command "project-run-command" "projects"
  "Run a command line, by the compile-shell, in the root of the current project, with its output shown as a compilation's: M-x recompile runs it again."
  "C-x p ! C-g"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (cond
      [(not answer) (%in-project cx (lambda (cx root) (%ask-project-run cx root #f)))]
      [(equal? (trim answer) "") (message! cx "No command given")]
      [else (%project-run! cx answer (or %project-run-root (project-directory cx)))])))
(bind-key "C-x p !" "project-run-command")

;; What is done in a project by a command another part of Vyne gives: the first of
;; some names that is there. The project's root is listed first, so that what is run
;; takes it as its directory (see default-directory).
(define (%project-via cx root names missing)
  (define there (command-names cx))
  (define found (filter (lambda (name) (member name there)) names))
  (cond
    [(null? found) (message! cx missing)]
    [else (%project-show-dired cx root)
          (run-command! cx (car found))]))

;; A shell in a window of its own: the user's, as $SHELL names it, else sh. Each is in a
;; buffer of its own, named *terminal*, *terminal<2>* and so on.
(define-major-mode "terminal-mode" "Terminal"
  "Show this buffer as a terminal." (list "*terminal*" "*>*"))
(define (%terminal-name cx n)
  (define name (if (= n 1) "*terminal*" (string-append "*terminal<" (to-string n) ">*")))
  (if (buffer-id cx name) (%terminal-name cx (+ n 1)) name))

;; The buffers that hold terminals, for their row of keys (status.scm).
(define %terminal-names (list))

(%document! "%terminal-started!"
            "internal"
            "name"
            "Note that the buffer of a name holds a terminal, for its row of keys."
            "(%terminal-started! \"*terminal*\")")

(define (%terminal-started! name)
  (unless (member name %terminal-names) (set! %terminal-names (cons name %terminal-names))))

(define (%start-terminal! cx directory)
  (define name (%terminal-name cx 1))
  (%terminal-started! name)
  (start-terminal! cx name (list "sh" "-c" "exec \"${SHELL:-/bin/sh}\"") directory "")
  (display-buffer cx name))

(define-command "terminal" "processes"
  "Start a shell in a terminal window, in the directory file names are asked in. Every key goes to the program but C-]: C-] C-] sends it, C-] [ is copy mode (move a cursor as in Vim: h j k l, w b e, 0 ^ $, gg G, H M L, C-u C-d C-b C-f and a count; v and V select, y copies, / ? n N search, q leaves), C-] 1 to 3 answer a question about a port, C-] k ends the program, C-] C-y pastes the latest kill, and any other key after it is an editor key."
  "M-x t e r m i n a l RET"
  (lambda (cx) (%start-terminal! cx (default-directory cx))))

(define-command "terminal-yank" "processes"
  "Give the program in this terminal the latest kill as a paste, taking first what the system's clipboard holds, as yank does."
  "M-x t e r m i n a l - y a n k RET"
  (lambda (cx)
    (define kill (kill-ring-ref cx 0))
    ;; Elsewhere there is no program to give it to.
    (when (and kill (process-running? cx (buffer-name cx)))
      (send-to-process! cx (buffer-name cx) (car kill) #f))))

(define-command "terminal-previous-prompt" "processes"
  "Scroll this terminal's view to the previous shell prompt, as marked by the shell with OSC 133 (see the terminal's page for which shells do). C-] p; in copy mode `[[` moves the copy cursor there."
  "M-x t e r m i n a l - p r e v i o u s - p r o m p t RET"
  (lambda (cx) (terminal-jump-prompt! cx (buffer-name cx) #f)))

(define-command "terminal-next-prompt" "processes"
  "Scroll this terminal's view to the next shell prompt, or to the live screen past the last; C-] n; in copy mode `]]`."
  "M-x t e r m i n a l - n e x t - p r o m p t RET"
  (lambda (cx) (terminal-jump-prompt! cx (buffer-name cx) #t)))

;; C-] C-y in a terminal runs it (the core's terminal keys).
(command-reads-clipboard! "terminal-yank")

(define (%project-shell cx root)
  (%start-terminal! cx root))

(define (%project-search cx root)
  (%project-via cx root (list "project-search" "search-project")
                "Searching a project is not there yet"))

(define (%project-vc cx root)
  (%project-via cx root (list "vc-dir" "git-status" "vc-status")
                "Version control status is not there yet"))

(define-project-command! "run-command" "Run a command line in the project's root."
  (lambda (cx root) (%ask-project-run cx root #f)))
(define-project-command! "compile" "Compile in the project's root."
  (lambda (cx root) (%ask-project-run cx root #t)))
(define-project-command! "shell" "Start a terminal in the project's root." %project-shell)
(define-project-command! "search" "Search the project's files." %project-search)
(define-project-command! "vc-status" "Show the project's version control status."
  %project-vc)

(define-command "project-shell" "projects"
  "Start a terminal in the root of the current project."
  "C-x p s"
  (lambda (cx) (%in-project cx %project-shell)))
(bind-key "C-x p s" "project-shell")

(define-command "project-find-regexp" "projects"
  "Search the files of the current project, once the search of projects is there."
  "M-x p r o j e c t - f i n d - r e g e x p RET"
  (lambda (cx) (%in-project cx %project-search)))

(define-command "project-vc-dir" "projects"
  "Show the version control status of the current project, once Vyne has it."
  "C-x p v"
  (lambda (cx) (%in-project cx %project-vc)))
(bind-key "C-x p v" "project-vc-dir")

;; The same file in another worktree of the repository, or another known project
;; (docs/site/projects.md). The roots with the file are offered: worktrees first.
(define (%matching-roots cx root)
  (define trees
    (filter (lambda (tree) (equal? (list-ref tree 2) ""))
            (with-handler (lambda (failure) (list)) (vc-git-worktree-paths root))))
  (define named
    (append
     (map (lambda (tree)
            (list (%without-slash (car tree))
                  (if (equal? (cadr tree) "") "worktree, detached" (string-append "worktree, " (cadr tree)))))
          trees)
     (map (lambda (project) (list project (project-name project))) (known-projects))))
  ;; A root that is in both lists is shown once, as a worktree.
  (let loop ([rest named] [seen (list root)] [kept (list)])
    (cond [(null? rest) (reverse kept)]
          [(member (car (car rest)) seen) (loop (cdr rest) seen kept)]
          [else (loop (cdr rest) (cons (car (car rest)) seen) (cons (car rest) kept))])))

(define-command "project-find-matching-file" "projects"
  "Open this buffer's file as it is in another worktree of its repository or another known project, chosen from those that have it: its path from the root, at the same line if the file has it."
  "C-x p m C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (define data (command-data cx))
    (define path (buffer-path cx))
    (define root (current-project cx))
    (cond
      [chosen
       (define target (%project-path chosen (car data)))
       (cond
         [(%file-there? target)
          (open-file! cx target)
          (show-at-line! cx (string->number (cadr data)))]
         [else (message! cx (string-append target " is not there"))])]
      [(not (and path root (starts-with? path (string-append root "/"))))
       (message! cx "This buffer is not a file of a project")]
      [else
       (define relative (substring path (+ 1 (string-length root)) (string-length path)))
       (define line
         (+ 1 (line-at cx (cadr (list-ref (selections cx) (primary-selection cx))))))
       (define roots
         (filter (lambda (entry) (%file-there? (%project-path (car entry) relative)))
                 (%matching-roots cx root)))
       (if (null? roots)
           (message! cx (string-append "No other worktree or project has " relative))
           (prompt-with-data! cx (string-append "Open " relative " in: ")
                              "project-find-matching-file" roots
                              (list relative (number->string line))))])))
(bind-key "C-x p m" "project-find-matching-file")

(define (%known-candidates known)
  (map (lambda (root) (list root (project-name root) "directory")) known))

;; What stands among the known projects for one that is not.
(define %another-project "(another directory)")

(define (%ask-another-project cx)
  (prompt-file! cx "Project of: " "project-switch-project" (default-directory cx))
  (%prompt-keep! cx (list "project")))

(define (%ask-project-command cx root)
  (remember-project! root)
  (prompt-with-data!
   cx
   (string-append "In " (project-name root) ": ")
   "project-switch-project"
   (map (lambda (entry) (list (car entry) (list-ref entry 1))) %project-commands)
   (list "command" root)))

(define-command "project-switch-project" "projects"
  "Choose a project that is known, or give the path of another, and then what to do in it, in the project's own workspace, made the first time; ssh:user@host or remote:NAME opens the home on that machine, in a workspace of that machine's."
  "C-x p p C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not chosen)
       (define known (known-projects))
       (if (null? known)
           (%ask-another-project cx)
           (prompt-with-data!
            cx "Switch to project: " "project-switch-project"
            (append (%known-candidates known)
                    (%remote-candidates)
                    (list (list %another-project "give its path")))
            (list "project")))]
      [(equal? chosen %another-project) (%ask-another-project cx)]
      ;; A machine, typed as ssh:user@host or chosen as remote:NAME: its home there.
      [(and (equal? (car data) "project") (%open-place-typed! cx chosen)) #t]
      [(equal? (car data) "project")
       (define root (project-root chosen))
       (if root
           (%ask-project-command cx root)
           (message! cx (string-append chosen " is in no project")))]
      [else
       (define entry (%project-entry %project-commands chosen))
       (if entry
           (begin
             ;; In the project's own workspace, made the first time.
             (%workspace-for! cx (project-name (list-ref data 1)) (list-ref data 1))
             ((list-ref entry 2) cx (list-ref data 1)))
           (message! cx (string-append "Nothing for a project is named " chosen)))])))
(bind-key "C-x p p" "project-switch-project")

(define-command "project-add" "projects"
  "Make a directory a project, even one with no version control or marker in it, and keep it among those known."
  "C-x p a C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (message! cx (string-append "Added project " (add-project! chosen)))
        (prompt-file! cx "Add project: " "project-add"
                      (default-directory cx)))))
(bind-key "C-x p a" "project-add")

(define-command "project-forget-project" "projects"
  "Take a project out of those known, and trust its settings file no longer."
  "M-x p r o j e c t - f o r g e t - p r o j e c t RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (begin
          (forget-project! chosen)
          (message! cx (string-append "Forgot " chosen)))
        (let ([known (known-projects)])
          (if (null? known)
              (message! cx "No project is known yet: open a file of one")
              (prompt! cx "Forget project: " "project-forget-project"
                       (%known-candidates known)))))))

;; A project's settings: .vyne-settings in its root, which is data. It is applied
;; only while it holds what you have agreed to.

;; By root, what the settings applied were read from, and their names.
(define %project-applied (hash))
;; By root, what a settings file held that has been asked about and not agreed to, so
;; that it is asked about once while Vyne runs.
(define %project-declined (hash))

(define (%project-settings-drop! root)
  (define applied (hash-try-get %project-applied root))
  (when applied
    (for-each (lambda (name) (unset-setting-for! (list "under" root) name))
              (list-ref applied 1))
    (set! %project-applied (hash-remove %project-applied root))))

;; Whether a setting could be given for the project, saying why not.
(define (%project-set! cx root name value)
  (with-handler
    (lambda (failure)
      (message! cx (string-append ".vyne-settings: " (to-string failure)))
      #f)
    (begin (set-setting-for! (list "under" root) name value) #t)))

(define (%project-settings-apply! cx root held)
  (%project-settings-drop! root)
  (with-handler
    (lambda (failure)
      (message! cx (string-append root "/.vyne-settings: " (to-string failure))))
    (let loop ([left (%read-settings held)] [names (list)])
      (cond
        [(null? left)
         (set! %project-applied (hash-insert %project-applied root (list held names)))]
        [else
         (define name (car (car left)))
         (define set (%project-set! cx root name (list-ref (car left) 1)))
         (loop (cdr left) (if set (cons name names) names))]))))

(define (%ask-project-settings cx root held)
  (set! %project-declined (hash-insert %project-declined root held))
  ;; The whole path goes beside the file's text, as a question that long is cut off.
  (define shown (string-append (%project-path root ".vyne-settings") "\n\n" held))
  (prompt-with-data!
   cx
   (string-append "Apply the settings of the project " (project-name root) "? ")
   "project-reload-settings"
   ;; Refusing comes first, so that RET alone changes nothing.
   (list (list "no" "leave settings as they are" "" "" shown)
         (list "show" "open the file" "" "" shown)
         (list "yes" "now, and for as long as it holds this" "" "" shown))
   (list root held))
  (set-history-order! cx #f))

;; Brings the settings of a project to what its file holds, asking first unless that
;; has been agreed to. When again is true, what was declined is asked about again.
(define (%project-check-settings! cx root again)
  (define held (%project-settings-text root))
  (define applied (hash-try-get %project-applied root))
  (cond
    [(not held) (%project-settings-drop! root)]
    [(and applied (equal? (car applied) held)) #f]
    [(%settings-trusted? (%project-state) root held)
     (%project-settings-apply! cx root held)]
    [else
     (%project-settings-drop! root)
     (when (or again (not (equal? (hash-try-get %project-declined root) held)))
       (%ask-project-settings cx root held))]))

(define (%project-settings-answered cx answer root held)
  (cond
    [(equal? answer "yes")
     (set! %project-declined (hash-remove %project-declined root))
     (%project-settings-apply! cx root held)
     (%trust-settings! (%project-state) root held)]
    [(equal? answer "show") (open-file! cx (%project-path root ".vyne-settings"))]
    [else #f]))

(define-command "project-reload-settings" "projects"
  "Read the current project's .vyne-settings file again, asking before applying one you have not agreed to."
  "M-x p r o j e c t - r e l o a d - s e t t i n g s RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (let ([data (command-data cx)])
          (%project-settings-answered cx chosen (car data) (list-ref data 1)))
        (%in-project cx
                     (lambda (cx root)
                       (if (%project-settings-text root)
                           (%project-check-settings! cx root #t)
                           (begin
                             (%project-settings-drop! root)
                             (message! cx (string-append root " has no .vyne-settings")))))))))

;; Running what a project configures, such as a command in its launch file, needs the
;; project to have been trusted, once for each root.
(define (%project-tools-trusted? root)
  (%tools-trusted? (%project-state) root))

;; Asks, with no answer first, then runs command with the root, then data, as its data.
(define (%ask-project-trust cx root command data shown)
  (prompt-with-data!
   cx
   (string-append "Trust the project " (project-name root) " to run what it configures? ")
   command
   (list (list "no" "run nothing" "" "" shown)
         (list "yes" "now, and until project-revoke-trust" "" "" shown))
   data)
  (set-history-order! cx #f))

(define-command "project-revoke-trust" "projects"
  "Stop trusting the current project to run what it configures, so that the next time asks again."
  "M-x p r o j e c t - r e v o k e - t r u s t RET"
  (lambda (cx)
    ;; The directory a configuration's file is read from, which need not be a project.
    (define root (project-directory cx))
    (if (%project-tools-trusted? root)
        (begin
          (%trust-tools! (%project-state) root #f)
          (message! cx (string-append "No longer trusted: " root)))
        (message! cx (string-append root " was not trusted")))))

;; A file opened makes its project known, and brings its settings.
(define (%project-file-opened cx)
  (define file (buffer-file cx (buffer-id cx (buffer-name cx))))
  (when file
    ;; What fails here is said, and does not undo what other hooks do.
    (with-handler
      (lambda (failure) (message! cx (string-append "Projects: " (to-string failure))))
      (define root (project-root file))
      (when root
        (%project-check-settings! cx root #f)
        (remember-project! root)))))

(add-hook! "file-opened-hook" "projects" %project-file-opened)
