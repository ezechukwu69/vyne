;; Version control (M9, steps G1 and G2): C-x g opens the status of a repository, and
;; s, u, S, U and k stage, unstage and discard its changes by file and by hunk.
;; Rust runs Git, reads what it prints and builds and checks patches (vcs.rs); this is
;; what is shown and asked.
;; The Git work runs here, within Git's time limit, as the status of a repository is
;; short to ask for; a task will carry it when it can be slow (see start-task!).

;; By buffer name: a hash of what the buffer shows: its root, kind, the status Git last
;; gave, the folds ("open" and "closed" by key), the hunks asked for and its rows.
(define vc-views (hash))

(define-major-mode "vc-status-mode" "VC status"
  "Read what has changed in a repository, and open its files."
  (list))

(define (vc-view name) (hash-try-get vc-views name))
(define (vc-put! name key value)
  (set! vc-views (hash-insert vc-views name (hash-insert (hash-ref vc-views name) key value))))

(define vc-sections
  (list (list "untracked" "Untracked files")
        (list "unstaged" "Unstaged changes")
        (list "staged" "Staged changes")
        (list "unmerged" "Unmerged")))

;; The rows of a status, from vc-git-status: the head's, then one for each path of its
;; kind, its index and working tree letters, its name and where it came from.
(define (vc-entry-kind entry) (list-ref entry 0))
(define (vc-entry-index entry) (list-ref entry 1))
(define (vc-entry-worktree entry) (list-ref entry 2))
(define (vc-entry-path entry) (list-ref entry 3))
(define (vc-entry-from entry) (list-ref entry 4))

