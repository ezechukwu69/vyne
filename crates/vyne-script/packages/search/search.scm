;; Project search and replace (M17). `project-search` asks for a text and lists the
;; matches as you type; RET goes to one, C-o shows it beside the prompt, and C-c e makes
;; them a results buffer. That buffer is plain text: a header with each file's name over
;; stretches of its lines, each line led by its number, the lines that are only context
;; quieter. Edit mode (e) changes lines in place; C-c C-c shows what would change and
;; asks. Replacing across the results (r) and undoing are the same step as that.
;; Rust runs the search and makes the changes; this is what is shown and asked.

(define search-gap "       ⋯")

;; By buffer name: a hash of what the buffer shows (see search-view).
(define search-views (hash))
;; By search number: the name of the buffer it fills.
(define search-ids (hash))
(define search-next 100)
;; The root of the prompt that is open, for the commands that act in it.
(define search-prompt-root "")

(define (search-pad text width)
  (if (< (string-length text) width)
      (search-pad (string-append " " text) width)
      text))

(define (search-join root rel)
  (cond [(starts-with? rel "/") rel]
        [(ends-with? root "/") (string-append root rel)]
        [else (string-append root "/" rel)]))

;; A buffer of no file (*processes*, *debug*) is in "/", where the server has no
;; project: then the project a file was opened in last, or #f.
(define (search-root cx)
  (or (current-project cx)
      (and (not (equal? (default-directory cx) "/")) (default-directory cx))
      (let ([known (known-projects)]) (and (pair? known) (car known)))))

(define (search-get name key) (hash-try-get (hash-ref search-views name) key))
(define (search-put! name key value)
  (set! search-views (hash-insert search-views name (hash-insert (hash-ref search-views name) key value))))

(define (search-view-of cx) (hash-try-get search-views (buffer-name cx)))

;; What you typed: its text, with `re:` first for a regular expression, and after ` -- `
;; words that are files to search, or to leave out if they begin with !.
(define (search-parse input)
  (define parts (split-many input " -- "))
  (define head (car parts))
  (define regex (starts-with? head "re:"))
  (define text (if regex (substring head 3 (string-length head)) head))
  (define words
    (if (null? (cdr parts))
        (list)
        (filter (lambda (word) (not (equal? word "")))
                (split-many (list-ref parts 1) " "))))
  (list text
        (append (list (if regex "regex" "literal"))
                (map (lambda (word)
                       (if (starts-with? word "!")
                           (string-append "exclude=" (substring word 1 (string-length word)))
                           (string-append "include=" word)))
                     words))))

;;; The prompt

(define (search-candidate hit)
;; The column too, counted from 1, so that two matches on a line are two rows that differ.
  (string-append (list-ref hit 0) ":" (list-ref hit 1) ":"
                 (number->string (+ 1 (string->number (list-ref hit 2))))
                 ": " (trim-start (list-ref hit 4))))

(define (search-source root)
  (lambda (input)
    (define asked (search-parse input))
    (if (< (string-length (car asked)) 2)
        (list)
        (map (lambda (hit) (list (search-candidate hit) "" "location"))
             (with-handler
              (lambda (failure) (list))
              (%project-grep root (car asked) (cadr asked) 200))))))

;; The file and line a candidate names.
(define (search-place candidate)
  (define parts (split-many candidate ":"))
  (and (> (length parts) 1)
       (string->number (cadr parts))
       (list (car parts) (string->number (cadr parts)))))

(define (search-show! cx root place)
  (open-file! cx (search-join root (car place)))
  (show-at-line! cx (cadr place)))

(define-command "project-search" "search"
  "Search the files of the project for a text, listing the matches as you type. Begin with re: for a regular expression, and add ` -- *.rs !*.md` for files to search and leave out. RET goes to a match, C-o shows it beside the prompt and C-c e makes the matches a results buffer."
  "C-x p g"
  (lambda (cx)
    (define root (search-root cx))
    (cond
      [(not root) (message! cx "No project to search: open a file first")]
      [else
       (set! search-prompt-root root)
       (prompt! cx "Search project: " "project-search-open" (search-source root))])))
(bind-key "C-x p g" "project-search")
(bind-key "M-s g" "project-search")

(define-command "project-search-open" "search"
  "Go to the match chosen in the project search prompt."
  "M-x p r o j e c t - s e a r c h - o p e n RET"
  (lambda (cx)
    (define place (search-place (or (prompt-answer cx) "")))
    (if place (search-show! cx search-prompt-root place) (message! cx "No match chosen"))))

