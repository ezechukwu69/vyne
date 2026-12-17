;; The directory editor: a directory shown as lines of text, in which marks and
;; edited names say what to do with its files. Everything that reads or changes the
;; disk is in directories.rs, and runs in tasks. See docs/features/dired.md.

;; An entry's line is a mark, a space, what kind of file it is and who may use it,
;; its size, how long ago it changed, and its name from the column below on.
(define %dired-column 40)

(define-major-mode "dired-mode" "Dired"
  "Show this buffer as a directory listing."
  (list "*/"))
(define-major-mode "wdired-mode" "Editable Dired"
  "Show this buffer as a directory listing whose names are being edited."
  (list))

(define (%dired-colour name pattern face . group)
  ;; By buffer name, so that one rule serves both modes.
  (apply font-lock!
         (append (list name (list "pattern" "/$") pattern face) group)))
(%dired-colour "dired-directory-name" "^  /.*" 'prompt)
(%dired-colour "dired-marked" "^\\*.*" 'key)
(%dired-colour "dired-flagged" "^D.*" 'error)
(%dired-colour "dired-directory" "^..d.{37}(.*)" 'function 1)
(%dired-colour "dired-link" "^..l.{37}(.*)" 'type 1)
;; What Git says has changed since the last commit, in the column before the mode.
(%dired-colour "dired-git-modified" "^.(M)" 'git-changed 1)
(%dired-colour "dired-git-new" "^.([A?])" 'git-added 1)
(%dired-colour "dired-git-conflicted" "^.(U)" 'git-removed 1)

(display-rule! 'file-changes (list 'name "*file changes*") (list 'popup-bottom) #f #f)

;;; Text.

;; A name as one line can show it, with ? for each control character, as
;; listing-entries gives it.
(define (%dired-shown name)
  (list->string
   (map (lambda (c)
          (define code (char->integer c))
          (if (or (< code 32) (and (> code 126) (< code 160))) #\? c))
        (string->list name))))

(define (%dired-spaces text width)
  (substring "              " 0 (max 0 (- width (string-length text)))))

(define (%dired-git-letter state)
  (cond
    [(not state) " "]
    [(equal? state "added") "A"]
    [(equal? state "untracked") "?"]
    [(equal? state "conflicted") "U"]
    [else "M"]))

;; By name, the states of lists of a name and its state, as git-statuses gives them.
(define (%dired-states found)
  (let loop ([left found] [states (hash)])
    (if (null? left)
        states
        (loop (cdr left) (hash-insert states (car (car left)) (cadr (car left)))))))

;; By buffer name, what Git last said of its files. A new listing is drawn with it
;; until Git has said again.
(define %dired-known (hash))

(define (%dired-last-states name)
  (or (and (setting 'git-indicators) (hash-try-get %dired-known name)) (hash)))

(define (%dired-line entry states)
  (define size
    (if (equal? (list-ref entry 1) "directory") "-" (list-ref entry 4)))
  (define age (list-ref entry 5))
  (define link (list-ref entry 6))
  (string-append " " (%dired-git-letter (hash-try-get states (car entry)))
                 (list-ref entry 2)
                 "  " (%dired-spaces size 8) size
                 "  " age (%dired-spaces age 14)
                 "  " (list-ref entry 7)
                 (if (equal? link "") "" (string-append " -> " link))
                 "\n"))

(define (%dired-header name)
  (string-append "  " (%dired-shown name) ":"))

(define (%dired-render name number skipped states)
  (string-append
   (%dired-header name)
   (if (> skipped 0)
       (string-append "  (" (number->string skipped)
                      " names that are not UTF-8 are not shown)")
       "")
   "\n"
   (string-join (map (lambda (entry) (%dired-line entry states))
                     (listing-entries number))
                "")))

;; Run in a task: a directory's name, and the number and text of a new listing of it,
;; or an empty number and why there is none.
(define (%dired-read name states)
  (with-handler
   (lambda (failure) (list name "" (to-string failure)))
   (%dired-read-now name states)))

(define (%dired-read-now name states)
  (define found (list-directory name))
  (list name
        (number->string (car found))
        (%dired-render name (car found) (cadr found) states)))

;;; Showing a directory.

(define (%dired-keep! name number text editing)
  (set! %dired (hash-insert %dired name (list number text editing))))

;; By buffer name, the marks of its files, each by the file's name, so that they
;; are still there when the directory is listed again.
(define %dired-marks (hash))

;; By buffer name, those being listed or changed, and whether the directory has
;; changed since that began, so that it is listed once more.
(define %dired-listing (hash))

(define (%dired-listing! name again)
  (set! %dired-listing (hash-insert %dired-listing name again)))

(define (%dired-list! cx name)
  (%dired-listing! name #f)
  (define states (%dired-last-states name))
  (start-task! cx "list-directory" "dired-revert"
               (lambda () (cons "listed" (%dired-read name states)))))

;; By buffer name, the task last asking Git about its files.
(define %dired-asking (hash))

;; Asks Git about a listing's files in a task of its own, so that no listing waits
;; for its answer. What was asked about the listing before is stopped.
(define (%dired-ask-git! cx name number)
  (when (setting 'git-indicators)
    (let ([old (hash-try-get %dired-asking name)])
      (when old (cancel-task! cx old)))
    (define task
      (start-task! cx "git" "dired-revert"
                   (lambda ()
                     (append (list "marked" name (number->string number))
                             (%dired-flat (git-statuses name))))))
    (set! %dired-asking (hash-insert %dired-asking name task))))

;; A listing's text with each file's letter, which follows the column of its mark,
;; as Git now says.
(define (%dired-lettered number text states)
  (define lines (split-many text "\n"))
  (let loop ([lines (cdr lines)]
             [entries (listing-entries number)]
             [done (list (car lines))])
    (if (null? entries)
        (string-join (append (reverse done) lines) "\n")
        (let ([line (car lines)])
          (loop (cdr lines)
                (cdr entries)
                (cons (string-append
                       (substring line 0 1)
                       (%dired-git-letter (hash-try-get states (car (car entries))))
                       (substring line 2 (string-length line)))
                      done))))))

;; Whether a listing of a number can still be read: newer readings of its directory
;; push the oldest out.
(define (%dired-held? number)
  (with-handler (lambda (failure) #f) (listing-entry number 0) #t))

;; Git has said what has changed of a listing's files. The letters are written
;; unless another listing has replaced it or its names are being edited.
(define (%dired-marked! cx name number found)
  (define states (%dired-states found))
  (set! %dired-known (hash-insert %dired-known name states))
  (define state (hash-try-get %dired name))
  (when (and state
             (member name (buffer-names cx))
             (equal? (car state) number)
             (%dired-held? number)
             (not (list-ref state 2)))
    (define text (%dired-lettered number (cadr state) states))
    (unless (equal? text (cadr state))
      (%dired-keep! name number text #f)
      (refresh-buffer-text! cx name text))))

(define (%dired-show! cx directory)
  (define name
    (if (ends-with? directory "/") directory (string-append directory "/")))
  (unless (and (member name (buffer-names cx)) (hash-try-get %dired name))
    (set-buffer-text! cx name (string-append (%dired-header name) "\n  Listing...\n"))
    (%dired-keep! name 0 "" #f)
    (set! %dired-marks (hash-remove %dired-marks name))
    (watch-directories! cx name (%dired-watched name))
    (%dired-list! cx name))
  (display-buffer cx name))

;; Directories to watch for a listing: those it shows, and where Git writes at each
;; commit, so that the marks follow one.
(define (%dired-watched . directories)
  (define git (and (setting 'git-indicators) (%git-directory (car directories))))
  (if git (append directories (list git)) directories))

;; Puts the marks a buffer's files had in the text of a new listing, and forgets
;; those of files that have gone.
(define (%dired-with-marks name number text)
  (define marks (hash-try-get %dired-marks name))
  (if (not marks)
      text
      (let loop ([lines (cdr (split-many text "\n"))]
                 [entries (listing-entries number)]
                 [done (list (car (split-many text "\n")))]
                 [kept (hash)])
        (cond
          [(null? entries)
           (set! %dired-marks (hash-insert %dired-marks name kept))
           (string-join (append (reverse done) lines) "\n")]
          [else
           (define file (car (car entries)))
           (define mark (hash-try-get marks file))
           (define line (car lines))
           (loop (cdr lines)
                 (cdr entries)
                 (cons (if mark
                           (string-append mark (substring line 1 (string-length line)))
                           line)
                       done)
                 (if mark (hash-insert kept file mark) kept))]))))

;; A listing has arrived, as %dired-read gave it.
(define (%dired-listed! cx name number text)
  (define again (hash-try-get %dired-listing name))
  (set! %dired-listing (hash-remove %dired-listing name))
  (%dired-take! cx name number text)
  (when again (%dired-list! cx name)))

(define (%dired-take! cx name number text)
  (define state (hash-try-get %dired name))
  (define open (and state (member name (buffer-names cx))))
  (define new (string->number (if (equal? number "") "0" number)))
  (cond
    [(equal? number "")
     (when (and open (equal? (car state) 0))
       (refresh-buffer-text! cx name (string-append (%dired-header name) "\n  Not listed\n")))
     (message! cx text)]
    [(or (not open) (< new (car state))) (%forget-listing new)]
    [(list-ref state 2)
     (%forget-listing new)
     (message! cx (string-append name " was not listed again: its names are being edited"))]
    [(not (%dired-held? new)) (%dired-list! cx name)]
    [else
     (define marked (%dired-with-marks name new text))
     (%dired-keep! name new marked #f)
     (define wanted (hash-try-get %dired-wanted name))
     (define line (and wanted (%dired-line-of new wanted)))
     (set! %dired-wanted (hash-remove %dired-wanted name))
     (if line
         (refresh-buffer-text-at! cx name marked line)
         (refresh-buffer-text! cx name marked))
     (%dired-ask-git! cx name new)]))

;; Lists a directory's buffer again, or once what is under way has ended. Names being
;; edited are left alone.
(define (%dired-again! cx name)
  (define state (hash-try-get %dired name))
  (when (and state (not (list-ref state 2)))
    (if (hash-contains? %dired-listing name)
        (%dired-listing! name #t)
        (%dired-list! cx name))))

;; The disk has changed.
(define (%dired-on-change! cx)
  (%dired-again! cx (car (hook-data cx))))
(add-hook! "directory-changed-hook" "dired" %dired-on-change!)

;; The state of the command's listing, or #f after saying why it cannot be used.
(define (%dired-ready cx)
  (define state (hash-try-get %dired (buffer-name cx)))
  (cond
    [(not state) (message! cx "Not a directory listing") #f]
    [(list-ref state 2)
     (message! cx "Editing the names: finish with C-c C-c, or give up with C-c C-k")
     #f]
    [(equal? (car state) 0) (message! cx "Not listed yet: g lists again") #f]
    [(not (%dired-held? (car state)))
     (%dired-again! cx (buffer-name cx))
     (message! cx "The directory is being read again: try once more")
     #f]
    [else state]))

;; As %dired-ready, for asking about changes: not while a new listing is on its way,
;; which would leave the question about one that is out of date.
(define (%dired-settled cx)
  (define state (%dired-ready cx))
  (cond
    [(not state) #f]
    [(hash-contains? %dired-listing (buffer-name cx))
     (message! cx "The directory is being read again: try once more")
     #f]
    [else state]))

(define (%dired-line-here cx)
  (line-at cx (list-ref (%heads cx) (primary-selection cx))))

;; The entry of a line, or #f.
(define (%dired-entry number line)
  (listing-entry number (- line 1)))

;; The line of a listing that a file of a name is on, or #f.
(define (%dired-line-of number file)
  (let loop ([entries (listing-entries number)] [line 1])
    (cond
      [(null? entries) #f]
      [(equal? (car (car entries)) file) line]
      [else (loop (cdr entries) (+ line 1))])))

;; The name of the file on the cursor's line of a listing, or "" where there is none.
(define (%dired-name-here cx)
  (define state (hash-try-get %dired (buffer-name cx)))
  (define line (%dired-line-here cx))
  (define entry
    (and state (> (car state) 0) (> line 0) (%dired-entry (car state) line)))
  (if entry (car entry) ""))

;; By buffer name, the file whose line the cursor is to go to once it is listed.
(define %dired-wanted (hash))

;; Shows a directory with the cursor on a file's line, at once or once it is listed.
(define (%dired-show-at! cx directory file)
  (define name
    (if (ends-with? directory "/") directory (string-append directory "/")))
  (define state
    (and (member name (buffer-names cx)) (hash-try-get %dired name)))
  (define listed (and state (> (car state) 0)))
  (define line (and listed (%dired-line-of (car state) file)))
  (set! %dired-wanted
        (if (or listed (equal? file ""))
            (hash-remove %dired-wanted name)
            (hash-insert %dired-wanted name file)))
  (%dired-show! cx name)
  (when line (show-at-line! cx (+ line 1))))

(define (%dired-go! cx line)
  ;; The text ends with a line break, and the empty line after it is no place to rest.
  (define to (max 0 (min line (- (line-count cx) 2))))
  (define start (line-start cx to))
  (define state (hash-try-get %dired (buffer-name cx)))
  (define at
    (if (and state (> (car state) 0) (> to 0))
        (min (+ start %dired-column) (line-end cx to))
        start))
  (select! cx (list (list at at)) 0))

;;; Commands that move and open.

(define-command "dired" "files"
  "Show a directory as lines of text, to open, mark, delete, copy and rename its files."
  "C-x d RET q"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [chosen (%dired-want! cx)
              (%leave-explorer! cx)
              (open-file! cx chosen)]
      [else (prompt-file! cx "Dired: " "dired" (default-directory cx))])))
(bind-key "C-x d" "dired")

(define-command "dired-other-window" "files"
  "Show a directory in another window, and move the keyboard there."
  "C-x 4 d C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [chosen (use-other-window! cx)
              (%dired-want! cx)
              (open-file! cx chosen)]
      [else (prompt-file! cx "Dired in other window: " "dired-other-window"
                          (default-directory cx))])))
(bind-key "C-x 4 d" "dired-other-window")

(define (%dired-visit! cx other)
  (define state (%dired-ready cx))
  (when state
    (let ([entry (%dired-entry (car state) (%dired-line-here cx))])
      (cond
        [(not entry) (message! cx "No file on this line")]
        ;; Reading a pipe or a socket would never end.
        [(equal? (list-ref entry 1) "other") (message! cx "Not a file Vyne can open")]
        [else
         (when other (use-other-window! cx))
         (define path (string-append (buffer-name cx) (car entry)))
         (cond
           [(equal? (list-ref entry 1) "directory") (%dired-show! cx path)]
           ;; A link may lead to a directory.
           [else (%dired-want! cx)
                 (open-file! cx path)])]))))

(define-command "dired-find-file" "files"
  "Open the file or directory on this line."
  "C-x d RET RET"
  (lambda (cx) (%dired-visit! cx #f)))

(define-command "dired-find-file-other-window" "files"
  "Open the file or directory on this line in another window."
  "C-x d RET o"
  (lambda (cx) (%dired-visit! cx #t)))

;; The directory a directory is in; the root is in itself.
(define (%dired-parent name)
  (define parts (split-many name "/"))
  (string-append (string-join (take parts (max 1 (- (length parts) 2))) "/") "/"))

(define-command "dired-up-directory" "files"
  "Show the directory this one is in."
  "C-x d RET ^"
  (lambda (cx)
    (if (hash-try-get %dired (buffer-name cx))
        (%dired-show! cx (%dired-parent (buffer-name cx)))
        (message! cx "Not a directory listing"))))

(define-command "dired-revert" "files"
  "Read the directory again, keeping the marks of the files that are still there."
  "C-x d RET g"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(null? data)
       ;; One that was never listed can be tried again.
       (define state (hash-try-get %dired (buffer-name cx)))
       (cond
         [(and state (equal? (car state) 0)) (%dired-list! cx (buffer-name cx))]
         [(%dired-ready cx) (%dired-list! cx (buffer-name cx))])]
      [(equal? (car data) "listed")
       (%dired-listed! cx (list-ref data 1) (list-ref data 2) (list-ref data 3))]
      ;; What the language servers were asked about may now be done.
      [(equal? (car data) "asked")
       (%dired-run! cx
                    (string-append (list-ref data 2) (list-ref data 1))
                    (list-ref data 3)
                    (string->number (list-ref data 4))
                    (%dired-cut (drop data 5) 3))]
      [(equal? (car data) "marked")
       (%dired-marked! cx
                       (list-ref data 1)
                       (string->number (list-ref data 2))
                       (%dired-cut (drop data 3) 2))]
      [else (%dired-changed! cx data)])))

(define (%dired-move! cx step)
  (%dired-go! cx (+ (%dired-line-here cx) step)))

(define-command "dired-next-line" "files"
  "Move to the name on the next line."
  "C-x d RET n"
  (lambda (cx) (%dired-move! cx 1)))

(define-command "dired-previous-line" "files"
  "Move to the name on the line before."
  "C-x d RET p"
  (lambda (cx) (%dired-move! cx -1)))

;;; Marks: the first column of a line.

(define (%dired-mark-at cx line)
  (define start (line-start cx line))
  (buffer-substring cx start (+ start 1)))

(define (%dired-put! cx line mark)
  (define name (buffer-name cx))
  (define start (line-start cx line))
  (define file (car (%dired-entry (car (hash-try-get %dired name)) line)))
  (define marks (or (hash-try-get %dired-marks name) (hash)))
  (set! %dired-marks
        (hash-insert %dired-marks name
                     (if (equal? mark " ")
                         (hash-remove marks file)
                         (hash-insert marks file mark))))
  (inhibit-read-only! cx)
  (replace! cx start (+ start 1) mark))

;; Marks the line a step away from the cursor's, and moves: after marking, to the
;; line that follows, and before, to the line marked.
(define (%dired-mark! cx mark before)
  (define state (%dired-ready cx))
  (when state
    (let ([line (- (%dired-line-here cx) (if before 1 0))])
      (when (%dired-entry (car state) line)
        (%dired-put! cx line mark))
      (%dired-go! cx (if before (max 1 line) (+ line 1))))))

(define-command "dired-mark" "files"
  "Mark the file on this line, and move down."
  "C-x d RET m"
  (lambda (cx) (%dired-mark! cx "*" #f)))

(define-command "dired-unmark" "files"
  "Remove the mark of this line, and move down."
  "C-x d RET u"
  (lambda (cx) (%dired-mark! cx " " #f)))

(define-command "dired-flag-file-deletion" "files"
  "Flag the file on this line to be deleted by x, and move down."
  "C-x d RET d"
  (lambda (cx) (%dired-mark! cx "D" #f)))

(define-command "dired-unmark-backward" "files"
  "Move up, and remove the mark of that line."
  "C-x d RET n DEL"
  (lambda (cx) (%dired-mark! cx " " #t)))

;; The numbers of the lines that have entries: the first line names the directory,
;; and the text ends with a line break.
(define (%dired-lines cx)
  (range 1 (max 1 (- (line-count cx) 1))))

(define (%dired-remark! cx change)
  (when (%dired-ready cx)
    (for-each (lambda (line)
                (define mark (%dired-mark-at cx line))
                (define new (change mark))
                (unless (equal? new mark) (%dired-put! cx line new)))
              (%dired-lines cx))))

(define-command "dired-unmark-all-marks" "files"
  "Remove every mark and deletion flag."
  "C-x d RET U"
  (lambda (cx) (%dired-remark! cx (lambda (mark) " "))))

(define-command "dired-toggle-marks" "files"
  "Mark the files that are not marked, and unmark those that are. Deletion flags stay."
  "C-x d RET t"
  (lambda (cx)
    (%dired-remark! cx (lambda (mark)
                         (cond [(equal? mark " ") "*"]
                               [(equal? mark "*") " "]
                               [else mark])))))

;;; Changing files. A change is a list of an operation, a name and a target, as
;;; check-file-changes takes it.

(define (%dired-entries-of number lines)
  (filter (lambda (entry) entry)
          (map (lambda (line) (%dired-entry number line)) lines)))

(define (%dired-marked cx number mark)
  (%dired-entries-of
   number
   (filter (lambda (line) (equal? (%dired-mark-at cx line) mark)) (%dired-lines cx))))

;; The marked files, or the one on this line if none is.
(define (%dired-chosen cx number)
  (define marked (%dired-marked cx number "*"))
  (if (null? marked)
      (%dired-entries-of number (list (%dired-line-here cx)))
      marked))

(define (%dired-count files)
  (string-append (number->string (length files))
                 (if (equal? (length files) 1) " file" " files")))

;; Lists of strings, end to end, as commands are handed them.
(define (%dired-flat lists)
  (let loop ([rest (reverse lists)] [flat (list)])
    (if (null? rest)
        flat
        (loop (cdr rest) (append (car rest) flat)))))

;; A list cut into lists of a size.
(define (%dired-cut flat size)
  (let loop ([rest flat] [cut (list)])
    (if (null? rest)
        (reverse cut)
        (loop (drop rest size) (cons (take rest size) cut)))))

(define (%dired-report! cx title lines)
  (set-buffer-text!
   cx "*file changes*"
   (string-append
    title "\n"
    (string-join (map (lambda (line) (string-append "  " (%dired-shown line) "\n")) lines) "")))
  (display-buffer cx "*file changes*"))

;; The list shown with a question, or of changes since made, is done with.
(define (%dired-put-away! cx)
  (define id (buffer-id cx "*file changes*"))
  (when id (kill-buffer! cx id)))

;; Says that nothing was changed, and why: lists of a name, empty for the changes as
;; a whole, and what is wrong with it.
(define (%dired-refused! cx wrong)
  (%dired-report! cx "Nothing was changed:"
                  (map (lambda (found)
                         (if (equal? (car found) "")
                             (cadr found)
                             (string-append (car found) ": " (cadr found))))
                       wrong))
  (message! cx "Nothing was changed; see *file changes*"))

;; Says what stands in the way of changes, and returns whether nothing does.
(define (%dired-sound? cx number changes)
  (define wrong (check-file-changes number changes))
  (unless (null? wrong)
    (%dired-refused! cx wrong))
  (null? wrong))

;; Run in a task: makes the changes, and lists the directory again.
(define (%dired-applied done name number changes states)
  (define outcomes
    (with-handler
     (lambda (failure)
       (map (lambda (change) (list (cadr change) (to-string failure))) changes))
     (apply-file-changes number changes)))
  ;; Instead of an outcome for each change, what stood in the way of them all.
  (define refused
    (or (not (equal? (length outcomes) (length changes)))
        (member "" (map car outcomes))))
  (append (list (if refused "refused" "changed") done)
          (%dired-read name states)
          (%dired-flat outcomes)))

(define (%dired-apply! cx done name number changes)
  ;; A change on disk meanwhile, ours included, must not replace the listing being
  ;; applied.
  (%dired-listing! name #f)
  ;; Servers are asked first, so that what imports a file can be put right.
  (ask-servers-before-files! cx
                             (if (null? (check-file-changes number changes))
                                 (planned-file-changes number changes)
                                 (list))
                             "dired-revert"
                             (%dired-question done name number changes)))

(define (%dired-run! cx done name number changes)
  (%dired-listing! name #f)
  (define states (%dired-last-states name))
  (start-task! cx "file changes" "dired-revert"
               (lambda () (%dired-applied done name number changes states))))

;; Where Vyne keeps what lasts, bookmarks among it.
(define (%project-state)
  (define chosen (setting 'project-state-directory))
  (if (equal? chosen "") (%default-state-directory) chosen))

;; The folder a path with no / at its end is in.
(define (%explorer-parent path)
  (define parts (split-many path "/"))
  (string-append (string-join (take parts (- (length parts) 1)) "/") "/"))

(define (%explorer-base path)
  (car (reverse (split-many path "/"))))

;; Set by the explorer, which is read later: it reads its folders again if it is in use.
(define %explorer-reread (lambda (cx) #f))

;; Lists again, at once, each open listing of a folder that something was made,
;; renamed or deleted in: a watcher tells only of what a window shows.
(define (%dired-relist! cx changes)
  (define folders
    (map %explorer-parent
         (filter (lambda (path) (not (equal? path "")))
                 (append (map car changes) (map cadr changes)))))
  (define open (buffer-names cx))
  (for-each (lambda (name)
              (when (and (member name folders) (member name open))
                (%dired-again! cx name)))
            (hash-keys->list %dired)))

;; Tells whoever keeps paths what has been done to files.
(define (%files-changed! cx changes)
  (%dired-relist! cx changes)
  (tell-servers-of-files! cx changes)
  (with-handler
   (lambda (failure) (message! cx (to-string failure)))
   (%follow-bookmarks! (%project-state) changes)))

;; Changes have been made, as %dired-applied tells it.
(define (%dired-changed! cx data)
  (define changes (take-file-changes))
  (define again (hash-try-get %dired-listing (list-ref data 2)))
  (%files-changed! cx changes)
  ;; This directory was listed after the changes: they are no reason to list it again,
  ;; which would refuse the next change until it is done.
  (%dired-listing! (list-ref data 2) again)
  ;; The cursor goes to what was made or renamed, where it is in this directory.
  (for-each (lambda (change)
              (define path (cadr change))
              (when (equal? (and (not (equal? path "")) (%explorer-parent path))
                            (list-ref data 2))
                (set! %dired-wanted
                      (hash-insert %dired-wanted (list-ref data 2) (%explorer-base path)))))
            changes)
  (%explorer-reread cx)
  (define done (list-ref data 1))
  (define outcomes (%dired-cut (drop data 5) 2))
  (define failed (filter (lambda (outcome) (not (equal? (cadr outcome) ""))) outcomes))
  (%dired-listed! cx (list-ref data 2) (list-ref data 3) (list-ref data 4))
  (cond
    [(equal? (car data) "refused") (%dired-refused! cx outcomes)]
    [(null? failed)
     (%dired-put-away! cx)
     (message! cx (string-append (%dired-count outcomes) " " done))]
    [else
     (%dired-report! cx (string-append "Not " done ":")
                     (map (lambda (outcome)
                            (string-append (car outcome) ": " (cadr outcome)))
                          failed))
     (message! cx (string-append
                   (number->string (- (length outcomes) (length failed))) " of "
                   (%dired-count outcomes) " " done "; see *file changes*"))]))

;; What a question about changes keeps: what they do, the directory, its listing's
;; number and the changes themselves, so that exactly what was shown is done.
(define (%dired-question done name number changes)
  (append (list done name (number->string number)) (%dired-flat changes)))

;; A question whose first choice refuses, listed so whatever was answered before, so
;; that RET alone changes nothing.
(define (%dired-confirm! cx label command data)
  (prompt-with-data! cx label command (list "no" "yes") data)
  (set-history-order! cx #f))

(define (%dired-answered! cx)
  (define data (command-data cx))
  (%dired-apply! cx (list-ref data 0) (list-ref data 1) (string->number (list-ref data 2))
                 (%dired-cut (drop data 3) 3)))

(define (%dired-delete! cx command choose)
  (define answer (prompt-answer cx))
  (cond
    [(equal? answer "yes") (%dired-answered! cx)]
    [answer (%dired-put-away! cx)
            (message! cx "Nothing deleted")]
    [else
     (define state (%dired-settled cx))
     (when state
       (%dired-ask-delete! cx command (car state) (choose cx (car state))))]))

(define (%dired-ask-delete! cx command number entries)
  (define changes (map (lambda (entry) (list "delete" (car entry) "")) entries))
  (cond
    [(null? entries) (message! cx "No files to delete")]
    [(%dired-sound? cx number changes)
     (%dired-report!
      cx "To be deleted for good:"
      (map (lambda (entry)
             (if (equal? (list-ref entry 1) "directory")
                 (string-append (car entry) "/ and everything in it")
                 (car entry)))
           entries))
     (%dired-confirm!
      cx (string-append "Delete " (%dired-count entries) "? ") command
      (%dired-question "deleted" (buffer-name cx) number changes))]))

(define-command "dired-do-delete" "files"
  "Delete the marked files, or the one on this line, after asking. Directories go with everything in them."
  "C-x d RET D C-g"
  (lambda (cx) (%dired-delete! cx "dired-do-delete" %dired-chosen)))

(define-command "dired-do-flagged-delete" "files"
  "Delete the files flagged with d, after asking. Directories go with everything in them."
  "C-x d RET x"
  (lambda (cx)
    (%dired-delete! cx "dired-do-flagged-delete"
                    (lambda (cx number) (%dired-marked cx number "D")))))

;; Copies or moves the chosen files to where the answer says.
(define (%dired-transfer! cx command operation verb done)
  (define answer (prompt-answer cx))
  (define data (command-data cx))
  (cond
    [answer
     (%dired-transfer-to! cx operation done answer (car data) (string->number (cadr data))
                          (drop data 2))]
    [else
     (define state (%dired-settled cx))
     (when state
       (let ([names (map car (%dired-chosen cx (car state)))])
         (cond
           [(null? names) (message! cx "No file on this line")]
           [else
            (prompt-file!
             cx
             (string-append verb " "
                            (if (null? (cdr names))
                                (%dired-shown (car names))
                                (%dired-count names))
                            " to: ")
             command (buffer-name cx))
            (%prompt-keep!
             cx (append (list (buffer-name cx) (number->string (car state))) names))])))]))

;; A target ending in / is a directory the files go into.
(define (%dired-transfer-to! cx operation done to name number names)
  (define into (ends-with? to "/"))
  (cond
    [(and (not into) (not (null? (cdr names))))
     (message! cx "Several files go into a directory: end its name with /")]
    [else
     (define changes
       (map (lambda (file)
              (list operation file (if into (string-append to file) to)))
            names))
     (when (%dired-sound? cx number changes)
       (%dired-apply! cx done name number changes))]))

(define-command "dired-do-copy" "files"
  "Copy the marked files, or the one on this line. Nothing is written over."
  "C-x d RET C C-g"
  (lambda (cx) (%dired-transfer! cx "dired-do-copy" "copy" "Copy" "copied")))

(define-command "dired-do-rename" "files"
  "Rename or move the marked files, or the one on this line. Nothing is written over."
  "C-x d RET R C-g"
  (lambda (cx) (%dired-transfer! cx "dired-do-rename" "move" "Rename" "moved")))

;;; Editing the names as text.

(define-command "wdired-change-to-wdired-mode" "files"
  "Edit the names in a listing as text, to rename the files."
  "M-x w d i r e d - c h a n g e - t o - w d i r e d - m o d e RET"
  (lambda (cx)
    (define state (%dired-settled cx))
    (when state
      (%dired-keep! (buffer-name cx) (car state) (buffer-substring cx 0 (buffer-size cx)) #t)
      (set-buffer-read-only! cx #f)
      (set-major-mode! cx 'wdired-mode)
      (message! cx "Edit the names, then C-c C-c to rename, or C-c C-k to give up"))))

;; The state of the listing being edited, or #f after saying that none is.
(define (%wdired-state cx)
  (define state (hash-try-get %dired (buffer-name cx)))
  (cond
    [(and state (list-ref state 2)) state]
    [else (message! cx "No names are being edited here") #f]))

;; Back to the listing as it was before the editing.
(define (%wdired-leave! cx state)
  (define name (buffer-name cx))
  (set-buffer-read-only! cx #t)
  (refresh-buffer-text! cx name (list-ref state 1))
  (set-major-mode! cx 'dired-mode)
  (%dired-keep! name (car state) (list-ref state 1) #f))

(define-command "wdired-abort-changes" "files"
  "Stop editing the names, and leave the files as they are."
  "M-x w d i r e d - a b o r t - c h a n g e s RET"
  (lambda (cx)
    (define state (%wdired-state cx))
    (when state
      (%wdired-leave! cx state)
      ;; The disk may have changed while the names were being edited.
      (%dired-list! cx (buffer-name cx))
      (message! cx "No files renamed"))))

;; What an edited line asks for: a change, #f for none, or a string saying what is
;; wrong with it.
(define (%wdired-change cx number line old new)
  (define entry (and (> line 0) (%dired-entry number line)))
  (define (wrong why)
    (string-append "line " (number->string (+ line 1)) ": " why))
  (cond
    [(not entry) (wrong "only the names of files can change")]
    [(not (starts-with? new (substring old 0 %dired-column)))
     (wrong "only the name can change")]
    [else
     (define name (car entry))
     (define link (list-ref entry 6))
     (define tail (if (equal? link "") "" (string-append " -> " link)))
     (define rest (substring new %dired-column (string-length new)))
     (cond
       [(not (ends-with? rest tail)) (wrong "where a link leads cannot be edited")]
       [(not (equal? name (list-ref entry 7)))
        (wrong "this name cannot be shown on a line: rename it with R")]
       [else
        (define to (substring rest 0 (- (string-length rest) (string-length tail))))
        (cond
          [(equal? to name) #f]
          [(member to (list "" "." "..")) (wrong "that cannot be a name")]
          [(not (equal? (length (split-many to "/")) 1)) (wrong "a name cannot hold /")]
          [else (list "move" name (string-append (buffer-name cx) to))])])]))

(define (%wdired-ask! cx state)
  (define number (car state))
  (define lines
    (with-handler
     (lambda (failure) #f)
     (changed-lines (list-ref state 1) (buffer-substring cx 0 (buffer-size cx)))))
  (cond
    [(not lines)
     (message! cx "Lines were added or removed; only names can change (C-c C-k to start again)")]
    [else
     (define found
       (filter (lambda (change) change)
               (map (lambda (line)
                      (%wdired-change cx number (string->number (car line))
                                      (cadr line) (list-ref line 2)))
                    lines)))
     (define wrong (filter string? found))
     (cond
       [(not (null? wrong))
        (%dired-report! cx "Nothing was renamed:" wrong)
        (message! cx "Nothing renamed; still editing")]
       [(null? found)
        (%wdired-leave! cx state)
        (%dired-list! cx (buffer-name cx))
        (message! cx "No names changed")]
       [(%dired-sound? cx number found)
        (%dired-report!
         cx "To be renamed:"
         (map (lambda (change)
                (string-append (cadr change) " to "
                               (substring (list-ref change 2)
                                          (string-length (buffer-name cx))
                                          (string-length (list-ref change 2)))))
              found))
        (%dired-confirm!
         cx (string-append "Rename " (%dired-count found) "? ") "wdired-finish-edit"
         (%dired-question "renamed" (buffer-name cx) number found))])]))

(define (%wdired-answered! cx answer)
  (define data (command-data cx))
  (define state (hash-try-get %dired (buffer-name cx)))
  (cond
    [(not (equal? answer "yes"))
     (%dired-put-away! cx)
     (message! cx "Nothing renamed; still editing")]
    [(not (and state
               (list-ref state 2)
               (equal? (buffer-name cx) (list-ref data 1))
               (equal? (number->string (car state)) (list-ref data 2))))
     (message! cx "Nothing renamed: this is not the listing that was asked about")]
    [else
     (%wdired-leave! cx state)
     (%dired-answered! cx)]))

(define-command "wdired-finish-edit" "files"
  "Rename the files whose names were edited, after asking."
  "M-x w d i r e d - f i n i s h - e d i t RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (cond
      [answer (%wdired-answered! cx answer)]
      [else
       (define state (%wdired-state cx))
       (when state (%wdired-ask! cx state))])))

;;; Keys.

(for-each
 (lambda (binding) (bind-key-in "dired-mode" (car binding) (cadr binding)))
 (list (list "RET" "dired-find-file")
       (list "f" "dired-find-file")
       (list "e" "dired-find-file")
       (list "o" "dired-find-file-other-window")
       (list "^" "dired-up-directory")
       (list "g" "dired-revert")
       (list "n" "dired-next-line")
       (list "SPC" "dired-next-line")
       (list "p" "dired-previous-line")
       (list "m" "dired-mark")
       (list "u" "dired-unmark")
       (list "d" "dired-flag-file-deletion")
       (list "DEL" "dired-unmark-backward")
       (list "U" "dired-unmark-all-marks")
       (list "t" "dired-toggle-marks")
       (list "D" "dired-do-delete")
       (list "x" "dired-do-flagged-delete")
       (list "C" "dired-do-copy")
       (list "R" "dired-do-rename")
       (list "C-x C-q" "wdired-change-to-wdired-mode")
       (list "q" "quit-window")))

(bind-key-in "wdired-mode" "C-c C-c" "wdired-finish-edit")
(bind-key-in "wdired-mode" "C-x C-s" "wdired-finish-edit")
(bind-key-in "wdired-mode" "C-c C-k" "wdired-abort-changes")

;;; Functions of Vyne's that read and change directories.

(%document! "add-remote-method!"
            "files"
            "name argv"
            "Add a way to reach files by name, as /NAME:user@host:/path: argv is a command line of this machine that is given a POSIX script as one more argument, with {host} and {user} in its words replaced by the name's ({user} is root if the name has none). ssh and tailscale are built in."
            "(add-remote-method! \"sudo\" (list \"sudo\" \"-n\" \"-u\" \"{user}\" \"sh\" \"-c\"))")

(%document! "list-directory"
            "files"
            "path"
            "Return a new listing of the directory at a full path, as a list of its number and of how many names it leaves out because they are not UTF-8. It reads the disk: call it in a task (see start-task!)."
            "(list-directory \"/\")")

(%document! "git-statuses"
            "git"
            "path"
            "Return what has changed since the last commit of what the directory at a full path holds, each as a list of its name and \"modified\", \"added\", \"untracked\" or \"conflicted\". A directory in it is \"untracked\" if all of it is, and otherwise \"modified\" if anything in it has changed. The list is empty outside a repository. Nothing a repository's configuration names is run, so a file that a filter of its own would make the same as the commit's is said to be modified. It runs Git: call it in a task (see start-task!)."
            "(start-task! cx \"git\" \"say\" (lambda () (git-statuses \"/\")))")

(%document! "listing-entries"
            "files"
            "number"
            "Return the entries of a listing, by name, each as a list of: the name; file, directory, link or other; the mode as ls writes it; the size in bytes; the size said; how long ago it changed; where a link leads, or an empty string; and the name as one line can show it."
            "(listing-entries (car (list-directory \"/\")))")

(%document! "listing-entry"
            "files"
            "number index"
            "Return the entry of a listing at an index counted from zero, as listing-entries gives it, or #f if there is none there."
            "(listing-entry (car (list-directory \"/\")) 0)")

(%document! "ignored-entries"
            "files"
            "number"
            "Return the names of a listing that the .gitignore files from the top of its repository down to it leave out, or none outside a repository. git's global excludes and .git/info/exclude are not read."
            "(ignored-entries (car (list-directory \"/\")))")

(%document! "check-file-changes"
            "files"
            "number changes"
            "Return what stands in the way of changes to the files of a listing, as lists of a name, empty for the changes as a whole, and what is wrong. Each change is a list of move, copy, delete or create, a name, and the full path to move or copy to, which is empty for the other two. The name is in the listing, or for create is that of an empty file to make in the directory, or of a directory if it ends in /. Changes of one kind only can be made together. Nothing is changed."
            "(check-file-changes (car (list-directory \"/\")) (list (list \"delete\" \"no-such-name\" \"\")))")

(%document! "planned-file-changes"
            "files"
            "listing changes"
            "Return what apply-file-changes would do to files with these changes to the listing of a number, as take-file-changes returns what was done."
            "(planned-file-changes (car (list-directory \"/\")) (list))")

(%document! "apply-file-changes"
            "files"
            "number changes"
            "Make changes to the files of a listing, as check-file-changes describes them, and return a list of each name and what went wrong with it, empty if nothing did. Deleting is for good, and removes a directory with everything in it. Nothing is written over. Only the latest listing of a directory can be applied, and only once; no changes do nothing. It changes the disk: call it in a task (see start-task!)."
            "(apply-file-changes (car (list-directory \"/\")) (list))")

(%document! "take-file-changes"
            "files"
            ""
            "Return what apply-file-changes has done to files since this was last asked, as lists of the path that was, empty for a new file, and the path that is, empty for a deleted one. Give them to tell-servers-of-files! so that language servers hear of them."
            "(take-file-changes)")

(%document! "regexp-lines"
            "editing"
            "patterns text"
            "Return the lines of a text that one of some regular expressions fits, the first in the list that does counting: for each a list of the line's number from zero, then what the expression's first three groups hold, each empty if it holds nothing. All are strings. At most ten thousand lines are returned."
            "(regexp-lines (list \"^([a-z]+)=([0-9]+)\") \"a=1\\nb\\nc=3\")")

(%document! "replace-regexp-lines"
            "editing"
            "text pattern replacement every"
            "Return a list of a text and how many matches were replaced in it, written in digits: in each of its lines the first match of a regular expression, or with every as #t all of them, is replaced. In the replacement & and \\0 stand for what was matched, \\1 to \\9 for its groups, \\n for a new line, \\t for a tab, and \\ before anything else for that character."
            "(replace-regexp-lines \"a=1\" \"([a-z])=([0-9])\" \"\\\\2=\\\\1\" #f)")

(%document! "query-replace-matches"
            "editing"
            "text pattern replacement from to regexp every"
            "Return the matches that query-replace steps through in a text, from byte from while they end by byte to, as strings, three for each: where it starts, where it ends, in digits, and what replaces it. With regexp #t the pattern is a regular expression, whose ^ and $ are of lines, and in the replacement \\& and \\0 stand for what was matched, \\1 to \\9 for its groups and \\\\ for a backslash; otherwise the pattern and the replacement are text as they are. With every #f only the first is returned. A match of nothing is passed over."
            "(query-replace-matches \"a1 a2\" \"a([0-9])\" \"b\\\\1\" 0 5 #t #t)")

(%document! "changed-lines"
            "editing"
            "before after"
            "Return the lines that differ between two texts with as many lines, as lists of the line's number from zero, the old line and the new, all strings. Texts with different numbers of lines are an error."
            "(changed-lines \"one\\ntwo\" \"one\\n2\")")

(define-reload! "dired-mode" "dired-revert")
