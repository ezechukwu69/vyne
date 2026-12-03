;; Places in files kept by name from one run of Vyne to the next, as Emacs keeps
;; bookmarks. Rust reads and writes the files, in the directory projects are kept in.

(define (%bookmark-list options)
  (if (null? options) "bookmarks" (car options)))

(%document! "bookmarks"
            "bookmarks"
            ". list"
            "Return the bookmarks kept, the one set last first, each a list of strings: its name, its file's or directory's path, a directory's ending with /, the line counted from one, the bytes into that line, and what the place is found again by, which for a file is the text that was about the line and for a directory the name that was on it. Another list than your own is named by letters, digits and -; Evil keeps its capital marks in \"evil-marks\"."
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

(%document! "set-bookmark!"
            "bookmarks"
            "cx name . list position"
            "Keep a place in the buffer's file under a name, at once, in the place of any of that name: the cursor's, or the position given after a list's name. In a directory listing, the file the cursor is on is kept. Return #f, keeping nothing, in a buffer of neither. The text about the line is kept too, so that jump-to-bookmark! finds the line again after others have come or gone above it."
            "(lambda (cx) (set-bookmark! cx \"notes\"))")

(define (set-bookmark! cx name . options)
  (define list-name (%bookmark-list options))
  (define listing (member (major-mode cx) (list "dired-mode" "wdired-mode")))
  (define path (if listing (buffer-name cx) (buffer-path cx)))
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
             (number->string (- position (line-start cx line)))
             (if listing (%dired-name-here cx) (%bookmark-context cx position))))
     (%change-bookmarks! (%project-state) list-name (list) (list kept))
     #t]))

(%document! "jump-to-bookmark!"
            "bookmarks"
            "cx name . list"
            "Show the file or directory of the bookmark of a name, with the cursor at its place. Return #f, doing nothing, if there is no such bookmark or what it is in is gone."
            "(lambda (cx) (jump-to-bookmark! cx \"notes\"))")