(define-command "project-search-preview" "search"
  "Show the selected match of the project search beside the prompt, which stays open. C-n and C-p then choose another."
  "C-x p g f o o C-o"
  (lambda (cx)
    (define selected (prompt-selected cx))
    (define place
      (and selected
           (equal? (prompt-command cx) "project-search-open")
           (search-place (list-ref (prompt-candidates cx) selected))))
    (cond
      [place (use-other-window! cx) (search-show! cx search-prompt-root place)]
      [else (message! cx "No match selected")])))
(bind-key-in "minibuffer" "C-o" "project-search-preview")

(define-command "project-search-export" "search"
  "Close the project search prompt and make what you typed a results buffer that can be edited, read again and replaced in."
  "C-x p g f o o C-c e"
  (lambda (cx)
    (cond
      [(equal? (prompt-command cx) "project-search-open")
       (define input (buffer-substring cx 0 (buffer-size cx)))
       (close-prompt! cx)
       (search-open! cx search-prompt-root input)]
      [else (message! cx "Not in a project search")])))
(bind-key-in "minibuffer" "C-c e" "project-search-export")

;;; The results buffer

(define search-slots
  (list "*search*" "*search<2>*" "*search<3>*" "*search<4>*" "*search<5>*"
        "*search<6>*" "*search<7>*" "*search<8>*" "*search<9>*"))

(define-major-mode "project-results-mode" "Search results"
  "Read the matches of a project search, each file's under its name."
  search-slots)
(define-major-mode "project-results-edit-mode" "Search results (editing)"
  "Change lines of the results, to be made in the files."
  (list))

(define (search-free-slot)
  (define free (filter (lambda (name) (not (hash-contains? search-views name))) search-slots))
  (if (null? free) (car search-slots) (car free)))

(define (search-new-id! name)
  (set! search-next (+ search-next 1))
  (set! search-ids (hash-insert search-ids search-next name))
  search-next)

(define (search-options view)
  (append (hash-ref view "options")
          (list "context" (string-append "around=" (number->string (hash-ref view "around"))))))

;; Searches again, into the buffer of a name, which is drawn as the matches come.
(define (search-start! cx name)
  (if (hash-try-get (hash-ref search-views name) "refs")
      (search-restart-references! cx name)
      (search-start-search! cx name)))

