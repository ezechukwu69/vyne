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
            "Return the root of the project that an absolute path is in, without a / at its end, or #f. A finder of add-project-finder! counts first. Otherwise it is the nearest directory, from the path up, that holds .git, .hg, .jj, .svn or .vyne-project, or if none does, the nearest that holds a file the project-markers setting names. Only what is on disk is looked at; nothing is run."
            "(project-root \"/home/ada/work/notes.txt\")")

(define (project-root path)
  (let loop ([finders %project-finders])
    (if (null? finders)
        (%marked-root path (%project-markers))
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

;; The projects known.

;; The most that are remembered.
(define %projects-kept 200)

(define (%project-state)
  (define chosen (setting 'project-state-directory))
  (if (equal? chosen "") (%default-state-directory) chosen))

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

(%document! "forget-project!"
            "projects"
            "root"
            "Take a project out of those known, trust its settings file no longer, and take back the settings it gave."
            "(lambda () (forget-project! \"/home/ada/work\"))")

(define (forget-project! root)
  (define wanted (%without-slash root))
  (%project-settings-drop! wanted)
  (set! %project-declined (hash-remove %project-declined wanted))
  (%distrust-settings! (%project-state) wanted)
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
  ;; What Git says of each, beside it; of the first, after what there is to say.
  (define (marked path state)
    (list path state kind))
  (define states (list-ref found 3))
  (if (null? paths)
      paths
      (cons (marked (car paths) (cond [(equal? note "") (car states)]
                                      [(equal? (car states) "") note]
                                      [else (string-append (car states) ". " note)]))
            (map marked (cdr paths) (cdr states)))))

;; The source of a prompt for a project's files or directories. The project is listed
;; the first time it is asked, beside the editor, and once for the prompt.
(define (%project-source cx root directories)
  (define listing (%new-listing!))
  (define style (symbol->string (setting 'matching-style)))
  (define git? (setting 'git-indicators))
  (lambda (input)
    (define found
      (%project-matches listing root directories input style %project-offered git?))
    (define candidates (%project-candidates found (if directories "directory" "file")))
    ;; The root itself, which RET alone then chooses.
    (if (and directories (equal? input ""))
        (cons (list "./" "" "directory") candidates)
        candidates)))

(define (%ask-project-path cx root label command directories)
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
  "Choose a project that is known, or give the path of another, and then what to do in it."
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
                    (list (list %another-project "give its path")))
            (list "project")))]
      [(equal? chosen %another-project) (%ask-another-project cx)]
      [(equal? (car data) "project")
       (define root (project-root chosen))
       (if root
           (%ask-project-command cx root)
           (message! cx (string-append chosen " is in no project")))]
      [else
       (define entry (%project-entry %project-commands chosen))
       (if entry
           ((list-ref entry 2) cx (list-ref data 1))
           (message! cx (string-append "Nothing for a project is named " chosen)))])))
(bind-key "C-x p p" "project-switch-project")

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