(define (jump-to-bookmark! cx name . options)
  (define found (find-bookmark name (%bookmark-list options)))
  (cond
    [(not (and found (%file-there? (list-ref found 1)))) #f]
    [(ends-with? (list-ref found 1) "/")
     (%dired-show-at! cx (list-ref found 1) (list-ref found 4))
     #t]
    [else
     (open-file! cx (list-ref found 1))
     (%show-bookmark! cx
                      (string->number (list-ref found 2))
                      (string->number (list-ref found 3))
                      (list-ref found 4))
     #t]))

(%document! "delete-bookmark!"
            "bookmarks"
            "name . list"
            "Take away the bookmark of a name. Return #f if there was none."
            "(lambda () (delete-bookmark! \"notes\"))")

(define (delete-bookmark! name . options)
  (%change-bookmarks! (%project-state) (%bookmark-list options) (list name) (list)))

(%document! "rename-bookmark!"
            "bookmarks"
            "old new . list"
            "Give the bookmark of a name another. Return #f, changing nothing, if there is none of the old name or one of the new."
            "(lambda () (rename-bookmark! \"notes\" \"journal\"))")

(define (rename-bookmark! old new . options)
  (%rename-bookmark! (%project-state) (%bookmark-list options) old new))

;; Runs what is added to bookmark-removed-hook, for a name no longer in a list, which
;; the two of these say while it runs.
(define %bookmark-removed (list "" ""))

(define (%bookmark-removed! cx list-name name)
  (set! %bookmark-removed (list list-name name))
  (run-hooks! cx "bookmark-removed-hook"))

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
  "Keep the cursor's place in this file or directory listing under a name, the file's own unless you type another, to come back to in this run of Vyne or a later one."
  "C-x r m C-g"
  (lambda (cx)
    (define name (prompt-answer cx))
    (define path
      (if (equal? (major-mode cx) "dired-mode") (buffer-name cx) (buffer-path cx)))
    (cond
      [(not path)
       (message! cx "Only a place in a file or a directory listing can be kept")]
      [(not name)
       (define parts
         (filter (lambda (part) (not (equal? part ""))) (split-many path "/")))
       (prompt-text! cx "Set bookmark: " "bookmark-set"
                     (if (null? parts) "/" (car (reverse parts))))]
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
      [(delete-bookmark! name)
       (%bookmark-removed! cx "bookmarks" name)
       (%bookmark-lists-again! cx)
       (message! cx (string-append "Bookmark " name " deleted"))]
      [else (message! cx "No bookmark of that name")])))

;; Gives a bookmark of a list the name entered, and says how that went.
(define (%bookmark-rename! cx list-name old new)
  (cond
    [(equal? new old) #f]
    [(equal? new "") (message! cx "A bookmark needs a name")]
    [(and (equal? list-name "evil-marks") (not (%bookmark-capital? new)))
     (message! cx "A mark kept between runs is a capital letter")]
    [(rename-bookmark! old new list-name)
     (%bookmark-removed! cx list-name old)
     ;; What was last under the new name is forgotten too.
     (%bookmark-removed! cx list-name new)
     (%bookmark-lists-again! cx)
     (message! cx (string-append old " renamed to " new))]
    [(find-bookmark new list-name)
     (message! cx (string-append "There is already one called " new))]
    [else (message! cx "No bookmark of that name")]))

;; Asks what to call a bookmark, its name now to be changed, for a command that is
;; then given these strings with the answer.
(define (%ask-new-name cx command data now)
  (prompt-text! cx "Rename to: " command now)
  (%prompt-keep! cx data))

(define (%bookmark-capital? name)
  (and (= (string-length name) 1)
       (not (equal? (string-downcase name) name))
       (equal? (string-upcase name) name)))

(define-command "bookmark-rename" "bookmarks" "Give a bookmark another name."
  "M-x b o o k m a r k - r e n a m e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define held (command-data cx))
    (cond
      [(not answer) (%ask-bookmark cx "Rename bookmark: " "bookmark-rename")]
      [(pair? held) (%bookmark-rename! cx "bookmarks" (car held) answer)]
      [(find-bookmark answer) (%ask-new-name cx "bookmark-rename" (list answer) answer)]
      [else (message! cx "No bookmark of that name")])))

;;; The list, to read and change.

(define-major-mode "bookmark-list-mode" "Bookmarks"
  "Show this buffer as a list of bookmarks."
  (list "*bookmarks*" "*evil-marks*"))

(font-lock! "bookmark-flagged" (list "mode" "bookmark-list-mode") "^D .*" 'error)

;; By buffer name, for each list shown: the list's name, the names on its lines in
;; order, and those flagged to be taken away.
(define %bookmark-shown (hash))

(define (%bookmark-buffer list-name) (string-append "*" list-name "*"))

(define %bookmark-heading
  "  RET open, o in another window, d flag, u unflag, x delete flagged, r rename, g read again, q quit")

(define (%bookmark-pad text width)
  (if (< (string-length text) width)
      (%bookmark-pad (string-append text " ") width)
      text))

;; Writes a list into its buffer, with the flags of the names that are still in it,
;; and each cursor on its line, or on the line given.
(define (%bookmark-draw! cx list-name flagged . line)
  (define kept (bookmarks list-name))
  (define names (map car kept))
  (define width
    (foldl (lambda (name widest) (max widest (string-length name))) 4 names))
  (define marked (filter (lambda (name) (member name names)) flagged))
  (define lines
    (map (lambda (one)
           (string-append
            (if (member (car one) marked) "D " "  ")
            (%bookmark-pad (car one) width)
            "  "
            (list-ref one 1)
            (if (ends-with? (list-ref one 1) "/")
                (string-append " " (list-ref one 4))
                (string-append ":" (list-ref one 2)))))
         kept))
  (define name (%bookmark-buffer list-name))
  (set! %bookmark-shown
        (hash-insert %bookmark-shown name (list list-name names marked)))
  (define text
    (string-join (cons %bookmark-heading (if (null? lines) (list "  None") lines)) "\n"))
  (if (null? line)
      (refresh-buffer-text! cx name text)
      (refresh-buffer-text-at! cx name text (car line))))

(define (%show-bookmark-list! cx list-name)
  (define name (%bookmark-buffer list-name))
  (define new (not (member name (buffer-names cx))))
  (%bookmark-draw! cx list-name (if new (list) (%bookmark-flags name)))
  (display-buffer cx name)
  ;; On the first bookmark, past the line that says the keys.
  (when new (show-at-line! cx 2)))

(define (%bookmark-flags name)
  (define shown (hash-try-get %bookmark-shown name))
  (if shown (list-ref shown 2) (list)))

;; Draws again each list there is a buffer of, after a change to one.
(define (%bookmark-lists-again! cx)
  (for-each (lambda (name)
              (when (member name (buffer-names cx))
                (%bookmark-draw! cx (car (hash-try-get %bookmark-shown name))
                                 (%bookmark-flags name))))
            (hash-keys->list %bookmark-shown)))

(define-command "bookmark-list" "bookmarks"
  "Show the bookmarks in a buffer, to go to one, rename it or take it away."
  "C-x r l"
  (lambda (cx) (%show-bookmark-list! cx "bookmarks")))
(bind-key "C-x r l" "bookmark-list")

;; Calls a procedure with the list the command's buffer shows, and the name on the
;; cursor's line and that line, or says that there is none.
(define (%bookmark-here cx procedure)
  (define shown (hash-try-get %bookmark-shown (buffer-name cx)))
  (define line
    (line-at cx (car (cdr (list-ref (selections cx) (primary-selection cx))))))
  (define names (if shown (list-ref shown 1) (list)))
  (if (and (> line 0) (<= line (length names)))
      (procedure (car shown) (list-ref names (- line 1)) line)
      (message! cx "No bookmark on this line")))

(define (%bookmark-open! cx other)
  (%bookmark-here cx
                  (lambda (list-name name line)
                    (when other (use-other-window! cx))
                    (unless (jump-to-bookmark! cx name list-name)
                      (message! cx "The file of that bookmark is gone")))))

(define-command "bookmark-list-open" "bookmarks"
  "Go to the place of the bookmark on this line of the list."
  "C-x r l RET"
  (lambda (cx) (%bookmark-open! cx #f)))

(define-command "bookmark-list-open-other-window" "bookmarks"
  "Show the place of the bookmark on this line in another window."
  "C-x r l o"
  (lambda (cx) (%bookmark-open! cx #t)))

;; Flags the bookmark on the line, or takes its flag away, and goes to the next line.
(define (%bookmark-flag! cx on)
  (%bookmark-here
   cx
   (lambda (list-name name line)
     (define others
       (filter (lambda (one) (not (equal? one name)))
               (%bookmark-flags (buffer-name cx))))
     (%bookmark-draw! cx list-name (if on (cons name others) others)
                      (min (+ line 1) (- (line-count cx) 1))))))

(define-command "bookmark-list-flag" "bookmarks"
  "Flag the bookmark on this line of the list to be taken away."
  "C-x r l d"
  (lambda (cx) (%bookmark-flag! cx #t)))

(define-command "bookmark-list-unflag" "bookmarks"
  "Take away the flag of the bookmark on this line of the list."
  "C-x r l u"
  (lambda (cx) (%bookmark-flag! cx #f)))

(define-command "bookmark-list-delete-flagged" "bookmarks"
  "Take away the bookmarks flagged in the list."
  "C-x r l x"
  (lambda (cx)
    (define shown (hash-try-get %bookmark-shown (buffer-name cx)))
    (define flagged (if shown (list-ref shown 2) (list)))
    (cond
      [(null? flagged) (message! cx "No bookmarks are flagged")]
      [else
       (define list-name (car shown))
       (for-each (lambda (name)
                   (delete-bookmark! name list-name)
                   (%bookmark-removed! cx list-name name))
                 flagged)
       (%bookmark-lists-again! cx)
       (message! cx
                 (string-append "Took away "
                                (number->string (length flagged))))])))

(define-command "bookmark-list-rename" "bookmarks"
  "Give the bookmark on this line of the list another name."
  "C-x r l r C-g"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define held (command-data cx))
    (if answer
        (%bookmark-rename! cx (car held) (cadr held) answer)
        (%bookmark-here
         cx
         (lambda (list-name name line)
           (%ask-new-name cx "bookmark-list-rename" (list list-name name) name))))))

(define-command "bookmark-list-refresh" "bookmarks" "Read the list of bookmarks again."
  "C-x r l g"
  (lambda (cx)
    (define shown (hash-try-get %bookmark-shown (buffer-name cx)))
    (if shown
        (%bookmark-draw! cx (car shown) (list-ref shown 2))
        (message! cx "Not a list of bookmarks"))))

(for-each
 (lambda (binding) (bind-key-in "bookmark-list-mode" (car binding) (cadr binding)))
 (list (list "RET" "bookmark-list-open")
       (list "f" "bookmark-list-open")
       (list "o" "bookmark-list-open-other-window")
       (list "d" "bookmark-list-flag")
       (list "u" "bookmark-list-unflag")
       (list "x" "bookmark-list-delete-flagged")
       (list "r" "bookmark-list-rename")
       (list "g" "bookmark-list-refresh")
       (list "q" "quit-window")))

(define-reload! "bookmark-list-mode" "bookmark-list-refresh")