(define (search-start-search! cx name)
  (define view (hash-ref search-views name))
  (define id (search-new-id! name))
  (define old (hash-ref view "id"))
  (when old
    (project-search-end! cx old)
    (set! search-ids (hash-remove search-ids old)))
  (define fresh
    (hash-insert (hash-insert (hash-insert (hash-insert view "id" id) "hits" (list))
                              "done" #f)
                 "rows" (list)))
  (set! search-views (hash-insert search-views name fresh))
  (project-search! cx id (hash-ref view "root") (hash-ref view "text")
                   (search-options fresh) "project-results-hits")
  (search-draw! cx name))

(define (search-open! cx root input)
  (define asked (search-parse input))
  (define name (search-free-slot))
  (set! search-views
        (hash-insert search-views name
                     (hash "id" #f "root" root "text" (car asked) "options" (cadr asked)
                           "around" 1 "hits" (list) "rows" (list) "done" #f "more" #f
                           "editing" #f "undo-id" #f)))
  (search-start! cx name)
  (display-buffer cx name)
  (show-at-line! cx 2))

;; The six strings of a hit: file, line, columns, text and context.
(define (search-hit-file hit) (list-ref hit 0))
(define (search-hit-line hit) (string->number (list-ref hit 1)))

(define (search-context-lines context)
  (if (equal? context "")
      (list)
      (map (lambda (one)
             (define parts (split-many one "\t"))
             (list (string->number (car parts)) (string-join (cdr parts) "\t")))
           (split-many context "\n"))))

;; The lines of one file's hits, each its number, text and the columns matched in it, as
;; a list ordered by number. Hits arrive ordered by line.
(define (search-file-lines hits)
  (define found (hash))
  (for-each
   (lambda (hit)
     (for-each (lambda (one)
                 (unless (hash-contains? found (car one))
                   (set! found (hash-insert found (car one) (list (cadr one) (list) #f)))))
               (search-context-lines (list-ref hit 5)))
     (define n (search-hit-line hit))
     (define before (hash-try-get found n))
     (define columns
       (list (string->number (list-ref hit 2)) (string->number (list-ref hit 3))))
     (set! found
           (hash-insert found n
                        (list (list-ref hit 4)
                              (append (if (and before (cadr before)) (cadr before) (list))
                                      (list columns))
                              #t))))
   hits)
  (map (lambda (n) (cons n (hash-ref found n))) (sort (hash-keys->list found) <)))

(define (search-group-files hits)
  (let loop ([left hits] [groups (list)])
    (cond
      [(null? left) (reverse groups)]
      [(and (pair? groups) (equal? (search-hit-file (car left)) (car (car groups))))
       (loop (cdr left)
             (cons (cons (car (car groups)) (cons (car left) (cdr (car groups))))
                   (cdr groups)))]
      [else (loop (cdr left) (cons (list (search-hit-file (car left)) (car left)) groups))])))

;; What a view shows, as its text, its rows (what each line stands for) and the
;; stretches to light, as lists of start, end in bytes.
(define (search-layout cx view)
  (define hits (reverse (hash-ref view "hits")))
  (define files (search-group-files hits))
  (define title
    (string-append
     (if (hash-try-get view "refs") "References" (string-append "Search \"" (hash-ref view "text") "\""))
     " in " (vc-home-path (hash-ref view "root"))
     " · " (number->string (length files)) (if (= (length files) 1) " file" " files")
     " · " (number->string (length hits)) (if (= (length hits) 1) " match" " matches")
     (if (hash-ref view "more") " · more not shown" "")
     (if (hash-ref view "done") "" " · searching…")
     (if (hash-ref view "editing") " · edit mode" "")))
  (define lines (list title))
  (define rows (list "title"))
  (define lights (list))
  ;; The text of the lines that are only context, which is quieter than the matches'.
  (define quiet (list))
  (define pos (+ (text-size cx title) 1))
  (define (add! line row)
    (set! lines (cons line lines))
    (set! rows (cons row rows))
    (set! pos (+ pos (text-size cx line) 1)))
  (for-each
   (lambda (group)
     (define rel (car group))
     (add! (string-append "▾ " rel "  " (number->string (length (cdr group)))
                          (if (= (length (cdr group)) 1) " match" " matches"))
           (list "header" rel))
     (let loop ([each (search-file-lines (reverse (cdr group)))] [last #f])
       (unless (null? each)
         (define n (car (car each)))
         (define text (list-ref (cdr (car each)) 0))
         (define columns (list-ref (cdr (car each)) 1))
         (define match (list-ref (cdr (car each)) 2))
         (when (and last (> n (+ last 1)))
           (add! search-gap (list "gap")))
         (define prefix
           (string-append (search-pad (number->string n) 6) "  "))
         (unless match
           (set! quiet (cons (list (+ pos (string-length prefix)) (+ pos (string-length prefix) (string-length text))) quiet)))
         (when match
           (for-each
            (lambda (span)
              (when (< (length lights) 400)
                (set! lights
                      (cons (list (+ pos (string-length prefix) (car span))
                                  (+ pos (string-length prefix) (cadr span)))
                            lights))))
            columns))
         (add! (string-append prefix text)
               (list "line" rel n (if match "match" "context") text (string-length prefix)))
         (loop (cdr each) n))))
   files)
  (list (string-join (reverse lines) "\n") (reverse rows) (reverse lights) (reverse quiet)))

(define (search-draw! cx name)
  (define view (hash-ref search-views name))
  (define laid (search-layout cx view))
  (search-put! name "rows" (list-ref laid 1))
  (refresh-buffer-text! cx name (car laid))
  (undecorate! cx name)
  (unless (hash-ref view "editing")
    (let loop ([left (list-ref laid 2)] [n 0])
      (unless (null? left)
        (decorate-range! cx name (string-append "match-" (number->string n))
                         (car (car left)) (cadr (car left)) 'lazy-highlight)
        (loop (cdr left) (+ n 1))))
    (let loop ([left (list-ref laid 3)] [n 0])
      (unless (or (null? left) (> n 3000))
        (decorate-range! cx name (string-append "quiet-" (number->string n))
                         (car (car left)) (cadr (car left)) 'muted)
        (loop (cdr left) (+ n 1))))))

;; The command a search tells of its matches.
(define-command "project-results-hits" "search"
  "Take in what a project search found, for the results buffer it fills."
  "M-x p r o j e c t - r e s u l t s - h i t s RET"
  (lambda (cx)
    (define data (command-data cx))
    (define id (and (pair? data) (pair? (cdr data)) (string->number (cadr data))))
    (define name (and id (hash-try-get search-ids id)))
    (when (and name (hash-contains? search-views name))
      (cond
        [(equal? (car data) "hits")
         (define batch
           (let loop ([rest (drop data 3)] [taken (list)])
             (if (< (length rest) 6)
                 taken
                 (loop (drop rest 6) (cons (take rest 6) taken)))))
         (define view (hash-ref search-views name))
         (define before (hash-ref view "hits"))
         (search-put! name "hits" (append batch before))
         ;; Drawing each batch of a long search again is too much: the first, then the end.
         (when (null? before) (search-draw! cx name))]
        [(equal? (car data) "done")
         (search-put! name "done" #t)
         (search-put! name "more" (equal? (list-ref data 3) "true"))
         (search-draw! cx name)
         (unless (equal? (list-ref data 4) "")
           (message! cx (string-append "Search failed: " (list-ref data 4))))]))))

;;; References

;; Places a language server gave, as the lines of a results buffer, to read and to edit
;; like the matches of a search. Their number is kept with project-reserve! so that the
;; changes are made, and undone, as a search's are.

;; The columns a name takes from where it starts: letters, digits and _.
(define (search-name-end text from)
  (let loop ([at from])
    (if (and (< at (string-length text))
             (string-contains? "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_"
                               (substring text at (+ at 1))))
        (loop (+ at 1))
        at)))

;; A place (path, line from one, column, text) as the six strings of a hit.
(define (search-place-hit root place)
  (define path (list-ref place 0))
  (define under (if (ends-with? root "/") root (string-append root "/")))
  (define text (list-ref place 3))
  (define from (min (list-ref place 2) (string-length text)))
  (list (if (starts-with? path under) (substring path (string-length under) (string-length path)) path)
        (number->string (list-ref place 1))
        (number->string from)
        (number->string (max (+ from 1) (search-name-end text from)))
        text
        ""))

;; Sorts hits by file and line, so that a file's lines are together.
(define (search-sort-hits hits)
  (sort hits
        (lambda (a b)
          (if (equal? (search-hit-file a) (search-hit-file b))
              (< (search-hit-line a) (search-hit-line b))
              (string<? (search-hit-file a) (search-hit-file b))))))

(define-command "project-references-list" "search"
  "List the places a language server gave, each file's under its name, to read and to edit: e changes the lines, and C-c C-c shows what would change and asks."
  "M-x p r o j e c t - r e f e r e n c e s - l i s t RET"
  (lambda (cx)
    (define root (or (search-root cx) "/"))
    (define name (search-free-slot))
    (define id (search-new-id! name))
    (set! search-views
          (hash-insert search-views name
                       (hash "id" id "root" root "text" "" "options" (list) "around" 0
                             "hits" (reverse (search-sort-hits
                                              (map (lambda (place) (search-place-hit root place))
                                                   %references-found)))
                             "rows" (list) "done" #t "more" #f "editing" #f "undo-id" #f
                             "refs" #t)))
    (project-reserve! cx id)
    (search-draw! cx name)
    (display-buffer cx name)
    (show-at-line! cx 2)))

;; Gives what an edit made, or its undoing, to the lines kept, which stand for the files.
;; changes are as project-lines-apply! has them; `from` and `to` are the indexes of the old
;; and the new text in each.
(define (search-retext! name changes from to)
  (define view (hash-ref search-views name))
  (search-put!
   name "hits"
   (map (lambda (hit)
          (define path (search-join (hash-ref view "root") (search-hit-file hit)))
          (define found
            (let loop ([left changes])
              (cond [(null? left) #f]
                    [(and (equal? (list-ref (car left) 0) path)
                          (equal? (string->number (list-ref (car left) 1)) (search-hit-line hit)))
                     (car left)]
                    [else (loop (cdr left))])))
          (if found
              (append (take hit 4) (list (list-ref found to)) (drop hit 5))
              hit))
        (hash-ref view "hits")))
  (hash-ref search-views name))

(define (search-changes-of flat)
  (let loop ([rest flat] [changes (list)])
    (if (< (length rest) 4)
        (reverse changes)
        (loop (drop rest 4) (cons (take rest 4) changes)))))

;; What a list of places shows after its edit or undo: the same lines with their new
;; text, as a number of its own, so that the edit can still be undone with the old one.
(define (search-restart-references! cx name)
  (define view (hash-ref search-views name))
  (define old (hash-ref view "id"))
  (define pending (hash-try-get view "pending"))
  (define undone (hash-try-get view "undoing"))
  (cond
    [undone (search-retext! name undone 3 2) (search-put! name "undoing" #f)]
    [pending (search-retext! name (search-changes-of pending) 2 3)])
  (search-put! name "pending" #f)
  (define id (search-new-id! name))
  (project-reserve! cx id)
  (search-put! name "id" id)
  ;; The number that was kept is what an undo is made with, so it stays.
  (when (and old (not (equal? old (hash-try-get (hash-ref search-views name) "undo-id"))))
    (project-search-end! cx old)
    (set! search-ids (hash-remove search-ids old)))
  (search-draw! cx name))

;;; Reading

(define (search-here cx)
  (define view (search-view-of cx))
  (define line (line-at cx (car (cdr (list-ref (selections cx) (primary-selection cx))))))
  (define rows (if view (hash-ref view "rows") (list)))
  (and view (< line (length rows)) (list view line (list-ref rows line))))

(define (search-go! cx other)
  (define here (search-here cx))
  ;; The title row is a string; a match's or a file's is a list.
  (define kind (and here (pair? (list-ref here 2)) (car (list-ref here 2))))
  (cond
    [(equal? kind "line")
     (define row (list-ref here 2))
     (when other (use-other-window! cx))
     (open-file! cx (search-join (hash-ref (car here) "root") (list-ref row 1)))
     (show-at-line! cx (list-ref row 2))]
    [(equal? kind "header")
     (when other (use-other-window! cx))
     (open-file! cx (search-join (hash-ref (car here) "root") (list-ref (list-ref here 2) 1)))]
    [else (message! cx "Not on a match")]))

(define-command "project-results-open" "search"
  "Go to the file and line of this line of the results."
  "C-x p g C-c e RET"
  (lambda (cx) (search-go! cx #f)))

(define-command "project-results-open-other-window" "search"
  "Show the file and line of this line of the results in another window."
  "C-x p g C-c e o"
  (lambda (cx) (search-go! cx #t)))

;; Moves to the next or previous match, which is a line the search found.
(define (search-move! cx step)
  (define view (search-view-of cx))
  (define line (line-at cx (car (cdr (list-ref (selections cx) (primary-selection cx))))))
  (define rows (if view (hash-ref view "rows") (list)))
  (define found
    (let loop ([at (+ line step)])
      (cond
        [(or (< at 0) (>= at (length rows))) #f]
        [(let ([row (list-ref rows at)])
           (and (equal? (car row) "line") (equal? (list-ref row 3) "match")))
         at]
        [else (loop (+ at step))])))
  (cond
    [found
     (define row (list-ref rows found))
     (define at (+ (line-start cx found) (list-ref row 5)))
     (select! cx (list (list at at)) 0)]
    [else (message! cx "No more matches")]))

(define-command "project-results-next" "search" "Move to the next match." "C-x p g C-c e n"
  (lambda (cx) (search-move! cx 1)))
(define-command "project-results-previous" "search" "Move to the previous match."
  "C-x p g C-c e p"
  (lambda (cx) (search-move! cx -1)))

(define-command "project-results-refresh" "search"
  "Search again, for what the files hold now."
  "C-x p g C-c e g"
  (lambda (cx)
    (if (search-view-of cx)
        (search-start! cx (buffer-name cx))
        (message! cx "Not a results buffer"))))

(define-command "project-results-widen" "search"
  "Show two more lines either side of each match."
  "C-x p g C-c e w"
  (lambda (cx)
    (define view (search-view-of cx))
    (cond
      [(not view) (message! cx "Not a results buffer")]
      [(hash-try-get view "refs") (message! cx "References have no lines around them to show")]
      [else
       (search-put! (buffer-name cx) "around" (min 20 (+ 2 (hash-ref view "around"))))
       (search-start! cx (buffer-name cx))])))

;;; Editing the lines

(define-command "project-results-edit" "search"
  "Change the lines of the results where they are, including with several cursors; C-c C-c then asks to make the changes in the files."
  "C-x p g C-c e e"
  (lambda (cx)
    (define view (search-view-of cx))
    (cond
      [(not view) (message! cx "Not a results buffer")]
      [(not (hash-ref view "done")) (message! cx "Wait for the search to end")]
      [else
       (define name (buffer-name cx))
       (search-put! name "editing" #t)
       (search-put! name "snapshot" (buffer-substring cx 0 (buffer-size cx)))
       (undecorate! cx name)
       (set-buffer-read-only! cx #f)
       (set-major-mode! cx 'project-results-edit-mode)
       (message! cx "Editing: C-c C-c makes the changes, C-c C-k gives them up")])))

(define (search-leave-edit! cx)
  (define name (buffer-name cx))
  (search-put! name "editing" #f)
  (set-buffer-read-only! cx #t)
  (set-major-mode! cx 'project-results-mode)
  (search-draw! cx name))

(define-command "project-results-abort" "search"
  "Give up the changes to the results and read them again."
  "C-x p g C-c e e C-c C-k"
  (lambda (cx)
    (if (hash-try-get search-views (buffer-name cx))
        (begin (search-leave-edit! cx) (message! cx "Changes given up"))
        (message! cx "Not a results buffer"))))

;; What editing changed: a list of edits (path, line, old, new) or a string saying why not.
(define (search-edits cx view)
  (define changed
    (with-handler
     (lambda (failure) #f)
     (changed-lines (hash-ref view "snapshot") (buffer-substring cx 0 (buffer-size cx)))))
  (cond
    [(not changed) "Lines were added or removed; only the text of a line can change"]
    [else
     (define rows (hash-ref view "rows"))
     (let loop ([left changed] [edits (list)])
       (cond
         [(null? left) (reverse edits)]
         [else
          (define n (string->number (car (car left))))
          (define row (list-ref rows n))
          (define new (list-ref (car left) 2))
          (define (wrong why) (string-append "line " (number->string (+ n 1)) ": " why))
          (cond
            [(not (equal? (car row) "line")) (wrong "only lines of files can change")]
            [(not (starts-with? new (substring (list-ref (car left) 1) 0 (list-ref row 5))))
             (wrong "only the text after the line's number can change")]
            [else
             (define text (substring new (list-ref row 5) (string-length new)))
             (loop (cdr left)
                   (if (equal? text (list-ref row 4))
                       edits
                       (cons (list (search-join (hash-ref view "root") (list-ref row 1))
                                   (number->string (list-ref row 2))
                                   (list-ref row 4)
                                   text)
                             edits)))])]))]))

(define (search-preview! cx lines)
  (set-buffer-text! cx "*search changes*" (string-join lines "\n"))
  (display-buffer cx "*search changes*"))

(define-command "project-results-finish" "search"
  "Show what the changes to the results would do to the files, and ask before making them."
  "M-x p r o j e c t - r e s u l t s - f i n i s h RET"
  (lambda (cx)
    (define view (search-view-of cx))
    (define edits (if view (search-edits cx view) "Not a results buffer"))
    (cond
      [(string? edits) (message! cx edits)]
      [(null? edits) (search-leave-edit! cx) (message! cx "Nothing changed")]
      [else
       (search-put! (buffer-name cx) "pending" (apply append edits))
       (search-preview!
        cx
        (apply append
               (map (lambda (edit)
                      (list (string-append (car edit) ":" (cadr edit))
                            (string-append "- " (list-ref edit 2))
                            (string-append "+ " (list-ref edit 3))))
                    edits)))
       (prompt-with-data! cx
                          (string-append "Change " (number->string (length edits)) " lines? ")
                          "project-results-confirm" (list "yes" "no")
                          (list "edit" (buffer-name cx)))])))
(bind-key-in "project-results-edit-mode" "C-c C-c" "project-results-finish")
(bind-key-in "project-results-edit-mode" "C-x C-s" "project-results-finish")
(bind-key-in "project-results-edit-mode" "C-c C-k" "project-results-abort")

;;; Replacing across the results

(define (search-line-of cx)
  (car (cdr (list-ref (selections cx) (primary-selection cx)))))

;; The numbers of the hits, counted from zero as the search tells them, that a test picks.
(define (search-hit-numbers view test)
  (define hits (reverse (hash-ref view "hits")))
  (let loop ([left hits] [n 0] [found (list)])
    (cond
      [(null? left) (reverse found)]
      [else (loop (cdr left) (+ n 1) (if (test (car left)) (cons n found) found))])))

(define-command "project-results-replace" "search"
  "Replace the matches in the results with a text, in all of them, this file's, this match or one by one with a question each. You see what would change and answer before anything is."
  "C-x p g C-c e r"
  (lambda (cx)
    (define view (search-view-of cx))
    (cond
      [(not view) (message! cx "Not a results buffer")]
      [(hash-try-get view "refs") (message! cx "References are changed by editing their lines (e)")]
      [(not (hash-ref view "done")) (message! cx "Wait for the search to end")]
      [(pair? (command-data cx))
       (define template (prompt-answer cx))
       (prompt-with-data! cx "Replace in: " "project-results-replace-in"
                          (list "all matches" "this file" "this match" "one by one")
                          (list (buffer-name cx) template))]
      [else
       (prompt-text! cx (string-append "Replace " (hash-ref view "text") " with: ")
                     "project-results-replace" "")
       (%prompt-keep! cx (list (buffer-name cx)))])))

(define (search-plan! cx name numbers template)
  (search-put! name "template" template)
  (project-replace-plan! cx (hash-ref (hash-ref search-views name) "id") numbers template
                         "project-results-planned"))

;; Asks about the next match of a one by one replacement, or finishes.
(define (search-next-each! cx name)
  (define queue (search-get name "queue"))
  (cond
    [(null? queue)
     (search-start! cx name)]
    [else
     (search-put! name "queue" (cdr queue))
     (search-plan! cx name (list (car queue)) (search-get name "template"))]))

(define-command "project-results-replace-in" "search" "Replace in what was chosen."
  "M-x p r o j e c t - r e s u l t s - r e p l a c e - i n RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (and (pair? data) (car data)))
    (define view (and name (hash-try-get search-views name)))
    (define scope (prompt-answer cx))
    (define template (and view (cadr data)))
    (cond
      [(not view) (message! cx "Not a results buffer")]
      [else
       (define row (search-row-at cx view))
       (define (in-file)
         (if (and row (member (car row) (list "line" "header")))
             (search-hit-numbers view (lambda (hit) (equal? (search-hit-file hit) (list-ref row 1))))
             (list)))
       (search-put! name "scope" scope)
       (cond
         [(equal? scope "all matches")
          (search-put! name "queue" #f)
          (search-plan! cx name (list) template)]
         [(equal? scope "this file")
          (define numbers (in-file))
          (if (null? numbers)
              (message! cx "The cursor is not in a file's matches")
              (begin (search-put! name "queue" #f) (search-plan! cx name numbers template)))]
         [(equal? scope "this match")
          (define numbers
            (if (and row (equal? (car row) "line") (equal? (list-ref row 3) "match"))
                (search-hit-numbers
                 view
                 (lambda (hit)
                   (and (equal? (search-hit-file hit) (list-ref row 1))
                        (= (search-hit-line hit) (list-ref row 2)))))
                (list)))
          (if (null? numbers)
              (message! cx "The cursor is not on a match")
              (begin (search-put! name "queue" #f) (search-plan! cx name numbers template)))]
         [else
          (search-put! name "template" template)
          (search-put! name "queue" (search-hit-numbers view (lambda (hit) #t)))
          (search-next-each! cx name)])])))

(define (search-row-at cx view)
  (define line (line-at cx (search-line-of cx)))
  (define rows (hash-ref view "rows"))
  (and (< line (length rows)) (list-ref rows line)))

(define-command "project-results-planned" "search"
  "Show what a planned replacement of the results would do, and ask."
  "M-x p r o j e c t - r e s u l t s - p l a n n e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define name (and (pair? data) (pair? (cdr data))
                      (hash-try-get search-ids (string->number (cadr data)))))
    (define count (and name (string->number (list-ref data 2))))
    (cond
      [(not name) #f]
      [(= count 0)
       (message! cx "That would change nothing")
       (if (search-get name "queue") (search-next-each! cx name) #f)]
      [(search-get name "silent")
       (search-put! name "silent" #f)
       (project-replace-apply! cx (string->number (cadr data)) "project-results-applied")]
      [else
       (define changes
         (let loop ([rest (drop data 3)] [lines (list)])
           (if (< (length rest) 4)
               (reverse lines)
               (loop (drop rest 4)
                     (append (list (string-append "+ " (list-ref rest 3))
                                   (string-append "- " (list-ref rest 2))
                                   (string-append (list-ref rest 0) ":" (list-ref rest 1)))
                             lines)))))
       (search-preview! cx changes)
       (define each (search-get name "queue"))
       (prompt-with-data!
        cx
        (if each
            (string-append "Replace " (list-ref data 3) ":" (list-ref data 4) "? ")
            (string-append "Replace in " (number->string count) " lines? "))
        "project-results-confirm"
        (if each (list "yes" "no" "all the rest" "stop") (list "yes" "no"))
        (list "replace" name))])))

(define-command "project-results-confirm" "search" "Make what was shown, or leave it."
  "M-x p r o j e c t - r e s u l t s - c o n f i r m RET"
  (lambda (cx)
    (define data (command-data cx))
    (define answer (prompt-answer cx))
    (define name (and (pair? data) (pair? (cdr data)) (cadr data)))
    (define view (and name (hash-try-get search-views name)))
    (define id (and view (hash-ref view "id")))
    (cond
      [(not view) (message! cx "That search is gone")]
      [(equal? (car data) "edit")
       (cond
         [(equal? answer "yes")
          ;; The answer runs in the buffer that showed the preview, not the results.
          (set-buffer-state-of! cx (buffer-id cx name) #t "project-results-mode")
          (search-put! name "editing" #f)
          (search-put! name "applied" (hash-ref view "pending"))
          (project-lines-apply! cx id (hash-ref view "pending") "project-results-applied")]
         [else (message! cx "Nothing changed; still editing")])]
      [(equal? answer "yes")
       (project-replace-apply! cx id "project-results-applied")]
      [(equal? answer "all the rest")
       (project-replace-apply! cx id "project-results-applied")
       (search-put! name "all-rest" #t)]
      [(equal? answer "stop")
       (project-replace-discard! cx id)
       (search-put! name "queue" #f)
       (search-start! cx name)]
      [else
       (project-replace-discard! cx id)
       (if (search-get name "queue") (search-next-each! cx name) (message! cx "Nothing replaced"))])))

(define-command "project-results-applied" "search"
  "Say what a replacement in the results made, and show the results as they are now."
  "M-x p r o j e c t - r e s u l t s - a p p l i e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (define id (and (pair? data) (pair? (cdr data)) (string->number (cadr data))))
    (define name (and id (hash-try-get search-ids id)))
    (when name
      (define left (floor (/ (- (length data) 4) 3)))
      (search-put! name "undo-id" id)
      (when (> left 0)
        (search-preview!
         cx
         (map (lambda (one) (string-append (car one) ":" (cadr one) " " (list-ref one 2)))
              (let loop ([rest (drop data 4)] [lines (list)])
                (if (< (length rest) 3)
                    (reverse lines)
                    (loop (drop rest 3) (cons (take rest 3) lines)))))))
      (cond
        [(and (search-get name "queue") (search-get name "all-rest"))
         (search-put! name "all-rest" #f)
         (define rest (search-get name "queue"))
         (search-put! name "queue" #f)
         (search-plan-then-apply! cx name rest)]
        [(search-get name "queue") (search-next-each! cx name)]
        [else
         (search-put! name "queue" #f)
         (search-keep-undo! cx name id)]))))

;; The rest of a one by one replacement, made without more questions.
(define (search-plan-then-apply! cx name numbers)
  (search-put! name "silent" #t)
  (search-plan! cx name numbers (search-get name "template")))

;; The results are searched again, as another search, so that this one's changes can
;; still be undone with it.
(define (search-keep-undo! cx name id)
  (define before (search-get name "undo-id"))
  (when (and before (not (equal? before id)))
    (project-search-end! cx before)
    (set! search-ids (hash-remove search-ids before)))
  (search-put! name "id" #f)
  (search-start! cx name)
  (search-put! name "undo-id" id))

(define-command "project-results-undo" "search"
  "Undo the last replacement or edit made from the results, in every file at once."
  "C-x p g C-c e u"
  (lambda (cx)
    (define view (search-view-of cx))
    (cond
      [(not view) (message! cx "Not a results buffer")]
      [(not (hash-ref view "undo-id")) (message! cx "Nothing to undo from here")]
      [else
       (when (hash-try-get view "refs")
         (search-put! (buffer-name cx) "undoing" (search-changes-of (or (hash-try-get view "applied") (list)))))
       (project-replace-undo! cx (hash-ref view "undo-id") "project-results-undone")])))

(define-command "project-results-undone" "search"
  "Show the results as they are after an undo."
  "M-x p r o j e c t - r e s u l t s - u n d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define id (and (pair? data) (pair? (cdr data)) (string->number (cadr data))))
    (define name (and id (hash-try-get search-ids id)))
    (when (and name (equal? (car data) "undone"))
      (search-put! name "undo-id" #f)
      (search-start! cx name))))

(for-each
 (lambda (binding) (bind-key-in "project-results-mode" (car binding) (cadr binding)))
 (list (list "RET" "project-results-open")
       (list "o" "project-results-open-other-window")
       (list "n" "project-results-next")
       (list "p" "project-results-previous")
       (list "g" "project-results-refresh")
       (list "w" "project-results-widen")
       (list "e" "project-results-edit")
       (list "C-x C-q" "project-results-edit")
       (list "r" "project-results-replace")
       (list "u" "project-results-undo")
       (list "q" "quit-window")))

(font-lock! "project-results-title" (list "mode" "project-results-mode") "^(Search|References) .*$" 'muted)
(font-lock! "project-results-header" (list "mode" "project-results-mode") "^[▾▸] .*$" 'vc-heading)
(font-lock! "project-results-count" (list "mode" "project-results-mode") "^[▾▸] .*?  ([0-9]+ matches?.*)$" 'muted 1)
(font-lock! "project-results-number" (list "mode" "project-results-mode") "^ +[0-9]+  " 'muted)
(font-lock! "project-results-gap" (list "mode" "project-results-mode") "^ +⋯$" 'muted)
(font-lock! "project-results-edit-title" (list "mode" "project-results-edit-mode") "^(Search|References) .*$" 'muted)
(font-lock! "project-results-edit-header" (list "mode" "project-results-edit-mode") "^[▾▸] .*$" 'vc-heading)
(font-lock! "project-results-edit-count" (list "mode" "project-results-edit-mode") "^[▾▸] .*?  ([0-9]+ matches?.*)$" 'muted 1)
(font-lock! "project-results-edit-number" (list "mode" "project-results-edit-mode") "^ +[0-9]+  " 'muted)
(set-setting-for! (list 'mode 'project-results-mode) 'line-numbers 'off)
(set-setting-for! (list 'mode 'project-results-edit-mode) 'line-numbers 'off)

(define-reload! "project-results-mode" "project-results-refresh")
