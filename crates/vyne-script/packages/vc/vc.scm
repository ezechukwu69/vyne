;; Version control (M9, steps G1 and G2): C-x g opens the status of a repository, and
;; s, u, S, U and k stage, unstage and discard its changes by file and by hunk.
;; Rust runs Git, reads what it prints and builds and checks patches (vcs.rs); this is
;; what is shown and asked.
;; The Git work runs here, within Git's time limit, as the status of a repository is
;; short to ask for; a task will carry it when it can be slow (see start-task!).

;; Where a file Git does not know goes when it is discarded: "" for the system's trash,
;; "none" for none (the file is deleted, after two questions), or a directory used as one.
(define-setting 'vc-trash "")
(document-setting! 'vc-trash
  "Where an untracked file goes when it is discarded from the status buffer, and a new file whose staging is discarded: empty for the system's trash (the user's .Trash on macOS, the freedesktop trash elsewhere, when it is on the repository's disk and may be used), none to delete the file for good after two questions, or the full path of a directory to use as a trash.")

;; By buffer name: a hash of what the buffer shows: its root, kind, the status Git last
;; gave, the folds ("open" and "closed" by key), the hunks asked for and its rows.
(define vc-views (hash))

(define-major-mode "vc-status-mode" "Git status"
  "Read what has changed in a repository, and open its files."
  (list))

(define (vc-view name) (hash-try-get vc-views name))
(define (vc-put! name key value)
  (set! vc-views (hash-insert vc-views name (hash-insert (hash-ref vc-views name) key value))))

;; A status segment that draws several chips says them as one text with this between them (the
;; client splits it): the segments of a line are few.
(define vc-chip-gap (string (integer->char 8291)))
(define (vc-chips parts)
  (define found (filter string? parts))
  (and (pair? found) (string-join found vc-chip-gap)))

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
    [(equal? letter "A") "new file"]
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

;; The head's rows: the branch and the subject of HEAD, then the upstream and how far
;; ahead and behind it, if there is one.
(define (vc-head-lines head recent)
  (define branch (list-ref head 0))
  (define oid (list-ref head 1))
  (define upstream (list-ref head 2))
  (append
   (list (string-append
          "Head:     "
          (if (equal? branch "")
              (string-append "detached at " (substring oid 0 (min 7 (string-length oid))))
              branch)
          (if (null? recent) "" (string-append "  " (cadr (car recent))))))
   (if (equal? upstream "")
       (list)
       (list (string-append "Upstream: " upstream "  ↑" (list-ref head 3) " ↓" (list-ref head 4))))))

;; Whether a fold is open, with what a fold nobody has touched is.
(define (vc-open? view key default)
  (define state (hash-try-get (hash-ref view "open") key))
  (if state (equal? state "open") default))

(define (vc-file-key section path) (string-append "file:" section ":" path))

;; The hunks of a file's diff, asked for once until the next refresh.
;; What Git has no plain diff for is read as Rust makes it: a file Git does not know, as all
;; added; an unmerged one, as a change from our side to theirs for each conflict; a staged
;; rename, with the edits made along with the move.
(define (vc-read-hunks root section path from)
  (cond
    [(equal? section "untracked") (vc-git-untracked-hunks root path)]
    [(equal? section "unmerged") (vc-git-unmerged-hunks root path)]
    [(and (equal? section "staged") (not (equal? from ""))) (vc-git-renamed-hunks root from path)]
    [else (vc-git-file-hunks root path (equal? section "staged"))]))

;; Where a renamed or copied file came from: "" for any other.
(define (vc-from-of status section path)
  (define found
    (filter (lambda (entry) (equal? (vc-entry-path entry) path)) (vc-section-entries (cdr status) section)))
  (if (null? found) "" (vc-entry-from (car found))))

;; The hunks are a list of rows, or the reason they cannot be shown, a string.
(define (vc-hunks! name section path)
  (define key (vc-file-key section path))
  (define cached (hash-try-get (hash-ref (vc-view name) "hunks") key))
  (or cached
      (let ([found (with-handler
                    (lambda (failure) (vc-g7-plain failure))
                    (vc-read-hunks (hash-ref (vc-view name) "root") section path
                                   (vc-from-of (hash-ref (vc-view name) "status") section path)))])
        (vc-put! name "hunks"
                 (hash-insert (hash-ref (vc-view name) "hunks") key found))
        found)))

;; What a buffer shows, as its text and its rows: what each line stands for.
(define (vc-layout name)
  (define view (vc-view name))
  (define status (hash-ref view "status"))
  (define lines (list))
  (define rows (list))
  (define specs (list))
  ;; A line may bring the faces of its parts: see refresh-buffer-text-faced-at!.
  (define (add! line row . faces)
    (unless (null? faces)
      (set! specs (cons (car faces) (cons (number->string (length lines)) specs))))
    (set! lines (cons line lines))
    (set! rows (cons row rows)))
  (for-each (lambda (line) (add! line (list "head")))
            (vc-head-lines (car status) (hash-ref view "recent")))
  ;; The pull request of the branch, from the forge's local store only: never the network.
  (let ([pull (with-handler (lambda (failure) "") (forge-pull-line (hash-ref view "root") (setting 'forge-hosts)))])
    (unless (equal? pull "") (add! (string-append "Pull:     " pull) (list "head"))))
  (for-each (lambda (line) (add! line (list "head")))
            (vc-operation-lines (hash-ref view "operation")))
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
  (define stashes (hash-ref view "stashes"))
  (unless (null? stashes)
    (add! "" (list "blank"))
    (add! (string-append (if (vc-open? view "section:stashes" #f) "▾ " "▸ ") "Stashes ("
                         (number->string (length stashes)) ")")
          (list "section" "stashes"))
    (when (vc-open? view "section:stashes" #f)
      (for-each (lambda (row)
                  (add! (string-append "  " (vc-pad (car row) 10) " " (cadr row) (if (equal? (caddr row) "") "" (string-append "  " (caddr row))))
                        (list "stash" (car row))))
                stashes)))
  (define recent (hash-ref view "recent"))
  (unless (null? recent)
    (add! "" (list "blank"))
    (add! (string-append (if (vc-open? view "section:recent" #f) "▾ " "▸ ") "Recent commits ("
                         (number->string (length recent)) ")")
          (list "section" "recent"))
    (when (vc-open? view "section:recent" #f)
      (for-each (lambda (row) (add! (string-append "  " (car row) " " (cadr row)) (list "commit" (car row))))
                recent)))
  (list (string-join (reverse lines) "\n") (reverse rows) (reverse specs)))

(define (vc-foldable? section) (member section (list "untracked" "unstaged" "staged" "unmerged")))

;; "+N −M" for a file, from the counts Git gave: nothing for a binary file or none.
(define (vc-count-text view section path)
  (define found (hash-try-get (hash-ref view "numstat") (vc-file-key section path)))
  (if found (string-append "  +" (car found) " −" (cadr found)) ""))

(define (vc-add-file! name section entry add!)
  (define path (vc-entry-path entry))
  (define letter
    (if (equal? section "staged") (vc-entry-index entry) (vc-entry-worktree entry)))
  (define from (vc-entry-from entry))
  (define open (and (vc-foldable? section) (vc-open? (vc-view name) (vc-file-key section path) #f)))
  (add! (string-append
         (cond [(not (vc-foldable? section)) "  "] [open "▾ "] [else "▸ "])
         (vc-pad (cond [(equal? section "untracked") "new"] [(equal? section "unmerged") "conflict"] [else (vc-state-word letter)]) 11)
         (if (equal? from "") "" (string-append from " -> "))
         path
         (vc-count-text (vc-view name) section path))
        (list "file" section path))
  (when open
    (define hunks (vc-hunks! name section path))
    (if (or (string? hunks) (null? hunks))
        (add! (cond [(string? hunks) (string-append "    (" hunks ")")]
                    [(equal? section "untracked") "    (empty, binary or not a plain file)"]
                    [(equal? section "unmerged") "    (no conflict markers in the file)"]
                    [else "    (no text changes)"])
              (list "note" section path))
        (let loop ([left hunks] [at 0])
          (unless (null? left)
            (define hunk (car left))
            (define start (max 1 (string->number (list-ref hunk 3))))
            (add! (string-append "  " (car hunk)) (list "hunk" section path start at))
            ;; One line of text for each line of the hunk, so that a row stands for a line
            ;; as before; Rust draws them with the syntax and word faces.
            (let draw ([drawn (vc-hunk-draw path (drop hunk 5))])
              (unless (null? drawn)
                (add! (car drawn) (list "hunk-line" section path start at) (cadr drawn))
                (draw (cddr drawn))))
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
  (refresh-buffer-text-faced-at! cx name (car laid)
                                 (or found (min old-line (- (length rows) 1)))
                                 (caddr laid)))

;; The lines added and removed in each file, by file key, from one call for the whole
;; status: none if Git fails, and none for a binary file.
(define (vc-numstat-of rows)
  (foldl (lambda (row found)
           (if (equal? (list-ref row 2) "-")
               found
               (hash-insert found (vc-file-key (car row) (cadr row))
                            (list (list-ref row 2) (list-ref row 3)))))
         (hash)
         rows))

;; The latest commits: none for a repository without any, or if Git fails.
(define (vc-recent root) (with-handler (lambda (failure) (list)) (vc-git-recent root 10)))

;;; Reading the status on a task (G1)

;; The status, the recent commits, the lines counted, the operation going on and the
;; changes of every file that is open are read together, on a task, as strings in a list:
;; the buffer, "ok", how many rows of each (status, recent, numstat, files), those rows
;; one after another, the operation's six strings, and for each open file its key, "ok"
;; with its hunks (each its length, then its strings) or "failed" with the reason.
(define (vc-status-pack name root wanted)
  (define status (vc-git-status root))
  (define recent (with-handler (lambda (failure) (list)) (vc-git-recent root 10)))
  (define numstat (with-handler (lambda (failure) (list)) (vc-git-numstat root)))
  ;; The stashes, each its name, message and age: the rows of the Stashes section.
  (define stashes
    (with-handler (lambda (failure) (list))
                  (map (lambda (row) (list (list-ref row 1) (list-ref row 2) (list-ref row 4))) (vc-git-stashes root))))
  (define files
    (map (lambda (want)
           (define section (car want))
           (define path (cadr want))
           (define key (vc-file-key section path))
           (with-handler
            (lambda (failure) (list key "failed" (vc-g7-plain failure)))
            (let ([hunks (vc-read-hunks root section path (vc-from-of status section path))])
              (append (list key "ok" (number->string (length hunks)))
                      (apply append (map (lambda (hunk) (cons (number->string (length hunk)) hunk)) hunks))))))
         wanted))
  (append (list name "ok" (number->string (length status)) (number->string (length recent))
                (number->string (length numstat)) (number->string (length files)))
          (apply append status) (apply append recent) (apply append numstat)
          (vc-operation root)
          (list (number->string (length stashes))) (apply append stashes)
          (apply append files)))

;; The open files as (section path), from the folds the view holds.
(define (vc-open-files view)
  (define opened
    (filter (lambda (key) (and (starts-with? key "file:") (equal? (hash-ref (hash-ref view "open") key) "open")))
            (hash-keys->list (hash-ref view "open"))))
  (apply append
         (map (lambda (key)
                (define rest (substring key 5 (string-length key)))
                (define section
                  (filter (lambda (name) (starts-with? rest (string-append name ":")))
                          (list "untracked" "unstaged" "staged" "unmerged")))
                (if (null? section)
                    (list)
                    (list (list (car section) (substring rest (+ (string-length (car section)) 1) (string-length rest))))))
              opened)))

;; Asks for the status again, keeping the row the cursor is on when it is drawn.
(define (vc-status-ask! cx name)
  (define view (vc-view name))
  (define root (hash-ref view "root"))
  (define here (and (equal? (buffer-name cx) name) (vc-row cx)))
  (vc-put! name "keep" (and here (vc-locator here)))
  (vc-put! name "line" (if (equal? (buffer-name cx) name) (vc-current-line cx) 0))
  (define wanted (vc-open-files view))
  (start-task! cx "vc status" "vc-status-read"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name "failed" (vc-g7-plain failure)))
                  (vc-status-pack name root wanted)))))

;; Rows of `size` strings from a list, and what follows them.
(define (vc-take-rows left count size)
  (let loop ([left left] [count count] [rows (list)])
    (if (= count 0)
        (list (reverse rows) left)
        (loop (list-tail left size) (- count 1) (cons (take left size) rows)))))

(define (vc-read-file-hunks left count)
  (let loop ([left left] [count count] [found (hash)])
    (cond
      [(= count 0) found]
      [(equal? (cadr left) "failed") (loop (cdddr left) (- count 1) (hash-insert found (car left) (caddr left)))]
      [else
       (define n (string->number (caddr left)))
       (let hunks ([rest (cdddr left)] [n n] [rows (list)])
         (if (= n 0)
             (loop rest (- count 1) (hash-insert found (car left) (reverse rows)))
             (let ([length (string->number (car rest))])
               (hunks (list-tail (cdr rest) length) (- n 1) (cons (take (cdr rest) length) rows)))))])))

(define-command "vc-status-read" "vc"
  "Show the status a task has read, in the status buffer that asked for it."
  "M-x v c - s t a t u s - r e a d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (define view (vc-view name))
    (cond
      [(not view) #f]
      [(equal? (cadr data) "failed")
       (unless (hash-ref view "loaded")
         (refresh-buffer-text-faced-at! cx name (string-append "Cannot read the status: " (caddr data) "\n") 0 (list)))
       (message! cx (string-append "Cannot read the status: " (caddr data)))]
      [else
       (define counts (map string->number (take (cddr data) 4)))
       (define status-part (vc-take-rows (list-tail data 6) (list-ref counts 0) 5))
       (define recent-part (vc-take-rows (cadr status-part) (list-ref counts 1) 3))
       (define numstat-part (vc-take-rows (cadr recent-part) (list-ref counts 2) 4))
       (define operation (take (cadr numstat-part) 6))
       (define stash-part (vc-take-rows (list-tail (cadr numstat-part) 7) (string->number (list-ref (cadr numstat-part) 6)) 3))
       (vc-put! name "stashes" (car stash-part))
       (vc-put! name "loaded" #t)
       (vc-put! name "status" (car status-part))
       (vc-put! name "recent" (car recent-part))
       (vc-put! name "numstat" (vc-numstat-of (car numstat-part)))
       (vc-put! name "operation" operation)
       (vc-put! name "hunks" (vc-read-file-hunks (cadr stash-part) (list-ref counts 3)))
       (vc-draw! cx name (hash-ref (vc-view name) "keep") (hash-ref (vc-view name) "line"))])))

(define (vc-open! cx root kind)
  (define name (string-append "*vc: " (vc-repo-name root) "*"))
  (cond
    [(equal? kind "jj") (vc-jj-open! cx root)]
    [else
     (define before (vc-view name))
     (unless before
       (set! vc-views
             (hash-insert vc-views name
                          (hash "root" root "kind" kind "loaded" #f "status" (list (list "" "0000000" "" "0" "0"))
                                "open" (hash) "hunks" (hash)
                                "rows" (list) "recent" (list) "stashes" (list) "numstat" (hash)
                                "operation" (list "" "" "" "" "" "") "keep" #f "line" 0)))
       ;; Modes are chosen by a buffer's name, which here has the repository's in it.
       (%declare-mode-files! name "vc-status-mode")
       (refresh-buffer-text-faced-at! cx name "Reading the status...\n" 0 (list)))
     (display-buffer cx name)
     (vc-status-ask! cx name)]))

;; The repository of any Git buffer, or #f: those vc-root-of knows, and the others that
;; keep one, so that C-x g works in each wherever the client was started.
(define (vc-home cx)
  (define name (buffer-name cx))
  (define (of view) (and view (hash-try-get view "root")))
  (define checks (hash-try-get vc-checks name))
  (define review (cond [checks (hash-ref checks "review")]
                       [(equal? name vc-commits-pane-name) vc-commits-review]
                       [else (or (hash-try-get vc-review-submits name) name)]))
  (define surface (ui-state name))
  (or (vc-root-of cx)
      (of (vc-process-view name))
      (of (vc-fh-view name))
      (let ([merge (vc-mg-name cx)]) (and merge (of (vc-mg-view merge))))
      (of (hash-try-get vc-reviews review))
      (of (vc-de-view name))
      (of (hash-try-get vc-forges name))
      (of (hash-try-get vc-topics name))
      (and (member name (list "*vc-process*" "*vc-hooks*")) (vc-commit-get "root"))
      (and surface (hash-try-get surface 'root))))

(define-command "vc-status" "vc"
  "Show what has changed in the repository of this buffer: its head, then the untracked, unstaged, staged and unmerged files. TAB folds a section or shows a file's changes, n and p move, RET visits, g reads again and q leaves."
  "C-x g"
  (lambda (cx)
    (define start (or (vc-home cx) (default-directory cx)))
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
       (define open (vc-open? (vc-view name) key (not (member (list-ref row 1) (list "recent" "stashes")))))
       (vc-put! name "open"
                (hash-insert (hash-ref (vc-view name) "open") key (if open "closed" "open")))
       (vc-draw! cx name row (vc-current-line cx))]
      [(and kind (member kind (list "file" "hunk" "hunk-line" "note")))
       (define section (list-ref row 1))
       (define path (list-ref row 2))
       (define key (vc-file-key section path))
       (cond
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
        [(member (car (list-ref rows at)) (list "section" "file" "hunk" "commit" "stash")) at]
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
  "Open the file on this line, at the first changed line of the hunk if the cursor is in one; a file in conflict opens in the merge editor."
  "C-x g RET"
  (lambda (cx)
    (define view (vc-view (buffer-name cx)))
    (define row (vc-row cx))
    (cond
      [(and row (equal? (car row) "file") (equal? (list-ref row 1) "unmerged"))
       (vc-mg-open! cx (hash-ref view "root") (list-ref row 2))]
      [(and row (member (car row) (list "file" "hunk" "hunk-line" "note")))
       (open-file! cx (vc-join (hash-ref view "root") (list-ref row 2)))
       (when (member (car row) (list "hunk" "hunk-line"))
         (show-at-line! cx (list-ref row 3)))]
      [(and row (equal? (car row) "commit"))
       (vc-diff-start! cx (hash-ref view "root") "commit" (list-ref row 1) (list) (list-ref row 1))]
      [(and row (equal? (car row) "stash")) (vc-stashes-open-at! cx (hash-ref view "root") (list-ref row 1))]
      [else (message! cx "Not on a file")])))

(define (vc-reload! cx name)
  (vc-status-ask! cx name))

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

;; A hunk of a renamed file, shown as Git's rename diff shows it: no patch of it fits the
;; index, which has the file under another name.
(define (vc-renamed-hunk? view row)
  (and (vc-hunk-row? row) (> (length (vc-file-paths view (list-ref row 1) (list-ref row 2))) 1)))

;; Rows that are no changes: the recent commits.
(define (vc-inert? row)
  (or (member (car row) (list "commit" "stash"))
      (and (equal? (car row) "section") (member (list-ref row 1) (list "recent" "stashes")))))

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
    [(or (not row) (vc-inert? row) (not (member (car row) (list "section" "file" "note" "hunk" "hunk-line"))))
     (message! cx (string-append "Nothing to " verb " here"))]
    [(equal? region "many") (message! cx "The region must lie in one hunk")]
    [(equal? (list-ref row 1) "unmerged") (message! cx "Resolve a conflict in the file itself")]
    [(vc-renamed-hunk? view row) (message! cx (string-append "A renamed file is " verb "d whole: use its file row"))]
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
    [(or (not row) (vc-inert? row) (not (member (car row) (list "section" "file" "note" "hunk" "hunk-line"))))
     (message! cx "Nothing to discard here")]
    [(equal? region "many") (message! cx "The region must lie in one hunk")]
    [(and (equal? (list-ref row 1) "unmerged") (not (equal? (car row) "section")) (vc-hunk-row? row))
     (message! cx "Resolve a conflict in the file itself")]
    [(vc-renamed-hunk? view row) (message! cx "A renamed file is discarded whole: use its file row")]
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
       [(equal? section "untracked")
        (if (equal? scope "hunk")
            (message! cx "A file Git does not know has no hunks to discard: s stages some of its lines")
            (if (vc-trash-ready? (hash-ref view "root"))
                (vc-ask-discard! cx (string-append "Move " what " to the Trash? It is not known to Git; the Trash keeps it. ")
                                 (list scope section path "0" "2"))
                (vc-ask-discard! cx (string-append "Delete " what ", which Git does not know? ")
                                 (list scope section path "0" "1"))))]
       [else
        (vc-ask-discard!
         cx
         (string-append "Discard " (if (equal? section "staged") "staged " "") "changes to " what
                        (if (equal? section "staged") ", in the index and the file" "") "? ")
         (list scope section path
               (if (equal? scope "hunk") (number->string (list-ref row 4)) "0")
               "1"))])]))

(define (vc-trash-ready? root) (vc-git-trash-ready root (setting 'vc-trash)))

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
         [(and (equal? section "untracked") (vc-trash-ready? root)) (vc-git-trash-untracked root paths (setting 'vc-trash))]
         [(equal? section "untracked") (vc-git-delete-untracked root paths)]
         [staged (vc-git-discard-staged root paths (setting 'vc-trash))]
         [else (vc-git-discard-files root paths staged)])
       #f)))
  (set-mark-active! cx #f)
  (vc-finish! cx name failure "Discarded"))

(define-command "vc-discard" "vc"
  "Discard the hunk, file or section at point after asking: the changes are put back as the index or the last commit has them, and a file Git does not know is moved to the system's Trash (or, where there is none to use, deleted after asking twice). A staged section is discarded whole too: its new files leave with it."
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

;;; Diff views (G5)

;; By buffer name: what a diff buffer shows, so that g can ask again, and its files'
;; paths in order ("" for a deleted file), as RET needs them.
(define vc-diff-views (hash))

(define (vc-diff-put! name key value)
  (set! vc-diff-views
        (hash-insert vc-diff-views name (hash-insert (hash-ref vc-diff-views name) key value))))

;; The files of rows, six strings each: a path for each file (not a commit's header).
(define (vc-diff-files rows)
  (let loop ([left rows] [found (list)])
    (cond
      [(null? left) (reverse found)]
      [(member (list-ref left 3) (list "commit" "gap")) (loop (list-tail left 6) found)]
      [else (loop (list-tail left 6)
                  (cons (if (equal? (car left) "D") "" (list-ref left 2)) found))])))

;; Shows the buffer at once and reads Git on a task, so that a large diff never holds
;; up typing; vc-diff-done fills the buffer in.
;; What the next diff is given by the menu that asks for it, taken by vc-diff-start!: the
;; switches ("-w" leaves out changes of spacing) and the line of the new text to show first.
(define vc-diff-switches (list))
(define vc-diff-focus-next 0)

(define (vc-diff-start! cx root kind spec paths what)
  (vc-diff-start-in! cx (string-append "*vc-diff: " what "*") root kind spec paths what))

;; Reads changes into the diff buffer of a name and shows it.
(define (vc-diff-start-in! cx name root kind spec paths what)
  (define options (filter (lambda (switch) (equal? switch "-w")) vc-diff-switches))
  (define focus vc-diff-focus-next)
  (set! vc-diff-switches (list))
  (set! vc-diff-focus-next 0)
  (set! vc-diff-views
        (hash-insert vc-diff-views name
                     (hash "root" root "kind" kind "spec" spec "paths" paths "what" what
                           "files" (list) "rows" (list) "options" options "focus" focus)))
  (%declare-mode-files! name "vc-diff-mode")
  (set-buffer-text! cx name "Reading the changes...\n")
  (display-buffer cx name)
  (start-task! cx "vc diff" "vc-diff-done"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name "failed" (to-string failure)))
                  (cons name (cons "ok" (vc-git-diff-with root kind spec paths options)))))))

(define-command "vc-diff-done" "vc"
  "Show the changes a task has read, in the diff buffer that asked."
  "M-x v c - d i f f - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (cond
      [(not (hash-try-get vc-diff-views name)) #f]
      [(equal? (cadr data) "failed")
       (set-buffer-text! cx name (string-append (caddr data) "\n"))]
      [else
       (vc-diff-put! name "files" (vc-diff-files (cddr data)))
       (vc-diff-put! name "rows" (cddr data))
       (set-diff-files-at! cx name (cddr data) 0 (hash-ref (hash-ref vc-diff-views name) "focus"))])))

(define (vc-diff-view cx) (hash-try-get vc-diff-views (buffer-name cx)))

(define-command "vc-diff-refresh" "vc"
  "Read the changes again and draw them."
  "g"
  (lambda (cx)
    (define view (vc-diff-view cx))
    (when view
      (set! vc-diff-switches (hash-ref view "options"))
      (set! vc-diff-focus-next (hash-ref view "focus")))
    (if view
        (vc-diff-start! cx (hash-ref view "root") (hash-ref view "kind") (hash-ref view "spec")
                        (hash-ref view "paths") (hash-ref view "what"))
        (message! cx "Not a diff of a repository"))))

;; The headings of files, which the headings of changed parts are among.
(define (vc-diff-heads cx)
  (define parts (%diff-parts cx))
  (filter (lambda (at) (not (member at parts))) (%found-from cx "(?m:^[▾▸] )" 0)))

(define-command "vc-diff-next-file" "vc" "Go to the next file's heading, going round at the end." "N"
  (lambda (cx) (%to-diff cx (vc-diff-heads cx) >)))
(define-command "vc-diff-previous-file" "vc" "Go to the previous file's heading, going round at the start." "P"
  (lambda (cx) (%to-diff cx (reverse (vc-diff-heads cx)) <)))

(define (vc-diff-line-text cx line)
  (buffer-substring cx (line-start cx line) (line-end cx line)))

;; The line of the new text a line of the diff stands for: a context or added line's
;; number, or the first line of its part for a heading or a removed line.
(define (vc-diff-new-line cx line)
  (define text (vc-diff-line-text cx line))
  (define tokens (filter (lambda (token) (not (equal? token ""))) (split-many text " ")))
  (cond
    [(starts-with? text "▾ line")
     (max 1 (or (string->number (car (split-many (list-ref tokens 2) "–"))) 1))]
    [(starts-with? text "▎") (string->number (cadr tokens))]
    [(and (starts-with? text " ") (pair? tokens) (pair? (cdr tokens))
          (string->number (car tokens)) (string->number (cadr tokens)))
     (string->number (cadr tokens))]
    [(or (starts-with? text "┆") (starts-with? text " "))
     (if (> line 0) (vc-diff-new-line cx (- line 1)) 1)]
    [else 1]))

;; A file left out of a large diff is read when RET is on its heading, and drawn in its place.
(define (vc-diff-file-chunks view)
  (filter (lambda (chunk) (not (member (list-ref chunk 3) (list "commit" "gap"))))
          (vc-log-chunks (hash-ref view "rows") 6)))
(define (vc-diff-file-chunk view at) (list-ref (vc-diff-file-chunks view) at))

(define (vc-diff-expand! cx view at)
  (define chunk (vc-diff-file-chunk view at))
  (define from (list-ref chunk 1))
  (define to (list-ref chunk 2))
  (define place
    (let loop ([left (vc-log-chunks (hash-ref view "rows") 6)] [n 0])
      (if (equal? (car left) chunk) n (loop (cdr left) (+ n 1)))))
  (define name (buffer-name cx))
  (define root (hash-ref view "root"))
  (define kind (hash-ref view "kind"))
  (define spec (hash-ref view "spec"))
  (define options (hash-ref view "options"))
  (define paths (if (equal? from to) (list to) (list from to)))
  (cond
    [(equal? kind "history") (message! cx "That file is not read here")]
    [else
     (message! cx "Reading the file...")
     (start-task! cx "vc diff file" "vc-diff-expanded"
                  (lambda ()
                    (with-handler
                     (lambda (failure) (list name "failed" (to-string failure)))
                     (append (list name "ok" (number->string place) (number->string at))
                             (vc-git-diff-with root kind spec paths options)))))]))

(define-command "vc-diff-expanded" "vc"
  "Draw the file a task has read in the place of its heading in the diff buffer that asked."
  "M-x v c - d i f f - e x p a n d e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define view (and (pair? data) (hash-try-get vc-diff-views (car data))))
    (cond
      [(not view) #f]
      [(equal? (cadr data) "failed") (message! cx (caddr data))]
      [else
       (define name (car data))
       (define place (string->number (caddr data)))
       (define at (string->number (cadddr data)))
       (define fresh (filter (lambda (chunk) (not (member (list-ref chunk 3) (list "commit" "gap"))))
                             (vc-log-chunks (list-tail data 4) 6)))
       (define rows (hash-ref view "rows"))
       (define all (append (take rows (* 6 place)) (apply append fresh) (list-tail rows (* 6 (+ place 1)))))
       (vc-diff-put! name "rows" all)
       (vc-diff-put! name "files" (vc-diff-files all))
       (set-diff-files-at! cx name all at 0)])))

(define-command "vc-diff-visit" "vc"
  "Open the file the cursor is in, at the line of its new text that the cursor is on."
  "RET"
  (lambda (cx)
    (define view (vc-diff-view cx))
    (define head (%syntax-head cx))
    (define at (- (length (filter (lambda (found) (<= found head)) (vc-diff-heads cx))) 1))
    (define files (if view (hash-ref view "files") (list)))
    (cond
      [(not view) (message! cx "Not a diff of a repository")]
      [(or (< at 0) (>= at (length files))) (message! cx "Not in a file")]
      [(equal? (list-ref (vc-diff-file-chunk view at) 3) "left-out") (vc-diff-expand! cx view at)]
      [(equal? (list-ref files at) "") (message! cx "That file was deleted")]
      [else
       (define line (vc-diff-new-line cx (line-at cx head)))
       (open-file! cx (vc-join (hash-ref view "root") (list-ref files at)))
       (show-at-line! cx line)])))

;; One hunk of a diff buffer. The hunk the cursor is in, as (file hunk) counted from 0: the
;; file among the diff's files, and the hunk among that file's hunks, as the buffer heads them.
(define (vc-diff-hunk-place cx)
  (define head (%syntax-head cx))
  (define heads (vc-diff-heads cx))
  (define parts (%diff-parts cx))
  (define at (- (length (filter (lambda (found) (<= found head)) heads)) 1))
  (cond
    [(< at 0) #f]
    [else
     (define start (list-ref heads at))
     (define end (and (< (+ at 1) (length heads)) (list-ref heads (+ at 1))))
     (define inside (filter (lambda (part) (and (> part start) (or (not end) (< part end)))) parts))
     (define hunk (- (length (filter (lambda (part) (<= part head)) inside)) 1))
     (and (>= hunk 0) (list at hunk))]))

;; The file's chunk of rows with a new text, drawn in the diff buffer of the name.
(define (vc-diff-set-chunk-text! cx name at text)
  (define view (hash-ref vc-diff-views name))
  (define chunk (vc-diff-file-chunk view at))
  (define fresh (append (take chunk 5) (list text)))
  (define all
    (apply append (map (lambda (one) (if (equal? one chunk) fresh one))
                       (vc-log-chunks (hash-ref view "rows") 6))))
  (vc-diff-put! name "rows" all)
  (set-diff-files-at! cx name all at 0))

;; What the diff buffer's hunk at the cursor is made of, or #f after saying why not:
;; (name file hunk chunk path).
(define (vc-diff-hunk-start cx revert?)
  (define view (vc-diff-view cx))
  (define place (and view (vc-diff-hunk-place cx)))
  (define chunk (and place (< (car place) (length (hash-ref view "files"))) (vc-diff-file-chunk view (car place))))
  (cond
    [(not view) (message! cx "Not a diff of a repository") #f]
    [(and revert? (not (member (hash-ref view "kind") (list "unstaged" "worktree"))))
     (message! cx "Only changes to the files as they are can be put back here: k in the status buffer discards the rest")
     #f]
    [(not place) (message! cx "Not in a hunk") #f]
    [(not (equal? (list-ref chunk 3) "text")) (message! cx "That file is not shown as text here: RET reads it") #f]
    [(and revert? (equal? (car chunk) "D")) (message! cx "That file was deleted: k in the status buffer discards it") #f]
    [else (list (buffer-name cx) (car place) (cadr place) chunk (list-ref chunk 2))]))

(define vc-hunk-pending (list))

(define-command "vc-diff-revert-hunk" "vc"
  "Put the old lines of the hunk at the cursor back in the file, after asking. The file is changed in its buffer, which is not saved, so undoing it there brings the hunk back."
  "u"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(and answer (equal? answer "yes") (pair? data)) (vc-diff-revert-run! cx data)]
      [answer (message! cx "Nothing reverted")]
      [else
       (define found (vc-diff-hunk-start cx #t))
       (when found
         (define question (string-append "Revert this hunk of " (list-ref found 4) "? "))
         (prompt-with-data!
          cx question "vc-diff-revert-hunk"
          (list (list "no" "keep it" "" "" question) (list "yes" "put the old lines back" "" "" question))
          (list (car found) (number->string (cadr found)) (number->string (caddr found))))
         (set-history-order! cx #f))])))

(define (vc-diff-file-buffer cx path)
  (let loop ([names (buffer-names cx)])
    (cond
      [(null? names) #f]
      [else
       (define id (buffer-id cx (car names)))
       (if (and id (equal? (buffer-file cx id) path)) id (loop (cdr names)))])))

(define (vc-diff-revert-run! cx data)
  (define name (car data))
  (define at (string->number (cadr data)))
  (define hunk (string->number (caddr data)))
  (define view (hash-try-get vc-diff-views name))
  (define chunk (and view (< at (length (hash-ref view "files"))) (vc-diff-file-chunk view at)))
  (define path (and chunk (vc-join (hash-ref view "root") (list-ref chunk 2))))
  (define open (and path (vc-diff-file-buffer cx path)))
  (define result
    (and chunk (with-handler (lambda (failure) (to-string failure))
                             (vc-diff-hunk-text (list-ref chunk 4) (list-ref chunk 5) hunk "revert"))))
  (cond
    [(not chunk) (message! cx "The diff changed: g reads it again")]
    [(string? result) (message! cx result)]
    [(and open (buffer-modified? cx open))
     (message! cx (string-append (list-ref chunk 2) " has changes that are not saved: save or undo them first"))]
    [else
     (set! vc-hunk-pending (list name at (list-ref chunk 5) (car result)))
     (open-file! cx path)
     (run-command! cx "vc-diff-hunk-put")]))

(define-command "vc-diff-hunk-put" "vc"
  "Put the text of a reverted hunk in the file's buffer, as one change that undo takes back."
  "M-x v c - d i f f - h u n k - p u t RET"
  (lambda (cx)
    (define pending vc-hunk-pending)
    (set! vc-hunk-pending (list))
    (define size (buffer-size cx))
    (cond
      [(null? pending) #f]
      [(not (equal? (buffer-substring cx 0 size) (caddr pending)))
       (message! cx "The file is not as the diff read it: nothing reverted; g in the diff reads it again")]
      [else
       (replace! cx 0 size (cadddr pending))
       (when (hash-try-get vc-diff-views (car pending))
         (vc-diff-set-chunk-text! cx (car pending) (cadr pending) (cadddr pending)))
       (message! cx "Hunk reverted in the file, not saved: undo brings it back")])))

(define-command "vc-diff-keep-hunk" "vc"
  "Show only the hunk at the cursor, leaving out the others of its file. Nothing in the file changes; g shows every hunk again."
  "K"
  (lambda (cx)
    (define found (vc-diff-hunk-start cx #f))
    (when found
      (define chunk (cadddr found))
      (define result
        (with-handler (lambda (failure) (to-string failure))
                      (vc-diff-hunk-text (list-ref chunk 4) (list-ref chunk 5) (caddr found) "keep")))
      (if (string? result)
          (message! cx result)
          (begin (vc-diff-set-chunk-text! cx (car found) (cadr found) (car result))
                 (message! cx "Only this hunk is shown: g shows them all"))))))

;; What this branch has that its upstream (else the default branch) lacks: the diff from
;; where they parted, and the commits that are its own.
(define-command "vc-diff-unintegrated" "vc"
  "Show what this branch has that its upstream lacks, or main when it has no upstream: the changes since they parted as a diff, and the commits that are its own as a log."
  "M-x v c - d i f f - u n i n t e g r a t e d RET"
  (lambda (cx)
    (define found (and (not (vc-jj-view (buffer-name cx))) (vc-unintegrated-root cx)))
    (define base
      (and found (with-handler (lambda (failure) (message! cx (to-string failure)) #f)
                               (vc-git-integration-base found))))
    (when base
      (define label (string-append "not in " (car base)))
      (vc-log-begin! cx found "range" (string-append (car base) "..HEAD") (list) label #f #t)
      (vc-diff-start! cx found "range" (string-append (car base) "...HEAD") (list) label))))

(define (vc-unintegrated-root cx)
  (define from-vc (vc-root-of cx))
  (define from-file (and (not from-vc) (with-handler (lambda (failure) #f) (vc-root (default-directory cx)))))
  (or from-vc (and from-file (car from-file))
      (begin (message! cx "Not in a repository") #f)))

;; What the d menu asks for, once a prompt has been answered: the status buffer's root.
(define vc-diff-pending (hash))

(define (vc-diff-here cx)
  (define view (vc-view (buffer-name cx)))
  (cond
    [view (hash-ref view "root")]
    [else (message! cx "Diff from a status buffer: C-x g") #f]))

(define (vc-diff-pick! cx root command question)
  (set! vc-diff-pending (hash "root" root))
  ;; What is typed is offered first, so that any revision can be named; the recent
  ;; commits follow.
  (prompt-with-data!
   cx question command
   (lambda (input)
     (append (if (equal? input "") (list) (list (list input "this revision, as typed")))
             (map (lambda (row) (list (car row) (cadr row))) (vc-recent root))))
   (list root)))

(define-command "vc-diff-commit" "vc"
  "Show a commit, chosen from the recent ones or typed."
  "M-x v c - d i f f - c o m m i t RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (pair? data) (not (equal? answer "")))
        (begin (set! vc-diff-switches (or (hash-try-get vc-diff-pending "options") (list)))
               (vc-diff-start! cx (car data) "commit" answer (list) answer))
        (message! cx "No commit given"))))

(define-command "vc-diff-range" "vc"
  "Show the changes between two commits, given as A..B."
  "M-x v c - d i f f - r a n g e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-diff-pending "root"))
    (if (and answer root (not (equal? answer "")))
        (begin (set! vc-diff-switches (or (hash-try-get vc-diff-pending "options") (list)))
               (vc-diff-start! cx root "range" answer (list) answer))
        (message! cx "No range given"))))

;; The change at point: the file's, unstaged or staged as its section says.
(define (vc-diff-point! cx)
  (define view (vc-view (buffer-name cx)))
  (define row (and view (vc-row cx)))
  (cond
    [(not view) (message! cx "Diff from a status buffer: C-x g")]
    [(and row (member (car row) (list "file" "hunk" "hunk-line" "note"))
          (member (list-ref row 1) (list "unstaged" "staged")))
     (define section (list-ref row 1))
     (define path (list-ref row 2))
     ;; On a hunk, the file's diff opens at that hunk.
     (set! vc-diff-focus-next (if (member (car row) (list "hunk" "hunk-line")) (list-ref row 3) 0))
     (vc-diff-start! cx (hash-ref view "root") section "" (vc-file-paths view section path)
                     (string-append section " " path))]
    [(and row (equal? (car row) "section") (member (list-ref row 1) (list "unstaged" "staged")))
     (vc-diff-start! cx (hash-ref view "root") (list-ref row 1) "" (list) (list-ref row 1))]
    [(and row (equal? (car row) "commit"))
     (vc-diff-start! cx (hash-ref view "root") "commit" (list-ref row 1) (list) (list-ref row 1))]
    [else (message! cx "No change here: the other keys of the menu show the rest")]))

;; The last 20 commits that changed the file on the cursor's row, each as its own diff.
(define (vc-diff-history! cx)
  (define view (vc-view (buffer-name cx)))
  (define row (and view (vc-row cx)))
  (if (and row (member (car row) (list "file" "hunk" "hunk-line" "note")))
      (vc-diff-start! cx (hash-ref view "root") "history" (list-ref row 2) (list)
                      (string-append "history " (list-ref row 2)))
      (message! cx "Not on a file")))

(define (vc-diff-simple! cx kind)
  (define root (vc-diff-here cx))
  (when root (vc-diff-start! cx root kind "" (list) kind)))

(define-menu 'vc-diff-menu "Diff" "Show changes in a diff buffer."
  (list
   (list "Arguments"
         (menu-switch "- w" "ignore whitespace" "-w"))
   (list "Diff"
         (menu-action "d" "the change at point" (lambda (cx arguments) (set! vc-diff-switches arguments) (vc-diff-point! cx)))
         (menu-action "u" "unstaged changes"
                      (lambda (cx arguments) (set! vc-diff-switches arguments) (vc-diff-simple! cx "unstaged")))
         (menu-action "s" "staged changes"
                      (lambda (cx arguments) (set! vc-diff-switches arguments) (vc-diff-simple! cx "staged")))
         (menu-action "w" "worktree against HEAD"
                      (lambda (cx arguments) (set! vc-diff-switches arguments) (vc-diff-simple! cx "worktree")))
         (menu-action "c" "a commit..."
                      (lambda (cx arguments)
                        (define root (vc-diff-here cx))
                        (when root
                          (vc-diff-pick! cx root "vc-diff-commit" "Diff of commit: ")
                          (set! vc-diff-pending (hash-insert vc-diff-pending "options" arguments)))))
         (menu-action "r" "a range (A..B)..."
                      (lambda (cx arguments)
                        (define root (vc-diff-here cx))
                        (when root
                          (set! vc-diff-pending (hash "root" root "options" arguments))
                          (prompt-text! cx "Diff of range (A..B): " "vc-diff-range" ""))))
         (menu-action "f" "history of this file"
                      (lambda (cx arguments) (vc-fh-open-here! cx)))
         (menu-action "i" "what this branch has that its upstream lacks"
                      (lambda (cx arguments) (run-command! cx "vc-diff-unintegrated"))))))

(bind-key-in "vc-status-mode" "d" "vc-diff-menu")
(for-each
 (lambda (binding) (bind-key-in "vc-diff-mode" (car binding) (cadr binding)))
 (list (list "n" "next-diff")
       (list "p" "previous-diff")
       (list "N" "vc-diff-next-file")
       (list "P" "vc-diff-previous-file")
       (list "M-n" "vc-diff-next-file")
       (list "M-p" "vc-diff-previous-file")
       (list "TAB" "toggle-diff-section")
       (list "RET" "vc-diff-visit")
       (list "g" "vc-diff-refresh")
       (list "u" "vc-diff-revert-hunk")
       (list "K" "vc-diff-keep-hunk")
       (list "q" "quit-window")))

;;; Log (G6)

;; The history as a commit graph in box characters, so that the window and the terminal
;; draw it alike. Rust reads a page of Git's log on a task and lays out its lanes
;; (vclog.rs); this draws the page, reads the next when the cursor nears the end, and asks
;; before it checks out, cherry-picks, reverts or resets to a commit.
(define-major-mode "vc-log-mode" "Git log"
  "Read the history of a repository as a commit graph. RET shows a commit, and o, A, V and X check it out, cherry-pick it, revert it or reset to it."
  (list))

;; By buffer name: the root, what is logged (kind, target, options and label), the rows
;; read so far, the lanes the next page goes on from, whether the end is reached and
;; whether a page is being read, and what each line of the buffer stands for ("meta").
(define vc-log-views (hash))
(define vc-log-pending (hash))
(define vc-log-page 200)
(define vc-log-fields 10)

(define (vc-log-view name) (hash-try-get vc-log-views name))
(define (vc-log-put! name key value)
  (set! vc-log-views (hash-insert vc-log-views name (hash-insert (hash-ref vc-log-views name) key value))))

(define (vc-log-name root) (string-append "*vc-log: " (vc-repo-name root) "*"))

(define (vc-log-chunks flat size)
  (let loop ([left flat] [found (list)])
    (if (null? left)
        (reverse found)
        (loop (list-tail left size) (cons (take left size) found)))))

;; What the line at point stands for: ("commit" hash short), ("more"), or a heading.
(define (vc-log-row cx)
  (define view (vc-log-view (buffer-name cx)))
  (define meta (if view (hash-ref view "meta") (list)))
  (define line (vc-current-line cx))
  (and view (< line (length meta)) (list-ref meta line)))

(define (vc-log-title view)
  (define rows (hash-ref view "rows"))
  (string-append "Log of " (hash-ref view "label")
                 (if (null? (hash-ref view "options"))
                     ""
                     (string-append " · " (string-join (hash-ref view "options") " ")))
                 " · " (number->string (length rows))
                 (cond [(hash-ref view "done") " commits"]
                       [(equal? (hash-ref view "total") "") " commits, more below"]
                       [else (string-append " of " (hash-ref view "total") " commits, more below")])))

;; Draws the rows read, with the cursor on the line of a commit if there is one.
(define (vc-log-draw! cx name keep)
  (define view (vc-log-view name))
  (define rows (hash-ref view "rows"))
  (define done (hash-ref view "done"))
  (define drawn (if (null? rows) (list (list "") (list)) (vc-log-lines rows 2)))
  (define meta
    (append (list (list "head") (list "blank"))
            (if (null? rows)
                (list (list "note"))
                (map (lambda (row) (list "commit" (car row) (cadr row))) rows))
            (if (or done (null? rows)) (list) (list (list "more")))))
  (define text
    (string-append (vc-log-title view) "\n\n"
                   (if (null? rows) "No commits here." (car (car drawn)))
                   (if (or done (null? rows)) "" "\n  … more commits are read as you go down")))
  (vc-log-put! name "meta" meta)
  (define found (and keep (vc-index-of meta (list "commit" keep (substring keep 0 7)))))
  (refresh-buffer-text-faced-at! cx name text (or found 2) (cadr drawn)))

;; Reads the next page on a task, so that a large history never holds up typing.
(define (vc-log-fetch! cx name keep)
  (define view (vc-log-view name))
  (define root (hash-ref view "root"))
  (define kind (hash-ref view "kind"))
  (define target (hash-ref view "target"))
  (define options (hash-ref view "options"))
  (define skip (length (hash-ref view "rows")))
  (define lanes (hash-ref view "lanes"))
  (define generation (number->string (hash-ref view "generation")))
  (vc-log-put! name "loading" #t)
  (vc-log-put! name "keep" keep)
  (start-task! cx "vc log" "vc-log-done"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name generation "failed" (to-string failure)))
                  (let ([got (vc-git-log root kind target options skip vc-log-page lanes)]
                        ;; The whole count is asked with the first page only; "" if Git cannot say.
                        [total (if (= skip 0) (with-handler (lambda (failure) "") (vc-git-log-total root kind target options)) "")])
                    (append (list name generation "ok" (number->string (length (car got))) total)
                            (car got)
                            (apply append (cdr got))))))))

(define-command "vc-log-done" "vc"
  "Show the commits a task has read, in the log buffer that asked."
  "M-x v c - l o g - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (define view (vc-log-view name))
    (cond
      [(or (not view) (not (equal? (cadr data) (number->string (hash-ref view "generation"))))) #f]
      [(equal? (caddr data) "failed")
       (vc-log-put! name "loading" #f)
       (vc-log-put! name "done" #t)
       (if (null? (hash-ref view "rows"))
           (set-buffer-text! cx name (string-append (cadddr data) "\n"))
           (message! cx (cadddr data)))]
      [else
       (define count (string->number (cadddr data)))
       (define rest (list-tail data 5))
       (define fresh (vc-log-chunks (list-tail rest count) vc-log-fields))
       (unless (equal? (list-ref data 4) "") (vc-log-put! name "total" (list-ref data 4)))
       (vc-log-put! name "lanes" (take rest count))
       (vc-log-put! name "rows" (append (hash-ref view "rows") fresh))
       (vc-log-put! name "done" (< (length fresh) vc-log-page))
       (vc-log-put! name "loading" #f)
       (vc-log-draw! cx name (hash-ref view "keep"))
       ;; A log opened afresh shows its first commit beside it; one read again (after a
       ;; Git command) only redraws the pane if it is still on screen.
       ;; `view` is as it was before this page: no rows before means the first page.
       (when (and (null? (hash-ref view "rows"))
                  (or (hash-try-get view "fresh") (vc-log-detail-shown? cx)))
         (vc-log-put! name "fresh" #f)
         (vc-log-detail-of! cx name))
       ;; A page the wheel asked for is drawn with the cursor where the window had its top.
       (let ([offset (hash-try-get (vc-log-view name) "offset")])
         (when offset
           (vc-log-put! name "offset" #f)
           (when (equal? (buffer-name cx) name) (show-cursor-at! cx offset))))])))

;; Starts a log, or reads one again from its first commit; show? opens the buffer.
(define (vc-log-begin! cx root kind target options label keep show?)
  (define name (vc-log-name root))
  (define before (vc-log-view name))
  (vc-follow-on!)
  (set! vc-log-views
        (hash-insert vc-log-views name
                     (hash "root" root "kind" kind "target" target "options" options "label" label
                           "rows" (list) "total" "" "meta" (if before (hash-ref before "meta") (list)) "lanes" (list) "done" #f "loading" #f
                           "keep" #f "generation" (if before (+ 1 (hash-ref before "generation")) 1))))
  (when show?
    (vc-log-put! name "fresh" #t)
    (%declare-mode-files! name "vc-log-mode")
    (set-buffer-text! cx name "Reading the log...\n")
    (display-buffer cx name))
  (vc-log-fetch! cx name keep))

(define (vc-log-more! cx line)
  (define name (buffer-name cx))
  (define view (vc-log-view name))
  (when (and view (not (hash-ref view "done")) (not (hash-ref view "loading"))
             (>= line (- (length (hash-ref view "meta")) 12)))
    (define row (vc-log-row cx))
    (vc-log-fetch! cx name (and row (equal? (car row) "commit") (cadr row)))))

(define (vc-log-move! cx step)
  (define view (vc-log-view (buffer-name cx)))
  (define meta (if view (hash-ref view "meta") (list)))
  (define found
    (let loop ([at (+ (vc-current-line cx) step)])
      (cond
        [(or (< at 0) (>= at (length meta))) #f]
        [(member (car (list-ref meta at)) (list "commit" "more")) at]
        [else (loop (+ at step))])))
  (cond
    [found (define at (line-start cx found))
           (select! cx (list (list at at)) 0)
           (vc-log-more! cx found)]
    [else (message! cx "No more commits here")]))

(define-command "vc-log-follow" "vc"
  "Read the next page of the log, as the cursor or the wheel brought the window near its end."
  "M-x v c - l o g - f o l l o w RET"
  (lambda (cx)
    (define data (command-data cx))
    (define view (and (pair? data) (equal? (car data) (buffer-name cx)) (vc-log-view (car data))))
    (when (and view (not (hash-ref view "done")) (not (hash-ref view "loading")))
      ;; The cursor stays on its commit if it is in the window; after the wheel it is not, and
      ;; the page is drawn about the first line shown, which the window then keeps.
      (define cursor (string->number (cadr data)))
      (define first (string->number (caddr data)))
      (define line (if (and (>= cursor first) (< cursor (+ first (string->number (cadddr data))))) cursor first))
      (define meta (hash-ref view "meta"))
      (define row (and (< line (length meta)) (list-ref meta line)))
      (vc-log-put! (car data) "offset" (- line first))
      (vc-log-fetch! cx (car data) (and row (equal? (car row) "commit") (cadr row))))))

(define-command "vc-log-next" "vc" "Move to the next commit, reading more of the log near its end." "n"
  (lambda (cx) (vc-log-move! cx 1)))
(define-command "vc-log-previous" "vc" "Move to the previous commit." "p"
  (lambda (cx) (vc-log-move! cx -1)))

(define-command "vc-log-refresh" "vc"
  "Read the log again from its first commit, keeping the commit the cursor is on."
  "g"
  (lambda (cx)
    (define view (vc-log-view (buffer-name cx)))
    (define row (and view (vc-log-row cx)))
    (if view
        (vc-log-begin! cx (hash-ref view "root") (hash-ref view "kind") (hash-ref view "target")
                       (hash-ref view "options") (hash-ref view "label")
                       (and row (equal? (car row) "commit") (cadr row)) #f)
        (message! cx "Not a log buffer"))))

;; The commit at the log's cursor, shown in a pane beside the log that follows the cursor.
(define vc-log-detail-name "*vc-commit*")
(define vc-log-detail-shown #f)
(display-rule! "vc-log-commit" (list "name" vc-log-detail-name) (list "reuse-window" "split-right") 45 #f)

;; Whether the pane is on screen: it follows the cursor only then, and never takes back a
;; window something else was shown in.
(define (vc-log-detail-shown? cx)
  (member vc-log-detail-name (map (lambda (window) (window-buffer cx window)) (window-ids cx))))

(define (vc-log-detail-row! cx view row)
  (when (and row (equal? (car row) "commit"))
    (set! vc-log-detail-shown (cadr row))
    (vc-diff-start-in! cx vc-log-detail-name (hash-ref view "root") "commit" (cadr row) (list) (caddr row))))

;; The commit at the cursor of the log in front.
(define (vc-log-detail! cx)
  (define view (vc-log-view (buffer-name cx)))
  (vc-log-detail-row! cx view (and view (vc-log-row cx))))

;; The first commit of a log, wherever it is: a task's result may come in another buffer.
(define (vc-log-detail-of! cx name)
  (define view (vc-log-view name))
  (define commits (filter (lambda (row) (equal? (car row) "commit")) (hash-ref view "meta")))
  (vc-log-detail-row! cx view (and (pair? commits) (car commits))))

(define-command "vc-log-commit-follow" "vc"
  "Show the commit the cursor moved onto in the pane beside the log."
  "M-x v c - l o g - c o m m i t - f o l l o w RET"
  (lambda (cx)
    (define data (command-data cx))
    (define row (and (pair? data) (equal? (car data) (buffer-name cx)) (vc-log-row cx)))
    (when (and row (equal? (cadr row) (cadr data)) (not (equal? (cadr row) vc-log-detail-shown))
               (vc-log-detail-shown? cx))
      (vc-log-detail! cx))))

(define-command "vc-log-show" "vc"
  "Show the commit on this line in a diff buffer, or read more of the log on the last line."
  "RET"
  (lambda (cx)
    (define view (vc-log-view (buffer-name cx)))
    (define row (and view (vc-log-row cx)))
    (cond
      [(not view) (message! cx "Not a log buffer")]
      [(and row (equal? (car row) "commit"))
       (vc-diff-start! cx (hash-ref view "root") "commit" (cadr row) (list) (caddr row))]
      [(and row (equal? (car row) "more")) (vc-log-fetch! cx (buffer-name cx) #f)]
      [else (message! cx "Not on a commit")])))

;;; What is done from a commit

;; The commit a log line or a commit's diff buffer is about: its root, hash and short name.
(define (vc-commit-at cx)
  (define log (vc-log-view (buffer-name cx)))
  (define row (and log (vc-log-row cx)))
  (define diff (vc-diff-view cx))
  (cond
    [(and row (equal? (car row) "commit")) (list (hash-ref log "root") (cadr row) (caddr row))]
    [(and diff (equal? (hash-ref diff "kind") "commit"))
     (list (hash-ref diff "root") (hash-ref diff "spec") (hash-ref diff "what"))]
    [else #f]))

(define (vc-log-ask! cx question data)
  (prompt-with-data!
   cx question "vc-log-confirm"
   (list (list "no" "leave everything as it is" "" "" question)
         (list "yes" "go on" "" "" question))
   data)
  (set-history-order! cx #f))

(define (vc-log-branch root)
  (define view (vc-view (string-append "*vc: " (vc-repo-name root) "*")))
  (define head (and view (car (hash-ref view "status"))))
  (if (and head (not (equal? (list-ref head 0) "")))
      (list-ref head 0)
      "HEAD"))

(define (vc-log-act-start! cx action)
  (define at (vc-commit-at cx))
  ;; The parents of a commit to cherry-pick or revert: more than one is a merge.
  (define parents
    (if (and at (member action (list "cherry-pick" "revert")))
        (with-handler (lambda (failure) (list)) (vc-git-commit-parents (car at) (cadr at)))
        (list)))
  (cond
    [(not at) (message! cx "Not on a commit: RET on a line of the log shows one")]
    [(equal? action "reset")
     (define question (string-append "Reset " (vc-log-branch (car at)) " to " (caddr at) ", how? "))
     (prompt-with-data!
      cx question "vc-log-reset-mode"
      (list (list "soft" "move the branch only; every change stays staged" "" "" question)
            (list "mixed" "move the branch and unstage; the files keep their changes" "" "" question)
            (list "hard" "move the branch and DISCARD every uncommitted change" "" "" question))
      (list (car at) (cadr at) (caddr at)))
     (set-history-order! cx #f)]
    [(> (length parents) 1)
     ;; A merge: Git needs to know which parent is the mainline, the side that stays.
     (define question
       (string-append "Mainline of " (caddr at) " (the parent that stays, 1 to " (number->string (length parents))
                      "; RET for 1), to " action " the merge: "))
     (prompt-with-data!
      cx question "vc-log-mainline"
      (let loop ([left parents] [n 1] [found (list)])
        (if (null? left)
            (reverse found)
            (loop (cdr left) (+ n 1)
                  (cons (list (number->string n) (string-append "parent " (number->string n) ": " (car left)) "" "" question) found))))
      (list action (car at) (cadr at) (caddr at) (number->string (length parents))))
     (set-history-order! cx #f)]
    [else
     (vc-log-ask!
      cx
      (cond
        [(equal? action "checkout")
         (string-append "Check out " (caddr at) ", leaving " (vc-log-branch (car at)) " (a detached HEAD)? ")]
        [(equal? action "cherry-pick")
         (string-append "Cherry-pick " (caddr at) " onto " (vc-log-branch (car at)) " as a new commit? ")]
        [else (string-append "Revert " (caddr at) " with a new commit on " (vc-log-branch (car at)) "? ")])
      (list action (car at) (cadr at) "" (caddr at)))]))

(define-command "vc-log-mainline" "vc"
  "Take the parent chosen as the mainline of a merge, and ask once more before cherry-picking or reverting it."
  "M-x v c - l o g - m a i n l i n e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (define number (and answer (pair? data) (if (equal? (trim answer) "") "1" (trim answer))))
    (define count (and (pair? data) (string->number (list-ref data 4))))
    (define n (and number (string->number number)))
    (cond
      [(not number) (message! cx "Nothing done")]
      [(not (and n count (integer? n) (>= n 1) (<= n count)))
       (message! cx (string-append "The mainline is a number from 1 to " (list-ref data 4) ", not " answer))]
      [else
       (vc-log-ask!
        cx
        (string-append (if (equal? (car data) "revert") "Revert " "Cherry-pick ") (list-ref data 3)
                       " (a merge) on " (vc-log-branch (cadr data)) ", with parent " number " as the mainline? ")
        (list (car data) (cadr data) (caddr data) number (list-ref data 3)))])))

(define-command "vc-log-reset-mode" "vc"
  "Take the kind of reset chosen for a commit, and ask once more before doing it."
  "M-x v c - l o g - r e s e t - m o d e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not (and answer (pair? data) (member answer (list "soft" "mixed" "hard"))))
       (message! cx "Nothing reset")]
      [else
       (define root (car data))
       (define short (caddr data))
       (vc-log-ask!
        cx
        (cond
          [(equal? answer "hard")
           (string-append "HARD reset " (vc-log-branch root) " to " short
                          ": this DISCARDS every uncommitted change in your files and the index, and cannot be undone. Reset? ")]
          [(equal? answer "soft")
           (string-append "Reset " (vc-log-branch root) " to " short ", keeping every change staged? ")]
          [else
           (string-append "Reset " (vc-log-branch root) " to " short ", unstaging but keeping the files? ")])
        (list "reset" root (cadr data) answer short))])))

(define-command "vc-log-confirm" "vc"
  "Do what was asked of a commit, once the answer is yes."
  "M-x v c - l o g - c o n f i r m RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not answer) (message! cx "Check out, cherry-pick, revert or reset from a commit: o, A, V and X")]
      [(or (not (equal? answer "yes")) (null? data)) (message! cx "Nothing done")]
      [else
       (define action (list-ref data 0))
       (define root (list-ref data 1))
       (message! cx (string-append (if (equal? action "checkout") "Checking out" (if (equal? action "reset") "Resetting" (if (equal? action "revert") "Reverting" "Cherry-picking"))) " " (list-ref data 4) "..."))
       (start-task! cx "vc act" "vc-log-acted"
                    (lambda ()
                      (with-handler
                       (lambda (failure) (list "failed" root action (to-string failure)))
                       (list "ok" root action
                             (vc-git-act root action (list-ref data 2) (list-ref data 3))))))])))

(define-command "vc-log-acted" "vc"
  "Say what a checkout, cherry-pick, revert or reset did, and read the log and the status again."
  "M-x v c - l o g - a c t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (if (pair? data) (vc-log-acted! cx data) (message! cx "Nothing was done"))))

(define (vc-log-acted! cx data)
  (let ()
    (define root (cadr data))
    (define log (vc-log-name root))
    (define status (string-append "*vc: " (vc-repo-name root) "*"))
    (define view (vc-log-view log))
    (when (vc-view status) (vc-reload! cx status))
    (when view
      (vc-log-begin! cx root (hash-ref view "kind") (hash-ref view "target") (hash-ref view "options")
                     (hash-ref view "label") #f #f))
    (message! cx
              (if (equal? (car data) "ok")
                  (string-append (cond [(equal? (caddr data) "checkout") "Checked out "]
                                       [(equal? (caddr data) "cherry-pick") "Cherry-picked "]
                                       [(equal? (caddr data) "revert") "Reverted "]
                                       [else "Reset to "])
                                 (cadddr data))
                  (cadddr data)))))

(define-command "vc-log-checkout" "vc" "Check out the commit at point, detached, after asking." "o"
  (lambda (cx) (vc-log-act-start! cx "checkout")))
(define-command "vc-log-cherry-pick" "vc" "Cherry-pick the commit at point onto the branch, after asking." "A"
  (lambda (cx) (vc-log-act-start! cx "cherry-pick")))
(define-command "vc-log-revert" "vc" "Revert the commit at point with a new commit, after asking." "V"
  (lambda (cx) (vc-log-act-start! cx "revert")))
(define-command "vc-log-reset" "vc" "Reset the branch to the commit at point, softly, mixed or hard, after asking." "X"
  (lambda (cx) (vc-log-act-start! cx "reset")))

;;; The l menu

;; The repository of the buffer the menu was opened in.
(define (vc-log-root cx)
  (define name (buffer-name cx))
  (define status (vc-view name))
  (define log (vc-log-view name))
  (cond
    [(vc-jj-view name) (message! cx vc-jj-not-here-text) #f]
    [status (hash-ref status "root")]
    [log (hash-ref log "root")]
    [else (message! cx "Log from a status buffer: C-x g") #f]))

(define (vc-log-go! cx kind target args label)
  (define root (hash-try-get vc-log-pending "root"))
  (when root (vc-log-begin! cx root kind target args label #f #t)))

(define (vc-log-prompt! cx root args question command initial)
  (set! vc-log-pending (hash "root" root "args" args))
  (prompt-text! cx question command initial))

(define-command "vc-log-ref" "vc" "Log the branch or ref that was typed."
  "M-x v c - l o g - r e f RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (if (and answer (not (equal? answer "")))
        (vc-log-go! cx "rev" answer (hash-ref vc-log-pending "args") answer)
        (message! cx "No branch given"))))

(define-command "vc-log-range" "vc" "Log the range that was typed, as A..B."
  "M-x v c - l o g - r a n g e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (if (and answer (not (equal? answer "")))
        (vc-log-go! cx "range" answer (hash-ref vc-log-pending "args") answer)
        (message! cx "No range given"))))

(define-command "vc-log-file" "vc" "Log the file that was typed, a path in the repository."
  "M-x v c - l o g - f i l e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (if (and answer (not (equal? answer "")))
        (vc-log-go! cx "current" "" (append (hash-ref vc-log-pending "args") (list "--follow" "--" answer))
                    (string-append (vc-log-branch (hash-ref vc-log-pending "root")) " · " answer))
        (message! cx "No file given"))))

(define-command "vc-log-this-file" "vc"
  "Show the log of the file this buffer visits."
  "M-x v c - l o g - t h i s - f i l e RET"
  (lambda (cx)
    (define path (buffer-path cx))
    (define found (and path (with-handler (lambda (failure) #f) (vc-root path))))
    (cond
      [(not found) (message! cx "Not a file of a repository")]
      [else
       (define root (car found))
       (define rel (substring path (+ (string-length root) 1) (string-length path)))
       (vc-log-prompt! cx root (list) "Log of file: " "vc-log-file" rel)])))

;; The file the status buffer's cursor is on, or "".
(define (vc-log-file-at cx)
  (define row (and (vc-view (buffer-name cx)) (vc-row cx)))
  (if (and row (member (car row) (list "file" "hunk" "hunk-line" "note"))) (list-ref row 2) ""))

(define-menu 'vc-log-menu "Log" "Read the history of the repository with its commit graph."
  (list
   (list "Arguments"
         (menu-switch "- f" "first parent only" "--first-parent")
         (menu-switch "- m" "leave out merges" "--no-merges")
         (menu-option "- a" "author contains" "--author=")
         (menu-option "- g" "message contains" "--grep=")
         (menu-option "- s" "changes that add or remove this text (git log -S)" "-S")
         (menu-option "- r" "changes that match this regexp (git log -G)" "-G")
         (menu-option "- n" "at most this many commits" "--max-count=")
         (menu-switch "- G" "no graph" "--no-graph")
         (menu-switch "- d" "no branch names" "--no-decorate"))
   (list "Log"
         (menu-action "l" "current branch"
                      (lambda (cx arguments)
                        (define root (vc-log-root cx))
                        (when root
                          (set! vc-log-pending (hash "root" root "args" arguments))
                          (vc-log-go! cx "current" "" arguments (vc-log-branch root)))))
         (menu-action "o" "another branch or ref..."
                      (lambda (cx arguments)
                        (define root (vc-log-root cx))
                        (when root (vc-log-prompt! cx root arguments "Log of branch or ref: " "vc-log-ref" ""))))
         (menu-action "h" "HEAD"
                      (lambda (cx arguments)
                        (define root (vc-log-root cx))
                        (when root
                          (set! vc-log-pending (hash "root" root "args" arguments))
                          (vc-log-go! cx "rev" "HEAD" arguments "HEAD"))))
         (menu-action "a" "all branches"
                      (lambda (cx arguments)
                        (define root (vc-log-root cx))
                        (when root
                          (set! vc-log-pending (hash "root" root "args" arguments))
                          (vc-log-go! cx "all" "" arguments "all branches"))))
         (menu-action "L" "local branches"
                      (lambda (cx arguments)
                        (define root (vc-log-root cx))
                        (when root
                          (set! vc-log-pending (hash "root" root "args" arguments))
                          (vc-log-go! cx "branches" "" arguments "local branches"))))
         (menu-action "f" "a file..."
                      (lambda (cx arguments)
                        (define root (vc-log-root cx))
                        (when root (vc-log-prompt! cx root arguments "Log of file: " "vc-log-file" (vc-log-file-at cx)))))
         (menu-action "r" "a range (A..B)..."
                      (lambda (cx arguments)
                        (define root (vc-log-root cx))
                        (when root (vc-log-prompt! cx root arguments "Log of range (A..B): " "vc-log-range" "")))))))

(bind-key-in "vc-status-mode" "l" "vc-log-menu")
(for-each
 (lambda (binding) (bind-key-in "vc-log-mode" (car binding) (cadr binding)))
 (list (list "n" "vc-log-next")
       (list "C-n" "vc-log-next")
       (list "<down>" "vc-log-next")
       (list "p" "vc-log-previous")
       (list "C-p" "vc-log-previous")
       (list "<up>" "vc-log-previous")
       (list "RET" "vc-log-show")
       (list "o" "vc-log-checkout")
       (list "A" "vc-log-cherry-pick")
       (list "V" "vc-log-revert")
       (list "X" "vc-log-reset")
       (list "l" "vc-log-menu")
       (list "g" "vc-log-refresh")
       (list "?" "describe-mode")
       (list "q" "quit-window")))
;; From a commit's own diff buffer too.
(for-each
 (lambda (binding) (bind-key-in "vc-diff-mode" (car binding) (cadr binding)))
 (list (list "o" "vc-log-checkout")
       (list "A" "vc-log-cherry-pick")
       (list "V" "vc-log-revert")
       (list "X" "vc-log-reset")))

(font-lock! "vc-log-title" (list "mode" "vc-log-mode") "^Log of .*$" 'muted)
(font-lock! "vc-log-more" (list "mode" "vc-log-mode") "^  … more commits.*$" 'subtle)
(set-setting-for! (list 'mode 'vc-log-mode) 'line-numbers 'off)
(define-reload! "vc-log-mode" "vc-log-refresh")

;;; Following the cursor and the wheel

;; `cursor-moved-hook` runs beside typing, after any motion of the cursor, a click and the wheel
;; (which moves the window and not the cursor) too. It may start a task but change nothing, so
;; it only looks at the buffer and starts one that the command (vc-stashes-follow, vc-log-follow)
;; takes up: the stash list shows what the stash under the cursor holds, and the log reads its next
;; page once the cursor or the bottom of the window is near the end.
(define (vc-follow-text cx line) (buffer-substring cx (line-start cx line) (line-end cx line)))

(define (vc-follow! cx)
  (define name (buffer-name cx))
  (cond
    [(starts-with? name "*vc-stashes: ")
     (define text (vc-follow-text cx (vc-current-line cx)))
     ;; A row that is not the one shown starts with two spaces (the one shown, with a mark).
     (when (starts-with? text "  stash@{")
       (let ([ref (car (filter (lambda (word) (not (equal? word ""))) (split-many text " ")))])
         (start-task! cx "vc stash follow" "vc-stashes-follow" (lambda () (list name ref)))))]
    [(starts-with? name "*vc-log: ")
     (define last (- (line-count cx) 1))
     (define window (current-window cx))
     (define cursor (vc-current-line cx))
     (define first (window-first-line cx window))
     (define height (window-height cx window))
     (when (and (>= (max cursor (+ first height)) (- last 12)) (string-contains? (vc-follow-text cx last) "more commits"))
       (start-task! cx "vc log follow" "vc-log-follow"
                    (lambda () (list name (number->string cursor) (number->string first) (number->string height)))))
     (define row (vc-log-row cx))
     (when (and row (equal? (car row) "commit") (not (equal? (cadr row) vc-log-detail-shown)))
       (start-task! cx "vc log commit" "vc-log-commit-follow" (lambda () (list name (cadr row)))))]
    [(null? (filter (lambda (buffer) (or (starts-with? buffer "*vc-log: ") (starts-with? buffer "*vc-stashes: ")))
                   (buffer-names cx)))
     ;; No log or stash list is left to follow: other buffers' moves run nothing.
     (remove-hook! 'cursor-moved-hook 'vc-follow)]
    [else #f]))

;; Added while a log or a stash list is open, so typing elsewhere runs no hook of vc's.
(define (vc-follow-on!)
  (add-hook! 'cursor-moved-hook 'vc-follow (lambda (cx) (with-handler (lambda (failure) #f) (vc-follow! cx)))))

;;; Branches and worktrees (G7)

;; Two tables, each a ui-table surface, and the b and Z menus. Rust asks Git and does
;; every change (vcbranch.rs), on a task; this draws the lists and asks before anything
;; that loses something. Checking out never forces: Git's reason is said as it is given.
(define-major-mode "vc-branches-mode" "Git branches"
  "Read the branches of a repository. RET checks one out, and k, m, u and l delete it, rename it, set its upstream and show its log; b opens the branch menu."
  (list))
(define-major-mode "vc-worktrees-mode" "Git worktrees"
  "Read the worktrees of a repository. RET opens the status of one, k removes it, and Z opens the worktree menu."
  (list))

(define (vc-branches-name root) (string-append "*vc-branches: " (vc-repo-name root) "*"))
(define (vc-worktrees-name root) (string-append "*vc-worktrees: " (vc-repo-name root) "*"))

;; What a prompt in flight is about (one at a time): its root, verb and the names so far.
(define vc-g7-pending (hash))

(define (vc-g7-state cx what)
  (define state (ui-state (buffer-name cx)))
  (and state (equal? (hash-try-get state 'what) what) state))

;; The repository of the status, log, branch or worktree buffer the command was run in.
(define (vc-g7-root cx)
  (define name (buffer-name cx))
  (define status (vc-view name))
  (define log (vc-log-view name))
  (define surface (ui-state name))
  (cond
    [(vc-jj-view name) (message! cx vc-jj-not-here-text) #f]
    [status (hash-ref status "root")]
    [log (hash-ref log "root")]
    [(vc-process-view name) (hash-ref (vc-process-view name) "root")]
    [(vc-stash-view name) (hash-ref (vc-stash-view name) "root")]
    [(vc-bisect-view name) (hash-ref (vc-bisect-view name) "root")]
    [(vc-blame-view name) (hash-ref (vc-blame-view name) "root")]
    [(vc-mg-name cx) (hash-ref (vc-mg-view (vc-mg-name cx)) "root")]
    [(vc-cf-view name) (hash-ref (vc-cf-view name) "root")]
    [(and (equal? name vc-rebase-name) (vc-rebase-get "root")) (vc-rebase-get "root")]
    [(and surface (hash-try-get surface 'root)) (hash-try-get surface 'root)]
    [else (message! cx "Branches and worktrees are of a repository: open its status first (C-x g)") #f]))

(define (vc-g7-after-colon text) (substring text (+ 1 (string-length (car (split-many text ":")))) (string-length text)))

;; The branch the cursor is on in the branch table, as (kind name), or #f.
(define (vc-branches-at cx)
  (define name (buffer-name cx))
  (define key (and (vc-g7-state cx "branches")
                   (with-handler (lambda (failure) "") (ui-model-cursor cx name "branches"))))
  (and key (not (equal? key "")) (not (starts-with? key "head:"))
       (list (car (split-many key ":")) (vc-g7-after-colon key))))

;; What an error says, without the wrapping Steel gives it.
(define (vc-review-plain failure)
  (define text (to-string failure))
  (define (cut text start end)
    (define rest (if (starts-with? text start) (substring text (string-length start) (string-length text)) text))
    (if (ends-with? rest end) (substring rest 0 (- (string-length rest) (string-length end))) rest))
  ;; A failure that was said once already comes back with its quotes escaped.
  (cut (cut text "Error: Generic: \\\"" "\\\"") "Error: Generic: \"" "\""))

(define (vc-g7-plain failure)
  (define text (vc-review-plain failure))
  (define parts (split-many text "Git failed: "))
  (if (and (string-contains? text "Git failed: ") (pair? (cdr parts))) (list-ref parts 1) text))

(define (vc-g7-ask! cx question data)
  (prompt-with-data!
   cx question "vc-g7-confirm"
   (list (list "no" "leave everything as it is") (list "yes" "go on"))
   data)
  (set-history-order! cx #f))

;; Candidates of a prompt, read beside typing: the branches of one kind.
(define (vc-g7-source root kind extra)
  (lambda (input)
    (with-handler
     (lambda (failure) (list))
     (filter (lambda (candidate) (vc-g7-matches? (car candidate) input))
             (append extra
                     (map (lambda (cells) (list (list-ref cells 1) (list-ref cells 6) "branch"))
                          (filter (lambda (cells) (equal? (car cells) kind)) (vc-git-branches root))))))))

;; A source is asked for what matches, not for everything: what has the input in it.
(define (vc-g7-matches? name input)
  (or (equal? input "") (string-contains? name input)))

;;; The branch list

(define (vc-branch-label cells)
  (define worktree (list-ref cells 10))
  (define here (equal? (list-ref cells 9) "1"))
  (string-append (cond [here "● "] [(not (equal? worktree "")) "◆ "] [else "  "])
                 (list-ref cells 1)
                 (if (and (not here) (not (equal? worktree "")))
                     (string-append "  (" (vc-base-name worktree) ")")
                     "")))

(define (vc-branch-track cells)
  (define ahead (list-ref cells 3))
  (define behind (list-ref cells 4))
  (cond
    [(equal? (car cells) "remote") ""]
    [(equal? (list-ref cells 11) "1") "gone"]
    [(equal? (list-ref cells 2) "") ""]
    [else (string-append (if (equal? ahead "0") "0" (string-append "↑" ahead)) " "
                         (if (equal? behind "0") "0" (string-append "↓" behind)))]))

(define (vc-branch-row cells)
  (define remote (equal? (car cells) "remote"))
  (define track (vc-branch-track cells))
  (list (string-append (car cells) ":" (list-ref cells 1)) "" (vc-branch-label cells) "" #f (if remote "info" "text")
        (if remote
            (list "" "text")
            (if (equal? (list-ref cells 2) "") (list "none" "muted") (list (list-ref cells 2) "info")))
        (list track (cond [(starts-with? track "↑") "success"] [(or (starts-with? track "0 ↓") (equal? track "gone")) "warning"] [else "muted"]))
        (list (list-ref cells 6) "text")
        (list (list-ref cells 8) "muted")))

;; The rows of the table under headings, as the canvas has them: "Local", then each remote
;; (origin, ...). A heading is a row marked as having children and the branches name it as
;; their parent, so that sorting and filtering keep each group together (vyne-core's ui.rs).
(define (vc-branch-heading key text)
  (list key "" text "" #t "vc-heading" "" "" "" ""))

(define (vc-branch-member head cells)
  (define row (vc-branch-row cells))
  (append (list (car row) head) (cddr row)))

(define (vc-remote-of cells)
  (car (split-many (list-ref cells 1) "/")))

(define (vc-branch-rows cells)
  (define locals (filter (lambda (c) (equal? (car c) "local")) cells))
  (define remotes (filter (lambda (c) (equal? (car c) "remote")) cells))
  (define names
    (let loop ([left remotes] [found (list)])
      (cond [(null? left) (reverse found)]
            [(member (vc-remote-of (car left)) found) (loop (cdr left) found)]
            [else (loop (cdr left) (cons (vc-remote-of (car left)) found))])))
  (append
   (if (null? locals) (list)
       (cons (vc-branch-heading "head:local" (string-append "▾ Local (" (number->string (length locals)) ")"))
             (map (lambda (c) (vc-branch-member "head:local" c)) locals)))
   (apply append
          (map (lambda (remote)
                 (define mine (filter (lambda (c) (equal? (vc-remote-of c) remote)) remotes))
                 (define key (string-append "head:" remote))
                 (cons (vc-branch-heading key (string-append "▾ " remote " (" (number->string (length mine)) ")"))
                       (map (lambda (c) (vc-branch-member key c)) mine)))
               names))))

(define (vc-branches-title root cells)
  (define locals (filter (lambda (c) (equal? (car c) "local")) cells))
  (define here (filter (lambda (c) (equal? (list-ref c 9) "1")) cells))
  (string-append (number->string (length locals)) " local, "
                 (number->string (- (length cells) (length locals))) " remote branches of " (vc-repo-name root)
                 (if (null? here) " · HEAD is detached" (string-append " · on " (list-ref (car here) 1)))
                 "   ● here  ◆ in another worktree"))

(define-component "vc-branches"
  (lambda (state)
    (column
     (list 'gap 1 'inset 2)
     (text (hash-ref state 'title) 'face 'ui-muted)
     (ui-table "branches" (list "Branch" "Upstream" "↑ ↓" "Last commit" "When")
               'label "Branches" 'rows 22 'on-activate "vc-branch-activate")
     (text (hash-ref state 'note) 'face 'ui-muted 'wrap #t)))
  #f
  (hash 'what "branches" 'root "" 'title "" 'note "" 'rows (list)))

(define vc-branches-hint
  "RET checks out (a remote branch gets a local one that follows it) · k deletes · m renames · u sets the upstream · l shows the log · b menu · / filters · s sorts")

(define (vc-branches-load! cx root)
  (start-task! cx "vc branches" "vc-branches-done"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list root "failed" (to-string failure)))
                  (cons root (cons "ok" (apply append (vc-git-branches root))))))))

(define-command "vc-branches-done" "vc"
  "Show the branches a task has read, in the branch list that asked."
  "M-x v c - b r a n c h e s - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define root (if (pair? data) (car data) ""))
    (define name (vc-branches-name root))
    (cond
      [(not (and (pair? data) (ui-state name))) #f]
      [(equal? (cadr data) "failed")
       (ui-update! cx name (lambda (state) (hash-insert state 'title (string-append "Cannot read the branches: " (vc-g7-plain (caddr data))))))]
      [else
       (define cells (vc-log-chunks (cddr data) 12))
       (define asked (with-handler (lambda (failure) "") (ui-model-cursor cx name "branches")))
       (define (key-of c) (string-append (car c) ":" (list-ref c 1)))
       (define here (filter (lambda (c) (equal? (list-ref c 9) "1")) cells))
       ;; The cursor stays on its row, and begins on the branch that is checked out.
       (define keep
         (cond [(not (null? (filter (lambda (c) (equal? (key-of c) asked)) cells))) asked]
               [(pair? here) (key-of (car here))]
               [else ""]))
       (ui-model-set! cx name "branches" (vc-branch-rows cells))
       (unless (equal? keep "") (ui-model-view! cx name "branches" keep (list)))
       (ui-set-state! cx name (hash 'what "branches" 'root root 'title (vc-branches-title root cells)
                                    'note vc-branches-hint 'rows cells))])))

(define (vc-branches-open! cx root)
  (define name (vc-branches-name root))
  (%declare-mode-files! name "vc-branches-mode")
  (ui-open! cx "vc-branches" name)
  (ui-set-state! cx name (hash 'what "branches" 'root root 'title "Reading the branches..." 'note "" 'rows (list)))
  (vc-branches-load! cx root))

(define-command "vc-branches" "vc"
  "Show the branches of the repository as a table: the upstream of each, how far ahead and behind it is, its last commit and when. RET checks one out."
  "M-x v c - b r a n c h e s RET"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-branches-open! cx root))))

(define-command "vc-branches-refresh" "vc" "Read the branches again." "g"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-branches-load! cx root))))

(define-command "vc-branches-filter" "vc" "Show only the branches with the text that is typed in a cell." "/"
  (lambda (cx)
    (prompt-text! cx "Filter branches: " "vc-branches-filtered" "")))

(define-command "vc-branches-filtered" "vc" "Filter the branch list by the text typed."
  "M-x v c - b r a n c h e s - f i l t e r e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define name (buffer-name cx))
    (when (and answer (vc-g7-state cx "branches"))
      (ui-model-filter! cx name "branches" answer))))

;;; Doing things to a branch

(define (vc-g7-doing verb)
  (cond [(equal? verb "checkout") "Checking out"]
        [(equal? verb "create") "Creating"]
        [(equal? verb "create-checkout") "Creating and checking out"]
        [(equal? verb "rename") "Renaming"]
        [(equal? verb "checkout-force") "Checking out, throwing away changes,"]
        [(equal? verb "spin-off") "Spinning off"]
        [(equal? verb "reset") "Moving"]
        [(member verb (list "delete" "delete-force")) "Deleting"]
        [else "Changing"]))

(define (vc-g7-done verb)
  (cond [(equal? verb "checkout") "Checked out"]
        [(equal? verb "create") "Created"]
        [(equal? verb "create-checkout") "Created and checked out"]
        [(equal? verb "rename") "Renamed to"]
        [(equal? verb "checkout-force") "Checked out, changes thrown away:"]
        [(equal? verb "spin-off") "Spun off to"]
        [(equal? verb "reset") "Moved"]
        [(member verb (list "delete" "delete-force")) "Deleted"]
        [(equal? verb "upstream") "Upstream set for"]
        [else "Done:"]))

;; Runs one thing to a branch on a task.
(define (vc-g7-run! cx root verb name other track)
  (message! cx (string-append (vc-g7-doing verb) " " name "..."))
  (start-task! cx "vc branch" "vc-g7-acted"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "failed" root verb name other (if track "1" "") (to-string failure)))
                  (list "ok" root verb name other (if track "1" "") (vc-git-branch-act root verb name other track))))))

;; Reads again whatever shows the repository: its status, log and both lists.
(define (vc-g7-after! cx root)
  (define status (string-append "*vc: " (vc-repo-name root) "*"))
  (define log (vc-log-view (vc-log-name root)))
  (when (vc-jj-view status) (vc-jj-read! cx status #f "all"))
  (when (hash-try-get vc-jj-lists (vc-jj-ops-name root)) (vc-jj-ops-load! cx root))
  (when (hash-try-get vc-jj-lists (vc-jj-workspaces-name root)) (vc-jj-workspaces-load! cx root))
  (when (vc-view status) (vc-reload! cx status))
  (when log
    (vc-log-begin! cx root (hash-ref log "kind") (hash-ref log "target") (hash-ref log "options")
                   (hash-ref log "label") #f #f))
  (when (ui-state (vc-branches-name root)) (vc-branches-load! cx root))
  (when (ui-state (vc-worktrees-name root)) (vc-worktrees-load! cx root))
  (when (vc-stash-view (vc-stashes-name root)) (vc-stashes-load! cx root))
  (when (vc-bisect-view (vc-bisect-name root)) (vc-bisect-load! cx root #f)))

(define-command "vc-g7-acted" "vc"
  "Say what was done to a branch, or why Git would not, and read the lists again."
  "M-x v c - g 7 - a c t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) (message! cx "Nothing was done")]
      [(equal? (car data) "ok")
       (define verb (list-ref data 2))
       (vc-g7-after! cx (list-ref data 1))
       (message! cx (string-append (vc-g7-done verb) " " (list-ref data 6)))]
      [else
       (define root (list-ref data 1))
       (define verb (list-ref data 2))
       (define name (list-ref data 3))
       (define why (vc-g7-plain (list-ref data 6)))
       (cond
         ;; The safe delete refused. A task's command cannot ask, so the second question is
         ;; D's, which the message points to.
         [(and (equal? verb "delete") (string-contains? why "not fully merged"))
          (message! cx (string-append name " is not fully merged: its commits may be lost. D deletes it anyway, after asking again"))]
         ;; A remote branch whose local one is there: that is the one to check out.
         [(and (equal? verb "create-checkout") (string-contains? why "is already a branch"))
          (message! cx (string-append name " is already a branch here: checking it out"))
          (vc-g7-run! cx root "checkout" name "" #f)]
         [else (message! cx (string-append "Not done: " why))])])))

(define-command "vc-g7-confirm" "vc"
  "Do what was asked of a branch or a worktree, once the answer is yes."
  "M-x v c - g 7 - c o n f i r m RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(or (not answer) (not (equal? answer "yes")) (null? data)) (message! cx "Nothing done")]
      [(equal? (car data) "branch")
       (vc-g7-run! cx (list-ref data 2) (list-ref data 1) (list-ref data 3) (list-ref data 4)
                   (equal? (list-ref data 5) "1"))]
      ;; A branch of a remote is deleted there, by Git's own push, as a process.
      [(equal? (car data) "remote-delete")
       (vc-run! cx (list-ref data 1) "push-delete" (list) (list-ref data 2) (list-ref data 3) "")
       (vc-process-show! cx (list-ref data 1))]
      [else
       (vc-g7-tree! cx (list-ref data 2) (list-ref data 1) (list-ref data 3) (list-ref data 4) (list-ref data 5))])))

;; A name, from the branch at point if the table is here, else asked for.
(define (vc-g7-with-branch! cx root verb)
  (define at (vc-branches-at cx))
  (cond
    [(and at (equal? (car at) "remote") (not (member verb (list "checkout" "delete"))))
     (message! cx "That is a remote branch: it is only deleted (k) or made local (RET); renames and upstreams are not done to it")]
    [at (vc-g7-do! cx root verb (cadr at) (car at))]
    [else
     (prompt-with-data! cx (cond [(equal? verb "rename") "Rename branch: "]
                                 [(equal? verb "delete") "Delete branch: "]
                                 [(equal? verb "delete-force") "Delete, losing commits, branch: "]
                                 [(equal? verb "upstream") "Set the upstream of branch: "]
                                 [(equal? verb "reset") "Move branch: "]
                                 [else "Check out branch: "])
                        "vc-g7-picked" (vc-g7-source root "local" (list)) (list verb root))]))

(define-command "vc-g7-picked" "vc" "Go on with the branch that was chosen."
  "M-x v c - g 7 - p i c k e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (not (equal? answer "")) (pair? data))
        (vc-g7-do! cx (cadr data) (car data) answer "local")
        (message! cx "No branch chosen"))))

(define (vc-g7-do! cx root verb name kind)
  (cond
    [(equal? verb "checkout")
     (if (equal? kind "remote")
         (vc-g7-remote-checkout! cx root name)
         (vc-g7-run! cx root "checkout" name "" #f))]
    [(and (equal? verb "delete") (equal? kind "remote"))
     (define parts (split-many name "/"))
     (if (null? (cdr parts))
         (message! cx (string-append name " is not a branch of a remote"))
         (vc-g7-ask! cx (string-append "Delete branch " (string-join (cdr parts) "/") " on the remote " (car parts)
                                       "? That changes the server (git push --delete), and Vyne cannot bring it back. ")
                     (list "remote-delete" root (car parts) (string-join (cdr parts) "/"))))]
    [(equal? verb "delete")
     (vc-g7-ask! cx (string-append "Delete branch " name "? Git refuses if it has commits no other branch has. ")
                 (list "branch" "delete" root name "" ""))]
    [(equal? verb "checkout-force")
     (vc-g7-ask! cx (string-append "Check out " name " and THROW AWAY every uncommitted change in your files? They cannot be brought back. ")
                 (list "branch" "checkout-force" root name "" ""))]
    [(equal? verb "delete-force")
     (vc-g7-ask! cx (string-append "Delete branch " name " even if it has commits that no other branch has? They may be lost for good. ")
                 (list "branch" "delete-force" root name "" ""))]
    [(equal? verb "rename")
     (set! vc-g7-pending (hash "root" root "name" name))
     (prompt-text! cx (string-append "Rename " name " to: ") "vc-g7-renamed" name)]
    [(equal? verb "reset")
     (set! vc-g7-pending (hash "root" root "name" name))
     (prompt-with-data! cx (string-append "Reset " name " to (a branch, tag or commit): ") "vc-g7-reset-to"
                        (vc-typed-too (vc-g7-source root "local" (list))) (list root name))
     ;; RET before the choices are there takes what is typed.
     (accept-any-input! cx)]
    [(equal? verb "upstream")
     (prompt-with-data! cx (string-append "Upstream of " name ": ") "vc-g7-upstream-chosen"
                        (vc-g7-source root "remote" (list (list "none" "stop following a branch")))
                        (list root name))]
    [else (message! cx "Nothing to do")]))

(define-command "vc-g7-renamed" "vc" "Rename the branch to the name typed."
  "M-x v c - g 7 - r e n a m e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-g7-pending "root"))
    (define name (hash-try-get vc-g7-pending "name"))
    (if (and answer root name (not (equal? answer "")) (not (equal? answer name)))
        (vc-g7-run! cx root "rename" name answer #f)
        (message! cx "Nothing renamed"))))

;; Reset a branch to a commit. Another branch is moved (git branch -f) after a question;
;; the branch that is checked out is reset as the log's X does it, asking how.
(define-command "vc-g7-reset-to" "vc" "Move the branch to the commit that was typed, or reset the branch checked out, asking how."
  "M-x v c - g 7 - r e s e t - t o RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(or (not answer) (equal? (trim answer) "") (not (pair? data))) (message! cx "Nothing reset")]
      [else
       (define root (car data))
       (define name (cadr data))
       (define target (trim answer))
       (if (equal? name (vc-log-branch root))
           (prompt-with-data!
            cx (string-append "Reset " name " to " target ", how? ") "vc-log-reset-mode"
            (list (list "soft" "move the branch only; every change stays staged" "" "" "")
                  (list "mixed" "move the branch and unstage; the files keep their changes" "" "" "")
                  (list "hard" "move the branch and DISCARD every uncommitted change" "" "" ""))
            (list root target target))
           (vc-g7-ask! cx (string-append "Move branch " name " to " target "? Commits only it reached stay in Git's reflog for a while. ")
                       (list "branch" "reset" root name target "")))])))

(define-command "vc-g7-spun-off" "vc" "Make a new branch of the commits beyond the upstream, and go back to the upstream."
  "M-x v c - g 7 - s p u n - o f f RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-g7-pending "root"))
    (if (and answer root (not (equal? (trim answer) "")))
        (vc-g7-run! cx root "spin-off" (trim answer) "" #f)
        (message! cx "Nothing spun off"))))

(define-command "vc-g7-upstream-chosen" "vc" "Set the upstream of the branch to the branch chosen."
  "M-x v c - g 7 - u p s t r e a m - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (pair? data) (not (equal? answer "")))
        (vc-g7-run! cx (car data) "upstream" (cadr data) (if (equal? answer "none") "" answer) #f)
        (message! cx "No upstream chosen"))))

;; A branch of a remote has a local one made that follows it, named as it is after the
;; remote's name.
(define (vc-g7-remote-checkout! cx root remote)
  (define parts (split-many remote "/"))
  (if (null? (cdr parts))
      (message! cx (string-append remote " is not a branch of a remote"))
      (vc-g7-run! cx root "create-checkout" (string-join (cdr parts) "/") remote #t)))

;; New branches: the name, then what it starts from.
(define (vc-g7-new! cx root verb track)
  (set! vc-g7-pending (hash "root" root "verb" verb "track" (if track "1" "")))
  (prompt-text! cx (if (equal? verb "create") "New branch (stay here): " "New branch (check it out): ")
                "vc-g7-named" ""))

(define-command "vc-g7-named" "vc" "Ask what the new branch starts from."
  "M-x v c - g 7 - n a m e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (cond
      [(or (not answer) (equal? answer "")) (message! cx "No branch made")]
      [else
       (set! vc-g7-pending (hash-insert vc-g7-pending "name" answer))
       (define at (vc-branches-at cx))
       (prompt-text! cx (string-append "Start " answer " from (empty for HEAD): ") "vc-g7-started"
                     (if at (cadr at) ""))])))

(define-command "vc-g7-started" "vc" "Make the new branch from what was typed."
  "M-x v c - g 7 - s t a r t e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-g7-pending "root"))
    (define name (hash-try-get vc-g7-pending "name"))
    (if (and answer root name)
        (vc-g7-run! cx root (hash-ref vc-g7-pending "verb") name answer
                    (equal? (hash-ref vc-g7-pending "track") "1"))
        (message! cx "No branch made"))))

(define (vc-g7-act-on-branch! cx verb)
  (define root (vc-g7-root cx))
  (when root (vc-g7-with-branch! cx root verb)))

(define-command "vc-branch-activate" "vc"
  "Check out the branch of the row that was chosen; a remote branch gets a local one that follows it."
  "M-x v c - b r a n c h - a c t i v a t e RET"
  (lambda (cx)
    (define at (vc-branches-at cx))
    (define root (vc-g7-root cx))
    (cond [(not (and at root)) (message! cx "No branch is chosen")]
          [else (vc-g7-do! cx root "checkout" (cadr at) (car at))])))

(define-command "vc-branch-checkout" "vc" "Check out a branch: the one at point, or one that is asked for." "o"
  (lambda (cx) (vc-g7-act-on-branch! cx "checkout")))
(define-command "vc-branch-delete" "vc" "Delete the branch at point, after asking; a second question comes if it has commits no other branch has." "k"
  (lambda (cx) (vc-g7-act-on-branch! cx "delete")))
(define-command "vc-branch-force-delete" "vc"
  "Delete the branch at point even if it has commits no other branch has, after asking in plain words that they may be lost." "D"
  (lambda (cx) (vc-g7-act-on-branch! cx "delete-force")))
(define-command "vc-branch-rename" "vc" "Rename the branch at point." "m"
  (lambda (cx) (vc-g7-act-on-branch! cx "rename")))
(define-command "vc-branch-upstream" "vc" "Set the upstream of the branch at point." "u"
  (lambda (cx) (vc-g7-act-on-branch! cx "upstream")))
(define-command "vc-branch-reset" "vc" "Move the branch at point to a commit, or reset it if it is checked out." "x"
  (lambda (cx) (vc-g7-act-on-branch! cx "reset")))
(define-command "vc-branch-spin-off" "vc"
  "Make a new branch of the commits this branch has beyond its upstream, check it out and put this branch back at its upstream."
  "M-x v c - b r a n c h - s p i n - o f f RET"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root
      (set! vc-g7-pending (hash "root" root))
      (prompt-text! cx "Spin off new branch (the commits beyond the upstream move to it): " "vc-g7-spun-off" ""))))
(define-command "vc-branch-create" "vc" "Make a branch and check it out." "c"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-g7-new! cx root "create-checkout" #f))))

(define-command "vc-branch-log" "vc" "Show the log of the branch at point." "l"
  (lambda (cx)
    (define at (vc-branches-at cx))
    (define root (vc-g7-root cx))
    (if (and at root)
        (vc-log-begin! cx root "rev" (cadr at) (list) (cadr at) #f #t)
        (message! cx "No branch is chosen"))))

;;; The b menu

(define-menu 'vc-branch-menu "Branch" "Check out, create, rename and delete branches."
  (list
   (list "Arguments"
         (menu-switch "- t" "a new branch follows its start point" "--track")
         (menu-switch "- f" "force: discard uncommitted changes" "--force"))
   (list "Check out"
         (menu-action "b" "branch..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root
                          (prompt-with-data! cx (if (member "--force" arguments) "Check out branch, throwing away changes: " "Check out branch: ")
                                             "vc-g7-picked" (vc-g7-source root "local" (list))
                                             (list (if (member "--force" arguments) "checkout-force" "checkout") root)))))
         (menu-action "l" "track a remote branch..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root
                          (prompt-with-data! cx "Branch of a remote: " "vc-g7-remote-picked" (vc-g7-source root "remote" (list)) (list root)))))
         (menu-action "c" "new branch..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-new! cx root "create-checkout" (member "--track" arguments))))))
   (list "Create"
         (menu-action "n" "new branch, staying here..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-new! cx root "create" (member "--track" arguments)))))
         (menu-action "s" "spin-off from upstream..."
                      (lambda (cx arguments) (run-command! cx "vc-branch-spin-off"))))
   (list "Do"
         (menu-action "m" "rename..." (lambda (cx arguments) (vc-g7-act-on-branch! cx "rename")))
         (menu-destructive (menu-action "x" "reset to..." (lambda (cx arguments) (vc-g7-act-on-branch! cx "reset"))))
         (menu-action "u" "set upstream..." (lambda (cx arguments) (vc-g7-act-on-branch! cx "upstream")))
         (menu-destructive (menu-action "k" "delete..." (lambda (cx arguments) (vc-g7-act-on-branch! cx "delete"))))
         (menu-destructive (menu-action "D" "force delete..." (lambda (cx arguments) (vc-g7-act-on-branch! cx "delete-force")))))
   (list "Show"
         (menu-action "B" "branch list"
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-branches-open! cx root)))))))

(define-command "vc-g7-remote-picked" "vc" "Check out the remote branch that was chosen, as a local one."
  "M-x v c - g 7 - r e m o t e - p i c k e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (pair? data) (not (equal? answer "")))
        (vc-g7-remote-checkout! cx (car data) answer)
        (message! cx "No branch chosen"))))

(bind-key-in "vc-status-mode" "b" "vc-branch-menu")
(for-each
 (lambda (binding) (bind-key-in "vc-branches-mode" (car binding) (cadr binding)))
 (list (list "o" "vc-branch-checkout")
       (list "k" "vc-branch-delete")
       (list "D" "vc-branch-force-delete")
       (list "m" "vc-branch-rename")
       (list "x" "vc-branch-reset")
       (list "u" "vc-branch-upstream")
       (list "c" "vc-branch-create")
       (list "l" "vc-branch-log")
       (list "b" "vc-branch-menu")
       (list "/" "vc-branches-filter")
       (list "g" "vc-branches-refresh")
       (list "?" "describe-mode")
       (list "q" "quit-window")))
(define-reload! "vc-branches-mode" "vc-branches-refresh")
(set-setting-for! (list 'mode 'vc-branches-mode) 'line-numbers 'off)

;;; The worktree list

;; The cells of a worktree's row: path, short HEAD, branch, main, locked, why, prunable,
;; changed and here, as vc-git-worktrees gives them.
(define (vc-tree-branch cells)
  (if (equal? (list-ref cells 2) "") (string-append "detached " (list-ref cells 1)) (list-ref cells 2)))

(define (vc-tree-state cells)
  (define changed (list-ref cells 7))
  (string-join
   (filter (lambda (part) (not (equal? part "")))
           (list (cond [(not (equal? (list-ref cells 6) "")) ""]
                       [(equal? changed "") ""]
                       [(equal? changed "0") "clean"]
                       [else (string-append changed " changed")])
                 (if (equal? (list-ref cells 3) "1") "main checkout" "")
                 (if (equal? (list-ref cells 8) "1") "this window" "")
                 (if (equal? (list-ref cells 4) "1")
                     (if (equal? (list-ref cells 5) "") "locked" (string-append "locked: " (list-ref cells 5)))
                     "")
                 (if (equal? (list-ref cells 6) "") "" (string-append "stale: " (list-ref cells 6)))))
   " · "))

;; A worktree's row: its path, then its branch in green and its state, in a colour for what needs a look.
(define (vc-tree-row cells)
  (define state (vc-tree-state cells))
  (list (car cells) "" (vc-home-path (car cells)) "" #f "text"
        (list (vc-tree-branch cells) "success")
        (list state (cond [(string-contains? state "changed") "warning"]
                          [(or (string-contains? state "locked") (string-contains? state "stale")) "muted"]
                          [else "text"]))))

(define-component "vc-worktrees"
  (lambda (state)
    (column
     (list 'gap 1 'inset 2)
     (text (hash-ref state 'title) 'face 'ui-muted)
     (ui-table "worktrees" (list "Path" "Branch" "State")
               'label "Worktrees" 'rows 14 'on-activate "vc-worktree-activate")
     (text (hash-ref state 'note) 'face 'ui-muted 'wrap #t)))
  #f
  (hash 'what "worktrees" 'root "" 'title "" 'note "" 'rows (list)))

(define (vc-worktrees-load! cx root)
  (start-task! cx "vc worktrees" "vc-worktrees-done"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list root "failed" (to-string failure)))
                  (cons root (cons "ok" (apply append (vc-git-worktrees root))))))))

(define-command "vc-worktrees-done" "vc"
  "Show the worktrees a task has read, in the worktree list that asked."
  "M-x v c - w o r k t r e e s - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define root (if (pair? data) (car data) ""))
    (define name (vc-worktrees-name root))
    (cond
      [(not (and (pair? data) (ui-state name))) #f]
      [(equal? (cadr data) "failed")
       (ui-update! cx name (lambda (state) (hash-insert state 'title (string-append "Cannot read the worktrees: " (vc-g7-plain (caddr data))))))]
      [else
       (define cells (vc-log-chunks (cddr data) 9))
       (define asked (with-handler (lambda (failure) "") (ui-model-cursor cx name "worktrees")))
       (define here (filter (lambda (c) (equal? (list-ref c 8) "1")) cells))
       (define keep
         (cond [(not (null? (filter (lambda (c) (equal? (car c) asked)) cells))) asked]
               [(pair? here) (car (car here))]
               [else ""]))
       (ui-model-set! cx name "worktrees"
                      (map vc-tree-row cells))
       (unless (equal? keep "") (ui-model-view! cx name "worktrees" keep (list)))
       (ui-set-state! cx name
                      (hash 'what "worktrees" 'root root
                            'title (string-append (number->string (length cells)) " worktree" (if (= (length cells) 1) "" "s")
                                                  " of " (vc-home-path root))
                            'note ""
                            'rows cells))])))

(define (vc-worktrees-open! cx root)
  (define name (vc-worktrees-name root))
  (%declare-mode-files! name "vc-worktrees-mode")
  (ui-open! cx "vc-worktrees" name)
  (ui-set-state! cx name (hash 'what "worktrees" 'root root 'title "Reading the worktrees..." 'note "" 'rows (list)))
  (vc-worktrees-load! cx root))

(define-command "vc-worktrees" "vc"
  "Show the worktrees of the repository as a table: where each is, its branch, and whether it has changes or is locked. RET opens its status."
  "M-x v c - w o r k t r e e s RET"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-worktrees-open! cx root))))

(define-command "vc-worktrees-refresh" "vc" "Read the worktrees again." "g"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-worktrees-load! cx root))))

;; The path of the worktree the cursor is on.
(define (vc-worktree-at cx)
  (define name (buffer-name cx))
  (define key (and (vc-g7-state cx "worktrees")
                   (with-handler (lambda (failure) "") (ui-model-cursor cx name "worktrees"))))
  (and key (not (equal? key "")) key))

(define (vc-worktree-cells cx path)
  (define state (vc-g7-state cx "worktrees"))
  (define found (and state (filter (lambda (c) (equal? (car c) path)) (hash-ref state 'rows))))
  (and found (pair? found) (car found)))

(define (vc-g7-tree! cx root verb path branch start)
  (message! cx (string-append (cond [(equal? verb "prune") "Forgetting stale worktrees"]
                                    [(member verb (list "remove" "remove-force")) (string-append "Removing " path)]
                                    [(equal? verb "move") (string-append "Moving " path)]
                                    [(equal? verb "lock") (string-append "Locking " path)]
                                    [(equal? verb "unlock") (string-append "Unlocking " path)]
                                    [else (string-append "Adding " path)])
                              "..."))
  (start-task! cx "vc worktree" "vc-g7-tree-acted"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "failed" root verb path branch start (to-string failure)))
                  (list "ok" root verb path branch start (vc-git-worktree-act root verb path branch start))))))

(define-command "vc-g7-tree-acted" "vc"
  "Say what was done to a worktree, or why Git would not, and read the lists again."
  "M-x v c - g 7 - t r e e - a c t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) (message! cx "Nothing was done")]
      [(equal? (car data) "ok")
       (define verb (list-ref data 2))
       (vc-g7-after! cx (list-ref data 1))
       (message! cx (cond [(equal? verb "prune") "Forgot the stale worktrees"]
                          [(member verb (list "remove" "remove-force")) (string-append "Removed " (list-ref data 3))]
                          [(equal? verb "move") (string-append "Moved to " (list-ref data 6))]
                          [(equal? verb "lock") (string-append "Locked " (list-ref data 3) ": it is not removed or pruned while locked")]
                          [(equal? verb "unlock") (string-append "Unlocked " (list-ref data 3))]
                          [else (string-append "Added " (list-ref data 6))]))]
      [else
       (define verb (list-ref data 2))
       (define why (vc-g7-plain (list-ref data 6)))
       (cond
         [(and (equal? verb "remove") (string-contains? why "--force"))
          (message! cx (string-append (list-ref data 3) " has changes or files Git does not know. K removes it anyway, after asking again"))]
         [else (message! cx (string-append "Not done: " why))])])))

(define (vc-g7-sibling root branch)
  (define parts (filter (lambda (part) (not (equal? part ""))) (split-many root "/")))
  (string-append "/" (string-join (reverse (cdr (reverse parts))) "/") "/" (vc-repo-name root) "-"
                 (string-join (split-many branch "/") "-")))

;; Add: a branch, then a path (a worktree of a new branch asks its name first).
(define (vc-g7-tree-add! cx root verb)
  (set! vc-g7-pending (hash "root" root "verb" verb))
  (cond
    [(equal? verb "add")
     (prompt-with-data! cx "Worktree for branch: " "vc-g7-tree-branch" (vc-g7-source root "local" (list)) (list root))]
    [(equal? verb "add-detached")
     (prompt-text! cx "Worktree with a detached HEAD at (a commit, tag or branch): " "vc-g7-tree-branch" "HEAD")]
    [else (prompt-text! cx "New branch for the worktree: " "vc-g7-tree-branch" "")]))

(define-command "vc-g7-tree-branch" "vc" "Ask where the worktree goes."
  "M-x v c - g 7 - t r e e - b r a n c h RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-g7-pending "root"))
    (cond
      [(or (not answer) (not root) (equal? answer "")) (message! cx "No worktree made")]
      [else
       (set! vc-g7-pending (hash-insert vc-g7-pending "branch" answer))
       (prompt-text! cx "Path of the worktree (full, or from the repository's directory): " "vc-g7-tree-path"
                     (vc-g7-sibling root answer))])))

(define-command "vc-g7-tree-path" "vc" "Add the worktree at the path typed."
  "M-x v c - g 7 - t r e e - p a t h RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-g7-pending "root"))
    (if (and answer root (not (equal? answer "")))
        (vc-g7-tree! cx root (hash-ref vc-g7-pending "verb") answer (hash-ref vc-g7-pending "branch") "")
        (message! cx "No worktree made"))))

;; Remove or visit: the worktree at point, else one chosen from the list.
(define (vc-g7-tree-source root)
  (lambda (input)
    (with-handler
     (lambda (failure) (list))
     (filter (lambda (candidate) (vc-g7-matches? (car candidate) input))
             (map (lambda (cells) (list (car cells) (vc-tree-branch cells))) (vc-git-worktrees root))))))

(define (vc-g7-with-tree! cx root verb)
  (define at (vc-worktree-at cx))
  (if at
      (vc-g7-tree-do! cx root verb at)
      (prompt-with-data! cx (cond [(equal? verb "visit") "Visit worktree: "]
                                  [(equal? verb "remove-force") "Remove, losing changes, worktree: "]
                                  [(equal? verb "move") "Move worktree: "]
                                  [(equal? verb "lock") "Lock worktree: "]
                                  [(equal? verb "unlock") "Unlock worktree: "]
                                  [else "Remove worktree: "])
                         "vc-g7-tree-picked" (vc-g7-tree-source root) (list verb root))))

(define-command "vc-g7-tree-picked" "vc" "Go on with the worktree that was chosen."
  "M-x v c - g 7 - t r e e - p i c k e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (pair? data) (not (equal? answer "")))
        (vc-g7-tree-do! cx (cadr data) (car data) answer)
        (message! cx "No worktree chosen"))))

(define (vc-g7-tree-do! cx root verb path)
  (cond
    [(equal? verb "visit")
     (define found (with-handler (lambda (failure) #f) (vc-root path)))
     (if found
         (vc-open! cx (car found) (cadr found))
         (message! cx (string-append path " is not there or is not a repository")))]
    [(equal? verb "move")
     (set! vc-g7-pending (hash "root" root "path" path))
     (prompt-text! cx (string-append "Move " path " to (a full path, or from the repository's directory): ") "vc-g7-tree-moved" path)]
    [(equal? verb "lock")
     (set! vc-g7-pending (hash "root" root "path" path))
     (prompt-text! cx (string-append "Why is " path " locked (one line, may be empty): ") "vc-g7-tree-locked" "")]
    [(equal? verb "unlock") (vc-g7-tree! cx root "unlock" path "" "")]
    [(equal? verb "remove-force")
     (vc-g7-ask! cx (string-append path " has changes or files Git does not know: removing it LOSES them and cannot be undone. Remove it anyway? ")
                 (list "tree" "remove-force" root path "" ""))]
    [else
     (vc-g7-ask! cx (string-append "Remove the worktree " path "? Its directory is deleted; Git refuses if it has changes. ")
                 (list "tree" "remove" root path "" ""))]))

(define-command "vc-g7-tree-moved" "vc" "Move the worktree to the path typed."
  "M-x v c - g 7 - t r e e - m o v e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-g7-pending "root"))
    (define path (hash-try-get vc-g7-pending "path"))
    (if (and answer root path (not (equal? (trim answer) "")) (not (equal? (trim answer) path)))
        (vc-g7-tree! cx root "move" path (trim answer) "")
        (message! cx "Nothing moved"))))

(define-command "vc-g7-tree-locked" "vc" "Lock the worktree, with the reason typed."
  "M-x v c - g 7 - t r e e - l o c k e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-g7-pending "root"))
    (define path (hash-try-get vc-g7-pending "path"))
    (if (and answer root path)
        (vc-g7-tree! cx root "lock" path (trim answer) "")
        (message! cx "Nothing locked"))))

(define-command "vc-worktree-activate" "vc" "Open the status of the worktree of the row that was chosen."
  "M-x v c - w o r k t r e e - a c t i v a t e RET"
  (lambda (cx)
    (define at (vc-worktree-at cx))
    (define root (vc-g7-root cx))
    (if (and at root) (vc-g7-tree-do! cx root "visit" at) (message! cx "No worktree is chosen"))))

(define-command "vc-worktree-remove" "vc" "Remove the worktree at point, after asking." "k"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-g7-with-tree! cx root "remove"))))

(define-command "vc-worktree-force-remove" "vc"
  "Remove the worktree at point even though it has changes, after asking in plain words that they are lost." "K"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-g7-with-tree! cx root "remove-force"))))

(define (vc-g7-prune-ask! cx root)
  (vc-g7-ask! cx "Forget the worktrees whose directories are gone? Nothing else is touched. "
              (list "tree" "prune" root "" "" "")))

(define-command "vc-worktree-move" "vc" "Move the worktree at point to another path." "m"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-g7-with-tree! cx root "move"))))
(define-command "vc-worktree-lock" "vc" "Lock the worktree at point, so that Git does not remove or prune it." "L"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-g7-with-tree! cx root "lock"))))
(define-command "vc-worktree-unlock" "vc" "Unlock the worktree at point." "U"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-g7-with-tree! cx root "unlock"))))

(define-command "vc-worktree-prune" "vc" "Forget the worktrees whose directories are gone, after asking." "P"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-g7-prune-ask! cx root))))

(define-menu 'vc-worktree-menu "Worktree" "Add, visit and remove the worktrees of a repository."
  (list
   (list "Create"
         (menu-action "b" "for a branch..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-tree-add! cx root "add"))))
         (menu-action "c" "with a new branch..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-tree-add! cx root "add-new"))))
         (menu-action "d" "detached, at a commit..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-tree-add! cx root "add-detached")))))
   (list "This one"
         (menu-action "g" "visit"
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-with-tree! cx root "visit"))))
         (menu-action "m" "move..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-with-tree! cx root "move"))))
         (menu-action "L" "lock..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-with-tree! cx root "lock"))))
         (menu-action "U" "unlock"
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-with-tree! cx root "unlock"))))
         (menu-destructive (menu-action "k" "remove..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-with-tree! cx root "remove")))))
         (menu-destructive (menu-action "K" "remove, even with changes..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-with-tree! cx root "remove-force")))))
         (menu-action "P" "prune stale"
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g7-prune-ask! cx root)))))
   (list "Show"
         (menu-action "l" "worktree list"
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-worktrees-open! cx root)))))))

(bind-key-in "vc-status-mode" "Z" "vc-worktree-menu")
(for-each
 (lambda (binding) (bind-key-in "vc-worktrees-mode" (car binding) (cadr binding)))
 (list (list "k" "vc-worktree-remove")
       (list "m" "vc-worktree-move")
       (list "L" "vc-worktree-lock")
       (list "U" "vc-worktree-unlock")
       (list "K" "vc-worktree-force-remove")
       (list "P" "vc-worktree-prune")
       (list "Z" "vc-worktree-menu")
       (list "g" "vc-worktrees-refresh")
       (list "?" "describe-mode")
       (list "q" "quit-window")))
(define-reload! "vc-worktrees-mode" "vc-worktrees-refresh")
(set-setting-for! (list 'mode 'vc-worktrees-mode) 'line-numbers 'off)

;;; Fetch, pull, push, merge and rebase (G8a)

;; Rust checks the names and the repository's own settings and builds the command line
;; (vcremote.rs); it is run by start-process! into a buffer of its own, so that Git's
;; progress is seen as it comes, and what it printed is kept in an entry of
;; *vc-process: <repo>*. Nothing here asks Git on the editor's thread but short local
;; questions; a remote is never waited for there.

(define-major-mode "vc-process-mode" "Git processes"
  "Read what Git was asked to run, fold each run's output, and settle what stopped."
  (list))

;; The runs of each repository, oldest first: each a hash of its id, command as read,
;; state (starting, running, ok, failed or stopped), when it began, how long it took,
;; summary, hint, output, the last line of progress, fold, remote, branch, arguments,
;; what to do after it, its own buffer and the files in conflict.
(define vc-runs (hash))
(define vc-run-count 0)
;; The buffer each run writes into, with the repository and run it is for.
(define vc-run-buffers (hash))
;; By process buffer: its repository, its rows and the row the cursor was last on.
(define vc-process-views (hash))

(define (vc-process-name root) (string-append "*vc-process: " (vc-repo-name root) "*"))
(define (vc-runs-of root) (or (hash-try-get vc-runs root) (list)))

(define (vc-run-get root id)
  (define found (filter (lambda (run) (equal? (hash-ref run "id") id)) (vc-runs-of root)))
  (and (pair? found) (car found)))

(define (vc-run-put! root run)
  (define id (hash-ref run "id"))
  (set! vc-runs
        (hash-insert vc-runs root
                     (if (vc-run-get root id)
                         (map (lambda (one) (if (equal? (hash-ref one "id") id) run one)) (vc-runs-of root))
                         (append (vc-runs-of root) (list run))))))

(define (vc-run-set! root id key value)
  (define run (vc-run-get root id))
  (when run (vc-run-put! root (hash-insert run key value))))

;; A run with these keys and values set, as a flat list.
(define (vc-run-with run pairs)
  (if (null? pairs) run (vc-run-with (hash-insert run (car pairs) (cadr pairs)) (cddr pairs))))

(define (vc-run-live? run) (member (hash-ref run "state") (list "starting" "running")))

;; "1.2 s", "14 s", "2 min 5 s".
(define (vc-run-time ms)
  (define tenths (quotient ms 100))
  (cond
    [(< ms 10000) (string-append (number->string (quotient tenths 10)) "." (number->string (modulo tenths 10)) " s")]
    [(< ms 60000) (string-append (number->string (quotient ms 1000)) " s")]
    [else (string-append (number->string (quotient ms 60000)) " min " (number->string (modulo (quotient ms 1000) 60)) " s")]))

(define (vc-run-glyph run)
  (define state (hash-ref run "state"))
  (cond [(vc-run-live? run) "●"] [(equal? state "ok") "✓"] [else "✗"]))

;; Whether an entry shows its output: those that are going on or went wrong do, until
;; the user folds them, and those that went well do not, until they unfold them.
(define (vc-run-open? run)
  (define fold (hash-ref run "fold"))
  (cond [(equal? fold "open") #t] [(equal? fold "closed") #f] [else (not (equal? (hash-ref run "state") "ok"))]))

(define (vc-run-output-lines run)
  (define lines (split-many (hash-ref run "output") "\n"))
  (define kept (filter (lambda (line) (not (equal? (trim line) ""))) lines))
  ;; The trailer Vyne adds to a process's output says nothing more.
  (define last (and (pair? kept) (list-ref kept (- (length kept) 1))))
  (define body
    (if (and last (or (equal? last "Finished") (starts-with? last "Exited with code ")
                      (starts-with? last "Ended by signal ") (starts-with? last "Failed: ")))
        (reverse (cdr (reverse kept)))
        kept))
  (define count (length body))
  (if (> count 80) (append (list "… (the first lines are left out)") (drop body (- count 80))) body))

(define (vc-run-keys-lines run)
  (define hint (hash-ref run "hint"))
  (define remote (hash-ref run "remote"))
  (define branch (hash-ref run "branch"))
  (cond
    [(and (equal? hint "rejected") (not (equal? remote "")))
     (list (string-append "Push rejected: " remote "/" branch " has "
                          (let ([n (hash-ref run "behind")])
                            (cond [(equal? n "1") "1 commit"] [(or (equal? n "") (equal? n "0")) "commits"] [else (string-append n " commits")]))
                          " you don't have.")
           "  r  Pull with rebase, then push   the usual fix"
           "  l  Show their commits first"
           "  f  Force with lease…   replaces their commits; asks again")]
    [(equal? hint "edit")
     (list "  c w  change this commit's message   c a  amend it   r c  continue   r s  skip   r a  abort")]
    [(equal? hint "reword")
     (list "  The message is open: C-c C-c amends the commit and goes on, C-c C-k goes on with the message as it is   r a  abort")]
    [(equal? hint "stash-conflict")
     (list "  The files with conflicts are left in your working tree: fix them and stage them (s). A popped stash is kept: z k drops it once it is settled.")]
    [(equal? hint "credentials")
     (list "Vyne does not ask for a password or passphrase yet: add the key to ssh-agent (ssh-add) or set up a credential helper, then run it again.")]
    [(equal? hint "conflict")
     (list "  RET  open the merge editor   S  skip this commit   A  abort   C-c C-c  continue, once the files are staged"
           "  (in a merge: m c continues and m a aborts, in the status buffer)")]
    [else (list)]))

;; What the buffer shows: text and rows (what each line stands for).
(define (vc-process-layout root)
  (define lines (list))
  (define rows (list))
  (define (add! line row) (set! lines (cons line lines)) (set! rows (cons row rows)))
  (define jj (hash-try-get vc-jj-roots root))
  (add! (string-append (if jj "Jujutsu in " "Git in ") root) (list "title"))
  (add! "" (list "blank"))
  (define runs (vc-runs-of root))
  (when (null? runs)
    (add! (if jj
              "Nothing has run yet: d describes, n starts a change, s squashes, f fetches and P pushes, from the status buffer."
              "Nothing has run yet: f fetches, F pulls, P pushes, m merges and r rebases, from the status buffer.")
          (list "title")))
  (for-each
   (lambda (run)
     (define id (hash-ref run "id"))
     (define open (vc-run-open? run))
     (define live (vc-run-live? run))
     (add! (string-append (if open "▾ " "▸ ") (vc-run-glyph run) " " (hash-ref run "shown")
                          "  · " (vc-run-time (if live (- (vc-now-ms) (hash-ref run "start")) (hash-ref run "ms")))
                          (cond [live ""] [(equal? (hash-ref run "summary") "") ""]
                                [else (string-append " · " (hash-ref run "summary"))]))
           (list "entry" id))
     (when open
       ;; What to do about it comes before the output, which may be long.
       (unless live
         (for-each (lambda (line) (add! (string-append "  " line) (list "body" id))) (vc-run-keys-lines run)))
       (when (and (not live) (pair? (hash-ref run "conflicts")))
         (add! "    Conflicted files:" (list "body" id))
         (for-each (lambda (path) (add! (string-append "      " path) (list "file" id path))) (hash-ref run "conflicts")))
       (if live
           (unless (equal? (hash-ref run "live") "") (add! (string-append "    " (hash-ref run "live")) (list "body" id)))
           (for-each (lambda (line) (add! (string-append "    " line) (list "body" id))) (vc-run-output-lines run))))
     (add! "" (list "blank")))
   runs)
  (list (string-join (reverse lines) "\n") (reverse rows)))

(define (vc-process-view name) (hash-try-get vc-process-views name))

(define (vc-process-row cx)
  (define view (vc-process-view (buffer-name cx)))
  (define rows (if view (hash-ref view "rows") (list)))
  (define line (vc-current-line cx))
  (and view (< line (length rows)) (list-ref rows line)))

;; Draws the buffer of a repository's runs again, the cursor on the row that stands for
;; `locator`, else where it was.
(define (vc-process-draw! cx root locator)
  (define name (vc-process-name root))
  (define before (vc-process-view name))
  (define laid (vc-process-layout root))
  (define rows (cadr laid))
  (define wanted (or locator (and before (hash-ref before "at"))))
  (define found (and wanted (vc-index-of rows wanted)))
  (define line (or found (max 0 (- (length rows) 1))))
  (set! vc-process-views
        (hash-insert vc-process-views name
                     (hash "root" root "rows" rows "at" (and found (list-ref rows found)))))
  (%declare-mode-files! name "vc-process-mode")
  (refresh-buffer-text-faced-at! cx name (car laid) line (list)))

;; Remembers the row the cursor is on, for the next time the buffer is drawn.
(define (vc-process-remember! cx)
  (define row (vc-process-row cx))
  (when row
    (define name (buffer-name cx))
    (set! vc-process-views
          (hash-insert vc-process-views name (hash-insert (vc-process-view name) "at" row)))))

(define (vc-process-show! cx root)
  (vc-process-draw! cx root #f)
  (display-buffer cx (vc-process-name root)))

;;; Running something

(define (vc-g8-words options) (string-join options ","))
(define (vc-g8-options text) (if (equal? text "") (list) (split-many text ",")))

(define (vc-run-shown verb options remote branch)
  (string-join (append (list "git" verb) options (if (equal? remote "") (list) (list remote))
                       (if (equal? branch "") (list) (list branch)))
               " "))

;; The push that waits for the answer about hooks: what vc-run! was given but the context.
(define vc-push-waiting #f)

;; Starts Git for a verb. A push runs the pre-push hook only as the user has said, and is
;; asked the first time, as a commit is.
(define (vc-run! cx root verb options remote branch after)
  (define asked-of (and (member verb (list "push" "push-delete")) (not (member "--verify" options))))
  ;; The hooks, if one of them runs on a push; or why that cannot be told, as when there is
  ;; no connection yet to the machine the repository is on. Nothing is pushed unasked then.
  (define hooks
    (if asked-of
        (with-handler (lambda (failure) (vc-g7-plain failure))
                      (let ([all (vc-git-hooks root)]) (if (vc-pushes-run? root all) all (list))))
        (list)))
  (define runs (pair? hooks))
  (define known (and runs (vc-push-answer root)))
  (cond
    [(string? hooks)
     (message! cx (string-append "Not pushed: cannot tell whether a hook would run: " hooks))]
    [(and runs (not known))
     (set! vc-push-waiting (list root verb options remote branch after))
     (vc-ask-hooks! cx root hooks "vc-push-hooks")]
    [else
     (vc-run-start! cx root verb (if (equal? known "y") (append options (list "--verify")) options)
                    remote branch after)]))

;; Rust builds the line (on a task, as it asks Git a few short things), and the process
;; writes into a buffer of its own.
(define (vc-run-start! cx root verb options remote branch after)
  (set! vc-run-count (+ vc-run-count 1))
  (define id (number->string vc-run-count))
  (vc-run-put! root
               (hash "id" id "root" root "verb" verb "shown" (vc-run-shown verb options remote branch)
                     "state" "starting" "start" (vc-now-ms) "ms" 0 "summary" "" "hint" "" "output" ""
                     "live" "" "fold" "" "behind" "" "remote" remote "branch" branch "options" options "after" after
                     "buffer" (string-append " *vc-run " id "*") "conflicts" (list)))
  (vc-process-draw! cx root (list "entry" id))
  (message! cx (string-append "Running git " verb "... ($ shows how it goes)"))
  (start-task! cx "vc git" "vc-run-built"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "failed" root id (vc-g7-plain failure)))
                  (append (list "ok" root id) (vc-git-command root verb options remote branch))))))

(define-command "vc-run-built" "vc"
  "Start the Git command that was built, in a buffer of its own, or say why it was refused."
  "M-x v c - r u n - b u i l t RET"
  (lambda (cx)
    (define data (command-data cx))
    (define root (if (pair? data) (cadr data) ""))
    (define run (and (pair? data) (vc-run-get root (caddr data))))
    (cond
      [(not run) #f]
      [(equal? (car data) "failed")
       (define id (caddr data))
       (vc-run-put! root (hash-insert (hash-insert (hash-insert run "state" "failed") "summary" (cadddr data)) "fold" "open"))
       (vc-process-show! cx root)
       (message! cx (string-append "Not run: " (cadddr data)))]
      [else
       (define buffer (hash-ref run "buffer"))
       (set! vc-run-buffers (hash-insert vc-run-buffers buffer (list root (hash-ref run "id"))))
       (vc-run-put! root (hash-insert (hash-insert (hash-insert run "state" "running") "shown" (cadddr data)) "start" (vc-now-ms)))
       (start-process! cx buffer (drop data 4) root "vc-run-ended" #t)
       (vc-process-draw! cx root #f)])))

;; The last line of what is printed so far, which is the progress when Git shows it.
(define (vc-run-tail cx buffer)
  (define id (buffer-id cx buffer))
  (define size (if id (buffer-size-of cx id) 0))
  (define (from start)
    (with-handler (lambda (failure) #f) (buffer-substring-of cx id start size)))
  (if (not id)
      ""
      (let loop ([start (max 0 (- size 600))] [tries 0])
        (define text (from start))
        (cond [text text] [(> tries 4) ""] [else (loop (+ start 1) (+ tries 1))]))))

(define (vc-run-last-line text)
  (define lines (filter (lambda (line) (not (equal? (trim line) ""))) (split-many text "\n")))
  (if (null? lines) "" (vc-strip-userinfo (trim (list-ref lines (- (length lines) 1))))))

(define-command "vc-run-ended" "vc"
  "Show the progress of a Git command as it comes, and settle what it came to when it ends."
  "M-x v c - r u n - e n d e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define found (and (pair? data) (pair? (cdr data)) (hash-try-get vc-run-buffers (cadr data))))
    (cond
      [(not found) #f]
      [(equal? (car data) "output")
       (vc-run-set! (car found) (cadr found) "live" (vc-run-last-line (vc-run-tail cx (cadr data))))
       (vc-process-draw! cx (car found) #f)]
      [(equal? (car data) "ended") (vc-run-finish! cx (car found) (cadr found) data)])))

(define (vc-run-finish! cx root id data)
  (define run (vc-run-get root id))
  (define buffer (cadr data))
  (define code (if (and (equal? (caddr data) "exited") (string->number (cadddr data))) (string->number (cadddr data)) -1))
  (define bid (buffer-id cx buffer))
  (define output (if bid (vc-run-text cx bid) ""))
  (define verb (hash-ref run "verb"))
  (define remote (hash-ref run "remote"))
  (define branch (hash-ref run "branch"))
  ;; Its own buffer goes: what it printed is kept, with no user or password in a URL.
  (when bid (kill-buffer! cx bid))
  (set! vc-run-buffers (hash-insert vc-run-buffers buffer #f))
  (vc-run-put! root (hash-insert (hash-insert run "ms" (- (vc-now-ms) (hash-ref run "start"))) "live" ""))
  (start-task! cx "vc git result" "vc-run-summarized"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "failed" root id (vc-g7-plain failure)))
                  (let ([said (if (starts-with? verb "jj-") (vc-jj-summary output code) (vc-git-summary root verb output code))])
                    (append (list "ok" root id) said
                            ;; How many commits a rejected push is behind, for the line that says so.
                            (list (if (and (equal? (list-ref said 2) "rejected") (not (equal? remote "")))
                                      (with-handler (lambda (failure) "") (vc-git-behind root remote branch))
                                      ""))
                            ;; The message of the commit a rebase stopped at to reword it.
                            (list (if (equal? (list-ref said 2) "reword") (vc-reword-message root) ""))
                            (if (or (equal? (car said) "stopped") (equal? (list-ref said 2) "stash-conflict")) (vc-git-conflicts root) (list))))))))

(define (vc-reword-message root)
  (with-handler (lambda (failure) "")
                (let ([joined (vc-git-squash-message root)])
                  (if (equal? joined "")
                      (let ([recent (vc-git-recent root 1)]) (if (pair? recent) (caddr (car recent)) ""))
                      joined))))

(define (vc-run-text cx bid)
  (define size (buffer-size-of cx bid))
  (or (with-handler (lambda (failure) #f) (buffer-substring-of cx bid 0 size)) ""))

(define-command "vc-run-summarized" "vc"
  "Say what a Git command came to, read the status again, and go on with what was to follow."
  "M-x v c - r u n - s u m m a r i z e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define root (if (pair? data) (cadr data) ""))
    (define run (and (pair? data) (vc-run-get root (caddr data))))
    (when run
      (define ok (equal? (car data) "ok"))
      (define state (if ok (list-ref data 3) "failed"))
      (define summary (if ok (list-ref data 4) (cadddr data)))
      (define hint (if ok (list-ref data 5) ""))
      (define after (hash-ref run "after"))
      (vc-run-put! root
                   (vc-run-with run
                                (list "state" state "summary" summary "hint" hint
                                      "output" (if ok (list-ref data 6) "")
                                      "behind" (if ok (list-ref data 7) "")
                                      "conflicts" (if ok (drop data 9) (list)))))
      (vc-g7-after! cx root)
      (vc-process-draw! cx root (if (equal? state "ok") #f (list "entry" (hash-ref run "id"))))
      (unless (equal? state "ok") (display-buffer cx (vc-process-name root)))
      ;; A rejected push waits for r, l or f, which are keys of the process pane: one line says so, and
      ;; that pane's key bar has them.
      (message! cx (if (equal? hint "rejected")
                       "push rejected: C-x o to the process pane, then r pulls with rebase, l shows their commits, f forces"
                       (string-append (hash-ref run "shown") ": " summary)))
      (when (and ok (equal? hint "reword")) (set! vc-reword-want (list root (list-ref data 8))))
      (when (equal? after "bisect") (vc-bisect-load! cx root #t))
      (when (equal? state "ok")
        (cond
          [(starts-with? after "bisect-then:") (vc-bisect-then! cx root after)]
          [(equal? after "push")
           (vc-run! cx root "push" (list) (hash-ref run "remote") (hash-ref run "branch") "")]
          [(equal? after "log")
           (vc-log-begin! cx root "range" (string-append "HEAD.." (hash-ref run "remote") "/" (hash-ref run "branch"))
                          (list) "what they have" #f #t)])))))

;;; Asking where

(define (vc-g8-head root)
  (define view (vc-view (string-append "*vc: " (vc-repo-name root) "*")))
  (if view (car (hash-ref view "status")) (list "" "" "" "0" "0")))

(define (vc-g8-branch root) (list-ref (vc-g8-head root) 0))

;; The remote and branch an upstream such as origin/main names, or #f.
(define (vc-g8-upstream root)
  (define upstream (list-ref (vc-g8-head root) 2))
  (define remotes (with-handler (lambda (failure) (list)) (vc-git-remotes root)))
  (let loop ([left remotes])
    (cond
      [(equal? upstream "") #f]
      [(null? left) #f]
      [(starts-with? upstream (string-append (car left) "/"))
       (list (car left) (substring upstream (+ 1 (string-length (car left))) (string-length upstream)))]
      [else (loop (cdr left))])))

(define (vc-g8-remote-source root)
  (lambda (input)
    (with-handler
     (lambda (failure) (list))
     (map (lambda (name) (list name "remote" "remote"))
          (filter (lambda (name) (vc-g7-matches? name input)) (vc-git-remotes root))))))

;; The branches to merge or rebase onto, or any other commit, typed as Git takes it.
(define (vc-g8-branch-source root)
  (define local (vc-g7-source root "local" (list)))
  (define remote (vc-g7-source root "remote" (list)))
  (vc-typed-too (lambda (input) (append (local input) (remote input)))))

;; What a source finds, then the input itself unless that is among it. Git says so if it
;; is no commit.
(define (vc-typed-too source)
  (lambda (input)
    (define found (source input))
    (if (or (equal? input "") (assoc input found))
        found
        (append found (list (list input "this revision, as typed"))))))

;; A remote is asked for, then for pull and push a branch of it.
(define (vc-g8-ask-remote! cx root verb options)
  (define remotes (with-handler (lambda (failure) (list)) (vc-git-remotes root)))
  (if (null? remotes)
      (message! cx "This repository has no remote")
      (prompt-with-data! cx (string-append (vc-g8-title verb) " remote: ") "vc-g8-remote-chosen"
                         (vc-g8-remote-source root) (list verb root (vc-g8-words options)))))

(define (vc-g8-title verb)
  (cond [(equal? verb "fetch") "Fetch from"] [(equal? verb "pull") "Pull from"] [else "Push to"]))

(define-command "vc-g8-remote-chosen" "vc" "Go on with the remote that was chosen."
  "M-x v c - g 8 - r e m o t e - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(or (not answer) (equal? answer "") (null? data)) (message! cx "No remote chosen")]
      [(equal? (car data) "fetch") (vc-run! cx (cadr data) "fetch" (vc-g8-options (caddr data)) answer "" "")]
      [else
       (set! vc-g8-pending (hash "verb" (car data) "root" (cadr data) "options" (caddr data) "remote" answer))
       (prompt-text! cx (string-append "Branch of " answer ": ") "vc-g8-branch-chosen"
                     (vc-g8-branch (cadr data)))])))

(define vc-g8-pending (hash))

(define-command "vc-g8-branch-chosen" "vc" "Pull or push the branch that was typed."
  "M-x v c - g 8 - b r a n c h - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (if (and answer (not (equal? answer "")) (hash-try-get vc-g8-pending "root"))
        (vc-run! cx (hash-ref vc-g8-pending "root") (hash-ref vc-g8-pending "verb")
                 (vc-g8-options (hash-ref vc-g8-pending "options")) (hash-ref vc-g8-pending "remote") answer "")
        (message! cx "No branch chosen"))))

;; Fetch: the upstream's remote, or another, or all.
(define (vc-g8-fetch! cx root options where)
  (define upstream (vc-g8-upstream root))
  (cond
    [(equal? where "all") (vc-run! cx root "fetch" options "" "" "")]
    [(equal? where "upstream")
     (if upstream
         (vc-run! cx root "fetch" options (car upstream) "" "")
         (vc-g8-ask-remote! cx root "fetch" options))]
    [else (vc-g8-ask-remote! cx root "fetch" options)]))

;; Pull and push: the upstream, or after asking where.
(define (vc-g8-sync! cx root verb options where)
  (define upstream (vc-g8-upstream root))
  (cond
    [(and (equal? where "upstream") upstream)
     (vc-run! cx root verb options (car upstream) (cadr upstream) "")]
    [(and (equal? where "upstream") (equal? verb "push"))
     ;; The first push of a branch sets where it follows.
     (message! cx "This branch has no upstream: push it to a remote, which becomes its upstream")
     (vc-g8-ask-remote! cx root verb (if (member "--set-upstream" options) options (append options (list "--set-upstream"))))]
    [else (vc-g8-ask-remote! cx root verb options)]))

(define-menu 'vc-fetch-menu "Fetch" "Get the commits of a remote, changing none of your branches."
  (list
   (list "Arguments"
         (menu-switch "- p" "remove remote branches that are gone" "--prune"))
   (list "Fetch from"
         (menu-action "u" "the upstream's remote"
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g8-fetch! cx root arguments "upstream"))))
         (menu-action "e" "another remote..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g8-fetch! cx root arguments "elsewhere"))))
         (menu-action "a" "all remotes"
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g8-fetch! cx root arguments "all")))))))

(define-menu 'vc-pull-menu "Pull" "Fetch, then merge or rebase what came into this branch."
  (list
   (list "Arguments"
         (menu-switch "- r" "rebase instead of merging" "--rebase")
         (menu-switch "- f" "only if it fast-forwards" "--ff-only")
         (menu-switch "- a" "stash changes first, and put them back" "--autostash"))
   (list "Pull from"
         (menu-action "u" "the upstream"
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g8-sync! cx root "pull" arguments "upstream"))))
         (menu-action "e" "a remote and branch..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g8-sync! cx root "pull" arguments "elsewhere")))))))

(define-menu 'vc-push-menu "Push" "Send the commits of this branch to a remote."
  (list
   (list "Arguments"
         (menu-switch "- u" "make the remote branch this one's upstream" "--set-upstream")
         (menu-switch "- h" "run the pre-push hook" "--verify"))
   (list "Push to"
         (menu-action "u" "the upstream (the first push sets it)"
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g8-sync! cx root "push" arguments "upstream"))))
         (menu-action "e" "a remote and branch..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-g8-sync! cx root "push" arguments "elsewhere")))))
   (list "Replace what is there"
         (menu-destructive (menu-action "f" "force with lease, to the upstream..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (define upstream (and root (vc-g8-upstream root)))
                        (cond
                          [(not root) #f]
                          [upstream (vc-g8-force! cx root (car upstream) (cadr upstream)
                                                  (filter (lambda (option) (equal? option "--verify")) arguments))]
                          [else (message! cx "This branch has no upstream to replace commits on")])))))))

(define-menu 'vc-merge-menu "Merge" "Bring another branch into this one, or go on with a merge that stopped."
  (list
   (list "Arguments"
         (menu-switch "- n" "always make a merge commit" "--no-ff")
         (menu-switch "- f" "only if it fast-forwards" "--ff-only")
         (menu-switch "- a" "stash changes first, and put them back" "--autostash"))
   (list "Merge"
         (menu-action "m" "a branch..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root
                          (prompt-with-data! cx "Merge branch: " "vc-g8-target-chosen"
                                             (vc-g8-branch-source root)
                                             (list "merge" root (vc-g8-words arguments)))))))
   (list "When it stopped"
         (menu-action "c" "continue, once the conflicts are staged"
                      (lambda (cx arguments) (vc-g8-operation! cx "continue")))
         (menu-destructive (menu-action "a" "abort..."
                      (lambda (cx arguments) (vc-g8-operation! cx "abort")))))))

(define-menu 'vc-rebase-menu "Rebase" "Move this branch's commits onto another, or go on with a rebase that stopped."
  (list
   (list "Arguments"
         (menu-switch "- a" "stash changes first, and put them back" "--autostash")
         (menu-switch "- m" "keep the merges, making them again" "--rebase-merges")
         (menu-switch "- u" "move the branches that point into the commits" "--update-refs"))
   (list "Rebase"
         (menu-action "r" "onto a branch..."
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root
                          (prompt-with-data! cx "Rebase onto: " "vc-g8-target-chosen"
                                             (vc-g8-branch-source root)
                                             (list "rebase" root (vc-g8-words arguments))))))
         (menu-action "u" "onto the upstream"
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (define upstream (and root (list-ref (vc-g8-head root) 2)))
                        (cond [(not root) #f]
                              [(equal? upstream "") (message! cx "This branch has no upstream")]
                              [else (vc-run! cx root "rebase" arguments "" upstream "")])))
         (menu-action "i" "interactively, from the commit at point or one asked for..."
                      (lambda (cx arguments) (vc-rebase-ask! cx arguments))))
   (list "When it stopped"
         (menu-action "c" "continue, once the conflicts are staged"
                      (lambda (cx arguments) (vc-g8-operation! cx "continue")))
         (menu-action "s" "skip this commit..."
                      (lambda (cx arguments) (vc-g8-operation! cx "skip")))
         (menu-destructive (menu-action "a" "abort..."
                      (lambda (cx arguments) (vc-g8-operation! cx "abort")))))))

(define-command "vc-g8-target-chosen" "vc" "Merge or rebase onto the branch that was chosen."
  "M-x v c - g 8 - t a r g e t - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (not (equal? answer "")) (pair? data))
        (vc-run! cx (cadr data) (car data) (vc-g8-options (caddr data)) "" answer "")
        (message! cx "No branch chosen"))))

;;; Going on with a rebase or a merge that stopped, and questions

(define (vc-g8-ask! cx question data)
  (prompt-with-data! cx question "vc-g8-confirm"
                     (list (list "no" "leave everything as it is") (list "yes" "go on"))
                     data)
  (set-history-order! cx #f))

;; Continue, skip or abort what is going on in the repository.
(define (vc-g8-operation! cx verb)
  (define root (vc-g7-root cx))
  (when root
    (define now (vc-operation root))
    (define kind (car now))
    (cond
      [(equal? kind "") (message! cx "Nothing is going on to continue, skip or abort")]
      [(equal? kind "bisect") (message! cx "A bisect is marked and reset from its buffer: B shows the menu")]
      [(and (equal? verb "skip") (equal? kind "merge")) (message! cx "A merge cannot be skipped: continue it, or abort it")]
      [(equal? verb "abort")
       (vc-g8-ask! cx (string-append "Abort the " kind "? What it did so far is undone. ") (list "operation" root "abort"))]
      [(and (equal? verb "continue") (pair? (with-handler (lambda (failure) (list)) (vc-git-conflicts root))))
       (message! cx "Files still have conflicts: fix them and stage them (s) first")]
      [(equal? verb "skip")
       (vc-g8-ask! cx "Skip this commit? Its changes are dropped from the rebase. " (list "operation" root "skip"))]
      [else (vc-run! cx root verb (list) "" "" "")])))

;; Force push: a question that says what it does, and a second if the remote has commits
;; this branch has not.
(define (vc-g8-force! cx root remote branch options)
  (vc-g8-ask! cx (string-append "Force push " (vc-g8-branch root) " to " remote "/" branch
                                "? This replaces the commits there with yours; Git refuses if it moved since you last fetched. ")
              (append (list "force" root remote branch) options)))

(define-command "vc-g8-confirm" "vc"
  "Do what was asked of Git, once the answer is yes."
  "M-x v c - g 8 - c o n f i r m RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(or (not answer) (not (equal? answer "yes")) (null? data)) (message! cx "Nothing done")]
      [(equal? (car data) "operation") (vc-run! cx (cadr data) (caddr data) (list) "" "" "")]
      [(equal? (car data) "stop") (vc-g8-stop! cx (cadr data) (caddr data))]
      [(equal? (car data) "stash-drop") (vc-run! cx (cadr data) "stash-drop" (list) (caddr data) "" "")]
      [(equal? (car data) "force")
       (define behind (string->number (with-handler (lambda (failure) "0") (vc-git-behind (cadr data) (caddr data) (cadddr data)))))
       (if (and behind (> behind 0))
           (vc-g8-ask! cx (string-append (caddr data) "/" (cadddr data) " has " (number->string behind)
                                         (if (= behind 1) " commit" " commits")
                                         " that are not here. Forcing deletes them from the remote. Really? ")
                       (cons "force-go" (cdr data)))
           (vc-run! cx (cadr data) "push" (cons "--force-with-lease" (list-tail data 4)) (caddr data) (cadddr data) ""))]
      [(equal? (car data) "force-go")
       (vc-run! cx (cadr data) "push" (cons "--force-with-lease" (list-tail data 4)) (caddr data) (cadddr data) "")]
      [else (message! cx "Nothing done")])))

;;; Passwords and passphrases (G8a): `vyne askpass`

;; Git and ssh, run by Vyne for a remote, run `vyne askpass` for a secret. The server queues
;; the question and runs this command; the answer is typed where it shows as dots, and goes
;; only to Rust (`vc-askpass-answer`): never into a buffer, a message, the history, a file or
;; a command line. The question is the prompt text of Git or ssh, cleaned of escapes.
(define-command "vc-askpass-start" "vc"
  "Ask the user for the secret that `vyne askpass` asked for."
  "M-x v c - a s k p a s s - s t a r t RET"
  (lambda (cx) (vc-askpass-start-next cx)))

(define-command "vc-askpass-answered" "vc"
  "Hand the secret that was typed to Git or ssh, and ask the next question if there is one."
  "M-x v c - a s k p a s s - a n s w e r e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and (string? answer) (pair? data) (vc-askpass-answer (car data) answer))
        (message! cx "Sent to Git or ssh")
        (message! cx "Nothing was waiting for that"))
    (set! answer #f)
    (vc-askpass-start-next cx)))

(define (vc-askpass-start-next cx)
  (define asked (vc-askpass-next))
  (when (pair? asked)
    (prompt-secret! cx (string-append (cadr asked) " ") "vc-askpass-answered")
    (%prompt-keep! cx (list (car asked)))))

;;; The process buffer

(define (vc-process-root cx)
  (define view (vc-process-view (buffer-name cx)))
  (and view (hash-ref view "root")))

(define (vc-process-run cx)
  (define root (vc-process-root cx))
  (define row (vc-process-row cx))
  (and root row (member (car row) (list "entry" "body" "file")) (vc-run-get root (cadr row))))

(define-command "vc-process" "vc"
  "Show the Git runs of this repository: each with its command, how it went, how long it took and a line saying what came of it. TAB folds one."
  "C-x g $"
  (lambda (cx)
    (define root (or (vc-root-of cx) (vc-process-root cx)))
    (if root (vc-process-show! cx root) (message! cx "Not in a repository"))))
(bind-key-in "vc-status-mode" "$" "vc-process")

(define (vc-process-fold-run! cx)
  (define run (vc-process-run cx))
  (cond
    [run
     (vc-run-set! (hash-ref run "root") (hash-ref run "id") "fold" (if (vc-run-open? run) "closed" "open"))
     (vc-process-draw! cx (hash-ref run "root") (list "entry" (hash-ref run "id")))]
    [else (message! cx "Not on a run")]))

(define-command "vc-process-fold" "vc" "Show or hide the output of the run at point." "TAB"
  (lambda (cx) (vc-process-fold-run! cx)))

(define-command "vc-process-clear" "vc" "Forget the runs that have ended." "k"
  (lambda (cx)
    (define root (vc-process-root cx))
    (when root
      (set! vc-runs (hash-insert vc-runs root (filter vc-run-live? (vc-runs-of root))))
      (vc-process-draw! cx root #f)
      (message! cx "Cleared the runs that ended"))))

(define-command "vc-process-status" "vc" "Go to the status buffer of this repository." "g"
  (lambda (cx)
    (define root (vc-process-root cx))
    (when root (vc-open! cx root (if (hash-try-get vc-jj-roots root) "jj" "git")))))

(define-command "vc-process-visit" "vc" "Open the merge editor for the file in conflict at point; on a run, fold it." "RET"
  (lambda (cx)
    (define row (vc-process-row cx))
    (define root (vc-process-root cx))
    (cond
      [(and row root (equal? (car row) "file")) (vc-mg-open! cx root (caddr row))]
      [else (vc-process-fold-run! cx)])))

(define-command "vc-process-next" "vc" "Move to the next run." "n"
  (lambda (cx) (vc-process-move! cx 1)))
(define-command "vc-process-previous" "vc" "Move to the previous run." "p"
  (lambda (cx) (vc-process-move! cx -1)))

(define (vc-process-move! cx step)
  (define view (vc-process-view (buffer-name cx)))
  (when view
    (define rows (hash-ref view "rows"))
    (define here (vc-current-line cx))
    (define count (length rows))
    (let loop ([at (+ here step)])
      (cond
        [(or (< at 0) (>= at count)) #f]
        [(equal? (car (list-ref rows at)) "entry")
         (let ([place (line-start cx at)]) (select! cx (list (list place place)) 0))]
        [else (loop (+ at step))]))))

(define-command "vc-process-stop" "vc"
  "End the run at point, if it is still going, after asking; on a run that stopped on a conflict, continue it."
  "M-x v c - p r o c e s s - s t o p RET"
  (lambda (cx)
    (define run (vc-process-run cx))
    (cond
      [(not run) (message! cx "Not on a run")]
      [(vc-run-live? run)
       (vc-g8-ask! cx (string-append "Stop " (hash-ref run "shown") "? A push may have reached the remote already. ")
                   (list "stop" (hash-ref run "root") (hash-ref run "id")))]
      [(equal? (hash-ref run "state") "stopped") (vc-g8-operation! cx "continue")]
      [else (message! cx "That run is over")])))

(define (vc-g8-stop! cx root id)
  (define run (vc-run-get root id))
  (if (and run (vc-run-live? run))
      (kill-process! cx (hash-ref run "buffer"))
      (message! cx "That run is over")))

(define-command "vc-process-skip" "vc" "Skip the commit a rebase stopped at." "S"
  (lambda (cx) (vc-g8-process-root-run! cx (lambda (root) (vc-g8-operation! cx "skip")))))
(define-command "vc-process-abort" "vc" "Abort the rebase or merge that stopped." "A"
  (lambda (cx) (vc-g8-process-root-run! cx (lambda (root) (vc-g8-operation! cx "abort")))))

(define (vc-g8-process-root-run! cx action)
  (define root (vc-process-root cx))
  (if root (action root) (message! cx "Not a process buffer")))

;; The keys of the fixes that a rejected push is shown with.
(define (vc-g8-rejected cx)
  (define run (vc-process-run cx))
  (and run (equal? (hash-ref run "hint") "rejected") run))

(define-command "vc-process-pull-then-push" "vc" "After a rejected push: pull with rebase from the same place, then push again." "r"
  (lambda (cx)
    (define run (vc-g8-rejected cx))
    (if run
        (vc-run! cx (hash-ref run "root") "pull" (list "--rebase") (hash-ref run "remote") (hash-ref run "branch") "push")
        (message! cx "Not on a rejected push"))))
(define-command "vc-process-show-theirs" "vc" "After a rejected push: fetch, then show the commits that are there and not here." "l"
  (lambda (cx)
    (define run (vc-g8-rejected cx))
    (if run
        (vc-run! cx (hash-ref run "root") "fetch" (list) (hash-ref run "remote") "" "log-theirs")
        (message! cx "Not on a rejected push"))))
(define-command "vc-process-force" "vc" "After a rejected push: force with lease, after asking." "f"
  (lambda (cx)
    (define run (vc-g8-rejected cx))
    (if run
        (vc-g8-force! cx (hash-ref run "root") (hash-ref run "remote") (hash-ref run "branch") (list))
        (message! cx "Not on a rejected push"))))

(for-each
 (lambda (binding) (bind-key-in "vc-process-mode" (car binding) (cadr binding)))
 (list (list "TAB" "vc-process-fold")
       (list "RET" "vc-process-visit")
       (list "n" "vc-process-next")
       (list "p" "vc-process-previous")
       (list "k" "vc-process-clear")
       (list "g" "vc-process-status")
       (list "C-c C-c" "vc-process-stop")
       (list "S" "vc-process-skip")
       (list "A" "vc-process-abort")
       (list "r" "vc-process-pull-then-push")
       (list "l" "vc-process-show-theirs")
       (list "f" "vc-process-force")
       (list "?" "describe-mode")
       (list "q" "quit-window")))
(set-setting-for! (list 'mode 'vc-process-mode) 'line-numbers 'off)
;; A window already showing the runs is the one that shows them, so `$` does not make a second.
(display-rule! "vc-process" (list "pattern" "^\\*vc-process: ") (list "reuse-window" "this-window") #f #t)
(font-lock! "vc-process-ok" (list "mode" "vc-process-mode") "^[▾▸] (✓)" 'success 1)
(font-lock! "vc-process-run" (list "mode" "vc-process-mode") "^[▾▸] (●)" 'info 1)
(font-lock! "vc-process-bad" (list "mode" "vc-process-mode") "^[▾▸] (✗)" 'error 1)
(font-lock! "vc-process-time" (list "mode" "vc-process-mode") "^[▾▸] . .*?(  · .*)$" 'muted 1)
(font-lock! "vc-process-title" (list "mode" "vc-process-mode") "^Git in .*$" 'muted)
(font-lock! "vc-process-keys" (list "mode" "vc-process-mode") "^  +(r|l|f|RET|S|A|C-c C-c|c w|c a|r c|r s|r a)  " 'accent 1)
(font-lock! "vc-process-warn" (list "mode" "vc-process-mode") "^(Push rejected:.*)$" 'warning 1)

;;; Interactive rebase (G8b)

;; The commits of a rebase are the lines of a buffer, `pick <hash> <subject>`, that Rust
;; makes and checks before Git is started (vctodo.rs): what is typed there is read as a
;; verb and a commit of the range, and nothing else gets to Git. Git is given the checked
;; text as its todo. It is a buffer of keys (read-only) until t lets you type in it.
(define-major-mode "vc-rebase-todo-mode" "Rebase todo"
  "Choose what the rebase does with each commit: p pick, r reword, e edit, s squash, f fixup, F fixup -C (keep the message of this commit), c fixup -c (the same, and edit it), d drop. M-p and M-n move a commit, RET shows it, u undoes a change and t lets you type. C-c C-c starts the rebase and C-c C-k leaves it. With --rebase-merges and --update-refs the todo also has label, reset, merge and update-ref lines, which keep the shape of the merges and move branches: leave them where they are, or move them with care."
  (list))
(define-major-mode "vc-rebase-text-mode" "Rebase todo text"
  "Type in the rebase todo as in any text. C-c C-t goes back to the keys, C-c C-c starts the rebase and C-c C-k leaves it."
  (list))

(define vc-rebase-name "git-rebase-todo")
;; The rebase being written: its root, what it is onto, the status buffer and the arguments.
(define vc-rebase-state (hash))
(define (vc-rebase-get key) (hash-try-get vc-rebase-state key))
(define (vc-rebase-set! key value) (set! vc-rebase-state (hash-insert vc-rebase-state key value)))

(define vc-rebase-verbs
  (list (list "pick" "p") (list "reword" "r") (list "edit" "e") (list "squash" "s") (list "fixup" "f") (list "drop" "d")))

(define (vc-rebase-words line)
  (filter (lambda (word) (not (equal? word ""))) (split-many (trim line) " ")))

;; The verb a todo line starts with, in full, or #f for a line that is no commit's.
(define (vc-rebase-verb line)
  (define words (vc-rebase-words line))
  (define found
    (and (pair? words) (pair? (cdr words)) (not (starts-with? (car words) "#"))
         (filter (lambda (verb) (or (equal? (car words) (car verb)) (equal? (car words) (cadr verb))))
                 vc-rebase-verbs)))
  (and found (pair? found) (car (car found))))

(define (vc-rebase-line-text cx line) (buffer-substring cx (line-start cx line) (line-end cx line)))

;; The commit a todo line names: the word after the verb, or after its -C or -c of a fixup.
(define (vc-rebase-hash text)
  (define words (vc-rebase-words text))
  (if (and (pair? (cdr words)) (member (car words) (list "fixup" "f")) (member (cadr words) (list "-C" "-c"))
           (pair? (cddr words)))
      (caddr words)
      (cadr words)))

(define (vc-rebase-lead text)
  (let loop ([at 0])
    (if (and (< at (string-length text)) (equal? (substring text at (+ at 1)) " ")) (loop (+ at 1)) at)))

;; Puts the verb `word` (a verb, or `fixup -C` or `fixup -c`) on the line at point, keeping the
;; rest of it: the -C or -c a fixup had goes with its verb.
(define (vc-rebase-choose! cx word)
  (define line (vc-current-line cx))
  (define text (vc-rebase-line-text cx line))
  (define words (vc-rebase-words text))
  (cond
    [(not (vc-rebase-verb text)) (message! cx "Not on a commit line")]
    [else
     (define from (+ (line-start cx line) (vc-rebase-lead text)))
     (define after (substring text (+ (vc-rebase-lead text) (string-length (car words))) (string-length text)))
     (define flagged (and (member (car words) (list "fixup" "f")) (member (cadr words) (list "-C" "-c"))))
     (define gap (vc-rebase-lead after))
     (inhibit-read-only! cx)
     (replace! cx from
               (+ from (string-length (car words)) (if flagged (+ gap (string-length (cadr words))) 0))
               word)]))

;; The mode line: the commits, and how many are dropped.
;; Counted from the lines of the buffer itself, so that it is right whenever the line is
;; worked out (beside typing, not at the command that read the todo), and as typed.
(define (vc-rebase-counts text)
  (let loop ([lines (split-many text "\n")] [all 0] [dropped 0])
    (cond
      [(null? lines) (list all dropped)]
      [else
       (define words (vc-rebase-words (car lines)))
       (define verb (if (and (pair? words) (not (starts-with? (car lines) "#"))) (car words) ""))
       (cond
         [(member verb (list "drop" "d")) (loop (cdr lines) (+ all 1) (+ dropped 1))]
         [(and (pair? words) (> (length words) 1) (member verb (list "pick" "p" "reword" "r" "edit" "e" "squash" "s" "fixup" "f" "merge" "m")))
          (loop (cdr lines) (+ all 1) dropped)]
         [else (loop (cdr lines) all dropped)])])))

(define (vc-rebase-chips cx)
  (and (equal? (buffer-name cx) vc-rebase-name) (vc-rebase-get "root")
       (vc-rebase-counts (buffer-substring cx 0 (buffer-size cx)))))
(define (vc-rebase-segment cx)
  (define counts (vc-rebase-chips cx))
  (and counts
       (vc-chips (list (string-append (number->string (car counts)) (if (= (car counts) 1) " commit" " commits"))
                       (and (> (cadr counts) 0) (string-append (number->string (cadr counts)) " dropped"))))))

(define (vc-rebase-key! cx word)
  (if (equal? (buffer-name cx) vc-rebase-name)
      (vc-rebase-choose! cx word)
      (message! cx "Not in a rebase todo")))

(define-command "vc-rebase-pick" "vc" "Keep the commit on this line as it is." "M-x v c - r e b a s e - p i c k RET"
  (lambda (cx) (vc-rebase-key! cx "pick")))
(define-command "vc-rebase-reword" "vc" "Stop at the commit on this line and open its message to change: C-c C-c amends it and goes on, C-c C-k goes on as it is." "M-x v c - r e b a s e - r e w o r d RET"
  (lambda (cx) (vc-rebase-key! cx "reword")))
(define-command "vc-rebase-edit" "vc" "Stop at the commit on this line, so that it is changed." "M-x v c - r e b a s e - e d i t RET"
  (lambda (cx) (vc-rebase-key! cx "edit")))
(define-command "vc-rebase-squash" "vc" "Fold the commit on this line into the one above it, joining their messages." "M-x v c - r e b a s e - s q u a s h RET"
  (lambda (cx) (vc-rebase-key! cx "squash")))
(define-command "vc-rebase-fixup" "vc" "Fold the commit on this line into the one above it, keeping the upper message." "M-x v c - r e b a s e - f i x u p RET"
  (lambda (cx) (vc-rebase-key! cx "fixup")))
(define-command "vc-rebase-drop" "vc" "Leave the commit on this line out of the rebase." "M-x v c - r e b a s e - d r o p RET"
  (lambda (cx) (vc-rebase-key! cx "drop")))
(define-command "vc-rebase-fixup-message" "vc" "Fold the commit on this line into the one above it, keeping the message of this commit (fixup -C)." "M-x v c - r e b a s e - f i x u p - m e s s a g e RET"
  (lambda (cx) (vc-rebase-key! cx "fixup -C")))
(define-command "vc-rebase-fixup-edit" "vc" "Fold the commit on this line into the one above it, with this commit's message opened to change (fixup -c)." "M-x v c - r e b a s e - f i x u p - e d i t RET"
  (lambda (cx) (vc-rebase-key! cx "fixup -c")))

;; Swaps the commit line at point with the one above or below, and goes with it.
(define (vc-rebase-move! cx step)
  (define line (vc-current-line cx))
  (define other (+ line step))
  (cond
    [(not (equal? (buffer-name cx) vc-rebase-name)) (message! cx "Not in a rebase todo")]
    [(or (< other 0) (>= other (line-count cx))
         (not (vc-rebase-verb (vc-rebase-line-text cx line)))
         (not (vc-rebase-verb (vc-rebase-line-text cx other))))
     (message! cx "A commit moves among the commits")]
    [else
     (define upper (min line other))
     (define lower (max line other))
     (define a (line-start cx upper))
     (define b (line-end cx upper))
     (define c (line-start cx lower))
     (define d (line-end cx lower))
     (inhibit-read-only! cx)
     (replace! cx a d (string-append (buffer-substring cx c d) "\n" (buffer-substring cx a b)))
     (define at (if (< step 0) a (+ a (- d c) 1)))
     (select! cx (list (list at at)) 0)]))

(define-command "vc-rebase-up" "vc" "Move the commit on this line above the one before it." "M-x v c - r e b a s e - u p RET"
  (lambda (cx) (vc-rebase-move! cx -1)))
(define-command "vc-rebase-down" "vc" "Move the commit on this line below the one after it." "M-x v c - r e b a s e - d o w n RET"
  (lambda (cx) (vc-rebase-move! cx 1)))

(define-command "vc-rebase-show" "vc" "Show the commit on this line, beside the todo." "RET"
  (lambda (cx)
    (define text (vc-rebase-line-text cx (vc-current-line cx)))
    (define root (vc-rebase-get "root"))
    (if (and root (vc-rebase-verb text))
        (vc-diff-start! cx root "commit" (vc-rebase-hash text) (list) (vc-rebase-hash text))
        (message! cx "Not on a commit line"))))

(define-command "vc-rebase-undo" "vc" "Undo the last change made to the todo." "u"
  (lambda (cx)
    (inhibit-read-only! cx)
    (undo! cx)))

(define-command "vc-rebase-type" "vc" "Let the todo be typed in as text, which is checked when the rebase starts." "t"
  (lambda (cx)
    (cond
      [(not (equal? (buffer-name cx) vc-rebase-name)) (message! cx "Not in a rebase todo")]
      [else
       (set-buffer-read-only! cx #f)
       (set-major-mode! cx 'vc-rebase-text-mode)
       (message! cx "Typing in the todo: C-c C-t gives the keys back")])))

(define-command "vc-rebase-keys" "vc" "Go back to the keys of the rebase todo, from typing in it." "M-x v c - r e b a s e - k e y s RET"
  (lambda (cx)
    (cond
      [(not (equal? (buffer-name cx) vc-rebase-name)) (message! cx "Not in a rebase todo")]
      [else
       (set-buffer-read-only! cx #t)
       (set-major-mode! cx 'vc-rebase-todo-mode)])))

;; Starts the todo of a rebase onto `base`, on a task as it asks Git.
(define (vc-rebase-start! cx root base options)
  (vc-rebase-set! "options" options)
  (message! cx "Reading the commits...")
  ;; The todo is shown now, by the key, as a task that ends never takes the window.
  (%declare-mode-files! vc-rebase-name "vc-rebase-todo-mode")
  (refresh-buffer-text-faced-at! cx vc-rebase-name "# Reading the commits...\n" 0 (list))
  (display-buffer cx vc-rebase-name)
  (start-task! cx "vc rebase todo" "vc-rebase-opened"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "failed" root base (vc-g7-plain failure)))
                  (append (list "ok" root base) (vc-git-rebase-todo-for root base options))))))

(define-command "vc-rebase-opened" "vc"
  "Show the todo of a rebase that a task has read."
  "M-x v c - r e b a s e - o p e n e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "failed")
       (let ([existing (buffer-id cx vc-rebase-name)])
         (when existing (discard-buffer! cx existing (buffer-version cx existing))))
       (message! cx (cadddr data))]
      [else
       (vc-rebase-set! "root" (cadr data))
       (vc-rebase-set! "base" (caddr data))
       (vc-rebase-set! "count" (list-ref data 6))
       (refresh-buffer-text-faced-at! cx vc-rebase-name (list-ref data 7) 1 (list))
       (message! cx (string-append "Rebase of " (list-ref data 6) " commits: choose with p r e s f d, C-c C-c starts it"))])))

;; The base is asked for: the commit at point in a log, or a branch or commit.
(define (vc-rebase-ask! cx arguments)
  (define root (vc-g7-root cx))
  (when root
    (define at (vc-commit-at cx))
    (if (and at (equal? (car at) root))
        (vc-rebase-start! cx root (cadr at) arguments)
        (begin
          (prompt-with-data! cx "Rebase interactively onto (a branch or a commit): " "vc-rebase-based"
                             (vc-g8-branch-source root) (list root (vc-g8-words arguments)))
          (accept-any-input! cx)))))

(define-command "vc-rebase-based" "vc" "Start an interactive rebase onto the branch or commit that was chosen."
  "M-x v c - r e b a s e - b a s e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (not (equal? answer "")) (pair? data))
        (vc-rebase-start! cx (car data) answer (vc-g8-options (cadr data)))
        (message! cx "No commit chosen"))))

(define-command "vc-rebase-go" "vc"
  "Check the todo and start the rebase with it; a line that is wrong is told, and nothing is run."
  "M-x v c - r e b a s e - g o RET"
  (lambda (cx)
    (define root (vc-rebase-get "root"))
    (define base (vc-rebase-get "base"))
    (cond
      [(not (equal? (buffer-name cx) vc-rebase-name)) (message! cx "Not in a rebase todo")]
      [(not root) (message! cx "No rebase is waiting: r i in the status buffer starts one")]
      [else
       (define text (buffer-substring cx 0 (buffer-size cx)))
       (message! cx "Checking the todo...")
       (start-task! cx "vc rebase save" "vc-rebase-saved"
                    (lambda ()
                      (with-handler
                       (lambda (failure) (list "failed" root base (vc-g7-plain failure)))
                       (begin (vc-git-rebase-save root base text) (list "ok" root base)))))])))

(define-command "vc-rebase-saved" "vc"
  "Start the rebase once its todo is checked, or say which line is wrong."
  "M-x v c - r e b a s e - s a v e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "failed") (message! cx (cadddr data))]
      [else
       (define id (buffer-id cx vc-rebase-name))
       (when id (discard-buffer! cx id (buffer-version cx id)))
       (vc-run! cx (cadr data) "rebase-i" (or (vc-rebase-get "options") (list)) "" (caddr data) "")
       (vc-process-show! cx (cadr data))])))

(define-command "vc-rebase-leave" "vc" "Leave the rebase todo, with nothing run."
  "C-c C-k"
  (lambda (cx)
    (define root (vc-rebase-get "root"))
    (define id (buffer-id cx vc-rebase-name))
    (cond
      [(not (equal? (buffer-name cx) vc-rebase-name)) (message! cx "Not in a rebase todo")]
      [else
       (when id (discard-buffer! cx id (buffer-version cx id)))
       (when root
         (vc-rebase-set! "root" #f)
         (start-task! cx "vc rebase forget" "vc-rebase-left" (lambda () (vc-git-rebase-forget root))))
       (message! cx "Rebase left; nothing was run")])))

(define-command "vc-rebase-left" "vc" "Nothing more to do once a todo is forgotten." "M-x v c - r e b a s e - l e f t RET"
  (lambda (cx) #f))

(for-each
 (lambda (binding) (bind-key-in "vc-rebase-todo-mode" (car binding) (cadr binding)))
 (list (list "p" "vc-rebase-pick") (list "r" "vc-rebase-reword") (list "e" "vc-rebase-edit")
       (list "s" "vc-rebase-squash") (list "f" "vc-rebase-fixup") (list "d" "vc-rebase-drop")
       (list "F" "vc-rebase-fixup-message") (list "c" "vc-rebase-fixup-edit")
       (list "t" "vc-rebase-type") (list "?" "describe-mode")))
(for-each
 (lambda (mode)
   (for-each
    (lambda (binding) (bind-key-in mode (car binding) (cadr binding)))
    (list (list "M-p" "vc-rebase-up") (list "M-n" "vc-rebase-down") (list "C-c C-c" "vc-rebase-go")
          (list "C-c C-k" "vc-rebase-leave"))))
 (list "vc-rebase-todo-mode" "vc-rebase-text-mode"))
(bind-key-in "vc-rebase-todo-mode" "RET" "vc-rebase-show")
(bind-key-in "vc-rebase-todo-mode" "u" "vc-rebase-undo")
(bind-key-in "vc-rebase-text-mode" "C-c C-t" "vc-rebase-keys")
(set-setting-for! (list 'mode 'vc-rebase-todo-mode) 'line-numbers 'off)
(set-setting-for! (list 'mode 'vc-rebase-text-mode) 'line-numbers 'off)

(define (vc-rebase-colour name pattern face . group)
  (apply font-lock! name (list "buffer" vc-rebase-name) pattern face group))
(vc-rebase-colour "vc-rebase-comment" "^#.*$" 'muted)
;; The canvas: a pick stays plain, a stop (reword, edit) is warm, a fold is blue, a drop is red,
;; and the commit's id has the face of ids; only the verb has its face, not the line.
(vc-rebase-colour "vc-rebase-keep" "^(reword|r|edit|e) " 'warning 1)
(vc-rebase-colour "vc-rebase-fold" "^(squash|s|fixup|f) " 'function 1)
(vc-rebase-colour "vc-rebase-drop" "^(drop|d) " 'error 1)
(vc-rebase-colour "vc-rebase-id" "^[a-z]+ ([0-9a-f]{7,40}) " 'number 1)
(vc-rebase-colour "vc-rebase-id-flagged" "^(?:fixup|f) -[Cc] ([0-9a-f]{7,40}) " 'number 1)
(vc-rebase-colour "vc-rebase-shape" "^(label|l|reset|t|merge|m|update-ref|u) " 'keyword 1)
;; The todo takes the window, as the merge editor's files do, and the keyboard with it.
(display-rule! "vc-rebase-todo" (list "pattern" "^git-rebase-todo$") (list "this-window") #f #t)

(define-status-segment! "vc-rebase" 'right 3 vc-rebase-segment)

;;; File history

;; `*vc-file: <path>*` steps through the versions of a file, newest from: a line of the version's
;; facts, the versions as a timeline, and what the version changed in the file (d: the whole file).
;; Rust reads the versions and draws the lines (vcs.rs); the buffer says what is read and when.
(define-major-mode "vc-file-history-mode" "File history"
  "Step through the versions of a file, newest from: n shows a newer one and p an older, d switches between what the version changed and the whole file, RET shows the commit, r puts the file back to this version and q leaves."
  (list))

;; By buffer name: the root, the path, the versions (six strings each), the one shown, whether it
;; is shown whole, and the lines read of versions (by hash and kind).
(define vc-fh-views (hash))
(define (vc-fh-view name) (hash-try-get vc-fh-views name))
(define (vc-fh-put! name key value)
  (set! vc-fh-views (hash-insert vc-fh-views name (hash-insert (hash-ref vc-fh-views name) key value))))
(define (vc-fh-name path) (string-append "*vc-file: " path "*"))

;; A timeline column is this wide, with its mark or its hash in the middle.
(define vc-fh-cell 11)
(define (vc-fh-spaces n) (if (<= n 0) "" (string-append " " (vc-fh-spaces (- n 1)))))
(define (vc-fh-centre text)
  (vc-pad (string-append (vc-fh-spaces (quotient (- vc-fh-cell (string-length text)) 2)) text) vc-fh-cell))

(define (vc-fh-lines-key version whole) (string-append (list-ref version 0) (if whole "w" "d")))

;; The text of the buffer and its faces, as refresh-buffer-text-faced-at! takes them.
(define (vc-fh-layout cx view)
  (define versions (hash-ref view "versions"))
  (define at (hash-ref view "at"))
  (define whole (hash-ref view "whole"))
  (define lines (list))
  (define specs (list))
  (define (add! line . spec)
    (unless (null? spec)
      (set! specs (cons (car spec) (cons (number->string (length lines)) specs))))
    (set! lines (cons line lines)))
  (define (size text) (number->string (text-size cx text)))
  (define (muted line) (string-append "0 " (size line) " muted"))
  (cond
    [(null? versions) (add! "Reading the versions...")]
    [else
     (define version (list-ref versions at))
     (define count (length versions))
     (define path (hash-ref view "path"))
     (define head
       (string-append path "  at " (list-ref version 1) " · version " (number->string (+ at 1)) " of "
                      (number->string count) " · " (list-ref version 2) " · " (list-ref version 3) " · "
                      (list-ref version 4)))
     (add! head (string-append "0 " (size path) " ui-heading " (size path) " " (size head) " muted"))
     (define from (max 0 (min (- at 3) (- count 7))))
     (define shown (let loop ([k from] [out (list)])
                     (if (or (>= k count) (>= k (+ from 7))) (reverse out) (loop (+ k 1) (cons k out)))))
     (define dots
       (string-append (apply string-append (map (lambda (k) (vc-fh-centre (if (= k at) "●" "○"))) shown))
                      "  newer ← → older"))
     ;; A mark is three bytes in a cell of thirteen, five of them blank before it.
     (define mark-at (+ (* (- at from) 13) 5))
     (add! dots (string-append (muted dots) " " (number->string mark-at) " " (number->string (+ mark-at 3)) " success"))
     (define hashes
       (apply string-append (map (lambda (k) (vc-fh-centre (list-ref (list-ref versions k) 1))) shown)))
     (add! hashes (string-append (muted hashes) " " (number->string (* (- at from) vc-fh-cell)) " "
                                 (number->string (* (+ (- at from) 1) vc-fh-cell)) " text"))
     (add! "")
     (define note
       (cond
         [whole (string-append "The whole file as it was at " (list-ref version 1) " · d shows what the version changed")]
         [(< (+ at 1) count)
          (string-append "Changes from the version before (" (list-ref (list-ref versions (+ at 1)) 1)
                         ") shown · d shows the whole file")]
         [else "The from version of the file, so all of it is new · d shows the whole file"]))
     (add! note (muted note))
     (define rows (hash-try-get (hash-ref view "lines") (vc-fh-lines-key version whole)))
     (cond
       [(not rows) (add! "Reading the lines...")]
       [else
        (for-each
         (lambda (row)
           (define text (car row))
           (cond
             [(and (equal? (cadr row) "") (equal? (caddr row) "") (equal? (cadddr row) ""))
              (add! text (string-append "0 " (size text) " diff-heading"))]
             [else (add! text (string-append (cadr row) (if (equal? (cadr row) "") "" " ") "0 4 muted"))]))
         rows)])])
  (list (string-join (reverse lines) "\n") (reverse specs)))

(define (vc-fh-draw! cx name)
  (define view (vc-fh-view name))
  (define laid (vc-fh-layout cx view))
  (%declare-mode-files! name "vc-file-history-mode")
  (refresh-buffer-text-faced-at! cx name (car laid) 0 (cadr laid))
  (define versions (hash-ref view "versions"))
  (when (pair? versions)
    (define version (list-ref versions (hash-ref view "at")))
    (define whole (hash-ref view "whole"))
    (unless (hash-try-get (hash-ref view "lines") (vc-fh-lines-key version whole))
      (start-task! cx "vc file history lines" "vc-file-history-lines"
                   (lambda ()
                     (with-handler
                      (lambda (failure) (list name (vc-fh-lines-key version whole) "failed" (vc-g7-plain failure)))
                      (cons name
                            (cons (vc-fh-lines-key version whole)
                                  (cons "ok"
                                        (apply append
                                               (vc-git-file-version-lines (hash-ref view "root") (list-ref version 0)
                                                                          (list-ref version 5) whole)))))))))))

(define (vc-fh-open! cx root path)
  (define name (vc-fh-name path))
  (set! vc-fh-views
        (hash-insert vc-fh-views name
                     (hash "root" root "path" path "versions" (list) "at" 0 "whole" #f "lines" (hash))))
  (%declare-mode-files! name "vc-file-history-mode")
  (set-buffer-text! cx name "Reading the versions...\n")
  (display-buffer cx name)
  (start-task! cx "vc file history" "vc-file-history-listed"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name "failed" (vc-g7-plain failure)))
                  (cons name (cons "ok" (apply append (vc-git-file-versions root path))))))))

(define-command "vc-file-history-listed" "vc"
  "Show the versions of a file a task has read."
  "M-x v c - f i l e - h i s t o r y - l i s t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (define view (vc-fh-view name))
    (cond
      [(not view) #f]
      [(equal? (cadr data) "failed")
       (set-buffer-text! cx name (string-append "Cannot read the versions: " (caddr data) "\n"))]
      [(null? (cddr data))
       (set-buffer-text! cx name "No commit has changed this file yet\n")]
      [else
       (vc-fh-put! name "versions" (vc-log-chunks (cddr data) 6))
       (vc-fh-draw! cx name)])))

(define-command "vc-file-history-lines" "vc"
  "Show the lines of a version a task has read."
  "M-x v c - f i l e - h i s t o r y - l i n e s RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (define view (vc-fh-view name))
    (when view
      (define rows
        (if (equal? (caddr data) "failed")
            (list (list (string-append "Cannot read it: " (cadddr data)) "" "" ""))
            (vc-log-chunks (cdddr data) 4)))
      (vc-fh-put! name "lines" (hash-insert (hash-ref view "lines") (cadr data) rows))
      (vc-fh-draw! cx name))))

(define (vc-fh-here cx)
  (define name (buffer-name cx))
  (define view (vc-fh-view name))
  (and view (pair? (hash-ref view "versions")) view))

(define (vc-fh-open-here! cx)
  (define name (buffer-name cx))
  (define status (vc-view name))
  (define row (and status (vc-row cx)))
  (define id (buffer-id cx name))
  (define file (and id (buffer-file cx id)))
  (define found (and file (with-handler (lambda (failure) #f) (vc-root (default-directory cx)))))
  (define root (and found (car found)))
  (define prefix (and root (if (ends-with? root "/") root (string-append root "/"))))
  (cond
    [(and row (member (car row) (list "file" "hunk" "hunk-line" "note")))
     (vc-fh-open! cx (hash-ref status "root") (list-ref row 2))]
    [(vc-fh-view name) (message! cx "The history is on: n and p step through it")]
    [(and file root (starts-with? file prefix))
     (vc-fh-open! cx root (substring file (string-length prefix) (string-length file)))]
    [else (message! cx "The history is of a file: this is not one, nor a file in a status buffer")]))

(define-command "vc-file-history" "vc"
  "Step through the versions of the file of this buffer, or of the row of a status buffer: each version's changes to the file, or the whole file, with the commits as a timeline. n and p go to a newer and an older, d shows the changes or the whole file, RET the commit and r puts the file back to the version."
  "C-x v h"
  (lambda (cx) (vc-fh-open-here! cx)))
(bind-key "C-x v h" "vc-file-history")

(define (vc-fh-step! cx step)
  (define view (vc-fh-here cx))
  (cond
    [(not view) (message! cx "Not a file history")]
    [else
     (define target (+ (hash-ref view "at") step))
     (cond
       [(< target 0) (message! cx "This is the newest version")]
       [(>= target (length (hash-ref view "versions"))) (message! cx "This is the oldest version")]
       [else
        (vc-fh-put! (buffer-name cx) "at" target)
        (vc-fh-draw! cx (buffer-name cx))])]))

(define-command "vc-file-history-newer" "vc" "Show the version of the file after this one." "n"
  (lambda (cx) (vc-fh-step! cx -1)))
(define-command "vc-file-history-older" "vc" "Show the version of the file before this one." "p"
  (lambda (cx) (vc-fh-step! cx 1)))

(define-command "vc-file-history-whole" "vc"
  "Switch between what the version changed in the file and the whole file as it was."
  "d"
  (lambda (cx)
    (define view (vc-fh-here cx))
    (cond
      [(not view) (message! cx "Not a file history")]
      [else
       (vc-fh-put! (buffer-name cx) "whole" (not (hash-ref view "whole")))
       (vc-fh-draw! cx (buffer-name cx))])))

(define (vc-fh-version view) (list-ref (hash-ref view "versions") (hash-ref view "at")))

(define-command "vc-file-history-commit" "vc" "Show the commit of this version." "RET"
  (lambda (cx)
    (define view (vc-fh-here cx))
    (if view
        (vc-diff-start! cx (hash-ref view "root") "commit" (list-ref (vc-fh-version view) 0) (list)
                        (list-ref (vc-fh-version view) 1))
        (message! cx "Not a file history"))))

(define-command "vc-file-history-restore" "vc"
  "Put the file back to the version shown, in the working tree, after asking. Nothing is staged or committed, and a buffer that visits the file reads it again."
  "r"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not answer)
       (define view (vc-fh-here cx))
       (if view
           (prompt-with-data!
            cx (string-append "Put " (hash-ref view "path") " back to " (list-ref (vc-fh-version view) 1) "? ")
            "vc-file-history-restore"
            (list (list "no" "keep the file as it is" "" "" "")
                  (list "yes" "replace its text with that version" "" "" ""))
            (list (hash-ref view "root") (list-ref (vc-fh-version view) 0) (list-ref (vc-fh-version view) 5)
                  (list-ref (vc-fh-version view) 1)))
           (message! cx "Not a file history"))]
      [(or (not (equal? answer "yes")) (null? data)) (message! cx "Nothing changed")]
      [else
       (message! cx "Putting the file back...")
       (start-task! cx "vc file restore" "vc-file-history-restored"
                    (lambda ()
                      (with-handler
                       (lambda (failure) (list "failed" (vc-g7-plain failure)))
                       (begin (vc-git-file-restore (list-ref data 0) (list-ref data 1) (list-ref data 2))
                              (list "ok" (list-ref data 2) (list-ref data 3))))))])))

(define-command "vc-file-history-restored" "vc" "Say that a file was put back."
  "M-x v c - f i l e - h i s t o r y - r e s t o r e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "ok")
       (message! cx (string-append (cadr data) " is back to its version at " (caddr data)))]
      [else (message! cx (string-append "Cannot put the file back: " (cadr data)))])))

(for-each
 (lambda (binding) (bind-key-in "vc-file-history-mode" (car binding) (cadr binding)))
 (list (list "n" "vc-file-history-newer")
       (list "p" "vc-file-history-older")
       (list "d" "vc-file-history-whole")
       (list "RET" "vc-file-history-commit")
       (list "r" "vc-file-history-restore")
       (list "?" "describe-mode")
       (list "q" "quit-window")))
(set-setting-for! (list 'mode 'vc-file-history-mode) 'line-numbers 'off)
(define-status-segment! "vc-file-history" 'right 3
  (lambda (cx)
    (define view (vc-fh-here cx))
    (and view (string-append (number->string (+ 1 (hash-ref view "at"))) " / " (number->string (length (hash-ref view "versions")))))))

;;; Stashes (G8b)

;; `*vc-stashes: <repo>*` lists the stashes, with the changes of the one shown below. Rust
;; reads both and checks the name of a stash (vcstash.rs); a stash is only given to Git as
;; stash@{N}. Apply, pop, drop, branch and stashing run as the other Git runs of G8a do.
(define-major-mode "vc-stashes-mode" "Git stashes"
  "Read the stashes of a repository and what one holds. a applies it, p pops it, k drops it, b makes a branch from it, z stashes the changes now, RET shows what a stash holds and q leaves."
  (list))

;; By buffer name: the root, the stashes (six strings each), the one shown, what was read
;; of each (by name), and what each line stands for.
(define vc-stash-views (hash))
(define (vc-stash-view name) (hash-try-get vc-stash-views name))
(define (vc-stash-put! name key value)
  (set! vc-stash-views (hash-insert vc-stash-views name (hash-insert (hash-ref vc-stash-views name) key value))))
(define (vc-stashes-name root) (string-append "*vc-stashes: " (vc-repo-name root) "*"))

;; What the stash at point holds is shown in a pane of its own, beside the list.
(define vc-stash-pane-name "*vc-stash*")
(define-major-mode "vc-stash-pane-mode" "Git stash" "Read what a stash holds." (list))
(set-setting-for! (list 'mode 'vc-stash-pane-mode) 'line-numbers 'off)
(display-rule! "vc-stash-pane" (list "name" vc-stash-pane-name) (list "reuse-window" "split-right") 50 #f)

(define (vc-pad text width)
  (cond [(> (string-length text) width) (string-append (substring text 0 (- width 1)) "…")]
        [(= (string-length text) width) text]
        [else (vc-pad (string-append text " ") width)]))

(define (vc-stash-count-word count word)
  (string-append count " " word (if (equal? count "1") "" "s")))

(define (vc-stash-head pre)
  (string-append (list-ref pre 0)
                 (if (equal? (list-ref pre 1) "") "" (string-append " on " (list-ref pre 1)))
                 " · " (vc-stash-count-word (list-ref pre 2) "file")
                 " · +" (list-ref pre 3) " −" (list-ref pre 4)
                 (if (equal? (list-ref pre 5) "0") "" (string-append " · " (list-ref pre 5) " untracked"))
                 (if (equal? (list-ref pre 6) "1") " · keeps staged and unstaged apart" "")))

;; The text of the buffer and what each of its lines stands for.
(define (vc-stashes-layout view)
  (define rows (hash-ref view "rows"))
  (define at (hash-ref view "at"))
  (define pre (and at (hash-try-get (hash-ref view "previews") at)))
  (define lines (list))
  (define meta (list))
  (define (add! line row) (set! lines (cons line lines)) (set! meta (cons row meta)))
  (add! (string-append (cond [(null? rows) "No stashes"]
                             [(= (length rows) 1) "1 stash"]
                             [else (string-append (number->string (length rows)) " stashes")]))
        (list "title"))
  (add! "" (list "blank"))
  (when (null? rows)
    (add! "  Nothing is stashed: z stashes the changes now" (list "note")))
  ;; The date follows the longest subject, up to 44, so that it is not left far across a narrow pane.
  (define wide (apply max 1 (map (lambda (row) (min 44 (string-length (list-ref row 2)))) rows)))
  (for-each
   (lambda (row)
     (add! (string-append (if (equal? (list-ref row 1) at) "▸ " "  ")
                          (vc-pad (list-ref row 1) 11) "  " (vc-pad (list-ref row 2) wide) "  " (list-ref row 4))
           (list "stash" (list-ref row 1))))
   rows)
  (list (string-join (reverse lines) "\n") (reverse meta)))

;; What a stash holds, for the pane beside the list: its head, then each file with its hunks
;; drawn as status draws them. Returns the text and its faces, as refresh-buffer-text-faced-at!
;; takes them.
(define (vc-stash-pane-layout pre)
  (define lines (list))
  (define specs (list))
  (define (add! line . spec)
    (unless (null? spec)
      (set! specs (cons (car spec) (cons (number->string (length lines)) specs))))
    (set! lines (cons line lines)))
  (define (whole line face) (string-append "0 " (number->string (string-length line)) " " face))
  (cond
    [(not pre) (add! "Reading what it holds...")]
    [else
     (define head (vc-stash-head pre))
     (define name (string-length (list-ref pre 0)))
     (add! head (string-append "0 " (number->string name) " number " (number->string name) " "
                               (number->string (string-length head)) " muted"))
     (add! "")
     (if (equal? (list-ref pre 7) "")
         (add! "  (no changes to tracked files)" (whole "  (no changes to tracked files)" "muted"))
         (let loop ([left (split-many (list-ref pre 7) "\n")] [path ""])
           (unless (null? left)
             (define line (car left))
             (cond
               [(starts-with? line "▾ ")
                (add! line (whole line "vc-heading"))
                (loop (cdr left) (car (split-many (substring line 2 (string-length line)) "  ")))]
               [(starts-with? line "@@")
                (add! line (whole line "diff-heading"))
                (loop (cdr left) path)]
               [else
                ;; The lines of one hunk, up to the next heading, are drawn together.
                (let take ([rest left] [body (list)])
                  (if (or (null? rest) (starts-with? (car rest) "▾ ") (starts-with? (car rest) "@@"))
                      (begin
                        (let draw ([drawn (vc-hunk-draw path (reverse body))])
                          (unless (null? drawn)
                            (add! (car drawn) (cadr drawn))
                            (draw (cddr drawn))))
                        (loop rest path))
                      (take (cdr rest) (cons (car rest) body))))]))))])
  (list (string-join (reverse lines) "\n") (reverse specs)))

(define (vc-stashes-draw! cx name)
  (define view (vc-stash-view name))
  (define laid (vc-stashes-layout view))
  (define at (hash-ref view "at"))
  (vc-stash-put! name "meta" (cadr laid))
  (define found (and at (vc-index-of (cadr laid) (list "stash" at))))
  (%declare-mode-files! name "vc-stashes-mode")
  (refresh-buffer-text-faced-at! cx name (car laid) (or found 2) (list))
  (define pane (vc-stash-pane-layout (and at (hash-try-get (hash-ref view "previews") at))))
  (%declare-mode-files! vc-stash-pane-name "vc-stash-pane-mode")
  (refresh-buffer-text-faced-at! cx vc-stash-pane-name (car pane) 0 (cadr pane)))

(define (vc-stash-at cx)
  (define view (vc-stash-view (buffer-name cx)))
  (define meta (if view (hash-ref view "meta") (list)))
  (define line (vc-current-line cx))
  (and view (< line (length meta))
       (let ([row (list-ref meta line)]) (and (equal? (car row) "stash") (cadr row)))))

(define (vc-stashes-load! cx root)
  (start-task! cx "vc stashes" "vc-stashes-listed"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list root "failed" (vc-g7-plain failure)))
                  (cons root (cons "ok" (apply append (vc-git-stashes root))))))))

(define (vc-stashes-preview! cx root ref)
  (start-task! cx "vc stash preview" "vc-stashes-previewed"
               (lambda ()
                 (with-handler
                  (lambda (failure) (cons root (cons ref (cons "failed" (list ref "" "0" "0" "0" "0" "" (vc-g7-plain failure)))))) 
                  (cons root (cons ref (cons "ok" (vc-git-stash-preview root ref))))))))

(define-command "vc-stashes-listed" "vc"
  "Show the stashes a task has read, and read what the one shown holds."
  "M-x v c - s t a s h e s - l i s t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define root (if (pair? data) (car data) ""))
    (define name (vc-stashes-name root))
    (define view (and (pair? data) (vc-stash-view name)))
    (cond
      [(not view) #f]
      [(equal? (cadr data) "failed")
       (set-buffer-text! cx name (string-append "Cannot read the stashes: " (caddr data) "\n"))]
      [else
       (define rows (vc-log-chunks (cddr data) 6))
       (define refs (map cadr rows))
       (define keep (hash-ref view "at"))
       (define at (cond [(and keep (member keep refs)) keep] [(pair? refs) (car refs)] [else #f]))
       (vc-stash-put! name "rows" rows)
       (vc-stash-put! name "at" at)
       (vc-stash-put! name "previews" (hash))
       (vc-stashes-draw! cx name)
       ;; The pane opens once the list is on screen, beside it.
       (unless (hash-ref view "paned")
         (vc-stash-put! name "paned" #t)
         (display-buffer cx vc-stash-pane-name))
       (when at (vc-stashes-preview! cx root at))])))

(define-command "vc-stashes-previewed" "vc"
  "Show what a stash holds, below the list, once a task has read it."
  "M-x v c - s t a s h e s - p r e v i e w e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define root (if (pair? data) (car data) ""))
    (define name (vc-stashes-name root))
    (define view (and (pair? data) (vc-stash-view name)))
    (when view
      (define ref (cadr data))
      (vc-stash-put! name "previews" (hash-insert (hash-ref view "previews") ref (cdddr data)))
      (when (equal? (hash-ref view "at") ref) (vc-stashes-draw! cx name)))))

(define (vc-stashes-open! cx root)
  (define name (vc-stashes-name root))
  (define before (vc-stash-view name))
  (vc-follow-on!)
  (set! vc-stash-views
        (hash-insert vc-stash-views name
                     (hash "root" root "rows" (list) "at" (and before (hash-ref before "at"))
                           "previews" (hash) "meta" (list) "paned" #f)))
  (%declare-mode-files! name "vc-stashes-mode")
  (set-buffer-text! cx name "Reading the stashes...\n")
  (display-buffer cx name)
  (%declare-mode-files! vc-stash-pane-name "vc-stash-pane-mode")
  (set-buffer-text! cx vc-stash-pane-name "")
  (vc-stashes-load! cx root))

;; The Stashes section of the status buffer opens the list at the stash on that row.
(define (vc-stashes-open-at! cx root ref)
  (set! vc-stash-views
        (hash-insert vc-stash-views (vc-stashes-name root)
                     (hash "root" root "rows" (list) "at" ref "previews" (hash) "meta" (list) "paned" #f)))
  (vc-stashes-open! cx root))

(define-command "vc-stashes" "vc"
  "Show the stashes of the repository with what the one at point holds: its files and their changes. a applies, p pops, k drops and b makes a branch."
  "M-x v c - s t a s h e s RET"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-stashes-open! cx root))))

(define-command "vc-stashes-refresh" "vc" "Read the stashes again." "g"
  (lambda (cx)
    (define root (vc-g7-root cx))
    (when root (vc-stashes-load! cx root))))

;; Shows what the stash at point holds.
(define (vc-stashes-show! cx ref)
  (define name (buffer-name cx))
  (define view (vc-stash-view name))
  (vc-stash-put! name "at" ref)
  (vc-stashes-draw! cx name)
  (unless (hash-try-get (hash-ref view "previews") ref)
    (vc-stashes-preview! cx (hash-ref view "root") ref)))

(define-command "vc-stashes-show" "vc" "Show what the stash on this line holds." "RET"
  (lambda (cx)
    (define ref (vc-stash-at cx))
    (if ref (vc-stashes-show! cx ref) (message! cx "Not on a stash"))))

(define (vc-stashes-move! cx step)
  (define view (vc-stash-view (buffer-name cx)))
  (define refs (if view (map cadr (hash-ref view "rows")) (list)))
  (define current (or (vc-stash-at cx) (and view (hash-ref view "at"))))
  (define index (and current (vc-index-of refs current)))
  (define target (and index (+ index step)))
  (if (and target (>= target 0) (< target (length refs)))
      (vc-stashes-show! cx (list-ref refs target))
      (message! cx "No more stashes")))

(define-command "vc-stashes-follow" "vc"
  "Show what the stash the cursor moved onto holds."
  "M-x v c - s t a s h e s - f o l l o w RET"
  (lambda (cx)
    (define data (command-data cx))
    (define view (and (pair? data) (equal? (car data) (buffer-name cx)) (vc-stash-view (car data))))
    (define ref (and view (vc-stash-at cx)))
    (when (and ref (equal? ref (cadr data)) (not (equal? ref (hash-ref view "at"))))
      (vc-stashes-show! cx ref))))

(define-command "vc-stashes-next" "vc" "Go to the next stash and show what it holds." "M-x v c - s t a s h e s - n e x t RET"
  (lambda (cx) (vc-stashes-move! cx 1)))
(define-command "vc-stashes-previous" "vc" "Go to the previous stash and show what it holds." "M-x v c - s t a s h e s - p r e v i o u s RET"
  (lambda (cx) (vc-stashes-move! cx -1)))

;;; Doing things with a stash

;; The candidates of a prompt for a stash, read beside typing.
(define (vc-stash-source root)
  (lambda (input)
    (with-handler
     (lambda (failure) (list))
     (map (lambda (row) (list (list-ref row 1) (list-ref row 2) "stash"))
          (filter (lambda (row) (or (equal? input "") (string-contains? (list-ref row 1) input) (string-contains? (list-ref row 2) input)))
                  (vc-git-stashes root))))))

(define vc-stash-pending (hash))

(define (vc-stash-title verb)
  (cond [(equal? verb "apply") "Apply stash"] [(equal? verb "pop") "Pop stash"]
        [(equal? verb "drop") "Drop stash"] [else "Branch from stash"]))

;; Does `verb` to the stash `ref`: drop asks first, with no as the answer given.
(define (vc-stash-go! cx root verb ref)
  (cond
    [(equal? verb "drop")
     (vc-g8-ask! cx (string-append "Drop " ref "? It is gone for good: this cannot be undone. ")
                 (list "stash-drop" root ref))]
    [(equal? verb "branch")
     (set! vc-stash-pending (hash "root" root "ref" ref))
     (prompt-text! cx (string-append "Make a branch from " ref ", named: ") "vc-stash-branched" "")]
    [else (vc-run! cx root (string-append "stash-" verb) (list) ref "" "")]))

;; The stash at point, or one asked for.
(define (vc-stash-act! cx verb)
  (define root (vc-g7-root cx))
  (define at (and root (vc-stash-at cx)))
  (cond
    [(not root) #f]
    [at (vc-stash-go! cx root verb at)]
    [else
     (set! vc-stash-pending (hash "root" root "verb" verb))
     (prompt-with-data! cx (string-append (vc-stash-title verb) ": ") "vc-stash-chosen"
                        (vc-stash-source root) (list verb root))]))

(define-command "vc-stash-chosen" "vc" "Go on with the stash that was chosen."
  "M-x v c - s t a s h - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (not (equal? answer "")) (pair? data))
        (vc-stash-go! cx (cadr data) (car data) answer)
        (message! cx "No stash chosen"))))

(define-command "vc-stash-branched" "vc" "Make a branch from the stash, with the name that was typed."
  "M-x v c - s t a s h - b r a n c h e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (if (and answer (not (equal? (trim answer) "")) (hash-try-get vc-stash-pending "ref"))
        (vc-run! cx (hash-ref vc-stash-pending "root") "stash-branch" (list) (hash-ref vc-stash-pending "ref") (trim answer) "")
        (message! cx "No branch made"))))

(define (vc-stash-now! cx options)
  (define root (vc-g7-root cx))
  (when root
    (set! vc-stash-pending (hash "root" root "options" options))
    (prompt-text! cx "Stash message (empty for Git's own): " "vc-stash-pushed" "")))

(define-command "vc-stash-pushed" "vc" "Stash the changes, with the message that was typed."
  "M-x v c - s t a s h - p u s h e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-stash-pending "root"))
    (if (and root answer)
        (vc-run! cx root "stash-push" (hash-ref vc-stash-pending "options") "" (trim answer) "")
        (message! cx "Nothing stashed"))))

(define-command "vc-stash-apply" "vc" "Apply the stash at point, or one that is asked for, keeping it." "a"
  (lambda (cx) (vc-stash-act! cx "apply")))
(define-command "vc-stash-pop" "vc" "Apply the stash at point and drop it; if it conflicts it is kept." "p"
  (lambda (cx) (vc-stash-act! cx "pop")))
(define-command "vc-stash-drop" "vc" "Drop the stash at point, after asking; it cannot be undone." "k"
  (lambda (cx) (vc-stash-act! cx "drop")))
(define-command "vc-stash-branch" "vc" "Make a branch from the stash at point, with the changes in it." "b"
  (lambda (cx) (vc-stash-act! cx "branch")))

(define-menu 'vc-stash-menu "Stash" "Put changes away for later, and bring them back."
  (list
   (list "Arguments"
         (menu-switch "- u" "also stash untracked files" "--include-untracked")
         (menu-switch "- k" "keep what is staged in place" "--keep-index"))
   (list "Stash"
         (menu-action "z" "the changes now..." (lambda (cx arguments) (vc-stash-now! cx arguments)))
         (menu-action "l" "list the stashes"
                      (lambda (cx arguments)
                        (define root (vc-g7-root cx))
                        (when root (vc-stashes-open! cx root)))))
   (list "A stash"
         (menu-action "a" "apply" (lambda (cx arguments) (vc-stash-act! cx "apply")))
         (menu-action "p" "pop" (lambda (cx arguments) (vc-stash-act! cx "pop")))
         (menu-destructive (menu-action "k" "drop..." (lambda (cx arguments) (vc-stash-act! cx "drop"))))
         (menu-action "b" "branch from..." (lambda (cx arguments) (vc-stash-act! cx "branch"))))))

(bind-key-in "vc-status-mode" "z" "vc-stash-menu")
(for-each
 (lambda (binding) (bind-key-in "vc-stashes-mode" (car binding) (cadr binding)))
 (list (list "a" "vc-stash-apply")
       (list "p" "vc-stash-pop")
       (list "k" "vc-stash-drop")
       (list "b" "vc-stash-branch")
       (list "z" "vc-stash-menu")
       (list "RET" "vc-stashes-show")
       (list "M-n" "vc-stashes-next")
       (list "M-p" "vc-stashes-previous")
       (list "C-n" "vc-stashes-next")
       (list "C-p" "vc-stashes-previous")
       (list "<down>" "vc-stashes-next")
       (list "<up>" "vc-stashes-previous")
       (list "g" "vc-stashes-refresh")
       (list "?" "describe-mode")
       (list "q" "quit-window")))
(set-setting-for! (list 'mode 'vc-stashes-mode) 'line-numbers 'off)
(define-reload! "vc-stashes-mode" "vc-stashes-refresh")
(define (vc-stashes-colour name pattern face . group)
  (apply font-lock! name (list "mode" "vc-stashes-mode") pattern face group))
(vc-stashes-colour "vc-stashes-title" "^((No stashes|[0-9]+ stash(es)?)|stash@\\{[0-9]+\\} on .*)$" 'muted)
(vc-stashes-colour "vc-stashes-name" "^(?:[▸ ] )?(stash@\\{[0-9]+\\})(?: on |  )" 'number 1)
(vc-stashes-colour "vc-stashes-age" "^[▸ ] stash@\\{[0-9]+\\} +.{44}  (.+)$" 'subtle 1)
;; The mode line: the repository and how many stashes.
(define-status-segment! "vc-stashes" 'right 3
  (lambda (cx)
    (define view (vc-stash-view (buffer-name cx)))
    (and view (hash-try-get view "rows")
         (let ([n (length (hash-ref view "rows"))]) (string-append (number->string n) (if (= n 1) " stash" " stashes"))))))

(bind-key-in "vc-status-mode" "f" "vc-fetch-menu")
(bind-key-in "vc-status-mode" "F" "vc-pull-menu")
(bind-key-in "vc-status-mode" "P" "vc-push-menu")
(bind-key-in "vc-status-mode" "r" "vc-rebase-menu")
(bind-key-in "vc-status-mode" "m" "vc-merge-menu")

;; What is going on in a repository, for the status buffer.
(define (vc-operation root)
  (with-handler (lambda (failure) (list "" "" "" "" "" "")) (vc-git-operation root)))

(define (vc-operation-lines now)
  (define kind (car now))
  (define branch (list-ref now 3))
  (define detail (list-ref now 4))
  (cond
    [(equal? kind "rebase")
     (list (string-append "Rebasing: " (if (equal? branch "") "this branch" branch)
                          (if (equal? detail "") "" (string-append " onto " detail))
                          (if (equal? (cadr now) "") "" (string-append "  step " (cadr now) "/" (caddr now)))
                          (if (equal? (list-ref now 5) "") "" "  (interactive)")
                          "    r c continue · r s skip · r a abort"))]
    [(equal? kind "merge")
     (list (string-append "Merging:  " (if (equal? detail "") "a branch" detail) "    m c continue · m a abort"))]
    [(equal? kind "cherry-pick") (list (string-append "Cherry-picking: " detail "    r c continue · r a abort"))]
    [(equal? kind "revert") (list (string-append "Reverting: " detail "    r c continue · r a abort"))]
    [(equal? kind "bisect")
     (list (string-append "Bisecting: "
                          (cond [(not (equal? detail "")) (string-append "the first bad commit is " detail)]
                                [(equal? (cadr now) "0") "waiting for a bad and a good commit"]
                                [else (string-append (cadr now) " left, about " (caddr now) " steps")])
                          (if (equal? branch "") "" (string-append " · from " branch))
                          "    B opens it"))]
    [else (list)]))

;;; The merge editor (G9)

;; A text conflict opens as the Result, a buffer to edit by hand that holds the file's
;; lines with each conflict between markers, and above it the Panes: ours, the base and
;; theirs for the conflict in question, side by side with the words that differ marked.
;; Rust reads the three stages, builds the conflicts and applies a choice (vcmerge.rs);
;; nothing is written, and nothing is staged, until C-c C-c is answered.
(define-major-mode "vc-mg-result-mode" "Merge result"
  "Edit the result of a merge by hand, or choose a side for a conflict: M-n and M-p move between conflicts, C-c m chooses (o ours, t theirs, b both, n neither; capitals for the whole file), C-/ undoes a choice, C-c C-c marks the file resolved and C-c C-k leaves it unmerged."
  (list))
(define-major-mode "vc-mg-panes-mode" "Merge panes"
  "Ours, the common ancestor and theirs for one conflict of a merge. Work in the Result below: C-c C-c marks the file resolved and C-c C-k leaves it unmerged."
  (list))

;; By the name of the Result: its root, path, model (see vc-merge-open), the names of the
;; sides, what is going on, the files unmerged, the panes' name, what each conflict was
;; given and the text it started with. And the Result's name by the panes' name.
(define vc-mg-views (hash))
(define vc-mg-panes (hash))
(define (vc-mg-view name) (hash-try-get vc-mg-views name))
(define (vc-mg-put! name key value)
  (set! vc-mg-views (hash-insert vc-mg-views name (hash-insert (hash-ref vc-mg-views name) key value))))
(define (vc-mg-result-name path) (string-append "*vc-merge: " path "*"))
(define (vc-mg-panes-name path) (string-append "*vc-merge-panes: " path "*"))

;; The Result's name, from the buffer of the Result or of the Panes, or #f.
(define (vc-mg-name cx)
  (define name (buffer-name cx))
  (define found (if (vc-mg-view name) name (hash-try-get vc-mg-panes name)))
  (and found (vc-mg-view found) (hash-try-get (vc-mg-view found) "model") found))

(define (vc-mg-text cx name)
  (define id (buffer-id cx name))
  (and id (with-handler (lambda (failure) #f) (buffer-substring-of cx id 0 (buffer-size-of cx id)))))

(display-rule! "vc-merge-panes" (list "pattern" "^\\*vc-merge-panes: ") (list "panel-top") (list 'lines 12) #f)
(display-rule! "vc-merge-result" (list "pattern" "^\\*vc-merge: ") (list "this-window") #f #t)

;; Start reading the conflict of a file, on a task.
(define (vc-mg-open! cx root path)
  (define name (vc-mg-result-name path))
  (define panes (vc-mg-panes-name path))
  (define waiting (string-append "Reading the conflict in " path "..."))
  ;; The windows are made here, where a command may show and move; the task fills them.
  (for-each (lambda (each)
              (define id (buffer-id cx each))
              (when id (discard-buffer! cx id (buffer-version cx id))))
            (list name panes))
  (set! vc-mg-views (hash-insert vc-mg-views name (hash "waiting" #t)))
  (set! vc-mg-panes (hash-insert vc-mg-panes panes name))
  (%declare-mode-files! name "vc-mg-result-mode")
  (%declare-mode-files! panes "vc-mg-panes-mode")
  (refresh-buffer-text-at! cx name waiting 0)
  (refresh-buffer-text-at! cx panes waiting 0)
  (display-buffer cx panes)
  (display-buffer cx name)
  (start-task! cx "vc merge open" "vc-mg-opened"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "failed" path (vc-g7-plain failure) root))
                  ;; A task reports a flat list of strings: the files unmerged, what is going on (6),
                  ;; the names of the sides (3) and the model.
                  (let ([model (vc-merge-open root path)])
                    (append (list "ok" root path (number->string (length (vc-git-conflicts root))))
                            (vc-operation root)
                            (with-handler (lambda (failure) (list "HEAD" "common ancestor" "theirs")) (vc-merge-labels root))
                            model))))))

(define-command "vc-mg-counted" "vc" "Nothing to do: a task ended, and the mode line is asked again."
  "M-x v c - m g - c o u n t e d RET"
  (lambda (cx) #f))

;; A text that Vyne wrote cannot be written in by the user until a command that is not a
;; task's lets them: the key bar's tick or a switch of buffer does.
(define vc-mg-pending (list))
;; A question that a task's command could not ask: (question data), asked here instead.
(define vc-mg-offer #f)
;; The conflicts buffer to show once a file turned out not to be text: (root path). A task's
;; command cannot take the keyboard, so it is shown here.
(define vc-cf-want #f)
;; A reword's message waiting to be opened where a command may take the keyboard: (root message).
(define vc-reword-want #f)
;; The merge editors of Git's merge tool waiting to be shown where a command may take the keyboard.
(define vc-mg-show (list))
(define (vc-mg-ready! cx)
  (define names vc-mg-pending)
  (set! vc-mg-pending (list))
  (when (pair? vc-mg-show)
    (let ([shown vc-mg-show])
      (set! vc-mg-show (list))
      (for-each (lambda (name)
                  (define view (vc-mg-view name))
                  (when (and view (buffer-id cx name))
                    (display-buffer cx (hash-ref view "panes"))
                    (display-buffer cx name)))
                (reverse shown))))
  (when vc-reword-want
    (let ([want vc-reword-want])
      (set! vc-reword-want #f)
      (vc-reword-open! cx (car want) (cadr want))))
  (when vc-cf-want
    (let ([want vc-cf-want])
      (set! vc-cf-want #f)
      (vc-conflicts-open! cx (car want) (cadr want))))
  (vc-mg-follow! cx)
  (vc-blame-follow! cx)
  (vc-de-ready! cx)
  (when vc-mg-offer
    (define offer vc-mg-offer)
    (set! vc-mg-offer #f)
    (vc-g8-ask! cx (car offer) (cadr offer)))
  (for-each
   (lambda (name)
     (define id (and (vc-mg-view name) (buffer-id cx name)))
     (if id
         (set-buffer-state-of! cx id #f "vc-mg-result-mode")
         (when (vc-mg-view name) (set! vc-mg-pending (cons name vc-mg-pending)))))
   names))

(define-command "vc-mg-opened" "vc"
  "Open the merge editor once a task has read the conflict, or say why it is not one of text."
  "M-x v c - m g - o p e n e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "failed")
       ;; The buffers made to wait for it go.
       (for-each (lambda (each)
                   (define id (buffer-id cx each))
                   (when id (discard-buffer! cx id (buffer-version cx id))))
                 (list (vc-mg-result-name (cadr data)) (vc-mg-panes-name (cadr data))))
       ;; A file that is not text has the conflicts buffer, which says what to do with it.
       (if (and (pair? (cdddr data)) (string-contains? (caddr data) (string-append (cadr data) " is not a text conflict")))
           (set! vc-cf-want (list (cadddr data) (cadr data)))
           (message! cx (caddr data)))]
      [else
       ;; "tool" is a file of Git's merge tool: the file that is answered to comes before the model.
       (define jj (equal? (car data) "tool-jj"))
       (define tool (or jj (equal? (car data) "tool")))
       (define root (cadr data))
       (define path (caddr data))
       (define model (drop data (if tool 14 13)))
       (define name (vc-mg-result-name path))
       (define panes (vc-mg-panes-name path))
       (define result (list-ref model 3))
       (when tool
         (set! vc-mg-panes (hash-insert vc-mg-panes panes name))
         (%declare-mode-files! name "vc-mg-result-mode")
         (%declare-mode-files! panes "vc-mg-panes-mode"))
       (set! vc-mg-views
             (hash-insert vc-mg-views name
                          (hash "root" root "path" path "model" model "labels" (take (drop data 10) 3)
                                "files" (string->number (cadddr data)) "op" (take (drop data 4) 6) "panes" panes
                                "chosen" (hash) "start" result "tool" (and tool (list-ref data 13)) "jj" jj)))
       (define left (vc-merge-standing model result))
       (refresh-buffer-text-at! cx name result (if (pair? left) (string->number (cadr (car left))) 0))
       (vc-mg-draw! cx name (if (pair? left) (string->number (car (car left))) 0) result)
       (display-buffer cx (hash-ref (vc-mg-view name) "panes"))
       (when tool (set! vc-mg-show (cons name vc-mg-show)))
       ;; The Result is typed in once the key bar's next tick, or the next switch, lets it.
       (set! vc-mg-pending (cons name vc-mg-pending))])))

(define (vc-mg-op-text op)
  (define kind (car op))
  (cond
    [(equal? kind "rebase")
     (string-append "Rebasing " (if (equal? (list-ref op 3) "") "this branch" (list-ref op 3))
                    (if (equal? (list-ref op 4) "") "" (string-append " onto " (list-ref op 4)))
                    (if (equal? (cadr op) "") "" (string-append " · " (cadr op) "/" (caddr op) " commits")))]
    [(equal? kind "merge")
     ;; The message is Git's own, "Merge branch 'x'": the word is not said twice.
     (define named (list-ref op 4))
     (string-append "Merging " (cond [(equal? named "") "a branch"]
                                     [(starts-with? named "Merge ") (substring named 6 (string-length named))]
                                     [else named]))]
    [(equal? kind "cherry-pick") (string-append "Cherry-picking " (list-ref op 4))]
    [(equal? kind "revert") (string-append "Reverting " (list-ref op 4))]
    [else "Resolving a conflict"]))

;; Draws the panes of conflict `index` (from zero), over the result `text`.
(define (vc-mg-draw! cx name index text)
  (define view (vc-mg-view name))
  (define model (hash-ref view "model"))
  (define labels (hash-ref view "labels"))
  (define total (list-ref model 2))
  (define open (filter (lambda (row) (equal? (car row) (number->string index))) (vc-merge-standing model text)))
  (define how (hash-try-get (hash-ref view "chosen") (number->string index)))
  (define heading
    (string-append " " (vc-mg-op-text (hash-ref view "op")) "   ‹ conflict " (number->string (+ index 1)) " of " total " ›   "
                   (cond [(pair? open) "not chosen yet"]
                         [how (string-append "chose " how)]
                         [else "settled in the result"])))
  (define width (or (window-width cx (current-window cx)) 120))
  (vc-mg-put! name "left" (length (vc-merge-standing model text)))
  ;; The mode line is asked again when a task ends, so one that does nothing says it is time.
  (start-task! cx "vc merge count" "vc-mg-counted" (lambda () "ok"))
  (vc-mg-put! name "shown" index)
  (define said (vc-merge-panes model index width heading
                               (string-append "Ours " (car labels)) (string-append "Base " (cadr labels)) (string-append "Theirs " (caddr labels)) 10))
  (refresh-buffer-text-faced-at! cx (hash-ref view "panes") (car said) 0 (cdr said))
  (vc-mg-decorate! cx name text))

;; In the margin of the Result, beside the lines a choice took, which side they came from,
;; and beside a conflict not chosen yet, a note. Drawn over the text, never part of it.
(define (vc-mg-decorate! cx name text)
  (define view (vc-mg-view name))
  (define model (hash-ref view "model"))
  (define hows
    (map (lambda (n) (or (hash-try-get (hash-ref view "chosen") (number->string n)) ""))
         (range 0 (string->number (list-ref model 2)))))
  (undecorate! cx name "mg")
  (for-each
   (lambda (run)
     (define side (caddr run))
     (let loop ([line (string->number (car run))])
       (when (< line (string->number (cadr run)))
         (decorate-line! cx name "mg" line 'end (string-append "  " side) 'muted)
         (loop (+ line 1)))))
   (vc-merge-taken model text hows))
  (for-each
   (lambda (row)
     (decorate-line! cx name "mg" (string->number (cadr row)) 'end
                     (string-append "  conflict " (number->string (+ 1 (string->number (car row))))
                                    " not chosen yet: markers stay until you choose")
                     'muted))
   (vc-merge-standing model text)))

;; The panes follow the cursor: when it has moved or the text has changed, they are drawn
;; for the conflict it is in. Asked from the key bar's tick and a switch of buffer.
(define (vc-mg-follow! cx)
  (define name (buffer-name cx))
  (define view (vc-mg-view name))
  (when (and view (hash-try-get view "model") (hash-try-get view "shown"))
    (define seen (string-append (number->string (vc-current-line cx)) ":" (number->string (buffer-size cx))))
    (unless (equal? seen (hash-try-get view "seen"))
      (vc-mg-put! name "seen" seen)
      (define text (buffer-substring cx 0 (buffer-size cx)))
      (define row (vc-mg-here (vc-merge-standing (hash-ref view "model") text) (vc-current-line cx)))
      (vc-mg-draw! cx name (if row (string->number (car row)) (hash-ref view "shown")) text))))

;; The conflict of the standing rows the cursor line is in, else the next, else the last.
(define (vc-mg-here standing line)
  (define inside (filter (lambda (row) (and (<= (string->number (cadr row)) line) (<= line (string->number (caddr row))))) standing))
  (define after (filter (lambda (row) (> (string->number (cadr row)) line)) standing))
  (cond [(pair? inside) (car inside)]
        [(pair? after) (car after)]
        [(pair? standing) (car (reverse standing))]
        [else #f]))

(define (vc-mg-position standing row)
  (let loop ([rest standing] [at 0])
    (cond [(null? rest) 0]
          [(equal? (car rest) row) at]
          [else (loop (cdr rest) (+ at 1))])))

(define (vc-mg-count-text count)
  (string-append (number->string count) (if (= count 1) " conflict left" " conflicts left")))

(define (vc-mg-go! cx step)
  (define name (vc-mg-name cx))
  (cond
    [(not (and name (equal? (buffer-name cx) name))) (message! cx "Move in the Result of a merge")]
    [else
     (define view (vc-mg-view name))
     (define text (buffer-substring cx 0 (buffer-size cx)))
     (define standing (vc-merge-standing (hash-ref view "model") text))
     (cond
       [(null? standing) (message! cx "No conflict is left in the result")]
       [else
        (define line (vc-current-line cx))
        (define target
          (if (> step 0)
              (let ([after (filter (lambda (row) (> (string->number (cadr row)) line)) standing)])
                (if (pair? after) (car after) (car standing)))
              (let ([before (filter (lambda (row) (< (string->number (cadr row)) line)) standing)])
                (if (pair? before) (car (reverse before)) (car (reverse standing))))))
        (define at (string->number (cadddr target)))
        (select! cx (list (list at at)) 0)
        (vc-mg-draw! cx name (string->number (car target)) text)])]))

(define-command "vc-mg-next" "vc" "Go to the next conflict left in the result." "M-n"
  (lambda (cx) (vc-mg-go! cx 1)))
(define-command "vc-mg-previous" "vc" "Go to the previous conflict left in the result." "M-p"
  (lambda (cx) (vc-mg-go! cx -1)))

;; Take a side for the conflict at point, or for every conflict left.
(define (vc-mg-choose! cx how all)
  (define name (vc-mg-name cx))
  (cond
    [(not (and name (equal? (buffer-name cx) name))) (message! cx "Choose in the Result of a merge")]
    [else
     (define view (vc-mg-view name))
     (define model (hash-ref view "model"))
     (define text (buffer-substring cx 0 (buffer-size cx)))
     (define standing (vc-merge-standing model text))
     (cond
       [(null? standing) (message! cx "No conflict is left in the result")]
       [else
        (define row (vc-mg-here standing (vc-current-line cx)))
        (define place (vc-mg-position standing row))
        (define said (with-handler (lambda (failure) (message! cx (vc-g7-plain failure)) #f)
                                   (vc-merge-choose text (if all -1 place) how)))
        (when said
          (define from (string->number (car said)))
          (define made (cadddr said))
          (replace! cx from (string->number (cadr said)) (caddr said))
          (for-each (lambda (each)
                      (vc-mg-put! name "chosen"
                                  (hash-insert (hash-ref (vc-mg-view name) "chosen") (car each) how)))
                    (if all standing (list row)))
          (define left (vc-merge-standing model made))
          (define next (and (not all) (pair? left)
                            (if (< place (length left)) (list-ref left place) (car (reverse left)))))
          (define at (if next (string->number (cadddr next)) from))
          (select! cx (list (list at at)) 0)
          (vc-mg-draw! cx name (string->number (car (or next row))) made)
          (message! cx (string-append "Took " how (if all " everywhere" "") ": " (vc-mg-count-text (length left)))))])]))

(define-command "vc-mg-ours" "vc" "Take ours for the conflict at point." "M-x v c - m g - o u r s RET"
  (lambda (cx) (vc-mg-choose! cx "ours" #f)))
(define-command "vc-mg-theirs" "vc" "Take theirs for the conflict at point." "M-x v c - m g - t h e i r s RET"
  (lambda (cx) (vc-mg-choose! cx "theirs" #f)))
(define-command "vc-mg-both" "vc" "Take both for the conflict at point, ours first." "M-x v c - m g - b o t h RET"
  (lambda (cx) (vc-mg-choose! cx "both" #f)))
(define-command "vc-mg-neither" "vc" "Take neither for the conflict at point." "M-x v c - m g - n e i t h e r RET"
  (lambda (cx) (vc-mg-choose! cx "neither" #f)))
(define-command "vc-mg-all-ours" "vc" "Take ours for every conflict left." "M-x v c - m g - a l l - o u r s RET"
  (lambda (cx) (vc-mg-choose! cx "ours" #t)))
(define-command "vc-mg-all-theirs" "vc" "Take theirs for every conflict left." "M-x v c - m g - a l l - t h e i r s RET"
  (lambda (cx) (vc-mg-choose! cx "theirs" #t)))
(define-command "vc-mg-all-both" "vc" "Take both for every conflict left." "M-x v c - m g - a l l - b o t h RET"
  (lambda (cx) (vc-mg-choose! cx "both" #t)))
(define-command "vc-mg-all-neither" "vc" "Take neither for every conflict left." "M-x v c - m g - a l l - n e i t h e r RET"
  (lambda (cx) (vc-mg-choose! cx "neither" #t)))

;; Undo, then draw the panes for what the result is after it.
(define-command "vc-mg-undo" "vc" "Undo the last change to the result, a choice or an edit." "C-/"
  (lambda (cx)
    (undo! cx)
    (feed-keys! cx "C-c C-r")))
(define-command "vc-mg-redraw" "vc" "Draw the panes for the conflict at point." "C-c C-r"
  (lambda (cx)
    (define name (vc-mg-name cx))
    (when (and name (equal? (buffer-name cx) name))
      (define text (buffer-substring cx 0 (buffer-size cx)))
      (define standing (vc-merge-standing (hash-ref (vc-mg-view name) "model") text))
      (define row (vc-mg-here standing (vc-current-line cx)))
      (vc-mg-draw! cx name (if row (string->number (car row)) 0) text))))

(define-menu 'vc-conflict-menu "Conflict" "Choose what a conflict of the merge comes to, or go on with the rebase or merge."
  (list
   (list "This conflict"
         (menu-action "o" "ours" (lambda (cx arguments) (vc-mg-choose! cx "ours" #f)))
         (menu-action "t" "theirs" (lambda (cx arguments) (vc-mg-choose! cx "theirs" #f)))
         (menu-action "b" "both" (lambda (cx arguments) (vc-mg-choose! cx "both" #f)))
         (menu-action "n" "neither" (lambda (cx arguments) (vc-mg-choose! cx "neither" #f))))
   (list "Every conflict left"
         (menu-action "O" "ours" (lambda (cx arguments) (vc-mg-choose! cx "ours" #t)))
         (menu-action "T" "theirs" (lambda (cx arguments) (vc-mg-choose! cx "theirs" #t)))
         (menu-action "B" "both" (lambda (cx arguments) (vc-mg-choose! cx "both" #t)))
         (menu-action "N" "neither" (lambda (cx arguments) (vc-mg-choose! cx "neither" #t))))
   (list "Rebase"
         (menu-action "c" "mark resolved, then continue" (lambda (cx arguments) (vc-mg-finish! cx)))
         (menu-action "S" "skip commit..." (lambda (cx arguments) (vc-g8-operation! cx "skip")))
         (menu-destructive (menu-action "A" "abort..." (lambda (cx arguments) (vc-g8-operation! cx "abort"))))
         (menu-action "u" "undo choice" (lambda (cx arguments) (feed-keys! cx "C-/"))))))

;; Marking resolved: the markers left are said first, and asked about.
(define (vc-mg-ask! cx question data)
  (prompt-with-data! cx question "vc-mg-confirm"
                     (list (list "no" "stay in the merge editor") (list "yes" "go on"))
                     data)
  (set-history-order! cx #f))

(define (vc-mg-lines-text lines)
  (define shown (if (> (length lines) 4) (append (take lines 4) (list "…")) lines))
  (string-join shown ", "))

(define (vc-mg-finish! cx)
  (define name (vc-mg-name cx))
  (define text (and name (vc-mg-text cx name)))
  (cond
    [(not text) (message! cx "Not in a merge")]
    [else
     (define markers (vc-merge-markers text))
     (define blocks (length (vc-merge-standing (hash-ref (vc-mg-view name) "model") text)))
     (if (pair? markers)
         (vc-mg-ask! cx (string-append (if (> blocks 0)
                                           (string-append (number->string blocks) (if (= blocks 1) " conflict is" " conflicts are") " still between markers")
                                           "Conflict markers are left")
                                       " in the result (lines " (vc-mg-lines-text markers) "). Mark it resolved anyway? ")
                     (list "resolve" name))
         (vc-mg-resolve! cx name))]))

(define-command "vc-mg-finish" "vc"
  "Mark the file resolved: write the result and stage it, asking first if conflict markers are left, then offer to continue the rebase or merge once no file is unmerged."
  "C-c C-c"
  (lambda (cx) (vc-mg-finish! cx)))

(define (vc-mg-resolve! cx name)
  (define view (vc-mg-view name))
  (define text (vc-mg-text cx name))
  (cond
    [(not (and view text)) (message! cx "The result is gone")]
    [else
     (define root (hash-ref view "root"))
     (define path (hash-ref view "path"))
     (define tool (hash-try-get view "tool"))
     (message! cx (string-append "Writing " path "..."))
     (start-task! cx "vc merge resolve" (if tool "vc-mt-resolved" "vc-mg-resolved")
                  (lambda ()
                    (with-handler
                     (lambda (failure) (list "failed" name (vc-g7-plain failure)))
                     (if tool
                         ;; Git's merge tool: MERGED is written, nothing is staged, and `vyne mergetool` is told.
                         (list "ok" name (vc-mergetool-resolve tool text))
                         ;; Flat: the name, what was said, what is going on (6), then the files left.
                         (let ([said (vc-merge-resolve root path text)])
                           (append (list "ok" name said) (vc-operation root) (vc-git-conflicts root)))))))]))

(define-command "vc-mt-resolved" "vc"
  "Say that the file of Git's merge tool is written, and close the merge editor."
  "M-x v c - m t - r e s o l v e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "failed") (message! cx (caddr data))]
      [else
       (define jj (let ([view (vc-mg-view (cadr data))]) (and view (hash-try-get view "jj"))))
       (vc-mg-close! cx (cadr data))
       (message! cx (string-append (caddr data) (if jj ": jj resolve goes on" ": git mergetool goes on")))])))

;; Close the merge editor's two buffers and forget the file.
(define (vc-mg-close! cx name)
  (define view (vc-mg-view name))
  (when view
    (for-each (lambda (each)
                (define id (buffer-id cx each))
                (when id (discard-buffer! cx id (buffer-version cx id))))
              (list (hash-ref view "panes") name))
    (set! vc-mg-panes (hash-insert vc-mg-panes (hash-ref view "panes") #f))
    (set! vc-mg-views (hash-insert vc-mg-views name #f))))

(define-command "vc-mg-resolved" "vc"
  "Say that a file is staged, and offer to continue the rebase or merge once no file is unmerged."
  "M-x v c - m g - r e s o l v e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "failed") (message! cx (caddr data))]
      [else
       (define name (cadr data))
       (define view (vc-mg-view name))
       (when view
         (define root (hash-ref view "root"))
         (define left (drop data 9))
         (define now (take (drop data 3) 6))
         (vc-mg-close! cx name)
         (vc-open! cx root "git")
         (cond
           [(pair? left)
            (message! cx (string-append (caddr data) ": " (number->string (length left))
                                        (if (= (length left) 1) " file is still unmerged" " files are still unmerged")
                                        ", RET opens it"))]
           [(equal? (car now) "")
            (message! cx (string-append (caddr data) ": no file is unmerged"))]
           [else
            (set! vc-mg-offer (list (string-append "No file is unmerged. Continue the " (car now) "? ") (list "operation" root "continue")))]))])))

;; Leaving: the file stays unmerged and as it is on disk. Choices and edits are asked about.
(define-command "vc-mg-leave" "vc" "Leave the merge editor with the file unmerged and unchanged on disk." "C-c C-k"
  (lambda (cx)
    (define name (vc-mg-name cx))
    (define view (and name (vc-mg-view name)))
    (define text (and view (vc-mg-text cx name)))
    (cond
      [(not view) (message! cx "Not in a merge")]
      [(and text (not (equal? text (hash-ref view "start"))))
       (vc-mg-ask! cx "Leave with the choices and edits of this result unsaved? The file stays unmerged. " (list "leave" name))]
      [else (vc-mg-leave! cx name)])))

(define (vc-mg-leave! cx name)
  (define view (vc-mg-view name))
  (when view
    (define root (hash-ref view "root"))
    (define tool (hash-try-get view "tool"))
    (define jj (hash-try-get view "jj"))
    (vc-mg-close! cx name)
    (cond
      [tool
       (start-task! cx "vc merge leave" "vc-mt-left"
                    (lambda () (with-handler (lambda (failure) (list "failed" (vc-g7-plain failure))) (list "ok" (vc-mergetool-leave tool)))))
       (message! cx (if jj
                        "Left the merge: jj resolve is told, and stops with the conflict as it was"
                        "Left the merge: git mergetool is told the file is not merged"))]
      [else
       (vc-open! cx root "git")
       (message! cx "Left the merge: the file is unmerged and unchanged")])))

(define-command "vc-mt-left" "vc" "Say why Git's merge tool could not be told that its file was left."
  "M-x v c - m t - l e f t RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (equal? (car data) "failed")) (message! cx (cadr data)))))

;; `vyne mergetool` (vyne-cli) asked, through the server, for the merge editor on the files
;; Git's merge tool gives: LOCAL is ours, REMOTE theirs, and MERGED is where the result goes.
;; Rust checks the files; nothing is staged, as `git mergetool` does that.
(define (vc-mt-start! cx ticket)
  (define merged (list-ref ticket 3))
  ;; Jujutsu's `jj resolve` adds the repository, the path and the names of base, left and right.
  (define jj (>= (length ticket) 10))
  ;; What the task makes is shown by the key bar's tick, which runs only while the bar is
  ;; open: so that it is, even when the window is on a buffer that is not of the status.
  (vc-ticker! cx)
  (message! cx (string-append "Reading the conflict in " (vc-base-name merged) "..."))
  (start-task! cx "vc mergetool open" "vc-mg-opened"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "failed" merged (vc-g7-plain failure)))
                  (let ([opened (if jj
                                    (vc-jj-mergetool-open (car ticket) (cadr ticket) (caddr ticket) (cadddr ticket) (list-ref ticket 4)
                                                          (list-ref ticket 5) (list-ref ticket 6))
                                    (vc-mergetool-open (car ticket) (cadr ticket) (caddr ticket) (cadddr ticket) (list-ref ticket 4)))])
                    (append (list (if jj "tool-jj" "tool") (car opened) (cadr opened) "1")
                            (if jj (list "" "" "" "" "" "") (vc-operation (car opened)))
                            ;; Ours, base, theirs: Jujutsu's left, base and right.
                            (if jj
                                (list (list-ref ticket 8) (list-ref ticket 7) (list-ref ticket 9) (list-ref ticket 4))
                                (list "LOCAL" "BASE" "REMOTE" (list-ref ticket 4)))
                            (cdr opened)))))))

(define-command "vc-mergetool-start" "vc"
  "Open the merge editor on the files that `vyne mergetool` asked for."
  "M-x v c - m e r g e t o o l - s t a r t RET"
  (lambda (cx) (for-each (lambda (ticket) (vc-mt-start! cx ticket)) (vc-mergetool-asked))))

(define-command "vc-mg-confirm" "vc"
  "Do what the merge editor asked about, once the answer is yes."
  "M-x v c - m g - c o n f i r m RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(or (not answer) (not (equal? answer "yes")) (null? data)) (message! cx "Nothing done")]
      [(equal? (car data) "resolve") (vc-mg-resolve! cx (cadr data))]
      [(equal? (car data) "leave") (vc-mg-leave! cx (cadr data))]
      [else (message! cx "Nothing done")])))

(for-each
 (lambda (mode)
   (for-each
    (lambda (binding) (bind-key-in mode (car binding) (cadr binding)))
    (list (list "C-c C-c" "vc-mg-finish") (list "C-c C-k" "vc-mg-leave") (list "C-c m" "vc-conflict-menu")
          (list "M-n" "vc-mg-next") (list "M-p" "vc-mg-previous") (list "C-c C-r" "vc-mg-redraw"))))
 (list "vc-mg-result-mode" "vc-mg-panes-mode"))
(for-each
 (lambda (key) (bind-key-in "vc-mg-result-mode" key "vc-mg-undo"))
 (list "C-/" "C-_" "C-x u"))
(set-setting-for! (list 'mode 'vc-mg-panes-mode) 'line-numbers 'off)

;; The markers of the Result stand out in the colours of the sides.
(define (vc-mg-colour name pattern face)
  (font-lock! name (list "mode" "vc-mg-result-mode") pattern face))
(vc-mg-colour "vc-mg-ours" "^<<<<<<<.*$" 'merge-ours)
(vc-mg-colour "vc-mg-base" "^\\|\\|\\|\\|\\|\\|\\|.*$" 'merge-base)
(vc-mg-colour "vc-mg-split" "^=======$" 'muted)
(vc-mg-colour "vc-mg-theirs" "^>>>>>>>.*$" 'merge-theirs)

;; The mode line: the conflicts left in the result and the files still unmerged.
(define-status-segment! "vc-merge" 'right 3
  (lambda (cx)
    (define name (buffer-name cx))
    (define view (vc-mg-view name))
    (and view (hash-try-get view "model")
         (string-join
          (list (vc-mg-count-text (or (hash-try-get view "left") 0))
                (if (hash-try-get view "tool")
                    (if (hash-try-get view "jj") "jj resolve" "git mergetool")
                    (string-append (number->string (hash-ref view "files")) (if (= (hash-ref view "files") 1) " file unmerged" " files unmerged"))))
          " · "))))

;;; The conflicts buffer (G10)

;; Every file that is in conflict, with what kind of conflict it is, and for those that are
;; not text a card that says what each side did and the keys that settle it. Rust reads the
;; stages, finds binary files and renames and settles a conflict (vcmerge.rs); this draws
;; it and asks first when a side's changes would be lost.
(define-major-mode "vc-conflicts-mode" "Git conflicts"
  "The files in conflict. RET opens one in the merge editor (a file that is text) or opens the file. o takes ours and t takes theirs (a side that has no file is a deletion), e keeps the side that has the file and opens it to edit, d shows what that side changed. n and p move between conflicts, C-c C-c continues the rebase or merge once none is left and A aborts it. To use Vyne as Git's merge tool: git config merge.tool vyne; git config mergetool.vyne.cmd 'vyne mergetool \"$BASE\" \"$LOCAL\" \"$REMOTE\" \"$MERGED\"'; git config mergetool.vyne.trustExitCode true. git mergetool then opens each conflict in this editor. Vyne never changes your Git config."
  (list))

;; By the name of the buffer: its root, what is going on, the names of the sides, the rows
;; Rust gave, the line each shows on (a row's number, or #f) and how many there were at first.
(define vc-cf-views (hash))
(define (vc-cf-view name) (hash-try-get vc-cf-views name))
(display-rule! "vc-conflicts" (list "pattern" "^\\*vc-conflicts: ") (list "this-window") #f #t)
(define (vc-cf-name root) (string-append "*vc-conflicts: " (vc-repo-name root) "*"))

;; The row of a file as Rust gives it: see vcmerge.rs.
(define (vc-cf-path row) (list-ref row 0))
(define (vc-cf-kind row) (list-ref row 1))
(define (vc-cf-opens? row) (equal? (list-ref row 2) "text"))
(define (vc-cf-ours-path row) (list-ref row 3))
(define (vc-cf-theirs-path row) (list-ref row 4))
(define (vc-cf-ours-commit row) (list-ref row 5))
(define (vc-cf-theirs-commit row) (list-ref row 6))
(define (vc-cf-ours-lines row) (list-ref row 7))
(define (vc-cf-theirs-lines row) (list-ref row 8))
(define (vc-cf-from row) (list-ref row 9))
(define (vc-cf-from-side row) (list-ref row 10))
(define (vc-cf-survives row) (list-ref row 11))
(define (vc-cf-binary? row) (equal? (list-ref row 12) "1"))
(define (vc-cf-has-ours? row) (member (vc-cf-survives row) (list "both" "ours")))
(define (vc-cf-has-theirs? row) (member (vc-cf-survives row) (list "both" "theirs")))

;; A list in rows of `n`.
(define (vc-chunk items n)
  (if (< (length items) n) (list) (cons (take items n) (vc-chunk (drop items n) n))))

(define (vc-cf-count-word n) (string-append (number->string n) (if (= n 1) " conflict" " conflicts")))

(define (vc-cf-short commit)
  (if (equal? commit "") "" (car (split-many commit " "))))
(define (vc-cf-subject commit)
  (define hash (vc-cf-short commit))
  (if (< (string-length hash) (string-length commit)) (substring commit (+ 1 (string-length hash)) (string-length commit)) ""))

(define (vc-cf-lines-word text n)
  (if (equal? n "") "" (string-append text " " n (if (equal? n "1") " line" " lines"))))

;; What o, t and e do for a row, as the words on the keys, or #f where the key does nothing.
(define (vc-cf-label row key)
  (define kind (vc-cf-kind row))
  (define ours (vc-cf-has-ours? row))
  (define theirs (vc-cf-has-theirs? row))
  (cond
    [(member kind (list "submodule")) #f]
    [(equal? key "o") (cond [(not ours) "delete it"] [(vc-cf-binary? row) "take ours"] [else "keep ours"])]
    [(equal? key "t") (cond [(not theirs) "delete it"] [(vc-cf-binary? row) "take theirs"] [(not ours) "keep theirs"] [else "take theirs"])]
    [(equal? key "e") (cond [(and ours (not theirs)) "keep and edit"] [(and theirs (not ours)) "keep theirs and edit"] [else #f])]
    [else #f]))

(define (vc-cf-spec from to face)
  (string-append (number->string from) " " (number->string to) " " face))

;; The lines of a row's card, each as its text and the faces of its start: "from to face".
(define (vc-cf-card row)
  (define kind (vc-cf-kind row))
  (define base (vc-base-name (vc-cf-path row)))
  (define (side label text commit hint)
    (list (string-append "    " (vc-pad label 7) text
                         (if (equal? commit "") "" (string-append " · " (vc-cf-short commit)))
                         (if (equal? hint "") "" (string-append "     " hint)))
          (vc-cf-spec 4 (+ 4 (string-length label)) (if (equal? label "Ours") "merge-ours" "merge-theirs"))))
  (define survives (vc-cf-survives row))
  (define (changed? lines) (not (member lines (list "" "0"))))
  (define show-ours
    (if (and (equal? survives "ours") (member kind (list "deleted by them" "renamed")) (changed? (vc-cf-ours-lines row))) "d shows our change" ""))
  (define show-theirs
    (if (and (equal? survives "theirs") (member kind (list "deleted by us" "renamed")) (changed? (vc-cf-theirs-lines row))) "d shows their change" ""))
  (define head
    (cond
      [(equal? kind "deleted by them") (string-append base ": deleted by them, changed by us")]
      [(equal? kind "deleted by us") (string-append base ": deleted by us, changed by them")]
      [(equal? kind "deleted by both") (string-append base ": deleted on both sides")]
      [(equal? kind "added by us") (string-append base ": added on our side only")]
      [(equal? kind "added by them") (string-append base ": added on their side only")]
      [(equal? kind "renamed")
       (string-append base ": renamed by " (if (equal? (vc-cf-from-side row) "ours") "us" "them") " from " (vc-cf-from row)
                      (cond [(equal? survives "ours") ", deleted by them"] [(equal? survives "theirs") ", deleted by us"] [else ""]))]
      [(equal? kind "binary") (string-append base ": binary")]
      [(equal? kind "link") (string-append base ": a link")]
      [(equal? kind "submodule") (string-append base ": a submodule, which Vyne leaves to Git")]
      [else base]))
  (define story
    (cond
      [(and (equal? survives "ours") (member kind (list "deleted by them" "renamed")) (not (equal? (vc-cf-theirs-commit row) "")))
       (string-append "Theirs deleted it in " (vc-cf-short (vc-cf-theirs-commit row))
                      (if (equal? (vc-cf-subject (vc-cf-theirs-commit row)) "") "" (string-append " (" (vc-cf-subject (vc-cf-theirs-commit row)) ")"))
                      (if (not (changed? (vc-cf-ours-lines row))) ""
                          (string-append " · ours " (vc-cf-lines-word "changed" (vc-cf-ours-lines row))
                                         (if (equal? (vc-cf-ours-commit row) "") "" (string-append " in " (vc-cf-short (vc-cf-ours-commit row)))))))]
      [(and (equal? survives "theirs") (member kind (list "deleted by us" "renamed")) (not (equal? (vc-cf-ours-commit row) "")))
       (string-append "Ours deleted it in " (vc-cf-short (vc-cf-ours-commit row))
                      (if (equal? (vc-cf-subject (vc-cf-ours-commit row)) "") "" (string-append " (" (vc-cf-subject (vc-cf-ours-commit row)) ")"))
                      (if (not (changed? (vc-cf-theirs-lines row))) ""
                          (string-append " · theirs " (vc-cf-lines-word "changed" (vc-cf-theirs-lines row))
                                         (if (equal? (vc-cf-theirs-commit row) "") "" (string-append " in " (vc-cf-short (vc-cf-theirs-commit row)))))))]
      [else ""]))
  (define keys
    (let ([o (vc-cf-label row "o")] [t (vc-cf-label row "t")] [e (vc-cf-label row "e")])
      (if o
          (let* ([first (string-append "    o " o)]
                 [second (string-append first "    t " t)]
                 [third (if e (string-append second "    e " e) second)])
            (list third
                  (string-join (append (list (vc-cf-spec 4 5 "accent")
                                             (vc-cf-spec (- (string-length second) (string-length t) 2) (- (string-length second) (string-length t) 1) "accent"))
                                       (if e (list (vc-cf-spec (- (string-length third) (string-length e) 2) (- (string-length third) (string-length e) 1) "accent")) (list)))
                               " ")))
          (list "    Vyne does not settle a submodule: use git" (vc-cf-spec 0 40 "muted")))))
  (append
   (list (list (string-append "    " head) "")
         (side "Ours" (vc-cf-ours-path row) (if (vc-cf-has-ours? row) "" (vc-cf-ours-commit row)) show-ours)
         (side "Theirs" (vc-cf-theirs-path row) (if (vc-cf-has-theirs? row) "" (vc-cf-theirs-commit row)) show-theirs))
   (if (equal? story "") (list) (list (list (string-append "    " story) "")))
   (list keys)
   (if (equal? kind "binary") (list (list "    no merging inside a binary file" (vc-cf-spec 0 35 "muted"))) (list))))

;; The text of the buffer and, for each of its lines, the number of the row it belongs to or #f.
(define (vc-cf-kind-face kind)
  (cond [(equal? kind "text") "success"]
        [(equal? kind "renamed") "info"]
        [(member kind (list "binary" "link" "submodule")) "accent"]
        [else "warning"]))

;; The text of the buffer, for each of its lines the number of the row it belongs to or #f,
;; and the faces of parts of lines as refresh-buffer-text-faced-at! takes them.
(define (vc-cf-layout view)
  (define rows (hash-ref view "rows"))
  (define labels (hash-ref view "labels"))
  (define lines (list))
  (define marks (list))
  (define faced (list))
  (define (add! line mark specs)
    (unless (equal? specs "")
      (set! faced (append (list specs (number->string (length lines))) faced)))
    (set! lines (cons line lines))
    (set! marks (cons mark marks)))
  (define head (vc-mg-op-text (hash-ref view "op")))
  (add! (string-append head " · " (vc-cf-count-word (length rows))) #f
        (vc-cf-spec 0 (string-length (car (split-many head " · "))) "warning"))
  (add! (string-append "Ours " (car labels) " · Theirs " (caddr labels)) #f
        ;; Bytes, and the dot between the sides takes two.
        (string-append (vc-cf-spec 0 4 "merge-ours") " "
                       (let ([from (+ 9 (string-length (car labels)) (- (length (split-many (car labels) "·")) 1))])
                         (vc-cf-spec from (+ from 6) "merge-theirs"))))
  (add! "" #f "")
  (if (null? rows)
      (add! "No file is in conflict." #f (vc-cf-spec 0 23 "success"))
      (let loop ([left rows] [n 0])
        (unless (null? left)
          (define row (car left))
          (define kind (if (equal? (vc-cf-kind row) "renamed")
                           (if (member (vc-cf-survives row) (list "ours" "theirs")) "renamed / deleted" "renamed / modified")
                           (vc-cf-kind row)))
          (add! (string-append "  " (vc-pad kind 19)
                               (if (equal? (vc-cf-from row) "") (vc-cf-path row) (string-append (vc-cf-from row) " → " (vc-cf-path row))))
                n (vc-cf-spec 2 (+ 2 (string-length kind)) (vc-cf-kind-face (vc-cf-kind row))))
          (unless (equal? (vc-cf-kind row) "text")
            (for-each (lambda (card) (add! (car card) n (cadr card))) (vc-cf-card row)))
          (loop (cdr left) (+ n 1)))))
  (list (string-join (reverse lines) "\n") (reverse marks) (reverse faced)))

(define (vc-cf-flat root)
  (append (vc-operation root)
          (with-handler (lambda (failure) (list "HEAD" "common ancestor" "theirs")) (vc-merge-labels root))
          (apply append (vc-merge-conflicts root))))

;; Draws the buffer from a flat list (see vc-cf-flat): what is going on (6), the names of
;; the sides (3) and the rows. The cursor goes to `focus`'s row, else stays where it was.
(define (vc-cf-draw! cx root focus flat)
  (define name (vc-cf-name root))
  (define before (vc-cf-view name))
  (define rows (vc-chunk (drop flat 9) 13))
  (define old-total (and before (> (length (hash-ref before "rows")) 0) (hash-ref before "total")))
  (define view
    (hash "root" root "op" (take flat 6) "labels" (take (drop flat 6) 3) "rows" rows
          "total" (max (length rows) (or old-total 0)) "marks" (list)))
  (define laid (vc-cf-layout view))
  (set! vc-cf-views (hash-insert vc-cf-views name (hash-insert view "marks" (cadr laid))))
  (define at
    (min (or (and (not (equal? focus ""))
                  (let ([n (vc-index-of (map vc-cf-path rows) focus)]) (and n (vc-index-of (cadr laid) n))))
             (and before (equal? (buffer-name cx) name) (vc-current-line cx))
             0)
         (- (length (cadr laid)) 1)))
  (%declare-mode-files! name "vc-conflicts-mode")
  (refresh-buffer-text-faced-at! cx name (car laid) at (caddr laid)))

;; Reads the conflicts on a task and draws them, the cursor on `focus`'s row ("" for none).
(define (vc-conflicts-open! cx root focus)
  (define name (vc-cf-name root))
  ;; The buffer is made and shown here, where a command may take the keyboard; the task fills it.
  (unless (buffer-id cx name)
    (%declare-mode-files! name "vc-conflicts-mode")
    (refresh-buffer-text-at! cx name "Reading the conflicts...\n" 0))
  (display-buffer cx name)
  (start-task! cx "vc conflicts" "vc-cf-read"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "failed" root (vc-g7-plain failure)))
                  (append (list "ok" root focus) (vc-cf-flat root))))))

(define-command "vc-cf-read" "vc"
  "Draw the conflicts buffer once a task has read the files in conflict."
  "M-x v c - c f - r e a d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "failed") (message! cx (caddr data))]
      [else
       (define root (cadr data))
       (vc-cf-draw! cx root (caddr data) (drop data 3))
       (display-buffer cx (vc-cf-name root))
       (vc-keys-update! cx)
       (define count (length (hash-ref (vc-cf-view (vc-cf-name root)) "rows")))
       (when (= count 0) (message! cx "No file is in conflict"))])))

(define-command "vc-conflicts" "vc"
  "Show the files in conflict of this repository, with what each side did and the keys to settle each."
  "C-x g C"
  (lambda (cx)
    (define root (or (vc-root-of cx) (vc-process-root cx) (let ([view (vc-cf-view (buffer-name cx))]) (and view (hash-ref view "root")))))
    (if root (vc-conflicts-open! cx root "") (message! cx "Not in a repository: C-x g opens its status first"))))
(bind-key-in "vc-status-mode" "C" "vc-conflicts")

;; The row the cursor is in, or #f.
(define (vc-cf-row cx)
  (define view (vc-cf-view (buffer-name cx)))
  (define line (vc-current-line cx))
  (and view (< line (length (hash-ref view "marks")))
       (let ([n (list-ref (hash-ref view "marks") line)]) (and n (list-ref (hash-ref view "rows") n)))))

(define (vc-cf-root cx)
  (define view (vc-cf-view (buffer-name cx)))
  (and view (hash-ref view "root")))

(define-command "vc-cf-open" "vc"
  "Open the conflict at point: in the merge editor if it is a conflict of text, else the file."
  "RET"
  (lambda (cx)
    (define row (vc-cf-row cx))
    (define root (vc-cf-root cx))
    (cond
      [(not row) (message! cx "Not on a file in conflict")]
      [(vc-cf-opens? row) (vc-mg-open! cx root (vc-cf-path row))]
      [(equal? (vc-cf-survives row) "none") (message! cx "Neither side has the file: o or t deletes it")]
      [else (open-file! cx (vc-join root (vc-cf-path row)))])))

(define (vc-cf-ask! cx question data)
  (prompt-with-data! cx question "vc-cf-confirm"
                     (list (list "no" "leave the conflict as it is") (list "yes" "go on"))
                     data)
  (set-history-order! cx #f))

;; Settles the conflict at point by `how` ("ours", "theirs" or "edit"). Whatever drops a
;; side's changes is asked about first, the answer being no unless it is yes.
(define (vc-cf-settle! cx key how)
  (define row (vc-cf-row cx))
  (define root (vc-cf-root cx))
  (define label (and row (vc-cf-label row key)))
  (cond
    [(not row) (message! cx "Not on a file in conflict")]
    [(not label) (message! cx (string-append key " does nothing for this conflict"))]
    [else
     (define path (vc-cf-path row))
     (define ours (vc-cf-has-ours? row))
     (define theirs (vc-cf-has-theirs? row))
     (define delete (or (and (equal? how "ours") (not ours)) (and (equal? how "theirs") (not theirs))))
     (define what (if delete "delete" how))
     (define loses
       (cond
         [delete (if (equal? (vc-cf-survives row) "none") #f (if ours (vc-cf-ours-path row) (vc-cf-theirs-path row)))]
         [(and (equal? how "theirs") ours) (vc-cf-ours-path row)]
         [else #f]))
     (if loses
         (vc-cf-ask! cx (string-append (if delete (string-append "Delete " (vc-base-name path) "? ") (string-append "Take theirs for " (vc-base-name path) "? "))
                                       (if (and delete (not ours)) "Their version (" "Our version (") loses
                                       ") is lost. ")
                     (list root path what))
         (vc-cf-act! cx root path what))]))

(define (vc-cf-act! cx root path how)
  (message! cx (string-append "Settling " path "..."))
  (start-task! cx "vc conflict settle" "vc-cf-acted"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "failed" root (vc-g7-plain failure)))
                  (let ([said (vc-merge-act root path how)])
                    (append (list "ok" root (car said) (cadr said)) (vc-cf-flat root)))))))

(define-command "vc-cf-confirm" "vc"
  "Settle the conflict the buffer asked about, once the answer is yes."
  "M-x v c - c f - c o n f i r m RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (equal? answer "yes") (pair? data) (= (length data) 3))
        (vc-cf-act! cx (car data) (cadr data) (caddr data))
        (message! cx "Nothing done"))))

(define-command "vc-cf-acted" "vc"
  "Say what was done to a conflict, draw the files left, and offer to continue once none is."
  "M-x v c - c f - a c t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "failed") (message! cx (caddr data))]
      [else
       (define root (cadr data))
       (vc-cf-draw! cx root "" (drop data 4))
       (vc-g7-after! cx root)
       (message! cx (caddr data))
       (unless (equal? (cadddr data) "") (open-file! cx (cadddr data)))
       (when (and (null? (hash-ref (vc-cf-view (vc-cf-name root)) "rows")) (not (equal? (car (take (drop data 4) 6)) "")))
         (set! vc-mg-offer (list (string-append "No file is unmerged. Continue the " (car (take (drop data 4) 6)) "? ")
                                 (list "operation" root "continue"))))])))

(define-command "vc-cf-ours" "vc" "Take ours for the conflict at point: keep our file, or delete it if we have none." "o"
  (lambda (cx) (vc-cf-settle! cx "o" "ours")))
(define-command "vc-cf-theirs" "vc" "Take theirs for the conflict at point: take their file, or delete it if they have none." "t"
  (lambda (cx) (vc-cf-settle! cx "t" "theirs")))
(define-command "vc-cf-edit" "vc" "Keep the side that has the file, stage it and open it to edit." "e"
  (lambda (cx) (vc-cf-settle! cx "e" "edit")))

(define-command "vc-cf-diff" "vc" "Show what the side that has the file changed from the common ancestor." "d"
  (lambda (cx)
    (define row (vc-cf-row cx))
    (define root (vc-cf-root cx))
    (cond
      [(not row) (message! cx "Not on a file in conflict")]
      [(not (member (vc-cf-survives row) (list "ours" "theirs"))) (message! cx "There is one side to compare only where the other deleted the file")]
      [else
       (define side (vc-cf-survives row))
       (define path (vc-cf-path row))
       (start-task! cx "vc conflict diff" "vc-cf-diffed"
                    (lambda ()
                      (with-handler
                       (lambda (failure) (list "failed" (vc-g7-plain failure)))
                       (list "ok" path (vc-merge-side-diff root path side)))))])))

(define-command "vc-cf-diffed" "vc" "Show the diff of a conflict's side once a task has made it."
  "M-x v c - c f - d i f f e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "failed") (message! cx (cadr data))]
      [else
       (define name (string-append "*vc-conflict-diff: " (cadr data) "*"))
       (%declare-mode-files! name "vc-diff-mode")
       (refresh-buffer-text-at! cx name (caddr data) 0)
       (display-buffer cx name)])))

;; The first line of the next (or previous) file, wrapping round.
(define (vc-cf-go! cx step)
  (define view (vc-cf-view (buffer-name cx)))
  (when view
    (define marks (hash-ref view "marks"))
    (define heads
      (filter (lambda (line) (and (list-ref marks line) (or (= line 0) (not (equal? (list-ref marks line) (list-ref marks (- line 1)))))))
              (range 0 (length marks))))
    (define here (vc-current-line cx))
    (define after (filter (lambda (line) (> line here)) heads))
    (define before (filter (lambda (line) (< line here)) heads))
    (define target
      (cond [(null? heads) #f]
            [(> step 0) (if (pair? after) (car after) (car heads))]
            [else (if (pair? before) (car (reverse before)) (car (reverse heads)))]))
    (when target (let ([place (line-start cx target)]) (select! cx (list (list place place)) 0)))))

(define-command "vc-cf-next" "vc" "Go to the next conflict." "n" (lambda (cx) (vc-cf-go! cx 1)))
(define-command "vc-cf-previous" "vc" "Go to the previous conflict." "p" (lambda (cx) (vc-cf-go! cx -1)))
(define-command "vc-cf-continue" "vc" "Continue the rebase or merge, once no file is in conflict." "C-c C-c"
  (lambda (cx) (vc-g8-operation! cx "continue")))
(define-command "vc-cf-abort" "vc" "Abort the rebase or merge, after asking." "A"
  (lambda (cx) (vc-g8-operation! cx "abort")))
(define-command "vc-cf-refresh" "vc" "Read the files in conflict again." "g"
  (lambda (cx)
    (define root (vc-cf-root cx))
    (when root (vc-conflicts-open! cx root ""))))

(for-each
 (lambda (binding) (bind-key-in "vc-conflicts-mode" (car binding) (cadr binding)))
 (list (list "RET" "vc-cf-open") (list "o" "vc-cf-ours") (list "t" "vc-cf-theirs") (list "e" "vc-cf-edit")
       (list "d" "vc-cf-diff") (list "n" "vc-cf-next") (list "p" "vc-cf-previous")
       (list "C-c C-c" "vc-cf-continue") (list "A" "vc-cf-abort") (list "g" "vc-cf-refresh")
       (list "?" "describe-mode") (list "q" "quit-window")))
(set-setting-for! (list 'mode 'vc-conflicts-mode) 'line-numbers 'off)

;; The mode line: the repository, the conflicts there are and how many were settled.
(define-status-segment! "vc-conflicts" 'right 3
  (lambda (cx)
    (define view (vc-cf-view (buffer-name cx)))
    (and view
         (let ([left (length (hash-ref view "rows"))])
           (vc-chips (list (vc-cf-count-word left)
                           (string-append (number->string (- (hash-ref view "total") left)) " resolved")))))))


;;; Code review on the forge (R1a, the reading half)

;; Rust asks the forge (forge.rs), in a task, with a token that never comes here; this
;; draws what it read. Every string arrives without escape sequences or control
;; characters, and is only ever shown: nothing a forge says is run or fetched.
(define-setting 'forge-hosts "")
(document-setting! 'forge-hosts
  "What a self-hosted forge is: host=kind pairs separated by commas, such as git.example.com=gitlab, where kind is github, gitlab, forgejo or gitea. github.com, gitlab.com and codeberg.org are known without it.")
;; A server on this machine to ask in the place of the forge, for tests: a variable and
;; not a setting, which would be a promise of the interface. Rust honours only an
;; http://127.0.0.1, http://localhost or http://[::1] URL.
(define vc-forge-base "")

(define-major-mode "vc-review-mode" "Code review"
  "Read a pull request: its header, then each file's changes with the review threads on their lines."
  (list))

;; By buffer name: root, number, repo, the records Rust read, the buffer's rows (one for
;; each line) and the line to return to.
(define vc-reviews (hash))
(define vc-review-pending (hash))

(define (vc-review-put! name key value)
  (set! vc-reviews
        (hash-insert vc-reviews name (hash-insert (hash-ref vc-reviews name) key value))))

;; Records of a kind, the number of their fields and the fields, flat: lists of the kind
;; and its fields.
(define (vc-review-records flat)
  (let loop ([left flat] [found (list)])
    (if (or (null? left) (null? (cdr left)))
        (reverse found)
        (let ([count (string->number (cadr left))])
          (loop (list-tail left (+ 2 count))
                (cons (cons (car left) (take (cddr left) count)) found))))))

;; Field n of a record.
(define (vc-rf record n) (list-ref record (+ n 1)))

(define (vc-review-clip text size)
  (define line (car (split-many (string-append text "\n") "\n")))
  (if (> (string-length line) size) (string-append (substring line 0 size) "…") line))

(define (vc-review-short text size)
  (if (> (string-length text) size) (substring text 0 size) text))

(define (vc-review-mark state)
  (cond
    [(member state (list "success" "neutral")) "✓"]
    [(member state (list "skipped" "stale")) "-"]
    [(member state (list "failure" "timed_out" "cancelled" "action_required" "startup_failure")) "✗"]
    [else "…"]))

(define (vc-review-count-word count word)
  (string-append (number->string count) " " word))

;; The comments of a thread as (author text time).
(define (vc-review-thread-comments thread)
  (let loop ([left (list-tail (cdr thread) 9)] [found (list)])
    (if (< (length left) 3) (reverse found) (loop (list-tail left 3) (cons (take left 3) found)))))

;; The suggestion a thread holds, as (path first last text author), or #f: the first block
;; of the latest comment that has one. Only a thread on lines of the new text, not outdated,
;; has one; the lines are as the forge says them (forge-suggestions).
(define (vc-review-suggestion view thread)
  (define line (vc-rf thread 3))
  (if (or (equal? line "") (equal? (vc-rf thread 1) "") (equal? (vc-rf thread 5) "LEFT")
          (equal? (vc-rf thread 6) "true"))
      #f
      (let loop ([comments (reverse (vc-review-thread-comments thread))])
        (if (null? comments)
            #f
            (let ([blocks (forge-suggestions (hash-ref view "kind") line (vc-rf thread 4) (cadr (car comments)))])
              (if (null? blocks)
                  (loop (cdr comments))
                  (let ([block (car blocks)])
                    (list (vc-rf thread 1) (string->number (car block)) (string->number (cadr block))
                          (caddr block) (car (car comments))))))))))

;; The drawn lines of a file's changes: its "line" records.
(define (vc-review-file-lines view path)
  (let loop ([left (hash-ref view "records")] [in? #f] [found (list)])
    (cond [(null? left) (reverse found)]
          [(equal? (car (car left)) "file") (loop (cdr left) (equal? (vc-rf (car left) 0) path) found)]
          [(and in? (equal? (car (car left)) "line")) (loop (cdr left) in? (cons (car left) found))]
          [else (loop (cdr left) in? found)])))

;; The text of the lines first to last of a file's new text, as the changes show them, a
;; line break after each, or #f if one of them is not among the lines shown. A drawn line
;; is four characters of gutter and then the text.
(define (vc-review-new-lines view path first last)
  (define lines (vc-review-file-lines view path))
  (let loop ([n first] [out ""])
    (if (> n last)
        out
        (let ([found (filter (lambda (line) (equal? (vc-rf line 3) (number->string n))) lines)])
          (if (null? found)
              #f
              (let ([drawn (vc-rf (car found) 0)])
                (loop (+ n 1) (string-append out (substring drawn 8 (string-length drawn)) "\n"))))))))

;; How the review is laid out (D2a). Threads are lines of the buffer, under the changed
;; line they are on; each line has a row, which says what it stands for, so that keys act
;; on it: ("head"), ("details"), ("file" index path), ("diff" index path old new),
;; ("thread" id), ("pending" id thread) where thread is "" for a pending comment, and
;; ("note") and ("blank").
(define (vc-review-ref view number)
  (string-append (if (vc-review-gitlab? view) "!" "#") number))

(define (vc-review-initial author)
  (if (equal? author "") "?" (string-upcase (substring author 0 1))))

(define (vc-review-lines-word start line)
  (if (or (equal? start "") (equal? start line))
      (string-append "line " line)
      (string-append "lines " start "–" line)))

;; The parts that say something, joined as the review's lines join them.
(define (vc-review-join parts)
  (string-join (filter (lambda (part) (not (equal? part ""))) parts) " · "))

(define (vc-review-ago when) (if (equal? when "") "" (forge-ago when)))

(define (vc-review-plural count one many)
  (string-append (number->string count) " " (if (= count 1) one many)))

;; The first lines of a text, each led by the prefix.
(define (vc-review-body-lines text prefix)
  (define body (filter (lambda (line) (not (equal? line ""))) (split-many text "\n")))
  (append (map (lambda (line) (string-append prefix (vc-review-clip line 110)))
               (if (> (length body) 6) (take body 6) body))
          (if (> (length body) 6) (list (string-append prefix "…")) (list))))

;; A comment's text with each suggestion fence drawn as the design shows it: the lines it replaces
;; with a minus, then the proposed ones with a plus. `old` is the text of the lines (#f if unknown).
(define (vc-review-suggestion-text text old)
  (define (fence? line) (or (starts-with? line "```") (starts-with? line "~~~")))
  (define (opens? line) (and (fence? line) (starts-with? (substring line 3 (string-length line)) "suggestion")))
  (let loop ([left (split-many text "\n")] [in? #f] [out (list)])
    (cond
      [(null? left) (string-join (reverse out) "\n")]
      [in? (if (fence? (car left))
               (loop (cdr left) #f out)
               (loop (cdr left) #t (cons (string-append "+ " (car left)) out)))]
      [(opens? (car left))
       (loop (cdr left) #t
             (append (reverse (map (lambda (line) (string-append "− " line))
                                   (if old (filter (lambda (line) (not (equal? line ""))) (split-many old "\n")) (list))))
                     (list "Suggested change")
                     out))]
      [else (loop (cdr left) #f (cons (car left) out))])))

;; Where a thread is, as its heading says it.
(define (vc-review-thread-word thread)
  (define line (vc-rf thread 3))
  (define place
    (if (or (equal? (vc-rf thread 1) "") (equal? line ""))
        ""
        (vc-review-lines-word (vc-rf thread 4) line)))
  (cond
    [(equal? (vc-rf thread 6) "true")
     (string-append "on " (if (equal? place "") "" (string-append place " of ")) "an earlier push · outdated")]
    [(equal? place "") ""]
    [else (string-append "on " place)]))

(define (vc-review-author-line prefix author meta)
  (string-append prefix (vc-review-initial author) " " author (if (equal? meta "") "" (string-append "  " meta))))

;; The lines a suggestion replaces: "line 2" or "lines 4–5".
(define (vc-review-suggested-word suggested)
  (vc-review-lines-word (if (= (cadr suggested) (caddr suggested)) "" (number->string (cadr suggested)))
                        (number->string (caddr suggested))))

;; The lines of a thread, each as (text row): the comments, with replies under the first,
;; the suggestion it holds, and your pending replies.
(define (vc-review-thread-block thread replies suggested unplaced batched old)
  (define id (vc-rf thread 0))
  (define row (list "thread" id))
  (define out (list))
  (define (put! text row) (set! out (cons (list text row) out)))
  (let loop ([left (vc-review-thread-comments thread)] [at 0])
    (unless (null? left)
      (define comment (car left))
      (define first? (= at 0))
      (put! (vc-review-author-line (if first? "  ┃ " "  ┃   ↳ ") (car comment)
                                   (vc-review-join
                                    (if first?
                                        (list (vc-review-thread-word thread)
                                              (if unplaced "not on a line shown" "")
                                              (vc-review-ago (caddr comment)))
                                        (list (vc-review-ago (caddr comment))))))
            row)
      (for-each (lambda (line) (put! line row))
                (vc-review-body-lines (vc-review-suggestion-text (cadr comment) old) (if first? "  ┃   " "  ┃       ")))
      (loop (cdr left) (+ at 1))))
  (when suggested
    (put! (string-append "  ┃ ⇢ suggestion · " (vc-review-suggested-word suggested) " · a applies it · "
                         (if batched "in the batch (B takes it out)" "B adds it to the batch"))
          row))
  (for-each (lambda (reply)
              (define reply-row (list "pending" (vc-rf reply 0) id))
              (put! "  ┃   ↳ Y you  pending" reply-row)
              (for-each (lambda (line) (put! line reply-row))
                        (vc-review-body-lines (vc-rf reply 3) "  ┃       ")))
            replies)
  (reverse out))

;; A thread as it is drawn: a resolved one folded to a line until it is opened, an open one
;; folded if it was closed.
(define (vc-review-thread-lines view thread replies suggested unplaced)
  (define id (vc-rf thread 0))
  (define resolved (equal? (vc-rf thread 7) "true"))
  (define flipped (member id (hash-ref view "toggled")))
  (define folded (if resolved (not flipped) flipped))
  (define comments (vc-review-thread-comments thread))
  (define batched (and suggested (member id (hash-ref view "batch")) #t))
  (define old (and suggested (vc-review-new-lines view (car suggested) (cadr suggested) (caddr suggested))))
  (define head
    (list (string-append "  " (if folded "▸" "▾") " " (if resolved "✓ Resolved" "Open") " · "
                         (if (null? comments) "" (car (car comments)))
                         (let ([word (vc-review-thread-word thread)]) (if (equal? word "") "" (string-append " " word)))
                         " · " (vc-review-plural (length comments) "comment" "comments")
                         (if suggested (string-append " · suggestion, " (vc-review-suggested-word suggested)) "")
                         (if batched " · in batch" "")
                         (if folded "  RET opens" ""))
          (list "thread" id)))
  (cond
    [(null? comments) (list)]
    [folded (list head)]
    [resolved (cons head (vc-review-thread-block thread replies suggested unplaced batched old))]
    [else (vc-review-thread-block thread replies suggested unplaced batched old)]))

;; What a pending comment shows: your own words, marked as not yet sent.
(define (vc-review-pending-block comment unplaced)
  (define row (list "pending" (vc-rf comment 0) ""))
  (cons (list (string-append (if (equal? (vc-rf comment 7) "") "  ┃ Y you  on " (string-append "  ┃ A " (vc-rf comment 7) " drafted, on "))
                             (vc-review-lines-word (vc-rf comment 4) (vc-rf comment 2))
                             (if unplaced " · not on a line shown" "") " · pending"
                             (if (equal? (vc-rf comment 7) "") "" ": yours to send or drop"))
              row)
        (map (lambda (line) (list line row))
             (vc-review-body-lines (vc-rf comment 6) "  ┃   "))))

;; The position among a file's drawn lines of a line number on a side, or #f.
(define (vc-review-find-line drawn side line)
  (let loop ([left drawn] [at 0])
    (cond [(null? left) #f]
          [(equal? (vc-rf (car left) (if (equal? side "LEFT") 2 3)) line) at]
          [else (loop (cdr left) (+ at 1))])))

;; The counts of a review's threads: open, resolved and outdated (a resolved one counts as
;; resolved, whatever its age).
(define (vc-review-thread-counts view)
  (define threads (filter (lambda (record) (equal? (car record) "thread")) (hash-ref view "records")))
  (define resolved (length (filter (lambda (thread) (equal? (vc-rf thread 7) "true")) threads)))
  (define outdated
    (length (filter (lambda (thread) (and (not (equal? (vc-rf thread 7) "true")) (equal? (vc-rf thread 6) "true"))) threads)))
  (list (- (length threads) resolved outdated) resolved outdated))

(define (vc-review-checks-line checks)
  (define (state-in states)
    (filter (lambda (check) (member (vc-rf check 1) states)) checks))
  (define failed (state-in (list "failure" "timed_out" "cancelled" "action_required" "startup_failure")))
  (define passed (state-in (list "success" "neutral" "skipped" "stale")))
  (define waiting (- (length checks) (length failed) (length passed)))
  (string-join
   (append
    (if (null? passed) (list) (list (string-append "✓ " (number->string (length passed)))))
    (if (null? failed)
        (list)
        (list (string-append "✗ " (number->string (length failed)) " "
                             (string-join (map (lambda (check) (vc-rf check 0))
                                               (if (> (length failed) 2) (take failed 2) failed))
                                          ", "))))
    (if (= waiting 0) (list) (list (string-append "● " (number->string waiting) " running"))))
   "  "))

;; What the forge says of merging, for the header: nothing while it has not worked it out.
(define (vc-review-merge-word merge)
  (cond
    [(not merge) ""]
    [(equal? (vc-rf merge 0) "ready") "can merge"]
    [(equal? (vc-rf merge 0) "blocked") "can't merge yet"]
    [else ""]))

(define (vc-review-reviewer-mark state)
  (cond [(equal? state "approved") "✓"] [(equal? state "changes") "✗"] [else "●"]))

;; The line that says which changes are shown when they are not the whole pull request's.
(define (vc-review-alt-line view pull commits)
  (define mode (hash-ref view "mode"))
  (define at (hash-ref view "commit"))
  (cond
    [(and (equal? mode "commit") (< at (length commits)))
     (define commit (list-ref commits at))
     (string-append "Showing commit " (number->string (+ at 1)) " of " (number->string (length commits)) " · "
                    (vc-review-short (vc-rf commit 0) 7) " " (vc-rf commit 1) " · " (vc-rf commit 2)
                    "  (n p step, A shows the whole pull request)")]
    [else
     (string-append "Showing what changed since your last review (" (vc-review-short (vc-rf pull 14) 7) " → "
                    (vc-review-short (vc-rf pull 7) 7) ") · " (vc-review-since-word (vc-rf pull 10))
                    "  (w shows the whole pull request)")]))

(define (vc-review-since-word since)
  (if (member since (list "none" "unknown"))
      "commits unknown"
      (vc-review-plural (string->number since) "commit" "commits")))

;; Text, rows (what each line stands for) and face specs of a review.
(define (vc-review-layout name)
  (define view (hash-ref vc-reviews name))
  (define whole-records (hash-ref view "records"))
  ;; One commit's changes, or what changed since your review, replace the files and lines
  ;; and bring no threads: those are on the whole pull request.
  (define alt (hash-ref view "alt"))
  (define records (if alt (append (filter (lambda (record) (not (member (car record) (list "file" "line" "thread" "note")))) whole-records) alt) whole-records))
  (define lines (list))
  (define rows (list))
  (define specs (list))
  (define (add! line row . faces)
    (unless (null? faces)
      (set! specs (cons (car faces) (cons (number->string (length lines)) specs))))
    (set! lines (cons line lines))
    (set! rows (cons row rows)))
  (define (of-kind kind) (filter (lambda (record) (equal? (car record) kind)) records))
  (define pull (car (of-kind "pull")))
  (define since (vc-rf pull 10))
  (define checks (of-kind "check"))
  (define commits (of-kind "commit"))
  (define file-records (of-kind "file"))
  (define (sum-of at)
    (foldl (lambda (record total) (+ total (string->number (vc-rf record at)))) 0 file-records))
  (define merge (let ([found (of-kind "merge")]) (and (pair? found) (car found))))
  ;; The right end of a line of the header, set against the window's edge as the design has it.
  (define room (max 60 (- (or (hash-try-get view "width") 100) 3)))
  (define (apart left right)
    (if (equal? right "")
        left
        (string-append left (vc-fh-spaces (max 2 (- room (string-length left) (string-length right)))) right)))
  (add! (apart (string-append (vc-review-ref view (vc-rf pull 0)) "  " (vc-rf pull 1) "   " (vc-rf pull 3)
                              (if (equal? (vc-rf pull 4) "true") " draft" "") " ")
               (if (equal? (hash-ref view "mode") "commit")
                   (string-append " commit " (number->string (+ 1 (hash-ref view "commit"))) " of " (number->string (length commits)) " ")
                   (string-append " " (vc-review-forge-name view) "  " (hash-ref view "host") "/" (hash-ref view "repo"))))
        (list "head"))
  (add! (apart (string-append (vc-rf pull 6) " → " (vc-rf pull 5) "  by " (vc-review-initial (vc-rf pull 2)) " " (vc-rf pull 2) "  "
                              (vc-review-plural (length file-records) "file" "files")
                              " · +" (number->string (sum-of 3)) " −" (number->string (sum-of 4)))
               (if (and (null? checks) (not merge))
                   ""
                   (string-append (vc-review-join (list (vc-review-checks-line checks) (vc-review-merge-word merge)))
                                  "   C  checks")))
        (list "head"))
  (when (and alt (not (equal? (hash-ref view "mode") "commit")))
    (add! (vc-review-alt-line view pull commits) (list "head")))
  (add! (string-append (if (hash-ref view "details") "▾" "▸") " details") (list "details"))
  (when (hash-ref view "details")
    (define body (filter (lambda (line) (not (equal? line ""))) (split-many (vc-rf pull 9) "\n")))
    (define reviewers (of-kind "reviewer"))
    (define labels (of-kind "label"))
    ;; The design's card: each thing said of the pull request beside its label.
    (define card
      (filter
       (lambda (row) (not (equal? (cadr row) "")))
       (list (list "Reviewers"
                   (string-join (map (lambda (reviewer)
                                       (string-append (vc-review-initial (vc-rf reviewer 0)) " " (vc-rf reviewer 0) " "
                                                      (vc-review-reviewer-mark (vc-rf reviewer 1)) " " (vc-rf reviewer 1)))
                                     reviewers)
                                "    "))
             (list "Labels" (string-join (map (lambda (label) (vc-rf label 0)) labels) "  "))
             (list "Checks" (vc-review-checks-line checks))
             (list "Merge" (if merge (vc-rf merge 1) "")))))
    (unless (null? card)
      (for-each (lambda (line) (add! line (list "details")))
                (vc-card-lines (map (lambda (row) (string-append (vc-pad-right (car row) 11) (cadr row))) card))))
    (unless (null? body)
      (add! "  Description" (list "details"))
      (for-each (lambda (line) (add! (string-append "    " (vc-review-clip line 110)) (list "details")))
                (if (> (length body) 6) (take body 6) body))
      (when (> (length body) 6) (add! "    …" (list "details"))))
    (add! (string-append "  Commits (" (number->string (length commits)) ")"
                         (cond
                           [(equal? since "none") ""]
                           [(equal? since "unknown") " · since your last review: unknown, its commit is not in the pull request"]
                           [else (string-append " · " (vc-review-count-word (string->number since) "since your last review"))]))
          (list "details"))
    (let loop ([left commits] [at 0])
      (unless (null? left)
        (add! (string-append "    " (vc-review-short (vc-rf (car left) 0) 7) " " (vc-rf (car left) 1) "  · " (vc-rf (car left) 2))
              (list "commit" at))
        (loop (cdr left) (+ at 1)))))
  (for-each (lambda (note) (add! (string-append "Note: " (vc-rf note 0)) (list "note")))
            (of-kind "note"))
  (unless (equal? (hash-ref view "notice") "")
    (add! (string-append "Note: " (hash-ref view "notice")) (list "note")))
  (add! "" (list "blank"))
  ;; The files, each with the "line" records after it.
  (define files
    (reverse
     (foldl (lambda (record found)
              (cond
                [(equal? (car record) "file") (cons (list record (list)) found)]
                [(and (equal? (car record) "line") (pair? found))
                 (cons (list (car (car found)) (cons record (cadr (car found)))) (cdr found))]
                [else found]))
            (list)
            records)))
  (define threads (filter (lambda (thread) (not (and (hash-ref view "hide") (equal? (vc-rf thread 7) "true"))))
                          (of-kind "thread")))
  (define all-threads (of-kind "thread"))
  (define pending (if alt (list) (hash-ref view "pending")))
  (define pending-comments (filter (lambda (record) (equal? (car record) "comment")) pending))
  (define pending-replies (filter (lambda (record) (equal? (car record) "reply")) pending))
  (define (replies-to thread)
    (filter (lambda (reply) (equal? (vc-rf reply 1) (vc-rf thread 0))) pending-replies))
  (define (add-block! block)
    (for-each (lambda (one) (add! (car one) (cadr one))) block))
  (define (by-path path)
    (filter (lambda (thread) (equal? (vc-rf thread 1) path)) threads))
  ;; What is said on the whole request and not on a line (GitLab's general discussions).
  (define general (filter (lambda (thread) (equal? (vc-rf thread 1) "")) threads))
  (unless (null? general)
    (add! "Discussion" (list "head"))
    (for-each (lambda (thread) (add-block! (vc-review-thread-lines view thread (replies-to thread) #f #f))) general)
    (add! "" (list "blank")))
  (let loop ([left files] [index 0])
    (unless (null? left)
      (define file (car (car left)))
      (define drawn (reverse (cadr (car left))))
      (define path (vc-rf file 0))
      (define count (length (filter (lambda (thread) (equal? (vc-rf thread 1) path)) all-threads)))
      (define folded (member path (hash-ref view "folded")))
      (add! (string-append (if folded "▸ " "▾ ")
                           (if (equal? (vc-rf file 1) "") "" (string-append (vc-rf file 1) " → "))
                           path "  " (if (equal? (vc-rf file 6) "viewed") "✓ viewed" "○ not viewed")
                           (if (> count 0) (string-append " · " (vc-review-plural count "thread" "threads")) ""))
            (list "file" index path))
      (unless folded
        (define mine (by-path path))
        (define my-pending
          (filter (lambda (comment) (equal? (vc-rf comment 1) path)) pending-comments))
        (define (comment-at comment)
          (vc-review-find-line (if (equal? (vc-rf file 5) "patch") drawn (list))
                               (vc-rf comment 3) (vc-rf comment 2)))
        ;; Outdated threads, and others on no line that is shown, are listed under the file.
        (for-each (lambda (thread)
                    (when (equal? (vc-rf thread 2) "")
                      (add-block! (vc-review-thread-lines view thread (replies-to thread) #f
                                                          (not (equal? (vc-rf thread 6) "true"))))))
                  mine)
        (for-each (lambda (comment)
                    (unless (comment-at comment) (add-block! (vc-review-pending-block comment #t))))
                  my-pending)
        ;; The blocks that go under a drawn line: (position block).
        (define placed
          (append
           (apply append
                  (map (lambda (thread)
                         (if (equal? (vc-rf thread 2) "")
                             (list)
                             (list (list (string->number (vc-rf thread 2))
                                         (vc-review-thread-lines view thread (replies-to thread)
                                                                 (vc-review-suggestion view thread) #f)))))
                       mine))
           (apply append
                  (map (lambda (comment)
                         (let ([at (comment-at comment)])
                           (if at (list (list at (vc-review-pending-block comment #f))) (list))))
                       my-pending))))
        (cond
          [(equal? (vc-rf file 5) "patch")
           (let emit ([left drawn] [k 0])
             (unless (null? left)
               (define line (car left))
               (define row (list "diff" index path (vc-rf line 2) (vc-rf line 3)))
               (if (equal? (vc-rf line 1) "") (add! (vc-rf line 0) row) (add! (vc-rf line 0) row (vc-rf line 1)))
               (for-each (lambda (one) (when (= (car one) k) (add-block! (cadr one)))) placed)
               (emit (cdr left) (+ k 1))))]
          [(equal? (vc-rf file 5) "left-out")
           (add! "  (left out: the review shows only so many lines of changes)" (list "note"))]
          [else (add! "  (no text changes to show: a binary file, or one too large)" (list "note"))]))
      (add! "" (list "blank"))
      (loop (cdr left) (+ index 1))))
  (define paths (map (lambda (file) (vc-rf (car file) 0)) files))
  (define lost (filter (lambda (thread) (not (or (equal? (vc-rf thread 1) "") (member (vc-rf thread 1) paths)))) threads))
  (unless (null? lost)
    (add! (string-append "Threads on files not shown (" (number->string (length lost)) ")") (list "head"))
    (for-each (lambda (thread)
                (add! (string-append "  " (vc-rf thread 1)) (list "thread" (vc-rf thread 0)))
                (add-block! (vc-review-thread-lines view thread (replies-to thread) #f #f)))
              lost))
  ;; What is pending for files and threads that are not there any more.
  (define stray-comments
    (filter (lambda (comment) (not (member (vc-rf comment 1) paths))) pending-comments))
  (define stray-replies
    (filter (lambda (reply) (null? (filter (lambda (thread) (equal? (vc-rf thread 0) (vc-rf reply 1))) all-threads)))
            pending-replies))
  (unless (and (null? stray-comments) (null? stray-replies))
    (add! (string-append "Pending, not on anything shown ("
                         (number->string (+ (length stray-comments) (length stray-replies))) ")")
          (list "head"))
    (for-each (lambda (comment)
                (add! (string-append "  " (vc-rf comment 1) ":" (vc-rf comment 2) " "
                                     (vc-review-clip (vc-rf comment 6) 80))
                      (list "pending" (vc-rf comment 0) "")))
              stray-comments)
    (for-each (lambda (reply)
                (add! (string-append "  reply: " (vc-review-clip (vc-rf reply 3) 80))
                      (list "pending" (vc-rf reply 0) "")))
              stray-replies))
  (list (string-join (reverse lines) "\n") (reverse rows) (reverse specs)))

(define (vc-review-pending-op! name op fields)
  (define view (hash-ref vc-reviews name))
  (forge-pending (hash-ref view "root") (hash-ref view "owner") (hash-ref view "name")
                 (hash-ref view "number") op fields))

;; The commits beside the changes of one of them: a panel to the left, newest first, with the one
;; shown marked. It stays when the whole pull request is shown again, marking "All changes".
(define vc-commits-pane-name "*vc-commits*")
;; The review whose commits the pane lists.
(define vc-commits-review "")
(define-major-mode "vc-commits-mode" "Commits"
  "The commits of a pull request, beside the changes of the one the review shows."
  (list))
(set-setting-for! (list 'mode 'vc-commits-mode) 'line-numbers 'off)
(display-rule! "vc-commits" (list "name" vc-commits-pane-name) (list "panel-left") (list 'columns 46) #f)

(define (vc-review-commits-text view)
  (define commits (vc-review-of-kind view "commit"))
  (define at (hash-ref view "commit"))
  (define whole (not (equal? (hash-ref view "mode") "commit")))
  (define n (length commits))
  (string-join
   (append
    (list (string-append "Commits in " (vc-review-number-word view) ", newest first")
          (string-append (if whole "▸ " "  ") "All changes (" (vc-review-plural n "commit" "commits") ")"))
    (let loop ([left (reverse commits)] [index (- n 1)] [out (list)])
      (if (null? left)
          (reverse out)
          (loop (cdr left) (- index 1)
                (cons (string-append (if (and (not whole) (= index at)) "▸ " "  ")
                                     (vc-review-short (vc-rf (car left) 0) 7) "  " (vc-review-clip (vc-rf (car left) 1) 36))
                      out))))
    (list "" "Comments made here land on the lines of" "the whole pull request, as the forge" "keeps them."))
   "\n"))

(define (vc-review-commits-draw! cx name)
  (define view (hash-ref vc-reviews name))
  (when (or (equal? (hash-ref view "mode") "commit") (buffer-id cx vc-commits-pane-name))
    (set! vc-commits-review name)
    (define text (vc-review-commits-text view))
    (%declare-mode-files! vc-commits-pane-name "vc-commits-mode")
    (if (buffer-id cx vc-commits-pane-name)
        (begin (undecorate! cx vc-commits-pane-name)
               (refresh-buffer-text-faced-at! cx vc-commits-pane-name text 0 (list)))
        (begin (set-buffer-text! cx vc-commits-pane-name text)
               (display-buffer cx vc-commits-pane-name)))))

(define (vc-review-draw! cx name)
  (vc-review-put! name "pending"
                  (with-handler
                   (lambda (failure)
                     (vc-review-put! name "notice" (string-append "The pending review cannot be read: " (vc-review-plain failure)))
                     (list))
                   (vc-review-records (vc-review-pending-op! name "load" (list)))))
  ;; The commits panel, when it is or will be there, takes columns from the review.
  (vc-review-put! name "width"
                  (- (or (window-width cx (current-window cx)) 100)
                     (if (or (equal? (hash-ref (hash-ref vc-reviews name) "mode") "commit") (buffer-id cx vc-commits-pane-name)) 62 0)))
  (define laid (vc-review-layout name))
  (define rows (cadr laid))
  (vc-review-put! name "rows" rows)
  (undecorate! cx name)
  (refresh-buffer-text-faced-at! cx name (car laid)
                                 (min (hash-ref (hash-ref vc-reviews name) "line") (- (length rows) 1))
                                 (caddr laid))
  (vc-review-commits-draw! cx name)
  (vc-review-submit-redraw! cx name))

(define (vc-review-read! cx name)
  (define view (hash-ref vc-reviews name))
  (define root (hash-ref view "root"))
  (define number (hash-ref view "number"))
  (define hosts (setting 'forge-hosts))
  (define base vc-forge-base)
  (start-task! cx "vc review" "vc-review-done"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name "failed" (to-string failure)))
                  (cons name (cons "ok" (forge-review root hosts base number)))))))

(define-command "vc-review-done" "vc"
  "Show the pull request a task has read, in the review buffer that asked."
  "M-x v c - r e v i e w - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (cond
      [(not (hash-try-get vc-reviews name)) #f]
      [(and (equal? (cadr data) "failed") (vc-review-signed-out? (caddr data)))
       (vc-review-signin! cx name (caddr data))]
      [(equal? (cadr data) "failed") (vc-review-failed! cx name (caddr data))]
      [else
       (vc-review-put! name "records" (vc-review-records (cddr data)))
       (when (hash-try-get (hash-ref vc-reviews name) "follow")
         (vc-review-put! name "follow" #f)
         (when (equal? (buffer-name cx) name) (vc-review-put! name "line" (vc-current-line cx))))
       (vc-review-put! name "mode" "whole")
       (vc-review-put! name "alt" #f)
       ;; A suggestion that is not there any more, or is resolved, leaves the batch.
       (vc-review-put! name "batch"
                       (filter (lambda (id) (vc-review-batchable? (hash-ref vc-reviews name) id))
                               (hash-ref (hash-ref vc-reviews name) "batch")))
       (vc-review-draw! cx name)])))

(define (vc-review-repo found) (string-append (list-ref found 2) "/" (list-ref found 3)))

;; The name of a review's buffer: *vc-diff: #7* (!7 on GitLab). While the pull request of a
;; branch is looked for its number is not known, and the repository stands in for it.
(define (vc-review-buffer-name found number)
  (string-append "*vc-diff: "
                 (if number
                     (string-append (if (equal? (list-ref found 0) "gitlab") "!" "#") (number->string number))
                     (vc-review-repo found))
                 "*"))

;; Shows a review's buffer at once, in the window the keys were pressed in: a task's
;; command may show a buffer but never takes the keyboard to it.
(define (vc-review-begin! cx root found number text)
  (define repo (vc-review-repo found))
  (define name (vc-review-buffer-name found number))
  (set! vc-reviews
        (hash-insert vc-reviews name
                     (hash "root" root "number" number "repo" repo "records" (list) "found" found
                           "rows" (list) "line" 0 "owner" (list-ref found 2) "name" (list-ref found 3)
                           "kind" (list-ref found 0) "host" (list-ref found 1)
                           "toggled" (list) "folded" (list) "hide" #f "details" #f
                           "pending" (list) "notice" ""
                           "mode" "whole" "alt" #f "want" "" "commit" 0 "batch" (list))))
  (%declare-mode-files! name "vc-review-mode")
  (undecorate! cx name)
  (set-buffer-text! cx name text)
  (display-buffer cx name)
  name)

;; The repository the cursor is in, and its forge, or #f after saying why not.
(define (vc-review-forge cx)
  (define view (vc-view (buffer-name cx)))
  (define start (if view (hash-ref view "root") (default-directory cx)))
  (define found (with-handler (lambda (failure) #f) (vc-root start)))
  (cond
    [(not found) (message! cx "Not in a repository") #f]
    [else
     (define forge (with-handler (lambda (failure) (to-string failure))
                                 (forge-of (car found) (setting 'forge-hosts))))
     (if (string? forge) (begin (message! cx forge) #f) (cons (car found) forge))]))

(define-command "vc-review" "vc"
  "Review the pull request of the current branch: its header, checks and commits, then each file's changes with the review threads on their lines. It asks the forge, with a token from gh or the keychain, in a task, and sends only reads. If there is no pull request, @ asks for a number."
  "R"
  (lambda (cx)
    (define found (vc-review-forge cx))
    (when found
      (define root (car found))
      (define name
        (vc-review-begin! cx root (cdr found) #f
                          (string-append "Looking for the pull request of "
                                         (if (equal? (list-ref (cdr found) 4) "") "this branch" (list-ref (cdr found) 4))
                                         "...\n")))
      (vc-review-find! cx name))))

;; Asks the forge, in a task, for the pull request of the branch.
(define (vc-review-find! cx name)
  (define root (hash-ref (hash-ref vc-reviews name) "root"))
  (define hosts (setting 'forge-hosts))
  (define base vc-forge-base)
  (start-task! cx "vc review find" "vc-review-found"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name "failed" (to-string failure)))
                  (list name "ok" (forge-pull-for-branch root hosts base))))))

(define-command "vc-review-found" "vc"
  "Read the pull request a task found for the branch, in the review buffer that asked."
  "M-x v c - r e v i e w - f o u n d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (cond
      [(not (hash-try-get vc-reviews name)) #f]
      [(and (equal? (cadr data) "failed") (vc-review-signed-out? (caddr data)))
       (vc-review-signin! cx name (caddr data))]
      [(equal? (cadr data) "failed")
       (set-buffer-text! cx name (string-append "Cannot find the pull request: " (caddr data) "\n"))]
      [(equal? (caddr data) "")
       (set-buffer-text! cx name "No open pull request for this branch: @ in the status buffer asks for a number\n")]
      [else
       ;; The buffer takes the pull request's number as its name, and the one that stood in
       ;; for it goes.
       (define view (hash-ref vc-reviews name))
       ;; A task's command shows a buffer beside the window in use and never takes the
       ;; keyboard to it, so the review opens beside the one that stood in for it.
       (define fresh
         (vc-review-begin! cx (hash-ref view "root") (hash-ref view "found")
                           (string->number (caddr data)) "Reading the pull request...\n"))
       (when (buffer-id cx name) (kill-buffer! cx (buffer-id cx name)))
       (vc-review-read! cx fresh)])))

(define-command "vc-review-number" "vc"
  "Review the pull request of a number, asked for."
  "@"
  (lambda (cx)
    (define found (vc-review-forge cx))
    (when found
      (set! vc-review-pending (hash "root" (car found)))
      (prompt-text! cx "Pull request number: " "vc-review-number-go" ""))))

(define-command "vc-review-number-go" "vc"
  "Open the review of the number that was asked for."
  "M-x v c - r e v i e w - n u m b e r - g o RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define number (and answer (string->number answer)))
    (define root (hash-try-get vc-review-pending "root"))
    (cond
      [(and root number (> number 0))
       (define found (forge-of root (setting 'forge-hosts)))
       (define name (vc-review-begin! cx root found number "Reading the pull request...\n"))
       (vc-review-read! cx name)]
      [else (message! cx "A pull request is given by its number")])))

(define (vc-review-view cx) (hash-try-get vc-reviews (buffer-name cx)))

(define-command "vc-review-refresh" "vc"
  "Read the pull request again, in a task, and draw it, keeping the line the cursor is on."
  "g"
  (lambda (cx)
    (define view (vc-review-view cx))
    (cond
      [view (vc-review-put! (buffer-name cx) "line" (vc-current-line cx))
            (vc-review-put! (buffer-name cx) "notice" "")
            (vc-review-read! cx (buffer-name cx))]
      [else (message! cx "Not a review")])))

;; The next or previous line that starts something (a file, a thread), going round at the
;; ends. A start is a row that satisfies the test and whose line above is not the same.
(define (vc-review-jump! cx forward start? what)
  (define view (vc-review-view cx))
  (define rows (if view (hash-ref view "rows") (list)))
  (define heads
    (let loop ([left rows] [at 0] [before #f] [found (list)])
      (cond [(null? left) (reverse found)]
            [(and (start? (car left)) (not (equal? (car left) before)))
             (loop (cdr left) (+ at 1) (car left) (cons at found))]
            [else (loop (cdr left) (+ at 1) (car left) found)])))
  (define here (vc-current-line cx))
  (define later (filter (lambda (at) (if forward (> at here) (< at here))) heads))
  (define target
    (cond
      [(null? heads) #f]
      [forward (if (null? later) (car heads) (car later))]
      [else (if (null? later) (car (reverse heads)) (car (reverse later)))]))
  (if target
      (let ([at (line-start cx target)]) (select! cx (list (list at at)) 0))
      (message! cx (string-append "No " what))))

(define (vc-review-file-row? row) (equal? (car row) "file"))
(define (vc-review-thread-row? row)
  (or (equal? (car row) "thread") (and (equal? (car row) "pending") (equal? (caddr row) ""))))

(define-command "vc-review-next-file" "vc" "Go to the next file's heading, going round at the end." "]"
  (lambda (cx) (vc-review-jump! cx #t vc-review-file-row? "files")))
(define-command "vc-review-previous-file" "vc" "Go to the previous file's heading, going round at the start." "["
  (lambda (cx) (vc-review-jump! cx #f vc-review-file-row? "files")))
(define-command "vc-review-next-thread" "vc" "Go to the next thread or pending comment, going round at the end. When one commit is shown, go to the next commit." "n"
  (lambda (cx)
    (if (vc-review-commit-mode? cx)
        (vc-review-show-commit! cx (+ 1 (hash-ref (vc-review-view cx) "commit")))
        (vc-review-jump! cx #t vc-review-thread-row? "threads"))))
(define-command "vc-review-previous-thread" "vc" "Go to the previous thread or pending comment, going round at the start. When one commit is shown, go to the previous commit." "p"
  (lambda (cx)
    (if (vc-review-commit-mode? cx)
        (vc-review-show-commit! cx (- (hash-ref (vc-review-view cx) "commit") 1))
        (vc-review-jump! cx #f vc-review-thread-row? "threads"))))

;; Opens what is at point if it is shut, and shuts it if it is open: a file's changes, a
;; thread (a resolved one is shut until it is opened), the details of the pull request.
(define (vc-review-flip! cx key id)
  (define name (buffer-name cx))
  (define view (hash-ref vc-reviews name))
  (define now (hash-ref view key))
  (vc-review-put! name key (if (member id now) (filter (lambda (one) (not (equal? one id))) now) (cons id now)))
  (vc-review-put! name "line" (vc-current-line cx))
  (vc-review-draw! cx name))

(define-command "vc-review-open" "vc"
  "Open or shut what is at point: the changes of a file, a thread, or the details of the pull request."
  "RET"
  (lambda (cx)
    (define view (vc-review-ready cx))
    (define rows (and view (hash-ref view "rows")))
    (define line (vc-current-line cx))
    (define row (and view (< line (length rows)) (list-ref rows line)))
    (cond
      [(not view) (void)]
      [(not row) (message! cx "Nothing here to open")]
      [(equal? (car row) "file") (vc-review-flip! cx "folded" (list-ref row 2))]
      [(equal? (car row) "commit") (vc-review-show-commit! cx (cadr row))]
      [(equal? (car row) "details")
       (vc-review-put! (buffer-name cx) "details" (not (hash-ref view "details")))
       (vc-review-put! (buffer-name cx) "line" (min line (- (length rows) 1)))
       (vc-review-draw! cx (buffer-name cx))]
      [(vc-review-at cx "thread")
       (if (equal? (car row) "diff")
           (message! cx "RET opens a thread, a file or the details: this is a line of changes")
           (vc-review-flip! cx "toggled" (vc-review-at cx "thread")))]
      [else (message! cx "RET opens a thread, a file or the details")])))

(define-command "vc-review-hide-resolved" "vc"
  "Hide the threads that are resolved, or show them again."
  "h"
  (lambda (cx)
    (define view (vc-review-ready cx))
    (when view
      (define name (buffer-name cx))
      (vc-review-put! name "hide" (not (hash-ref view "hide")))
      (vc-review-put! name "line" (vc-current-line cx))
      (vc-review-draw! cx name)
      (message! cx (if (hash-ref view "hide") "Resolved threads are shown" "Resolved threads are hidden")))))

(define-command "vc-review-browse" "vc"
  "Open the pull request on its forge's page, in Vyne's browser or the system's, as you choose."
  "o"
  (lambda (cx)
    (define view (vc-review-ready cx))
    (when view
      (define pull (car (filter (lambda (record) (equal? (car record) "pull")) (hash-ref view "records"))))
      (with-handler (lambda (failure) (message! cx "The forge gave no address to open"))
                    (open-link! cx (vc-rf pull 8))))))

;;; Writing a review (R1b)

;; Nothing here reaches the forge but by a key the user pressed for it: comments and
;; replies are written into a pending review, a file in the git directory that survives a
;; restart (pending.rs), and only submitting it, resolving a thread and marking a file
;; viewed send anything. Those run in a task, and the token stays in Rust.
(define-major-mode "vc-review-compose-mode" "Review comment"
  "Write a comment, a reply or a summary. C-c C-c adds it to your pending review, C-c C-k cancels and keeps the text."
  (list "REVIEW_EDITMSG"))

;; What is being written: the review buffer it is for, its kind (comment, reply or
;; submit) and what the kind needs.
(define vc-review-compose-state (hash))

(define (vc-review-notice! cx name text)
  (vc-review-put! name "notice" text)
  (when (vc-review-draw-ready? name) (vc-review-draw! cx name)))

(define (vc-review-draw-ready? name)
  (and (hash-try-get vc-reviews name) (pair? (hash-ref (hash-ref vc-reviews name) "records"))))

(define (vc-review-head name)
  (define pull (filter (lambda (record) (equal? (car record) "pull")) (hash-ref (hash-ref vc-reviews name) "records")))
  (if (null? pull) "" (vc-rf (car pull) 7)))

;; The base and start of the diff, which GitLab places a comment against.
(define (vc-review-shas name)
  (define pull (filter (lambda (record) (equal? (car record) "pull")) (hash-ref (hash-ref vc-reviews name) "records")))
  (if (null? pull) (list "" "") (list (vc-rf (car pull) 12) (vc-rf (car pull) 13))))

(define (vc-review-gitlab? view) (equal? (hash-ref view "kind") "gitlab"))

;; Forgejo and Gitea share one API, which has no resolving and no viewed files.
(define (vc-review-forgejo? view) (member (hash-ref view "kind") (list "forgejo" "gitea")))

(define (vc-review-forge-name view)
  (define kind (hash-ref view "kind"))
  (cond [(equal? kind "gitlab") "GitLab"] [(equal? kind "forgejo") "Forgejo"] [(equal? kind "gitea") "Gitea"] [else "GitHub"]))

;; What a way of submitting does on this forge.
(define (vc-review-event-words view event)
  (cond
    [(equal? event "comment") "comment"]
    [(equal? event "approve") "approve"]
    [(vc-review-gitlab? view) "request changes (GitLab: a note, and your approval removed)"]
    [else "request changes"]))

;; The id of the thing of a kind ("thread" or "pending") the cursor is on: the row itself,
;; or on a changed line the first one drawn right under it. A pending reply is on its thread
;; as well. Rows that are not threads end the looking.
(define (vc-review-at cx kind)
  (define view (vc-review-view cx))
  (define rows (hash-ref view "rows"))
  (define line (vc-current-line cx))
  (define (id-of row)
    (cond
      [(equal? (car row) kind) (cadr row)]
      [(and (equal? kind "thread") (equal? (car row) "pending") (not (equal? (caddr row) ""))) (caddr row)]
      [else #f]))
  (define row (and (< line (length rows)) (list-ref rows line)))
  (cond
    [(not row) #f]
    [(id-of row) (id-of row)]
    [(equal? (car row) "diff")
     (let loop ([left (if (< (+ line 1) (length rows)) (list-tail rows (+ line 1)) (list))])
       (cond
         [(null? left) #f]
         [(not (member (car (car left)) (list "thread" "pending"))) #f]
         [(id-of (car left)) (id-of (car left))]
         [else (loop (cdr left))]))]
    [else #f]))

(define (vc-review-thread-named view id)
  (define found
    (filter (lambda (record) (and (equal? (car record) "thread") (equal? (vc-rf record 0) id)))
            (hash-ref view "records")))
  (and (pair? found) (car found)))

(define (vc-review-ready cx)
  (define view (vc-review-view cx))
  (cond
    [(not view) (message! cx "Not a review") #f]
    [(null? (hash-ref view "records")) (message! cx "Wait for the pull request to be read") #f]
    [else view]))

;; The text of a composer that was cancelled, with the place it was for: it comes back when
;; a composer is opened for the same place, also after a restart (the forge store's drafts).
(define vc-review-kept (hash))

(define (vc-review-draft-key name key) (string-append "review " (to-string name) " " key))
(define (vc-review-draft cx name key)
  (with-handler (lambda (failure) "")
                (forge-draft (hash-ref (hash-ref vc-reviews name) "root") (vc-review-draft-key name key))))
(define (vc-review-draft! cx name key text)
  (with-handler (lambda (failure) #f)
                (forge-draft! (hash-ref (hash-ref vc-reviews name) "root") (vc-review-draft-key name key) text)))

(define (vc-review-compose! cx kind data heading initial)
  (vc-review-compose-in! cx (buffer-name cx) kind data heading initial))

(define (vc-review-compose-in! cx name kind data heading initial)
  (define key (string-append kind " " (to-string data)))
  (define existing (buffer-id cx "REVIEW_EDITMSG"))
  (when existing (discard-buffer! cx existing (buffer-version cx existing)))
  (define persisted (vc-review-draft cx name key))
  (define text
    (cond [(equal? (hash-try-get vc-review-kept "key") key) (hash-ref vc-review-kept "text")]
          [(not (equal? persisted "")) persisted]
          [else initial]))
  (define path
    (vc-git-write-message
     (hash-ref (hash-ref vc-reviews name) "root") "REVIEW_EDITMSG"
     (string-append heading "\n# Lines starting with # are left out. C-c C-c adds this to your pending review, C-c C-k cancels and keeps the text.\n\n"
                    text (if (or (equal? text "") (ends-with? text "\n")) "" "\n"))))
  (set! vc-review-compose-state (hash "review" name "kind" kind "data" data "key" key))
  (open-file! cx path))

;; The composer opens with the cursor on the first line of the text, under its heading.
(add-hook! "file-opened-hook" "vc-review-compose"
  (lambda (cx)
    (when (equal? (buffer-name cx) "REVIEW_EDITMSG")
      (define id (buffer-id cx "REVIEW_EDITMSG"))
      (define lines (split-many (buffer-substring-of cx id 0 (buffer-size-of cx id)) "\n"))
      (define row
        (let loop ([left lines] [k 0])
          (cond [(null? left) k]
                [(starts-with? (car left) "#") (loop (cdr left) (+ k 1))]
                [else (+ k (if (equal? (car left) "") 1 0))])))
      (define at (line-start cx row))
      (select! cx (list (list at at)) 0))))

;; The pull request's number as the forge writes it: #7, or !7 on GitLab.
(define (vc-review-number-word view)
  (vc-review-ref view (number->string (hash-ref view "number"))))

(define (vc-review-goes-into view)
  (string-append " · goes into your pending review on " (vc-review-number-word view)))

(define (vc-review-compose-text cx)
  (define id (buffer-id cx "REVIEW_EDITMSG"))
  (and id
       (trim (string-join
              ;; Lines that start with # are left out, but not in a fenced block: a
              ;; suggestion is code, and code has such lines.
              (let loop ([left (split-many (buffer-substring-of cx id 0 (buffer-size-of cx id)) "\n")]
                         [inside #f] [kept (list)])
                (cond
                  [(null? left) (reverse kept)]
                  [(and (not inside) (starts-with? (car left) "#")) (loop (cdr left) inside kept)]
                  [else
                   (define fence (let ([line (trim (car left))]) (or (starts-with? line "```") (starts-with? line "~~~"))))
                   (loop (cdr left) (if fence (not inside) inside) (cons (car left) kept))]))
              "\n"))))

(define (vc-review-compose-close! cx)
  (define id (buffer-id cx "REVIEW_EDITMSG"))
  (define name (hash-try-get vc-review-compose-state "review"))
  (when id (discard-buffer! cx id (buffer-version cx id)))
  (set! vc-review-compose-state (hash))
  (when (and name (buffer-id cx name)) (display-buffer cx name)))

;; The rows a key acts on: the first and last, from the line of the cursor, or from the
;; region's first row to its last.
(define (vc-review-span cx view)
  (define rows (hash-ref view "rows"))
  (define region (and (mark-active? cx) (%region cx)))
  (define from (if region (line-at cx (car (car region))) (vc-current-line cx)))
  (list from
        (if region
            (min (line-at cx (max (car (car region)) (- (cadr (car region)) 1))) (- (length rows) 1))
            from)))

;; The changed lines among the rows from one to another, skipping the threads and pending
;; comments between them, or #f if there is no changed line or a row of anything else.
(define (vc-review-diff-rows rows from to)
  (define chosen (take (drop rows from) (+ 1 (- to from))))
  (define diffs (filter (lambda (row) (equal? (car row) "diff")) chosen))
  (and (pair? diffs)
       (null? (filter (lambda (row) (not (member (car row) (list "diff" "thread" "pending")))) chosen))
       diffs))

;; The rows a comment is on: from the line of the cursor, or of the region's first row, to
;; its last. They must be changes of one file.
(define-command "vc-review-comment" "vc"
  "Comment on the line of the changes at point, or on the lines of the region, in a buffer: C-c C-c adds the comment to your pending review, which sends nothing."
  "c"
  (lambda (cx)
    (define view (vc-review-whole cx "A comment"))
    (when view
      (define rows (hash-ref view "rows"))
      (define span (vc-review-span cx view))
      (define from (car span))
      (define to (cadr span))
      (define diffs (vc-review-diff-rows rows from to))
      (define first (and diffs (car diffs)))
      (define last (and diffs (car (reverse diffs))))
      (cond
        [(not (and diffs (equal? (list-ref first 2) (list-ref last 2))))
         (message! cx "A comment goes on a line of one file's changes, not on a thread: r replies to one")]
        [else
         (define anchor
           (with-handler (lambda (failure) (to-string failure))
                         (forge-anchor (list-ref first 3) (list-ref first 4) (list-ref last 3) (list-ref last 4))))
         (cond
           [(string? anchor) (message! cx anchor)]
           [else
            (define path (list-ref first 2))
            (vc-review-put! (buffer-name cx) "line" (vc-current-line cx))
            (set-mark-active! cx #f)
            (vc-review-compose!
             cx "comment" (cons path anchor)
             (string-append "# New comment · " path " " (vc-review-lines-word (caddr anchor) (car anchor))
                            (if (equal? (cadr anchor) "RIGHT") "" " of the old text")
                            (vc-review-goes-into view))
             "")])]))))

;; A suggestion: a comment whose text begins with the proposed code in the forge's fence.
;; GitHub's fence is suggestion; GitLab's names the lines as suggestion:-N+0, N lines above
;; the line the comment is on (the last of the range); Forgejo and Gitea apply nothing, so
;; they get GitHub's fence, which they show as code.
(define (vc-review-fence-info view first last)
  (if (vc-review-gitlab? view)
      (string-append "suggestion:-" (number->string (- last first)) "+0")
      "suggestion"))

(define (vc-review-suggest-note view)
  (cond
    [(vc-review-gitlab? view) "GitLab shows it with an Apply suggestion button; -N+0 counts the lines above the one it is on."]
    [(vc-review-forgejo? view) (string-append (vc-review-forge-name view) " cannot apply suggestions: this shows there as a block of code.")]
    [else "GitHub shows it with an Apply suggestion button."]))

(define-command "vc-review-suggest" "vc"
  "Suggest a change to the line at point, or to the lines of the region, in a buffer: the lines come in a suggestion fence for you to edit into the code you propose, and C-c C-c adds it to your pending review as a comment, which sends nothing. Only added and unchanged lines can be suggested on."
  "S"
  (lambda (cx)
    (define view (vc-review-whole cx "A suggestion"))
    (when view
      (define rows (hash-ref view "rows"))
      (define span (vc-review-span cx view))
      (define chosen (vc-review-diff-rows rows (car span) (cadr span)))
      (define top (and chosen (car chosen)))
      (define bottom (and chosen (car (reverse chosen))))
      (define path (and chosen (list-ref top 2)))
      (cond
        [(not path) (message! cx "A suggestion goes on added or unchanged lines of a file's changes, not on a heading or a thread")]
        [(pair? (filter (lambda (row)
                          (not (and (equal? (list-ref row 2) path)
                                    (not (equal? (list-ref row 4) "")))))
                        chosen))
         (message! cx "A suggestion goes on added or unchanged lines of one file: not on removed lines, headings or notes")]
        [else
         (define start (string->number (list-ref top 4)))
         (define end (string->number (list-ref bottom 4)))
         (define text (vc-review-new-lines view path start end))
         (define anchor
           (with-handler (lambda (failure) (to-string failure))
                         (forge-anchor (list-ref top 3) (list-ref top 4) (list-ref bottom 3) (list-ref bottom 4))))
         (cond
           [(not text) (message! cx "Those lines are not among the lines the review shows")]
           [(string? anchor) (message! cx anchor)]
           [else
            (vc-review-put! (buffer-name cx) "line" (vc-current-line cx))
            (set-mark-active! cx #f)
            (vc-review-compose!
             cx "comment" (cons path anchor)
             (string-append "# Suggestion · " path " "
                            (vc-review-lines-word (number->string start) (number->string end))
                            (vc-review-goes-into view)
                            "\n# Edit the code in the fence into what you propose, and keep the fence. "
                            (vc-review-suggest-note view)
                            " Nothing is sent until you submit the review.")
             (string-append "```" (vc-review-fence-info view start end) "\n" text "```"))])]))))

;; Applying suggestions: local only. The files of the working tree are edited by Rust (the
;; checks are there: vc-apply-suggestions), staged, and G4's commit message is opened with a
;; message made of who suggested what, for the user to commit as any commit. Nothing is
;; pushed and nothing goes to the forge.
(define (vc-review-suggestion-word suggestion)
  (define first (cadr suggestion))
  (define last (caddr suggestion))
  (string-append (car suggestion) ", "
                 (if (= first last)
                     (string-append "line " (number->string first))
                     (string-append "lines " (number->string first) "-" (number->string last)))))

(define (vc-review-apply-message suggestions)
  (string-append
   "Apply suggestions from code review\n\nSuggested by:\n"
   (string-join (map (lambda (suggestion)
                       (string-append "- " (if (equal? (list-ref suggestion 4) "") "someone" (list-ref suggestion 4))
                                      ": " (vc-review-suggestion-word suggestion)))
                     suggestions)
                "\n")
   "\n# Applied from the review of the pull request, in your working tree and staged. Lines starting with # are left out.\n"))

;; Opens G4's commit message with a text, as a commit made from the status buffer is opened.
(define (vc-review-commit-open! cx name root text)
  (define existing (buffer-id cx "COMMIT_EDITMSG"))
  (when existing (discard-buffer! cx existing (buffer-version cx existing)))
  (define path (vc-git-write-message root "COMMIT_EDITMSG" text))
  (vc-commit-set! (list "root" root "status" name "kind" "create" "args" (list) "extra" (list) "back" -1))
  (set-buffer-text! cx "*vc-diff: staged*" (vc-staged-text root))
  (display-buffer cx "*vc-diff: staged*")
  (open-file! cx path))

;; The buffers that show a changed file are read again if they hold nothing unsaved; the
;; names of those that do are returned.
(define (vc-review-refresh-buffers! cx root paths)
  (define full (map (lambda (path) (vc-join root path)) paths))
  (let loop ([names (buffer-names cx)] [unsaved (list)])
    (if (null? names)
        (reverse unsaved)
        (let* ([id (buffer-id cx (car names))]
               [file (and id (buffer-file cx id))])
          (cond
            [(not (and file (member file full))) (loop (cdr names) unsaved)]
            [(buffer-modified? cx id) (loop (cdr names) (cons (car names) unsaved))]
            [else (revert-buffer-by-id! cx id) (loop (cdr names) unsaved)])))))

(define (vc-review-apply! cx view threads none-message)
  (define name (buffer-name cx))
  (define root (hash-ref view "root"))
  (define suggestions
    (filter (lambda (suggestion) suggestion) (map (lambda (thread) (vc-review-suggestion view thread)) threads)))
  (define items
    (map (lambda (suggestion)
           (list (car suggestion) (number->string (cadr suggestion)) (number->string (caddr suggestion))
                 (cadddr suggestion)
                 (vc-review-new-lines view (car suggestion) (cadr suggestion) (caddr suggestion))))
         suggestions))
  (define unshown (filter (lambda (item) (not (list-ref item 4))) items))
  (define existing (buffer-id cx "COMMIT_EDITMSG"))
  (cond
    [(null? suggestions) (message! cx none-message)]
    [(pair? unshown)
     (message! cx (string-append (car (car unshown)) " lines " (cadr (car unshown)) "-" (caddr (car unshown))
                                 " are not among the lines the review shows: nothing applied"))]
    [(and existing (buffer-modified? cx existing))
     (message! cx "A commit message is being written and not saved: finish it (C-c C-c) or give it up first. Nothing applied")]
    [else
     (define done
       (with-handler (lambda (failure) (string-append "Not applied: " (vc-review-plain failure)))
                     (vc-apply-suggestions root (vc-review-head name) items)))
     (cond
       [(string? done) (message! cx done)]
       [else
        (define staged
          (with-handler (lambda (failure) (string-append "Applied, but not staged: " (vc-review-plain failure)))
                        (begin (vc-git-stage-files root done) #f)))
        (define unsaved (vc-review-refresh-buffers! cx root done))
        (vc-review-commit-open! cx name root (vc-review-apply-message suggestions))
        (message! cx (string-append
                      "Applied " (number->string (length suggestions)) (if (= (length suggestions) 1) " suggestion" " suggestions")
                      " to " (number->string (length done)) (if (= (length done) 1) " file" " files")
                      (if staged (string-append ". " staged) " and staged them")
                      ": C-c C-c commits, and nothing is sent or pushed"
                      (if (null? unsaved) "" (string-append ". Unsaved text in " (string-join unsaved ", ") " is not changed"))))
        #t])]))

(define-command "vc-review-apply" "vc"
  "Apply the suggestion of the thread at point to the files of your working tree, stage it and open the commit message for it. It is refused, before any file is touched, unless HEAD is the pull request's head, the file has no changes of yours and still holds the lines the review shows. Nothing is pushed or sent to the forge."
  "a"
  (lambda (cx)
    (define view (vc-review-whole cx "Applying a suggestion"))
    (define id (and view (vc-review-at cx "thread")))
    (define thread (and id (vc-review-thread-named view id)))
    (cond
      [(not view) (void)]
      [(not thread) (message! cx "No thread here")]
      [else
       (vc-review-apply! cx view (list thread)
                         "This thread has no suggestion to apply: it must be on lines of the new text, not outdated, with a suggestion block in a comment")])))

(define-command "vc-review-apply-all" "vc"
  "Apply every suggestion of the threads that are open and not outdated, or of those on the lines of the region, as vc-review-apply does, in one commit message."
  "A"
  (lambda (cx)
    (define view (vc-review-ready cx))
    (when (and view (not (equal? (hash-ref view "mode") "whole")))
      (vc-review-whole-again! cx (buffer-name cx)))
    (when (and view (equal? (hash-ref view "mode") "whole"))
      (define span (and (mark-active? cx) (vc-review-span cx view)))
      (define inside
        (if span
            (map cadr (filter (lambda (row) (equal? (car row) "thread"))
                              (take (drop (hash-ref view "rows") (car span)) (+ 1 (- (cadr span) (car span))))))
            #f))
      (define threads
        (filter (lambda (record)
                  (and (equal? (car record) "thread")
                       (not (equal? (vc-rf record 7) "true"))
                       (or (not inside) (member (vc-rf record 0) inside))))
                (hash-ref view "records")))
      (set-mark-active! cx #f)
      (vc-review-apply! cx view threads
                        (if span "No open suggestion in the region" "No open suggestion in this review")))))

(define-command "vc-review-reply" "vc"
  "Reply to the thread at point, in a buffer: C-c C-c adds the reply to your pending review, which sends nothing."
  "r"
  (lambda (cx)
    (define view (vc-review-ready cx))
    (define id (and view (vc-review-at cx "thread")))
    (define thread (and id (vc-review-thread-named view id)))
    (cond
      [(not view) (void)]
      [(not thread) (message! cx "No thread here")]
      [(member (vc-rf thread 8) (list "" "0")) (message! cx "The forge did not name this thread's first comment, so it cannot be replied to")]
      [else
       (vc-review-put! (buffer-name cx) "line" (vc-current-line cx))
       (vc-review-compose!
        cx "reply" (list id (vc-rf thread 8))
        (string-append "# Reply to " (vc-rf thread 9) " on " (vc-rf thread 1)
                       (if (equal? (vc-rf thread 3) "") "" (string-append " line " (vc-rf thread 3)))
                       (vc-review-goes-into view) "\n# " (vc-review-clip (vc-rf thread 10) 60))
        "")])))

;; "2 comments and 1 reply" of what is pending.
(define (vc-review-counts view)
  (define pending (hash-ref view "pending"))
  (define comments (length (filter (lambda (record) (equal? (car record) "comment")) pending)))
  (define replies (length (filter (lambda (record) (equal? (car record) "reply")) pending)))
  (string-append (vc-review-plural comments "comment" "comments") " and "
                 (vc-review-plural replies "reply" "replies")))

;; How many comments and replies are pending.
(define (vc-review-pending-count view)
  (length (filter (lambda (record) (member (car record) (list "comment" "reply"))) (hash-ref view "pending"))))

;; The summary written for the submission, kept in the pending review.
(define (vc-review-summary view)
  (define found (filter (lambda (record) (equal? (car record) "pending")) (hash-ref view "pending")))
  (if (null? found) "" (vc-rf (car found) 1)))

;;; Submitting (D2a)

;; The screen that sends the review, a buffer of its own: what is going, and the keys that
;; send it. Nothing is sent but by c, a, x or u in it.
(define-major-mode "vc-review-submit-mode" "Submit review"
  "Look over your pending review and send it: c as a comment, a as an approval, x as a request for changes (u on GitLab, which unapproves), e writes the summary, RET goes to a pending comment and k drops it. C-g keeps it all pending and closes this."
  (list))

;; Submit buffer name to the review buffer's.
(define vc-review-submits (hash))

(define (vc-review-submit-name view)
  (string-append "*vc-review: " (vc-review-number-word view) "*"))

(define (vc-review-brief-checks view)
  (define checks (filter (lambda (record) (equal? (car record) "check")) (hash-ref view "records")))
  (define label (if (vc-review-gitlab? view) "pipeline" "checks"))
  (cond
    [(null? checks) (string-append label ": none")]
    [else
     (define failed (filter (lambda (check) (member (vc-rf check 1) (list "failure" "timed_out" "cancelled" "action_required" "startup_failure"))) checks))
     (define waiting (filter (lambda (check) (not (member (vc-rf check 1) (list "failure" "timed_out" "cancelled" "action_required" "startup_failure" "success" "neutral" "skipped" "stale")))) checks))
     (string-append label ": "
                    (cond
                      [(pair? failed) (string-append "✗ " (number->string (length failed)) " failed")]
                      [(pair? waiting) (string-append "● " (number->string (length waiting)) " running")]
                      [else "✓ all passed"]))]))

(define (vc-review-submit-layout view)
  (define pull (car (filter (lambda (record) (equal? (car record) "pull")) (hash-ref view "records"))))
  (define files (filter (lambda (record) (equal? (car record) "file")) (hash-ref view "records")))
  (define viewed (filter (lambda (file) (equal? (vc-rf file 6) "viewed")) files))
  (define counts (vc-review-thread-counts view))
  (define comments (filter (lambda (record) (member (car record) (list "comment" "reply"))) (hash-ref view "pending")))
  (define forge (vc-review-forge-name view))
  (define lines (list))
  (define rows (list))
  (define (add! line row) (set! lines (cons line lines)) (set! rows (cons row rows)))
  (define (pad label) (vc-pad label 15))
  (add! (string-append (pad "Forge:") forge " " (hash-ref view "host") "/" (hash-ref view "repo")) (list "plain"))
  (add! (string-append (pad (if (vc-review-gitlab? view) "Merge request:" "Pull request:"))
                       (vc-review-number-word view) "  " (vc-rf pull 1))
        (list "plain"))
  (add! (string-append (pad "Branch:") (vc-rf pull 6) " → " (vc-rf pull 5)) (list "plain"))
  (add! (string-append (pad "") (vc-review-short (vc-rf pull 7) 7) " · " (vc-review-brief-checks view)) (list "plain"))
  (add! (string-append (pad "Pending:")
                       (if (null? comments)
                           "nothing yet"
                           (string-append (vc-review-counts view) " in your "
                                          (if (vc-review-gitlab? view) "draft" "pending")
                                          " review, not yet seen by others")))
        (list "plain"))
  (add! (string-append (pad "Viewed:") (number->string (length viewed)) " of " (vc-review-plural (length files) "file" "files")) (list "plain"))
  (add! (string-append (pad "Threads:") (number->string (car counts)) " open · " (number->string (cadr counts))
                       " resolved · " (number->string (caddr counts)) " outdated")
        (list "plain"))
  (add! "" (list "blank"))
  (add! (string-append "▾ Pending comments (" (number->string (length comments)) ")") (list "plain"))
  (for-each
   (lambda (record)
     (define reply? (equal? (car record) "reply"))
     (add! (string-append "  "
                          (if reply?
                              "reply"
                              (string-append (vc-base-name (vc-rf record 1)) ":"
                                             (if (equal? (vc-rf record 4) "") (vc-rf record 2)
                                                 (string-append (vc-rf record 4) "–" (vc-rf record 2)))))
                          "  " (vc-review-clip (if reply? (vc-rf record 3) (vc-rf record 6)) 70))
           (list "pending" (vc-rf record 0))))
   comments)
  (when (null? comments)
    (add! "  none yet: c on a line of the diff adds one" (list "plain")))
  (add! "" (list "blank"))
  (add! (string-append "▾ Files (" (number->string (length viewed)) "/" (number->string (length files)) " viewed)") (list "plain"))
  (let loop ([left files] [shown 0])
    (unless (null? left)
      (if (>= shown 30)
          (add! (string-append "  … and " (vc-review-plural (length left) "more file" "more files")) (list "plain"))
          (begin
            (add! (string-append "  " (if (equal? (vc-rf (car left) 6) "viewed") "✓ " "○ ") (vc-rf (car left) 0)) (list "plain"))
            (loop (cdr left) (+ shown 1))))))
  (add! "" (list "blank"))
  (add! "▾ Summary message" (list "summary"))
  (define summary (filter (lambda (line) (not (equal? line ""))) (split-many (vc-review-summary view) "\n")))
  (if (null? summary)
      (add! "  none yet: e writes it" (list "summary"))
      (for-each (lambda (line) (add! (string-append "  " (vc-review-clip line 110)) (list "summary")))
                (if (> (length summary) 8) (take summary 8) summary)))
  (add! "" (list "blank"))
  (add! (if (vc-review-gitlab? view)
            "Sent to GitLab only when you choose c, a or u. GitLab has no \"request changes\": unapprove and say why. A draft is kept if sending fails."
            (string-append "Sent to " forge " only when you choose c, a or x. A draft is kept if sending fails."))
        (list "plain"))
  (list (string-join (reverse lines) "\n") (reverse rows)))

;; Draws the submit screen of a review, in a buffer of its own, and shows it if asked.
(define (vc-review-submit-draw! cx name show)
  (define view (hash-ref vc-reviews name))
  (define buffer (vc-review-submit-name view))
  (define laid (vc-review-submit-layout view))
  (set! vc-review-submits (hash-insert vc-review-submits buffer name))
  (vc-review-put! name "submit-rows" (cadr laid))
  (%declare-mode-files! buffer "vc-review-submit-mode")
  (set-buffer-text! cx buffer (car laid))
  (when show (display-buffer cx buffer)))

;; After the review is drawn again, its submit screen is too, if it is there.
(define (vc-review-submit-redraw! cx name)
  (define view (hash-ref vc-reviews name))
  (when (and (hash-try-get view "submit-rows") (buffer-id cx (vc-review-submit-name view)))
    (vc-review-submit-draw! cx name #f)))

(define (vc-review-submit-close! cx)
  (define name (hash-try-get vc-review-submits (buffer-name cx)))
  (define buffer (buffer-name cx))
  (when (and name (hash-try-get vc-reviews name))
    (vc-review-put! name "submit-rows" #f))
  (kill-buffer! cx (buffer-id cx buffer))
  (when (and name (buffer-id cx name)) (display-buffer cx name)))

(define-command "vc-review-submit" "vc"
  "Open the screen that sends your pending review as a comment, an approval or a request for changes: what is going, and the keys that send it. Nothing is sent until you choose one there."
  "M-x v c - r e v i e w - s u b m i t RET"
  (lambda (cx)
    (define view (vc-review-ready cx))
    (when view
      (vc-review-put! (buffer-name cx) "line" (vc-current-line cx))
      (vc-review-submit-draw! cx (buffer-name cx) #t))))

;; The review a submit screen is of, and its view, or #f after saying why not.
(define (vc-review-submit-view cx)
  (define name (hash-try-get vc-review-submits (buffer-name cx)))
  (define view (and name (hash-try-get vc-reviews name)))
  (if view view (begin (message! cx "Not a submit screen") #f)))

(define (vc-review-send! cx event)
  (define view (vc-review-submit-view cx))
  (when view
    (define name (hash-ref vc-review-submits (buffer-name cx)))
    (cond
      [(and (equal? event "request-changes") (vc-review-gitlab? view) (equal? (trim (vc-review-summary view)) ""))
       (message! cx "GitLab has no request-changes state: this posts the summary as a note, so write one first (e)")]
      [else
       (vc-review-submit-close! cx)
       (vc-review-submit-run! cx name event)])))

(define-command "vc-review-send-comment" "vc"
  "Send your pending review to the forge as a comment, with the summary if you wrote one."
  "c"
  (lambda (cx) (vc-review-send! cx "comment")))
(define-command "vc-review-send-approve" "vc"
  "Send your pending review to the forge with your approval, with the summary if you wrote one."
  "a"
  (lambda (cx) (vc-review-send! cx "approve")))
(define-command "vc-review-send-request-changes" "vc"
  "Send your pending review to the forge as a request for changes. GitLab has none: use u there."
  "x"
  (lambda (cx)
    (define view (vc-review-submit-view cx))
    (cond
      [(not view) (void)]
      [(vc-review-gitlab? view) (message! cx "GitLab has no request changes: u unapproves, and the summary says why")]
      [else (vc-review-send! cx "request-changes")])))
(define-command "vc-review-send-unapprove" "vc"
  "On GitLab, send the summary as a note and remove your approval, which is as near to requesting changes as GitLab goes."
  "u"
  (lambda (cx)
    (define view (vc-review-submit-view cx))
    (cond
      [(not view) (void)]
      [(not (vc-review-gitlab? view)) (message! cx "Unapproving is GitLab's: x requests changes here")]
      [else (vc-review-send! cx "request-changes")])))

(define-command "vc-review-submit-close" "vc"
  "Close the submit screen, keeping everything pending and sending nothing."
  "C-g"
  (lambda (cx)
    (if (vc-review-submit-view cx)
        (vc-review-submit-close! cx)
        (void))))

(define-command "vc-review-summary-edit" "vc"
  "Write the summary of the review in a buffer: C-c C-c keeps it for the submission, which sends nothing."
  "e"
  (lambda (cx)
    (define view (vc-review-submit-view cx))
    (when view
      (define name (hash-ref vc-review-submits (buffer-name cx)))
      (vc-review-compose-in! cx name "summary" (list)
                             (string-append "# Summary of your review of " (vc-review-number-word view)
                                            " · sent with it when you choose c, a or x; it may be empty")
                             (vc-review-summary view)))))

(define (vc-review-submit-row cx)
  (define view (vc-review-submit-view cx))
  (define rows (and view (hash-ref view "submit-rows")))
  (define line (vc-current-line cx))
  (and rows (< line (length rows)) (list-ref rows line)))

(define-command "vc-review-submit-open" "vc"
  "Go to the pending comment at point, in the review; on the summary, write it."
  "RET"
  (lambda (cx)
    (define view (vc-review-submit-view cx))
    (define row (and view (vc-review-submit-row cx)))
    (cond
      [(not view) (void)]
      [(and row (equal? (car row) "summary")) (run-command! cx "vc-review-summary-edit")]
      [(and row (equal? (car row) "pending"))
       (define name (hash-ref vc-review-submits (buffer-name cx)))
       (define target
         (let loop ([left (hash-ref (hash-ref vc-reviews name) "rows")] [at 0])
           (cond [(null? left) #f]
                 [(and (equal? (car (car left)) "pending") (equal? (cadr (car left)) (cadr row))) at]
                 [else (loop (cdr left) (+ at 1))])))
       (when target
         (vc-review-put! name "line" target)
         (vc-review-draw! cx name))
       (vc-review-submit-close! cx)
       (unless target (message! cx "That comment is not in the review shown: it may be on a folded file"))]
      [else (message! cx "RET goes to the pending comment on this line")])))

(define-command "vc-review-submit-drop" "vc"
  "Take the pending comment on this line out of your pending review, after asking."
  "k"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not answer)
       (define view (vc-review-submit-view cx))
       (define row (and view (vc-review-submit-row cx)))
       (cond
         [(not view) (void)]
         [(not (and row (equal? (car row) "pending"))) (message! cx "No pending comment on this line")]
         [else (vc-review-ask! cx "vc-review-submit-drop" "Remove this pending comment? "
                               (list (hash-ref vc-review-submits (buffer-name cx)) (cadr row)))])]
      [(or (not (equal? answer "yes")) (null? data)) (message! cx "Kept")]
      [else
       (vc-review-pending-op! (car data) "remove" (list (cadr data)))
       (vc-review-draw! cx (car data))
       (vc-review-submit-draw! cx (car data) #f)
       (message! cx "Removed from your pending review")])))

;; What a write came to: the buffer, "ok" or "failed", and what to say.
(define-command "vc-review-acted" "vc"
  "Say how a submission, a resolving or a viewed mark came out, and read the pull request again if it went through."
  "M-x v c - r e v i e w - a c t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (when (hash-try-get vc-reviews name)
      (vc-review-notice! cx name (caddr data))
      (message! cx (caddr data))
      (when (equal? (cadr data) "ok")
        ;; The reading lands later: the cursor stays where it is then, not where the action began.
        (vc-review-put! name "follow" #t)
        (vc-review-read! cx name)))))

(define (vc-review-act! cx name label work)
  (start-task! cx label "vc-review-acted"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name "failed" (string-append "Not done: " (vc-review-plain failure))))
                  (list name "ok" (work))))))

(define (vc-review-submit-run! cx name event)
  (define view (hash-ref vc-reviews name))
  (define root (hash-ref view "root"))
  (define number (hash-ref view "number"))
  (define hosts (setting 'forge-hosts))
  (define base vc-forge-base)
  (define head (vc-review-head name))
  (message! cx "Submitting the review...")
  (vc-review-act! cx name "vc review submit"
                  (lambda () (car (forge-submit root hosts base number event head)))))

;; An agent drafts comments into the pending review. It is given the changes as text and
;; nothing else, can only answer, and nothing reaches the forge until the review is submitted.
;; The agent that drafts comments, by the name it was defined with (acp-define-agent!): ""
;; is the first of the known agents that is installed. An init file may set it.
(define vc-review-agent-name "")

(define-command "vc-review-agent" "vc"
  "Ask an ACP agent to review this pull request: its changes are sent to the agent, which drafts comments into your pending review. The agent can only answer, and nothing is sent to the forge until you submit."
  "i"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not answer)
       (define view (vc-review-ready cx))
       (when view
         (vc-review-ask! cx "vc-review-agent"
                         "Send this pull request's changes to your agent, to draft comments? It can only answer; nothing goes to the forge. "
                         (list (buffer-name cx))))]
      [(or (not (equal? answer "yes")) (null? data)) (message! cx "Left as it is")]
      [else
       (define name (car data))
       (define view (hash-try-get vc-reviews name))
       (when view
         (define root (hash-ref view "root"))
         (define number (hash-ref view "number"))
         (define hosts (setting 'forge-hosts))
         (define base vc-forge-base)
         (message! cx "The agent is reading the changes...")
         (vc-review-act! cx name "vc review agent"
                         (lambda ()
                           (define got (forge-agent-review root hosts base number vc-review-agent-name))
                           (string-append (car got) " drafted " (cadr got) " comment" (if (equal? (cadr got) "1") "" "s")
                                          (if (equal? (caddr got) "0") "" (string-append ", " (caddr got) " left out (not on a line shown)"))
                                          ": they wait in your pending review"))))])))

(define (vc-review-compose-done! cx)
  (define state vc-review-compose-state)
  (define name (hash-try-get state "review"))
  (define kind (hash-try-get state "kind"))
  (define data (hash-try-get state "data"))
  (define text (and name (vc-review-compose-text cx)))
  (cond
    [(not (and name (hash-try-get vc-reviews name))) (message! cx "Nothing is being written")]
    [(and (member kind (list "comment" "reply")) (equal? text "")) (message! cx "The text is empty: C-c C-k cancels")]
    [else
     (define head (vc-review-head name))
     (define shas (vc-review-shas name))
     (define failure
       (with-handler
        (lambda (failure) (to-string failure))
        (begin
          (vc-review-pending-op! name "begin" (list head (car shas) (cadr shas)))
          (cond
            [(equal? kind "comment")
             (vc-review-pending-op! name "comment"
                                    (list head (car data) (cadr data) (caddr data) (cadddr data)
                                          (list-ref data 4) text))]
            [(equal? kind "reply") (vc-review-pending-op! name "reply" (list head (car data) (cadr data) text))]
            [else (vc-review-pending-op! name "body" (list head text))])
          #f)))
     (cond
       [failure (message! cx failure)]
       [else
        (when (equal? (hash-try-get vc-review-kept "key") (hash-try-get state "key"))
          (set! vc-review-kept (hash)))
        (vc-review-draft! cx name (hash-try-get state "key") "")
        (vc-review-compose-close! cx)
        (vc-review-put! name "notice" "")
        (vc-review-draw! cx name)
        (cond
          [(equal? kind "summary")
           (vc-review-submit-draw! cx name #t)
           (message! cx "The summary is kept for the submission: nothing is sent until you choose c, a or x")]
          [else (message! cx "Added to your pending review: nothing is sent until you submit it (C-c C-s)")])])]))

(define-command "vc-review-compose-finish" "vc"
  "Add what was written to your pending review (a comment or a reply), or keep it as the summary of the review. Nothing is sent."
  "M-x v c - r e v i e w - c o m p o s e - f i n i s h RET"
  (lambda (cx) (vc-review-compose-done! cx)))

(define-command "vc-review-compose-cancel" "vc"
  "Close what is being written without adding it. The text is kept, and comes back when you write at the same place again."
  "C-c C-k"
  (lambda (cx)
    (define text (vc-review-compose-text cx))
    (define key (hash-try-get vc-review-compose-state "key"))
    (when (and key text (not (equal? text "")))
      (set! vc-review-kept (hash "key" key "text" text))
      (vc-review-draft! cx (hash-ref vc-review-compose-state "review") key text))
    (vc-review-compose-close! cx)
    (message! cx (if (and text (not (equal? text ""))) "Cancelled: the text is kept for the next time you write here" "Cancelled"))))

;; Asks, and on yes does what the data say; one command for both, as vc-discard is.
(define (vc-review-ask! cx command question data)
  (prompt-with-data!
   cx question command
   (list (list "no" "leave it" "" "" question) (list "yes" "do it" "" "" question))
   data)
  (set-history-order! cx #f))

(define-command "vc-review-resolve" "vc"
  "Resolve the thread at point, or reopen it if it is resolved, after asking. It is sent at once, as the forge has no pending form of it."
  "x"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not answer)
       (define view (vc-review-ready cx))
       (define id (and view (vc-review-at cx "thread")))
       (define thread (and id (vc-review-thread-named view id)))
       (cond
         [(not view) (void)]
         [(vc-review-forgejo? view)
          (message! cx (string-append (vc-review-forge-name view) "'s API has no way to resolve a conversation: do it on the pull request's page"))]
         [(not thread) (message! cx "No thread here")]
         [else
          (vc-review-put! (buffer-name cx) "line" (vc-current-line cx))
          (define resolved (equal? (vc-rf thread 7) "true"))
          (vc-review-ask! cx "vc-review-resolve"
                          (if resolved "Reopen this thread on the forge? " "Resolve this thread on the forge? ")
                          (list (buffer-name cx) id (if resolved "false" "true")))])]
      [(or (not (equal? answer "yes")) (null? data)) (message! cx "Left as it is")]
      [else
       (define name (car data))
       (define view (hash-ref vc-reviews name))
       (define root (hash-ref view "root"))
       (define hosts (setting 'forge-hosts))
       (define base vc-forge-base)
       (message! cx "Sending...")
       (vc-review-act! cx name "vc review resolve"
                       (lambda ()
                         (forge-resolve root hosts base (cadr data) (caddr data))
                         (if (equal? (caddr data) "true") "Thread resolved" "Thread reopened")))])))

(define-command "vc-review-viewed" "vc"
  "Mark the file at point viewed, or not viewed if it is, on the forge, at once."
  "v"
  (lambda (cx)
    (define view (vc-review-whole cx "A viewed mark"))
    (define row (and view (let ([rows (hash-ref view "rows")] [line (vc-current-line cx)])
                            (and (< line (length rows)) (list-ref rows line)))))
    (cond
      [(not view) (void)]
      [(not (and row (member (car row) (list "file" "diff")))) (message! cx "Not on a file")]
      [else
       (define name (buffer-name cx))
       (define path (list-ref row 2))
       (define record
         (car (filter (lambda (record) (and (equal? (car record) "file") (equal? (vc-rf record 0) path)))
                      (hash-ref view "records"))))
       (define viewed (equal? (vc-rf record 6) "viewed"))
       (define root (hash-ref view "root"))
       (define number (hash-ref view "number"))
       (define hosts (setting 'forge-hosts))
       (define base vc-forge-base)
       (vc-review-put! name "line" (vc-current-line cx))
       (message! cx "Sending...")
       (vc-review-act! cx name "vc review viewed"
                       (lambda ()
                         (forge-viewed root hosts base number path (if viewed "false" "true"))
                         (string-append path (if viewed " is no longer marked viewed" " is marked viewed")
                                       (if (or (vc-review-gitlab? view) (vc-review-forgejo? view))
                                           (string-append " (" (vc-review-forge-name view) " keeps no viewed files: Vyne keeps this one, and sends nothing)")
                                           ""))))])))

(define-command "vc-review-discard" "vc"
  "Take the pending comment or reply at point out of your pending review, after asking."
  "d"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not answer)
       (define view (vc-review-ready cx))
       (define id (and view (vc-review-at cx "pending")))
       (cond
         [(not view) (void)]
         [(not id) (message! cx "No pending comment here")]
         [else (vc-review-ask! cx "vc-review-discard" "Remove this pending comment? " (list (buffer-name cx) id))])]
      [(or (not (equal? answer "yes")) (null? data)) (message! cx "Kept")]
      [else
       (vc-review-pending-op! (car data) "remove" (list (cadr data)))
       (vc-review-draw! cx (car data))
       (message! cx "Removed from your pending review")])))

;;; Commits, since your review, checks, the suggestion batch and signing in (D2b)

(define (vc-review-of-kind view kind)
  (filter (lambda (record) (equal? (car record) kind)) (hash-ref view "records")))

;; The review's view if it shows the whole pull request, else says that what was pressed
;; goes on the lines of the whole of it, which the commit and since views are not.
(define (vc-review-whole cx what)
  (define view (vc-review-ready cx))
  (cond
    [(not view) #f]
    [(equal? (hash-ref view "mode") "whole") view]
    [else
     (message! cx (string-append what " goes on the lines of the whole pull request, as the forge keeps it: A shows it"))
     #f]))

(define (vc-review-whole-again! cx name)
  (vc-review-put! name "mode" "whole")
  (vc-review-put! name "alt" #f)
  (vc-review-put! name "want" "")
  (vc-review-draw! cx name))

;; Shows what one commit changed (mode "commit", the commit's place among the commits, from
;; its hash) or what changed from the commit of your last review to the head (mode
;; "since"), read in a task. The answer is used only if it is the last that was asked for.
(define (vc-review-alt! cx name mode at from to)
  (define view (hash-ref vc-reviews name))
  (define root (hash-ref view "root"))
  (define hosts (setting 'forge-hosts))
  (define base vc-forge-base)
  (define want (string-append mode " " (number->string at)))
  (vc-review-put! name "want" want)
  (message! cx "Reading the changes...")
  (start-task! cx "vc review changes" "vc-review-changes-done"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name want mode (number->string at) "failed" (to-string failure)))
                  (cons name (cons want (cons mode (cons (number->string at)
                                                         (cons "ok" (forge-changes root hosts base mode from to))))))))))

(define-command "vc-review-changes-done" "vc"
  "Show the changes a task has read, in the review buffer that asked."
  "M-x v c - r e v i e w - c h a n g e s - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (define view (hash-try-get vc-reviews name))
    (cond
      [(not view) #f]
      [(not (equal? (cadr data) (hash-ref view "want"))) #f]
      [(equal? (list-ref data 4) "failed")
       (vc-review-put! name "want" "")
       (message! cx (string-append "Not shown: " (vc-review-plain (list-ref data 5))))]
      [else
       (vc-review-put! name "mode" (list-ref data 2))
       (vc-review-put! name "commit" (string->number (list-ref data 3)))
       (vc-review-put! name "alt" (vc-review-records (list-tail data 5)))
       (vc-review-put! name "line" 0)
       (vc-review-draw! cx name)
       (message! cx (if (equal? (list-ref data 2) "commit")
                        "This commit's changes: n and p step, A shows the whole pull request"
                        "What changed since your last review: w shows the whole pull request"))])))

;; Steps to a commit of the pull request, counted from the first.
(define (vc-review-show-commit! cx at)
  (define view (vc-review-ready cx))
  (when view
    (define commits (vc-review-of-kind view "commit"))
    (cond
      [(null? commits) (message! cx "This pull request has no commits to step through")]
      [(< at 0) (message! cx "This is the first commit")]
      [(>= at (length commits)) (message! cx "This is the last commit")]
      [else (vc-review-alt! cx (buffer-name cx) "commit" at (vc-rf (list-ref commits at) 0) "")])))

(define (vc-review-commit-mode? cx)
  (define view (vc-review-view cx))
  (and view (equal? (hash-ref view "mode") "commit")))

(define-command "vc-review-commits" "vc"
  "Step through the pull request one commit at a time, from its first: n and p go to the next and the previous commit, A shows the whole pull request again, and RET on a commit in the details shows that one. Comments and suggestions go on the lines of the whole pull request, so they are for A's view."
  "m"
  (lambda (cx) (vc-review-show-commit! cx 0)))

(define-command "vc-review-since" "vc"
  "Show what changed since the commit of your last review, or the whole pull request again if that is shown. It is the changes between that commit and the head, as the forge says them."
  "w"
  (lambda (cx)
    (define view (vc-review-ready cx))
    (when view
      (define name (buffer-name cx))
      (define pull (car (vc-review-of-kind view "pull")))
      (define reviewed (vc-rf pull 14))
      (cond
        [(equal? (hash-ref view "mode") "since") (vc-review-whole-again! cx name)]
        [(equal? reviewed "") (message! cx "You have made no review of this pull request: there is no since")]
        [(equal? reviewed "unknown") (message! cx "The commit of your last review is not known, so what changed since it cannot be told")]
        [(equal? reviewed (vc-rf pull 7)) (message! cx "Nothing has changed since your last review")]
        [else (vc-review-alt! cx name "since" 0 reviewed (vc-rf pull 7))]))))

;;; Checks and their logs

(define-major-mode "vc-checks-mode" "Checks"
  "Read a pull request's checks, and the log of one of them, errors first."
  (list))

;; By buffer name: the review it is of, the log shown (id, name and records) or #f, whether
;; all of it is shown, the buffer's rows and the line to return to.
(define vc-checks (hash))

(define (vc-checks-put! name key value)
  (set! vc-checks (hash-insert vc-checks name (hash-insert (hash-ref vc-checks name) key value))))

(define (vc-checks-failed? check)
  (member (vc-rf check 1) (list "failure" "timed_out" "cancelled" "action_required" "startup_failure")))
(define (vc-checks-passed? check)
  (member (vc-rf check 1) (list "success" "neutral" "skipped" "stale")))

(define vc-checks-pane-name "*vc-checks-log*")
(define-major-mode "vc-checks-log-mode" "Check log"
  "Read the log of a check, errors first. RET on an error shows it in the diff, n and p go between errors and l shows the whole log."
  (list))
(display-rule! "vc-checks-log" (list "name" vc-checks-pane-name) (list "reuse-window" "split-right") 55 #f)

(define (vc-checks-duration seconds)
  (define n (if (equal? seconds "") #f (string->number seconds)))
  (cond [(not n) ""]
        [(< n 60) (string-append (number->string n) "s")]
        [else (string-append (number->string (quotient n 60)) "m " (if (< (remainder n 60) 10) "0" "") (number->string (remainder n 60)) "s")]))

;; The checks, in groups with how long each ran; the log of one is in a pane beside.
(define (vc-checks-layout name)
  (define state (hash-ref vc-checks name))
  (define view (hash-ref vc-reviews (hash-ref state "review")))
  (define pull (car (vc-review-of-kind view "pull")))
  (define checks (vc-review-of-kind view "check"))
  (define lines (list))
  (define rows (list))
  (define specs (list))
  (define (add! line row . faces)
    (unless (null? faces)
      (set! specs (cons (car faces) (cons (number->string (length lines)) specs))))
    (set! lines (cons line lines))
    (set! rows (cons row rows)))
  ;; The header bar, of two lines so that it fits beside the log: what is checked, then how
  ;; many passed, failed and still run. Both are as wide as the longer, to draw as one box.
  (define what (string-append " " (vc-review-forge-name view) "  " (vc-review-ref view (vc-rf pull 0)) "  " (vc-rf pull 1) " "))
  (define how (string-append " " (vc-rf pull 6) " → " (vc-rf pull 5)
                             (if (null? checks) "" (string-append "    " (vc-review-checks-line checks))) " "))
  (define wide (max (string-length what) (string-length how)))
  (add! (string-append what (vc-fh-spaces (- wide (string-length what)))) (list "plain"))
  (add! (string-append how (vc-fh-spaces (- wide (string-length how)))) (list "plain"))
  (add! (string-append (if (vc-review-gitlab? view) "Pipeline" "Checks") " on " (vc-review-short (vc-rf pull 7) 7))
        (list "plain"))
  (add! "" (list "plain"))
  (define (group! title found)
    (unless (null? found)
      (add! (string-append "▾ " title " (" (number->string (length found)) ")") (list "plain"))
      (for-each (lambda (check)
                  (add! (let ([label (string-append "  " (vc-review-mark (vc-rf check 1)) " " (vc-rf check 0))]
                              [took (vc-checks-duration (vc-rf check 4))])
                          (if (equal? took "") label (string-append (vc-pad label 34) took)))
                        (list "check" (vc-rf check 2) (vc-rf check 0) (vc-rf check 3))))
                found)
      (add! "" (list "plain"))))
  (group! "Failing" (filter vc-checks-failed? checks))
  (group! "Running" (filter (lambda (check) (not (or (vc-checks-failed? check) (vc-checks-passed? check)))) checks))
  (group! "Passed" (filter vc-checks-passed? checks))
  (when (null? checks) (add! "No checks have run on this commit." (list "plain")))
  (list (string-join (reverse lines) "\n") (reverse rows)))

;; The log of the check read, errors first: for the pane beside the list.
(define (vc-checks-log-layout state)
  (define log (hash-ref state "log"))
  (define records (caddr log))
  (define counts (car records))
  (define problems (filter (lambda (record) (equal? (car record) "problem")) records))
  (define output (map (lambda (record) (vc-rf record 0)) (filter (lambda (record) (equal? (car record) "line")) records)))
  (define whole (hash-ref state "whole"))
  (define lines (list))
  (define rows (list))
  (define (add! line row)
    (set! lines (cons line lines))
    (set! rows (cons row rows)))
  (add! (string-append (cadr log) " · log, " (vc-rf counts 0) " lines" (if (null? problems) "" " · errors first")) (list "log"))
  (add! "" (list "plain"))
  (for-each (lambda (problem)
              (add! (string-append (vc-rf problem 0) ": " (vc-review-clip (vc-rf problem 1) 110)) (list "problem" (vc-rf problem 2) #t))
              (unless (equal? (vc-rf problem 2) "")
                (add! (string-append "  " (vc-rf problem 2) "  RET shows it in the diff") (list "problem" (vc-rf problem 2) #f)))
              (add! "" (list "plain")))
            problems)
  (when (null? problems) (add! "No line of the log says error or warning." (list "plain")) (add! "" (list "plain")))
  (define shown (if whole output (if (> (length output) 15) (list-tail output (- (length output) 15)) output)))
  (unless (equal? (length shown) (length output))
    (add! (string-append "▸ " (number->string (- (length output) (length shown))) " earlier lines of output (l shows the whole log)") (list "plain")))
  (when (and whole (> (length output) 15))
    (add! "▾ The whole log (l shows the end only)" (list "plain")))
  (for-each (lambda (line) (add! (vc-review-clip line 160) (list "plain"))) shown)
  (when (< (string->number (vc-rf counts 1)) (string->number (vc-rf counts 0)))
    (add! (string-append "(only the last " (vc-rf counts 1) " lines are kept)") (list "plain")))
  (list (string-join (reverse lines) "\n") (reverse rows)))

;; The list a checks buffer or its log pane belongs to.
(define (vc-checks-owner-review cx)
  (define state (hash-try-get vc-checks (buffer-name cx)))
  (and state (hash-ref state "review")))
(define (vc-checks-owner name)
  (define state (hash-try-get vc-checks name))
  (if (and state (hash-try-get state "list")) (hash-ref state "list") name))

(define (vc-checks-draw! cx name)
  (define laid (vc-checks-layout name))
  (define state (hash-ref vc-checks name))
  (vc-checks-put! name "rows" (cadr laid))
  (cond
    [(buffer-id cx name)
     (undecorate! cx name)
     (refresh-buffer-text-faced-at! cx name (car laid)
                                    (min (hash-ref (hash-ref vc-checks name) "line") (- (length (cadr laid)) 1))
                                    (list))]
    [else (set-buffer-text! cx name (car laid))])
  (when (hash-ref state "log")
    (define pane (vc-checks-log-layout state))
    (set! vc-checks (hash-insert vc-checks vc-checks-pane-name
                                 (hash "review" (hash-ref state "review") "list" name "rows" (cadr pane) "line" 0)))
    (%declare-mode-files! vc-checks-pane-name "vc-checks-log-mode")
    (if (buffer-id cx vc-checks-pane-name)
        (begin (undecorate! cx vc-checks-pane-name)
               (refresh-buffer-text-faced-at! cx vc-checks-pane-name (car pane) 0 (list)))
        (set-buffer-text! cx vc-checks-pane-name (car pane)))))

(define-command "vc-review-checks" "vc"
  "Open the pull request's checks, those failing first, in a buffer of their own: RET on one reads its log, errors first, and RET on an error shows it in the diff."
  "K"
  (lambda (cx)
    (define view (vc-review-ready cx))
    (when view
      (define name (string-append "*vc-checks: " (vc-review-number-word view) "*"))
      (set! vc-checks (hash-insert vc-checks name (hash "review" (buffer-name cx) "log" #f "whole" #f "line" 0 "rows" (list))))
      (%declare-mode-files! name "vc-checks-mode")
      (vc-checks-draw! cx name)
      ;; The log's pane exists from the start, so that a log read later can be shown in it.
      (unless (buffer-id cx vc-checks-pane-name)
        (%declare-mode-files! vc-checks-pane-name "vc-checks-log-mode")
        (set-buffer-text! cx vc-checks-pane-name ""))
      (display-buffer cx name))))

(define (vc-checks-row cx)
  (define state (hash-try-get vc-checks (buffer-name cx)))
  (define rows (and state (hash-ref state "rows")))
  (define line (vc-current-line cx))
  (and state (< line (length rows)) (list-ref rows line)))

;; Shows a place a log names, as path:line:column, among the changes of the review, if it is
;; one of the files shown: the log is only looked for in them, and nothing is opened by it.
(define (vc-checks-show-in-diff! cx place)
  (define review (hash-ref (hash-ref vc-checks (buffer-name cx)) "review"))
  (define view (hash-try-get vc-reviews review))
  (define parts (split-many place ":"))
  (define path (car parts))
  (define line (if (pair? (cdr parts)) (cadr parts) ""))
  (cond
    [(not view) (message! cx "The review is not open any more")]
    [else
     (unless (equal? (hash-ref view "mode") "whole") (vc-review-whole-again! cx review))
     (define rows (hash-ref (hash-ref vc-reviews review) "rows"))
     (define (find-row test)
       (let loop ([left rows] [at 0])
         (cond [(null? left) #f] [(test (car left)) at] [else (loop (cdr left) (+ at 1))])))
     (define target
       (or (find-row (lambda (row) (and (equal? (car row) "diff") (equal? (list-ref row 2) path) (equal? (list-ref row 4) line))))
           (find-row (lambda (row) (and (equal? (car row) "file") (equal? (list-ref row 2) path))))))
     (cond
       [(not target) (message! cx (string-append path " is not among the files this pull request changes"))]
       [else
        (vc-review-put! review "line" target)
        (vc-review-draw! cx review)
        (display-buffer cx review)])]))

(define-command "vc-checks-open" "vc"
  "Read the log of the check at point, or show the error at point in the diff."
  "RET"
  (lambda (cx)
    (define row (vc-checks-row cx))
    (define name (buffer-name cx))
    (cond
      [(not row) (message! cx "RET reads the log of a check, or shows an error in the diff")]
      [(equal? (car row) "problem")
       (if (equal? (cadr row) "")
           (message! cx "The log does not say where this is")
           (vc-checks-show-in-diff! cx (cadr row)))]
      [(equal? (car row) "check")
       (define view (hash-ref vc-reviews (hash-ref (hash-ref vc-checks name) "review")))
       (define id (cadr row))
       (cond
         [(equal? id "")
          (message! cx (string-append (vc-review-forge-name view) " keeps no log of a check that is only a status: o opens its page"))]
         [else
          (vc-checks-put! name "line" (vc-current-line cx))
          (define root (hash-ref view "root"))
          (define hosts (setting 'forge-hosts))
          (define base vc-forge-base)
          (define label (caddr row))
          (message! cx "Reading the log...")
          (start-task! cx "vc check log" "vc-checks-done"
                       (lambda ()
                         (with-handler
                          (lambda (failure) (list name id label "failed" (to-string failure)))
                          (cons name (cons id (cons label (cons "ok" (forge-check-log root hosts base id))))))))])]
      [else (message! cx "RET reads the log of a check, or shows an error in the diff")])))

(define-command "vc-checks-done" "vc"
  "Show the log a task has read, under the checks that asked."
  "M-x v c - c h e c k s - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (cond
      [(not (hash-try-get vc-checks name)) #f]
      [(equal? (cadddr data) "failed") (message! cx (string-append "No log: " (vc-review-plain (list-ref data 4))))]
      [else
       (vc-checks-put! name "log" (list (cadr data) (caddr data) (vc-review-records (list-tail data 4))))
       (vc-checks-put! name "whole" #f)
       (vc-checks-draw! cx name)
       (display-buffer cx vc-checks-pane-name)
       ;; "Reading the log..." is done with: it would stay over the key bar.
       (message! cx "")])))

(define (vc-checks-jump! cx forward)
  (define state (hash-try-get vc-checks (buffer-name cx)))
  (define rows (if state (hash-ref state "rows") (list)))
  (define here (vc-current-line cx))
  (define heads
    (let loop ([left rows] [at 0] [found (list)])
      (cond [(null? left) (reverse found)]
            [(and (equal? (car (car left)) "problem") (caddr (car left))) (loop (cdr left) (+ at 1) (cons at found))]
            [else (loop (cdr left) (+ at 1) found)])))
  (define later (filter (lambda (at) (if forward (> at here) (< at here))) heads))
  (cond
    [(null? heads) (message! cx "No error in the log shown")]
    [else
     (define target (cond [forward (if (null? later) (car heads) (car later))]
                          [else (if (null? later) (car (reverse heads)) (car (reverse later)))]))
     (let ([at (line-start cx target)]) (select! cx (list (list at at)) 0))]))

(define-command "vc-checks-next" "vc" "Go to the next error of the log, going round at the end." "n"
  (lambda (cx) (vc-checks-jump! cx #t)))
(define-command "vc-checks-previous" "vc" "Go to the previous error of the log, going round at the start." "p"
  (lambda (cx) (vc-checks-jump! cx #f)))

(define-command "vc-checks-whole-log" "vc"
  "Show the whole of the log that is shown, or only its end."
  "l"
  (lambda (cx)
    (define owner (vc-checks-owner (buffer-name cx)))
    (define state (hash-try-get vc-checks owner))
    (cond
      [(not (and state (hash-ref state "log"))) (message! cx "No log is shown: RET on a check reads one")]
      [else
       (vc-checks-put! owner "whole" (not (hash-ref state "whole")))
       (vc-checks-draw! cx owner)])))

(define-command "vc-checks-browse" "vc"
  "Open the page of the check at point on its forge."
  "o"
  (lambda (cx)
    (define row (vc-checks-row cx))
    (cond
      [(not (and row (equal? (car row) "check"))) (message! cx "Not on a check")]
      [(equal? (cadddr row) "") (message! cx "The forge gave this check no page")]
      [else (with-handler (lambda (failure) (message! cx "The forge gave no address to open"))
                          (open-link! cx (cadddr row)))])))

;; The review of a checks buffer or its log pane, and the checks of it that failed.
(define (vc-checks-failed-of cx)
  (define review (vc-checks-owner-review cx))
  (define view (and review (hash-try-get vc-reviews review)))
  (if view
      (list view (filter vc-checks-failed? (vc-review-of-kind view "check")))
      (list #f (list))))

(define-command "vc-checks-rerun" "vc"
  "Ask the forge to run the failed checks again, once the answer is yes: GitHub re-runs the failed jobs of their Actions runs and GitLab retries each job; Forgejo and Gitea have no way to. no or C-g leaves them."
  "R"
  (lambda (cx)
    (define found (vc-checks-failed-of cx))
    (cond
      [(not (car found)) (message! cx "Not on a list of checks")]
      [(null? (cadr found)) (message! cx "No check has failed")]
      [else
       (prompt-with-data! cx (string-append "Re-run " (vc-review-plural (length (cadr found)) "failed check" "failed checks") "? ")
                          "vc-checks-rerun-confirm"
                          (list (list "no" "leave them") (list "yes" "run them again"))
                          (list (vc-checks-owner-review cx)))
       (set-history-order! cx #f)])))

(define-command "vc-checks-rerun-confirm" "vc"
  "Run the failed checks again, once the answer is yes."
  "M-x v c - c h e c k s - r e r u n - c o n f i r m RET"
  (lambda (cx)
    (define data (command-data cx))
    (define view (and (pair? data) (hash-try-get vc-reviews (car data))))
    (cond
      [(or (not (equal? (prompt-answer cx) "yes")) (not view)) (message! cx "Nothing done")]
      [else
       (define failed (filter vc-checks-failed? (vc-review-of-kind view "check")))
       (define root (hash-ref view "root"))
       (define hosts (setting 'forge-hosts))
       (define base vc-forge-base)
       (define ids (map (lambda (check) (vc-rf check 2)) failed))
       (define urls (map (lambda (check) (vc-rf check 3)) failed))
       (start-task! cx "vc check rerun" "vc-checks-rerun-done"
                    (lambda ()
                      (with-handler
                       (lambda (failure) (list "failed" (to-string failure)))
                       (list "ok" (forge-check-rerun root hosts base ids urls)))))])))

(define-command "vc-checks-rerun-done" "vc"
  "Say what the forge answered to running checks again."
  "M-x v c - c h e c k s - r e r u n - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "failed") (message! cx (string-append "Not re-run: " (vc-review-plain (cadr data))))]
      [else (message! cx (string-append (cadr data) ": g in the review reads them again"))])))

(for-each
 (lambda (binding) (bind-key-in "vc-checks-mode" (car binding) (cadr binding)))
 (list (list "RET" "vc-checks-open") (list "n" "vc-checks-next") (list "p" "vc-checks-previous")
       (list "l" "vc-checks-whole-log") (list "R" "vc-checks-rerun") (list "o" "vc-checks-browse") (list "q" "quit-window")))
(for-each
 (lambda (binding) (bind-key-in "vc-checks-log-mode" (car binding) (cadr binding)))
 (list (list "RET" "vc-checks-open") (list "n" "vc-checks-next") (list "p" "vc-checks-previous")
       (list "l" "vc-checks-whole-log") (list "R" "vc-checks-rerun") (list "o" "vc-checks-browse") (list "q" "quit-window")))
(set-setting-for! (list 'mode 'vc-checks-log-mode) 'line-numbers 'off)
(set-setting-for! (list 'mode 'vc-checks-mode) 'line-numbers 'off)
(define (vc-checks-colour name pattern face . group)
  (apply font-lock! name (list "mode" "vc-checks-mode") pattern face group))
(vc-checks-colour "vcc-passed" "^  (✓) " 'success 1)
(vc-checks-colour "vcc-failed" "^  (✗) " 'error 1)
(vc-checks-colour "vcc-running" "^  (…) " 'warning 1)
(font-lock! "vcm-select" (list "mode" "vc-commits-mode") "^▸ .*$" 'vc-card)
(font-lock! "vcm-hash" (list "mode" "vc-commits-mode") "^[▸ ] ([0-9a-f]{7})  " 'warning 1)
(font-lock! "vcm-note" (list "mode" "vc-commits-mode") "^(Comments made here.*|the whole pull request.*|keeps them\\.|Commits in .*)$" 'muted 1)
(vc-checks-colour "vcc-bar" "^ (?:[A-Za-z]+  [#!][0-9]+  |\\S+ → ).*$" 'vc-card)
(vc-checks-colour "vcc-ref" "^ [A-Za-z]+  ([#!][0-9]+)  " 'muted 1)
(vc-checks-colour "vcc-title" "^ [A-Za-z]+  [#!][0-9]+  (.*?) +$" 'vc-card-bold 1)
(vc-checks-colour "vcc-head" "^ (\\S+) → " 'success 1)
(vc-checks-colour "vcc-base" "^ \\S+ → (\\S+)" 'keyword 1)
(vc-checks-colour "vcc-bar-passed" "^ \\S+ → .*    (✓ [0-9]+)" 'success 1)
(vc-checks-colour "vcc-bar-failed" "^ \\S+ → .*(✗ [0-9]+ [^●]*?)(?:  ●| +$)" 'error 1)
(vc-checks-colour "vcc-bar-running" "^ \\S+ → .*(● [0-9]+ running) +$" 'warning 1)
(vc-checks-colour "vcc-forge" "^( [A-Za-z]+ )  \\S+ " 'chip-muted 1)
(vc-checks-colour "vcc-heading-blue" "^▾ (.*)$" 'vc-heading 1)
(vc-checks-colour "vcc-duration" "^  . .*  +([0-9]+m [0-9]+s|[0-9]+s)$" 'muted 1)
(define (vc-checks-log-colour name pattern face . group)
  (apply font-lock! name (list "mode" "vc-checks-log-mode") pattern face group))
(vc-checks-log-colour "vcl-error" "^(error):" 'error 1)
(vc-checks-log-colour "vcl-warning" "^(warning):" 'warning 1)
(vc-checks-log-colour "vcl-place" "^  (\\S+:[0-9]+\\S*)" 'info 1)
(vc-checks-log-colour "vcl-log" "^.* · log, [0-9]+ lines.*$" 'muted)

;;; The batch of suggestions

;; Whether a thread may be in the batch: it has a suggestion and is open.
(define (vc-review-batchable? view id)
  (define thread (vc-review-thread-named view id))
  (and thread (not (equal? (vc-rf thread 7) "true")) (vc-review-suggestion view thread) #t))

(define-command "vc-review-batch" "vc"
  "Put the suggestion of the thread at point in the batch, or take it out if it is in: C-c C-a applies the whole batch at once, as vc-review-apply-all does for every suggestion, with the same checks. Nothing is sent."
  "B"
  (lambda (cx)
    (define view (vc-review-whole cx "A batch of suggestions"))
    (define id (and view (vc-review-at cx "thread")))
    (define thread (and id (vc-review-thread-named view id)))
    (cond
      [(not view) (void)]
      [(not thread) (message! cx "No thread here")]
      [(not (vc-review-batchable? view id))
       (message! cx "This thread has no suggestion to batch: it must be open, on lines of the new text, with a suggestion block in a comment")]
      [else
       (define name (buffer-name cx))
       (define now (hash-ref view "batch"))
       (vc-review-put! name "batch" (if (member id now) (filter (lambda (one) (not (equal? one id))) now) (cons id now)))
       (vc-review-put! name "line" (vc-current-line cx))
       (vc-review-draw! cx name)
       (message! cx (string-append (number->string (length (hash-ref (hash-ref vc-reviews name) "batch")))
                                   " in the batch: C-c C-a applies them, B takes one out"))])))

(define-command "vc-review-apply-batch" "vc"
  "Apply the suggestions of the batch together, as vc-review-apply-all does: in one commit message, and refused before any file is touched unless every one fits. The batch is emptied when they are applied."
  "M-x v c - r e v i e w - a p p l y - b a t c h RET"
  (lambda (cx)
    (define view (vc-review-whole cx "Applying a batch"))
    (when view
      (define name (buffer-name cx))
      (define threads
        (filter (lambda (record) (and (equal? (car record) "thread") (member (vc-rf record 0) (hash-ref view "batch"))))
                (hash-ref view "records")))
      (when (eq? (vc-review-apply! cx view threads "The batch is empty: B puts the suggestion at point in it") #t)
        (vc-review-put! name "batch" (list))
        (vc-review-draw! cx name)))))

;;; Signing in

(define-major-mode "vc-signin-mode" "Sign in"
  "Choose how Vyne signs in to a forge. r reads the pull request again, q leaves."
  (list))

;; By buffer name: the review that is waiting for it.
(define vc-signins (hash))

(define (vc-review-signed-out? text) (string-contains? text "not signed in to "))

(define (vc-review-signin! cx name failure)
  (define view (hash-ref vc-reviews name))
  (define root (hash-ref view "root"))
  (define hosts (setting 'forge-hosts))
  (define base vc-forge-base)
  (vc-review-put! name "rows" (list))
  (undecorate! cx name)
  (set-buffer-text! cx name (string-append "Not signed in to " (hash-ref view "host") ": the sign-in screen says how\n"))
  (start-task! cx "vc signin" "vc-review-signin-done"
               (lambda ()
                 (with-handler
                  (lambda (failed) (list name "failed" (to-string failed)))
                  (cons name (cons "ok" (forge-signin root hosts base)))))))

(define (vc-signin-lines view records)
  (define (of kind) (filter (lambda (record) (equal? (car record) kind)) records))
  (define forge (car (of "forge")))
  (define tool (car (of "tool")))
  (define keychain (car (of "keychain")))
  (define host (vc-rf forge 1))
  (define kind (vc-rf forge 0))
  (define login (vc-rf forge 2))
  (define envs (map (lambda (record) (vc-rf record 0)) (of "env")))
  ;; What Vyne can say of a forge's tool: only the one of origin is asked.
  (define (state-of) (if (equal? (vc-rf tool 1) "has a token") "signed in" "not signed in here"))
  (define (row n mark name shown tool-says)
    (string-append (if mark "▸" " ") " " n "  " (vc-pad name 15) (vc-pad shown 18) tool-says))
  (define (forge-row n mark name own-kind default-host tool-name)
    (if (equal? kind own-kind)
        (row n #t name host (string-append tool-name ": " (state-of)))
        (row n #f name default-host tool-name)))
  (append
   (vc-card-lines
    (list (string-append "Sign in to a forge  origin: " host "/" (hash-ref view "repo"))
          ""
          "Forge"
          (forge-row "1" #f "GitHub" "github" "github.com" "gh")
          (forge-row "2" #f "GitLab" "gitlab" "gitlab.com" "glab")
          (if (and (member kind (list "forgejo" "gitea")) (equal? host "codeberg.org"))
              (row "3" #t "Codeberg" host (string-append "tea: " (state-of)))
              (row "3" #f "Codeberg" "codeberg.org" "tea"))
          (if (and (member kind (list "forgejo" "gitea")) (not (equal? host "codeberg.org")))
              (row "4" #t "Forgejo/Gitea" host (string-append "tea: " (state-of)))
              (row "4" #f "Forgejo/Gitea" "host…" "tea or a token"))
          ""
          (string-append "Sign in to " host " with")
          (string-append "  g  " (vc-rf tool 0))
          (string-append "     runs " (if (starts-with? login "run ") (substring login 4 (string-length login)) login) " in a terminal")
          "  t  A token, typed here"
          "     kept in the system keychain, never in settings or logs"
          "  n  Not now"
          ""
          "Reads pull requests and writes reviews. Nothing is sent until you submit one."))
   ;; Wrapped to the width of the card above.
   (cons ""
         (append
          (vc-wrap-words (string-append "The token's variable: " (string-join envs ", ") " (set before Vyne starts), or the keychain: "
                                        (vc-rf keychain 0) " / " (vc-rf keychain 1))
                         76)
          (list (vc-rf keychain 3))
          (vc-wrap-words "A token typed with t is hidden as it is typed, tried on the forge and kept in the keychain: it is written to no buffer, setting or log." 76)
          (list ""
                "r  read the pull request again        n  not now")))))

;; Lines drawn as one card: led by a space and padded to the widest, in the card's face.
(define (vc-pad-right text width)
  (string-append text (vc-fh-spaces (- width (string-length text)))))
(define (vc-card-lines lines)
  (define wide (apply max (map string-length lines)))
  (map (lambda (line) (string-append " " line (vc-fh-spaces (- (+ wide 1) (string-length line))))) lines))

;; The words of a text in lines of at most so many characters (a longer word has its own).
(define (vc-wrap-words text wide)
  (let loop ([words (split-many text " ")] [line ""] [out (list)])
    (cond
      [(null? words) (reverse (cons line out))]
      [(equal? line "") (loop (cdr words) (car words) out)]
      [(> (+ (string-length line) 1 (string-length (car words))) wide) (loop words "" (cons line out))]
      [else (loop (cdr words) (string-append line " " (car words)) out)])))

;; A pull request that could not be read, as the design's second card: what happened and
;; what to do about it.
(define (vc-review-failed! cx name why)
  (define view (hash-ref vc-reviews name))
  (vc-review-put! name "rows" (list))
  (vc-review-put! name "unread" #t)
  (set! vc-signins (hash-insert vc-signins name name))
  (undecorate! cx name)
  (%declare-mode-files! name "vc-signin-mode")
  (set-buffer-text!
   cx name
   (string-append
    (string-join
     (vc-card-lines
      (append (list (string-append "✗ Cannot read the pull request from " (hash-ref view "host")) "")
              (vc-wrap-words (vc-review-plain why) 72)
              (list "Your pending review is kept."
                    ""
                    "  r  Retry"
                    "  l  Sign in again"
                    "  q  Leave")))
     "\n")
    "\n")))

(define-command "vc-signin-again" "vc"
  "From a pull request that could not be read, show how to sign in to its forge again."
  "l"
  (lambda (cx)
    (define review (hash-try-get vc-signins (buffer-name cx)))
    (define view (and review (hash-try-get vc-reviews review)))
    (cond
      [(and view (hash-try-get view "unread"))
       (vc-review-put! review "unread" #f)
       (vc-review-signin! cx review "")]
      [else (message! cx "Not a failed read")])))

(define-command "vc-review-signin-done" "vc"
  "Show how to sign in, in a buffer of its own, after a task has asked what holds a token."
  "M-x v c - r e v i e w - s i g n i n - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (define view (hash-try-get vc-reviews name))
    (cond
      [(not view) #f]
      [(equal? (cadr data) "failed") (set-buffer-text! cx name (string-append "Not signed in, and cannot say how: " (vc-review-plain (caddr data)) "\n"))]
      [else
       ;; In the review's own buffer and window: the screen is what the review shows until it is read.
       (define buffer name)
       (set! vc-signins (hash-insert vc-signins buffer name))
       (vc-review-put! name "signin" (vc-review-records (cddr data)))
       (%declare-mode-files! buffer "vc-signin-mode")
       (set-buffer-text! cx buffer (string-append (string-join (vc-signin-lines view (vc-review-records (cddr data))) "\n") "\n"))])))

(define-command "vc-signin-retry" "vc"
  "Read the pull request again, after signing in."
  "r"
  (lambda (cx)
    (define buffer (buffer-name cx))
    (define review (hash-try-get vc-signins buffer))
    (define view (and review (hash-try-get vc-reviews review)))
    (cond
      [(not view) (message! cx "Not a sign-in screen")]
      [else
       (vc-review-put! review "unread" #f)
       (set! vc-signins (hash-insert vc-signins buffer #f))
       (%declare-mode-files! review "vc-review-mode")
       (set-buffer-text! cx review "Reading the pull request...\n")
       (if (hash-ref view "number") (vc-review-read! cx review) (vc-review-find! cx review))])))

(define (vc-signin-say cx say)
  (define review (hash-try-get vc-signins (buffer-name cx)))
  (define view (and review (hash-try-get vc-reviews review)))
  (if (and view (not (hash-try-get view "unread")) (hash-try-get view "signin"))
      (message! cx (say (car (filter (lambda (record) (equal? (car record) "forge")) (hash-ref view "signin")))))
      (message! cx "Not a sign-in screen")))

(define-command "vc-signin-tool" "vc"
  "Say the command that signs in with the forge's own tool: run it in a terminal, then r reads the pull request again."
  "g"
  (lambda (cx)
    (vc-signin-say cx (lambda (forge)
                        (define login (vc-rf forge 2))
                        (string-append "In a terminal: " (if (starts-with? login "run ") (substring login 4 (string-length login)) login) ", then r")))))

(define-command "vc-signin-token" "vc"
  "Ask for a token, try it on the forge and keep it in the system keychain: it is read as it is typed and shown nowhere."
  "t"
  (lambda (cx)
    (define review (hash-try-get vc-signins (buffer-name cx)))
    (define view (and review (hash-try-get vc-reviews review)))
    (if view
        (begin
          (set! vc-signin-asking review)
          (prompt-secret! cx "Token: " "vc-signin-token-given"))
        (message! cx "Not a sign-in screen"))))

;; The review whose sign-in asked for a token.
(define vc-signin-asking #f)

(define-command "vc-signin-token-given" "vc"
  "Try the token that was typed and keep it in the keychain."
  "M-x v c - s i g n i n - t o k e n - g i v e n RET"
  (lambda (cx)
    (define token (prompt-answer cx))
    (define view (and vc-signin-asking (hash-try-get vc-reviews vc-signin-asking)))
    (when (and view token (not (equal? token "")))
      (define root (hash-ref view "root"))
      (define hosts (vc-forge-hosts))
      (define base vc-forge-base)
      (message! cx "Trying the token...")
      ;; Only in this closure: not in a buffer, a message or a file.
      (start-task! cx "vc token" "vc-signin-token-tried"
                   (lambda ()
                     (with-handler (lambda (failure) (list "failed" (vc-g7-plain failure)))
                                   (list "ok" (forge-keep-token root hosts base token))))))))

(define-command "vc-signin-token-tried" "vc" "Say whether the token was kept."
  "M-x v c - s i g n i n - t o k e n - t r i e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (if (not (pair? data)) #f
    (if (equal? (car data) "ok")
        (message! cx (string-append "Kept in your keychain for " (cadr data) ": r reads the pull request"))
        (message! cx (string-append "Not kept: " (cadr data)))))))

(define-command "vc-signin-close" "vc"
  "Leave the sign-in screen: the review stays unread, and g reads it again."
  "q"
  (lambda (cx)
    (define buffer (buffer-name cx))
    (define review (hash-try-get vc-signins buffer))
    (when review
      (set! vc-signins (hash-insert vc-signins buffer #f))
      (%declare-mode-files! review "vc-review-mode")
      (set-buffer-text! cx review "Not signed in: R reads the pull request again once you are\n"))))

(for-each
 (lambda (binding) (bind-key-in "vc-signin-mode" (car binding) (cadr binding)))
 (list (list "r" "vc-signin-retry") (list "q" "vc-signin-close") (list "n" "vc-signin-close") (list "C-g" "vc-signin-close")
       (list "g" "vc-signin-tool") (list "t" "vc-signin-token") (list "l" "vc-signin-again")))
(set-setting-for! (list 'mode 'vc-signin-mode) 'line-numbers 'off)
(define (vc-signin-colour name pattern face . group)
  (apply font-lock! name (list "mode" "vc-signin-mode") pattern face group))
(vc-signin-colour "vcn-card" "^ .*$" 'vc-card)
(vc-signin-colour "vcn-title" "^ (Sign in to a forge)  " 'warning 1)
(vc-signin-colour "vcn-origin" "^ Sign in to a forge  (origin: \\S+)" 'muted 1)
(vc-signin-colour "vcn-failed" "^ (✗ .*?) +$" 'error 1)
(vc-signin-colour "vcn-section" "^ (Forge|Sign in to \\S+ with|Reads pull .*?) +$" 'muted 1)
(vc-signin-colour "vcn-number" "^ [▸ ] ([1-4])  " 'success 1)
(vc-signin-colour "vcn-key" "^   ([gtnrlq])  " 'success 1)
(vc-signin-colour "vcn-detail" "^      ((?:runs|kept) .*?) +$" 'muted 1)
(vc-signin-colour "vcn-has" "(has a token)" 'success 1)
(vc-signin-colour "vcn-hasnt" "(has no token|not set)" 'warning 1)

;; ? lists everything a review does, and runs what is chosen.
(define (vc-review-run key label command)
  (menu-action key label (lambda (cx arguments) (run-command! cx command))))
(define-menu 'vc-review-menu "Review" "Everything you can do in a review: write, move and send."
  (list
   (list "Write"
         (vc-review-run "c" "comment on the line or region" "vc-review-comment")
         (vc-review-run "r" "reply to the thread" "vc-review-reply")
         (vc-review-run "R" "resolve or reopen the thread" "vc-review-resolve")
         (vc-review-run "S" "suggest a change" "vc-review-suggest")
         (vc-review-run "a" "apply the suggestion of the thread" "vc-review-apply")
         (vc-review-run "A" "apply every open suggestion (in a commit or since view: the whole pull request)" "vc-review-apply-all")
         (vc-review-run "B" "put the suggestion in the batch, or take it out" "vc-review-batch")
         (vc-review-run "C-c C-a" "apply the batch" "vc-review-apply-batch")
         (vc-review-run "d" "drop a pending comment" "vc-review-discard")
         (vc-review-run "v" "mark the file viewed, or not" "vc-review-viewed"))
   (list "Move"
         (vc-review-run "n" "next thread" "vc-review-next-thread")
         (vc-review-run "p" "previous thread" "vc-review-previous-thread")
         (vc-review-run "f" "next file" "vc-review-next-file")
         (vc-review-run "b" "previous file" "vc-review-previous-file")
         (vc-review-run "t" "open or shut the thread, file or details" "vc-review-open")
         (vc-review-run "h" "hide or show resolved threads" "vc-review-hide-resolved")
         (vc-review-run "o" "open the pull request in a browser" "vc-review-browse")
         (vc-review-run "g" "read the pull request again" "vc-review-refresh"))
   (list "Look at"
         (vc-review-run "m" "step through the commits, n and p" "vc-review-commits")
         (vc-review-run "w" "what changed since your last review, or the whole pull request" "vc-review-since")
         (vc-review-run "K" "the checks and their logs" "vc-review-checks"))
   (list "Send"
         (vc-review-run "i" "ask an agent to draft comments" "vc-review-agent")
         (vc-review-run "s" "submit the review..." "vc-review-submit"))))

(bind-key-in "vc-review-compose-mode" "C-c C-c" "vc-review-compose-finish")
(bind-key-in "vc-review-compose-mode" "C-c C-k" "vc-review-compose-cancel")
(bind-key-in "vc-status-mode" "R" "vc-review")
(bind-key-in "vc-status-mode" "@" "vc-review-number")
(for-each
 (lambda (binding) (bind-key-in "vc-review-mode" (car binding) (cadr binding)))
 (list (list "n" "vc-review-next-thread")
       (list "p" "vc-review-previous-thread")
       (list "]" "vc-review-next-file")
       (list "[" "vc-review-previous-file")
       (list "RET" "vc-review-open")
       (list "TAB" "vc-review-open")
       (list "h" "vc-review-hide-resolved")
       (list "o" "vc-review-browse")
       (list "g" "vc-review-refresh")
       (list "c" "vc-review-comment")
       (list "r" "vc-review-reply")
       (list "R" "vc-review-resolve")
       (list "x" "vc-review-resolve")
       (list "v" "vc-review-viewed")
       (list "S" "vc-review-suggest")
       (list "a" "vc-review-apply")
       (list "A" "vc-review-apply-all")
       (list "B" "vc-review-batch")
       (list "C-c C-a" "vc-review-apply-batch")
       (list "m" "vc-review-commits")
       (list "w" "vc-review-since")
       (list "K" "vc-review-checks")
       (list "C" "vc-review-checks")
       (list "C-c C-s" "vc-review-submit")
       (list "d" "vc-review-discard")
       (list "i" "vc-review-agent")
       (list "q" "quit-window")
       (list "?" "vc-review-menu")))
(for-each
 (lambda (binding) (bind-key-in "vc-review-submit-mode" (car binding) (cadr binding)))
 (list (list "c" "vc-review-send-comment")
       (list "a" "vc-review-send-approve")
       (list "x" "vc-review-send-request-changes")
       (list "u" "vc-review-send-unapprove")
       (list "e" "vc-review-summary-edit")
       (list "RET" "vc-review-submit-open")
       (list "k" "vc-review-submit-drop")
       (list "C-g" "vc-review-submit-close")
       (list "q" "vc-review-submit-close")
       (list "?" "describe-mode")))
(set-setting-for! (list 'mode 'vc-review-mode) 'line-numbers 'off)
(set-setting-for! (list 'mode 'vc-review-submit-mode) 'line-numbers 'off)

;; The mode line of a review and its submit screen: what is pending, what is viewed, and
;; how the threads stand.
(define (vc-review-of cx)
  (define name (buffer-name cx))
  (define review (or (and (hash-try-get vc-reviews name) name) (hash-try-get vc-review-submits name)))
  (define view (and review (hash-try-get vc-reviews review)))
  (and view (pair? (hash-ref view "records")) view))

(define (vc-review-pending-segment cx)
  (define view (vc-review-of cx))
  (and view (> (vc-review-pending-count view) 0)
       (string-append (number->string (vc-review-pending-count view)) " pending")))
(define (vc-review-viewed-segment cx)
  (define view (vc-review-of cx))
  (define files (and view (filter (lambda (record) (equal? (car record) "file")) (hash-ref view "records"))))
  (and files (pair? files)
       (string-append "viewed "
                      (number->string (length (filter (lambda (file) (equal? (vc-rf file 6) "viewed")) files)))
                      "/" (number->string (length files)))))
(define (vc-review-threads-segment cx)
  (define view (vc-review-of cx))
  (define counts (and view (vc-review-thread-counts view)))
  (and counts
       (string-append (number->string (car counts)) " open · " (number->string (cadr counts))
                      " resolved · " (number->string (caddr counts)) " outdated")))
(define-status-segment! "vc-review-pending" 'right 3 vc-review-pending-segment)
(define-status-segment! "vc-review-viewed" 'right 3 vc-review-viewed-segment)
(define-status-segment! "vc-review-threads" 'right 3 vc-review-threads-segment)

(define (vc-review-batch-segment cx)
  (define view (vc-review-of cx))
  (and view (pair? (hash-ref view "batch"))
       (string-append (number->string (length (hash-ref view "batch"))) " in batch")))
(define (vc-review-shown-segment cx)
  (define view (vc-review-of cx))
  (define mode (and view (hash-ref view "mode")))
  (cond
    [(equal? mode "commit")
     (string-append "commit " (number->string (+ 1 (hash-ref view "commit"))) "/"
                    (number->string (length (vc-review-of-kind view "commit"))))]
    [(equal? mode "since") "since my review"]
    [else #f]))
(define (vc-review-merge-segment cx)
  (define view (vc-review-of cx))
  (define merge (and view (pair? (vc-review-of-kind view "merge")) (car (vc-review-of-kind view "merge"))))
  (define word (if merge (vc-review-merge-word merge) ""))
  (and (not (equal? word "")) word))
(define-status-segment! "vc-review-batch" 'right 3 vc-review-batch-segment)
(define-status-segment! "vc-review-shown" 'right 3 vc-review-shown-segment)
(define-status-segment! "vc-review-merge" 'right 3 vc-review-merge-segment)

;; Faces by what a line says. A thread's lines begin with a bar, a changed line's with its
;; gutter, so these do not meet.
(define-face 'vc-section 'bold)
(define-face 'vc-avatar-0 'foreground "#0f1115" 'background "#c7a0ff")
(define-face 'vc-avatar-1 'foreground "#0f1115" 'background "#74b8ff")
(define-face 'vc-avatar-2 'foreground "#0f1115" 'background "#6ee7a8")
(define-face 'vc-avatar-3 'foreground "#0f1115" 'background "#f2c97d")
(define-face 'vc-avatar-4 'foreground "#0f1115" 'background "#ff8a8a")
(define-face 'vc-keycap 'foreground "#ffab7a" 'background "#1c2029")
(define (vc-review-colour name pattern face . group)
  (apply font-lock! name (list "mode" "vc-review-mode") pattern face group))
(vc-review-colour "vcr-ref" "^([#!][0-9]+)" 'info 1)
(vc-review-colour "vcr-title" "^[#!][0-9]+  (.*?)   (?:open|merged|closed)" 'vc-section 1)
(vc-review-colour "vcr-by" "^\\S+ → \\S+  by \\S \\S+  .*$" 'muted)
(vc-review-colour "vcr-branch" "^(\\S+) → \\S+  by .*$" 'success 1)
(vc-review-colour "vcr-base" "^\\S+ → (\\S+)  by .*$" 'keyword 1)
(vc-review-colour "vcr-state-open" "^[#!][0-9]+  .*?  ( open(?: draft)? ) .* \\S+/\\S+$" 'chip-success 1)
(vc-review-colour "vcr-state-merged" "^[#!][0-9]+  .*?  ( merged(?: draft)? ) .* \\S+/\\S+$" 'chip-info 1)
(vc-review-colour "vcr-state-closed" "^[#!][0-9]+  .*?  ( closed(?: draft)? ) .* \\S+/\\S+$" 'chip-error 1)
(vc-review-colour "vcr-forge" "^[#!][0-9]+  .*  ( [A-Za-z]+ ) \\S+/\\S+$" 'chip-muted 1)
(vc-review-colour "vcr-commit-chip" "^[#!][0-9]+  .* ( commit [0-9]+ of [0-9]+ )$" 'chip-muted 1)
(vc-review-colour "vcr-host" "^[#!][0-9]+  .*  ( [A-Za-z]+ ) (\\S+/\\S+)$" 'muted 2)
(vc-review-colour "vcr-checks-cap" "^\\S+ → \\S+  by .*  ( C ) checks$" 'vc-keycap 1)
;; A thread is a card: its lines, next to each other, are one box, with its bar down the left.
(vc-review-colour "vcr-card" "^  (?:┃|[▾▸] (?:✓ Resolved|Open)).*$" 'vc-card)
(vc-review-colour "vcr-card-bar" "^  (┃)" 'warning 1)
(vc-review-colour "vcr-card-bar-resolved" "^  [▾▸] (✓ Resolved)" 'success 1)
(vc-review-colour "vcr-number" "^( *[0-9]+)  [+−  ]" 'muted 1)
(vc-review-colour "vcr-passed" "^\\S+ → \\S+  by .*(✓ [0-9]+)" 'success 1)
(vc-review-colour "vcr-failed" "^\\S+ → \\S+  by .*(✗ [0-9]+ [^●]*?)(?:  ●| · |   C  checks| *$)" 'error 1)
(vc-review-colour "vcr-running" "^\\S+ → \\S+  by .*(● [0-9]+ running)" 'warning 1)
(vc-review-colour "vcr-shown" "^Showing .*$" 'info)
(vc-review-colour "vcr-details-card" "^ (?:Reviewers|Labels|Checks|Merge) +.*$" 'vc-card)
(vc-review-colour "vcr-details-label" "^ (Reviewers|Labels|Checks|Merge) " 'muted 1)
(vc-review-colour "vcr-reviewer-avatar" "([A-Z]) \\S+ [✓✗●] (?:approved|changes|requested)" 'vc-avatar-1 1)
(vc-review-colour "vcr-reviewer" "[A-Z] \\S+ (✓ approved)" 'success 1)
(vc-review-colour "vcr-reviewer-no" "[A-Z] \\S+ (✗ changes)" 'error 1)
(vc-review-colour "vcr-reviewer-ask" "[A-Z] \\S+ (● requested)" 'warning 1)
(vc-review-colour "vcr-details-labels" "^ Labels +(.*?) +$" 'keyword 1)
(vc-review-colour "vcr-details-passed" "^ Checks +(✓ [0-9]+)" 'success 1)
(vc-review-colour "vcr-details-failed" "^ Checks +.*?(✗ [0-9]+ [^●]*?)(?:  ●| +$)" 'error 1)
(vc-review-colour "vcr-details-running" "^ Checks +.*(● [0-9]+ running)" 'warning 1)
(vc-review-colour "vcr-details-blocked" "^ Merge +(Cannot .*?) +$" 'error 1)
(vc-review-colour "vcr-details" "^([▾▸] details$|  Description$|  Commits \\([0-9]+\\).*$)" 'muted 1)
(vc-review-colour "vcr-file" "^[▾▸] .*  (?:✓ viewed|○ not viewed).*$" 'info)
(vc-review-colour "vcr-viewed" "^[▾▸] .*(✓ viewed)" 'success 1)
(vc-review-colour "vcr-not-viewed" "^[▾▸] .*(○ not viewed.*)$" 'muted 1)
(vc-review-colour "vcr-author" "^  ┃ (?:  ↳ )?(\\S \\S+)" 'info 1)
;; The avatars: the initial of an author on a colour that goes with the letter.
(vc-review-colour "vcr-avatar-0" "^  ┃ (?:  ↳ )?([A-E]) \\S+" 'vc-avatar-0 1)
(vc-review-colour "vcr-avatar-1" "^  ┃ (?:  ↳ )?([F-J]) \\S+" 'vc-avatar-1 1)
(vc-review-colour "vcr-avatar-2" "^  ┃ (?:  ↳ )?([K-O]) \\S+" 'vc-avatar-2 1)
(vc-review-colour "vcr-avatar-3" "^  ┃ (?:  ↳ )?([P-T]) \\S+" 'vc-avatar-3 1)
(vc-review-colour "vcr-avatar-4" "^  ┃ (?:  ↳ )?([U-Z?]) \\S+" 'vc-avatar-4 1)
(vc-review-colour "vcr-by-avatar" "^\\S+ → \\S+  by ([A-Z?]) \\S+  " 'vc-avatar-1 1)
(vc-review-colour "vcr-meta" "^  ┃ (?:  ↳ )?\\S \\S+  (.*)$" 'muted 1)
(vc-review-colour "vcr-pending" "^  ┃ (?:  ↳ )?\\S \\S+ .*(pending)$" 'warning 1)
(vc-review-colour "vcr-resolved" "^  [▾▸] ✓ .*$" 'success)
(vc-review-colour "vcr-open-fold" "^  [▾▸] Open .*$" 'muted)
(vc-review-colour "vcr-suggestion" "^  ┃ ⇢ .*$" 'success)
(vc-review-colour "vcr-suggested-change" "^  ┃ +Suggested change$" 'muted)
(vc-review-colour "vcr-suggested-old" "^  ┃ {3,}− .*$" 'error)
(vc-review-colour "vcr-suggested-new" "^  ┃ {3,}\\+ .*$" 'success)
(vc-review-colour "vcr-hunk" "^@@.*$" 'diff-heading)
(vc-review-colour "vcr-note" "^Note: .*$" 'warning)
(vc-review-colour "vcr-section" "^(Discussion|Threads on files not shown.*|Pending, not on anything shown.*)$" 'info)

(define (vc-submit-colour name pattern face . group)
  (apply font-lock! name (list "mode" "vc-review-submit-mode") pattern face group))
(vc-submit-colour "vcs-label" "^(\\S+( request)?:)  " 'muted 1)
(vc-submit-colour "vcs-pending" "^Pending: +[0-9].*$" 'warning)
(vc-submit-colour "vcs-section" "^▾ .*$" 'info)
(vc-submit-colour "vcs-viewed" "^  ✓ .*$" 'success)
(vc-submit-colour "vcs-unviewed" "^  ○ .*$" 'muted)
(vc-submit-colour "vcs-note" "^Sent to .*$" 'muted)

;;; Commit (G4)

;; Commit runs the user's own Git, not the hardened one: it is a visible process whose
;; output is *vc-process*, and it runs the repository's hooks if the user has said so.
;; The message is a buffer, COMMIT_EDITMSG, a file in the git directory as Git's own is.
(define-major-mode "vc-commit-mode" "Commit message"
  "Write a commit message. C-c C-c commits, C-c C-k leaves it for later and M-p brings in an earlier message."
  (list "COMMIT_EDITMSG"))
;; It takes COMMIT_EDITMSG from git-commit-mode, so it keeps that mode's grammar and comments.
(set-setting-for! (list 'mode 'vc-commit-mode) 'grammar "gitcommit")
(set-setting-for! (list 'mode 'vc-commit-mode) 'comment-string "# %s")
(define-major-mode "vc-diff-mode" "Git diff" "Read what is staged, beside a commit message."
  (list "*vc-diff: staged*"))
(display-rule! "vc-diff" (list "name" "*vc-diff: staged*") (list "other-window" "split-right") 45 #f)

;; What is being written: its root, the status buffer it came from, what kind of commit,
;; the menu's arguments, the arguments the kind adds, and how far back M-p has gone.
(define vc-commit-state (hash))
(define (vc-commit-get key) (hash-try-get vc-commit-state key))
(define (vc-commit-set! pairs)
  (set! vc-commit-state
        (let loop ([left pairs] [now vc-commit-state])
          (if (null? left) now (loop (cddr left) (hash-insert now (car left) (cadr left)))))))

(define (vc-base-name path) (car (reverse (split-many path "/"))))

;; Remembered by repository in the data directory (project-data, whatever save-history
;; says), as "y" or "n": one question for each repository, kept from run to run. An answer
;; that an earlier version kept in the prompt history is still read.
(define (vc-hooks-answer root)
  (define kept (with-handler (lambda (failure) #f) (project-data root "vc-hooks")))
  (define found
    (filter (lambda (entry) (ends-with? entry (string-append " " root))) (prompt-history "vc-hooks")))
  (cond
    [(and (string? kept) (member kept (list "y" "n"))) kept]
    [(pair? found) (substring (car found) 0 1)]
    [else #f]))

(define (vc-comment-lines view)
  (define status (hash-ref view "status"))
  (define head (car status))
  (define branch (list-ref head 0))
  (define upstream (list-ref head 2))
  (define ahead (list-ref head 3))
  (string-append
   "# On " (if (equal? branch "") "a detached head" branch)
   (if (and (not (equal? upstream "")) (not (equal? ahead "0")))
       (string-append ", " ahead " ahead of " upstream)
       "")
   ".\n# " (vc-count-word (length (vc-section-entries (cdr status) "staged")))
   " staged. Lines starting with # are left out.\n"))

(define (vc-staged-text root)
  (define text (with-handler (lambda (failure) (to-string failure)) (vc-git-staged-diff root)))
  (if (equal? text "") "Nothing is staged.\n" text))

;; The message and the staged diff beside it: what was kept, if it was of this kind.
(define (vc-commit-open! cx name kind args)
  (define view (vc-view name))
  (define root (hash-ref view "root"))
  (define recent (hash-ref view "recent"))
  (define existing (buffer-id cx "COMMIT_EDITMSG"))
  (define kept
    (and existing (equal? (vc-commit-get "kind") kind) (equal? (vc-commit-get "root") root)))
  (cond
    [(and (member kind (list "amend" "reword")) (null? recent))
     (message! cx "Nothing to amend: there are no commits")]
    [else
     (when (and existing (not kept))
       (discard-buffer! cx existing (buffer-version cx existing)))
     (define message (if (equal? kind "create") "" (caddr (car recent))))
     (define path
       (if kept
           (buffer-file cx existing)
           (vc-git-write-message
            root "COMMIT_EDITMSG"
            (string-append (if (equal? message "") "\n" (string-append message "\n\n"))
                           (vc-comment-lines view)))))
     (vc-commit-set! (list "root" root "status" name "kind" kind "args" args "extra" (list) "back" -1 "then" #f))
     (set-buffer-text! cx "*vc-diff: staged*" (vc-staged-text root))
     (display-buffer cx "*vc-diff: staged*")
     (open-file! cx path)]))

;; A hook a push runs: the file pre-push, or one the settings give for that event.
(define (vc-pre-push? root hook)
  (if (starts-with? hook "hook.")
      (string-contains? (vc-git-hook-text root hook) "event = pre-push")
      (ends-with? hook "/pre-push")))

(define (vc-pushes-run? root hooks)
  (pair? (filter (lambda (hook) (vc-pre-push? root hook)) hooks)))

;; The answer counts for a push only if the pre-push hook was among those it was given of.
(define (vc-push-answer root)
  (and (equal? (with-handler (lambda (failure) #f) (project-data root "vc-hooks-push")) "shown")
       (vc-hooks-answer root)))

(define (vc-ask-hooks! cx root hooks command)
  (prompt!
   cx (string-append "Run this repository's hooks? " (string-join (map vc-base-name hooks) ", ")
                     " · asked once for " (vc-repo-name root) " ")
   command
   (list (list "y" "Yes, run them: as plain git would")
         (list "n" "Without hooks: hooks off for this repository")
         (list "v" "Show the hooks: open them read-only first"))))

;; What y, n and v do, for a commit and for a push: v shows the hooks and asks again, and
;; y and n are kept, with whether pre-push was among them, before going on.
(define (vc-take-hooks-answer! cx root command go)
  (define answer (prompt-answer cx))
  (cond
    [(equal? answer "v")
     (define hooks (vc-git-hooks root))
     (set-buffer-text!
      cx "*vc-hooks*"
      (string-join (map (lambda (path) (string-append "### " path "\n\n" (vc-git-hook-text root path)))
                        hooks)
                   "\n\n"))
     (display-buffer cx "*vc-hooks*")
     (vc-ask-hooks! cx root hooks command)]
    [(member answer (list "y" "n"))
     (with-handler (lambda (failure) (message! cx (string-append "The answer is not kept: " (to-string failure))))
                   (project-data-set! root "vc-hooks" answer)
                   (project-data-set! root "vc-hooks-push"
                                      (if (vc-pushes-run? root (vc-git-hooks root)) "shown" "not shown")))
     (prompt-history-add! cx "vc-hooks" (string-append answer " " root))
     (go)]
    [else (message! cx "Answer y, n or v")]))

(define (vc-commit-text cx)
  (define id (buffer-id cx "COMMIT_EDITMSG"))
  (and id (buffer-substring-of cx id 0 (buffer-size-of cx id))))

;; Whether a message holds anything but blank and comment lines.
(define (vc-message-empty? text)
  (null? (filter (lambda (line) (not (or (starts-with? line "#") (equal? (trim line) ""))))
                 (split-many text "\n"))))

(define (vc-kind-flags kind)
  (cond [(equal? kind "amend") (list "--amend")]
        [(equal? kind "reword") (list "--amend" "--only")]
        [(equal? kind "extend") (list "--amend" "--no-edit")]
        [else (vc-commit-get "extra")]))

;; Asks about hooks if they would run and nothing is known, and otherwise commits.
(define (vc-commit-go! cx)
  (define root (vc-commit-get "root"))
  (define kind (and root (vc-commit-get "kind")))
  (define args (if root (vc-commit-get "args") (list)))
  (define writes (and kind (member kind (list "create" "amend" "reword"))))
  (define text (and writes (vc-commit-text cx)))
  (define hooks
    (if (and root (not (and kind (starts-with? kind "jj-"))) (not (member "--no-verify" args)))
        (with-handler (lambda (failure) (list)) (vc-git-hooks root))
        (list)))
  (define known (and root (vc-hooks-answer root)))
  (cond
    [(and root kind (starts-with? kind "jj-")) (vc-jj-commit-go! cx root kind args)]
    [(not root) (message! cx "No commit is being written: c in the status buffer starts one")]
    [(and writes (not text)) (message! cx "The message buffer is gone: c starts again")]
    [(and writes (vc-message-empty? text)) (message! cx "Nothing to commit with: the message is empty")]
    [(and (pair? hooks) (not known)) (vc-ask-hooks! cx root hooks "vc-commit-hooks")]
    [else
     (define file (and writes (vc-git-write-message root "VYNE_COMMIT_MSG" text)))
     (define command
       (append
        (list "/usr/bin/env" "-u" "GIT_DIR" "-u" "GIT_WORK_TREE" "-u" "GIT_INDEX_FILE"
              "-u" "GIT_COMMON_DIR" "-u" "GIT_OBJECT_DIRECTORY" "-u" "GIT_NAMESPACE"
              "GIT_EDITOR=true" "GIT_TERMINAL_PROMPT=0" "VYNE_OFF=false" "git" "-C" root)
        ;; core.hooksPath for the hooks that are files, and one more for each the settings
        ;; give, which takes a name with = in it as -c does not.
        (if (and (pair? hooks) (equal? known "n"))
            (append (list "-c" "core.hooksPath=/dev/null")
                    (map (lambda (hook) (string-append "--config-env=" hook ".enabled=VYNE_OFF"))
                         (filter (lambda (hook) (starts-with? hook "hook.")) hooks)))
            (list))
        (list "commit" "--cleanup=strip")
        (if file (list "-F" file) (list))
        (vc-kind-flags kind)
        args))
     (set-buffer-text! cx "*vc-process*" (string-append "$ " (string-join (drop command 16) " ") "\n\n"))
     (start-process! cx "*vc-process*" command root "vc-commit-ended" #f)
     (message! cx "Committing...")]))

(define-command "vc-commit-finish" "vc"
  "Commit with the message of this buffer. Lines that start with # are left out."
  "M-x v c - c o m m i t - f i n i s h RET"
  (lambda (cx) (vc-commit-go! cx)))

(define-command "vc-commit-hooks" "vc"
  "Take the answer to whether this repository's hooks run when it is committed to: y, n (and keep them off) or v to see them."
  "M-x v c - c o m m i t - h o o k s RET"
  (lambda (cx)
    (define root (vc-commit-get "root"))
    (if (and (prompt-answer cx) root)
        (vc-take-hooks-answer! cx root "vc-commit-hooks" (lambda () (vc-commit-go! cx)))
        (message! cx "No commit is waiting"))))

(define-command "vc-push-hooks" "vc"
  "Take the answer to whether this repository's hooks run when it is pushed from: y, n (and keep them off) or v to see them."
  "M-x v c - p u s h - h o o k s RET"
  (lambda (cx)
    (define waiting vc-push-waiting)
    (if (and (prompt-answer cx) waiting)
        (vc-take-hooks-answer! cx (car waiting) "vc-push-hooks"
                               (lambda ()
                                 (set! vc-push-waiting #f)
                                 (apply vc-run! (cons cx waiting))))
        (message! cx "No push is waiting"))))

(define (vc-commit-done! cx)
  (define status (vc-commit-get "status"))
  (define then (vc-commit-get "then"))
  (define root (vc-commit-get "root"))
  (for-each (lambda (name)
              (define id (buffer-id cx name))
              (when id (discard-buffer! cx id (buffer-version cx id))))
            (list "COMMIT_EDITMSG" "*vc-diff: staged*"))
  (set! vc-commit-state (hash))
  (when (and status (vc-view status) (buffer-id cx status))
    (vc-reload! cx status)
    (display-buffer cx status))
  (message! cx "Committed")
  (when (equal? then "continue") (vc-reword-continue! cx root)))

;; Run by Vyne as the commit ends, told whether it exited, and with what code.
(define-command "vc-commit-ended" "vc"
  "Look at how a commit ended: if it did, the message is closed and the status read again, and if not, its output is shown and the message kept."
  "M-x v c - c o m m i t - e n d e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (equal? (car data) "ended"))
      (if (and (equal? (list-ref data 2) "exited") (equal? (list-ref data 3) "0"))
          (vc-commit-done! cx)
          (begin
            (display-buffer cx "*vc-process*")
            (message! cx "The commit failed; the message is kept"))))))

(define-command "vc-commit-cancel" "vc"
  "Leave writing a commit, keeping the text for the next commit."
  "C-c C-k"
  (lambda (cx)
    (define status (vc-commit-get "status"))
    (define diff (buffer-id cx "*vc-diff: staged*"))
    (when diff (kill-buffer! cx diff))
    (cond
      [(let ([kind (vc-commit-get "kind")]) (and kind (starts-with? kind "jj-")))
       (define id (buffer-id cx "COMMIT_EDITMSG"))
       (when id (discard-buffer! cx id (buffer-version cx id)))
       (set! vc-commit-state (hash))
       (when (and status (buffer-id cx status)) (display-buffer cx status))
       (message! cx "Left as it was")]
      [(equal? (vc-commit-get "then") "continue")
       ;; A reword at a rebase's stop: the message stays as it is, and the rebase goes on.
       (define root (vc-commit-get "root"))
       (define id (buffer-id cx "COMMIT_EDITMSG"))
       (when id (discard-buffer! cx id (buffer-version cx id)))
       (set! vc-commit-state (hash))
       (vc-reword-continue! cx root)]
      [else
       (when (and status (buffer-id cx status)) (display-buffer cx status))
       (message! cx "Commit left; its text is kept for the next one")])))

;;; A reword at a rebase's stop (G8b)

;; Rust says a stop is at a commit the todo reworded (vctodo.rs); the message of that commit
;; opens in the commit buffer, kind reword. C-c C-c amends it and C-c C-k leaves it, and
;; either goes on with the rebase through the helper of continue (vcremote.rs).
(define (vc-reword-open! cx root message)
  (define existing (buffer-id cx "COMMIT_EDITMSG"))
  (when existing (discard-buffer! cx existing (buffer-version cx existing)))
  (define path
    (vc-git-write-message
     root "COMMIT_EDITMSG"
     (string-append (if (equal? message "") "\n" (string-append message "\n\n"))
                    "# Rewording a commit of the rebase. Lines starting with # are left out.\n"
                    "# C-c C-c amends the message and goes on; C-c C-k goes on with it as it is.\n")))
  (vc-commit-set! (list "root" root "status" (string-append "*vc: " (vc-repo-name root) "*")
                        "kind" "reword" "args" (list) "extra" (list) "back" -1 "then" "continue"))
  (open-file! cx path))

(define (vc-reword-continue! cx root)
  (when root
    (vc-run! cx root "continue" (list) "" "" "")
    (vc-process-show! cx root)))

(define-command "vc-commit-earlier" "vc"
  "Put the message of an earlier commit in place of the one written, going one commit further back each time."
  "M-x v c - c o m m i t - e a r l i e r RET"
  (lambda (cx)
    (define root (vc-commit-get "root"))
    (define id (buffer-id cx "COMMIT_EDITMSG"))
    (define recent (if root (vc-recent root) (list)))
    (define at (if root (+ (vc-commit-get "back") 1) 0))
    (cond
      [(not (and root id)) (message! cx "No commit is being written")]
      [(>= at (length recent)) (message! cx "No earlier message")]
      [else
       (define comments (search-text cx id "# On " 0))
       (replace! cx 0 (if comments (car comments) (buffer-size-of cx id))
                 (string-append (caddr (list-ref recent at)) "\n\n"))
       (vc-commit-set! (list "back" at))])))

(define (vc-commit-staged-count view)
  (length (vc-section-entries (cdr (hash-ref view "status")) "staged")))

;; Starts a commit of a kind from the status buffer.
(define (vc-commit-begin! cx kind args)
  (vc-commit-set! (list "then" #f))
  (define name (buffer-name cx))
  (define view (vc-view name))
  (cond
    [(not view) (message! cx "Commit from a status buffer: C-x g")]
    [(and (member kind (list "create" "fixup" "squash"))
          (= (vc-commit-staged-count view) 0)
          (not (member "--all" args)) (not (member "--allow-empty" args)))
     (message! cx "Nothing is staged: s stages, and - a commits what changed")]
    [(member kind (list "fixup" "squash"))
     (define recent (hash-ref view "recent"))
     (if (null? recent)
         (message! cx "There is no commit to fix")
         (prompt-with-data!
          cx (if (equal? kind "fixup") "Fixup commit: " "Squash into commit: ") "vc-commit-pick"
          (map (lambda (row) (list (car row) (cadr row))) recent)
          (append (list kind (hash-ref view "root") name) args)))]
    [(equal? kind "extend")
     (vc-commit-set! (list "root" (hash-ref view "root") "status" name "kind" kind "args" args "extra" (list)))
     (vc-commit-go! cx)]
    [else (vc-commit-open! cx name kind args)]))

(define-command "vc-commit-pick" "vc"
  "Take the commit a fixup or squash is for."
  "M-x v c - c o m m i t - p i c k RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not (and answer (pair? data))) (message! cx "Nothing committed")]
      [(not (member answer (map car (vc-recent (cadr data))))) (message! cx "Not one of the recent commits")]
      [else
       (vc-commit-set! (list "root" (cadr data) "status" (caddr data) "kind" (car data)
                             "args" (cdddr data)
                             "extra" (list (string-append "--" (car data) "=" answer) "--no-edit")))
       (vc-commit-go! cx)])))

(define-menu 'vc-commit-menu "Commit" "Make a commit from the status buffer."
  (list
   (list "Arguments"
         (menu-switch "- a" "stage all modified files" "--all")
         (menu-switch "- s" "add Signed-off-by" "--signoff")
         (menu-switch "- n" "skip hooks" "--no-verify")
         (menu-switch "- e" "allow an empty commit" "--allow-empty"))
   (list "Create"
         (menu-action "c" "commit" (lambda (cx arguments) (vc-commit-begin! cx "create" arguments)))
         (menu-action "e" "extend"
                      (lambda (cx arguments) (vc-commit-begin! cx "extend" arguments))))
   (list "Edit HEAD"
         (menu-action "a" "amend" (lambda (cx arguments) (vc-commit-begin! cx "amend" arguments)))
         (menu-action "w" "reword"
                      (lambda (cx arguments) (vc-commit-begin! cx "reword" arguments)))
         (menu-action "f" "fixup..." (lambda (cx arguments) (vc-commit-begin! cx "fixup" arguments)))
         (menu-action "s" "squash..." (lambda (cx arguments) (vc-commit-begin! cx "squash" arguments))))))

(bind-key-in "vc-commit-mode" "C-c C-c" "vc-commit-finish")
(bind-key-in "vc-commit-mode" "C-c C-k" "vc-commit-cancel")
(bind-key-in "vc-commit-mode" "M-p" "vc-commit-earlier")
(bind-key-in "vc-status-mode" "c" "vc-commit-menu")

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

;; The status buffer's colours; the lines of hunks have theirs from Rust.
(define (vc-colour name pattern face . group)
  ;; By name, so that the status buffer of a Jujutsu repository, which is also *vc: <repo>*,
  ;; has them too.
  (apply font-lock! name (list "pattern" "^\\*vc: ") pattern face group))
(vc-colour "vc-head" "^(Head:|Upstream:|Pull:)" 'muted 1)
(vc-colour "vc-branch" "^Head:\\s+(\\S+)" 'success 1)
(vc-colour "vc-upstream" "^Upstream:\\s+(\\S+)" 'info 1)
(vc-colour "vc-operation" "^(Rebasing:|Merging:|Cherry-picking:|Reverting:|Bisecting:).*$" 'warning)
(vc-colour "vc-ahead" "^Upstream:.*(↑[0-9]+)" 'success 1)
(vc-colour "vc-behind" "^Upstream:.*(↓[0-9]+)" 'muted 1)
(vc-colour "vc-section" "^[▾▸] [A-Z].*$" 'vc-heading)
(vc-colour "vc-section-count" "^[▾▸] [A-Z].* (\\([0-9]+\\))$" 'muted 1)
;; Over the colour, the headings are bold, at the size of the text.
;; For a theme that has none of its own: a key on the key bar is a cap, and a table's group a blue heading.
(define-face 'vc-heading 'foreground "#74b8ff" 'bold)
(vc-colour "vc-section-size" "^[▾▸] [A-Z].*$" 'vc-section)
(vc-colour "vc-kind" "^[▾▸ ] +(modified|new file|new|added|deleted|renamed|copied|typechange|changed|unmerged) " 'muted 1)
(vc-colour "vc-counts" "  \\+[0-9]+ −[0-9]+$" 'subtle)
(vc-colour "vc-hunk" "^  @@.*$" 'diff-heading)
(vc-colour "vc-note" "^    \\(no text changes\\)$" 'muted)

;; The staged diff beside a message: plain text, coloured by its signs.
(define (vc-diff-colour name pattern face)
  (font-lock! name (list "mode" "vc-diff-mode") pattern face))
(vc-diff-colour "vc-diff-file" "^diff --git .*$" 'link)
(vc-diff-colour "vc-diff-hunk" "^@@.*$" 'accent)
(vc-diff-colour "vc-diff-added" "^\\+.*$" 'git-added)
(vc-diff-colour "vc-diff-removed" "^-.*$" 'git-removed)

;;; Look (D1)

(set-setting-for! (list 'mode 'vc-status-mode) 'line-numbers 'off)
(set-setting-for! (list 'mode 'vc-diff-mode) 'line-numbers 'off)
(bind-key-in "vc-status-mode" "?" "describe-mode")
(bind-key-in "vc-diff-mode" "?" "describe-mode")

;; The repository of a vc buffer, or #f.
(define (vc-root-of cx)
  (define name (buffer-name cx))
  (define diff (hash-try-get vc-diff-views name))
  (cond
    [(vc-view name) (hash-ref (vc-view name) "root")]
    [(vc-jj-view name) (hash-ref (vc-jj-view name) "root")]
    [(hash-try-get vc-jj-lists name) (hash-ref (hash-try-get vc-jj-lists name) "root")]
    [(vc-log-view name) (hash-ref (vc-log-view name) "root")]
    [diff (hash-ref diff "root")]
    [(vc-blame-view name) (hash-ref (vc-blame-view name) "root")]
    [(vc-bisect-view name) (hash-ref (vc-bisect-view name) "root")]
    [(vc-stash-view name) (hash-ref (vc-stash-view name) "root")]
    [(vc-cf-view name) (hash-ref (vc-cf-view name) "root")]
    [(and (equal? name vc-rebase-name) (vc-rebase-get "root")) (vc-rebase-get "root")]
    [(member name (list "COMMIT_EDITMSG" "*vc-diff: staged*")) (vc-commit-get "root")]
    [else #f]))

;; The status line's item: the repository, its branch and how far ahead, how many lines
;; are chosen while the region is in a hunk, and in a message the summary's length.
(define (vc-segment-parts cx)
  (define root (vc-root-of cx))
  (define name (buffer-name cx))
  (define view (and root (vc-view (string-append "*vc: " (vc-repo-name root) "*"))))
  (define head (and view (car (hash-ref view "status"))))
  (define branch (and head (if (equal? (list-ref head 0) "") "detached" (list-ref head 0))))
  (define ahead (and head (not (equal? (list-ref head 3) "0")) (list-ref head 3)))
  (define region (and (vc-view name) (mark-active? cx) (vc-region-lines cx name)))
  (define jj (and root (vc-jj-segment root)))
  (and root
       (list (vc-repo-name root)
             (if jj (car jj) (and branch (string-append branch (if ahead (string-append " ↑" ahead) ""))))
             (and jj (cadr jj))
             (and (pair? region)
                  (string-append (number->string (length (cadddr region))) " lines chosen"))
             (and (equal? name "COMMIT_EDITMSG")
                  (string-append
                   (number->string (string-length (buffer-substring cx (line-start cx 0) (line-end cx 0))))
                   " / 72")))))
;; The repository is plain text, as the project is; what follows is a chip each (a segment named
;; vc-... is drawn as one).
(define-status-segment! "repo" 'left 4
  (lambda (cx)
    (define parts (vc-segment-parts cx))
    (define project (current-project cx))
    (and parts (not (equal? (car parts) (and project (project-name project)))) (car parts))))
(define (vc-listed-count cx what one many)
  (define state (ui-state (buffer-name cx)))
  (and state (equal? (hash-try-get state 'what) what)
       (let ([n (length (hash-ref state 'rows))])
         (and (> n 0) (string-append (number->string n) " " (if (= n 1) one many))))))
(define-status-segment! "vc-chips" 'right 3
  (lambda (cx)
    (define parts (vc-segment-parts cx))
    (vc-chips (append (if parts (cdr parts) (list))
                      (list (vc-listed-count cx "branches" "branch" "branches")
                            (vc-listed-count cx "worktrees" "worktree" "worktrees"))))))

;;; Blame (G11)

;; Blame turns a file's buffer into one to read: each line has in its margin the commit,
;; author and age it last changed in, written as the first line of each run of lines from
;; one commit, and under the line the cursor is on, what that commit was. Rust asks Git
;; (`git blame --porcelain`, on a task) and parses it (vcblame.rs); the unsaved text of the
;; buffer is blamed too, and the lines it changed are marked not committed. `b` goes to
;; the file as it was before the commit of the line, in a buffer of its own.
;; The margin carries the line numbers, right of the commit, so the gutter's are off.
(set-setting-for! (list 'mode 'vc-blame-mode) 'line-numbers 'off)
(define-minor-mode 'vc-blame-mode "blame"
  "Each line of the file has the commit, author and age of its last change in the margin. RET shows the commit, p opens its pull request, b blames the line before it and B goes back to the newest, n and N move between authors, c copies the hash and q leaves blame.")

;; By buffer name: the root, the path in the repository, the revision blamed ("" for what is
;; in the buffer), the buffer blame began in, the history buffers b made (in that buffer's),
;; the major mode and whether it was read-only before, and what was read: the groups (see
;; vc-git-blame), the blank margin, the number of lines, and the span of lines with a margin.
(define vc-blame-views (hash))
(define vc-blame-count 0)
;; The most lines that have a margin at once: those about the cursor, which follows it. A
;; buffer holds at most 5000 decorations and a line takes up to five.
(define vc-blame-reach 800)

(define (vc-blame-view name) (hash-try-get vc-blame-views name))
(define (vc-blame-put! name key value)
  (when (vc-blame-view name)
    (set! vc-blame-views (hash-insert vc-blame-views name (hash-insert (vc-blame-view name) key value)))))

;; The group of lines that line is in, or #f.
(define (vc-blame-group-at view line)
  (let loop ([left (hash-ref view "groups")])
    (cond
      [(null? left) #f]
      [(and (>= line (string->number (car (car left))))
            (< line (+ (string->number (car (car left))) (string->number (cadr (car left))))))
       (car left)]
      [else (loop (cdr left))])))

(define (vc-blame-uncommitted? group) (equal? (list-ref group 10) "uncommitted"))

;; The margin of every line within reach of `center`, written once, and taken back first. It
;; is drawn in pieces, each with the face of what it holds (the commit, the author, the
;; age, the pull request), and ends with the line's number: the number of the buffer's own
;; gutter is off while blame is, so that it stands right of the margin, as in the canvas.
;; shortcut: a line out of reach has neither margin nor number until the cursor goes there.
(define vc-blame-keys (list "blame-hash" "blame-who" "blame-age" "blame-pr" "blame-num"))

;; The widths of the author, age and pull request columns of the margin Rust wrote: the age
;; and the pull request are as wide as the widest, and the author takes what is left.
(define (vc-blame-columns view)
  (define groups (hash-ref view "groups"))
  (define (widest index)
    (apply max 0 (map (lambda (group) (string-length (list-ref group index))) groups)))
  (define age (widest 5))
  (define pull (widest 6))
  (list (max 0 (- (string-length (hash-ref view "blank")) 12 age pull)) age pull))

(define (vc-blame-pad-left text width)
  (if (>= (string-length text) width) text (vc-blame-pad-left (string-append " " text) width)))

(define (vc-blame-piece! cx name key line margin from-column to-column face uncommitted tint)
  (define which (if uncommitted "new" face))
  (decorate-line! cx name key line 'margin (substring margin from-column to-column)
                  (string->symbol (string-append "vc-blame-" which "-" tint))))

(define (vc-blame-margins! cx name center)
  (define view (vc-blame-view name))
  (define total (hash-ref view "lines"))
  (define from (max 0 (min (- center (quotient vc-blame-reach 2)) (- total vc-blame-reach))))
  (define to (min total (+ from vc-blame-reach)))
  (define columns (vc-blame-columns view))
  (define digits (max 3 (string-length (number->string total))))
  (define blank (hash-ref view "blank"))
  (for-each (lambda (key) (undecorate! cx name key)) vc-blame-keys)
  (define parity 0)
  (for-each
   (lambda (group)
     (set! parity (- 3 parity))
     (define tint (if (= parity 3) "1" "2"))
     (define start (string->number (car group)))
     (define end (+ start (string->number (cadr group))))
     (define margin (list-ref group 11))
     (define uncommitted (vc-blame-uncommitted? group))
     (define author (+ 8 (car columns) 1))
     (define age (+ author (cadr columns) 1))
     (let loop ([line (max start from)])
       (when (and (< line end) (< line to))
         (if (= line start)
             (begin
               (vc-blame-piece! cx name "blame-hash" line margin 0 8 "hash" uncommitted tint)
               (vc-blame-piece! cx name "blame-who" line margin 8 author "who" uncommitted tint)
               (vc-blame-piece! cx name "blame-age" line margin author age "age" uncommitted tint)
               (vc-blame-piece! cx name "blame-pr" line margin age (string-length margin) "pr" uncommitted tint))
             (decorate-line! cx name "blame-hash" line 'margin blank
                             (string->symbol (string-append "vc-blame-who-" tint))))
         (decorate-line! cx name "blame-num" line 'margin
                         (string-append (vc-blame-pad-left (number->string (+ line 1)) digits) "  ") 'subtle)
         (loop (+ line 1)))))
   (hash-ref view "groups"))
  (vc-blame-put! name "from" from)
  (vc-blame-put! name "to" to))

;; The hints under the detail of a line, as many as the width of the window holds: in full,
;; shortened, or only the commit; a line not committed has none.
(define (vc-blame-hints group width)
  (define pull (list-ref group 6))
  (define (join parts) (string-join (filter (lambda (part) part) parts) " · "))
  (define choices
    (list
     (string-append "  " (join (list "RET shows the commit" (and (not (equal? pull "")) (string-append "p opens " pull)) "b blames the line before it")))
     (string-append "  " (join (list "RET commit" (and (not (equal? pull "")) (string-append "p " pull)) "b before")))
     "  RET commit · b before"
     "  RET commit"))
  (let loop ([left choices])
    (cond [(null? left) ""]
          [(<= (string-length (car left)) (- width 1)) (car left)]
          [else (loop (cdr left))])))

;; Words in a face of their own in a row drawn below a line (the client reads the two marks).
(define (vc-span face words)
  (string-append (string (integer->char 1)) face (string (integer->char 2)) words))

(define (vc-blame-detail-text group)
  (cond
    [(vc-blame-uncommitted? group) "  Not committed yet: this line is new or changed in the buffer"]
    [else
     (string-append "  " (vc-span "number" (list-ref group 3)) " " (vc-span "vc-card-bold" (list-ref group 4))
                    "  " (vc-span "vc-card-muted" (list-ref group 5))
                    (if (equal? (list-ref group 6) "") "" (string-append "  " (vc-span "info" (list-ref group 6)))))]))

;; Under the cursor's line, what its commit was: its id, author, age and pull request, the
;; subject, and the keys, each on a row of its own.
(define (vc-blame-detail! cx name line)
  (define view (vc-blame-view name))
  (define group (vc-blame-group-at view line))
  (undecorate! cx name "blame-detail")
  (undecorate! cx name "blame-subject")
  (undecorate! cx name "blame-hints")
  (when group
    ;; The card stands right of the margin and the number, as a box of rows in one fill.
    (define pad (vc-blame-pad-left "" (+ (string-length (hash-ref view "blank"))
                                         (max 3 (string-length (number->string (hash-ref view "lines"))))
                                         2)))
    (decorate-line! cx name "blame-detail" line 'below (string-append pad (vc-blame-detail-text group)) 'vc-card)
    (unless (vc-blame-uncommitted? group)
      (decorate-line! cx name "blame-subject" line 'below (string-append pad "  " (list-ref group 7)) 'vc-card-bold)
      (let ([hints (vc-blame-hints group (max 20 (- (or (window-width cx (current-window cx)) 100)
                                                    (string-length pad))))])
        (unless (equal? hints "")
          (decorate-line! cx name "blame-hints" line 'below (string-append pad hints) 'vc-card-muted))))))

;; From the key bar's tick: the detail follows the cursor, and the margins go with it when
;; it nears the end of those drawn.
(define (vc-blame-follow! cx)
  (define name (buffer-name cx))
  (define view (vc-blame-view name))
  (when (and view (hash-ref view "ready"))
    (define line (vc-current-line cx))
    (define width (or (window-width cx (current-window cx)) 100))
    (unless (and (equal? line (hash-ref view "line")) (equal? width (hash-try-get view "width")))
      (vc-blame-put! name "line" line)
      (vc-blame-put! name "width" width)
      (when (or (and (> (hash-ref view "from") 0) (< line (+ (hash-ref view "from") 150)))
                (and (< (hash-ref view "to") (hash-ref view "lines")) (> line (- (hash-ref view "to") 150))))
        (vc-blame-margins! cx name line))
      (vc-blame-detail! cx name line))))

(define (vc-blame-text lines) (if (null? lines) "" (string-append (string-join lines "\n") "\n")))

;; Reads the blame of a revision on a task; `contents` is the text of the buffer, or "".
(define (vc-blame-read! cx name contents)
  (define view (vc-blame-view name))
  (define root (hash-ref view "root"))
  (define path (hash-ref view "path"))
  (define rev (hash-ref view "rev"))
  (define generation (number->string (hash-ref view "gen")))
  (start-task! cx "vc blame" "vc-blame-done"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name generation "failed" (vc-g7-plain failure)))
                  (let ([rows (vc-git-blame root path rev contents)])
                    (append (list name generation "ok" (number->string (length (car rows))) (car (cadr rows)))
                            (car rows)
                            (apply append (cddr rows))))))))

(define (vc-blame-begin! cx name root path rev origin contents)
  (set! vc-blame-count (+ vc-blame-count 1))
  (set! vc-blame-views
        (hash-insert vc-blame-views name
                     (hash "root" root "path" path "rev" rev "origin" origin "chain" (list)
                           "major" (major-mode cx) "was" (buffer-read-only? cx (buffer-id cx name))
                           "groups" (list) "blank" "" "lines" 0 "from" 0 "to" 0 "line" -1
                           "center" (if (buffer-id cx name) (vc-current-line cx) 0)
                           "ready" #f "gen" vc-blame-count)))
  (vc-blame-read! cx name contents))

(define-command "vc-blame" "vc"
  "Show who last changed each line of this file: the commit, author and age in the margin, and under the cursor's line what the commit was. Lines changed in the buffer and not committed say so. RET shows the commit, b blames the line before it, and q leaves blame."
  "C-x v g"
  (lambda (cx)
    (define name (buffer-name cx))
    (define id (buffer-id cx name))
    (define file (and id (buffer-file cx id)))
    (define found (and file (with-handler (lambda (failure) #f) (vc-root (default-directory cx)))))
    (define root (and found (car found)))
    (define prefix (and root (if (ends-with? root "/") root (string-append root "/"))))
    (cond
      [(vc-blame-view name) (message! cx "Blame is on: q leaves it")]
      [(not file) (message! cx "Blame is of a file: this buffer is not one")]
      [(not root) (message! cx "Not in a repository")]
      [(not (starts-with? file prefix)) (message! cx "This file is not in the working tree of its repository")]
      [(= (buffer-size cx) 0) (message! cx "Nothing to blame: the buffer is empty")]
      [else
       (define major (major-mode cx))
       (vc-blame-begin! cx name root (substring file (string-length prefix) (string-length file)) "" name
                        (buffer-substring cx 0 (buffer-size cx)))
       (set-minor-mode! cx 'vc-blame-mode #t)
       (set-buffer-state-of! cx id #t major)
       (vc-keys-update! cx)
       (message! cx "Reading the blame...")])))

(define-command "vc-blame-done" "vc"
  "Draw the blame a task has read, in the buffer that asked."
  "M-x v c - b l a m e - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (define view (vc-blame-view name))
    (cond
      [(or (not view) (not (equal? (cadr data) (number->string (hash-ref view "gen"))))) #f]
      [(equal? (caddr data) "failed")
       (message! cx (string-append "Blame: " (cadddr data)))
       (vc-blame-forget! cx name)]
      [else
       (define count (string->number (cadddr data)))
       (define rest (list-tail data 4))
       (define lines (take (cdr rest) count))
       (define history (not (equal? name (hash-ref view "origin"))))
       (vc-blame-put! name "blank" (car rest))
       (vc-blame-put! name "lines" count)
       (vc-blame-put! name "groups" (vc-log-chunks (list-tail (cdr rest) count) 12))
       (vc-blame-put! name "ready" #t)
       (vc-blame-put! name "line" -1)
       (when history
         ;; The line b came from, where this version still has it: the nearest line of
         ;; the same text, else the line of the same number.
         (define want (hash-try-get view "want"))
         (define at
           (if (and want (pair? lines))
               (let loop ([distance 0])
                 (define before (- (car want) distance))
                 (define after (+ (car want) distance))
                 (cond
                   [(and (< before 0) (>= after (length lines))) (min (car want) (- (length lines) 1))]
                   [(and (>= before 0) (< before (length lines)) (equal? (list-ref lines before) (cadr want))) before]
                   [(and (< after (length lines)) (equal? (list-ref lines after) (cadr want))) after]
                   [else (loop (+ distance 1))]))
               0))
         (vc-blame-put! name "center" at)
         (refresh-buffer-text-at! cx name (vc-blame-text lines) at)
         (define id (buffer-id cx name))
         (when id
           (set-buffer-state-of! cx id #t (hash-ref view "major"))
           (set-minor-mode-of! cx id "vc-blame-mode" #t)))
       (vc-blame-margins! cx name (hash-ref (vc-blame-view name) "center"))
       (message! cx (string-append (hash-ref view "path")
                                   (if (equal? (hash-ref view "rev") "") "" (string-append " at " (substring (hash-ref view "rev") 0 7)))
                                   ": blame read, "
                                   (number->string (length (hash-ref (vc-blame-view name) "groups"))) " runs of lines"))])))

;; Takes blame off a buffer: its margins, its detail and its mode, and a history buffer goes.
(define (vc-blame-forget! cx name)
  (define view (vc-blame-view name))
  (when view
    (define id (buffer-id cx name))
    (for-each (lambda (key) (undecorate! cx name key))
              (append vc-blame-keys (list "blame-detail" "blame-subject" "blame-hints")))
    (set! vc-blame-views (hash-insert vc-blame-views name #f))
    (when id
      (if (equal? name (hash-ref view "origin"))
          (begin (set-minor-mode-of! cx id "vc-blame-mode" #f)
                 (set-buffer-state-of! cx id (hash-ref view "was") (hash-ref view "major")))
          (kill-buffer! cx id)))))

;; The history buffers of an origin go, and the origin is shown.
(define (vc-blame-newest! cx name)
  (define view (vc-blame-view name))
  (define origin (hash-ref view "origin"))
  (define top (vc-blame-view origin))
  (when top
    (for-each (lambda (other) (vc-blame-forget! cx other)) (hash-ref top "chain"))
    (vc-blame-put! origin "chain" (list))
    (vc-blame-put! origin "line" -1)
    (display-buffer cx origin)))

(define-command "vc-blame-newest" "vc" "Go back to the file blamed as it is, closing the older versions that b opened." "B"
  (lambda (cx)
    (define view (vc-blame-view (buffer-name cx)))
    (cond [(not view) (message! cx "Blame is not on")]
          [(null? (hash-ref (vc-blame-view (hash-ref view "origin")) "chain")) (message! cx "This is the newest")]
          [else (vc-blame-newest! cx (buffer-name cx))])))

(define-command "vc-blame-leave" "vc" "Leave blame: the margins go, and the older versions b opened with them." "q"
  (lambda (cx)
    (define name (buffer-name cx))
    (define view (vc-blame-view name))
    (cond
      [(not view) (message! cx "Blame is not on")]
      [else
       (define origin (hash-ref view "origin"))
       (vc-blame-newest! cx name)
       (vc-blame-forget! cx origin)
       (vc-keys-update! cx)
       (message! cx "Blame is off")])))

(define (vc-blame-here cx)
  (define view (vc-blame-view (buffer-name cx)))
  (cond [(not view) (message! cx "Blame is not on: C-x g b turns it on") #f]
        [(not (hash-ref view "ready")) (message! cx "Blame is still being read") #f]
        [else (let ([group (vc-blame-group-at view (vc-current-line cx))])
                (or group (begin (message! cx "No blame for this line") #f)))]))

(define-command "vc-blame-show" "vc" "Show the commit of the line at point, as the log does." "RET"
  (lambda (cx)
    (define group (vc-blame-here cx))
    (cond
      [(not group) #f]
      [(vc-blame-uncommitted? group) (message! cx "Not committed yet: there is no commit to show")]
      [else (vc-diff-start! cx (hash-ref (vc-blame-view (buffer-name cx)) "root") "commit" (list-ref group 2) (list) (list-ref group 3))])))

(define-command "vc-blame-copy" "vc" "Copy the full hash of the commit of the line at point." "c"
  (lambda (cx)
    (define group (vc-blame-here cx))
    (cond
      [(not group) #f]
      [(vc-blame-uncommitted? group) (message! cx "Not committed yet: there is no hash")]
      [else (copy! cx (map (lambda (one) (list-ref group 2)) (selections cx)))
            (message! cx (string-append "Copied " (list-ref group 2)))])))

(define-command "vc-blame-pull" "vc"
  "Open the pull request the commit of the line at point names in its subject, as a review. Nothing is asked of the forge until it opens."
  "p"
  (lambda (cx)
    (define group (vc-blame-here cx))
    (define view (vc-blame-view (buffer-name cx)))
    (cond
      [(not group) #f]
      [(equal? (list-ref group 6) "")
       (message! cx (string-append "No pull request is known for " (list-ref group 3) ": its subject names none"))]
      [else
       (define root (hash-ref view "root"))
       (define forge (with-handler (lambda (failure) (to-string failure)) (forge-of root (setting 'forge-hosts))))
       (cond
         [(string? forge) (message! cx forge)]
         [else
          (define name (vc-review-begin! cx root forge (string->number (substring (list-ref group 6) 1 (string-length (list-ref group 6))))
                                         "Reading the pull request...\n"))
          (vc-review-read! cx name)])])))

(define-command "vc-blame-before" "vc"
  "Blame the file as it was before the commit of the line at point, in a buffer of its own: another b goes further back, and B comes back."
  "b"
  (lambda (cx)
    (define group (vc-blame-here cx))
    (define name (buffer-name cx))
    (define view (vc-blame-view name))
    (cond
      [(not group) #f]
      [(vc-blame-uncommitted? group) (message! cx "This line is not committed yet: there is nothing before it")]
      [(equal? (list-ref group 8) "")
       (message! cx (string-append "Nothing before it: " (list-ref group 3) " is where this line began"))]
      [else
       (define before (list-ref group 8))
       (define fresh (string-append (substring before 0 7) ":" (list-ref group 9)))
       (define origin (hash-ref view "origin"))
       (cond
         [(vc-blame-view fresh) (display-buffer cx fresh)]
         [else
          (set! vc-blame-count (+ vc-blame-count 1))
          (set! vc-blame-views
                (hash-insert vc-blame-views fresh
                             (hash "root" (hash-ref view "root") "path" (list-ref group 9) "rev" before "origin" origin "chain" (list)
                                   "major" (hash-ref view "major") "was" #f "groups" (list) "blank" "" "lines" 0 "from" 0 "to" 0
                                   "line" -1 "center" 0 "ready" #f "gen" vc-blame-count
                                   "want" (list (vc-current-line cx)
                                                (buffer-substring cx (line-start cx (vc-current-line cx)) (line-end cx (vc-current-line cx)))))))
          (vc-blame-put! origin "chain" (append (hash-ref (vc-blame-view origin) "chain") (list fresh)))
          (set-buffer-text! cx fresh "Reading the blame...\n")
          (display-buffer cx fresh)
          (vc-blame-read! cx fresh "")
          (message! cx (string-append "Blaming " (list-ref group 9) " as it was before " (list-ref group 3) "..."))])])))

;; A different author's run of lines, after this line (step 1) or before it (step -1).
(define (vc-blame-move-author! cx step)
  (define view (vc-blame-view (buffer-name cx)))
  (define here (and view (hash-ref view "ready") (vc-blame-group-at view (vc-current-line cx))))
  (cond
    [(not here) (message! cx "Blame is not on, or still being read")]
    [else
     (define groups (hash-ref view "groups"))
     (define at (vc-index-of groups here))
     (define found
       (let loop ([i (+ at step)])
         (cond [(or (< i 0) (>= i (length groups))) #f]
               [(equal? (list-ref (list-ref groups i) 4) (list-ref here 4)) (loop (+ i step))]
               [else (list-ref groups i)])))
     (cond
       [found (define at (line-start cx (string->number (car found))))
              (select! cx (list (list at at)) 0)]
       [else (message! cx (if (> step 0) "No later run of lines by another author" "No earlier run of lines by another author"))])]))

(define-command "vc-blame-next-author" "vc" "Move to the next run of lines by an author other than this line's." "n"
  (lambda (cx) (vc-blame-move-author! cx 1)))
(define-command "vc-blame-previous-author" "vc" "Move to the previous run of lines by an author other than this line's." "N"
  (lambda (cx) (vc-blame-move-author! cx -1)))

(for-each
 (lambda (binding) (bind-key-in "vc-blame-mode" (car binding) (cadr binding)))
 (list (list "RET" "vc-blame-show") (list "p" "vc-blame-pull") (list "b" "vc-blame-before") (list "B" "vc-blame-newest")
       (list "n" "vc-blame-next-author") (list "N" "vc-blame-previous-author") (list "c" "vc-blame-copy")
       (list "q" "vc-blame-leave") (list "?" "describe-mode")))
(bind-key "C-x v g" "vc-blame")

;; The mode line says what was blamed when it is not what is in the buffer.
(define-status-segment! "vc-blame" 'right 3
  (lambda (cx)
    (define view (vc-blame-view (buffer-name cx)))
    (and view (not (equal? (hash-ref view "rev") ""))
         (string-append "as of " (substring (hash-ref view "rev") 0 7)))))

;;; Bisect (G12)

;; `*vc-bisect: <repo>*` shows the bisect going on: what is left to try, and each commit of
;; the range with what is known of it (bad, skipped, the one checked out, good). Git does
;; it all, as a process whose output is in `*vc-process*` (vcremote.rs: bisect-start,
;; bisect-good, bisect-bad, bisect-skip, bisect-run and bisect-reset); Rust reads what Git
;; keeps and counts what is left (vcbisect.rs), on a task.
(define-major-mode "vc-bisect-mode" "Bisect"
  "Read the bisect going on and mark the commit checked out: g good, b bad, s skip, r runs a command at each step, x resets, l shows the log and RET shows the commit at point."
  (list))

;; By buffer name: the root, what was read last (see vc-git-bisect), what each line stands
;; for, the command run at each step, and which read is the latest.
(define vc-bisect-views (hash))
(define vc-bisect-count 0)
(define (vc-bisect-view name) (hash-try-get vc-bisect-views name))
(define (vc-bisect-put! name key value)
  (when (vc-bisect-view name)
    (set! vc-bisect-views (hash-insert vc-bisect-views name (hash-insert (vc-bisect-view name) key value)))))
(define (vc-bisect-name root) (string-append "*vc-bisect: " (vc-repo-name root) "*"))

(define (vc-bisect-row cx)
  (define view (vc-bisect-view (buffer-name cx)))
  (define meta (if view (hash-ref view "meta") (list)))
  (define line (vc-current-line cx))
  (and view (< line (length meta)) (list-ref meta line)))

;; The repository of a buffer for the bisect menu: the bisect buffer's, a vc buffer's, or
;; that of the file.
(define (vc-bisect-root cx)
  (define view (vc-bisect-view (buffer-name cx)))
  (define known (or (and view (hash-ref view "root")) (vc-root-of cx)))
  (or known
      (let ([found (with-handler (lambda (failure) #f) (vc-root (default-directory cx)))])
        (if found (car found) (begin (message! cx "Not in a repository") #f)))))

(define (vc-bisect-plural n word) (string-append (number->string n) " " word (if (= n 1) "" "s")))

;; The text, the rows and the faces of what was read.
(define (vc-bisect-layout view)
  (define rows (hash-ref view "state"))
  (if (equal? (car (car rows)) "none")
      (list (string-join (list "No bisect is going on here."
                               "Mark a commit bad or good in the log (B), or B in the status buffer, to start one.")
                         "\n")
            (list (list "text") (list "text")) (list) 0)
      (vc-bisect-layout-rows view rows)))

(define (vc-bisect-layout-rows view rows)
  (define head (car rows))
  (define status (car head))
  (define commits (cdr rows))
  (define bad-short (if (equal? (list-ref head 6) "") "" (substring (list-ref head 6) 0 7)))
  (define goods (filter (lambda (row) (equal? (car row) "good")) commits))
  (define all (string->number (list-ref head 5)))
  (define run (hash-ref view "run"))
  (define head-lines
    (cond
      [(equal? status "none")
       (list "No bisect is going on here." "Mark a commit bad or good in the log (B), or B in the status buffer, to start one." "")]
      [(equal? status "waiting")
       (list (string-append "Bisecting: waiting for a " (list-ref head 7) " commit to be marked"
                            (if (equal? (list-ref head 7) "both") " (bad and good)" ""))
             "Left: not known until a bad and a good commit are marked"
             (if (equal? run "") "Run: none · r runs a test at each step" (string-append "Run: " run)))]
      [(equal? status "done")
       (list (string-append "Bisected: " bad-short " is the first bad commit")
             (string-append "Left: none" (if (null? commits) "" (string-append " · " (caddr (car commits)))))
             (if (equal? run "") "Run: none · r runs a test at each step" (string-append "Run: " run)))]
      [else
       (list (string-append "Bisecting: " (if (equal? status "skipped") "only skipped commits are left, so the first bad one is the bad commit or one of them, from "
                                              "from ")
                            (if (null? goods) "the good commit" (substring (cadr (car goods)) 0 7)) " (" (list-ref head 2) ") to " bad-short " (" (list-ref head 1) ")"
                            (if (equal? (list-ref head 3) "") "" (string-append ", on " (list-ref head 3))))
             (string-append "Left: " (vc-bisect-plural all "commit") ", about " (vc-bisect-plural (string->number (list-ref head 4)) "more step"))
             (if (equal? run "") "Run: none · r runs a test at each step" (string-append "Run: " run)))]))
  (define first-lines (if (equal? status "none") head-lines (append head-lines (list ""))))
  (define body
    (map (lambda (row)
           (define kind (car row))
           (define tag (cond [(equal? kind "") ""] [else kind]))
           (cond
             [(equal? kind "more") (string-append "  … " (caddr row))]
             [else
              (string-append "  " (vc-pad tag 8) (substring (cadr row) 0 7) " " (caddr row)
                             (if (equal? kind "testing") "   ← checked out" ""))]))
         commits))
  (define lines (append first-lines (if (null? commits) (list) (append (list "▾ Range") body))))
  (define meta
    (append (map (lambda (line) (list "text")) first-lines)
            (if (null? commits) (list) (list (list "text")))
            (map (lambda (row) (if (equal? (car row) "more") (list "text") (list "commit" (cadr row) (substring (cadr row) 0 7)))) commits)))
  (define offset (+ (length first-lines) 1))
  (define pairs
    (append
     ;; The names of the three facts are muted, as the canvas has them; the count left is warm.
     (cond [(member status (list "testing" "skipped" "waiting")) (list (list "0" "0 10 muted"))]
           [(equal? status "done") (list (list "0" "0 9 muted"))]
           [else (list)])
     (if (equal? status "none") (list)
         (list (list "1" (string-append "0 5 muted"
                                        (if (member status (list "testing" "skipped"))
                                            (string-append " 6 " (number->string (+ 6 (string-length (vc-bisect-plural all "commit")))) " warning")
                                            "")))
               (list "2" "0 4 muted")))
     (if (null? commits) (list) (list (list (number->string (- offset 1)) "0 7 link")))
     (let loop ([left commits] [i 0] [found (list)])
       (if (null? left)
           (reverse found)
           (let* ([kind (car (car left))]
                  [face (cond [(equal? kind "bad") "error"] [(equal? kind "good") "success"] [(equal? kind "skip") "muted"]
                              [(equal? kind "testing") "warning"] [else #f])]
                  [id (if (equal? kind "more") "" " 10 17 number")])
             (loop (cdr left) (+ i 1)
                   (if (or face (not (equal? id "")))
                       (cons (list (number->string (+ offset i))
                                   (string-append (if face (string-append "2 " (number->string (+ 2 (string-length kind))) " " face) "") 
                                                  (if face id (substring id 1 (string-length id)))))
                             found)
                       found)))))))
  (define faces (apply append pairs))
  (list (string-join lines "\n") meta faces
        (let ([found (vc-index-of (map car commits) "testing")]) (if found (+ offset found) 0))))

;; Reads the bisect on a task and draws it in its buffer; show? opens it.
(define (vc-bisect-load! cx root show?)
  (define name (vc-bisect-name root))
  (define before (vc-bisect-view name))
  (set! vc-bisect-count (+ vc-bisect-count 1))
  (set! vc-bisect-views
        (hash-insert vc-bisect-views name
                     (hash "root" root "gen" vc-bisect-count "state" (if before (hash-ref before "state") (list (list "none")))
                           "meta" (if before (hash-ref before "meta") (list)) "run" (if before (hash-ref before "run") ""))))
  (when show?
    (%declare-mode-files! name "vc-bisect-mode")
    (unless (buffer-id cx name) (set-buffer-text! cx name "Reading the bisect...\n"))
    (display-buffer cx name))
  (define generation (number->string vc-bisect-count))
  (start-task! cx "vc bisect" "vc-bisect-done"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name generation "failed" (vc-g7-plain failure)))
                  (append (list name generation "ok")
                          (apply append (map (lambda (row) (cons (number->string (length row)) row)) (vc-git-bisect root))))))))

(define (vc-bisect-rows flat)
  (let loop ([left flat] [found (list)])
    (if (null? left)
        (reverse found)
        (let ([n (string->number (car left))])
          (loop (list-tail (cdr left) n) (cons (take (cdr left) n) found))))))

(define-command "vc-bisect-done" "vc"
  "Draw the bisect a task has read, in its buffer."
  "M-x v c - b i s e c t - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (define view (vc-bisect-view name))
    (cond
      [(or (not view) (not (equal? (cadr data) (number->string (hash-ref view "gen"))))) #f]
      [(equal? (caddr data) "failed") (set-buffer-text! cx name (string-append "Cannot read the bisect: " (cadddr data) "\n"))]
      [else
       (vc-bisect-put! name "state" (vc-bisect-rows (cdddr data)))
       (define laid (vc-bisect-layout (vc-bisect-view name)))
       (vc-bisect-put! name "meta" (cadr laid))
       (vc-bisect-put! name "steps" (let ([head (car (vc-bisect-rows (cdddr data)))]) (if (equal? (car head) "none") #f (list-ref head 4))))
       (refresh-buffer-text-faced-at! cx name (string-append (car laid) "\n") (cadddr laid) (caddr laid))])))

(define-command "vc-bisect" "vc"
  "Show the bisect going on in this repository: what is left to try, and the commits of the range with what is known of each."
  "C-x v b"
  (lambda (cx)
    (define root (vc-bisect-root cx))
    (when root (vc-bisect-load! cx root #t))))

(define-command "vc-bisect-refresh" "vc" "Read the bisect again." "G"
  (lambda (cx)
    (define view (vc-bisect-view (buffer-name cx)))
    (if view (vc-bisect-load! cx (hash-ref view "root") #f) (message! cx "Not a bisect buffer"))))

(define-command "vc-bisect-show" "vc" "Show the commit on this line, as the log does." "RET"
  (lambda (cx)
    (define view (vc-bisect-view (buffer-name cx)))
    (define row (and view (vc-bisect-row cx)))
    (if (and row (equal? (car row) "commit"))
        (vc-diff-start! cx (hash-ref view "root") "commit" (cadr row) (list) (caddr row))
        (message! cx "Not on a commit"))))

(define (vc-bisect-move! cx step)
  (define view (vc-bisect-view (buffer-name cx)))
  (define meta (if view (hash-ref view "meta") (list)))
  (define found
    (let loop ([at (+ (vc-current-line cx) step)])
      (cond [(or (< at 0) (>= at (length meta))) #f]
            [(equal? (car (list-ref meta at)) "commit") at]
            [else (loop (+ at step))])))
  (if found
      (let ([at (line-start cx found)]) (select! cx (list (list at at)) 0))
      (message! cx "No more commits here")))
(define-command "vc-bisect-next" "vc" "Move to the next commit of the range." "n" (lambda (cx) (vc-bisect-move! cx 1)))
(define-command "vc-bisect-previous" "vc" "Move to the previous commit of the range." "p" (lambda (cx) (vc-bisect-move! cx -1)))

;; Marks a commit: the one named, or the one checked out when none is. A mark that starts a
;; bisect (none is going on) starts it first, then marks.
(define (vc-bisect-mark! cx root word rev)
  (define now (vc-operation root))
  (cond
    [(equal? (car now) "bisect") (vc-run! cx root (string-append "bisect-" word) (list) "" rev "bisect")]
    [(not (equal? (car now) ""))
     (message! cx (string-append "A " (car now) " is going on: go on with it or abort it first"))]
    [(equal? word "skip") (message! cx "No bisect is going on: mark a bad and a good commit to start one")]
    [else (vc-run! cx root "bisect-start" (list) "" "" (string-append "bisect-then:" word ":" rev))]))

;; The commit a mark is for, where the menu was opened: the checked out commit in the bisect
;; buffer once it has a bad and a good one, the commit at point in a log or a commit's
;; diff, and otherwise one that is asked for.
(define vc-bisect-pending (hash))
(define (vc-bisect-mark-here! cx word)
  (define root (vc-bisect-root cx))
  (define view (vc-bisect-view (buffer-name cx)))
  (define at (vc-commit-at cx))
  (define waiting (and view (equal? (car (car (hash-ref view "state"))) "waiting")))
  (cond
    [(not root) #f]
    [(and view (equal? (car (car (hash-ref view "state"))) "done")) (message! cx "The first bad commit is found: x resets the bisect")]
    [(and view (not waiting)) (vc-bisect-mark! cx root word "")]
    [at (vc-bisect-mark! cx root word (cadr at))]
    [else
     (set! vc-bisect-pending (hash "root" root "word" word))
     (prompt-text! cx (string-append "Mark which commit " word ": ") "vc-bisect-ref" (if (equal? word "bad") "HEAD" ""))]))

(define-command "vc-bisect-ref" "vc" "Mark the commit that was typed."
  "M-x v c - b i s e c t - r e f RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (if (and answer (not (equal? answer "")) (hash-try-get vc-bisect-pending "root"))
        (vc-bisect-mark! cx (hash-ref vc-bisect-pending "root") (hash-ref vc-bisect-pending "word") answer)
        (message! cx "No commit chosen"))))

(define-command "vc-bisect-good" "vc" "Mark the commit checked out good: it does not have the fault. In the log, the commit at point." "g"
  (lambda (cx) (vc-bisect-mark-here! cx "good")))
(define-command "vc-bisect-bad" "vc" "Mark the commit checked out bad: it has the fault. In the log, the commit at point." "b"
  (lambda (cx) (vc-bisect-mark-here! cx "bad")))
(define-command "vc-bisect-skip" "vc" "Skip the commit checked out: it cannot be tried." "s"
  (lambda (cx) (vc-bisect-mark-here! cx "skip")))

(define-command "vc-bisect-run" "vc"
  "Ask for a command and have Git run it at each step (git bisect run): it ends 0 for a good commit, 125 to skip one and 1 to 127 for a bad one. The command is yours: Vyne runs it as typed, in the repository, by the shell."
  "r"
  (lambda (cx)
    (define root (vc-bisect-root cx))
    (define view (vc-bisect-view (buffer-name cx)))
    (define now (and root (vc-operation root)))
    (cond
      [(not root) #f]
      [(not (equal? (car now) "bisect")) (message! cx "No bisect is going on: mark a bad and a good commit first")]
      [else
       (set! vc-bisect-pending (hash "root" root))
       (prompt-text! cx "Run at each step: " "vc-bisect-run-go" (or (and view (hash-ref view "run")) ""))])))

(define-command "vc-bisect-run-go" "vc" "Run the command that was typed at each step of the bisect."
  "M-x v c - b i s e c t - r u n - g o RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-bisect-pending "root"))
    (cond
      [(and answer root (not (equal? (trim answer) "")))
       (vc-bisect-put! (vc-bisect-name root) "run" (trim answer))
       (vc-run! cx root "bisect-run" (list) "" (trim answer) "bisect")
       (vc-process-show! cx root)]
      [else (message! cx "No command to run")])))

(define-command "vc-bisect-reset" "vc"
  "End the bisect and go back to where it was started, asking first if that moves off the commit checked out."
  "x"
  (lambda (cx)
    (define root (vc-bisect-root cx))
    (define now (and root (vc-operation root)))
    (cond
      [(not root) #f]
      [(not (equal? (car now) "bisect")) (message! cx "No bisect is going on")]
      [(equal? (list-ref (vc-g8-head root) 0) (list-ref now 3)) (vc-run! cx root "bisect-reset" (list) "" "" "bisect")]
      [else
       (prompt-with-data! cx (string-append "Reset the bisect, going back to " (if (equal? (list-ref now 3) "") "where it started" (list-ref now 3)) "? ")
                          "vc-bisect-confirm"
                          (list (list "yes" "end the bisect and check out where it started") (list "no" "keep bisecting"))
                          (list root))
       (set-history-order! cx #f)])))

(define-command "vc-bisect-confirm" "vc" "Reset the bisect once the answer is yes."
  "M-x v c - b i s e c t - c o n f i r m RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (equal? answer "yes") (pair? data))
        (vc-run! cx (car data) "bisect-reset" (list) "" "" "bisect")
        (message! cx "Nothing done"))))

(define-command "vc-bisect-log" "vc" "Show the log of the repository." "l"
  (lambda (cx)
    (define root (vc-bisect-root cx))
    (when root (vc-log-begin! cx root "current" "" (list) (vc-log-branch root) #f #t))))

;; A mark that started the bisect goes on to mark once Git has started it.
(define (vc-bisect-then! cx root after)
  (define parts (split-many after ":"))
  (vc-run! cx root (string-append "bisect-" (cadr parts)) (list) "" (if (> (length parts) 2) (caddr parts) "") "bisect"))

(define-menu 'vc-bisect-menu "Bisect" "Find the commit that broke something: mark commits good and bad and Git narrows the range."
  (list
   (list "Mark the commit at point, or the one checked out"
         (menu-action "b" "bad: it has the fault" (lambda (cx arguments) (vc-bisect-mark-here! cx "bad")))
         (menu-action "g" "good: it does not" (lambda (cx arguments) (vc-bisect-mark-here! cx "good")))
         (menu-action "s" "skip: it cannot be tried" (lambda (cx arguments) (vc-bisect-mark-here! cx "skip"))))
   (list "Bisect"
         (menu-action "r" "run a command at each step..." (lambda (cx arguments) (run-command! cx "vc-bisect-run")))
         (menu-action "o" "show the bisect" (lambda (cx arguments) (run-command! cx "vc-bisect")))
         (menu-action "l" "show the log" (lambda (cx arguments) (run-command! cx "vc-bisect-log")))
         (menu-action "x" "reset, back to where it started..." (lambda (cx arguments) (run-command! cx "vc-bisect-reset"))))))

(define-command "vc-bisect-start" "vc"
  "Open the bisect menu from any buffer of a repository: mark a commit bad or good to start finding the commit that broke something."
  "C-x v B"
  (lambda (cx) (run-command! cx "vc-bisect-menu")))
(bind-key-in "vc-status-mode" "B" "vc-bisect-menu")
(bind-key-in "vc-log-mode" "B" "vc-bisect-menu")
(bind-key-in "vc-diff-mode" "B" "vc-bisect-menu")
(for-each
 (lambda (binding) (bind-key-in "vc-bisect-mode" (car binding) (cadr binding)))
 (list (list "g" "vc-bisect-good") (list "b" "vc-bisect-bad") (list "s" "vc-bisect-skip") (list "r" "vc-bisect-run")
       (list "x" "vc-bisect-reset") (list "l" "vc-bisect-log") (list "G" "vc-bisect-refresh") (list "RET" "vc-bisect-show")
       (list "n" "vc-bisect-next") (list "p" "vc-bisect-previous")
       (list "?" "vc-bisect-menu") (list "q" "quit-window") (list "C-n" "vc-bisect-next") (list "C-p" "vc-bisect-previous")
       (list "<down>" "vc-bisect-next") (list "<up>" "vc-bisect-previous")))
(bind-key "C-x v B" "vc-bisect-start")
(bind-key "C-x v b" "vc-bisect")
(set-setting-for! (list 'mode 'vc-bisect-mode) 'line-numbers 'off)
(define-reload! "vc-bisect-mode" "vc-bisect-refresh")

(font-lock! "vc-bisect-range" (list "mode" "vc-bisect-mode") "^▾ Range$" 'link)

;; The mode line while it is going on: about how many steps are left.
(define-status-segment! "vc-bisect" 'right 3
  (lambda (cx)
    (define view (vc-bisect-view (buffer-name cx)))
    (and view (hash-try-get view "steps")
         (let ([head (car (hash-ref view "state"))])
           (cond [(equal? (car head) "done") "bisected: first bad commit found"]
                 [(equal? (car head) "waiting") "bisecting: waiting for marks"]
                 [else (string-append "bisecting ~" (list-ref head 4) " steps")])))))

;;; The key bar: the row of keys at the foot of the frame (set-key-row!), and a surface
;;; no window shows whose tick, once a second, keeps the row and vc's waiting work up to date.

(define vc-keys-name "*vc-keys*")

(define (vc-ticker! cx)
  (unless (ui-state vc-keys-name)
    (ui-open-hidden! cx "vc-keys" vc-keys-name)
    (ui-every-hidden! cx vc-keys-name 1 "tick")))

(define (vc-key-row! cx)
  (define keys (vc-keys cx))
  (set-key-row! cx (append (car keys) (cadr keys))))
(define vc-keys-last #f)

;; The keys of a row as caps and their words, six to a line as the design has them.
;; Fewer when the words are long: a cell has about a sixth of a window, which holds 20 characters or so.
(define (vc-key-columns-for items)
  (define longest (apply max 1 (map (lambda (item) (+ (string-length (car item)) (string-length (cadr item)) 4)) items)))
  (define fit (quotient 120 longest))
  (if (> fit 6) 6 (if (< fit 1) 1 fit)))

(define (vc-key-cell item)
  (text (list (list (string-append " " (car item) " ") "vc-keycap")
              (list (string-append " " (cadr item)) "text"))))

;; A grid is as tall as one line, so each line of caps is a grid of its own.
(define (vc-key-lines items columns)
  (let loop ([left items] [lines (list)])
    (if (null? left)
        (reverse lines)
        (let ([n (if (> (length left) columns) columns (length left))])
          (loop (list-tail left n)
                (cons (apply ui-grid (list 'columns columns 'gap 2)
                             (append (map vc-key-cell (take left n))
                                     (let pad ([k (- columns n)] [out (list)])
                                       (if (= k 0) out (pad (- k 1) (cons (spacer 0) out))))))
                      lines))))))

(define-component "vc-keys"
  (lambda (state)
    (define columns (vc-key-columns-for (append (hash-ref state 'here) (hash-ref state 'menus))))
    (apply column (append (vc-key-lines (hash-ref state 'here) columns) (vc-key-lines (hash-ref state 'menus) columns))))
  (lambda (state event)
    (define cx (ui-event-context))
    (cond
      [(not (equal? (ui-event-name event) "tick")) state]
      [(begin (vc-mg-ready! cx) (vc-jj-follow! cx) #f) state]
      [(vc-buffer? cx) (vc-key-row! cx) (vc-keys-state cx)]
      [else state]))
  (hash 'here (list) 'menus (list)))

;; The actions of what is at point in a status buffer.
(define (vc-status-keys cx)
  (define name (buffer-name cx))
  (define view (vc-view name))
  (define row (vc-row cx))
  (define kind (and row (car row)))
  (define region (and row (vc-hunk-row? row) (mark-active? cx) (vc-region-lines cx name)))
  (define section (and row (member kind (list "section" "file" "hunk" "hunk-line" "note")) (list-ref row 1)))
  (define staged (equal? section "staged"))
  (define (stage-key label) (if staged (list "u" (string-append "unstage" label)) (list "s" (string-append "stage" label))))
  (append
   (cond
     [(and (pair? region) (pair? (cadddr region)))
      (list (stage-key (string-append " " (vc-lines-word (length (cadddr region)))))
            (list "k" "discard…"))]
     [(and section (vc-hunk-row? row) (not (equal? section "unmerged"))) (list (stage-key " hunk") (list "k" "discard…"))]
     [(and section (member section (list "unstaged" "staged" "untracked")))
      (list (stage-key (if (equal? kind "section") " section" "")) (list "k" "discard…"))]
     [else (list)])
   (if (and section (vc-foldable? section) (not (equal? kind "section")))
       (list (list "TAB" "fold"))
       (if (equal? kind "section") (list (list "TAB" "fold")) (list)))
   (cond
     [(and row (vc-hunk-row? row)) (list (list "RET" (string-append "visit line " (number->string (list-ref row 3)))))]
     [(and row (member kind (list "file" "note"))) (list (list "RET" "visit"))]
     [else (list)])
   (list (list "g" "refresh"))))

;; What the key bar says for the buffer: the actions here and the menus.
(define (vc-keys cx)
  (define mode (major-mode cx))
  (cond
    [(vc-blame-view (buffer-name cx))
     (list (list (list "RET" "show commit") (list "p" "open its PR") (list "b" "blame before it") (list "n N" "next author")
                 (list "c" "copy hash") (list "q" "leave blame"))
           (list (list "B" "back to the newest") (list "?" "all actions")))]
    [(equal? mode "vc-bisect-mode")
     (list (list (list "g" "good") (list "b" "bad") (list "s" "skip") (list "r" "run a command…") (list "x" "reset")
                 (list "RET" "show commit") (list "n p" "commits") (list "G" "refresh") (list "q" "leave"))
           (list (list "l" "log") (list "?" "menu")))]
    [(equal? mode "vc-jj-mode")
     (list (list (list "d" "describe") (list "n" "new") (list "s" "squash") (list "S" "split by files") (list "i" "split lines")
                 (list "e" "edit change") (list "r" "rebase") (list "a" "abandon"))
           (list (list "b" "bookmark") (list "f" "git fetch") (list "P" "git push") (list "u" "undo operation")
                 (list "g" "snapshot") (list "?" "all actions")))]
    [(equal? mode "vc-split-mode")
     (list (list (list "SPC" "choose line") (list "o" "choose item") (list "O" "widen to parent") (list "h" "choose hunk")
                 (list "f" "choose file") (list "TAB" "lines / items") (list "n p" "next item") (list "a" "all / none"))
           (list (list "C-c C-c" (if (vc-de-squash? cx) "squash" "split")) (list "C-c C-k" "cancel")))]
    [(equal? mode "vc-jj-ops-mode")
     (list (list (list "u" "undo the last operation…") (list "r" "restore to this one…") (list "n p" "operations")
                 (list "g" "refresh") (list "s" "status") (list "q" "leave"))
           (list (list "?" "all actions")))]
    [(equal? mode "vc-jj-workspaces-mode")
     (list (list (list "a" "add a workspace…") (list "k" "forget…") (list "n p" "workspaces") (list "g" "refresh")
                 (list "s" "status") (list "q" "leave"))
           (list (list "?" "all actions")))]
    [(equal? mode "vc-jj-show-mode")
     (list (list (list "q" "leave")) (list))]
    [(equal? mode "vc-status-mode")
     (list (vc-status-keys cx) (list (list "c" "commit") (list "l" "log") (list "d" "diff") (list "b" "branch") (list "P" "push") (list "?" "all actions")))]
    [(equal? mode "vc-process-mode")
     (define run (vc-process-run cx))
     (define state (and run (hash-ref run "state")))
     (list (append
            (cond
              [(and run (vc-run-live? run)) (list (list "C-c C-c" "stop…"))]
              [(equal? state "stopped") (list (list "RET" "open the merge editor") (list "C-c C-c" "continue") (list "S" "skip…") (list "A" "abort…"))]
              [(and run (equal? (hash-ref run "hint") "rejected"))
               (list (list "r" "pull with rebase, then push") (list "l" "show their commits") (list "f" "force with lease…"))]
              [else (list)])
            (list (list "TAB" "fold") (list "n p" "runs") (list "k" "clear done") (list "g" "status") (list "q" "leave")))
           (list (list "?" "all actions")))]
    [(equal? mode "vc-log-mode")
     (list (list (list "RET" "show commit") (list "o" "checkout") (list "A" "cherry-pick") (list "V" "revert")
                 (list "X" "reset") (list "n p" "commits") (list "g" "refresh") (list "q" "leave"))
           (list (list "l" "log menu") (list "B" "bisect") (list "?" "all actions")))]
    [(equal? mode "vc-branches-mode")
     (list (list (list "RET" "check out") (list "b" "branch menu") (list "/" "filter") (list "s" "sort") (list "k" "delete…") (list "q" "leave"))
           (list))]
    [(equal? mode "vc-file-history-mode")
     (list (list (list "n" "newer") (list "p" "older") (list "d" "diff / whole file") (list "RET" "show commit")
                 (list "r" "restore…") (list "q" "leave"))
           (list))]
    [(equal? mode "vc-stashes-mode")
     (list (list (list "a" "apply") (list "p" "pop") (list "k" "drop…") (list "b" "branch from it")
                 (list "z" "stash now") (list "q" "leave"))
           (list))]
    [(equal? mode "vc-rebase-todo-mode")
     (list (list (list "p" "pick") (list "r" "reword") (list "e" "edit") (list "s" "squash") (list "f" "fixup")
                 (list "d" "drop") (list "M-p M-n" "move") (list "RET" "show") (list "u" "undo") (list "t" "type"))
           (list (list "C-c C-c" "start") (list "C-c C-k" "abort") (list "?" "all actions")))]
    [(member mode (list "vc-mg-result-mode" "vc-mg-panes-mode"))
     (list (list (list "M-n M-p" "conflicts") (list "C-c C-c" "resolved")
                 (list "C-c C-k" "unmerged") (list "C-/" "undo choice"))
           (list (list "C-c m" "o t b n choose") (list "?" "all actions")))]
    [(equal? mode "vc-conflicts-mode")
     (list (list (list "RET" "open conflict") (list "o" "ours") (list "t" "theirs") (list "e" "keep and edit") (list "d" "show change") (list "n p" "next conflict"))
           (list (list "C-c C-c" "continue…") (list "A" "abort…") (list "g" "refresh") (list "q" "leave") (list "?" "all actions")))]
    [(equal? mode "vc-forge-mode")
     (list (list (list "RET" "open") (list "/" "filter") (list "S" "sort") (list "f" "open / closed / all") (list "m" "mine")
                 (list "TAB" "issues / PRs") (list "c" "create PR") (list "i" "new issue") (list "o" "check out")
                 (list "N" "notifications") (list "q" "leave"))
           (list (list "?" "all actions")))]
    [(equal? mode "vc-forge-notifications-mode")
     (list (list (list "RET" "open") (list "d" "done") (list "r" "mark read") (list "m" "mute thread")
                 (list "u" "unread only") (list "g" "check now") (list "q" "leave"))
           (list (list "?" "all actions")))]
    [(equal? mode "vc-forge-topic-mode")
     (define view (hash-try-get vc-topics (buffer-name cx)))
     (define pull? (and view (pair? (hash-ref view "records"))
                        (equal? (list-ref (car (vc-forge-fields (hash-ref view "records") "topic")) 1) "true")))
     (list (append (list (list "c" "comment") (list "l" "labels") (list "a" "assign") (list "x" "close or reopen")
                         (list "e" "edit") (list "o" "open on the web") (list "g" "refresh"))
                   (if pull? (list (list "R" "review") (list "b" "check out") (list "M" "merge") (list "v" "ask reviewers")) (list))
                   (list (list "q" "leave")))
           (list (list "?" "all actions")))]
    [(equal? mode "vc-rebase-text-mode")
     (list (list (list "C-c C-t" "keys") (list "M-p M-n" "move") (list "C-c C-c" "start") (list "C-c C-k" "abort"))
           (list))]
    [(equal? mode "vc-worktrees-mode")
     (list (list (list "RET" "open in a window") (list "Z" "worktree menu") (list "g" "refresh") (list "k" "remove…") (list "m" "move…") (list "q" "leave"))
           (list))]
    [(equal? mode "vc-review-mode")
     (define view (hash-try-get vc-reviews (buffer-name cx)))
     (define mode (if view (hash-ref view "mode") "whole"))
     (list (cond
             [(equal? mode "commit")
              (list (list "n p" "next commit") (list "A" "all changes") (list "RET" "show commit") (list "c" "comment")
                    (list "v" "mark viewed") (list "q" "leave"))]
             [(equal? mode "since")
              (list (list "w" "whole PR / since") (list "r" "reply") (list "R" "resolve") (list "v" "mark viewed")
                    (list "n p" "threads") (list "C-c C-s" "submit…"))]
             [else
              (let ([suggested (let ([id (with-handler (lambda (failure) #f) (vc-review-at cx "thread"))])
                                 (and view id (vc-review-batchable? view id)))])
                ;; On a thread that holds a suggestion, the keys that apply it come first.
                (append
                 (if suggested
                     (list (list "a" "apply suggestion") (list "B" "add to batch") (list "C-c C-a" "apply batch"))
                     (list))
                 (list (list "c" "comment") (list "r" "reply") (list "R" "resolve") (list "v" "mark viewed")
                       (list "n p" "threads"))
                 (if suggested
                     (list)
                     (list (list "] [" "files") (list "RET" "open thread") (list "g" "refresh") (list "h" "hide resolved")))
                 (if suggested (list (list "RET" "open thread")) (list))
                 (list (list "o" (string-append "open on " (if view (vc-review-forge-name view) "the forge")))
                       (list "C-c C-s" "submit…") (list "?" "all actions"))))])
           (if (member mode (list "commit" "since"))
               (list (list "C-c C-s" "submit…") (list "C-c C-a" "apply batch") (list "?" "all actions"))
               (list)))]
    [(member mode (list "vc-checks-mode" "vc-checks-log-mode"))
     (list (list (list "RET" "go to the line") (list "n p" "next error") (list "l" "whole log") (list "R" "re-run failed…") (list "o" (string-append "open on " (let ([view (hash-try-get vc-reviews (vc-checks-owner-review cx))]) (if view (vc-review-forge-name view) "the forge")))) (list "q" "leave"))
           (list))]
    [(equal? mode "vc-signin-mode")
     (define review (hash-try-get vc-signins (buffer-name cx)))
     (define view (and review (hash-try-get vc-reviews review)))
     (list (if (and view (hash-try-get view "unread"))
               (list (list "r" "retry") (list "l" "sign in again") (list "q" "leave"))
               (list (list "g" "use its tool") (list "t" "token") (list "r" "retry") (list "n C-g" "not now")))
           (list))]
    [(equal? mode "vc-review-submit-mode")
     (define view (let ([name (hash-try-get vc-review-submits (buffer-name cx))]) (and name (hash-try-get vc-reviews name))))
     (list (list (list "c" "submit comment") (list "a" "approve")
                 (if (and view (vc-review-gitlab? view)) (list "u" "unapprove…") (list "x" "request changes"))
                 (list "e" "write summary") (list "RET" "go to comment") (list "k" "drop comment")
                 (list "C-g" "keep pending"))
           (list))]
    [(equal? mode "vc-review-compose-mode")
     (list (list (list "C-c C-c" "add to your pending review") (list "C-c C-k" "cancel, the text is kept")
                 (list "C-x o" "back to the diff"))
           (list))]
    [(equal? mode "vc-commit-mode")
     (list (list (list "C-c C-c" (let ([kind (vc-commit-get "kind")]) (if (and kind (starts-with? kind "jj-")) "save with jj" "commit")))
                 (list "C-c C-k" "cancel, keep the text")
                 (list "M-p" "earlier message"))
           (list))]
    [else
     (list (append
            (list (list "n" "next change") (list "TAB" "fold") (list "RET" "visit")
                  (list "g" "refresh") (list "q" "close"))
            (let ([diff (and (equal? mode "vc-diff-mode") (vc-diff-view cx))])
              (if (and diff (equal? (hash-ref diff "kind") "commit"))
                  (list (list "o" "checkout") (list "A" "cherry-pick") (list "V" "revert") (list "X" "reset"))
                  (list))))
           (list (list "?" "all actions")))]))

;; The panel opens with the first vc buffer a window shows (buffer-switched-hook), and
;; closes when the buffer in front is not one. Hooks that follow typing may not draw a
;; surface, so it is kept up to date by the surface's own tick, once a second and only
;; while it is shown, and at once by the commands that move or change what is at point.
(define (vc-buffer? cx)
  (or (vc-blame-view (buffer-name cx)) (member (major-mode cx) (list "vc-status-mode" "vc-jj-mode" "vc-jj-show-mode" "vc-jj-ops-mode" "vc-jj-workspaces-mode" "vc-split-mode" "vc-diff-mode" "vc-log-mode" "vc-branches-mode" "vc-worktrees-mode" "vc-process-mode" "vc-commit-mode" "vc-review-mode" "vc-checks-log-mode"
                                  "vc-review-compose-mode" "vc-review-submit-mode" "vc-checks-mode" "vc-checks-log-mode" "vc-signin-mode"
                                  "vc-forge-mode" "vc-forge-topic-mode" "vc-forge-notifications-mode" "vc-stashes-mode" "vc-file-history-mode" "vc-rebase-todo-mode" "vc-rebase-text-mode" "vc-mg-result-mode" "vc-mg-panes-mode" "vc-bisect-mode" "vc-conflicts-mode"))))

(define (vc-keys-state cx)
  (define keys (vc-keys cx))
  (hash 'here (car keys) 'menus (cadr keys)))

(define (vc-keys-update! cx)
  (vc-mg-ready! cx)
  (vc-jj-follow! cx)
  (cond
    [(equal? (buffer-name cx) vc-keys-name) (void)]
    [(vc-buffer? cx)
     (vc-ticker! cx)
     (vc-key-row! cx)
     (ui-set-state! cx vc-keys-name (vc-keys-state cx))]
    [(ui-state vc-keys-name) (ui-close! cx vc-keys-name)]))
(add-hook! "buffer-switched-hook" "vc-keys" vc-keys-update!)

(define-command "vc-keys-refresh" "vc"
  "Draw the key bar again for what is at point now, without waiting for its tick."
  "C-x g ."
  (lambda (cx) (vc-keys-update! cx)))
(bind-key-in "vc-status-mode" "." "vc-keys-refresh")

(define-reload! "vc-status-mode" "vc-refresh")
(define-reload! "vc-diff-mode" "vc-diff-refresh")
(define-reload! "vc-review-mode" "vc-review-refresh")

;;; Jujutsu (J1 and J2)

;; A repository with a .jj, colocated with Git or not, is read and changed with Jujutsu:
;; C-x g opens its status buffer, which is this one, and Git is never run in it. Rust runs
;; jj as hardened as the Git helpers are (vcjj.rs: no pager, colour, editor or prompt; reads
;; do not snapshot the working copy), reads what it prints and builds every command line;
;; this draws it and asks. Each verb is a run in *vc-process: <repo>*, as Git's are.

(define-major-mode "vc-jj-mode" "Jujutsu status"
  "Read the working-copy change of a Jujutsu repository, what it changes and the log around it. TAB folds, RET shows, d describes, n starts a new change, s squashes, S splits by files, i splits by lines, hunks, files or syntax items in a diff editor, e edits a change, a abandons one, b is bookmarks, f fetches, P pushes, u undoes an operation, g takes a snapshot and ? lists every action."
  (list))
(define-major-mode "vc-jj-show-mode" "Jujutsu change"
  "Read one change of a Jujutsu repository: its description and what it changes. q leaves."
  (list))
(define-major-mode "vc-jj-ops-mode" "Jujutsu operations"
  "Read what was done to a Jujutsu repository, newest first. u undoes the last operation and r restores the repository to the state after the one at point; both ask first."
  (list))
(define-major-mode "vc-jj-workspaces-mode" "Jujutsu workspaces"
  "Read the workspaces of a Jujutsu repository. a adds one and k forgets the one at point, after asking."
  (list))

;; By status buffer name: its root, folds, the hunks asked for, its rows (what each line
;; stands for), and what was read: the head's rows, the files and conflicts of @, the log's
;; rows, whether older changes remain, how many are asked for, and a marker for the file
;; choice of a split.
(define vc-jj-views (hash))
;; The repositories opened as Jujutsu, by root.
(define vc-jj-roots (hash))
;; The buffers of operations, workspaces and one change, by name: root, kind and rows.
(define vc-jj-lists (hash))
;; What a question typed in the minibuffer is about.
(define vc-jj-pending (hash))
(define vc-jj-page 30)
(define vc-jj-revset "mine() | trunk()")
(define vc-jj-not-here-text
  "That is a Git action and this is a Jujutsu repository: Git's index, branches, stash and commits do not apply here, and Git is not run in it. ? lists what Jujutsu can do")

(define (vc-jj-view name) (hash-try-get vc-jj-views name))
(define (vc-jj-put! name key value)
  (set! vc-jj-views (hash-insert vc-jj-views name (hash-insert (hash-ref vc-jj-views name) key value))))
(define (vc-jj-name root) (string-append "*vc: " (vc-repo-name root) "*"))
(define (vc-jj-ops-name root) (string-append "*vc-jj-ops: " (vc-repo-name root) "*"))
(define (vc-jj-workspaces-name root) (string-append "*vc-jj-workspaces: " (vc-repo-name root) "*"))

;; Rows cross a task as each row's length and then its cells.
(define (vc-jj-flat rows)
  (apply append (map (lambda (row) (cons (number->string (length row)) row)) rows)))
(define (vc-jj-unflat flat)
  (let loop ([left flat] [found (list)])
    (if (null? left)
        (reverse found)
        (let ([size (string->number (car left))])
          (loop (list-tail left (+ size 1)) (cons (take (cdr left) size) found))))))

(define (vc-jj-row cx)
  (define view (vc-jj-view (buffer-name cx)))
  (define rows (if view (hash-ref view "rows") (list)))
  (define line (vc-current-line cx))
  (and view (< line (length rows)) (list-ref rows line)))

;; The repository of a Jujutsu buffer, or #f after saying so.
(define (vc-jj-root cx)
  (define name (buffer-name cx))
  (define view (vc-jj-view name))
  (define listed (hash-try-get vc-jj-lists name))
  (cond
    [view (hash-ref view "root")]
    [listed (hash-ref listed "root")]
    [else (message! cx "Not a Jujutsu buffer: C-x g opens the status of a repository") #f]))

;;; The status buffer

(define (vc-jj-hunks! name path)
  (define key (vc-file-key "jj" path))
  (define cached (hash-try-get (hash-ref (vc-jj-view name) "hunks") key))
  (or cached
      (let ([found (with-handler
                    (lambda (failure) (list))
                    (vc-jj-file-hunks (hash-ref (vc-jj-view name) "root") "@" path))])
        (vc-jj-put! name "hunks" (hash-insert (hash-ref (vc-jj-view name) "hunks") key found))
        found)))

(define (vc-jj-add-file! name row add!)
  (define view (vc-jj-view name))
  (define path (list-ref row 1))
  (define open (vc-open? view (vc-file-key "jj" path) #f))
  (define from (list-ref row 5))
  (add! (string-append (if open "▾ " "▸ ") (vc-pad (list-ref row 2) 11)
                       (if (equal? from "") "" (string-append from " -> "))
                       path
                       (if (member path (hash-ref view "marks")) "  ✓ to split" "")
                       (if (equal? (list-ref row 3) "") "" (string-append "  +" (list-ref row 3) " −" (list-ref row 4))))
        (list "file" path))
  (when open
    (define hunks (vc-jj-hunks! name path))
    (if (null? hunks)
        (add! "    (no text changes)" (list "nodiff" path))
        (let loop ([left hunks] [at 0])
          (unless (null? left)
            (define hunk (car left))
            (define start (max 1 (string->number (list-ref hunk 3))))
            (add! (string-append "  " (car hunk)) (list "hunk" path start at))
            (let draw ([drawn (vc-hunk-draw path (drop hunk 5))])
              (unless (null? drawn)
                (add! (car drawn) (list "hunk-line" path start at) (cadr drawn))
                (draw (cddr drawn))))
            (loop (cdr left) (+ at 1)))))))

;; The text of the buffer, its rows and the faces of its lines.
(define (vc-jj-layout name)
  (define view (vc-jj-view name))
  (define lines (list))
  (define rows (list))
  (define specs (list))
  (define (add! line row . faces)
    (unless (or (null? faces) (equal? (car faces) ""))
      (set! specs (cons (car faces) (cons (number->string (length lines)) specs))))
    (set! lines (cons line lines))
    (set! rows (cons row rows)))
  (for-each
   (lambda (head) (add! (list-ref head 1) (list (car head) (list-ref head 3) (list-ref head 4)) (list-ref head 2)))
   (hash-ref view "head"))
  (add! (if (hash-ref view "colocated")
            "Colocated with Git, opened as JJ · read without snapshotting; g takes a snapshot"
            "Read without snapshotting; g takes a snapshot")
        (list "note"))
  (define files (hash-ref view "files"))
  (unless (null? files)
    (define open (vc-open? view "section:changes" #t))
    (add! "" (list "blank"))
    (add! (string-append (if open "▾ " "▸ ") "Changes in @ (" (number->string (length files)) ")")
          (list "section" "changes"))
    (when open (for-each (lambda (row) (vc-jj-add-file! name row add!)) files)))
  (define conflicts (hash-ref view "conflicts"))
  (unless (null? conflicts)
    (define open (vc-open? view "section:conflicts" #t))
    (add! "" (list "blank"))
    (add! (string-append (if open "▾ " "▸ ") "Conflicts (" (number->string (length conflicts)) ")")
          (list "section" "conflicts"))
    (when open
      (for-each
       (lambda (row)
         (add! (string-append "  " (vc-pad (list-ref row 2) 9) (list-ref row 1)
                              (if (= (vc-jj-sides (list-ref row 2)) 2)
                                  "  RET opens the merge editor"
                                  "  RET says how: only 2-sided conflicts open in the merge editor"))
               (list "conflict" (list-ref row 1) (list-ref row 2))))
       conflicts)))
  (define log-open (vc-open? view "section:log" #t))
  (add! "" (list "blank"))
  (add! (string-append (if log-open "▾ " "▸ ") "Log " vc-jj-revset) (list "section" "log"))
  (when log-open
    (for-each
     (lambda (row)
       (if (equal? (car row) "node")
           (add! (list-ref row 1) (list "node" (list-ref row 3) (list-ref row 4) (list-ref row 5)) (list-ref row 2))
           (add! (list-ref row 1) (list "link") (list-ref row 2))))
     (hash-ref view "log"))
    (when (hash-ref view "more")
      (add! "~  (older changes are read as you scroll)" (list "more"))))
  (list (string-join (reverse lines) "\n") (reverse rows) (reverse specs)))

(define (vc-jj-locator row)
  (if (member (car row) (list "hunk" "hunk-line" "nodiff"))
      (list "file" (list-ref row 1))
      row))

(define (vc-jj-draw! cx name locator old-line)
  (define laid (vc-jj-layout name))
  (define rows (cadr laid))
  (vc-jj-put! name "rows" rows)
  (define found (and locator (vc-index-of rows locator)))
  (refresh-buffer-text-faced-at! cx name (car laid)
                                 (or found (min old-line (max 0 (- (length rows) 1))))
                                 (caddr laid)))

;; Reads the status and the log on a task ("all"), or only more of the log ("log"), so
;; that a long history never holds up typing. A read of everything supersedes the others.
(define (vc-jj-read! cx name keep mode)
  (define view (vc-jj-view name))
  (define root (hash-ref view "root"))
  (define generation
    (if (equal? mode "all") (+ 1 (hash-ref view "generation")) (hash-ref view "generation")))
  (define limit (hash-ref view "limit"))
  (vc-jj-put! name "generation" generation)
  (vc-jj-put! name "loading" #t)
  (vc-jj-put! name "keep" keep)
  (when (equal? (buffer-name cx) name) (vc-jj-put! name "line" (vc-current-line cx)))
  (when (equal? mode "all") (vc-jj-put! name "hunks" (hash)))
  (start-task! cx "vc jj" "vc-jj-read-done"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name (number->string generation) "failed" (vc-g7-plain failure)))
                  (let ([status (if (equal? mode "all") (vc-jj-flat (vc-jj-status root)) (list))])
                    (append (list name (number->string generation) "ok" mode (number->string (length status)))
                            status
                            (vc-jj-flat (vc-jj-log root vc-jj-revset limit))))))))

(define-command "vc-jj-read-done" "vc"
  "Show what a task read of a Jujutsu repository, in the status buffer that asked."
  "M-x v c - j j - r e a d - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (define view (vc-jj-view name))
    (cond
      [(or (not view) (not (equal? (cadr data) (number->string (hash-ref view "generation"))))) #f]
      [(equal? (caddr data) "failed")
       (vc-jj-put! name "loading" #f)
       (if (hash-ref view "ready")
           (message! cx (cadddr data))
           (set-buffer-text! cx name (string-append (cadddr data) "\n")))]
      [else
       (define mode (cadddr data))
       (define size (string->number (list-ref data 4)))
       (define rest (list-tail data 5))
       (define status (vc-jj-unflat (take rest size)))
       (define log (vc-jj-unflat (list-tail rest size)))
       (define (of kind rows) (filter (lambda (row) (equal? (car row) kind)) rows))
       (when (equal? mode "all")
         (vc-jj-put! name "head" (filter (lambda (row) (member (car row) (list "working" "parent"))) status))
         (vc-jj-put! name "colocated" (let ([found (of "colocated" status)]) (and (pair? found) (equal? (cadr (car found)) "1"))))
         (vc-jj-put! name "files" (of "file" status))
         (vc-jj-put! name "conflicts" (of "conflict" status))
         (vc-jj-put! name "marks"
                     (filter (lambda (path) (pair? (filter (lambda (row) (equal? (cadr row) path)) (of "file" status))))
                             (hash-ref view "marks"))))
       (vc-jj-put! name "more" (and (pair? log) (equal? (cadr (car log)) "1")))
       (vc-jj-put! name "log" (if (pair? log) (cdr log) (list)))
       (vc-jj-put! name "loading" #f)
       (vc-jj-put! name "ready" #t)
       (vc-jj-draw! cx name (hash-ref view "keep") (hash-ref view "line"))])))

(define (vc-jj-open! cx root)
  (define name (vc-jj-name root))
  (define before (vc-jj-view name))
  (set! vc-jj-roots (hash-insert vc-jj-roots root #t))
  (set! vc-jj-views
        (hash-insert vc-jj-views name
                     (hash "root" root "open" (if before (hash-ref before "open") (hash))
                           "hunks" (hash) "rows" (list) "head" (list) "files" (list) "conflicts" (list)
                           "log" (list) "more" #f "loading" #f "colocated" #f "limit" vc-jj-page
                           "marks" (list) "ready" #f "keep" #f "line" 0
                           "generation" (if before (hash-ref before "generation") 0))))
  (%declare-mode-files! name "vc-jj-mode")
  (set-buffer-text! cx name "Reading Jujutsu...\n")
  (display-buffer cx name)
  (vc-jj-read! cx name #f "all"))

;; Reads more of the log when the cursor nears the end of what is drawn.
(define (vc-jj-more! cx)
  (define name (buffer-name cx))
  (define view (vc-jj-view name))
  (when (and view (hash-ref view "more") (not (hash-ref view "loading"))
             (>= (vc-current-line cx) (- (length (hash-ref view "rows")) 8)))
    (vc-jj-put! name "limit" (+ (hash-ref view "limit") vc-jj-page))
    (vc-jj-read! cx name (vc-jj-row cx) "log")))

;; From the key bar's tick, for a cursor that was moved by other keys than C-n.
(define (vc-jj-follow! cx)
  (when (vc-jj-view (buffer-name cx)) (vc-jj-more! cx)))

(define-command "vc-jj-down" "vc"
  "Move to the next line, reading more of the log when the end of what is read is near."
  "C-n"
  (lambda (cx)
    (run-command! cx "next-line")
    (vc-jj-more! cx)))

;;; In the buffer

(define-command "vc-jj-toggle-fold" "vc"
  "Fold or unfold the section on this line, or show or hide the changes of the file on it."
  "TAB"
  (lambda (cx)
    (define name (buffer-name cx))
    (define row (vc-jj-row cx))
    (define kind (and row (car row)))
    (cond
      [(equal? kind "section")
       (define key (string-append "section:" (list-ref row 1)))
       (define open (vc-open? (vc-jj-view name) key #t))
       (vc-jj-put! name "open" (hash-insert (hash-ref (vc-jj-view name) "open") key (if open "closed" "open")))
       (vc-jj-draw! cx name row (vc-current-line cx))]
      [(member kind (list "file" "hunk" "hunk-line" "nodiff"))
       (define key (vc-file-key "jj" (list-ref row 1)))
       (define open (vc-open? (vc-jj-view name) key #f))
       (vc-jj-put! name "open" (hash-insert (hash-ref (vc-jj-view name) "open") key (if open "closed" "open")))
       (vc-jj-draw! cx name (vc-jj-locator row) (vc-current-line cx))]
      [else (message! cx "Nothing to fold here")])))

(define (vc-jj-move! cx step)
  (define view (vc-jj-view (buffer-name cx)))
  (define rows (if view (hash-ref view "rows") (list)))
  (define found
    (let loop ([at (+ (vc-current-line cx) step)])
      (cond
        [(or (< at 0) (>= at (length rows))) #f]
        [(member (car (list-ref rows at)) (list "section" "file" "hunk" "conflict" "node" "working" "parent" "more")) at]
        [else (loop (+ at step))])))
  (cond
    [found (define at (line-start cx found))
           (select! cx (list (list at at)) 0)
           (vc-jj-more! cx)]
    [else (message! cx "No more here")]))

(define-command "vc-jj-next" "vc" "Move to the next section, file, hunk or change." "M-n"
  (lambda (cx) (vc-jj-move! cx 1)))
(define-command "vc-jj-previous" "vc" "Move to the previous section, file, hunk or change." "M-p"
  (lambda (cx) (vc-jj-move! cx -1)))

;; The change the cursor is on, as (revision label working?): the working copy for a file
;; of it and for anywhere that is not a change.
(define (vc-jj-short id)
  (substring id 0 (min 8 (string-length id))))

(define (vc-jj-at cx)
  (define row (vc-jj-row cx))
  (define kind (and row (car row)))
  (cond
    [(equal? kind "working") (list "@" (vc-jj-short (cadr row)) #t)]
    [(equal? kind "parent") (list (caddr row) (vc-jj-short (cadr row)) #f)]
    [(and (equal? kind "node") (equal? (cadddr row) "1")) (list "@" (vc-jj-short (cadr row)) #t)]
    [(equal? kind "node") (list (caddr row) (vc-jj-short (cadr row)) #f)]
    [else (list "@" "the working copy" #t)]))

(define (vc-jj-show! cx root revision label)
  (define name (string-append "*vc-jj: " label " in " (vc-repo-name root) "*"))
  (message! cx "Reading the change...")
  (start-task! cx "vc jj show" "vc-jj-shown"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list name root "failed" (vc-g7-plain failure)))
                  (append (list name root "ok") (vc-jj-show root revision))))))

(define-command "vc-jj-shown" "vc"
  "Show the change that a task read, in a buffer of its own."
  "M-x v c - j j - s h o w n RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (caddr data) "failed") (message! cx (cadddr data))]
      [else
       (define name (car data))
       (define pairs
         (let loop ([left (cdddr data)] [lines (list)] [specs (list)] [at 0])
           (if (or (null? left) (null? (cdr left)))
               (list (reverse lines) (reverse specs))
               (loop (cddr left) (cons (car left) lines)
                     (if (equal? (cadr left) "") specs (cons (cadr left) (cons (number->string at) specs)))
                     (+ at 1)))))
       (set! vc-jj-lists (hash-insert vc-jj-lists name (hash "root" (cadr data) "kind" "show" "meta" (list))))
       (%declare-mode-files! name "vc-jj-show-mode")
       (refresh-buffer-text-faced-at! cx name (string-join (car pairs) "\n") 0 (cadr pairs))
       (display-buffer cx name)])))

(define-command "vc-jj-visit" "vc"
  "Show the change on this line, open the file on it, or read more of the log: a 2-sided conflict is resolved in the merge editor (jj resolve, with Vyne as the merge tool); one with more sides is for jj resolve in a terminal."
  "RET"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (define row (vc-jj-row cx))
    (define kind (and row (car row)))
    (cond
      [(not root) #f]
      [(member kind (list "working" "parent" "node"))
       (define at (vc-jj-at cx))
       (vc-jj-show! cx root (if (equal? (car at) "@") "@" (car at)) (cadr at))]
      [(member kind (list "file" "nodiff"))
       (open-file! cx (vc-join root (list-ref row 1)))]
      [(member kind (list "hunk" "hunk-line"))
       (open-file! cx (vc-join root (list-ref row 1)))
       (show-at-line! cx (list-ref row 2))]
      [(equal? kind "conflict") (vc-jj-resolve! cx root (list-ref row 1) (vc-jj-sides (list-ref row 2)))]
      [(equal? kind "section") (run-command! cx "vc-jj-toggle-fold")]
      [(equal? kind "more")
       (vc-jj-put! (buffer-name cx) "limit" (+ (hash-ref (vc-jj-view (buffer-name cx)) "limit") vc-jj-page))
       (vc-jj-read! cx (buffer-name cx) row "log")]
      [else (message! cx "Nothing to show here")])))

(define-command "vc-jj-reread" "vc"
  "Read the status and the log again, without taking a snapshot: the working copy is as it was last snapshotted."
  "G"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when (and root (vc-jj-view (buffer-name cx)))
      (vc-jj-read! cx (buffer-name cx) (vc-jj-row cx) "all"))))

(define-command "vc-jj-snapshot" "vc"
  "Take a snapshot of the working copy, which is the one read that does not use --ignore-working-copy, and read again."
  "g"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (message! cx "Taking a snapshot...")
      (start-task! cx "vc jj snapshot" "vc-jj-snapshotted"
                   (lambda ()
                     (with-handler
                      (lambda (failure) (list root "failed" (vc-g7-plain failure)))
                      (begin (vc-jj-take-snapshot root) (list root "ok" ""))))))))

(define-command "vc-jj-snapshotted" "vc"
  "Say how a snapshot went and read the repository again."
  "M-x v c - j j - s n a p s h o t t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (cadr data) "failed") (message! cx (string-append "Snapshot failed: " (caddr data)))]
      [else
       (define name (vc-jj-name (car data)))
       (when (vc-jj-view name)
         (vc-jj-read! cx name (and (equal? (buffer-name cx) name) (vc-jj-row cx)) "all"))
       (message! cx "Snapshot taken: the working copy is read as it is now")])))

;;; Running a verb

;; A run of Jujutsu is an entry of *vc-process: <repo>*, as Git's are; Rust builds the line
;; and checks every name in it, and the process writes into a buffer of its own.
(define (vc-jj-run! cx root verb args after)
  (set! vc-run-count (+ vc-run-count 1))
  (define id (number->string vc-run-count))
  (vc-run-put! root
               (hash "id" id "root" root "verb" (string-append "jj-" verb) "shown" (string-append "jj " verb)
                     "state" "starting" "start" (vc-now-ms) "ms" 0 "summary" "" "hint" "" "output" ""
                     "live" "" "fold" "" "behind" "" "remote" "" "branch" "" "options" args "after" after
                     "buffer" (string-append " *vc-run " id "*") "conflicts" (list)))
  (vc-process-draw! cx root (list "entry" id))
  (message! cx (string-append "Running jj " verb "... ($ shows how it goes)"))
  (start-task! cx "vc jj" "vc-run-built"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "failed" root id (vc-g7-plain failure)))
                  (append (list "ok" root id) (vc-jj-command root verb args))))))

(define (vc-jj-ask! cx question data extra)
  (prompt-with-data! cx question "vc-jj-confirm"
                     (append (list (list "no" "leave everything as it is") (list "yes" "go on")) extra)
                     data)
  (set-history-order! cx #f))

(define-command "vc-jj-confirm" "vc"
  "Do what was asked of Jujutsu, once the answer is yes."
  "M-x v c - j j - c o n f i r m RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(or (not answer) (not (equal? answer "yes")) (null? data)) (message! cx "Nothing done")]
      [(equal? (car data) "abandon") (vc-jj-run! cx (cadr data) "abandon" (list (caddr data)) "")]
      [(equal? (car data) "undo") (vc-jj-run! cx (cadr data) "undo" (list) "")]
      [(equal? (car data) "rebase") (vc-jj-run! cx (cadr data) "rebase" (cddr data) "")]
      [(equal? (car data) "diffedit-cancel") (vc-de-cancel! cx (cadr data))]
      [(equal? (car data) "restore") (vc-jj-run! cx (cadr data) "op-restore" (list (caddr data)) "")]
      [(equal? (car data) "delete-bookmark") (vc-jj-run! cx (cadr data) "bookmark-delete" (list (caddr data)) "")]
      [(equal? (car data) "forget") (vc-jj-run! cx (cadr data) "workspace-forget" (list (caddr data)) "")]
      [(equal? (car data) "push")
       ;; (push root rewrite? remote names...): a push that replaces commits asks again.
       (define root (cadr data))
       (define rewrite (equal? (caddr data) "1"))
       (define remote (cadddr data))
       (define names (list-tail data 4))
       (if rewrite
           (vc-jj-ask! cx (string-append remote " has commits that this push would replace, and a replaced commit is gone from there. Really? ")
                       (append (list "push-go" root "0" remote) names) (list))
           (vc-jj-run! cx root "git-push" (cons remote names) ""))]
      [(equal? (car data) "push-go")
       (vc-jj-run! cx (cadr data) "git-push" (cons (cadddr data) (list-tail data 4)) "")]
      [else (message! cx "Nothing done")])))

;;; Changes: describe, new, squash, split, edit, abandon

;; The message buffer is G4's: COMMIT_EDITMSG, here in .jj; C-c C-c runs jj, C-c C-k leaves it.
(define (vc-jj-message-open! cx root kind args text comment)
  (define existing (buffer-id cx "COMMIT_EDITMSG"))
  (when existing (discard-buffer! cx existing (buffer-version cx existing)))
  (define path
    (vc-jj-write-message root (string-append (if (equal? text "") "\n" (string-append text "\n\n")) comment)))
  (vc-commit-set! (list "root" root "status" (vc-jj-name root) "kind" kind "args" args "extra" (list) "back" -1 "then" #f))
  (open-file! cx path))

(define (vc-jj-message-of text)
  (trim (string-join (filter (lambda (line) (not (starts-with? line "#"))) (split-many text "\n")) "\n")))

;; C-c C-c in the message of a describe or a split.
(define (vc-jj-commit-go! cx root kind args)
  (define text (vc-commit-text cx))
  (define message (and text (vc-jj-message-of text)))
  (cond
    [(not text) (message! cx "The message buffer is gone: d starts again")]
    [(equal? message "") (message! cx "Nothing to describe with: the message is empty")]
    [else
     (define status (vc-commit-get "status"))
     (define id (buffer-id cx "COMMIT_EDITMSG"))
     (when id (discard-buffer! cx id (buffer-version cx id)))
     (set! vc-commit-state (hash))
     (when (and status (buffer-id cx status)) (display-buffer cx status))
     (if (equal? kind "jj-describe")
         (vc-jj-run! cx root "describe" (list (car args) message) "")
         (begin
           (vc-jj-run! cx root "split" (append (list (car args) message) (cdr args)) "")
           (when (vc-jj-view status) (vc-jj-put! status "marks" (list)))))]))

(define-command "vc-jj-describe" "vc"
  "Write the description of the change at point, or of the working copy, in a message buffer: C-c C-c runs jj describe with it."
  "d"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (define at (vc-jj-at cx))
      (define text (with-handler (lambda (failure) #f) (vc-jj-description root (car at))))
      (if text
          (vc-jj-message-open! cx root "jj-describe" (list (car at)) text
                               (string-append "# Describing " (cadr at) ". C-c C-c saves it with jj describe; lines starting with # are left out.\n"))
          (message! cx "Cannot read the description")))))

(define-command "vc-jj-new" "vc"
  "Start a new change on the change at point, or on the working copy."
  "n"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (define at (vc-jj-at cx))
      (vc-jj-run! cx root "new" (list (if (equal? (car at) "@") "" (car at)) "") ""))))

;; The changes of the log, to choose from.
(define (vc-jj-change-source name)
  (map (lambda (row) (list (list-ref row 4) (trim (list-ref row 1))))
       (filter (lambda (row) (equal? (car row) "node")) (hash-ref (vc-jj-view name) "log"))))

(define-command "vc-jj-squash" "vc"
  "Squash the change at point, or the working copy, into its parent."
  "s"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (define at (vc-jj-at cx))
      (vc-jj-run! cx root "squash" (list (car at)) ""))))

(define-command "vc-jj-squash-into" "vc"
  "Squash the change at point, or the working copy, into a change chosen from the log."
  "M-x v c - j j - s q u a s h - i n t o RET"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (define at (vc-jj-at cx))
      (prompt-with-data! cx (string-append "Squash " (cadr at) " into: ") "vc-jj-squash-chosen"
                         (vc-jj-change-source (buffer-name cx)) (list root (car at))))))

(define-command "vc-jj-squash-chosen" "vc" "Squash into the change that was chosen."
  "M-x v c - j j - s q u a s h - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (pair? data) (not (equal? answer "")))
        (vc-jj-run! cx (car data) "squash" (list (cadr data) answer) "")
        (message! cx "Nothing squashed"))))

;; The changes of the log by their change ids, which survive a rebase (a commit id does not).
(define (vc-jj-rebase-source name)
  (map (lambda (row) (list (list-ref row 3) (trim (list-ref row 1))))
       (filter (lambda (row) (equal? (car row) "node")) (hash-ref (vc-jj-view name) "log"))))

;; Rebase (the r menu): what moves is the change at point alone (-r), with its descendants
;; (--source) or its whole branch (--branch); where to is chosen from the log, onto it
;; (--destination), after it or before it. Rust checks every name; a question comes first.
(define (vc-jj-rebase-word arguments)
  (cond [(member "--source" arguments) "s"] [(member "--branch" arguments) "b"] [else "r"]))

(define (vc-jj-rebase-place arguments)
  (cond [(member "--insert-after" arguments) "A"] [(member "--insert-before" arguments) "B"] [else "d"]))

(define (vc-jj-rebase! cx arguments)
  (define root (vc-jj-root cx))
  (when root
    (define at (vc-jj-at cx))
    (if (and (member "--source" arguments) (member "--branch" arguments))
        (message! cx "Choose one of: its descendants (- s) or its whole branch (- b)")
        (if (and (member "--insert-after" arguments) (member "--insert-before" arguments))
            (message! cx "Choose one of: after (- A) or before (- B) the destination")
            (let ([word (vc-jj-rebase-word arguments)] [place (vc-jj-rebase-place arguments)])
              (prompt-with-data! cx (string-append "Rebase " (cadr at) " "
                                                   (cond [(equal? place "A") "after: "] [(equal? place "B") "before: "] [else "onto: "])
                                                   )
                                 "vc-jj-rebase-chosen"
                                 (vc-jj-rebase-source (buffer-name cx)) (list root word (car at) place (cadr at))))))))

(define-command "vc-jj-rebase-chosen" "vc" "Ask before rebasing onto the change that was chosen."
  "M-x v c - j j - r e b a s e - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (if (and answer (pair? data) (not (equal? answer "")))
        (let ([word (cadr data)] [place (cadddr data)])
          (vc-jj-ask! cx (string-append "Rebase " (car (cddddr data))
                                        (cond [(equal? word "s") " and its descendants"] [(equal? word "b") " and its whole branch"] [else " alone"])
                                        (cond [(equal? place "A") " after "] [(equal? place "B") " before "] [else " onto "])
                                        answer "? It rewrites history; u undoes it. ")
                      (list "rebase" (car data) word (caddr data) place answer) (list)))
        (message! cx "Nothing rebased"))))

(define-menu 'vc-jj-rebase-menu "Rebase" "Move the change at point, or its descendants or branch, onto, after or before another change."
  (list
   (list "What moves (the change alone, if none)"
         (menu-switch "- s" "the change and its descendants" "--source")
         (menu-switch "- b" "the change's whole branch" "--branch"))
   (list "Where to (onto, if none)"
         (menu-switch "- A" "after the destination" "--insert-after")
         (menu-switch "- B" "before the destination" "--insert-before"))
   (list "Rebase"
         (menu-action "r" "choose the destination from the log..." (lambda (cx arguments) (vc-jj-rebase! cx arguments))))))

(define-command "vc-jj-mark" "vc"
  "Mark or unmark the file at point for a split by files."
  "m"
  (lambda (cx)
    (define name (buffer-name cx))
    (define row (vc-jj-row cx))
    (cond
      [(and row (member (car row) (list "file" "hunk" "hunk-line" "nodiff")))
       (define path (list-ref row 1))
       (define marks (hash-ref (vc-jj-view name) "marks"))
       (vc-jj-put! name "marks" (if (member path marks) (filter (lambda (one) (not (equal? one path))) marks) (append marks (list path))))
       (vc-jj-draw! cx name (vc-jj-locator row) (vc-current-line cx))]
      [else (message! cx "m marks a file of the changes in @ for S, split by files")])))

(define-command "vc-jj-split" "vc"
  "Split the files marked (m), or the file at point, off the working copy into a change of their own: the message buffer is for it."
  "S"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (define name (buffer-name cx))
    (define row (vc-jj-row cx))
    (when root
      (define marks (hash-ref (vc-jj-view name) "marks"))
      (define files
        (cond [(pair? marks) marks]
              [(and row (member (car row) (list "file" "hunk" "hunk-line" "nodiff"))) (list (list-ref row 1))]
              [else (list)]))
      (if (null? files)
          (message! cx "Choose the files to split off: m marks one, or put the cursor on one")
          (vc-jj-message-open! cx root "jj-split" (cons "@" files) ""
                               (string-append "# Splitting " (number->string (length files))
                                              (if (= (length files) 1) " file" " files")
                                              " out of the working copy: " (string-join files ", ")
                                              ".\n# They become a change of their own, below what is left. C-c C-c does it with this message;\n# lines starting with # are left out.\n"))))))

(define-command "vc-jj-edit" "vc"
  "Make the change at point the working copy, to edit it."
  "e"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (define at (vc-jj-at cx))
      (if (equal? (car at) "@")
          (message! cx "That is the working copy already")
          (vc-jj-run! cx root "edit" (list (car at)) "")))))

(define-command "vc-jj-abandon" "vc"
  "Abandon the change at point, after asking: its changes are dropped and what is on it moves onto its parent."
  "a"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (define at (vc-jj-at cx))
      (vc-jj-ask! cx (string-append "Abandon " (cadr at) "? Its changes are dropped from the history; u undoes it. ")
                  (list "abandon" root (car at)) (list)))))

;;; Bookmarks

(define (vc-jj-bookmark-rows root) (with-handler (lambda (failure) (list)) (vc-jj-bookmarks root)))

(define (vc-jj-bookmark-ask! cx verb)
  (define root (vc-jj-root cx))
  (when root
    (define rows (vc-jj-bookmark-rows root))
    (define at (vc-jj-at cx))
    (define found
      (cond
        [(member verb (list "move" "delete"))
         (map (lambda (b) (list (car b) (string-append "at " (cadddr b))))
              (filter (lambda (b) (equal? (cadr b) "")) rows))]
        [(equal? verb "track")
         (map (lambda (b) (list (string-append (car b) "@" (cadr b)) "not followed yet"))
              (filter (lambda (b) (and (not (equal? (cadr b) "")) (equal? (caddr b) "0"))) rows))]
        [else
         (map (lambda (b) (list (string-append (car b) "@" (cadr b)) "followed"))
              (filter (lambda (b) (and (not (equal? (cadr b) "")) (equal? (caddr b) "1"))) rows))]))
    (if (null? found)
        (message! cx (string-append "No bookmark to " verb))
        (prompt-with-data! cx (string-append (cond [(equal? verb "move") "Move bookmark to "]
                                                  [(equal? verb "delete") "Delete bookmark: "]
                                                  [(equal? verb "track") "Follow remote bookmark: "]
                                                  [else "Stop following remote bookmark: "])
                                             (if (equal? verb "move") (string-append (cadr at) ": ") ""))
                           "vc-jj-bookmark-chosen" found (list verb root (car at))))))

(define-command "vc-jj-bookmark-chosen" "vc" "Do what was asked of the bookmark that was chosen."
  "M-x v c - j j - b o o k m a r k - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not (and answer (pair? data) (not (equal? answer "")))) (message! cx "No bookmark chosen")]
      [(equal? (car data) "delete")
       (vc-jj-ask! cx (string-append "Delete bookmark " answer "? A push then deletes it on the remote too. ")
                   (list "delete-bookmark" (cadr data) answer) (list))]
      [(equal? (car data) "move") (vc-jj-run! cx (cadr data) "bookmark-move" (list answer (caddr data)) "")]
      [(equal? (car data) "track") (vc-jj-run! cx (cadr data) "bookmark-track" (list answer) "")]
      [else (vc-jj-run! cx (cadr data) "bookmark-untrack" (list answer) "")])))

(define-command "vc-jj-bookmark-create" "vc"
  "Create a bookmark at the change at point, or at the working copy, named by what is typed."
  "M-x v c - j j - b o o k m a r k - c r e a t e RET"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (define at (vc-jj-at cx))
      (set! vc-jj-pending (hash "root" root "revision" (car at)))
      (prompt-text! cx (string-append "New bookmark at " (cadr at) ": ") "vc-jj-bookmark-named" ""))))

(define-command "vc-jj-bookmark-named" "vc" "Create the bookmark that was named."
  "M-x v c - j j - b o o k m a r k - n a m e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-jj-pending "root"))
    (if (and answer root (not (equal? (trim answer) "")))
        (vc-jj-run! cx root "bookmark-create" (list (trim answer) (hash-try-get vc-jj-pending "revision")) "")
        (message! cx "No bookmark created"))))

(define-menu 'vc-jj-bookmark-menu "Bookmark" "Create, move, delete and follow the bookmarks of a Jujutsu repository."
  (list
   (list "Bookmark"
         (menu-action "c" "create at the change at point..." (lambda (cx arguments) (run-command! cx "vc-jj-bookmark-create")))
         (menu-action "m" "move one to the change at point..." (lambda (cx arguments) (vc-jj-bookmark-ask! cx "move")))
         (menu-action "d" "delete..." (lambda (cx arguments) (vc-jj-bookmark-ask! cx "delete")))
         (menu-action "t" "follow a remote bookmark..." (lambda (cx arguments) (vc-jj-bookmark-ask! cx "track")))
         (menu-action "u" "stop following a remote bookmark..." (lambda (cx arguments) (vc-jj-bookmark-ask! cx "untrack"))))))

;;; Fetch and push

(define (vc-jj-remote-rows root) (with-handler (lambda (failure) (list)) (vc-jj-remotes root)))

(define-command "vc-jj-fetch" "vc"
  "Fetch the commits of a remote with jj git fetch: the one remote there is, or the one chosen, or all."
  "f"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (define remotes (vc-jj-remote-rows root))
      (cond
        [(null? remotes) (message! cx "This repository has no remote")]
        [(null? (cdr remotes)) (vc-jj-run! cx root "git-fetch" (list (car (car remotes))) "")]
        [else (prompt-with-data! cx "Fetch from: " "vc-jj-remote-chosen"
                                 (cons (list "all" "every remote") (map (lambda (r) (list (car r) (cadr r))) remotes))
                                 (list "fetch" root))]))))

(define-command "vc-jj-push" "vc"
  "Push bookmarks with jj git push: choose the remote and the bookmarks, see what moves, and answer."
  "P"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (define remotes (vc-jj-remote-rows root))
      (cond
        [(null? remotes) (message! cx "This repository has no remote")]
        [(null? (cdr remotes)) (vc-jj-push-which! cx root (car (car remotes)))]
        [else (prompt-with-data! cx "Push to: " "vc-jj-remote-chosen"
                                 (map (lambda (r) (list (car r) (cadr r))) remotes)
                                 (list "push" root))]))))

(define-command "vc-jj-remote-chosen" "vc" "Go on with the remote that was chosen."
  "M-x v c - j j - r e m o t e - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not (and answer (pair? data) (not (equal? answer "")))) (message! cx "No remote chosen")]
      [(equal? (car data) "fetch")
       (vc-jj-run! cx (cadr data) "git-fetch" (list (if (equal? answer "all") "" answer)) "")]
      [else (vc-jj-push-which! cx (cadr data) answer)])))

(define (vc-jj-push-which! cx root remote)
  (define names (map car (filter (lambda (b) (equal? (cadr b) "")) (vc-jj-bookmark-rows root))))
  (prompt-with-data! cx (string-append "Push to " remote ": ") "vc-jj-push-chosen"
                     (append (list (list "default" "the bookmarks Jujutsu would push: those at or below the working copy")
                                   (list "all" "every bookmark"))
                             (map (lambda (name) (list name "this bookmark")) names))
                     (list root remote)))

(define-command "vc-jj-push-chosen" "vc"
  "Ask Jujutsu what the push would move, once the bookmarks are chosen, and ask before it is done."
  "M-x v c - j j - p u s h - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not (and answer (pair? data) (not (equal? answer "")))) (message! cx "Nothing pushed")]
      [else
       (define root (car data))
       (define remote (cadr data))
       (define bookmark (cond [(equal? answer "default") ""] [(equal? answer "all") "--all"] [else answer]))
       ;; Asked here, not on a task: what it says is asked about next, and a task cannot ask.
       ;; It is a local read (jj's dry run reaches no remote), within jj's time limit.
       (define rows (with-handler (lambda (failure) (vc-g7-plain failure)) (vc-jj-push-plan root remote bookmark)))
       (if (string? rows)
           (message! cx (string-append "Cannot tell what a push would move: " rows))
           (vc-jj-plan-ask! cx root remote rows))])))

;; Shows what a push would move, and asks before it is done.
(define (vc-jj-plan-ask! cx root remote rows)
  (define (of kind) (filter (lambda (row) (equal? (car row) kind)) rows))
  (define moves (of "move"))
  (define notes (of "note"))
  (define rewrite (pair? (of "rewrite")))
  (if (null? moves)
      (message! cx (string-append "Nothing to push to " remote
                                  (if (null? notes) "" (string-append ": " (cadr (car notes))))))
      (vc-jj-ask! cx (string-append "Push " (vc-jj-moves-text moves) " to " remote "? "
                                    (if rewrite "It replaces commits the remote has. " ""))
                  (append (list "push" root (if rewrite "1" "0") remote) (map (lambda (row) (list-ref row 2)) moves))
                  (list))))

;; "main (forward), topic (add)": what a push moves, as the question says it; more than
;; four are counted.
(define (vc-jj-moves-text moves)
  (define (one row) (string-append (list-ref row 2) " (" (list-ref row 1) ")"))
  (if (> (length moves) 4)
      (string-append (string-join (map one (take moves 4)) ", ") " and " (number->string (- (length moves) 4)) " more")
      (string-join (map one moves) ", ")))

;;; Operations: undo and restore

;; A line cut to `width` characters, with … where text was left out.
(define (vc-jj-clip text width)
  (if (<= (string-length text) width)
      text
      (string-append (substring text 0 (- width 1)) "…")))

(define (vc-jj-ops-load! cx root)
  (define name (vc-jj-ops-name root))
  (define rows (with-handler (lambda (failure) (to-string failure)) (vc-jj-operations root 40)))
  (cond
    [(string? rows) (message! cx (string-append "Cannot read the operations: " rows))]
    [else
     (define before (hash-try-get vc-jj-lists name))
     (define old-line (if (and before (equal? (buffer-name cx) name)) (vc-current-line cx) 2))
     (define width (max 40 (- (or (window-width cx (current-window cx)) 100) 2)))
     (define text
       (string-append
        "Operations of " (vc-repo-name root) " · the newest first, @ is where the repository is\n\n"
        (string-join
         (map (lambda (row)
                (define root-op (equal? (list-ref row 0) "000000000000"))
                (vc-jj-clip
                 (string-append (if (equal? (list-ref row 4) "1") "@  " "○  ")
                                (vc-pad (if root-op "root" (list-ref row 0)) 14)
                                (vc-pad (if root-op "" (list-ref row 1)) 16)
                                (if root-op "the empty start of the repository" (list-ref row 2)))
                 width))
              rows)
         "\n")))
     (set! vc-jj-lists
           (hash-insert vc-jj-lists name
                        (hash "root" root "kind" "ops"
                              "meta" (append (list (list "title") (list "blank"))
                                             (map (lambda (row) (list "op" (list-ref row 0) (list-ref row 4) (list-ref row 2))) rows)))))
     (%declare-mode-files! name "vc-jj-ops-mode")
     (refresh-buffer-text-faced-at! cx name text (min old-line (+ 1 (length rows))) (list))]))

(define (vc-jj-list-row cx)
  (define view (hash-try-get vc-jj-lists (buffer-name cx)))
  (define meta (if view (hash-ref view "meta") (list)))
  (define line (vc-current-line cx))
  (and view (< line (length meta)) (list-ref meta line)))

(define-command "vc-jj-operations-open" "vc"
  "Show the operation log of the repository: what was done to it, newest first."
  "o"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (vc-jj-ops-load! cx root)
      (display-buffer cx (vc-jj-ops-name root)))))

(define (vc-jj-undo-ask! cx root)
  (define now (with-handler (lambda (failure) (list)) (vc-jj-operations root 1)))
  (if (null? now)
      (message! cx "Cannot read the operations")
      (vc-jj-ask! cx (string-append "Undo the last operation: " (list-ref (car now) 2) " (" (list-ref (car now) 1) ")? ")
                  (list "undo" root) (list))))

(define-command "vc-jj-undo" "vc"
  "Undo the last operation of the repository, after asking what it was."
  "u"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root (vc-jj-undo-ask! cx root))))

(define-command "vc-jj-op-restore" "vc"
  "Restore the repository to the state after the operation at point, after asking. Later operations stay in the log."
  "r"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (define row (vc-jj-list-row cx))
    (cond
      [(not (and root row (equal? (car row) "op"))) (message! cx "Not on an operation")]
      [(equal? (caddr row) "1") (message! cx "The repository is at that operation already")]
      [else
       (vc-jj-ask! cx (string-append "Restore the repository to the state after " (cadr row) " (" (cadddr row) ")? Later operations stay in the log, so u can go back. ")
                   (list "restore" root (cadr row)) (list))])))

(define (vc-jj-list-move! cx step)
  (define view (hash-try-get vc-jj-lists (buffer-name cx)))
  (define meta (if view (hash-ref view "meta") (list)))
  (let loop ([at (+ (vc-current-line cx) step)])
    (cond
      [(or (< at 0) (>= at (length meta))) (message! cx "No more here")]
      [(member (car (list-ref meta at)) (list "op" "workspace"))
       (let ([place (line-start cx at)]) (select! cx (list (list place place)) 0))]
      [else (loop (+ at step))])))

(define-command "vc-jj-list-next" "vc" "Move to the next line of the list." "n"
  (lambda (cx) (vc-jj-list-move! cx 1)))
(define-command "vc-jj-list-previous" "vc" "Move to the previous line of the list." "p"
  (lambda (cx) (vc-jj-list-move! cx -1)))

(define-command "vc-jj-list-refresh" "vc" "Read the list again." "g"
  (lambda (cx)
    (define view (hash-try-get vc-jj-lists (buffer-name cx)))
    (when view
      (if (equal? (hash-ref view "kind") "ops")
          (vc-jj-ops-load! cx (hash-ref view "root"))
          (when (equal? (hash-ref view "kind") "workspaces") (vc-jj-workspaces-load! cx (hash-ref view "root")))))))

(define-command "vc-jj-status-open" "vc" "Go to the status buffer of this repository." "s"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root (vc-jj-open! cx root))))

;;; Workspaces

(define (vc-jj-workspaces-load! cx root)
  (define name (vc-jj-workspaces-name root))
  (define rows (with-handler (lambda (failure) (to-string failure)) (vc-jj-workspaces root)))
  (cond
    [(string? rows) (message! cx (string-append "Cannot read the workspaces: " rows))]
    [else
     (define text
       (string-append "Workspaces of " (vc-repo-name root) " · a adds one, k forgets one\n\n"
                      (string-join
                       (map (lambda (row)
                              (string-append (vc-pad (list-ref row 0) (+ 2 (apply max 12 (map (lambda (r) (string-length (list-ref r 0))) rows)))) (vc-pad (list-ref row 1) 10)
                                             (vc-pad (list-ref row 2) 10)
                                             (if (equal? (list-ref row 3) "") "(no description set)" (list-ref row 3))))
                            rows)
                       "\n")))
     (set! vc-jj-lists
           (hash-insert vc-jj-lists name
                        (hash "root" root "kind" "workspaces"
                              "meta" (append (list (list "title") (list "blank"))
                                             (map (lambda (row) (list "workspace" (list-ref row 0))) rows)))))
     (%declare-mode-files! name "vc-jj-workspaces-mode")
     (refresh-buffer-text-faced-at! cx name text 2 (list))]))

(define-command "vc-jj-workspaces-open" "vc"
  "List the workspaces of the repository."
  "w"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (vc-jj-workspaces-load! cx root)
      (display-buffer cx (vc-jj-workspaces-name root)))))

(define-command "vc-jj-workspace-add" "vc"
  "Add a workspace in a folder that is asked for: it gets the name of the folder."
  "a"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (set! vc-jj-pending (hash "root" root))
      (prompt-file! cx "Workspace in: " "vc-jj-workspace-path"
                    (let ([bare (if (ends-with? root "/") (substring root 0 (- (string-length root) 1)) root)])
                      (substring bare 0 (- (string-length bare) (string-length (vc-repo-name root)))))))))

(define-command "vc-jj-workspace-path" "vc" "Add the workspace in the folder that was typed."
  "M-x v c - j j - w o r k s p a c e - p a t h RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-jj-pending "root"))
    (if (and answer root (not (equal? (trim answer) "")))
        (vc-jj-run! cx root "workspace-add" (list (trim answer) "") "")
        (message! cx "No workspace added"))))

(define-command "vc-jj-workspace-forget" "vc"
  "Forget the workspace at point, after asking: its folder is left as it is."
  "k"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (define row (vc-jj-list-row cx))
    (if (and root row (equal? (car row) "workspace"))
        (vc-jj-ask! cx (string-append "Forget workspace " (cadr row) "? Its folder is left as it is. ")
                    (list "forget" root (cadr row)) (list))
        (message! cx "Not on a workspace"))))

;;; Jujutsu conflicts and the diff editor (J3)

;; `jj resolve --tool vyne`: the merge editor on a conflict of the working copy, G10's
;; `vyne mergetool` with Jujutsu's labels. Rust builds the command line, which gives the
;; tool on it and nowhere in anyone's configuration. RET on a conflict starts it.
(define (vc-jj-sides word)
  (or (string->number (car (split-many word "-"))) 0))

(define (vc-jj-resolve! cx root path sides)
  (cond
    [(not (= sides 2))
     (message! cx (string-append path " has " (number->string sides) " sides: only 2-sided conflicts open in the merge editor. Resolve it with jj resolve in a terminal"))]
    [else
     (define labels (with-handler (lambda (failure) (list "base" "left" "right")) (vc-jj-conflict-labels root path)))
     (vc-jj-run! cx root "resolve" (cons path labels) "")]))

;; `jj split -i` and `jj squash -i`: Vyne is the diff editor. `vyne diffedit LEFT RIGHT`
;; asks for the buffer *jj split: <change>* on the two trees. Rust reads them into files,
;; the Tree-sitter items the lines change, hunks and lines, and writes what is chosen into
;; RIGHT (vcsplit.rs); this draws it and keeps the choice, by line number.
(define-major-mode "vc-split-mode" "JJ diff editor"
  "Choose what goes into the first change of a jj split, or what a jj squash moves into the parent, by line, hunk, Tree-sitter item or file. SPC chooses the line, item, hunk or file at point, o the item at point, O widens the choice to the item around it, h the hunk, f the file, a all or none, TAB switches between lines and syntax items, RET folds, n and p move, C-c C-c does it and C-c C-k cancels."
  (list))

;; By buffer name: the answer's file, the trees, what it is for, the files as Rust gave
;; them, what is chosen (a file and line number to #t), how it is shown, what is folded and
;; the rows of its lines. And the names of those that are open, and those to show.
(define vc-de-views (hash))
(define vc-de-names (list))
(define vc-de-show (list))
(define (vc-de-view name) (hash-try-get vc-de-views name))
(define (vc-de-put! name key value)
  (set! vc-de-views (hash-insert vc-de-views name (hash-insert (hash-ref vc-de-views name) key value))))
(define (vc-de-squash? cx)
  (define view (vc-de-view (buffer-name cx)))
  (and view (equal? (hash-ref view "verb") "squash")))

(define (vc-de-key f l) (string-append (number->string f) ":" (number->string l)))

;; The files of the rows Rust gave, each a hash with its hunks, items and lines in order.
;; An item is (id parent label kind newness direct short), a line (number item hunk sign
;; text left right) and a hunk (number header).
(define (vc-de-model rows)
  (define files (list))
  (define (update! key value) (set! files (cons (hash-insert (car files) key value) (cdr files))))
  (define (num row at) (string->number (list-ref row at)))
  (for-each
   (lambda (row)
     (define kind (car row))
     (cond
       [(equal? kind "file")
        (set! files (cons (hash "index" (num row 1) "path" (list-ref row 2) "state" (list-ref row 3)
                                "language" (list-ref row 4) "whole" (equal? (list-ref row 5) "1") "note" (list-ref row 6)
                                "hunks" (list) "items" (list) "lines" (list))
                          files))]
       [(equal? kind "hunk")
        (update! "hunks" (cons (list (num row 2) (list-ref row 3)) (hash-ref (car files) "hunks")))]
       [(equal? kind "item")
        (update! "items" (cons (list (num row 2) (num row 3) (list-ref row 4) (list-ref row 5) (list-ref row 6) (num row 7) (list-ref row 8))
                               (hash-ref (car files) "items")))]
       [(equal? kind "line")
        (update! "lines" (cons (list (num row 2) (num row 3) (num row 4) (list-ref row 5) (list-ref row 6) (list-ref row 7) (list-ref row 8))
                               (hash-ref (car files) "lines")))]
       [else #f]))
   rows)
  (map (lambda (file)
         (define items (reverse (hash-ref file "items")))
         (hash-insert
          (hash-insert (hash-insert (hash-insert file "hunks" (reverse (hash-ref file "hunks"))) "items" items)
                       "lines" (reverse (hash-ref file "lines")))
          "parents"
          (let loop ([left items] [found (hash)])
            (if (null? left) found (loop (cdr left) (hash-insert found (number->string (car (car left))) (cadr (car left))))))))
       (reverse files)))

;; Line numbers of a file's lines, of an item's own, of an item with all within it, of a hunk.
(define (vc-de-all-lines file) (map car (hash-ref file "lines")))
(define (vc-de-item-lines file item)
  (map car (filter (lambda (line) (= (cadr line) item)) (hash-ref file "lines"))))
(define (vc-de-chain file item)
  (let loop ([at item] [found (list)])
    (if (or (< at 0) (> (length found) 60))
        (reverse found)
        (loop (let ([up (hash-try-get (hash-ref file "parents") (number->string at))]) (if up up -1)) (cons at found)))))
(define (vc-de-subtree-lines file item)
  (map car (filter (lambda (line) (member item (vc-de-chain file (cadr line)))) (hash-ref file "lines"))))
(define (vc-de-hunk-lines file hunk)
  (map car (filter (lambda (line) (= (caddr line) hunk)) (hash-ref file "lines"))))

(define (vc-de-count view f lines)
  (length (filter (lambda (l) (hash-try-get (hash-ref view "chosen") (vc-de-key f l))) lines)))
(define (vc-de-box view f lines)
  (define n (vc-de-count view f lines))
  (cond [(= n 0) "[ ]"] [(= n (length lines)) "[x]"] [else "[~]"]))
(define (vc-de-set! name f lines on)
  (vc-de-put! name "chosen"
              (let loop ([left lines] [h (hash-ref (vc-de-view name) "chosen")])
                (if (null? left) h (loop (cdr left) (hash-insert h (vc-de-key f (car left)) on))))))
;; Chooses them all, unless they all are chosen: then none.
(define (vc-de-toggle! name f lines)
  (define view (vc-de-view name))
  (vc-de-set! name f lines (not (and (pair? lines) (= (vc-de-count view f lines) (length lines))))))

(define (vc-de-file view f) (list-ref (hash-ref view "files") f))

;; What the choice comes to: lines chosen and in all, the files and the names of the items on each side.
(define (vc-de-tally view)
  (define files (hash-ref view "files"))
  (define chosen 0)
  (define total 0)
  (define names (list))
  (define kept (list))
  (define first-files 0)
  (define second-files 0)
  (define items 0)
  (for-each
   (lambda (file)
     (define f (hash-ref file "index"))
     (define lines (hash-ref file "lines"))
     (define n (vc-de-count view f (vc-de-all-lines file)))
     (set! total (+ total (length lines)))
     (set! chosen (+ chosen n))
     (when (> n 0) (set! first-files (+ first-files 1)))
     (when (< n (length lines)) (set! second-files (+ second-files 1)))
     (for-each
      (lambda (item)
        (define own (vc-de-item-lines file (car item)))
        (define k (vc-de-count view f own))
        (when (> k 0)
          (set! items (+ items 1))
          (unless (member (list-ref item 6) names) (set! names (append names (list (list-ref item 6))))))
        (when (< k (length own))
          (unless (member (list-ref item 6) kept) (set! kept (append kept (list (list-ref item 6)))))))
      (filter (lambda (item) (> (list-ref item 5) 0)) (hash-ref file "items"))))
   files)
  (hash "chosen" chosen "total" total "first-files" first-files "second-files" second-files
        "items" items "names" names "kept" kept))

(define (vc-de-files-word n) (if (= n 1) "1 file" (string-append (number->string n) " files")))
(define (vc-de-names-text names)
  (if (null? names)
      ""
      (string-append " · " (string-join (if (> (length names) 5) (append (take names 5) (list "…")) names) ", "))))

;; The text of the spec "start end face ..." moved right by `shift` bytes.
(define (vc-de-shift spec shift)
  (let loop ([words (filter (lambda (word) (not (equal? word ""))) (split-many spec " "))] [out (list)])
    (if (or (null? words) (null? (cdr words)) (null? (cddr words)))
        (string-join (reverse out) " ")
        (loop (cdddr words)
              (cons (caddr words)
                    (cons (number->string (+ shift (string->number (cadr words))))
                          (cons (number->string (+ shift (string->number (car words)))) out)))))))

(define (vc-de-closed? view key) (equal? (hash-try-get (hash-ref view "closed") key) "closed"))

;; Faces are put over lines as byte ranges, since a font lock rule is too dear: the room
;; for them is the same for every package.
(define (vc-de-bytes text)
  (apply + (map (lambda (c)
                  (define n (char->integer c))
                  (cond [(< n 128) 1] [(< n 2048) 2] [(< n 65536) 3] [else 4]))
                (string->list text))))
(define (vc-de-box-face box)
  (cond [(equal? box "[x]") "success"] [(equal? box "[~]") "warning"] [else "muted"]))
;; The face of a check box that starts `at` bytes into a line.
(define (vc-de-box-spec box at)
  (string-append (number->string at) " " (number->string (+ at 3)) " " (vc-de-box-face box)))
(define (vc-de-whole-spec text face)
  (string-append "0 " (number->string (vc-de-bytes text)) " " face))

;; The text of the buffer, the row of each line and the faces of its lines.
(define (vc-de-layout name)
  (define view (vc-de-view name))
  (define by-items (equal? (hash-ref view "mode") "items"))
  (define lines (list))
  (define rows (list))
  (define specs (list))
  (define (add! text row . faces)
    (unless (or (null? faces) (equal? (car faces) ""))
      (set! specs (cons (car faces) (cons (number->string (length lines)) specs))))
    (set! lines (cons text lines))
    (set! rows (cons row rows)))
  (define verb (hash-ref view "verb"))
  (define name-of-tool (cond [(equal? verb "squash") "jj squash -i"] [(equal? verb "split") "jj split -i"] [else "jj diff editor"]))
  (add! (string-append name-of-tool
                       (if (equal? (hash-ref view "id") "") "" (string-append "  " (hash-ref view "id")))
                       (if (equal? (hash-ref view "id") "")
                           ""
                           (if (equal? (hash-ref view "description") "") "  (no description set)" (string-append "  " (hash-ref view "description")))))
        (list "title")
        (string-append "0 " (number->string (string-length name-of-tool)) " info"))
  (define mode-text (string-append "Choose by  " (if by-items "○ Lines  ● Syntax items" "● Lines  ○ Syntax items")))
  (add! mode-text (list "mode") (vc-de-whole-spec mode-text "muted"))
  (define explain
    (if by-items
        "Lines are grouped by the Tree-sitter item they change; chosen lines go into the first change."
        "Lines are grouped by hunk; chosen lines go into the first change."))
  (add! explain (list "note") (vc-de-whole-spec explain "muted"))
  (add! "" (list "blank"))
  (for-each
   (lambda (file)
     (define f (hash-ref file "index"))
     (define all (vc-de-all-lines file))
     (define items (filter (lambda (item) (> (list-ref item 5) 0)) (hash-ref file "items")))
     (define use-items (and by-items (pair? items)))
     (define file-key (string-append "f" (number->string f)))
     (define open (not (vc-de-closed? view file-key)))
     (define language (hash-ref file "language"))
     (define detail
       (cond
         [(hash-ref file "whole") (hash-ref file "note")]
         [(equal? language "")
          (string-append "no grammar · " (vc-lines-word (length all)))]
         [use-items (string-append language " · " (if (= (length items) 1) "1 item" (string-append (number->string (length items)) " items")))]
         [else (string-append language " · " (vc-lines-word (length all)))]))
     (add! (string-append (if open "▾ " "▸ ") (vc-de-box view f all) " " (hash-ref file "path") "  " detail)
           (list "file" f)
           (vc-de-box-spec (vc-de-box view f all) 4))
     (when (and open (not (hash-ref file "whole")) (not (equal? (hash-ref file "note") "")))
       (add! (string-append "    " (hash-ref file "note")) (list "filenote" f)
             (vc-de-whole-spec (string-append "    " (hash-ref file "note")) "muted")))
     ;; The lines of the file, drawn together so that the grammar reads them as code.
     (define drawn
       (if (hash-ref file "whole")
           (list)
           (vc-hunk-draw (hash-ref file "path")
                         (map (lambda (line) (string-append (list-ref line 3) (list-ref line 4))) (hash-ref file "lines")))))
     (define (add-line! line indent)
       (define l (car line))
       (define on (hash-try-get (hash-ref view "chosen") (vc-de-key f l)))
       (define prefix (string-append indent (if on "[x] " "[ ] ")))
       (define box-spec (vc-de-box-spec (if on "[x]" "[ ]") (string-length indent)))
       (if (hash-ref file "whole")
           (add! (string-append prefix (list-ref line 3) " " (list-ref line 4)) (list "line" f l) box-spec)
           (add! (string-append prefix (list-ref drawn (* 2 l)))
                 (list "line" f l)
                 (string-append box-spec " " (vc-de-shift (list-ref drawn (+ 1 (* 2 l))) (string-length prefix))))))
     (when open
       (cond
         [use-items
          (for-each
           (lambda (item)
             (define id (car item))
             (define own (vc-de-item-lines file id))
             (define key (string-append "i" (number->string f) ":" (number->string id)))
             (define item-open (not (vc-de-closed? view key)))
             (define shown-above
               (length (filter (lambda (up)
                                 (and (not (= up id))
                                      (let ([found (filter (lambda (other) (= (car other) up)) items)])
                                        (pair? found))))
                               (vc-de-chain file id))))
             (define pad (vc-pad "" (+ 2 (* 2 shown-above))))
             (define n (vc-de-count view f own))
             (add! (string-append pad (if item-open "▾ " "▸ ") (vc-de-box view f own) " " (list-ref item 2) "  "
                                  (cond [(equal? (list-ref item 4) "new") "new · "] [(equal? (list-ref item 4) "gone") "deleted · "] [else ""])
                                  (if (> n 0)
                                      (string-append (number->string n) " of " (vc-lines-word (length own)))
                                      (vc-lines-word (length own))))
                   (list "item" f id)
                   (vc-de-box-spec (vc-de-box view f own) (+ (string-length pad) 4)))
             (when item-open
               (for-each (lambda (line) (add-line! line (string-append pad "    ")))
                         (filter (lambda (line) (= (cadr line) id)) (hash-ref file "lines")))))
           items)]
         [(or by-items (hash-ref file "whole") (null? (hash-ref file "hunks")))
          (for-each (lambda (line) (add-line! line "    ")) (hash-ref file "lines"))]
         [else
          (for-each
           (lambda (hunk)
             (define h (car hunk))
             (define own (vc-de-hunk-lines file h))
             (define key (string-append "h" (number->string f) ":" (number->string h)))
             (define hunk-open (not (vc-de-closed? view key)))
             (add! (string-append "  " (if hunk-open "▾ " "▸ ") (vc-de-box view f own) " " (cadr hunk)) (list "hunk" f h)
                   (vc-de-box-spec (vc-de-box view f own) 6))
             (when hunk-open
               (for-each (lambda (line) (add-line! line "      "))
                         (filter (lambda (line) (= (caddr line) h)) (hash-ref file "lines")))))
           (hash-ref file "hunks"))])))
   (hash-ref view "files"))
  (add! "" (list "blank"))
  (define tally (vc-de-tally view))
  (define left (- (hash-ref tally "total") (hash-ref tally "chosen")))
  (define id (hash-ref view "id"))
  (define short (if (equal? id "") "the change" (substring id 0 (min 2 (string-length id)))))
  (define squash (equal? verb "squash"))
  (add! (string-append (if squash "Moves into the parent  " "First change   ")
                       (vc-de-files-word (hash-ref tally "first-files")) " · " (vc-lines-word (hash-ref tally "chosen"))
                       (vc-de-names-text (hash-ref tally "names"))
                       (if (equal? verb "split") (string-append "   will need a description · keeps " short "'s id") ""))
        (list "summary"))
  (add! (string-append (if squash (string-append "Stays in " short "  ") "Second change  ")
                       (vc-de-files-word (hash-ref tally "second-files")) " · " (vc-lines-word left)
                       (vc-de-names-text (hash-ref tally "kept"))
                       (if (equal? verb "split") "   keeps the description" ""))
        (list "summary"))
  (define grammar-note "Grammar  Tree-sitter as in the buffer · no grammar: by lines · binary files, links, modes: whole.")
  (add! grammar-note (list "note") (vc-de-whole-spec grammar-note "muted"))
  (list (string-join (reverse lines) "\n") (reverse rows) (reverse specs)))

(define (vc-de-draw! cx name locator old-line)
  (define laid (vc-de-layout name))
  (vc-de-put! name "rows" (cadr laid))
  ;; The mode line is asked again when a task ends, so one that does nothing says the count changed.
  (start-task! cx "vc diff count" "vc-mg-counted" (lambda () "ok"))
  (define found (and locator (vc-index-of (cadr laid) locator)))
  (refresh-buffer-text-faced-at! cx name (car laid)
                                 (or found (min old-line (max 0 (- (length (cadr laid)) 1))))
                                 (caddr laid)))

(define (vc-de-row cx)
  (define view (vc-de-view (buffer-name cx)))
  (define rows (if view (hash-ref view "rows") (list)))
  (define line (vc-current-line cx))
  (and view (< line (length rows)) (list-ref rows line)))

;; The file number, and the line, item or hunk of a row that has one.
(define (vc-de-row-file row) (and row (member (car row) (list "file" "filenote" "item" "hunk" "line")) (cadr row)))

(define (vc-de-redraw! cx)
  (define name (buffer-name cx))
  (vc-de-draw! cx name (vc-de-row cx) (vc-current-line cx)))

;; The line numbers that a command at point acts on, by what it chooses: "line", "item",
;; "hunk" or "file". #f, after saying why, if there is none.
(define (vc-de-target cx what)
  (define name (buffer-name cx))
  (define view (vc-de-view name))
  (define row (vc-de-row cx))
  (define f (vc-de-row-file row))
  (define kind (and row (car row)))
  (define (fail text) (message! cx text) #f)
  (cond
    [(not (and view f)) (fail "Put the cursor on a file, item, hunk or line of the change")]
    [else
     (define file (vc-de-file view f))
     (cond
       [(equal? what "file") (list f (vc-de-all-lines file))]
       [(equal? what "line")
        (cond [(equal? kind "line") (list f (list (caddr row)))]
              [(equal? kind "item") (list f (vc-de-item-lines file (caddr row)))]
              [(equal? kind "hunk") (list f (vc-de-hunk-lines file (caddr row)))]
              [else (list f (vc-de-all-lines file))])]
       [(equal? what "item")
        (define item (cond [(equal? kind "item") (caddr row)]
                           [(equal? kind "line") (cadr (list-ref (hash-ref file "lines") (caddr row)))]
                           [else #f]))
        (if (and item (pair? (hash-ref file "items")))
            (list f (vc-de-item-lines file item) item)
            (fail "No syntax item here: a file with no grammar is chosen by line (SPC), hunk (h) or file (f)"))]
       [(equal? what "hunk")
        (cond [(equal? kind "hunk") (list f (vc-de-hunk-lines file (caddr row)))]
              [(equal? kind "line") (list f (vc-de-hunk-lines file (caddr (list-ref (hash-ref file "lines") (caddr row)))))]
              [else (fail "Put the cursor on a hunk or one of its lines")])]
       [else #f])]))

(define (vc-de-act! cx what)
  (define target (vc-de-target cx what))
  (when target
    (vc-de-toggle! (buffer-name cx) (car target) (cadr target))
    (vc-de-redraw! cx)))

(define-command "vc-de-choose-line" "vc"
  "Choose or unchoose the line at point; on an item, hunk or file it is all of its lines."
  "M-x v c - d e - c h o o s e - l i n e RET"
  (lambda (cx) (vc-de-act! cx "line")))
(define-command "vc-de-choose-item" "vc"
  "Choose or unchoose the lines of the syntax item at point (a function, a type, a section)."
  "M-x v c - d e - c h o o s e - i t e m RET"
  (lambda (cx) (vc-de-act! cx "item")))
(define-command "vc-de-choose-hunk" "vc"
  "Choose or unchoose the hunk at point."
  "M-x v c - d e - c h o o s e - h u n k RET"
  (lambda (cx) (vc-de-act! cx "hunk")))
(define-command "vc-de-choose-file" "vc"
  "Choose or unchoose the whole file at point."
  "M-x v c - d e - c h o o s e - f i l e RET"
  (lambda (cx) (vc-de-act! cx "file")))

(define-command "vc-de-widen" "vc"
  "Choose the item around the one at point (and the lines of everything inside it); again, the next one around, up to the whole file."
  "M-x v c - d e - w i d e n RET"
  (lambda (cx)
    (define target (vc-de-target cx "item"))
    (when target
      (define name (buffer-name cx))
      (define view (vc-de-view name))
      (define f (car target))
      (define file (vc-de-file view f))
      ;; The nearest item around, whose lines are not all chosen already; the file is the last.
      (define wider
        (let loop ([chain (vc-de-chain file (caddr target))])
          (cond
            [(null? chain) (vc-de-all-lines file)]
            [else
             (define lines (vc-de-subtree-lines file (car chain)))
             (if (< (vc-de-count view f lines) (length lines)) lines (loop (cdr chain)))])))
      (if (= (vc-de-count view f wider) (length wider))
          (message! cx "Everything in this file is chosen already")
          (begin (vc-de-set! name f wider #t)
                 (vc-de-redraw! cx))))))

(define-command "vc-de-all-or-none" "vc"
  "Choose every line of every file, or none if every line is chosen."
  "M-x v c - d e - a l l - o r - n o n e RET"
  (lambda (cx)
    (define name (buffer-name cx))
    (define view (vc-de-view name))
    (when view
      (define tally (vc-de-tally view))
      (define on (< (hash-ref tally "chosen") (hash-ref tally "total")))
      (for-each (lambda (file) (vc-de-set! name (hash-ref file "index") (vc-de-all-lines file) on)) (hash-ref view "files"))
      (vc-de-redraw! cx))))

(define-command "vc-de-switch" "vc"
  "Switch between choosing by lines (grouped by hunk) and by syntax items."
  "TAB"
  (lambda (cx)
    (define name (buffer-name cx))
    (define view (vc-de-view name))
    (when view
      (define row (vc-de-row cx))
      (vc-de-put! name "mode" (if (equal? (hash-ref view "mode") "items") "lines" "items"))
      (vc-de-draw! cx name (and row (member (car row) (list "file" "filenote")) row) (vc-current-line cx)))))

(define-command "vc-de-fold" "vc"
  "Fold or unfold the file, item or hunk at point; on a line, choose or unchoose it."
  "RET"
  (lambda (cx)
    (define name (buffer-name cx))
    (define view (vc-de-view name))
    (define row (vc-de-row cx))
    (define kind (and row (car row)))
    (define key
      (cond [(equal? kind "file") (string-append "f" (number->string (cadr row)))]
            [(equal? kind "item") (string-append "i" (number->string (cadr row)) ":" (number->string (caddr row)))]
            [(equal? kind "hunk") (string-append "h" (number->string (cadr row)) ":" (number->string (caddr row)))]
            [else #f]))
    (cond
      [(not view) #f]
      [key (vc-de-put! name "closed" (hash-insert (hash-ref view "closed") key (if (vc-de-closed? view key) "open" "closed")))
           (vc-de-redraw! cx)]
      [(equal? kind "line") (vc-de-act! cx "line")]
      [else (message! cx "Nothing to fold here")])))

(define (vc-de-move! cx step)
  (define view (vc-de-view (buffer-name cx)))
  (define rows (if view (hash-ref view "rows") (list)))
  (define wanted (if (and view (equal? (hash-ref view "mode") "items")) (list "item" "file") (list "hunk" "file")))
  (define found
    (let loop ([at (+ (vc-current-line cx) step)])
      (cond [(or (< at 0) (>= at (length rows))) #f]
            [(member (car (list-ref rows at)) wanted) at]
            [else (loop (+ at step))])))
  (if found
      (let ([at (line-start cx found)]) (select! cx (list (list at at)) 0))
      (message! cx "No more here")))
(define-command "vc-de-next" "vc" "Move to the next item (or hunk, when choosing by lines)."
  "M-x v c - d e - n e x t RET" (lambda (cx) (vc-de-move! cx 1)))
(define-command "vc-de-previous" "vc" "Move to the previous item (or hunk, when choosing by lines)."
  "M-x v c - d e - p r e v i o u s RET" (lambda (cx) (vc-de-move! cx -1)))

;; The numbers of the lines chosen, for Rust: a file's path, how many and the numbers.
(define (vc-de-chosen-flat view)
  (apply append
         (map (lambda (file)
                (define f (hash-ref file "index"))
                (define lines (filter (lambda (l) (hash-try-get (hash-ref view "chosen") (vc-de-key f l))) (vc-de-all-lines file)))
                (if (null? lines)
                    (list)
                    (append (list (hash-ref file "path") (number->string (length lines))) (map number->string lines))))
              (hash-ref view "files"))))

(define-command "vc-de-finish" "vc"
  "Write what is chosen into the change and let jj go on: the lines chosen are the first change of a split, or move into the parent of a squash."
  "C-c C-c"
  (lambda (cx)
    (define name (buffer-name cx))
    (define view (vc-de-view name))
    (cond
      [(not view) (message! cx "Not a diff editor: jj split -i or jj squash -i opens one")]
      [else
       (define tally (vc-de-tally view))
       (cond
         [(= (hash-ref tally "chosen") 0)
          (message! cx "Nothing is chosen: choose lines (SPC), items (o), hunks (h) or files (f), or cancel with C-c C-k")]
         [(and (equal? (hash-ref view "verb") "split") (= (hash-ref tally "chosen") (hash-ref tally "total")))
          (message! cx "Everything is chosen, so nothing would be left for the second change: unchoose something, or cancel with C-c C-k")]
         [else
          (define done (hash-ref view "done"))
          (define flat (vc-de-chosen-flat view))
          (message! cx "Writing the choice...")
          (start-task! cx "vc diffedit apply" "vc-de-applied"
                       (lambda ()
                         (with-handler
                          (lambda (failure) (list "failed" name (vc-g7-plain failure)))
                          (list "ok" name (vc-diffedit-apply done flat)))))])])))

(define-command "vc-de-applied" "vc"
  "Say that the choice is written, and close the diff editor; or why it could not be."
  "M-x v c - d e - a p p l i e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "failed") (message! cx (string-append (caddr data) ": the choice is kept, C-c C-c tries again"))]
      [else
       (vc-de-close! cx (cadr data))
       (message! cx (string-append (caddr data) ": jj goes on"))])))

(define (vc-de-close! cx name)
  (define id (buffer-id cx name))
  (set! vc-de-names (filter (lambda (each) (not (equal? each name))) vc-de-names))
  (set! vc-de-views (hash-insert vc-de-views name #f))
  (when id (discard-buffer! cx id (buffer-version cx id))))

;; Gives the choice up: jj's diff editor ends with 1 and jj stops, changing nothing.
(define (vc-de-cancel! cx name)
  (define view (vc-de-view name))
  (when view
    (define done (hash-ref view "done"))
    (vc-de-close! cx name)
    (start-task! cx "vc diffedit cancel" "vc-de-cancelled"
                 (lambda () (with-handler (lambda (failure) (list "failed" (vc-g7-plain failure))) (begin (vc-diffedit-cancel done) (list "ok")))))
    (message! cx "Cancelled: jj stops and nothing is changed")))

(define-command "vc-de-cancelled" "vc"
  "Say why jj could not be told that the choice was given up."
  "M-x v c - d e - c a n c e l l e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (equal? (car data) "failed")) (message! cx (cadr data)))))

(define-command "vc-de-cancel" "vc"
  "Give the choice up, after asking if something is chosen: jj stops and changes nothing."
  "C-c C-k"
  (lambda (cx)
    (define name (buffer-name cx))
    (define view (vc-de-view name))
    (cond
      [(not view) (message! cx "Not a diff editor")]
      [(> (hash-ref (vc-de-tally view) "chosen") 0)
       (vc-jj-ask! cx "Give up the choice? jj stops and nothing is changed. " (list "diffedit-cancel" name) (list))]
      [else (vc-de-cancel! cx name)])))

;; `vyne diffedit` asked, through the server, for the diff editor on two trees. Rust checks
;; them and reads them on a task; the buffer is shown where the key bar's tick lets it take
;; the keyboard.
(define (vc-de-start! cx ticket)
  (define left (car ticket))
  (define right (cadr ticket))
  (define done (caddr ticket))
  (define context (cdddr ticket))
  (unless (ui-state vc-keys-name)
    (ui-open! cx "vc-keys" vc-keys-name)
    (ui-every! cx vc-keys-name 1 "tick"))
  (message! cx "Reading the change for the diff editor...")
  (start-task! cx "vc diffedit open" "vc-de-opened"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "failed" done (vc-g7-plain failure)))
                  (let* ([rows (vc-diffedit-open left right done)]
                         [known (and (>= (length context) 3) (not (equal? (car context) "")))]
                         [info (if known
                                   (with-handler (lambda (failure) (list)) (vc-jj-change-line (car context) (caddr context)))
                                   (list))])
                    (append (list "ok" done (if known (car context) "") (if known (cadr context) "") (number->string (length info)))
                            info
                            (vc-jj-flat rows)))))))

(define-command "vc-diffedit-start" "vc"
  "Open the diff editor on the trees that `vyne diffedit` asked for."
  "M-x v c - d i f f e d i t - s t a r t RET"
  (lambda (cx) (for-each (lambda (ticket) (vc-de-start! cx ticket)) (vc-diffedit-asked))))

(define-command "vc-de-opened" "vc"
  "Make the diff editor's buffer once a task has read the two trees, or say why it could not."
  "M-x v c - d e - o p e n e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (pair? data)) #f]
      [(equal? (car data) "failed") (message! cx (string-append "Diff editor: " (caddr data)))]
      [else
       (define done (cadr data))
       (define root (caddr data))
       (define verb (cadddr data))
       (define known (string->number (list-ref data 4)))
       (define info (take (drop data 5) known))
       (define rows (vc-jj-unflat (drop data (+ 5 known))))
       (define id (if (pair? info) (car info) ""))
       (define unique (if (pair? info) (string->number (cadr info)) 2))
       (define name (if (equal? id "")
                        "*jj diff editor*"
                        (string-append "*jj " verb ": " (substring id 0 (min unique (string-length id))) "*")))
       (define old (buffer-id cx name))
       (when old (discard-buffer! cx old (buffer-version cx old)))
       (set! vc-de-names (cons name (filter (lambda (each) (not (equal? each name))) vc-de-names)))
       (set! vc-de-views
             (hash-insert vc-de-views name
                          (hash "done" done "root" root "verb" verb "id" id "unique" unique
                                "description" (if (pair? info) (caddr info) "")
                                "files" (vc-de-model rows) "chosen" (hash) "mode" "items" "closed" (hash) "rows" (list))))
       (%declare-mode-files! name "vc-split-mode")
       (refresh-buffer-text-at! cx name "" 0)
       (vc-de-draw! cx name #f 0)
       (set! vc-de-show (cons name vc-de-show))
       (message! cx "Choose what goes into the first change: SPC a line, o an item, h a hunk, f a file; C-c C-c does it")])))

;; Shows what was opened, and gives up for a buffer that was killed: jj would wait for ever.
(define (vc-de-ready! cx)
  (when (pair? vc-de-show)
    (let ([shown vc-de-show])
      (set! vc-de-show (list))
      (for-each (lambda (name) (when (and (vc-de-view name) (buffer-id cx name)) (display-buffer cx name)))
                (reverse shown))))
  (for-each
   (lambda (name)
     (when (and (vc-de-view name) (not (member name vc-de-show)) (not (buffer-id cx name)))
       (vc-de-cancel! cx name)))
   vc-de-names))

(for-each
 (lambda (binding) (bind-key-in "vc-split-mode" (car binding) (cadr binding)))
 (list (list "SPC" "vc-de-choose-line") (list "o" "vc-de-choose-item") (list "O" "vc-de-widen")
       (list "h" "vc-de-choose-hunk") (list "f" "vc-de-choose-file") (list "a" "vc-de-all-or-none")
       (list "TAB" "vc-de-switch") (list "RET" "vc-de-fold") (list "n" "vc-de-next") (list "p" "vc-de-previous")
       (list "C-c C-c" "vc-de-finish") (list "C-c C-k" "vc-de-cancel") (list "?" "describe-mode")))
(set-setting-for! (list 'mode 'vc-split-mode) 'line-numbers 'off)

(define-status-segment! "vc-diffedit" 'right 3
  (lambda (cx)
    (define view (vc-de-view (buffer-name cx)))
    (and view
         (let ([tally (vc-de-tally view)])
           (string-join (list (string-append (number->string (hash-ref tally "items")) (if (= (hash-ref tally "items") 1) " item" " items")
                                             " · " (vc-lines-word (hash-ref tally "chosen")))
                              "JJ diff editor")
                        "  ")))))

(define-command "vc-jj-split-interactive" "vc"
  "Split the change at point, or the working copy, in Vyne's diff editor: choose lines, hunks, whole syntax items or files for the first change (jj split -i)."
  "i"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (define at (vc-jj-at cx))
      (vc-jj-run! cx root "split-edit" (list (car at)) ""))))

(define-command "vc-jj-squash-interactive" "vc"
  "Squash part of the change at point, or the working copy, into its parent, choosing lines, hunks, syntax items or files in Vyne's diff editor (jj squash -i)."
  "M-x v c - j j - s q u a s h - i n t e r a c t i v e RET"
  (lambda (cx)
    (define root (vc-jj-root cx))
    (when root
      (define at (vc-jj-at cx))
      (vc-jj-run! cx root "squash-edit" (list (car at)) ""))))

;;; The ? menu

(define-menu 'vc-jj-menu "Jujutsu" "Everything that can be done to a Jujutsu repository from its status buffer."
  (list
   (list "Change"
         (menu-action "d" "describe the change at point..." (lambda (cx arguments) (run-command! cx "vc-jj-describe")))
         (menu-action "n" "new change on it" (lambda (cx arguments) (run-command! cx "vc-jj-new")))
         (menu-action "s" "squash it into its parent" (lambda (cx arguments) (run-command! cx "vc-jj-squash")))
         (menu-action "t" "squash it into a chosen change..." (lambda (cx arguments) (run-command! cx "vc-jj-squash-into")))
         (menu-action "S" "split the marked files off the working copy..." (lambda (cx arguments) (run-command! cx "vc-jj-split")))
         (menu-action "i" "split by lines, hunks, syntax items or files (jj split -i)" (lambda (cx arguments) (run-command! cx "vc-jj-split-interactive")))
         (menu-action "I" "squash by lines, hunks, syntax items or files (jj squash -i)" (lambda (cx arguments) (run-command! cx "vc-jj-squash-interactive")))
         (menu-action "e" "edit the change" (lambda (cx arguments) (run-command! cx "vc-jj-edit")))
         (menu-action "r" "rebase it: onto, after or before a chosen change..." (lambda (cx arguments) (run-command! cx "vc-jj-rebase-menu")))
         (menu-destructive (menu-action "a" "abandon it..." (lambda (cx arguments) (run-command! cx "vc-jj-abandon")))))
   (list "Bookmarks and remotes"
         (menu-action "b" "bookmarks: create, move, delete, follow..." (lambda (cx arguments) (run-command! cx "vc-jj-bookmark-menu")))
         (menu-action "f" "git fetch" (lambda (cx arguments) (run-command! cx "vc-jj-fetch")))
         (menu-action "P" "git push, after showing what moves..." (lambda (cx arguments) (run-command! cx "vc-jj-push"))))
   (list "Operations and workspaces"
         (menu-action "u" "undo the last operation..." (lambda (cx arguments) (run-command! cx "vc-jj-undo")))
         (menu-action "o" "the operation log: undo or restore" (lambda (cx arguments) (run-command! cx "vc-jj-operations-open")))
         (menu-action "w" "workspaces: list, add, forget" (lambda (cx arguments) (run-command! cx "vc-jj-workspaces-open"))))
   (list "Read"
         (menu-action "g" "take a snapshot, then read" (lambda (cx arguments) (run-command! cx "vc-jj-snapshot")))
         (menu-action "G" "read again, without a snapshot" (lambda (cx arguments) (run-command! cx "vc-jj-reread")))
         (menu-action "m" "mark the file at point for a split" (lambda (cx arguments) (run-command! cx "vc-jj-mark")))
         (menu-action "$" "the runs of Jujutsu" (lambda (cx arguments) (run-command! cx "vc-process"))))))

;;; Keys, colours and the look

(define-command "vc-jj-not-here" "vc"
  "Say that a Git action does not apply in a Jujutsu repository."
  "M-x v c - j j - n o t - h e r e RET"
  (lambda (cx) (message! cx vc-jj-not-here-text)))

(for-each
 (lambda (binding) (bind-key-in "vc-jj-mode" (car binding) (cadr binding)))
 (list (list "TAB" "vc-jj-toggle-fold") (list "RET" "vc-jj-visit") (list "M-n" "vc-jj-next") (list "M-p" "vc-jj-previous")
       (list "C-n" "vc-jj-down") (list "<down>" "vc-jj-down")
       (list "g" "vc-jj-snapshot") (list "G" "vc-jj-reread")
       (list "d" "vc-jj-describe") (list "n" "vc-jj-new") (list "s" "vc-jj-squash") (list "S" "vc-jj-split") (list "i" "vc-jj-split-interactive")
       (list "t" "vc-jj-squash-into") (list "m" "vc-jj-mark") (list "e" "vc-jj-edit") (list "a" "vc-jj-abandon")
       (list "b" "vc-jj-bookmark-menu") (list "f" "vc-jj-fetch") (list "P" "vc-jj-push")
       (list "u" "vc-jj-undo") (list "o" "vc-jj-operations-open") (list "w" "vc-jj-workspaces-open")
       (list "?" "vc-jj-menu") (list "$" "vc-process") (list "q" "quit-window") (list "." "vc-keys-refresh")
       ;; What is Git's: stage, discard, commit, branches, stash, worktrees, merge, rebase, pull.
       (list "c" "vc-jj-not-here") (list "k" "vc-jj-not-here") (list "U" "vc-jj-not-here") (list "z" "vc-jj-not-here")
       (list "Z" "vc-jj-not-here") (list "F" "vc-jj-not-here") (list "r" "vc-jj-rebase-menu") (list "B" "vc-jj-not-here")
       (list "C" "vc-jj-not-here") (list "R" "vc-jj-not-here") (list "l" "vc-jj-not-here")))

(for-each
 (lambda (mode)
   (bind-key-in mode "q" "quit-window")
   (bind-key-in mode "?" "describe-mode"))
 (list "vc-jj-show-mode" "vc-jj-ops-mode" "vc-jj-workspaces-mode"))
(for-each
 (lambda (mode)
   (bind-key-in mode "n" "vc-jj-list-next") (bind-key-in mode "p" "vc-jj-list-previous")
   (bind-key-in mode "g" "vc-jj-list-refresh") (bind-key-in mode "s" "vc-jj-status-open"))
 (list "vc-jj-ops-mode" "vc-jj-workspaces-mode"))
(bind-key-in "vc-jj-ops-mode" "u" "vc-jj-undo")
(bind-key-in "vc-jj-ops-mode" "r" "vc-jj-op-restore")
(bind-key-in "vc-jj-workspaces-mode" "a" "vc-jj-workspace-add")
(bind-key-in "vc-jj-workspaces-mode" "k" "vc-jj-workspace-forget")

(vc-colour "vc-jj-note" "^(Colocated with Git|Read without snapshotting|~  \\(older changes).*$|  RET (resolves it in the merge editor|says how: only 2-sided conflicts open in the merge editor)$|^    \\(no text changes\\)$" 'muted)
(vc-colour "vc-jj-conflict" "^  ([0-9]+-sided) " 'error 1)
(font-lock! "vc-jj-title" (list "pattern" "^\\*vc-jj-") "^(Operations|Workspaces) of .*$" 'muted)
(font-lock! "vc-jj-ops-current" (list "mode" "vc-jj-ops-mode") "^@  .*$" 'success)

(for-each
 (lambda (mode) (set-setting-for! (list 'mode mode) 'line-numbers 'off))
 (list 'vc-jj-mode 'vc-jj-show-mode 'vc-jj-ops-mode 'vc-jj-workspaces-mode))

;; The status line's item for a Jujutsu repository: the working change's shortest id, the
;; bookmark it is on (or its parent's) and how many files are in conflict, or #f.
(define (vc-jj-segment root)
  (define view (vc-jj-view (vc-jj-name root)))
  (define heads (if view (hash-ref view "head") (list)))
  (and (pair? heads)
       (let* ([working (car heads)]
              [id (list-ref working 3)]
              [prefix (substring id 0 (min (string-length id) 8))]
              [named (filter (lambda (head) (not (equal? (list-ref head 6) ""))) heads)]
              [bookmark (and (pair? named) (car (split-many (list-ref (car named) 6) " ")))]
              [count (length (hash-ref view "conflicts"))])
         (list (string-append prefix " @" (if bookmark (string-append " on " bookmark) ""))
               (and (> count 0) (string-append (number->string count) (if (= count 1) " conflict" " conflicts")))))))

(define-reload! "vc-jj-mode" "vc-jj-reread")


;;; Issues, pull requests and notifications (M26)

;; Rust reads the forge into a store in the git directory (topics.rs) and does the writes;
;; this draws the store, so the screens open with no network. Nothing is sent but by a key
;; the user pressed and, for what others see at once (open, merge, close), a yes.

(define-major-mode "vc-forge-mode" "Forge" "The pull requests and issues of the repository's forge."
  (list))
(define-major-mode "vc-forge-topic-mode" "Forge topic" "One issue or pull request and its comments."
  (list))
(define-major-mode "vc-forge-notifications-mode" "Forge notifications" "What your forge tells you of."
  (list))
(define-major-mode "vc-forge-compose-mode" "Forge message"
  "Write for the forge. C-c C-c sends it, C-c C-k keeps it as a draft."
  (list "FORGE_EDITMSG"))

;; By buffer name: root, tab ("pulls" or "issues"), which states are shown, only mine,
;; and the records read.
(define vc-forges (hash))
;; By buffer name: root, number and the records.
(define vc-topics (hash))
(define (vc-forge-put! table name key value)
  (hash-insert table name (hash-insert (hash-ref table name) key value)))

(define (vc-forge-hosts) (setting 'forge-hosts))
(define (vc-forge-fields records kind)
  (map cdr (filter (lambda (record) (equal? (car record) kind)) records)))
(define (vc-forge-repo records) (car (vc-forge-fields records "repo")))
(define (vc-forge-repo-name records)
  (define repo (vc-forge-repo records))
  (string-append (list-ref repo 2) "/" (list-ref repo 3)))
(define (vc-forge-forge-name records) (if (equal? (car (vc-forge-repo records)) "github") "GitHub" (car (vc-forge-repo records))))

;; Runs a Rust function that waits for the network; the command named gets the tag, then
;; "ok" and what it returned, or "failed" and why.
(define (vc-forge-task! cx what done tag thunk)
  (start-task! cx what done
               (lambda ()
                 ;; A task can carry only a flat list of strings.
                 (with-handler (lambda (failure) (list tag "failed" (vc-g7-plain failure)))
                               (let ([got (thunk)])
                                 (cons tag (cons "ok" (if (list? got) got (list got)))))))))

;; The repository the cursor is in: of a forge buffer, else as the status has it.
(define (vc-forge-root cx)
  (define name (buffer-name cx))
  (cond
    [(hash-try-get vc-forges name) (hash-ref (hash-ref vc-forges name) "root")]
    [(hash-try-get vc-topics name) (hash-ref (hash-ref vc-topics name) "root")]
    [(hash-try-get vc-reviews name) (hash-ref (hash-ref vc-reviews name) "root")]
    [else (let ([found (vc-review-forge cx)]) (and found (car found)))]))

;; --- the list

(define (vc-forge-check-cell checks)
  (cond [(equal? checks "success") (list "✓" "success")]
        [(equal? checks "failure") (list "✗" "error")]
        [(equal? checks "pending") (list "…" "warning")]
        [else (list "" "text")]))

(define (vc-forge-review-cell topic)
  (define review (list-ref topic 7))
  (cond [(equal? (list-ref topic 4) "merged") (list "merged" "muted")]
        [(equal? (list-ref topic 4) "closed") (list "closed" "muted")]
        [(equal? (list-ref topic 5) "true") (list "draft" "muted")]
        [(equal? review "requested") (list "● you: requested" "warning")]
        [(equal? review "approved") (list "● approved" "success")]
        [(equal? review "changes") (list "changes requested" "error")]
        [(equal? review "required") (list "needs review" "muted")]
        [else (list "" "text")]))

(define (vc-forge-mine? topic login)
  (or (equal? (list-ref topic 2) "")
      (equal? (list-ref topic 3) login)
      (equal? (list-ref topic 7) "requested")
      (member login (split-many (list-ref topic 9) ", "))))

(define (vc-forge-row topic)
  (define pull? (equal? (list-ref topic 1) "true"))
  (append
   (list (list-ref topic 0) "" (string-append "#" (list-ref topic 0)) "" #f "info"
         (list (list-ref topic 2) "text")
         (list (list-ref topic 3) "muted"))
   (if pull?
       (list (vc-forge-check-cell (list-ref topic 6)) (vc-forge-review-cell topic))
       (list (list (list-ref topic 8) "info") (list (list-ref topic 4) "muted")))
   (list (list (list-ref topic 14) "muted"))))

(define (vc-forge-draw-list! cx name)
  (define view (hash-ref vc-forges name))
  (define records (hash-ref view "records"))
  (define repo (vc-forge-repo records))
  (define pulls? (equal? (hash-ref view "tab") "pulls"))
  (define state (hash-ref view "state"))
  (define all (vc-forge-fields records "topic"))
  (define open (filter (lambda (t) (equal? (list-ref t 4) "open")) all))
  (define shown
    (filter (lambda (t)
              (and (equal? (equal? (list-ref t 1) "true") pulls?)
                   (or (equal? state "all") (equal? (equal? (list-ref t 4) "open") (equal? state "open")))
                   (or (not (hash-ref view "mine")) (vc-forge-mine? t (list-ref repo 5)))))
            all))
  (define (count pull?) (length (filter (lambda (t) (equal? (equal? (list-ref t 1) "true") pull?)) open)))
  (define unread (filter (lambda (n) (equal? (list-ref n 2) "true")) (vc-forge-fields records "note")))
  (define since (list-ref repo 4))
  (ui-model-set! cx name "topics" (map vc-forge-row shown))
  ;; The cursor stays on its row, else goes to the first, so that RET opens something.
  (let ([kept (with-handler (lambda (failure) "") (ui-model-cursor cx name "topics"))])
    (when (and (pair? shown) (not (member kept (map car shown))))
      (ui-model-view! cx name "topics" (car (car shown)) (list))))
  (ui-set-state!
   cx name
   (hash 'what "forge" 'root (hash-ref view "root")
         'columns (if pulls? (list "#" "Title" "Author" "Checks" "Review" "Updated")
                      (list "#" "Title" "Author" "Labels" "State" "Updated"))
         'title (string-append
                 (vc-forge-forge-name records) "  " (vc-forge-repo-name records)
                 "   " (if pulls? "[Pull requests " " Pull requests ") (number->string (count #t)) (if pulls? "]" " ")
                 "  " (if pulls? " Issues " "[Issues ") (number->string (count #f)) (if pulls? " " "]")
                 "   Notifications " (number->string (length unread))
                 "   " (number->string (length shown)) " shown: " state
                 (if (hash-ref view "mine") ", mine" ""))
         'note (string-append
                (hash-ref view "notice")
                (if (equal? since "") "Nothing is cached yet: g reads the forge."
                    (string-append "Cached " since " in .git/vyne/forge · works offline · g refreshes"))))))

(define-component "vc-forge"
  (lambda (state)
    (column
     (list 'gap 1 'inset 2)
     (text (hash-ref state 'title) 'face 'ui-muted 'wrap #t)
     (ui-table "topics" (hash-ref state 'columns) 'label "Pull requests and issues" 'rows 20
               'on-activate "vc-forge-activate")
     (text (hash-ref state 'note) 'face 'ui-muted 'wrap #t)))
  #f
  (hash 'what "forge" 'root "" 'title "" 'note "" 'columns (list "#" "Title") 'rows (list)))

(define (vc-forge-notice! cx name text)
  (when (hash-try-get vc-forges name)
    (set! vc-forges (vc-forge-put! vc-forges name "notice" (if (equal? text "") "" (string-append text "\n"))))
    (vc-forge-draw-list! cx name)))

(define (vc-forge-refresh! cx name what)
  (define view (hash-ref vc-forges name))
  (define root (hash-ref view "root"))
  (define hosts (vc-forge-hosts))
  (define base vc-forge-base)
  (vc-forge-notice! cx name (string-append "Reading the " (if (equal? what "") "forge" what) "..."))
  (vc-forge-task! cx "vc forge refresh" "vc-forge-refreshed" name
                  (lambda () (forge-refresh root hosts base what))))

(define-command "vc-forge-refreshed" "vc" "Show what a task read from the forge."
  "M-x v c - f o r g e - r e f r e s h e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (cond
      [(not (hash-try-get vc-forges name)) #f]
      [(equal? (cadr data) "failed") (vc-forge-notice! cx name (caddr data))]
      [else
       (set! vc-forges (vc-forge-put! vc-forges name "records" (vc-review-records (cddr data))))
       (vc-forge-notice! cx name "")
       (vc-forge-draw-list! cx name)])))

;; Opens the list from the store, then reads the forge if it was never read.
(define (vc-forge-open! cx root)
  (define records (with-handler (lambda (failure) (message! cx (vc-g7-plain failure)) #f)
                                (vc-review-records (forge-cached root (vc-forge-hosts)))))
  (when records
    (define name (string-append "*forge: " (vc-forge-repo-name records) "*"))
    (define old (hash-try-get vc-forges name))
    (set! vc-forges
          (hash-insert vc-forges name
                       (hash "root" root "records" records "notice" ""
                             "tab" (if old (hash-ref old "tab") "pulls")
                             "state" (if old (hash-ref old "state") "open")
                             "mine" (if old (hash-ref old "mine") #f))))
    (%declare-mode-files! name "vc-forge-mode")
    (ui-open! cx "vc-forge" name)
    (vc-forge-draw-list! cx name)
    (when (equal? (list-ref (vc-forge-repo records) 4) "")
      (vc-forge-refresh! cx name ""))))

(define-command "vc-forge" "vc"
  "Show the repository's pull requests and issues from the local store, which opens with no network; g reads what changed from the forge."
  "N"
  (lambda (cx)
    (define root (vc-forge-root cx))
    (when root (vc-forge-open! cx root))))

(define (vc-forge-view cx)
  (or (hash-try-get vc-forges (buffer-name cx))
      (begin (message! cx "Not the forge's list") #f)))

(define-command "vc-forge-refresh" "vc" "Read what changed on the forge." "g"
  (lambda (cx) (when (vc-forge-view cx) (vc-forge-refresh! cx (buffer-name cx) ""))))

(define (vc-forge-set! cx key change)
  (define view (vc-forge-view cx))
  (when view
    (set! vc-forges (vc-forge-put! vc-forges (buffer-name cx) key (change (hash-ref view key))))
    (vc-forge-draw-list! cx (buffer-name cx))))

(define-command "vc-forge-tab" "vc" "Switch between the pull requests and the issues." "t"
  (lambda (cx) (vc-forge-set! cx "tab" (lambda (tab) (if (equal? tab "pulls") "issues" "pulls")))))
(define-command "vc-forge-state" "vc" "Show the open ones, the closed ones, or all." "f"
  (lambda (cx) (vc-forge-set! cx "state" (lambda (state) (cond [(equal? state "open") "closed"] [(equal? state "closed") "all"] [else "open"])))))
(define-command "vc-forge-mine" "vc" "Show only yours: written by you, assigned to you or waiting for your review." "m"
  (lambda (cx) (vc-forge-set! cx "mine" not)))

(define-command "vc-forge-filter" "vc" "Search the list: show only the rows with the text that is typed." "/"
  (lambda (cx) (prompt-text! cx "Search: " "vc-forge-filtered" "")))
(define-command "vc-forge-filtered" "vc" "Filter the forge's list by the text typed."
  "M-x v c - f o r g e - f i l t e r e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (when (and answer (vc-forge-view cx))
      (ui-model-filter! cx (buffer-name cx) "topics" answer))))

;; The number the cursor is on: a row of the list, or the topic shown.
(define (vc-forge-number cx)
  (define name (buffer-name cx))
  (define view (hash-try-get vc-topics name))
  (cond
    [view (hash-ref view "number")]
    [(hash-try-get vc-forges name)
     (let ([key (with-handler (lambda (failure) "") (ui-model-cursor cx name "topics"))])
       (string->number key))]
    [(hash-try-get vc-reviews name) (hash-ref (hash-ref vc-reviews name) "number")]
    [else #f]))

(define-command "vc-forge-activate" "vc" "Open the issue or pull request of the row."
  "M-x v c - f o r g e - a c t i v a t e RET"
  (lambda (cx)
    (define view (hash-try-get vc-forges (buffer-name cx)))
    (define number (and view (string->number (to-string (cadr (command-data cx))))))
    (when number (vc-topic-open! cx (hash-ref view "root") number))))

;; --- one topic

(define (vc-topic-lines records)
  (define topic (car (vc-forge-fields records "topic")))
  (define pull? (equal? (list-ref topic 1) "true"))
  (define (indent text) (map (lambda (line) (string-append "  " line)) (split-many text "\n")))
  (append
   (list (string-append "#" (list-ref topic 0) "  " (list-ref topic 2) "  " (list-ref topic 4)
                        (if (equal? (list-ref topic 5) "true") " (draft)" ""))
         (string-append "opened by " (list-ref topic 3) " · " (list-ref topic 15)
                        (if (equal? (list-ref topic 8) "") "" (string-append "   Labels " (list-ref topic 8)))
                        (if (equal? (list-ref topic 9) "") "" (string-append "   Assignee " (list-ref topic 9))))
         "")
   (if pull? (list (string-append (list-ref topic 11) " → " (list-ref topic 10)) "") (list))
   (list (string-append (list-ref topic 3) " · " (list-ref topic 15)))
   (indent (if (equal? (list-ref topic 13) "") "(no description)" (list-ref topic 13)))
   (apply append
          (map (lambda (comment)
                 (cons "" (cons (string-append (car comment) " · " (cadr comment)) (indent (caddr comment)))))
               (vc-forge-fields records "comment")))
   (list "")))

(define (vc-topic-draw! cx name records)
  (set! vc-topics (vc-forge-put! vc-topics name "records" records))
  (undecorate! cx name)
  (set-buffer-text! cx name (string-append (string-join (vc-topic-lines records) "\n") "\n")))

(define (vc-topic-read! cx name)
  (define view (hash-ref vc-topics name))
  (define root (hash-ref view "root"))
  (define number (hash-ref view "number"))
  (define hosts (vc-forge-hosts))
  (define base vc-forge-base)
  (vc-forge-task! cx "vc forge topic" "vc-topic-done" name
                  (lambda () (forge-topic root hosts base number))))

(define (vc-topic-open! cx root number)
  (define name (string-append "*forge: #" (number->string number) "*"))
  (define cached (with-handler (lambda (failure) #f)
                               (vc-review-records (forge-topic-cached root (vc-forge-hosts) number))))
  (set! vc-topics (hash-insert vc-topics name (hash "root" root "number" number "records" (list))))
  (%declare-mode-files! name "vc-forge-topic-mode")
  (if cached
      (vc-topic-draw! cx name cached)
      (set-buffer-text! cx name (string-append "Reading #" (number->string number) "...\n")))
  (display-buffer cx name)
  (vc-topic-read! cx name))

(define-command "vc-topic-done" "vc" "Show the topic a task read." "M-x v c - t o p i c - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (if (pair? data) (car data) ""))
    (cond
      [(not (hash-try-get vc-topics name)) #f]
      ;; What the store had stays on the screen: it is still true as of when it was read.
      [(equal? (cadr data) "failed") (message! cx (caddr data))]
      [else (vc-topic-draw! cx name (vc-review-records (cddr data)))])))

(define-command "vc-topic-refresh" "vc" "Read the issue or pull request again." "g"
  (lambda (cx) (when (hash-try-get vc-topics (buffer-name cx)) (vc-topic-read! cx (buffer-name cx)))))

;; The fields of the topic the cursor is on, from the store, or #f.
(define (vc-forge-topic cx)
  (define root (vc-forge-root cx))
  (define number (and root (vc-forge-number cx)))
  (define records (and number (with-handler (lambda (failure) #f)
                                            (vc-review-records (forge-topic-cached root (vc-forge-hosts) number)))))
  (if records
      (cons root (car (vc-forge-fields records "topic")))
      (begin (message! cx "No issue or pull request here") #f)))

(define-command "vc-topic-browse" "vc" "Open the issue or pull request on its forge's page." "o"
  (lambda (cx)
    (define found (vc-forge-topic cx))
    (when found
      (with-handler (lambda (failure) (message! cx "The forge gave no address to open"))
                    (open-link! cx (list-ref (cdr found) 12))))))

;; --- doing things

;; One write, in a task; the draft it came from (a key, or "") is forgotten only if it
;; succeeds.
;; What each write in flight was, by the number its task answers with.
(define vc-forge-sent (hash))

(define (vc-forge-act! cx root action number a b c draft)
  (define hosts (vc-forge-hosts))
  (define base vc-forge-base)
  (message! cx "Sending...")
  (define id (number->string (hash-length vc-forge-sent)))
  (set! vc-forge-sent (hash-insert vc-forge-sent id (list root number draft action c)))
  (vc-forge-task! cx "vc forge send" "vc-forge-acted" id
                  (lambda () (forge-act root hosts base action number a b c))))

;; Reads again every forge buffer of the repository, from the store.
(define (vc-forge-redraw! cx root)
  (for-each
   (lambda (name)
     (define view (hash-ref vc-forges name))
     (when (and (equal? (hash-ref view "root") root) (ui-state name))
       (set! vc-forges (vc-forge-put! vc-forges name "records" (vc-review-records (forge-cached root (vc-forge-hosts)))))
       (vc-forge-draw-list! cx name)))
   (hash-keys->list vc-forges))
  (for-each
   (lambda (name)
     (define view (hash-ref vc-topics name))
     (when (and (equal? (hash-ref view "root") root) (buffer-id cx name))
       (with-handler (lambda (failure) #f)
                     (vc-topic-draw! cx name (vc-review-records (forge-topic-cached root (vc-forge-hosts) (hash-ref view "number")))))))
   (hash-keys->list vc-topics))
  (vc-forge-notes-draw! cx))

(define-command "vc-forge-acted" "vc" "Say how a write to the forge went."
  "M-x v c - f o r g e - a c t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define tag (and (pair? data) (hash-try-get vc-forge-sent (car data))))
    (define root (and tag (car tag)))
    (define draft (and tag (list-ref tag 2)))
    (cond
      [(not tag) #f]
      [(equal? (cadr data) "failed")
       (message! cx (string-append (caddr data) (if (equal? draft "") "" " · your text is kept: write at the same place again")))]
      [else
       (unless (equal? draft "") (forge-draft! root draft ""))
       (define said (caddr data))
       (unless (equal? said "") (message! cx said))
       (define action (list-ref tag 3))
       (define made (string->number (cadddr data)))
       ;; What follows the first write: reviewers of a new pull request, the branch of a
       ;; merged one.
       (cond
         [(and (equal? action "pull") (not (equal? vc-forge-reviewers "")))
          (define who vc-forge-reviewers)
          (set! vc-forge-reviewers "")
          (vc-forge-act! cx root "reviewers" made who "" "" "")]
         [(and (equal? action "merge") (not (equal? vc-forge-delete "")))
          (define branch vc-forge-delete)
          (set! vc-forge-delete "")
          (vc-forge-act! cx root "delete-branch" 0 branch "" "" "")])
       (vc-forge-redraw! cx root)])))

(define vc-forge-reviewers "")
(define vc-forge-delete "")

;; --- composing

;; What is being written: root, kind, number, the draft's key, and the buffer it came from.
(define vc-forge-writing (hash))

(define (vc-forge-compose! cx root kind number heading initial)
  (define key (string-append kind " " (number->string number)))
  (define existing (buffer-id cx "FORGE_EDITMSG"))
  (when existing (discard-buffer! cx existing (buffer-version cx existing)))
  (define kept (with-handler (lambda (failure) (message! cx (vc-g7-plain failure)) "") (forge-draft root key)))
  (define text (if (equal? kept "") initial kept))
  (define path
    (vc-git-write-message
     root "FORGE_EDITMSG"
     (string-append heading "\n# These heading lines are left out. C-c C-c sends it, C-c C-k keeps it as a draft.\n\n"
                    text (if (or (equal? text "") (ends-with? text "\n")) "" "\n"))))
  (set! vc-forge-writing (hash "root" root "kind" kind "number" number "key" key "buffer" (buffer-name cx)))
  (open-file! cx path))

;; Only the heading's lines are left out: below it, "#" begins a Markdown heading.
(define (vc-forge-written cx)
  (define id (buffer-id cx "FORGE_EDITMSG"))
  (and id
       (trim (string-join
              (let loop ([lines (split-many (buffer-substring-of cx id 0 (buffer-size-of cx id)) "\n")])
                (if (and (pair? lines) (starts-with? (car lines) "#")) (loop (cdr lines)) lines))
              "\n"))))

(define (vc-forge-compose-close! cx)
  (define id (buffer-id cx "FORGE_EDITMSG"))
  (define back (hash-try-get vc-forge-writing "buffer"))
  (when id (discard-buffer! cx id (buffer-version cx id)))
  (set! vc-forge-writing (hash))
  (when (and back (buffer-id cx back)) (display-buffer cx back)))

;; The first line, and the rest.
(define (vc-forge-split text)
  (define lines (split-many text "\n"))
  (list (trim (car lines)) (trim (string-join (cdr lines) "\n"))))

(define-command "vc-forge-compose-cancel" "vc" "Close what is being written and keep it as a draft." "C-c C-k"
  (lambda (cx)
    (define text (vc-forge-written cx))
    (define root (hash-try-get vc-forge-writing "root"))
    (when (and text root)
      (forge-draft! root (hash-ref vc-forge-writing "key") text)
      (vc-forge-compose-close! cx)
      (message! cx (if (equal? text "") "Cancelled" "Kept as a draft: it comes back when you write here again")))))

;; The "Name: value" lines at the head of a new pull request's text, and what follows them.
(define (vc-forge-header text)
  (let loop ([lines (split-many text "\n")] [found (hash)])
    (cond
      [(null? lines) (list found "")]
      [(or (starts-with? (car lines) "Base:") (starts-with? (car lines) "Draft:") (starts-with? (car lines) "Reviewers:"))
       (define parts (split-many (car lines) ":"))
       (loop (cdr lines) (hash-insert found (car parts) (trim (string-join (cdr parts) ":"))))]
      [else (list found (trim (string-join lines "\n")))])))

(define-command "vc-forge-compose-finish" "vc"
  "Send what was written to the forge; opening and merging a pull request ask first. A failure keeps the text as a draft."
  "C-c C-c"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define text (vc-forge-written cx))
    (define root (hash-try-get vc-forge-writing "root"))
    (cond
      [(and answer (not (equal? answer "yes"))) (message! cx "Not sent: the text is still here")]
      [(not (and text root)) (message! cx "There is nothing being written")]
      [(equal? text "") (message! cx "There is no text to send")]
      [else
       (define kind (hash-ref vc-forge-writing "kind"))
       (define number (hash-ref vc-forge-writing "number"))
       (define key (hash-ref vc-forge-writing "key"))
       (define repo (with-handler (lambda (failure) "the forge") (list-ref (forge-of root (vc-forge-hosts)) 1)))
       ;; Kept before it is sent, so that no failure loses it.
       (forge-draft! root key text)
       (cond
         [(member kind (list "comment" "issue" "edit"))
          (vc-forge-compose-close! cx)
          (if (equal? kind "comment")
              (vc-forge-act! cx root "comment" number text "" "" key)
              (let ([parts (vc-forge-split text)])
                (vc-forge-act! cx root kind number (car parts) (cadr parts) "" key)))]
         [(equal? kind "pull")
          (define header (vc-forge-header text))
          (define fields (car header))
          (define parts (vc-forge-split (cadr header)))
          (define facts (forge-pull-draft root (vc-forge-hosts)))
          (define onto (or (hash-try-get fields "Base") (list-ref facts 1)))
          (define head (list-ref facts 0))
          (define draft (equal? (hash-try-get fields "Draft") "yes"))
          (cond
            [(equal? (list-ref facts 2) "")
             (message! cx (string-append (list-ref facts 6) " is not on " (list-ref facts 5)
                                         " as it is here: push it first (P in the status buffer), then C-c C-c"))]
            [(equal? (car parts) "") (message! cx "There is no title: the line after Reviewers")]
            [(not answer)
             (vc-review-ask! cx "vc-forge-compose-finish"
                             (string-append "Open " (if draft "a draft pull request " "the pull request ") head " → " onto " on " repo "?")
                             (list))]
            [else
             (set! vc-forge-reviewers (or (hash-try-get fields "Reviewers") ""))
             (vc-forge-compose-close! cx)
             (vc-forge-act! cx root "pull" 0 (car parts) (cadr parts)
                            (string-append head " " onto " " (if draft "draft" "ready")) key)])]
         [(and (equal? kind "merge") (not (hash-try-get vc-forge-writing "sha")))
          (message! cx "The pull request is still being read")]
         [(equal? kind "merge")
          (define method (hash-ref vc-forge-writing "method"))
          (define branch (hash-ref vc-forge-writing "head"))
          (define delete (hash-ref vc-forge-writing "delete"))
          (cond
            [(not answer)
             (vc-review-ask! cx "vc-forge-compose-finish"
                             (string-append (cond [(equal? method "squash") "Squash and merge #"] [(equal? method "rebase") "Rebase and merge #"] [else "Merge #"])
                                            (number->string number) " into " (hash-ref vc-forge-writing "base") " on " repo
                                            (if delete (string-append ", then delete " branch) "") "? Vyne can't undo a merge.")
                             (list))]
            [else
             (define sha (hash-ref vc-forge-writing "sha"))
             (set! vc-forge-delete (if delete branch ""))
             (vc-forge-compose-close! cx)
             (vc-forge-act! cx root "merge" number method sha (if (equal? method "rebase") "" text) key)])])])))

(define-command "vc-topic-comment" "vc" "Write a comment on the issue or pull request." "c"
  (lambda (cx)
    (define found (vc-forge-topic cx))
    (when found
      (define number (string->number (cadr found)))
      (vc-forge-compose! cx (car found) "comment" number
                         (string-append "# Your comment on #" (number->string number) " · Markdown") ""))))

(define-command "vc-topic-edit" "vc" "Edit the title and text of the issue or pull request." "e"
  (lambda (cx)
    (define found (vc-forge-topic cx))
    (when found
      (define topic (cdr found))
      (vc-forge-compose! cx (car found) "edit" (string->number (car topic))
                         (string-append "# #" (car topic) ": the first line is the title")
                         (string-append (list-ref topic 2) "\n\n" (list-ref topic 13))))))

(define-command "vc-forge-new-issue" "vc" "Write a new issue." "i"
  (lambda (cx)
    (define root (vc-forge-root cx))
    (when root
      (vc-forge-compose! cx root "issue" 0 "# New issue: the first line is the title" ""))))

(define-command "vc-forge-new-pull" "vc"
  "Write a pull request from the current branch, begun from its commits and the repository's template. C-c C-c asks, then opens it."
  "c"
  (lambda (cx)
    (define root (vc-forge-root cx))
    (when root
      (define facts (with-handler (lambda (failure) (message! cx (vc-g7-plain failure)) #f)
                                  (forge-pull-draft root (vc-forge-hosts))))
      (when facts
        (vc-forge-compose!
         cx root "pull" 0
         (string-append "# New pull request from " (list-ref facts 6)
                        (if (equal? (list-ref facts 2) "") " (not pushed as it is: push first)" "")
                        "\n# Keep the three lines below; the line after them is the title, the rest the body.")
         (string-append "Base: " (list-ref facts 1) "\nDraft: no\nReviewers: \n\n"
                        (list-ref facts 3) "\n\n" (list-ref facts 4)))))))

;; Labels, assignees and reviewers are typed as words.
(define vc-forge-asking (hash))
(define (vc-forge-words! cx action label initial)
  (define found (vc-forge-topic cx))
  (when found
    (define number (string->number (cadr found)))
    (set! vc-forge-asking (hash "root" (car found) "number" number "action" action))
    (prompt-text! cx (string-append label " of #" (number->string number) ": ") "vc-forge-words-given"
                  (if initial (list-ref (cdr found) initial) ""))))

(define-command "vc-forge-words-given" "vc" "Set what was typed on the issue or pull request."
  "M-x v c - f o r g e - w o r d s - g i v e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define root (hash-try-get vc-forge-asking "root"))
    (when (and answer root)
      (vc-forge-act! cx root (hash-ref vc-forge-asking "action") (hash-ref vc-forge-asking "number") answer "" "" ""))))

(define-command "vc-topic-labels" "vc" "Set the labels, separated by commas." "l"
  (lambda (cx) (vc-forge-words! cx "labels" "Labels" 8)))
(define-command "vc-topic-assign" "vc" "Set who it is assigned to." "a"
  (lambda (cx) (vc-forge-words! cx "assign" "Assignees" 9)))
(define-command "vc-topic-reviewers" "vc" "Ask people to review the pull request." "v"
  (lambda (cx) (vc-forge-words! cx "reviewers" "Reviewers" #f)))

(define-command "vc-topic-close" "vc" "Close the issue or pull request, or reopen it, after asking." "x"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not answer)
       (define found (vc-forge-topic cx))
       (when found
         (define topic (cdr found))
         (define open? (equal? (list-ref topic 4) "open"))
         (if (equal? (list-ref topic 4) "merged")
             (message! cx "A merged pull request stays merged")
             (vc-review-ask! cx "vc-topic-close"
                             (string-append (if open? "Close #" "Reopen #") (car topic) " on the forge?")
                             (list (car found) (car topic) (if open? "closed" "open")))))]
      [(equal? answer "yes")
       (vc-forge-act! cx (car data) "state" (string->number (cadr data)) (caddr data) "" "" "")]
      [else (message! cx "Left as it is")])))

(define-command "vc-topic-review" "vc" "Review the pull request in the diff view." "R"
  (lambda (cx)
    (define found (vc-forge-topic cx))
    (when found
      (cond
        [(not (equal? (list-ref (cdr found) 1) "true")) (message! cx "That is an issue")]
        [else
         (define root (car found))
         (define name (vc-review-begin! cx root (forge-of root (vc-forge-hosts)) (string->number (cadr found))
                                        "Reading the pull request...\n"))
         (vc-review-read! cx name)]))))

(define-command "vc-topic-checkout" "vc"
  "Fetch the pull request's head into the branch pr-N and switch to it. A branch of yours is never replaced."
  "b"
  (lambda (cx)
    (define found (vc-forge-topic cx))
    (when found
      (cond
        [(not (equal? (list-ref (cdr found) 1) "true")) (message! cx "That is an issue")]
        [else
         (define root (car found))
         (define number (string->number (cadr found)))
         (define hosts (vc-forge-hosts))
         (message! cx (string-append "Checking out #" (cadr found) "..."))
         (vc-forge-task! cx "vc forge checkout" "vc-topic-checked-out" root
                         (lambda () (forge-checkout root hosts number)))]))))

(define-command "vc-topic-checked-out" "vc" "Say how a check out went."
  "M-x v c - t o p i c - c h e c k e d - o u t RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (pair? (cdr data)) (pair? (cddr data)))
      (message! cx (caddr data)))))

;; Merging: the method, then the commit message to edit, then a question.
(define vc-forge-merging (hash))

(define (vc-forge-merge! cx method arguments)
  (define found (vc-forge-topic cx))
  (when found
    (cond
      [(not (equal? (list-ref (cdr found) 1) "true")) (message! cx "That is an issue")]
      [else
       (define root (car found))
       (define number (string->number (cadr found)))
       (define hosts (vc-forge-hosts))
       (define base vc-forge-base)
       (set! vc-forge-merging (hash "root" root "number" number "method" method
                                    "delete" (if (member "--delete-branch" arguments) #t #f)))
       ;; A task's command may not open a file, so the message is opened now and filled in
       ;; when the pull request has been read.
       (let ([existing (buffer-id cx "FORGE_EDITMSG")])
         (when existing (discard-buffer! cx existing (buffer-version cx existing))))
       (set! vc-forge-writing (hash "root" root "kind" "merge" "number" number
                                    "key" (string-append "merge " (number->string number)) "buffer" (buffer-name cx)))
       (set-buffer-text! cx "FORGE_EDITMSG" "# Reading the pull request...\n")
       (display-buffer cx "FORGE_EDITMSG")
       (vc-forge-task! cx "vc forge merge" "vc-forge-merge-read" root
                       (lambda () (forge-merge-facts root hosts base number)))])))

(define-command "vc-forge-merge-read" "vc" "Show the commit message of the merge to edit."
  "M-x v c - f o r g e - m e r g e - r e a d RET"
  (lambda (cx)
    (define data (command-data cx))
    (cond
      [(not (and (pair? data) (hash-try-get vc-forge-merging "number"))) #f]
      [(equal? (cadr data) "failed") (message! cx (caddr data))]
      [else
       (define facts (cddr data))
       (define root (car data))
       (define number (hash-ref vc-forge-merging "number"))
       (define method (hash-ref vc-forge-merging "method"))
       (define title (string-append (list-ref facts 1) " (#" (number->string number) ")"))
       (define key (string-append "merge " (number->string number)))
       (define kept (with-handler (lambda (failure) "") (forge-draft root key)))
       (define heading
         (string-append "# #" (number->string number) " " (list-ref facts 1)
                        "\n# " (list-ref facts 5) " · " (list-ref facts 4)
                        "\n# " (cond [(equal? method "squash") "Squash"] [(equal? method "rebase") "Rebase (no message is sent)"] [else "Merge commit"])
                        " into " (list-ref facts 2) ": the commit message"))
       (if (buffer-id cx "FORGE_EDITMSG")
           (set-buffer-text! cx "FORGE_EDITMSG"
                             (string-append heading "\n# These heading lines are left out. C-c C-c sends it, C-c C-k keeps it as a draft.\n\n"
                                            (if (equal? kept "") (string-append title "\n\n" (list-ref facts 6)) kept) "\n"))
           (message! cx "The merge message was closed before the pull request was read"))
       (for-each (lambda (pair) (set! vc-forge-writing (hash-insert vc-forge-writing (car pair) (cadr pair))))
                 (list (list "sha" (list-ref facts 0)) (list "base" (list-ref facts 2)) (list "head" (list-ref facts 3))
                       (list "method" method) (list "delete" (hash-ref vc-forge-merging "delete"))))])))

(define-menu 'vc-forge-merge-menu "Merge pull request" "Merge it on the forge; the message is shown to edit first."
  (list
   (list "Arguments" (menu-switch "- d" "delete the branch after" "--delete-branch"))
   (list "Method"
         (menu-action "m" "merge commit" (lambda (cx arguments) (vc-forge-merge! cx "merge" arguments)))
         (menu-action "s" "squash" (lambda (cx arguments) (vc-forge-merge! cx "squash" arguments)))
         (menu-action "r" "rebase" (lambda (cx arguments) (vc-forge-merge! cx "rebase" arguments))))))

;; --- notifications

(define vc-forge-notes-name "*forge: notifications*")
(define vc-forge-notes (hash "root" "" "unread" #f))

(define (vc-forge-reason reason)
  (cond [(equal? reason "review_requested") "review requested"]
        [(equal? reason "assign") "assigned"]
        [(equal? reason "mention") "mentioned"]
        [(equal? reason "team_mention") "team mentioned"]
        [(equal? reason "state_change") "closed or reopened"]
        [(equal? reason "ci_activity") "checks"]
        [(equal? reason "comment") "reply"]
        [(equal? reason "author") "on yours"]
        [else reason]))

(define (vc-forge-needs? note) (member (list-ref note 1) (list "review_requested" "assign")))

(define (vc-forge-note-row head note)
  (list (list-ref note 0) head (string-append (if (equal? (list-ref note 2) "true") "● " "  ") (vc-forge-reason (list-ref note 1))) "" #f
        (if (vc-forge-needs? note) "warning" "info")
        (list (list-ref note 3) "muted")
        (list (if (equal? (list-ref note 4) "0") "" (string-append "#" (list-ref note 4))) "info")
        (list (list-ref note 6) "text")
        (list (list-ref note 7) "muted")))

(define (vc-forge-note-group key label notes)
  (if (null? notes)
      (list)
      (cons (list key "" (string-append "▾ " label " (" (number->string (length notes)) ")") "" #t "vc-heading" "" "" "" "")
            (map (lambda (note) (vc-forge-note-row key note)) notes))))

(define (vc-forge-notes-draw! cx)
  (define root (hash-ref vc-forge-notes "root"))
  (when (and (not (equal? root "")) (ui-state vc-forge-notes-name))
    (define records (vc-review-records (forge-cached root (vc-forge-hosts))))
    (define notes (filter (lambda (n) (or (not (hash-ref vc-forge-notes "unread")) (equal? (list-ref n 2) "true")))
                          (vc-forge-fields records "note")))
    (ui-model-set! cx vc-forge-notes-name "notes"
                   (append (vc-forge-note-group "head:needs" "Needs you" (filter vc-forge-needs? notes))
                           (vc-forge-note-group "head:updates" "Updates" (filter (lambda (n) (not (vc-forge-needs? n))) notes))))
    (let ([kept (with-handler (lambda (failure) "") (ui-model-cursor cx vc-forge-notes-name "notes"))]
          [ordered (append (filter vc-forge-needs? notes) (filter (lambda (n) (not (vc-forge-needs? n))) notes))])
      (when (and (pair? ordered) (not (member kept (map car ordered))))
        (ui-model-view! cx vc-forge-notes-name "notes" (car (car ordered)) (list))))
    (ui-set-state! cx vc-forge-notes-name
                   (hash 'what "forge-notes" 'root root
                         'title (string-append "From " (vc-forge-forge-name records) " (" (list-ref (vc-forge-repo records) 1) ")"
                                               (if (hash-ref vc-forge-notes "unread") " · unread only" ""))
                         'note ""))))

(define-component "vc-forge-notes"
  (lambda (state)
    (column
     (list 'gap 1 'inset 2)
     (text (hash-ref state 'title) 'face 'ui-muted)
     (ui-table "notes" (list "Why" "Repository" "#" "Title" "When") 'label "Notifications" 'rows 20
               'on-activate "vc-forge-note-activate")
     (text (hash-ref state 'note) 'face 'ui-muted 'wrap #t)))
  #f
  (hash 'what "forge-notes" 'root "" 'title "" 'note "" 'rows (list)))

(define (vc-forge-notes-check! cx)
  (define root (hash-ref vc-forge-notes "root"))
  (define hosts (vc-forge-hosts))
  (define base vc-forge-base)
  (vc-forge-task! cx "vc forge notifications" "vc-forge-notes-done" root
                  (lambda () (forge-refresh root hosts base "notifications"))))

(define-command "vc-forge-notes-done" "vc" "Show the notifications a task read."
  "M-x v c - f o r g e - n o t e s - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (pair? (cdr data)))
      (if (equal? (cadr data) "failed")
          (message! cx (caddr data))
          (vc-forge-notes-draw! cx)))))

(define-command "vc-forge-notifications" "vc" "Show your notifications from the forge; they are read when you open this or press g."
  "N"
  (lambda (cx)
    (define root (vc-forge-root cx))
    (when root
      (set! vc-forge-notes (hash "root" root "unread" #f))
      (%declare-mode-files! vc-forge-notes-name "vc-forge-notifications-mode")
      (ui-open! cx "vc-forge-notes" vc-forge-notes-name)
      (vc-forge-notes-draw! cx)
      (vc-forge-notes-check! cx))))

(define-command "vc-forge-notes-refresh" "vc" "Check the notifications now." "g"
  (lambda (cx) (vc-forge-notes-check! cx)))

(define-command "vc-forge-notes-unread" "vc" "Show only the unread notifications, or all." "u"
  (lambda (cx)
    (set! vc-forge-notes (hash-insert vc-forge-notes "unread" (not (hash-ref vc-forge-notes "unread"))))
    (vc-forge-notes-draw! cx)))

;; The record of the notification the cursor is on, or #f.
(define (vc-forge-note cx key)
  (define root (hash-ref vc-forge-notes "root"))
  (define found (filter (lambda (n) (equal? (car n) key))
                        (vc-forge-fields (vc-review-records (forge-cached root (vc-forge-hosts))) "note")))
  (and (pair? found) (car found)))

(define (vc-forge-note-here cx)
  (define key (with-handler (lambda (failure) "") (ui-model-cursor cx vc-forge-notes-name "notes")))
  (or (vc-forge-note cx key) (begin (message! cx "No notification here") #f)))

(define (vc-forge-note-act! cx action)
  (define note (vc-forge-note-here cx))
  (when note
    (vc-forge-act! cx (hash-ref vc-forge-notes "root") action 0 (car note) "" "" "")))

(define-command "vc-forge-note-done" "vc" "Take the notification off your list on the forge." "d"
  (lambda (cx) (vc-forge-note-act! cx "note-done")))
(define-command "vc-forge-note-read" "vc" "Mark the notification read." "r"
  (lambda (cx) (vc-forge-note-act! cx "note-read")))
(define-command "vc-forge-note-mute" "vc" "Hear no more of this thread." "m"
  (lambda (cx) (vc-forge-note-act! cx "note-mute")))

(define-command "vc-forge-note-activate" "vc" "Open what the notification is about."
  "M-x v c - f o r g e - n o t e - a c t i v a t e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define note (and (pair? data) (pair? (cdr data)) (hash-try-get vc-forge-notes "root")
                      (vc-forge-note cx (to-string (cadr data)))))
    (define root (hash-try-get vc-forge-notes "root"))
    (when note
      (define records (vc-review-records (forge-cached root (vc-forge-hosts))))
      (cond
        [(not (equal? (list-ref note 3) (vc-forge-repo-name records)))
         (message! cx (string-append "That is in " (list-ref note 3) ": open its repository to see it"))]
        [(equal? (list-ref note 4) "0") (message! cx "That is about no issue or pull request")]
        [else (vc-topic-open! cx root (string->number (list-ref note 4)))]))))

(bind-key-in "vc-status-mode" "N" "vc-forge")
(for-each
 (lambda (binding) (bind-key-in "vc-forge-mode" (car binding) (cadr binding)))
 (list (list "g" "vc-forge-refresh") (list "t" "vc-forge-tab") (list "TAB" "vc-forge-tab") (list "f" "vc-forge-state")
       (list "m" "vc-forge-mine") (list "/" "vc-forge-filter") (list "c" "vc-forge-new-pull")
       (list "i" "vc-forge-new-issue") (list "o" "vc-topic-checkout") (list "N" "vc-forge-notifications")
       (list "R" "vc-topic-review") (list "M" "vc-forge-merge-menu") (list "?" "describe-mode")
       (list "q" "quit-window")))
(for-each
 (lambda (binding) (bind-key-in "vc-forge-topic-mode" (car binding) (cadr binding)))
 (list (list "c" "vc-topic-comment") (list "l" "vc-topic-labels") (list "a" "vc-topic-assign")
       (list "x" "vc-topic-close") (list "e" "vc-topic-edit") (list "o" "vc-topic-browse")
       (list "g" "vc-topic-refresh") (list "R" "vc-topic-review") (list "b" "vc-topic-checkout")
       (list "M" "vc-forge-merge-menu") (list "v" "vc-topic-reviewers") (list "?" "describe-mode")
       (list "q" "quit-window")))
(for-each
 (lambda (binding) (bind-key-in "vc-forge-notifications-mode" (car binding) (cadr binding)))
 (list (list "g" "vc-forge-notes-refresh") (list "d" "vc-forge-note-done") (list "r" "vc-forge-note-read")
       (list "m" "vc-forge-note-mute") (list "u" "vc-forge-notes-unread") (list "?" "describe-mode")
       (list "q" "quit-window")))
(bind-key-in "vc-forge-compose-mode" "C-c C-c" "vc-forge-compose-finish")
(bind-key-in "vc-forge-compose-mode" "C-c C-k" "vc-forge-compose-cancel")
(set-setting-for! (list 'mode 'vc-forge-topic-mode) 'line-numbers 'off)