(define (vc-section-entries entries section)
  (filter
   (lambda (entry)
     (define kind (vc-entry-kind entry))
     (cond
       [(equal? section "untracked") (equal? kind "untracked")]
       [(equal? section "unmerged") (equal? kind "unmerged")]
       [(or (equal? kind "untracked") (equal? kind "unmerged")) #f]
       [(equal? section "unstaged") (not (equal? (vc-entry-worktree entry) "."))]
       [else (not (equal? (vc-entry-index entry) "."))]))
   entries))

(define (vc-state-word letter)
  (cond
    [(equal? letter "M") "modified"]
    [(equal? letter "A") "added"]
    [(equal? letter "D") "deleted"]
    [(equal? letter "R") "renamed"]
    [(equal? letter "C") "copied"]
    [(equal? letter "T") "typechange"]
    [else "changed"]))

(define (vc-pad text width)
  (if (< (string-length text) width) (vc-pad (string-append text " ") width) text))

(define (vc-join root rel)
  (if (ends-with? root "/") (string-append root rel) (string-append root "/" rel)))

(define (vc-repo-name root)
  (define parts (filter (lambda (part) (not (equal? part ""))) (split-many root "/")))
  (if (null? parts) "/" (list-ref parts (- (length parts) 1))))

(define (vc-head-line head)
  (define branch (list-ref head 0))
  (define oid (list-ref head 1))
  (define upstream (list-ref head 2))
  (string-append
   "Head: "
   (if (equal? branch "")
       (string-append "detached at " (substring oid 0 (min 7 (string-length oid))))
       branch)
   (if (equal? upstream "")
       ""
       (string-append "  " upstream " ↑" (list-ref head 3) " ↓" (list-ref head 4)))))

;; Whether a fold is open, with what a fold nobody has touched is.
(define (vc-open? view key default)
  (define state (hash-try-get (hash-ref view "open") key))
  (if state (equal? state "open") default))

(define (vc-file-key section path) (string-append "file:" section ":" path))

;; The hunks of a file's diff, asked for once until the next refresh.
(define (vc-hunks! name section path)
  (define key (vc-file-key section path))
  (define cached (hash-try-get (hash-ref (vc-view name) "hunks") key))
  (or cached
      (let ([found (with-handler
                    (lambda (failure) (list))
                    (vc-git-file-hunks (hash-ref (vc-view name) "root") path
                                       (equal? section "staged")))])
        (vc-put! name "hunks"
                 (hash-insert (hash-ref (vc-view name) "hunks") key found))
        found)))

;; What a buffer shows, as its text and its rows: what each line stands for.
(define (vc-layout name)
  (define view (vc-view name))
  (define status (hash-ref view "status"))
  (define lines (list))
  (define rows (list))
  (define (add! line row)
    (set! lines (cons line lines))
    (set! rows (cons row rows)))
  (add! (vc-head-line (car status)) (list "head"))
  (for-each
   (lambda (section)
     (define found (vc-section-entries (cdr status) (car section)))
     (unless (null? found)
       (define open (vc-open? view (string-append "section:" (car section)) #t))
       (add! "" (list "blank"))
       (add! (string-append (if open "▾ " "▸ ") (cadr section)
                            " (" (number->string (length found)) ")")
             (list "section" (car section)))
       (when open
         (for-each (lambda (entry) (vc-add-file! name (car section) entry add!)) found))))
   vc-sections)
  (list (string-join (reverse lines) "\n") (reverse rows)))

(define (vc-add-file! name section entry add!)
  (define path (vc-entry-path entry))
  (define letter
    (if (equal? section "staged") (vc-entry-index entry) (vc-entry-worktree entry)))
  (define from (vc-entry-from entry))
  (add! (string-append
         "  "
         (if (equal? section "untracked") "" (vc-pad (vc-state-word letter) 11))
         (if (equal? from "") "" (string-append from " -> "))
         path)
        (list "file" section path))
  (when (and (member section (list "unstaged" "staged"))
             (vc-open? (vc-view name) (vc-file-key section path) #f))
    (define hunks (vc-hunks! name section path))
    (if (null? hunks)
        (add! "    (no text changes)" (list "note" section path))
        (let loop ([left hunks] [at 0])
          (unless (null? left)
            (define hunk (car left))
            (define start (max 1 (string->number (list-ref hunk 3))))
            (add! (string-append "    " (car hunk)) (list "hunk" section path start at))
            (for-each (lambda (line)
                        (add! (string-append "    " line) (list "hunk-line" section path start at)))
                      (drop hunk 5))
            (loop (cdr left) (+ at 1)))))))

;; The row that stands for the place: a file's hunk is the file's row.
(define (vc-locator row)
  (if (member (car row) (list "hunk" "hunk-line" "note"))
      (list "file" (list-ref row 1) (list-ref row 2))
      row))

(define (vc-index-of rows wanted)
  (let loop ([left rows] [at 0])
    (cond [(null? left) #f]
          [(equal? (car left) wanted) at]
          [else (loop (cdr left) (+ at 1))])))

(define (vc-current-line cx)
  (line-at cx (car (cdr (list-ref (selections cx) (primary-selection cx))))))

(define (vc-row cx)
  (define view (vc-view (buffer-name cx)))
  (define rows (if view (hash-ref view "rows") (list)))
  (define line (vc-current-line cx))
  (and view (< line (length rows)) (list-ref rows line)))

;; Draws a buffer again, with the cursor on the line of a row if there is one, and
;; otherwise on the line it was on.
(define (vc-draw! cx name locator old-line)
  (define laid (vc-layout name))
  (define rows (cadr laid))
  (vc-put! name "rows" rows)
  (define found (and locator (vc-index-of rows locator)))
  (refresh-buffer-text-at! cx name (car laid)
                           (or found (min old-line (- (length rows) 1)))))

(define (vc-ask-status root)
  (with-handler (lambda (failure) (to-string failure)) (vc-git-status root)))

(define (vc-open! cx root kind)
  (define name (string-append "*vc: " (vc-repo-name root) "*"))
  (define status (vc-ask-status root))
  (cond
    [(string? status) (message! cx (string-append "Cannot read the status: " status))]
    [else
     (define before (vc-view name))
     (set! vc-views
           (hash-insert vc-views name
                        (hash "root" root "kind" kind "status" status
                              "open" (if before (hash-ref before "open") (hash))
                              "hunks" (hash) "rows" (list))))
     ;; Modes are chosen by a buffer's name, which here has the repository's in it.
     (%declare-mode-files! name "vc-status-mode")
     (vc-draw! cx name #f 0)
     (display-buffer cx name)]))

(define-command "vc-status" "vc"
  "Show what has changed in the repository of this buffer: its head, then the untracked, unstaged, staged and unmerged files. TAB folds a section or shows a file's changes, n and p move, RET visits, g reads again and q leaves."
  "C-x g"
  (lambda (cx)
    (define view (vc-view (buffer-name cx)))
    (define start (if view (hash-ref view "root") (default-directory cx)))
    (define found (with-handler (lambda (failure) #f) (vc-root start)))
    (if found
        (vc-open! cx (car found) (cadr found))
        (message! cx "Not in a repository"))))
(bind-key "C-x g" "vc-status")

;;; In the buffer

(define-command "vc-toggle-fold" "vc"
  "Fold or unfold the section on this line, or show or hide the changes of the file on it."
  "C-x g TAB"
  (lambda (cx)
    (define row (vc-row cx))
    (define name (buffer-name cx))
    (define kind (and row (car row)))
    (cond
      [(equal? kind "section")
       (define key (string-append "section:" (list-ref row 1)))
       (define open (vc-open? (vc-view name) key #t))
       (vc-put! name "open"
                (hash-insert (hash-ref (vc-view name) "open") key (if open "closed" "open")))
       (vc-draw! cx name row (vc-current-line cx))]
      [(and kind (member kind (list "file" "hunk" "hunk-line" "note")))
       (define section (list-ref row 1))
       (define path (list-ref row 2))
       (define key (vc-file-key section path))
       (cond
         [(equal? section "untracked") (message! cx "A file Git does not know has no changes to show")]
         [(equal? section "unmerged") (message! cx "Resolve a conflict in the file itself")]
         [else
          (define open (vc-open? (vc-view name) key #f))
          (vc-put! name "open"
                   (hash-insert (hash-ref (vc-view name) "open") key (if open "closed" "open")))
          (vc-draw! cx name (vc-locator row) (vc-current-line cx))])]
      [else (message! cx "Nothing to fold here")])))

(define (vc-move! cx step)
  (define view (vc-view (buffer-name cx)))
  (define rows (if view (hash-ref view "rows") (list)))
  (define found
    (let loop ([at (+ (vc-current-line cx) step)])
      (cond
        [(or (< at 0) (>= at (length rows))) #f]
        [(member (car (list-ref rows at)) (list "section" "file" "hunk")) at]
        [else (loop (+ at step))])))
  (cond
    [found (define at (line-start cx found))
           (select! cx (list (list at at)) 0)]
    [else (message! cx "No more here")]))

(define-command "vc-next" "vc" "Move to the next section, file or hunk." "C-x g n"
  (lambda (cx) (vc-move! cx 1)))
(define-command "vc-previous" "vc" "Move to the previous section, file or hunk." "C-x g p"
  (lambda (cx) (vc-move! cx -1)))

(define-command "vc-visit" "vc"
  "Open the file on this line, at the first changed line of the hunk if the cursor is in one."
  "C-x g RET"
  (lambda (cx)
    (define view (vc-view (buffer-name cx)))
    (define row (vc-row cx))
    (cond
      [(and row (member (car row) (list "file" "hunk" "hunk-line" "note")))
       (open-file! cx (vc-join (hash-ref view "root") (list-ref row 2)))
       (when (member (car row) (list "hunk" "hunk-line"))
         (show-at-line! cx (list-ref row 3)))]
      [else (message! cx "Not on a file")])))

(define (vc-reload! cx name)
  (define status (vc-ask-status (hash-ref (vc-view name) "root")))
  (cond
    [(string? status) (message! cx (string-append "Cannot read the status: " status))]
    [else
     (define row (vc-row cx))
     (vc-put! name "status" status)
     (vc-put! name "hunks" (hash))
     (vc-draw! cx name (and row (vc-locator row)) (vc-current-line cx))]))

(define-command "vc-refresh" "vc"
  "Ask Git again and show the status as it is now, keeping the folds and the file the cursor is on."
  "C-x g g"
  (lambda (cx)
    (if (vc-view (buffer-name cx))
        (vc-reload! cx (buffer-name cx))
        (message! cx "Not a status buffer"))))

;;; Staging and discarding

;; The paths of entries: where a renamed file was comes with it in the staged section.
(define (vc-paths-of entries section)
  (apply append
         (map (lambda (entry)
                (if (and (equal? section "staged") (not (equal? (vc-entry-from entry) "")))
                    (list (vc-entry-path entry) (vc-entry-from entry))
                    (list (vc-entry-path entry))))
              entries)))

(define (vc-section-paths view section)
  (vc-paths-of (vc-section-entries (cdr (hash-ref view "status")) section) section))

(define (vc-file-paths view section path)
  (vc-paths-of (filter (lambda (entry) (equal? (vc-entry-path entry) path))
                       (vc-section-entries (cdr (hash-ref view "status")) section))
               section))

;; The paths a row stands for: its file, or every file of its section.
(define (vc-row-paths view row)
  (if (equal? (car row) "section")
      (vc-section-paths view (list-ref row 1))
      (vc-file-paths view (list-ref row 1) (list-ref row 2))))

(define (vc-hunk-row? row) (member (car row) (list "hunk" "hunk-line")))

(define (vc-count-word count)
  (if (= count 1) "1 file" (string-append (number->string count) " files")))

;; Does the thing at point, then reads Git again and says what was done or why not.
(define (vc-finish! cx name failure done)
  (vc-reload! cx name)
  (message! cx (or failure done)))

;; With the mark active and the region on the lines of a hunk: the section, path and
;; place of that hunk, and the places of its changed lines the region touches. "many" if
;; the region reaches beyond one hunk, and #f if it is not on hunks at all.
(define (vc-region-lines cx name)
  (define view (vc-view name))
  (define rows (hash-ref view "rows"))
  (define region (and (mark-active? cx) (%region cx)))
  (define from (and region (line-at cx (car (car region)))))
  (define to
    (and region (min (line-at cx (max (car (car region)) (- (cadr (car region)) 1)))
                     (- (length rows) 1))))
  (define picked
    (if region
        (let loop ([i from] [found (list)])
          (if (> i to) (reverse found) (loop (+ i 1) (cons (cons i (list-ref rows i)) found))))
        (list)))
  (define hunky (filter (lambda (entry) (vc-hunk-row? (cdr entry))) picked))
  (define (place entry) (list (list-ref (cdr entry) 1) (list-ref (cdr entry) 2) (list-ref (cdr entry) 4)))
  (cond
    [(null? hunky) #f]
    [(or (not (= (length hunky) (length picked)))
         (not (= (length (filter (lambda (entry) (equal? (place entry) (place (car hunky)))) hunky))
                 (length hunky))))
     "many"]
    [else
     (define top
       (let loop ([i from])
         (if (and (> i 0) (equal? (car (list-ref rows i)) "hunk-line")) (loop (- i 1)) i)))
     (define hunk (list-ref (vc-hunks! name (car (place (car hunky))) (cadr (place (car hunky))))
                            (caddr (place (car hunky)))))
     (append (place (car hunky))
             (list (filter (lambda (offset)
                             (member (substring (list-ref hunk (+ 5 offset)) 0 1) (list "+" "-")))
                           (map (lambda (entry) (- (car entry) top 1)) (filter (lambda (entry) (equal? (car (cdr entry)) "hunk-line")) hunky)))))]))

(define (vc-lines-word count)
  (if (= count 1) "1 line" (string-append (number->string count) " lines")))

(define (vc-change! cx verb)
  (define name (buffer-name cx))
  (define view (vc-view name))
  (define row (and view (vc-row cx)))
  (define region (and row (vc-region-lines cx name)))
  (cond
    [(not view) (message! cx "Not a status buffer")]
    [(or (not row) (not (member (car row) (list "section" "file" "note" "hunk" "hunk-line"))))
     (message! cx (string-append "Nothing to " verb " here"))]
    [(equal? region "many") (message! cx "The region must lie in one hunk")]
    [(equal? (list-ref row 1) "unmerged") (message! cx "Resolve a conflict in the file itself")]
    [(and (equal? verb "stage") (equal? (list-ref row 1) "staged"))
     (message! cx "Already staged: u unstages it")]
    [(and (equal? verb "unstage") (not (equal? (list-ref row 1) "staged")))
     (message! cx "Not staged: s stages it")]
    [region
     (define path (cadr region))
     (define failure
       (with-handler
        (lambda (failure) (to-string failure))
        (begin
          (vc-git-apply-lines (hash-ref view "root") path (equal? (car region) "staged")
                              (caddr region) verb
                              (list-ref (vc-hunks! name (car region) path) (caddr region))
                              (cadddr region))
          #f)))
     (set-mark-active! cx #f)
     (vc-finish! cx name failure
                 (string-append (if (equal? verb "stage") "Staged " "Unstaged ")
                                (vc-lines-word (length (cadddr region))) " of " path))]
    [else
     (define root (hash-ref view "root"))
     (define section (list-ref row 1))
     (define paths (if (vc-hunk-row? row) (list) (vc-row-paths view row)))
     (define failure
       (with-handler
        (lambda (failure) (to-string failure))
        (begin
          (cond
            [(vc-hunk-row? row)
             (define path (list-ref row 2))
             (define at (list-ref row 4))
             (vc-git-apply-hunk root path (equal? section "staged") at verb
                                (list-ref (vc-hunks! name section path) at))]
            [(equal? verb "stage") (vc-git-stage-files root paths)]
            [else (vc-git-unstage-files root paths)])
          #f)))
     (vc-finish! cx name failure
                 (string-append (if (equal? verb "stage") "Staged " "Unstaged ")
                                (cond [(vc-hunk-row? row) (string-append "a hunk of " (list-ref row 2))]
                                      [(equal? (car row) "section") (vc-count-word (length paths))]
                                      [else (list-ref row 2)])))]))

(define-command "vc-stage" "vc"
  "Stage the hunk, file or section at point: the whole file, new or deleted ones too, or just the hunk."
  "C-x g s"
  (lambda (cx) (vc-change! cx "stage")))
(define-command "vc-unstage" "vc"
  "Unstage the staged hunk, file or section at point, leaving the working files as they are."
  "C-x g u"
  (lambda (cx) (vc-change! cx "unstage")))

(define (vc-change-all! cx verb)
  (define name (buffer-name cx))
  (define view (vc-view name))
  (cond
    [(not view) (message! cx "Not a status buffer")]
    [else
     (define root (hash-ref view "root"))
     (define paths
       (if (equal? verb "stage")
           (append (vc-section-paths view "untracked") (vc-section-paths view "unstaged"))
           (vc-section-paths view "staged")))
     (if (null? paths)
         (message! cx (string-append "Nothing to " verb))
         (vc-finish! cx name
                     (with-handler
                      (lambda (failure) (to-string failure))
                      (begin (if (equal? verb "stage")
                                 (vc-git-stage-files root paths)
                                 (vc-git-unstage-files root paths))
                             #f))
                     (string-append (if (equal? verb "stage") "Staged " "Unstaged ")
                                    (vc-count-word (length paths)))))]))

(define-command "vc-stage-all" "vc"
  "Stage every unstaged and untracked change."
  "C-x g S"
  (lambda (cx) (vc-change-all! cx "stage")))
(define-command "vc-unstage-all" "vc"
  "Unstage everything that is staged, leaving the working files as they are."
  "C-x g U"
  (lambda (cx) (vc-change-all! cx "unstage")))

;; The question asked before anything is lost: no first, so that RET alone keeps it. The
;; data come back with the answer: what is discarded and how many times it was asked.
(define (vc-ask-discard! cx question data)
  (prompt-with-data!
   cx question "vc-discard"
   (list (list "no" "keep it" "" "" question) (list "yes" "discard it" "" "" question))
   data)
  (set-history-order! cx #f))

(define (vc-discard-start! cx)
  (define name (buffer-name cx))
  (define view (vc-view name))
  (define row (and view (vc-row cx)))
  (define region (and row (vc-region-lines cx name)))
  (cond
    [(not view) (message! cx "Not a status buffer")]
    [(or (not row) (not (member (car row) (list "section" "file" "note" "hunk" "hunk-line"))))
     (message! cx "Nothing to discard here")]
    [(equal? region "many") (message! cx "The region must lie in one hunk")]
    [(and region (null? (cadddr region))) (message! cx "No changed lines in the region")]
    [region
     (define staged (equal? (car region) "staged"))
     (vc-ask-discard!
      cx
      (string-append "Discard " (if staged "staged " "") (vc-lines-word (length (cadddr region)))
                     " of " (cadr region) (if staged ", in the index and the file" "") "? ")
      (list "lines" (car region) (cadr region) (number->string (caddr region)) "1"
            (string-join (map number->string (cadddr region)) " ")))]
    [else
     (define section (list-ref row 1))
     (define scope (cond [(vc-hunk-row? row) "hunk"] [(equal? (car row) "section") "section"] [else "file"]))
     (define path (if (equal? scope "section") "" (list-ref row 2)))
     (define paths (if (equal? scope "hunk") (list path) (vc-row-paths view row)))
     (define what
       (cond [(equal? scope "hunk") (string-append "this hunk of " path)]
             [(equal? scope "file") path]
             [else (vc-count-word (length paths))]))
     (cond
       [(equal? section "unmerged") (message! cx "Resolve a conflict in the file itself")]
       [(and (equal? scope "section") (equal? section "staged"))
        (message! cx "Discard staged changes one file at a time, or unstage them with u")]
       [(equal? section "untracked")
        (if (equal? scope "hunk")
            (message! cx "A file Git does not know has no hunks")
            (vc-ask-discard! cx (string-append "Delete " what ", which Git does not know? ")
                             (list scope section path "0" "1")))]
       [else
        (vc-ask-discard!
         cx
         (string-append "Discard " (if (equal? section "staged") "staged " "") "changes to " what
                        (if (equal? section "staged") ", in the index and the file" "") "? ")
         (list scope section path
               (if (equal? scope "hunk") (number->string (list-ref row 4)) "0")
               "1"))])]))

(define (vc-discard-run! cx name data)
  (define view (vc-view name))
  (define root (hash-ref view "root"))
  (define scope (list-ref data 0))
  (define section (list-ref data 1))
  (define path (list-ref data 2))
  (define at (string->number (list-ref data 3)))
  (define staged (equal? section "staged"))
  (define paths
    (if (equal? scope "section")
        (vc-section-paths view section)
        (vc-file-paths view section path)))
  (define failure
    (with-handler
     (lambda (failure) (to-string failure))
     (begin
       (cond
         [(equal? scope "hunk")
          (vc-git-apply-hunk root path staged at "discard" (list-ref (vc-hunks! name section path) at))]
         [(equal? scope "lines")
          (vc-git-apply-lines root path staged at "discard" (list-ref (vc-hunks! name section path) at)
                              (map string->number (split-many (list-ref data 5) " ")))]
         [(equal? section "untracked") (vc-git-delete-untracked root paths)]
         [else (vc-git-discard-files root paths staged)])
       #f)))
  (set-mark-active! cx #f)
  (vc-finish! cx name failure "Discarded"))

(define-command "vc-discard" "vc"
  "Discard the hunk, file or section at point after asking: the changes are put back as the index or the last commit has them, and a file Git does not know is deleted, after asking twice, as there is no bin."
  "C-x g k"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not answer) (vc-discard-start! cx)]
      [(or (not (equal? answer "yes")) (null? data))
       (set-mark-active! cx #f)
       (message! cx "Nothing discarded")]
      [(and (equal? (list-ref data 1) "untracked") (equal? (list-ref data 4) "1"))
       (vc-ask-discard! cx "It cannot be got back: there is no bin. Delete for good? "
                        (append (take data 4) (list "2")))]
      [else (vc-discard-run! cx (buffer-name cx) data)])))

(for-each
 (lambda (binding) (bind-key-in "vc-status-mode" (car binding) (cadr binding)))
 (list (list "TAB" "vc-toggle-fold")
       (list "n" "vc-next")
       (list "p" "vc-previous")
       (list "RET" "vc-visit")
       (list "g" "vc-refresh")
       (list "s" "vc-stage")
       (list "u" "vc-unstage")
       (list "S" "vc-stage-all")
       (list "U" "vc-unstage-all")
       (list "k" "vc-discard")
       (list "q" "quit-window")))

;; Hunks are drawn plainly, each line led by its sign, and coloured by it.
(define (vc-colour name pattern face)
  (font-lock! name (list "mode" "vc-status-mode") pattern face))
(vc-colour "vc-head" "^Head:.*$" 'muted)
(vc-colour "vc-section" "^[▾▸] .*$" 'link)
(vc-colour "vc-hunk" "^    @@.*$" 'accent)
(vc-colour "vc-added" "^    \\+.*$" 'git-added)
(vc-colour "vc-removed" "^    -.*$" 'git-removed)
(vc-colour "vc-note" "^    \\(no text changes\\)$" 'muted)
