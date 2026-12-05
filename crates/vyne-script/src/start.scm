;; The start screen (M35): what Vyne shows when it opens with no file. Four tiles (Open
;; Board, open a file, open a project, start an agent) over the projects Vyne knows,
;; each of which opens as a project or as its board. A surface of ui.scm, so the window
;; and the terminal draw it alike; Rust keeps the list of projects (projects.scm) and
;; asks the window process for the Board window (board-open!). See
;; docs/features/start-screen.md.

(define %start-surface "*start*")
;; The most recent projects shown, which the digit keys reach.
(define %start-shown 9)

(define-setting 'start-screen #t)
(document-setting! 'start-screen
                   "Whether the start screen, with the recent projects, is shown when Vyne starts with no file to open.")

(define-major-mode "start-mode" "Start"
  "Show this buffer as the start screen."
  (list %start-surface))

(display-rule! 'start (list 'name %start-surface) (list 'this-window) #f #t)
(set-setting-for! (list 'mode 'start-mode) 'line-numbers 'off)

(define (%start-recent)
  ;; A project whose directory is gone, such as a test's, has nothing to open.
  (define all (filter %file-there? (known-projects)))
  (if (> (length all) %start-shown) (take all %start-shown) all))

;; How wide the cards of the start screen are, in columns.
(define %start-width 64)
;; The tiles' buttons are all of one width, their labels at the left, so they line up.
(define %start-label-width 40)

;; A label with blanks after it, to the width of the tiles.
(define (%start-pad label)
  (define room (max 0 (- %start-label-width (string-length label))))
  (string-append " " label (make-string room #\space)))

;; A tile: a button with a mark and a label, which a click or RET presses, and the keys
;; that do the same anywhere.
(define (%start-tile mark label key keys)
  (row (list 'gap 3)
       (ui-button (%start-pad (string-append mark "  " label)) 'key key 'on-activate "start-activate")
       (text (%start-keycaps keys))))

;; "C-x C-f" as one cap for each key, as the design has them.
(define (%start-keycaps keys)
  (apply append
         (map (lambda (key) (list (list (string-append " " key " ") "vc-keycap") (list " " "ui-text")))
              (split-many keys " "))))

;; The end of a path, cut at the left to at most `most` characters, so the row fits.
(define (%start-fit path most)
  (define size (string-length path))
  (if (<= size most) path (string-append "…" (substring path (- size (- most 1)) size))))

;; A row's columns beside its path: the number, the name and its arrow, the Board
;; button and the gaps, out of the card's width less its border and padding.
(define (%start-path-room name)
  (max 8 (- %start-width 4 1 (+ (string-length name) 2) 7 6)))

(define (%start-project-row number root)
  (define name (project-name root))
  (row (list 'gap 2)
       (text (number->string number) 'face 'ui-muted)
       (ui-link name root 'key (string-append "project:" root)
                'on-activate "start-activate")
       (text (%start-fit root (%start-path-room name)) 'face 'ui-muted)
       (ui-button "Board" 'key (string-append "board:" root) 'on-activate "start-activate")))

(define (%start-rows projects)
  (let loop ([rest projects] [n 1])
    (if (null? rest)
        (list)
        (cons (%start-project-row n (car rest)) (loop (cdr rest) (+ n 1))))))

(define (%start-card title . children)
  (framed (list 'border 'none 'width %start-width)
          (apply column (list 'gap 1) (cons (text title 'face 'ui-muted) children))))

(define-component "start-screen"
  (lambda (state)
    (define projects (hash-ref state 'projects))
    (column
     (list 'gap 1 'align 'center)
     (spacer 1)
     (text "Vyne" 'face 'ui-heading)
     (text "Files, terminals, agents and the Board, in one editor" 'face 'ui-muted)
     (framed (list 'border 'none 'width %start-width)
             (column (list 'gap 1)
                     (%start-tile "▦" "Open Board" "board" "C-c v")
                     (%start-tile "▤" "Open file" "file" "C-x C-f")
                     (%start-tile "▭" "Open project" "choose" "C-x p p")
                     (%start-tile "◉" "Start an agent" "agent" "C-c a s")))
     (if (null? projects)
         (%start-card "RECENT PROJECTS"
                      (text "None yet: open a file in a project and it is kept here." 'face 'ui-muted))
         (apply %start-card "RECENT PROJECTS" (%start-rows projects)))
     (framed (list 'border 'none 'width %start-width)
             (ui-toggle "Show this when Vyne opens with no file" (hash-ref state 'show) 'key "show"))))
  (lambda (state event)
    (cond
      [(equal? (ui-event-name event) "toggle")
       (define on (equal? (ui-event-value event) "true"))
       (set-setting! 'start-screen on)
       (hash-insert state 'show on)]
      [else state]))
  (hash 'projects (list) 'show #t))

(define (%start-state)
  (hash 'projects (%start-recent) 'show (setting 'start-screen)))

(define-command "start-screen" "start"
  "Show the start screen: Open Board, the files and projects to open, an agent to start, and the projects most recently used, each of which opens as a project or as its board."
  "C-c s"
  (lambda (cx)
    (ui-open! cx "start-screen" %start-surface)
    (ui-set-state! cx %start-surface (%start-state))))

(define-command "start-screen-close" "start"
  "Close the start screen."
  "M-x s t a r t - s c r e e n - c l o s e RET"
  (lambda (cx) (ui-close! cx %start-surface)))

(define (%start-open-project cx root)
  (open-file! cx root))

(define (%start-open-board cx root)
  (board-open! cx root))

;; A tile or a row, by what a click or RET on it says: a tile's name, or "project:" or
;; "board:" and a root.
(define-command "start-activate" "start"
  "Do what the button or the link of the start screen under the cursor says: open the Board window, ask for a file or a project, start an agent, or open a recent project or its board."
  "M-x s t a r t - a c t i v a t e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define key (if (and (pair? data) (pair? (cdr data))) (list-ref data 1) ""))
    (cond
      [(equal? key "board") (board-open! cx "")]
      [(equal? key "file") (run-command! cx "find-file")]
      [(equal? key "choose") (run-command! cx "project-switch-project")]
      [(equal? key "agent") (run-command! cx "agent-start")]
      [(starts-with? key "project:") (%start-open-project cx (substring key 8 (string-length key)))]
      [(starts-with? key "board:") (%start-open-board cx (substring key 6 (string-length key)))]
      [else (message! cx "Nothing here to do")])))

;; The Nth recent project, from one, as a project or as its board.
(define (%start-nth cx number then)
  (define shown (%start-recent))
  (if (and (>= number 1) (<= number (length shown)))
      (then cx (list-ref shown (- number 1)))
      (message! cx "No such project here")))

(define-command "board-open" "start"
  "Open the Vyne Board window, the same as running vyne board."
  "C-c v"
  (lambda (cx) (board-open! cx "")))

(for-each
 (lambda (n)
   (define digit (number->string n))
   (define-command (string-append "start-project-" digit) "start"
     (string-append "Open recent project number " digit " of the start screen.")
     (string-append "M-x s t a r t - p r o j e c t - " digit " RET")
     (lambda (cx) (%start-nth cx n %start-open-project)))
   (define-command (string-append "start-board-" digit) "start"
     (string-append "Open the board of recent project number " digit " of the start screen.")
     (string-append "M-x s t a r t - b o a r d - " digit " RET")
     (lambda (cx) (%start-nth cx n %start-open-board)))
   (bind-key-in "start-mode" digit (string-append "start-project-" digit))
   (bind-key-in "start-mode" (string-append "b " digit) (string-append "start-board-" digit)))
 (list 1 2 3 4 5 6 7 8 9))

(define-command "board-dock-board" "start"
  "Dock the Board's lanes below the text of the window, or take them away again."
  "C-c b b"
  (lambda (cx) (board-dock! cx "board")))

(define-command "board-dock-needs-you" "start"
  "Dock the cards that need you, with the answer box, below the text of the window, or take them away again."
  "C-c b n"
  (lambda (cx) (board-dock! cx "needs-you")))

(define-command "board-dock-knowledge" "start"
  "Dock what the agents have learned, searchable, below the text of the window, or take it away again."
  "C-c b k"
  (lambda (cx) (board-dock! cx "knowledge")))

(bind-key "C-c b b" "board-dock-board")
(bind-key "C-c b n" "board-dock-needs-you")
(bind-key "C-c b k" "board-dock-knowledge")
(bind-key "C-c v" "board-open")
(bind-key "C-c s" "start-screen")
(bind-key-in "start-mode" "q" "start-screen-close")

;; The window and the terminal run this when they begin a session with no file.
(define-command "start-screen-at-start" "start"
  "Show the start screen, if the setting start-screen is on and nothing is being edited. The window and the terminal run it when they are started with no file."
  "M-x s t a r t - s c r e e n - a t - s t a r t RET"
  (lambda (cx)
    (when (and (setting 'start-screen)
               (equal? (buffer-name cx) "*scratch*")
               (not (buffer-file cx (buffer-id cx "*scratch*"))))
      (run-command! cx "start-screen"))))

(define-key-row! %start-surface
  (list (list "TAB" "move") (list "RET" "press") (list "1–9" "open a project") (list "b 1–9" "its board") (list "q" "close")))
