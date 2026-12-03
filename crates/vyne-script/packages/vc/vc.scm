;; Version control (M9, step G1): C-x g opens the status of a repository, read only.
;; Rust runs Git and reads what it prints (vcs.rs); this is what is shown and asked.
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
        (for-each
         (lambda (hunk)
           (define start (max 1 (string->number (list-ref hunk 3))))
           (add! (string-append "    " (car hunk)) (list "hunk" section path start))
           (for-each (lambda (line)
                       (add! (string-append "    " line) (list "hunk-line" section path start)))
                     (drop hunk 5)))
         hunks))))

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

(define-command "vc-refresh" "vc"
  "Ask Git again and show the status as it is now, keeping the folds and the file the cursor is on."
  "C-x g g"
  (lambda (cx)
    (define name (buffer-name cx))
    (define view (vc-view name))
    (cond
      [(not view) (message! cx "Not a status buffer")]
      [else
       (define status (vc-ask-status (hash-ref view "root")))
       (cond
         [(string? status) (message! cx (string-append "Cannot read the status: " status))]
         [else
          (define row (vc-row cx))
          (vc-put! name "status" status)
          (vc-put! name "hunks" (hash))
          (vc-draw! cx name (and row (vc-locator row)) (vc-current-line cx))])])))

(for-each
 (lambda (binding) (bind-key-in "vc-status-mode" (car binding) (cadr binding)))
 (list (list "TAB" "vc-toggle-fold")
       (list "n" "vc-next")
       (list "p" "vc-previous")
       (list "RET" "vc-visit")
       (list "g" "vc-refresh")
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
