;; Places in files kept by name from one run of Vyne to the next, as Emacs keeps
;; bookmarks. Rust reads and writes the files, in the directory projects are kept in.

(define (%bookmark-list options)
  (if (null? options) "bookmarks" (car options)))

(%document! "bookmarks"
            "bookmarks"
            ". list"
            "Return the bookmarks kept, the one set last first, each a list of strings: its name, its file's path, the line counted from one and the bytes into that line. Another list than your own is named by letters, digits and -; Evil keeps its capital marks in \"evil-marks\"."
            "(bookmarks)")

(define (bookmarks . options)
  (%kept-bookmarks (%project-state) (%bookmark-list options)))

(%document! "find-bookmark"
            "bookmarks"
            "name . list"
            "Return the bookmark of a name, as bookmarks gives it, or #f."
            "(find-bookmark \"notes\")")

(define (find-bookmark name . options)
  (define found
    (filter (lambda (one) (equal? (car one) name)) (bookmarks (%bookmark-list options))))
  (if (null? found) #f (car found)))

(define (%bookmarks-but name list-name)
  (filter (lambda (one) (not (equal? (car one) name))) (bookmarks list-name)))

(%document! "set-bookmark!"
            "bookmarks"
            "cx name . list position"
            "Keep a place in the buffer's file under a name, at once, in the place of any of that name: the cursor's, or the position given after a list's name. Return #f, keeping nothing, if the buffer has no file. The line and column are kept, which edits made later do not move."
            "(lambda (cx) (set-bookmark! cx \"notes\"))")

(define (set-bookmark! cx name . options)
  (define list-name (%bookmark-list options))
  (define path (buffer-path cx))
  (cond
    [(not path) #f]
    [else
     (define position
       (if (or (null? options) (null? (cdr options)))
           (car (cdr (list-ref (selections cx) (primary-selection cx))))
           (car (cdr options))))
     (define line (line-at cx position))
     (define kept
       (list name
             path
             (number->string (+ line 1))
             (number->string (- position (line-start cx line)))))
     (%keep-bookmarks! (%project-state)
                       list-name
                       (cons kept (%bookmarks-but name list-name)))
     #t]))

(%document! "jump-to-bookmark!"
            "bookmarks"
            "cx name . list"
            "Show the file of the bookmark of a name, with the cursor at its place. Return #f, doing nothing, if there is no such bookmark or its file is gone."
            "(lambda (cx) (jump-to-bookmark! cx \"notes\"))")

(define (jump-to-bookmark! cx name . options)
  (define found (find-bookmark name (%bookmark-list options)))
  (cond
    [(not (and found (%file-there? (list-ref found 1)))) #f]
    [else
     (open-file! cx (list-ref found 1))
     (show-at-place! cx
                     (string->number (list-ref found 2))
                     (string->number (list-ref found 3)))
     #t]))

(%document! "delete-bookmark!"
            "bookmarks"
            "name . list"
            "Take away the bookmark of a name. Return #f if there was none."
            "(lambda () (delete-bookmark! \"notes\"))")

(define (delete-bookmark! name . options)
  (define list-name (%bookmark-list options))
  (cond
    [(not (find-bookmark name list-name)) #f]
    [else
     (%keep-bookmarks! (%project-state) list-name (%bookmarks-but name list-name))
     #t]))

;; Asks for one of the bookmarks, for a command to do something with.
(define (%ask-bookmark cx label command)
  (define kept (bookmarks))
  (if (null? kept)
      (message! cx "No bookmarks")
      (prompt! cx
               label
               command
               (map (lambda (one)
                      (list (car one) (string-append (list-ref one 1) ":" (list-ref one 2))))
                    kept))))

(define-command "bookmark-set" "bookmarks"
  "Keep the cursor's place in this file under a name, the file's own unless you type another, to come back to in this run of Vyne or a later one."
  "C-x r m C-g"
  (lambda (cx)
    (define name (prompt-answer cx))
    (define path (buffer-path cx))
    (cond
      [(not path) (message! cx "Only a place in a file can be kept")]
      [(not name)
       (prompt-text! cx "Set bookmark: " "bookmark-set" (car (reverse (split-many path "/"))))]
      [(equal? name "") (message! cx "A bookmark needs a name")]
      [else
       (set-bookmark! cx name)
       (message! cx (string-append "Bookmark " name " set"))])))
(bind-key "C-x r m" "bookmark-set")

(define-command "bookmark-jump" "bookmarks" "Go to the place of a bookmark." "C-x r b C-g"
  (lambda (cx)
    (define name (prompt-answer cx))
    (cond
      [(not name) (%ask-bookmark cx "Jump to bookmark: " "bookmark-jump")]
      [(jump-to-bookmark! cx name) #t]
      [(find-bookmark name) (message! cx "The file of that bookmark is gone")]
      [else (message! cx "No bookmark of that name")])))
(bind-key "C-x r b" "bookmark-jump")

(define-command "bookmark-delete" "bookmarks" "Take away a bookmark."
  "M-x b o o k m a r k - d e l e t e RET"
  (lambda (cx)
    (define name (prompt-answer cx))
    (cond
      [(not name) (%ask-bookmark cx "Delete bookmark: " "bookmark-delete")]
      [(delete-bookmark! name) (message! cx (string-append "Bookmark " name " deleted"))]
      [else (message! cx "No bookmark of that name")])))
