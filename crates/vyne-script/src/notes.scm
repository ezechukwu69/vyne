;; Notes: a folder of Markdown files linked by [[wiki links]], as Obsidian and Org-roam link
;; them. Rust keeps the index of the folder (notes.rs, vyne-core/src/notes.rs); this says
;; which commands ask for it and show it. See docs/decisions/0034-markdown-notes.md and
;; docs/site/notes.md.

(define-setting 'notes-directory "")
(document-setting! 'notes-directory
  "The folder of your notes, a full path or one beginning with ~/. Empty means ~/notes. It holds plain Markdown files, in folders too; folders whose names begin with a dot are left out. It is yours to put under version control: Vyne keeps the index of it in its own state and writes nothing into it but the notes you make.")

(%document! "%notes-folder"
            "internal"
            "setting"
            "Return the whole path of the folder a notes-directory setting names, or an empty string if it names none."
            "(%notes-folder \"~/notes\")")
(define (%notes-root) (%notes-folder (setting 'notes-directory)))

;; Rust's functions of the notes index, in the order notes.rs registers them.
(%document! "%notes-refresh!"
            "internal"
            "root age"
            "Walk the notes folder and read again the notes that changed, unless that was done within age seconds, and return how many notes there are. The first call of a run reads the index kept in the state directory, or builds it. Call it in a task."
            "(lambda () (%notes-refresh! \"/home/ada/notes\" 2))")
(%document! "%notes-rebuild!"
            "internal"
            "root"
            "Throw the index of a notes folder away, in memory and in the state directory, build it again from the files and return how many notes there are. Call it in a task."
            "(lambda () (%notes-rebuild! \"/home/ada/notes\"))")
(%document! "%notes-candidates"
            "internal"
            "root typed"
            "Return the notes of a folder for a prompt whose title or alias holds every word typed: a list of it and the path within the folder, for each, and last the name typed, as a new note, if no note has it."
            "(%notes-candidates \"/home/ada/notes\" \"pla\")")
(%document! "%notes-pick"
            "internal"
            "root answer"
            "Return the path within the folder of the note that an answer of the prompt of %notes-candidates names, or an empty string if it names none."
            "(%notes-pick \"/home/ada/notes\" \"Plan\")")
(%document! "%notes-find"
            "internal"
            "root name"
            "Return the whole path of the note a link's name stands for (its file's name, a path in the folder, or an alias, capitals not counting), or an empty string. A name not found is looked for again after the folder is walked."
            "(%notes-find \"/home/ada/notes\" \"Plan\")")
(%document! "%notes-make!"
            "internal"
            "root name"
            "Make the note of a name in the folder, with # and the name as its first line, unless there is one, and return its whole path. A name that is not one a note can have, such as one with .. in it, is an error."
            "(%notes-make! \"/tmp/vyne-notes-example\" \"Plan\")")
(%document! "%notes-relative"
            "internal"
            "root path"
            "Return a Markdown file's path within a notes folder, or an empty string if it is not in it."
            "(%notes-relative \"/home/ada/notes\" \"/home/ada/notes/Plan.md\")")
(%document! "%notes-link-at"
            "internal"
            "line column"
            "Return what a line links to at a column, in bytes: the list wiki, the note named and its heading (empty for none), or file, the path as written and the heading, for [text](file.md); an empty list if there is no link there."
            "(%notes-link-at \"see [[Plan]]\" 6)")
(%document! "%notes-backlinks"
            "internal"
            "root path width"
            "Return the notes that link to a note, each as the path, the title, the line counted from one, and the words about the link in the line that links, at most width characters: what is before it, the words it shows and what is after, with … where the line is cut."
            "(%notes-backlinks \"/home/ada/notes\" \"Plan.md\" 30)")
(%document! "%notes-heading-line"
            "internal"
            "root path heading"
            "Return the line, counted from zero, of a heading of a note, or -1 if it has none of the name."
            "(%notes-heading-line \"/home/ada/notes\" \"Plan.md\" \"Goals\")")
(%document! "%notes-link-name"
            "internal"
            "root path"
            "Return what a link to a note is written with: its file's name, or its path in the folder if another note has the name."
            "(%notes-link-name \"/home/ada/notes\" \"Plan.md\")")
(%document! "%notes-title"
            "internal"
            "root path"
            "Return the title of a note, or an empty string if the index has none of the path."
            "(%notes-title \"/home/ada/notes\" \"Plan.md\")")
(%document! "%notes-bytes"
            "internal"
            "text"
            "Return how many bytes a text takes, which positions in a buffer count."
            "(%notes-bytes \"é\")")
(%document! "%notes-join"
            "internal"
            "directory link"
            "Return the whole path of the file a link names from a directory, with . and .. worked out, or an empty string if there is no such file."
            "(%notes-join \"/home/ada/notes\" \"../other.md\")")

(%document! "%notes-watch!"
            "internal"
            "root"
            "Follow the notes folder, so that notes changed by other programs are read into the index at once, and stop following another; return whether the folder is followed. A folder that is followed already is left alone."
            "(%notes-watch! \"/home/ada/notes\")")
(%document! "%notes-take-changed!"
            "internal"
            "root"
            "Return whether the following of the folder root has brought its index up to date since this was last called for it."
            "(%notes-take-changed! \"/home/ada/notes\")")

(define %notes-no-folder "notes-directory must be a full path or begin with ~/")

;;; Asking for a note.

;;; Following the folder. A hidden surface's timer sees each second whether the files of the
;;; folder changed, which Rust follows, and shows what depends on the index again.

(define %notes-watch-name "*notes-watch*")
(define %notes-watching #f)

(define-component "notes-watch"
  (lambda (state) (text ""))
  (lambda (state event)
    (when (equal? (ui-event-name event) "tick")
      (%notes-tick! (ui-event-context)))
    state)
  (hash))

;; Follows the folder the setting names, or stops following another, and, if files
;; changed, shows the backlinks as the index now has them.
(define (%notes-tick! cx)
  (define root (%notes-root))
  (when (and (not (equal? root "")) (%notes-watch! root) (%notes-take-changed! root))
    (%notes-redraw! cx)))

(define (%notes-redraw! cx)
  (when (and %notes-backlinks-of (buffer-id cx %notes-backlinks-name))
    (%notes-backlinks-fill! cx (%notes-root) %notes-backlinks-of)))

;; Starts following the folder, once, when notes are first used.
(define (%notes-follow-folder! cx)
  (%notes-watch! (%notes-root))
  (unless %notes-watching
    (set! %notes-watching #t)
    (ui-open-hidden! cx "notes-watch" %notes-watch-name)
    (ui-every-hidden! cx %notes-watch-name 1 "tick")))

;; Asks which note, a prompt whose candidates are every note by its title and aliases,
;; found by a task, which brings the index up to date first.
;; A name that is none of the notes' is offered last, to make the note of it.
(define (%notes-ask cx label command)
  (define root (%notes-root))
  (unless (equal? root "") (%notes-follow-folder! cx))
  (if (equal? root "")
      (message! cx %notes-no-folder)
      (prompt! cx label command
               (lambda (input)
                 (%notes-refresh! root 2)
                 (%notes-candidates root input)))))

;; Opens the note an answer names, making it if the answer names none.
(define (%notes-open-answer! cx root answer)
  (with-handler
   (lambda (failure) (message! cx (to-string failure)))
   (let ([within (%notes-pick root answer)])
     (if (equal? within "")
         (let ([found (%notes-find root answer)])
           (if (equal? found "")
               (begin (open-file! cx (%notes-make! root answer))
                      (message! cx (string-append "Made the note " (trim answer))))
               (open-file! cx found)))
         (open-file! cx (string-append root "/" within))))))

(define-command "notes-find" "notes"
  "Choose a note by its title or alias to open it; a name that is no note's makes the note, with its name as its first line."
  "C-c n f"
  (lambda (cx) (%notes-ask cx "Note: " "%notes-found")))
(bind-key "C-c n f" "notes-find")

(define-command "%notes-found" "notes" "Open the note chosen, or make the one named."
  "M-x % n o t e s - f o u n d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (when (and answer (not (equal? (trim answer) "")))
      (%notes-open-answer! cx (%notes-root) answer))))

;;; Links.

;; Where the link being completed goes: the number of the buffer and the position
;; between the brackets, or #f.
(define %notes-pending #f)

(define (%notes-head cx)
  (car (cdr (list-ref (selections cx) (primary-selection cx)))))

;; Writes the link to a note at the cursor, or completes the [[ ]] typed there.
(define (%notes-write-link! cx name)
  (define head (%notes-head cx))
  (define pending %notes-pending)
  (define here (buffer-id cx (buffer-name cx)))
  (set! %notes-pending #f)
  (define size (buffer-size cx))
  (define at (and pending (equal? (car pending) here) (cadr pending)))
  (if (and at (>= at 2) (<= (+ at 2) size)
           (equal? (buffer-substring cx (- at 2) at) "[[")
           (equal? (buffer-substring cx at (+ at 2)) "]]"))
      (let ([end (+ at (%notes-bytes name) 2)])
        (replace! cx at at name)
        (select! cx (list (list end end)) 0))
      (let ([end (+ head (%notes-bytes name) 4)])
        (replace! cx head head (string-append "[[" name "]]"))
        (select! cx (list (list end end)) 0))))

(define-command "%notes-linked" "notes" "Write the link to the note chosen."
  "M-x % n o t e s - l i n k e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (%notes-root))
    (when (and answer (not (equal? (trim answer) "")))
      (with-handler
       (lambda (failure) (message! cx (to-string failure)))
       (let ([within (%notes-pick root answer)])
         (if (equal? within "")
             (let ([found (%notes-find root answer)])
               (when (equal? found "")
                 (%notes-make! root answer)
                 (message! cx (string-append "Made the note " (trim answer))))
               (%notes-write-link! cx (trim answer)))
             (%notes-write-link! cx (%notes-link-name root within))))))))

(define-command "notes-insert-link" "notes"
  "Choose a note, or name a new one, and write a [[link]] to it at the cursor."
  "C-c n l"
  (lambda (cx)
    (set! %notes-pending #f)
    (%notes-ask cx "Link to note: " "%notes-linked")))
(bind-key "C-c n l" "notes-insert-link")

;; The text of the line the cursor is on before it and after it.
(define (%notes-around cx head)
  (define line (line-at cx head))
  (list (buffer-substring cx (line-start cx line) head)
        (buffer-substring cx head (line-end cx line))))

(define (%notes-pairs? cx)
  (string-contains? (buffer-setting cx 'auto-pairs) "[]"))

(define-command "notes-bracket" "notes"
  "Type [ as usual; typing a second one, making [[, asks which note to link to and completes the link."
  "M-x n o t e s - b r a c k e t RET"
  (lambda (cx)
    (define chosen (list-ref (selections cx) (primary-selection cx)))
    (define from (min (car chosen) (cadr chosen)))
    (define to (max (car chosen) (cadr chosen)))
    (define head (%notes-head cx))
    (define around (%notes-around cx head))
    (define before (car around))
    (define after (cadr around))
    (cond
      ;; Around what is selected.
      [(not (= from to))
       (replace! cx from from "[")
       (replace! cx to to "]")]
      ;; The second [, which is a link to ask the note of.
      [(and (ends-with? before "[") (not (ends-with? before "\\[")))
       (replace! cx head head (if (starts-with? after "]") "[]" "[]]"))
       (select! cx (list (list (+ head 1) (+ head 1))) 0)
       (set! %notes-pending (list (buffer-id cx (buffer-name cx)) (+ head 1)))
       (%notes-ask cx "Link to note: " "%notes-linked")]
      [(and (%notes-pairs? cx)
            (or (equal? after "") (member (substring after 0 1) (list " " ")" "]" "}"))))
       (replace! cx head head "[]")
       (select! cx (list (list (+ head 1) (+ head 1))) 0)]
      [else
       (replace! cx head head "[")])))
(bind-key-in "markdown-mode" "[" "notes-bracket")

;;; Following links.

;; What is linked where the cursor is: the result of %notes-link-at.
(define (%notes-link-here cx)
  (define head (%notes-head cx))
  (define line (line-at cx head))
  (define start (line-start cx line))
  (%notes-link-at (buffer-substring cx start (line-end cx line)) (- head start)))

;; Goes to a line of the note shown, by a heading's name: said if it has none.
(define (%notes-show-heading! cx root path heading)
  (unless (equal? heading "")
    (define line (%notes-heading-line root (%notes-relative root path) heading))
    (if (>= line 0)
        (show-at-line! cx line)
        (message! cx (string-append "No heading " heading)))))

(define (%notes-follow-wiki! cx root target heading)
  (define path
    (cond
      [(equal? target "") (buffer-path cx)]
      [else
       (define found (%notes-find root target))
       (cond
         [(equal? found "")
          (message! cx (string-append "Made the note " target))
          (%notes-make! root target)]
         [else found])]))
  (when path
    (unless (equal? target "") (open-file! cx path))
    (%notes-show-heading! cx root path heading)))

(define (%notes-follow-file! cx target heading)
  (define path (%notes-join (or (buffer-directory cx) "/") target))
  (cond
    [(equal? path "") (message! cx (string-append "No such file: " target))]
    [else
     (open-file! cx path)
     (let ([root (%notes-root)])
       (unless (or (equal? root "") (equal? (%notes-relative root path) ""))
         (%notes-show-heading! cx root path heading)))]))

(define (%notes-follow! cx)
  (define root (%notes-root))
  (unless (equal? root "") (%notes-follow-folder! cx))
  (define found (%notes-link-here cx))
  (cond
    [(null? found) (message! cx "No note link here")]
    [(equal? root "") (message! cx %notes-no-folder)]
    [else
     (with-handler
      (lambda (failure) (message! cx (to-string failure)))
      (if (equal? (car found) "wiki")
          (%notes-follow-wiki! cx root (cadr found) (caddr found))
          (%notes-follow-file! cx (cadr found) (caddr found))))]))

(define-command "notes-follow" "notes"
  "Open the note the `[[link]]` at the cursor names, at its heading if it names one, and make the note if there is none; a `[text](file.md)` link opens that file."
  "M-x n o t e s - f o l l o w RET"
  (lambda (cx) (%notes-follow! cx)))
(bind-key-in "markdown-mode" "C-c C-o" "notes-follow")

(define-command "notes-enter" "notes"
  "In a Markdown buffer drawn as it reads, follow the link at the cursor as notes-follow does, and else break the line."
  "RET"
  (lambda (cx)
    (if (and (equal? (buffer-setting cx 'markdown-live) #t)
             (not (null? (%notes-link-here cx))))
        (%notes-follow! cx)
        (run-command! cx "newline"))))
(bind-key-in "markdown-mode" "RET" "notes-enter")

;;; Backlinks.

(define %notes-backlinks-name "*backlinks*")
(define %notes-backlinks-model "backlinks")
;; The rows last shown, each a list of the path, the title, the line and the text, and the
;; path of the note they are for.
(define %notes-backlinks-rows (list))
(define %notes-backlinks-of #f)

(define-major-mode "backlinks-mode" "Backlinks"
  "Show this buffer as the list of the notes that link to the note beside it."
  (list %notes-backlinks-name))

(display-rule! 'backlinks (list "name" %notes-backlinks-name) (list "panel-right") (list "columns" 44) #t)
(set-setting-for! (list 'mode 'backlinks-mode) 'line-numbers 'off)

(define-component "backlinks"
  (lambda (state)
    (define count (hash-ref state 'count))
    (framed
     (list 'border 'none 'padding 1)
     (text (hash-ref state 'title) 'face 'ui-heading)
     (text (string-append (number->string count) (if (= count 1) " note links here" " notes link here"))
           'face 'ui-muted)
     (ui-table %notes-backlinks-model (list "Note" "Link")
               'label "Backlinks"
               'rows (max 1 (min 24 count))
               'on-activate "notes-backlink-open"
               'focus #t)
     (row (list 'gap 1)
          (text (%ui-keycaps "RET")) (text "open" 'face 'ui-muted)
          (text (%ui-keycaps "q")) (text "close" 'face 'ui-muted))))
  #f
  (hash 'title "" 'count 0))

;; Shows the notes that link to a note, by its path in the folder.
(define (%notes-backlinks-fill! cx root path)
  (define rows (%notes-backlinks root path 36))
  (set! %notes-backlinks-rows rows)
  (set! %notes-backlinks-of path)
  (ui-set-state! cx %notes-backlinks-name
                 (hash 'title (let ([title (%notes-title root path)])
                                (if (equal? title "") path title))
                       'count (length rows)))
  (ui-model-set!
   cx %notes-backlinks-name %notes-backlinks-model
   (let loop ([left rows] [number 0])
     (if (null? left)
         (list)
         (let ([one (car left)])
           (cons (ui-table-row (number->string number)
                               (string-append (cadr one) ":" (caddr one))
                               (list (list (list-ref one 3) "ui-muted")
                                     (list (list-ref one 4) "link")
                                     (list (list-ref one 5) "ui-muted")))
                 (loop (cdr left) (+ number 1))))))))

;; The panel follows the note in the window, once it is open.
(define (%notes-backlinks-follow! cx)
  (define root (%notes-root))
  (define file (buffer-path cx))
  (when (and file (not (equal? root "")) (buffer-id cx %notes-backlinks-name))
    (define within (%notes-relative root file))
    (unless (or (equal? within "") (equal? within %notes-backlinks-of))
      (%notes-backlinks-fill! cx root within))))

(define-command "notes-backlinks" "notes"
  "Show the notes that link to the note in this buffer in a panel at the right, which follows the note you go to; RET opens the one the cursor is on, at the line that links."
  "C-c n b"
  (lambda (cx)
    (define root (%notes-root))
    (define file (buffer-path cx))
    (define within (if (and file (not (equal? root ""))) (%notes-relative root file) ""))
    (cond
      [(equal? root "") (message! cx %notes-no-folder)]
      [(equal? within "") (message! cx "This buffer is not a note in the notes folder")]
      [else
       (%notes-follow-folder! cx)
       (add-hook! "buffer-switched-hook" "notes-backlinks-follow" %notes-backlinks-follow!)
       (%notes-refresh! root 5)
       (ui-open! cx "backlinks" %notes-backlinks-name)
       (%notes-backlinks-fill! cx root within)
       (display-buffer cx %notes-backlinks-name)])))
(bind-key "C-c n b" "notes-backlinks")

(define-command "notes-backlink-open" "notes"
  "Open the note the cursor is on in the list of backlinks, at the line that links, in another window."
  "M-x n o t e s - b a c k l i n k - o p e n RET"
  (lambda (cx)
    (define data (command-data cx))
    (define key (if (> (length data) 1)
                    (list-ref data 1)
                    (ui-model-cursor cx %notes-backlinks-name %notes-backlinks-model)))
    (define number (and key (string->number key)))
    (if (and number (< number (length %notes-backlinks-rows)))
        (let ([one (list-ref %notes-backlinks-rows number)]
              [root (%notes-root)])
          (use-other-window! cx)
          (open-file! cx (string-append root "/" (car one)))
          (show-at-line! cx (- (string->number (caddr one)) 1)))
        (message! cx "No note is chosen"))))
(bind-key-in "backlinks-mode" "q" "quit-window")

;; Brings the index up to date and the list with it, when a note is saved.
(define-command "%notes-reindexed" "notes" "Show the backlinks as the index of the notes now has them."
  "M-x % n o t e s - r e i n d e x e d RET"
  (lambda (cx)
    (define root (%notes-root))
    (when (and %notes-backlinks-of (buffer-id cx %notes-backlinks-name))
      (%notes-backlinks-fill! cx root %notes-backlinks-of))))

(add-hook! "file-saved-hook" "notes-reindex"
  (lambda (cx)
    (define root (%notes-root))
    (define file (buffer-path cx))
    (when (and file (not (equal? root ""))
               (not (equal? (%notes-relative root file) "")))
      (start-task! cx "notes" "%notes-reindexed"
                   (lambda () (%notes-refresh! root 0) "")))))

;; A note opened has its index read, so that links to no note are drawn as such.
(add-hook! "file-opened-hook" "notes-index"
  (lambda (cx)
    (define root (%notes-root))
    (define file (buffer-path cx))
    (when (and file (not (equal? root ""))
               (not (equal? (%notes-relative root file) "")))
      (%notes-follow-folder! cx)
      (start-task! cx "notes" "%notes-reindexed"
                   (lambda () (%notes-refresh! root 5) "")))))

;;; Searching and the index.

(define-command "notes-search" "notes"
  "Search the text of every note as you type, to open the note at the line that matches."
  "C-c n s"
  (lambda (cx)
    (define root (%notes-root))
    (if (equal? root "")
        (message! cx %notes-no-folder)
        (prompt! cx "Search notes: " "%notes-searched"
                 (lambda (input)
                   (if (< (string-length (trim input)) 2)
                       (list)
                       (map (lambda (found)
                              (list (string-append (car found) ":" (cadr found) "  " (trim (list-ref found 4)))))
                            (%project-grep root input (list) 60))))))))
(bind-key "C-c n s" "notes-search")

(define-command "%notes-searched" "notes" "Open the note at the line that matches."
  "M-x % n o t e s - s e a r c h e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (%notes-root))
    (when answer
      (define parts (split-many answer ":"))
      (when (> (length parts) 1)
        (open-file! cx (string-append root "/" (car parts)))
        (let ([line (string->number (car (split-many (cadr parts) " ")))])
          (when line (show-at-line! cx (- line 1))))))))

(define-command "notes-rebuild-index" "notes"
  "Throw the index of the notes away and build it again from the files, which is what a machine that has only the folder does by itself."
  "M-x n o t e s - r e b u i l d - i n d e x RET"
  (lambda (cx)
    (define root (%notes-root))
    (if (equal? root "")
        (message! cx %notes-no-folder)
        (start-task! cx "notes index" "%notes-rebuilt"
                     (lambda () (number->string (%notes-rebuild! root)))))))

(define-command "%notes-rebuilt" "notes" "Say how many notes the index has."
  "M-x % n o t e s - r e b u i l t RET"
  (lambda (cx)
    (define data (command-data cx))
    (unless (null? data)
      (message! cx (string-append "Notes indexed: " (car data))))))
