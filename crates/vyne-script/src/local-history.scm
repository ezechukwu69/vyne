;;; Local history
;;
;; Each save keeps a copy of the file in the state directory, apart from Git, so files no
;; repository has are covered too. Rust keeps and limits the copies (local_history.rs,
;; vyne_core::local_history); this file saves them, draws the timeline and the list of files,
;; and asks before putting one back. See docs/site/local-history.md.

(define-setting 'local-history #t)
(document-setting! 'local-history
  "When true, each save of a file keeps a copy of it, to look through with local-history. These copies are Vyne's own, in its state directory, and not Git's: files outside a repository have them too. Files on another machine over ssh have none.")
(define-setting 'local-history-limit 50)
(document-setting! 'local-history-limit
  "How many copies local history keeps of each file; the oldest go first.")
(define-setting 'local-history-max-file-size 1048576)
(document-setting! 'local-history-max-file-size
  "The size in bytes above which a file is not copied to local history. The default is 1 MiB.")

(add-hook! "file-saved-hook" "local-history"
  (lambda (cx)
    (define path (buffer-path cx))
    (define size (buffer-size cx))
    (when (and path
               (equal? (buffer-setting cx 'local-history) #t)
               (<= size (buffer-setting cx 'local-history-max-file-size)))
      (with-handler
       (lambda (failure) #f)
       (local-history-record! path (buffer-substring cx 0 size)
                              (buffer-setting cx 'local-history-limit)
                              (buffer-setting cx 'local-history-max-file-size) 0)))))

(define-major-mode "local-history-mode" "Local history"
  "Browse the copies local history kept of a file, newest first: n and p move, RET shows the copy, d shows how it differs from the buffer, r puts it back in the buffer after asking, and q leaves."
  (list))
(define-major-mode "local-history-view-mode" "Local history copy"
  "A copy of a file, or how it differs from the buffer. q leaves."
  (list))

;; By buffer name: the kind ("file" or "project"), the path, the rows and the one chosen.
(define %lh-views (hash))
(define (%lh-view name) (hash-try-get %lh-views name))
(define (%lh-name path) (string-append "*local-history: " path "*"))
(define %lh-project-name "*local-history-project*")

(define (%lh-bytes n)
  (cond
    [(< n 1000) (string-append (number->string n) " B")]
    [else (string-append (number->string (quotient n 1000)) "." (number->string (quotient (remainder n 1000) 100)) " kB")]))

(define (%lh-delta size older)
  (cond
    [(not older) (list "first copy" #f)]
    [(> size older) (list (string-append "+" (%lh-bytes (- size older))) 'success)]
    [(< size older) (list (string-append "-" (%lh-bytes (- older size))) 'error)]
    [else (list "same size" 'muted)]))

;; A line from parts of text and face (or #f), with the faces as refresh-buffer-text-faced-at!
;; takes them: the start and end in bytes of each, and the face.
(define (%lh-line cx parts)
  (let loop ([left parts] [at 0] [line ""] [spec ""])
    (if (null? left)
        (list line spec)
        (let* ([text (car (car left))]
               [face (cadr (car left))]
               [n (text-size cx text)])
          (loop (cdr left) (+ at n) (string-append line text)
                (if face
                    (string-append spec (if (equal? spec "") "" " ") (number->string at) " "
                                   (number->string (+ at n)) " " (symbol->string face))
                    spec))))))

(define (%lh-draw! cx name)
  (define view (%lh-view name))
  (define rows (hash-ref view "rows"))
  (define at (hash-ref view "at"))
  (define project (equal? (hash-ref view "kind") "project"))
  (define lines (list))
  (define specs (list))
  (define (add! parts)
    (define made (%lh-line cx parts))
    (unless (equal? (cadr made) "")
      (set! specs (cons (cadr made) (cons (number->string (length lines)) specs))))
    (set! lines (cons (car made) lines)))
  (define count (length rows))
  (add! (list (list (if project "Recently saved files" (hash-ref view "path")) 'ui-heading)))
  (add! (list (list (string-append (number->string count)
                                   (cond [project (if (= count 1) " file" " files")]
                                         [else (if (= count 1) " copy" " copies")])
                                   (if project ", the one saved last first" ", newest first"))
                    'muted)))
  (add! (list (list "" #f)))
  (let loop ([left rows] [k 0])
    (unless (null? left)
      (define row (car left))
      (define mark (list (if (= k at) "▸ " "  ") 'success))
      (cond
        [project
         (add! (list mark (list (list-ref row 3) #f) (list "  " #f)
                     (list (%lh-bytes (string->number (list-ref row 2))) 'muted) (list "  " #f)
                     (list (list-ref row 5) 'muted) (list " copies  " 'muted)
                     (list (car row) (if (= k at) 'ui-heading #f))))]
        [else
         (define size (string->number (list-ref row 1)))
         (define older (and (< (+ k 1) count) (string->number (list-ref (list-ref rows (+ k 1)) 1))))
         (define delta (%lh-delta size older))
         (add! (list mark (list (list-ref row 2) (if (= k at) 'ui-heading #f)) (list "  " #f)
                     (list (%lh-bytes size) 'muted) (list "  " #f)
                     (list (car delta) (cadr delta))))])
      (loop (cdr left) (+ k 1))))
  (refresh-buffer-text-faced-at! cx name (string-join (reverse lines) "\n") (+ at 3) (reverse specs)))

(define (%lh-open! cx name view)
  (set! %lh-views (hash-insert %lh-views name view))
  (%declare-mode-files! name "local-history-mode")
  (set-buffer-text! cx name "")
  (%lh-draw! cx name)
  (display-buffer cx name))

(define (%lh-here cx)
  (define view (%lh-view (buffer-name cx)))
  (and view (pair? (hash-ref view "rows")) view))

(define (%lh-open-file! cx path)
  (define rows (local-history-list path))
  (if (null? rows)
      (message! cx "Local history has no copy of this file yet: one is kept at each save")
      (%lh-open! cx (%lh-name path) (hash "kind" "file" "path" path "rows" rows "at" 0))))

(define-command "local-history" "files"
  "Show the copies local history kept of this file, one at each save and newest first, with the time and the change in size. n and p move, RET shows a copy, d shows how it differs from the buffer, r puts it back in the buffer after asking, which one undo takes away, and q leaves."
  "C-x v H"
  (lambda (cx)
    (define path (buffer-path cx))
    (define here (%lh-view (buffer-name cx)))
    (cond
      [here (when (equal? (hash-ref here "kind") "file") (message! cx "The copies are listed: n and p move"))]
      [path (%lh-open-file! cx path)]
      [else (message! cx "Local history is of a file: this buffer is not one")])))
(bind-key "C-x v H" "local-history")

(define-command "local-history-project" "files"
  "List the files of this project saved lately, newest save first, with how many copies each has; RET shows a file's copies."
  "M-x l o c a l - h i s t o r y - p r o j e c t RET"
  (lambda (cx)
    (define path (buffer-path cx))
    (define root (project-root (or path (default-directory cx))))
    (define prefix (and root (if (ends-with? root "/") root (string-append root "/"))))
    (define rows
      (filter (lambda (row) (and prefix (starts-with? (car row) prefix)))
              (local-history-recent)))
    (cond
      [(not prefix) (message! cx "This buffer is not in a project")]
      [(null? rows) (message! cx "No file of this project has a copy in local history yet")]
      [else
       (%lh-open! cx %lh-project-name
                  (hash "kind" "project" "path" root "at" 0
                        "rows" (map (lambda (row)
                                      (list (car row) (list-ref row 1) (list-ref row 2) (list-ref row 3)
                                            (list-ref row 4) (list-ref row 4)))
                                    rows)))])))

(define (%lh-step! cx step)
  (define view (%lh-here cx))
  (cond
    [(not view) (message! cx "Not a local history")]
    [else
     (define target (+ (hash-ref view "at") step))
     (cond
       [(< target 0) (message! cx "This is the first")]
       [(>= target (length (hash-ref view "rows"))) (message! cx "This is the last")]
       [else
        (set! %lh-views (hash-insert %lh-views (buffer-name cx) (hash-insert view "at" target)))
        (%lh-draw! cx (buffer-name cx))])]))

(define-command "local-history-next" "files" "Move to the next copy in the list, an older one." "n"
  (lambda (cx) (%lh-step! cx 1)))
(define-command "local-history-previous" "files" "Move to the previous copy in the list, a newer one." "p"
  (lambda (cx) (%lh-step! cx -1)))

(define (%lh-row view) (list-ref (hash-ref view "rows") (hash-ref view "at")))

(define (%lh-view-buffer! cx name text)
  (set-buffer-text! cx name text)
  (%declare-mode-files! name "local-history-view-mode")
  (display-buffer cx name))

(define (%lh-buffer-of cx path)
  (let loop ([names (buffer-names cx)])
    (if (null? names)
        #f
        (let ([id (buffer-id cx (car names))])
          (if (and id (equal? (buffer-file cx id) path)) id (loop (cdr names)))))))

(define-command "local-history-show" "files"
  "Show the copy the cursor is on, or in the list of files, the copies of the file."
  "RET"
  (lambda (cx)
    (define view (%lh-here cx))
    (cond
      [(not view) (message! cx "Not a local history")]
      [(equal? (hash-ref view "kind") "project") (%lh-open-file! cx (car (%lh-row view)))]
      [else
       (define row (%lh-row view))
       (define path (hash-ref view "path"))
       (with-handler
        (lambda (failure) (message! cx "Cannot read that copy"))
        (%lh-view-buffer! cx (string-append "*local-history copy: " path " at " (list-ref row 2) "*")
                          (local-history-read path (car row))))])))

(define-command "local-history-diff" "files"
  "Show how the copy the cursor is on differs from the buffer of the file now: lines the buffer has that the copy has not are added, the others removed."
  "d"
  (lambda (cx)
    (define view (%lh-here cx))
    (cond
      [(or (not view) (equal? (hash-ref view "kind") "project")) (message! cx "Not the copies of a file")]
      [else
       (define path (hash-ref view "path"))
       (define row (%lh-row view))
       (define id (%lh-buffer-of cx path))
       (cond
         [(not id) (message! cx "Open the file first: the copy is compared with its buffer")]
         [else
          (with-handler
           (lambda (failure) (message! cx "Cannot read that copy"))
           (let ([old (local-history-read path (car row))]
                 [now (buffer-substring-of cx id 0 (buffer-size-of cx id))]
                 [name (string-append "*local-history diff: " path "*")])
             (set-diff-text! cx name (string-append path " at " (list-ref row 2)) old now "" 3)
             (%declare-mode-files! name "local-history-view-mode")
             (display-buffer cx name)))])])))

(define %lh-pending #f)

(define-command "local-history-restore" "files"
  "Put the copy the cursor is on back into the buffer of the file, after asking. It is one edit, which undo takes away; nothing is saved."
  "r"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(not answer)
       (define view (%lh-here cx))
       (cond
         [(or (not view) (equal? (hash-ref view "kind") "project")) (message! cx "Not the copies of a file")]
         [(not (%lh-buffer-of cx (hash-ref view "path"))) (message! cx "Open the file first: the copy goes into its buffer")]
         [else
          (prompt-with-data!
           cx (string-append "Put " (hash-ref view "path") " back to the copy of " (list-ref (%lh-row view) 2) "? ")
           "local-history-restore"
           (list (list "no" "keep the buffer as it is" "" "" "")
                 (list "yes" "replace its text with the copy" "" "" ""))
           (list (hash-ref view "path") (car (%lh-row view))))])]
      [(or (not (equal? answer "yes")) (null? data)) (message! cx "Nothing changed")]
      [else
       (set! %lh-pending data)
       (define id (%lh-buffer-of cx (car data)))
       (when id (%show-buffer! cx (buffer-name-of cx id)))
       (run-command! cx "local-history-apply")])))

(define-command "local-history-apply" "files"
  "Replace the text of this buffer with the copy local-history-restore asked for."
  "M-x l o c a l - h i s t o r y - a p p l y RET"
  (lambda (cx)
    (define pending %lh-pending)
    (set! %lh-pending #f)
    (cond
      [(not pending) #f]
      [(not (equal? (buffer-path cx) (car pending))) (message! cx "Nothing changed: the file's buffer is not the one in front")]
      [else
       (with-handler
        (lambda (failure) (message! cx "Cannot read that copy"))
        (begin
          (replace! cx 0 (buffer-size cx) (local-history-read (car pending) (cadr pending)))
          (message! cx "Put back; undo takes it away")))])))

(for-each
 (lambda (mode)
   (for-each
    (lambda (binding) (bind-key-in mode (car binding) (cadr binding)))
    (list (list "q" "quit-window") (list "?" "describe-mode"))))
 (list "local-history-mode" "local-history-view-mode"))
(for-each
 (lambda (binding) (bind-key-in "local-history-mode" (car binding) (cadr binding)))
 (list (list "n" "local-history-next") (list "p" "local-history-previous")
       (list "RET" "local-history-show") (list "d" "local-history-diff")
       (list "r" "local-history-restore")))
(set-setting-for! (list 'mode 'local-history-mode) 'line-numbers 'off)
(set-setting-for! (list 'mode 'local-history-view-mode) 'line-numbers 'off)

;; The keys at the foot of the frame, as other lists have them.
(define-key-row! (lambda (cx)
                   (define view (%lh-view (buffer-name cx)))
                   (and view (equal? (hash-ref view "kind") "file")))
  (list (list "n" "next") (list "p" "previous") (list "RET" "show") (list "d" "diff with buffer")
        (list "r" "restore") (list "q" "leave")))
(define-key-row! (lambda (cx)
                   (define view (%lh-view (buffer-name cx)))
                   (and view (equal? (hash-ref view "kind") "project")))
  (list (list "n" "next") (list "p" "previous") (list "RET" "its copies") (list "q" "leave")))
(define-key-row! (lambda (cx) (starts-with? (buffer-name cx) "*local-history copy: "))
  (list (list "q" "leave")))
(define-key-row! (lambda (cx) (starts-with? (buffer-name cx) "*local-history diff: "))
  (list (list "q" "leave")))
