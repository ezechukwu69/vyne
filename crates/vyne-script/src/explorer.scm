;; The directory explorer: a folder shown as a tree in a panel at the side, whose
;; folders open and close in place. Listing and changing files is done by the
;; functions of directories.rs, in tasks; the questions and reports are dired.scm's.
;; See docs/features/dired.md.

(define %explorer-name "*explorer*")

(define-major-mode "explorer-mode" "Explorer"
  "Show this buffer as the directory explorer."
  (list %explorer-name))

(display-rule! 'explorer (list 'name %explorer-name) (list 'panel-left) 25 #t)
(set-setting-for! (list 'mode 'explorer-mode) 'line-numbers 'off)
;; The folder at the top, ending in / as all folders here do, or #f before the
;; explorer is first shown. Every session shares the one explorer.
(define %explorer-root #f)
(define %explorer-open (hash))
;; By folder: the number of its listing, or 0, its entries, why there is none, the
;; names version control ignores, and what Git says has changed, by name.
(define %explorer-listed (hash))
;; By folder, those being listed, and whether to list once more after that.
(define %explorer-listing (hash))
;; The kind of each row last sent, by its key (the path, with no / at the end of a
;; folder's), and the keys in the order they are shown. A row that names no file, such
;; as "Listing...", has a key ending in // and is in neither.
(define %explorer-kinds (hash))
(define %explorer-order (list))
(define %explorer-model "files")

(define-component "explorer"
  (lambda (state)
    (column
     (text (hash-ref state 'header) 'face 'ui-heading)
     (ui-tree %explorer-model 'label "Files" 'rows 1000
              'on-activate "explorer-open"
              'on-expand "explorer-open"
              'on-collapse "explorer-close-folder")))
  #f
  (hash 'header ""))
(define %explorer-filter "")
(define %explorer-hidden #f)
(define %explorer-ignored #f)
(define %explorer-yanked #f)
;; A file the cursor goes to once the folders it is in are listed.
(define %explorer-follow #f)

;;; Paths.

(define (%explorer-bare folder)
  (substring folder 0 (- (string-length folder) 1)))

(define (%explorer-folder-path path)
  (if (ends-with? path "/") path (string-append path "/")))

;; The folders between the root and a path under it.
(define (%explorer-above root path)
  (let loop ([folder (%explorer-parent path)] [found (list)])
    (if (or (equal? folder root) (not (starts-with? folder root)))
        found
        (loop (%explorer-parent (%explorer-bare folder)) (cons folder found)))))

;;; Drawing. A line is a list of a row of the model and its kind, or #f.

(define (%explorer-folder? entry)
  (equal? (list-ref entry 1) "directory"))

(define (%explorer-shows? entry ignored)
  (and (or %explorer-hidden (not (starts-with? (car entry) ".")))
       (or %explorer-ignored (not (hash-contains? ignored (car entry))))))

(define (%explorer-matches? name)
  (string-contains? (string-downcase name) (string-downcase %explorer-filter)))

(define (%explorer-filtering?)
  (not (equal? %explorer-filter "")))

;; A row that says something, not naming a file.
(define (%explorer-note folder parent text)
  (list (list (string-append folder "/") parent (string-append "  " text) "" #f "") #f))

;; The lines of what is in a folder, whose row is the key `parent` ("" for the top).
(define (%explorer-lines folder parent)
  (define listed (hash-try-get %explorer-listed folder))
  (cond
    [(not listed) (list (%explorer-note folder parent "Listing..."))]
    [(not (equal? (list-ref listed 2) ""))
     (list (%explorer-note folder parent
                           (string-append "Not listed: " (%dired-shown (list-ref listed 2)))))]
    [else
     (define shown
       (filter (lambda (entry) (%explorer-shows? entry (list-ref listed 3)))
               (list-ref listed 1)))
     (define sorted
       (append (filter %explorer-folder? shown)
               (filter (lambda (entry) (not (%explorer-folder? entry))) shown)))
     (%dired-flat
      (map (lambda (entry)
             (define letter (hash-try-get (list-ref listed 4) (car entry)))
             (%explorer-entry-lines folder entry parent letter))
           sorted))]))

;; Git's letter says what changed in words as well as in a face.
(define (%explorer-letter-face letter)
  (cond [(not letter) ""]
        [(equal? letter "U") "git-removed"]
        [(member letter (list "A" "?")) "git-added"]
        [else "git-changed"]))

;; An entry's line and those under it. Filtered, one is kept if its name matches or
;; something shown under it does.
(define (%explorer-entry-lines folder entry parent letter)
  (define folder? (%explorer-folder? entry))
  (define path (string-append folder (car entry)))
  (define inside-name (string-append path "/"))
  (define open (and folder? (hash-contains? %explorer-open inside-name)))
  (define inside
    (if open (%explorer-lines inside-name path) (list)))
  (define kept (if (%explorer-filtering?) (filter cadr inside) inside))
  (define link (list-ref entry 6))
  (define line
    (list (list path parent
                (string-append (list-ref entry 7)
                               (if folder? "/" "")
                               (if (equal? link "") "" (string-append " -> " link))
                               (if letter (string-append "  " letter) ""))
                (if folder? "▣" "■") folder? (%explorer-letter-face letter)
                ;; A file's size at the right of its row.
                (if folder? "" (list-ref entry 4)))
          (list-ref entry 1)))
  (if (or (not (%explorer-filtering?))
          (%explorer-matches? (car entry))
          (not (null? kept)))
      (cons line kept)
      (list)))

;; The folder's own name and what changes the tree: a panel is too narrow for the whole path.
(define (%explorer-header)
  (define bare (and (not (equal? %explorer-root "/")) (%explorer-bare %explorer-root)))
  (%dired-shown
   (string-append
    "  " (if bare (%explorer-base bare) "") "/"
    (if (%explorer-filtering?) (string-append "  filter: " %explorer-filter) "")
    (if %explorer-hidden "  (hidden shown)" "")
    (if %explorer-ignored "  (ignored shown)" ""))))

;; The folders shown as open under the root.
(define (%explorer-folders)
  (filter (lambda (folder) (starts-with? folder %explorer-root))
          (hash-keys->list %explorer-open)))

;; The keys of the open folders under the root: the rows that are open.
(define (%explorer-open-keys)
  (map %explorer-bare
       (filter (lambda (folder) (not (equal? folder %explorer-root))) (%explorer-folders))))

;; Draws the tree. The cursor goes to the file being followed once it is shown, else
;; to the path given in `at` if it is shown, else it stays where it is.
(define (%explorer-render! cx at)
  (define lines (%explorer-lines %explorer-root ""))
  (define rows (map car lines))
  (define kinds
    (foldl (lambda (line found)
             (if (cadr line) (hash-insert found (car (car line)) (cadr line)) found))
           (hash)
           lines))
  (define followed (and %explorer-follow (hash-contains? kinds %explorer-follow) %explorer-follow))
  ;; With nothing more on its way, what is not shown will not be.
  (when (or followed (null? (hash-keys->list %explorer-listing)))
    (set! %explorer-follow #f))
  (define cursor
    (or followed (and (string? at) (hash-contains? kinds at) at) ""))
  (set! %explorer-kinds kinds)
  (set! %explorer-order (map car rows))
  (ui-set-state! cx %explorer-name (hash 'header (%explorer-header)))
  (ui-model-set! cx %explorer-name %explorer-model rows)
  (ui-model-view! cx %explorer-name %explorer-model cursor (%explorer-open-keys))
  (watch-directories! cx %explorer-name (apply %dired-watched (%explorer-folders))))

;;; Listing.

;; Run in a task: for each folder its name, the number of a new listing of it or an
;; empty string, why there is none, and the ignored names with / between them, which
;; no name holds.
(define (%explorer-read folders)
  (%dired-flat
   (map (lambda (folder)
          (with-handler
           (lambda (failure) (list folder "" (to-string failure) ""))
           (let ([number (car (list-directory folder))])
             (list folder (number->string number) ""
                   (string-join (ignored-entries number) "/")))))
        folders)))

;; Run in a task: for each of the lists of a folder and the number of its listing,
;; those two and what has changed in it, each changed name after its letter and with
;; / between them.
(define (%explorer-ask-git folders)
  (%dired-flat
   (map (lambda (folder)
          (append folder
                  (list (string-join
                         (map (lambda (found)
                                (string-append (%dired-git-letter (cadr found)) (car found)))
                              (git-statuses (car folder)))
                         "/"))))
        folders)))

;; The letter of each changed name, from what %explorer-ask-git wrote.
(define (%explorer-letters written)
  (let loop ([rest (split-many written "/")] [found (hash)])
    (cond
      [(null? rest) found]
      [(equal? (car rest) "") (loop (cdr rest) found)]
      [else (define one (car rest))
            (loop (cdr rest)
                  (hash-insert found
                               (substring one 1 (string-length one))
                               (substring one 0 1)))])))

(define (%explorer-list! cx folders)
  (for-each (lambda (folder)
              (set! %explorer-listing (hash-insert %explorer-listing folder #f)))
            folders)
  (start-task! cx "list-directory" "explorer-revert"
               (lambda () (cons "listed" (%explorer-read folders)))))

;; Names to look up.
(define (%explorer-set names)
  (let loop ([rest names] [found (hash)])
    (if (null? rest)
        found
        (loop (cdr rest) (hash-insert found (car rest) #t)))))

;; Takes a listing, and returns whether it could: a later listing of the folder, as
;; dired makes, replaces it before it is read here.
(define (%explorer-keep! folder number why ignored)
  (define new (if (equal? number "") 0 (string->number number)))
  (define old (hash-try-get %explorer-listed folder))
  (define entries
    (if (equal? new 0) (list) (with-handler (lambda (failure) #f) (listing-entries new))))
  (cond
    [(not entries) #f]
    [else
     (unless (and old (> new 0) (< new (car old)))
       ;; What Git last said stands until it has said again.
       (define letters
         (if (and old (setting 'git-indicators)) (list-ref old 4) (hash)))
       (set! %explorer-listed
             (hash-insert %explorer-listed folder
                          (list new entries why (%explorer-set (split-many ignored "/"))
                                letters))))
     #t]))

;; Git has said what has changed in folders, as %explorer-ask-git wrote it. What it
;; says of a listing since replaced is dropped.
(define (%explorer-marked! cx found)
  (define answered (map (lambda (one) (list (car one) (cadr one))) found))
  (set! %explorer-asked
        (filter (lambda (one) (not (member one answered))) %explorer-asked))
  (for-each (lambda (one)
              (define folder (car one))
              (define old (hash-try-get %explorer-listed folder))
              (when (and old (equal? (number->string (car old)) (cadr one)))
                (set! %explorer-listed
                      (hash-insert %explorer-listed folder
                                   (list (car old) (list-ref old 1) (list-ref old 2)
                                         (list-ref old 3)
                                         (%explorer-letters (list-ref one 2)))))))
            found)
  (when (member %explorer-name (buffer-names cx))
    (%explorer-render! cx #f)))

;; The task last asking Git, and the folders asked about and not yet answered, each
;; with the number of its listing.
(define %explorer-asking #f)
(define %explorer-asked (list))

;; Asks Git about folders just listed, together with those still unanswered whose
;; listings stand, so that the task this overtakes can be stopped.
(define (%explorer-start-git! cx listed)
  (define folders (map car listed))
  (define (stands? one)
    (define held (hash-try-get %explorer-listed (car one)))
    (and held
         (not (member (car one) folders))
         (equal? (number->string (car held)) (cadr one))))
  (define asked (append listed (filter stands? %explorer-asked)))
  (when %explorer-asking (cancel-task! cx %explorer-asking))
  (set! %explorer-asked asked)
  (set! %explorer-asking
        (start-task! cx "git" "explorer-revert"
                     (lambda () (cons "marked" (%explorer-ask-git asked))))))

;; Listings have arrived, as %explorer-read gave them.
(define (%explorer-listed! cx found)
  (define again (list))
  (define listed (list))
  (for-each (lambda (one)
              (define folder (car one))
              (define changed (hash-try-get %explorer-listing folder))
              (set! %explorer-listing (hash-remove %explorer-listing folder))
              (define kept
                (%explorer-keep! folder (cadr one) (list-ref one 2) (list-ref one 3)))
              (when (and kept (not (equal? (cadr one) "")))
                (set! listed (cons (list folder (cadr one)) listed)))
              (when (or (not kept) changed)
                (set! again (cons folder again))))
            found)
  (unless (null? again) (%explorer-list! cx again))
  (when (and (setting 'git-indicators) (not (null? listed)))
    (%explorer-start-git! cx listed))
  ;; One that has been killed stays killed.
  (when (member %explorer-name (buffer-names cx))
    (%explorer-render! cx #f)))

(define (%explorer-open! folder)
  (set! %explorer-open (hash-insert %explorer-open folder #t)))

(define (%explorer-close! folder)
  (set! %explorer-open (hash-remove %explorer-open folder)))

;; Shows the explorer with a folder at the top, on a file's line if one under it is
;; given.
(define (%explorer-show! cx root file)
  (set! %explorer-root (%explorer-folder-path root))
  (define under (and file (starts-with? file %explorer-root) file))
  (define opened
    (cons %explorer-root (if under (%explorer-above %explorer-root under) (list))))
  (set! %explorer-follow under)
  (for-each %explorer-open! opened)
  ;; Added here rather than at the start, so that until the explorer is used nothing
  ;; runs each time a buffer is switched.
  (add-hook! "buffer-switched-hook" "explorer-follow" %explorer-follow!)
  (%explorer-list! cx opened)
  (ui-open! cx "explorer" %explorer-name)
  (%explorer-render! cx #f))

;;; The row a command is about.

(define (%explorer-here? cx)
  (cond
    [(not (equal? (buffer-name cx) %explorer-name))
     (message! cx "Not the explorer")
     #f]
    [else #t]))

;; The row of the cursor, a list of its path and kind, or #f on the first line and on
;; one that names no file.
(define (%explorer-row-at cx)
  (define key (ui-model-cursor cx %explorer-name %explorer-model))
  (define kind (hash-try-get %explorer-kinds key))
  (and kind (list key kind)))

;; The row of the cursor, or #f after saying why there is none.
(define (%explorer-row cx)
  (and (%explorer-here? cx)
       (or (%explorer-row-at cx)
           (begin (message! cx "No file on this line") #f))))

;; The folder at the cursor, or the one its file is in, or the root on the first line.
(define (%explorer-target cx)
  (and (%explorer-here? cx)
       (let ([row (%explorer-row-at cx)])
         (cond
           [(not row) %explorer-root]
           [(equal? (cadr row) "directory") (string-append (car row) "/")]
           [else (%explorer-parent (car row))]))))

(set! %explorer-reread
      (lambda (cx)
        (when %explorer-root (%explorer-list! cx (%explorer-folders)))))

(set! %explorer-directory
      (lambda (cx)
        (and %explorer-root
             (equal? (buffer-name cx) %explorer-name)
             (%explorer-target cx))))

;; Draws again, with the cursor on the path it was on.
(define (%explorer-redraw! cx)
  (define row (%explorer-row-at cx))
  (%explorer-render! cx (and row (car row))))

;;; Commands that move and open.

(define-command "explorer" "files"
  "Show a folder as a tree in a panel at the side, with the file you are on in it: the project's folder, or the file's own outside a project."
  "C-x C-j q"
  (lambda (cx)
    (define file
      (and (not (equal? (buffer-name cx) %explorer-name)) (buffer-path cx)))
    (define keep
      (and %explorer-root (or (not file) (starts-with? file %explorer-root))))
    (%explorer-show! cx (if keep %explorer-root (or (current-project cx) (default-directory cx))) file)))
(bind-key "C-x C-j" "explorer")

(define-command "find-directory" "files"
  "Show a directory, as a listing or in the explorer, as the setting directory-view says. Vyne runs it when a directory is opened; a command of this name of your own takes its place."
  "M-x f i n d - d i r e c t o r y RET"
  (lambda (cx)
    (define data (command-data cx))
    (define listing (%dired-wanted? cx))
    (cond
      [(null? data) (open-file! cx (default-directory cx))]
      [(and (not listing) (member (setting 'directory-view) (list 'explorer "explorer")))
       (%explorer-show! cx (car data) #f)]
      [else (unless (null? (cdr data)) (use-other-window! cx))
            (%dired-show! cx (car data))])))

;; What the surface says happened, when it runs a command: its event, else "".
(define (%explorer-event cx)
  (define data (command-data cx))
  (if (and (pair? data) (= (length data) 4)) (list-ref data 2) ""))

(define-command "explorer-open" "files"
  "Open the file on this line in the main window, or open or close the folder."
  "C-x C-j RET q"
  (lambda (cx)
    (define row (%explorer-row cx))
    (define event (%explorer-event cx))
    (when row
      (cond
        [(equal? (cadr row) "directory")
         (let ([folder (string-append (car row) "/")])
           (cond
             ;; The surface has opened it already, and says so.
             [(equal? event "expand") (unless (hash-contains? %explorer-open folder)
                                        (%explorer-open! folder)
                                        (%explorer-list! cx (list folder)))]
             [(hash-contains? %explorer-open folder) (%explorer-close! folder)]
             [else (%explorer-open! folder)
                   (%explorer-list! cx (list folder))])
           (%explorer-render! cx #f))]
        ;; Reading a pipe or a socket would never end.
        [(equal? (cadr row) "other") (message! cx "Not a file Vyne can open")]
        [else (use-other-window! cx)
              (preview-tab! cx)
              ;; A link may lead to a directory, which is then shown as is usual.
              (%dired-wanted? cx)
              (open-file! cx (car row))]))))

(define-command "explorer-close-folder" "files"
  "Close the folder on this line, or else the one this line is in."
  "C-x C-j h q"
  (lambda (cx)
    (define row (%explorer-row cx))
    (when row
      (let ([own (string-append (car row) "/")]
            [parent (%explorer-parent (car row))])
        (cond
          [(and (equal? (cadr row) "directory") (hash-contains? %explorer-open own))
           (%explorer-close! own)
           (%explorer-render! cx #f)]
          [(equal? parent %explorer-root) (message! cx "In the top folder: ^ goes up")]
          [else (%explorer-close! parent)
                (%explorer-render! cx (%explorer-bare parent))])))))

;; Moves the cursor of the tree by rows, which the keys n j p k did on lines of text.
(define (%explorer-step! cx step)
  (when (%explorer-here? cx)
    (define order %explorer-order)
    (define key (ui-model-cursor cx %explorer-name %explorer-model))
    (define here
      (let loop ([rest order] [n 0])
        (cond [(null? rest) #f]
              [(equal? (car rest) key) n]
              [else (loop (cdr rest) (+ n 1))])))
    (unless (null? order)
      (define to
        (cond [here (max 0 (min (- (length order) 1) (+ here step)))]
              [(> step 0) 0]
              [else (- (length order) 1)]))
      (ui-model-view! cx %explorer-name %explorer-model (list-ref order to)
                      (%explorer-open-keys)))))

(define-command "explorer-next" "files"
  "Move the cursor to the next row of the explorer."
  "C-x C-j n q"
  (lambda (cx) (%explorer-step! cx 1)))

(define-command "explorer-previous" "files"
  "Move the cursor to the row before it in the explorer."
  "C-x C-j p q"
  (lambda (cx) (%explorer-step! cx -1)))

(define-command "explorer-up" "files"
  "Show the folder above the one at the top."
  "C-x C-j ^ q"
  (lambda (cx)
    (when (%explorer-here? cx)
      (if (equal? %explorer-root "/")
          (message! cx "Already at the top")
          (let ([old (%explorer-bare %explorer-root)])
            (%explorer-show! cx (%explorer-parent old) old))))))

(define-command "explorer-set-root" "files"
  "Put the folder on this line, or the one its file is in, at the top."
  "C-x C-j . q"
  (lambda (cx)
    (define folder (%explorer-target cx))
    (when folder (%explorer-show! cx folder #f))))

(define-command "explorer-collapse-all" "files"
  "Close every folder in the explorer."
  "C-x C-j Z q"
  (lambda (cx)
    (when (%explorer-here? cx)
      (set! %explorer-open (hash %explorer-root #t))
      (%explorer-render! cx #f))))

(define-command "explorer-toggle-hidden" "files"
  "Show the files whose names begin with a dot, or hide them again."
  "C-x C-j H q"
  (lambda (cx)
    (when (%explorer-here? cx)
      (set! %explorer-hidden (not %explorer-hidden))
      (%explorer-redraw! cx))))

(define-command "explorer-toggle-ignored" "files"
  "Show the files that .gitignore files leave out, or hide them again."
  "C-x C-j I q"
  (lambda (cx)
    (when (%explorer-here? cx)
      (set! %explorer-ignored (not %explorer-ignored))
      (%explorer-redraw! cx))))

;;; Filtering: each key typed is handed to explorer-filter until one ends it.

(define (%explorer-read-filter! cx)
  (message! cx (string-append "Filter: " %explorer-filter))
  (read-key-sequence! cx "explorer-filter"))

(define (%explorer-filter! cx filter-text)
  (set! %explorer-filter filter-text)
  (define first
    (let loop ([rest (%explorer-lines %explorer-root "")])
      (cond [(null? rest) #f]
            [(and (cadr (car rest))
                  (%explorer-matches? (%explorer-base (car (car (car rest))))))
             (car (car (car rest)))]
            [else (loop (cdr rest))])))
  (%explorer-render! cx first)
  (%explorer-read-filter! cx))

(define (%explorer-typed! cx keys command)
  (define size (string-length %explorer-filter))
  (cond
    [(equal? keys "SPC") (%explorer-filter! cx (string-append %explorer-filter " "))]
    [(equal? (string-length keys) 1)
     (%explorer-filter! cx (string-append %explorer-filter keys))]
    [(and (equal? keys "DEL") (> size 0))
     (%explorer-filter! cx (substring %explorer-filter 0 (- size 1)))]
    [(member keys (list "RET" "DEL"))
     (message! cx (if (equal? size 0) "Filter off" "Filter kept: / changes it"))]
    ;; Any other key ends the typing and does what it always does.
    [(not (equal? command "")) (run-command! cx command)]
    [else (message! cx (string-append keys " is undefined"))]))

(define-command "explorer-filter" "files"
  "Show only the names that hold what you type, in the folders that are open. RET keeps the filter, and DEL takes a character back."
  "C-x C-j / RET q"
  (lambda (cx)
    (define told (command-data cx))
    (cond
      [(not (equal? (buffer-name cx) %explorer-name)) (message! cx "Not the explorer")]
      [(null? told) (%explorer-read-filter! cx)]
      [else (%explorer-typed! cx (car told) (cadr told))])))

;;; Changing files.

;; Run in a task: makes the changes, to the listing of a number, or with a folder in
;; its place to a listing of it made for them.
(define (%explorer-applied done listing changes)
  (define outcomes
    (with-handler
     (lambda (failure)
       (map (lambda (change) (list (cadr change) (to-string failure))) changes))
     (apply-file-changes
      (if (string? listing) (car (list-directory listing)) listing)
      changes)))
  (define refused
    (or (not (equal? (length outcomes) (length changes)))
        (member "" (map car outcomes))))
  (append (list (if refused "refused" "changed") done) (%dired-flat outcomes)))

(define (%explorer-apply! cx done listing changes)
  (if (string? listing)
      (%explorer-run! cx done listing changes)
      ;; Servers are asked first, so that what imports a file can be put right.
      (ask-servers-before-files!
       cx
       (if (null? (check-file-changes listing changes))
           (planned-file-changes listing changes)
           (list))
       "explorer-revert"
       (append (list done (number->string listing)) (%dired-flat changes)))))

(define (%explorer-run! cx done listing changes)
  (start-task! cx "file changes" "explorer-revert"
               (lambda () (%explorer-applied done listing changes))))

(define (%explorer-changed! cx data)
  (define changes (take-file-changes))
  (%files-changed! cx changes)
  (define done (cadr data))
  (define outcomes (%dired-cut (drop data 2) 2))
  (define failed (filter (lambda (outcome) (not (equal? (cadr outcome) ""))) outcomes))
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
     (message! cx (string-append "Not " done "; see *file changes*"))])
  ;; The listing changed from is used up. The cursor goes to what was made or
  ;; renamed, its folders opened if need be.
  (when %explorer-root
    (let ([made (filter (lambda (path) (starts-with? path %explorer-root))
                        (map cadr changes))])
      (unless (null? made)
        (for-each %explorer-open! (%explorer-above %explorer-root (car made)))
        (set! %explorer-follow (car made))))
    (%explorer-list! cx (%explorer-folders))))

;; What a command about the file on this line keeps: its folder's listing, its name
;; and its folder, as strings; or #f after saying why there is none.
(define (%explorer-subject cx)
  (define row (%explorer-row cx))
  (and
   row
   (let* ([folder (%explorer-parent (car row))]
          [listed (hash-try-get %explorer-listed folder)])
     (cond
       [(or (not listed) (equal? (car listed) 0) (hash-contains? %explorer-listing folder))
        (message! cx "The folder is being read again: try once more")
        #f]
       [else
        (list (number->string (car listed)) (%explorer-base (car row)) folder
              (cadr row))]))))

(define (%explorer-change! cx done number change)
  (define changes (list change))
  (when (%dired-sound? cx number changes)
    (%explorer-apply! cx done number changes)))

(define-command "explorer-add" "files"
  "Make an empty file, or a folder if the name ends in /, in the folder at the cursor. Nothing is written over."
  "C-x C-j a C-g q"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (cond
      [answer (%explorer-apply! cx "created" (car (command-data cx))
                                (list (list "create" answer "")))]
      [else
       (define folder (%explorer-target cx))
       (when folder
         (prompt-text! cx "Add (end with / for a folder): " "explorer-add" "")
         (%prompt-keep! cx (list folder)))])))

(define-command "explorer-rename" "files"
  "Give the file or folder on this line another name. Nothing is written over."
  "C-x C-j r C-g q"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (cond
      [answer
       (define data (command-data cx))
       (define name (list-ref data 1))
       (define folder (list-ref data 2))
       (cond
         [(equal? answer name) (message! cx "Nothing renamed")]
         [(or (member answer (list "" "." "..")) (string-contains? answer "/"))
          (message! cx "That cannot be a name: m moves a file")]
         [else
          (%explorer-change! cx "renamed" (string->number (car data))
                             (list "move" name (string-append folder answer)))])]
      [else
       (define subject (%explorer-subject cx))
       (when subject
         (prompt-text! cx "Rename to: " "explorer-rename" (cadr subject))
         (%prompt-keep! cx subject))])))

(define (%explorer-transfer! cx command operation verb done)
  (define answer (prompt-answer cx))
  (cond
    [answer
     (define data (command-data cx))
     (define name (list-ref data 1))
     (define to (if (ends-with? answer "/") (string-append answer name) answer))
     (%explorer-change! cx done (string->number (car data)) (list operation name to))]
    [else
     (define subject (%explorer-subject cx))
     (when subject
       (prompt-file! cx (string-append verb " " (%dired-shown (cadr subject)) " to: ")
                     command (list-ref subject 2))
       (%prompt-keep! cx subject))]))

(define-command "explorer-copy" "files"
  "Copy the file or folder on this line. Nothing is written over."
  "C-x C-j c C-g q"
  (lambda (cx) (%explorer-transfer! cx "explorer-copy" "copy" "Copy" "copied")))

(define-command "explorer-move" "files"
  "Move the file or folder on this line. Nothing is written over."
  "C-x C-j m C-g q"
  (lambda (cx) (%explorer-transfer! cx "explorer-move" "move" "Move" "moved")))

(define-command "explorer-delete" "files"
  "Delete the file or folder on this line, after asking. A folder goes with everything in it."
  "C-x C-j d C-g q"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (cond
      [(equal? answer "yes")
       (define data (command-data cx))
       (%explorer-change! cx "deleted" (string->number (car data))
                          (list "delete" (cadr data) ""))]
      [answer (%dired-put-away! cx)
              (message! cx "Nothing deleted")]
      [else
       (define subject (%explorer-subject cx))
       (when subject
         (let* ([name (cadr subject)]
                [whole (if (equal? (list-ref subject 3) "directory")
                           (string-append name "/ and everything in it")
                           name)])
           (when (%dired-sound? cx (string->number (car subject))
                                (list (list "delete" name "")))
             (%dired-report! cx "To be deleted for good:" (list whole))
             (%dired-confirm! cx (string-append "Delete " (%dired-shown whole) "? ")
                              "explorer-delete" subject))))])))

(define-command "explorer-copy-path" "files"
  "Copy the full path on this line, to be yanked as text or pasted with P."
  "C-x C-j y q"
  (lambda (cx)
    (define row (%explorer-row cx))
    (when row
      (copy! cx (list (car row)))
      (set! %explorer-yanked (car row))
      (message! cx (string-append "Copied " (%dired-shown (car row)))))))

(define-command "explorer-paste" "files"
  "Copy the file or folder whose path was last copied with y into the folder at the cursor. Nothing is written over."
  "C-x C-j P q"
  (lambda (cx)
    (define folder (%explorer-target cx))
    (cond
      [(not folder) #f]
      [(not %explorer-yanked) (message! cx "Nothing to paste: y copies a path")]
      [else
       (define name (%explorer-base %explorer-yanked))
       (%explorer-apply! cx "pasted" (%explorer-parent %explorer-yanked)
                         (list (list "copy" name (string-append folder name))))])))

(define-command "explorer-revert" "files"
  "Read the folders that are open in the explorer again."
  "C-x C-j g q"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(null? data)
       (cond
         [(not (and %explorer-root (equal? (buffer-name cx) %explorer-name)))
          (message! cx "Not the explorer")]
         [else (%explorer-list! cx (%explorer-folders))
               (%explorer-redraw! cx)])]
      [(equal? (car data) "listed") (%explorer-listed! cx (%dired-cut (cdr data) 4))]
      [(equal? (car data) "marked") (%explorer-marked! cx (%dired-cut (cdr data) 3))]
      [(equal? (car data) "asked")
       (%explorer-run! cx
                       (string-append (list-ref data 2) (list-ref data 1))
                       (string->number (list-ref data 3))
                       (%dired-cut (drop data 4) 3))]
      [else (%explorer-changed! cx data)])))

;;; What changes the explorer by itself.

(define (%explorer-on-change! cx)
  (define data (hook-data cx))
  (when (and %explorer-root (equal? (car data) %explorer-name))
    (let* ([folder (%explorer-folder-path (cadr data))]
           [git (%git-directory %explorer-root)])
      (cond
        ;; Git has written: what every folder shows may have changed.
        [(and git (equal? folder (%explorer-folder-path git)))
         (%explorer-list! cx (%explorer-folders))]
        [(hash-contains? %explorer-listing folder)
         (set! %explorer-listing (hash-insert %explorer-listing folder #t))]
        [else (%explorer-list! cx (list folder))]))))
(add-hook! "directory-changed-hook" "explorer" %explorer-on-change!)

;; Opens the way to the file you have come to, while the explorer is on screen.
(define (%explorer-follow! cx)
  (define file (and (setting 'explorer-follow) %explorer-root (buffer-path cx)))
  (when (and file
             (starts-with? file %explorer-root)
             (member %explorer-name
                     (map (lambda (window) (window-buffer cx window)) (window-ids cx))))
    (let* ([above (%explorer-above %explorer-root file)]
           [missing (filter (lambda (folder) (not (hash-contains? %explorer-listed folder)))
                            above)])
      (for-each %explorer-open! above)
      (set! %explorer-follow file)
      (unless (null? missing) (%explorer-list! cx missing))
      (%explorer-render! cx #f))))

(bind-key-in "explorer-mode" "n" "explorer-next")
(bind-key-in "explorer-mode" "j" "explorer-next")
(bind-key-in "explorer-mode" "p" "explorer-previous")
(bind-key-in "explorer-mode" "k" "explorer-previous")
(bind-key-in "explorer-mode" "RET" "explorer-open")
(bind-key-in "explorer-mode" "l" "explorer-open")
(bind-key-in "explorer-mode" "h" "explorer-close-folder")
(bind-key-in "explorer-mode" "^" "explorer-up")
(bind-key-in "explorer-mode" "DEL" "explorer-up")
(bind-key-in "explorer-mode" "." "explorer-set-root")
(bind-key-in "explorer-mode" "Z" "explorer-collapse-all")
(bind-key-in "explorer-mode" "H" "explorer-toggle-hidden")
(bind-key-in "explorer-mode" "I" "explorer-toggle-ignored")
(bind-key-in "explorer-mode" "/" "explorer-filter")
(bind-key-in "explorer-mode" "a" "explorer-add")
(bind-key-in "explorer-mode" "r" "explorer-rename")
(bind-key-in "explorer-mode" "c" "explorer-copy")
(bind-key-in "explorer-mode" "m" "explorer-move")
(bind-key-in "explorer-mode" "d" "explorer-delete")
(bind-key-in "explorer-mode" "y" "explorer-copy-path")
(bind-key-in "explorer-mode" "P" "explorer-paste")
(bind-key-in "explorer-mode" "g" "explorer-revert")
(bind-key-in "explorer-mode" "q" "quit-window")

(define-reload! "explorer-mode" "explorer-revert")

(define-key-row! "*explorer*"
  (list (list "RET" "open") (list "h" "close folder") (list "n p" "move") (list "a" "new") (list "r" "rename")
        (list "d" "delete…") (list "/" "filter") (list "." "root here") (list "q" "leave")))

;; The row of keys at the foot, as the explorer's is, for a directory listing.
(define-key-row! (lambda (cx) (hash-try-get %dired (buffer-name cx)))
  (list (list "RET" "open") (list "n p" "move") (list "m u" "mark") (list "d" "flag delete")
        (list "x" "delete flagged") (list "q" "leave")))

;; A picture opened in a window: its zoom keys are the core's (the picture's surface takes them).
(define-major-mode "image-mode" "Image"
  "Show this buffer as a picture." (list "*.png" "*.jpg" "*.jpeg" "*.gif" "*.webp" "*.bmp"))
(define-key-row!
  (lambda (cx)
    (define name (string-downcase (buffer-name cx)))
    (and (member #t (map (lambda (extension) (ends-with? name extension))
                         (list ".png" ".jpg" ".jpeg" ".gif" ".webp" ".bmp")))
         #t))
  (list (list "+ -" "zoom") (list "0" "fit") (list "1" "actual size")))
