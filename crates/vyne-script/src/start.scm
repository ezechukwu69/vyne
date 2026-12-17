;; The start screen (M35): what Vyne shows when it opens with no file. Four tiles (Open
;; Board, open a file, open a project, start an agent) over the projects Vyne knows,
;; each of which opens as a project or as its board. A surface of ui.scm, so the window
;; and the terminal draw it alike; Rust keeps the list of projects (projects.scm), and the
;; board is the buffer of its goals (board.scm). See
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
;; A tile: a flat row with an icon (a mark in a terminal) and a label, which a click or RET
;; presses, and the keys that do the same anywhere as caps at its right.
(define (%start-tile mark icon face label key keys)
  (ui-row-button label
            (list (list (string-append mark "  ") face icon) (list label "ui-text"))
            (ui-keycaps keys)
            'key key 'on-activate "start-activate"))

;; The end of a path, cut at the left to at most `most` characters, so the row fits.
(define (%start-fit path most)
  (define size (string-length path))
  (if (<= size most) path (string-append "…" (substring path (- size (- most 1)) size))))

;; The session of the last run is offered while the setting session-restore is ask and one is
;; kept (workspaces.scm). Its tile comes first, so that RET takes it.
(define (%start-restore? cx)
  (and (session-kept? cx) (member (setting 'session-restore) (list 'ask "ask")) #t))

;; The Board is off while it is under review (the `board` feature of vyne-cli): without it
;; nothing of it is shown or bound here.
(define %board? (board-available?))

;; A recent project: a flat row, the project's name and where it is at the left, and at the
;; right a control of its own, the keys that open its board.
(define (%start-project-row number root)
  (define whole (project-name root))
  ;; The name has a column of its own, so that the paths stand in one column; a longer one ends in …
  (define named 20)
  (define name (if (<= (string-length whole) (- named 2)) whole (string-append (substring whole 0 (- named 3)) "…")))
  ;; The columns left for the path beside the icon, the row's own edges and the board's control.
  (define room (max 2 (min 34 (- %start-width named (if %board? 26 6)))))
  (apply row (cons (list 'gap 1) (cons
       (ui-row-button whole
                 (list (list "▭  " "ui-muted" "directory")
                       (list name "ui-text")
                       (list (make-string (- named (string-length name)) #\space) "ui-text")
                       (list (%start-fit root room) "ui-muted"))
                 (list)
                 'key (string-append "project:" root) 'on-activate "start-activate")
       (if %board?
           (list (ui-row-button (string-append "Board of " whole)
                     (append (list (list "▦  " "ui-muted" "board") (list "board " "ui-muted")) (ui-keycaps (string-append "b " (number->string number))))
                     (list)
                     'fit #t 'key (string-append "board:" root) 'on-activate "start-activate"))
           (list))))))

(define (%start-rows projects)
  (let loop ([rest projects] [n 1])
    (if (null? rest)
        (list)
        (cons (%start-project-row n (car rest)) (loop (cdr rest) (+ n 1))))))

;; Not a column in the box: that is as wide as its longest row, and the rows take the width.
(define (%start-card title . children)
  (apply framed (list 'border 'none 'width %start-width 'gap 1)
         (cons (text title 'face 'ui-muted) children)))

(define-component "start-screen"
  (lambda (state)
    (define projects (hash-ref state 'projects))
    (column
     (list 'gap 1 'align 'center)
     (spacer 1)
     (framed (list 'border 'none 'width %start-width)
             (row (list 'gap 0)
                  (text (list (list "◆  " 'vc-title-mark 'logo)) 'rows 2)
                  (text "Vyne" 'face 'vc-title 'rows 2))
             (separator))
     (framed (list 'border 'none 'width %start-width)
             (apply column (cons (list 'gap 1)
                     (append (if (hash-ref state 'restore)
                                 (list (%start-tile "▢" "buffer" "success" "Restore last session" "restore" "C-x t R"))
                                 (list))
                             (if %board? (list (%start-tile "▦" "board" "accent" "Open Board" "board" "C-c v")) (list))
                             (list (%start-tile "▤" "file" "link" "Open file" "file" "C-x C-f")
                                   (%start-tile "▭" "directory" "warning" "Open project" "choose" "C-x p p")
                                   (%start-tile "◉" "agent" "accent" "Start an agent" "agent" "C-c a s"))))))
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
  (hash 'projects (list) 'show #t 'restore #f))

(define (%start-state cx)
  (hash 'projects (%start-recent) 'show (setting 'start-screen) 'restore (%start-restore? cx)))

(define-command "start-screen" "start"
  "Show the start screen: Open Board, the files and projects to open, an agent to start, and the projects most recently used, each of which opens as a project or as its board."
  "C-c s"
  (lambda (cx)
    (ui-open! cx "start-screen" %start-surface)
    (ui-set-state! cx %start-surface (%start-state cx))))

(define-command "start-screen-close" "start"
  "Close the start screen."
  "M-x s t a r t - s c r e e n - c l o s e RET"
  (lambda (cx) (ui-close! cx %start-surface)))

(define (%start-open-project cx root)
  (open-file! cx root))

;; A project's board is the list of goals (board.scm), every project's.
(define (%start-open-board cx root)
  (run-command! cx "board-goals"))

;; A tile or a row, by what a click or RET on it says: a tile's name, or "project:" or
;; "board:" and a root.
(define-command "start-activate" "start"
  "Do what the button or the link of the start screen under the cursor says: restore the last session, open the Board window, ask for a file or a project, start an agent, or open a recent project or its board."
  "M-x s t a r t - a c t i v a t e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define key (if (and (pair? data) (pair? (cdr data))) (list-ref data 1) ""))
    (cond
      [(equal? key "restore") (ui-close! cx %start-surface) (session-restore! cx)]
      [(equal? key "board") (run-command! cx "board-goals")]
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

(define (%board-off cx) (message! cx "The Board is off in this build"))

(define-command "board-open" "start"
  "Show the board's goals, the same as running vyne board: C-c b t does too."
  "M-x b o a r d - o p e n RET"
  (lambda (cx) (if %board? (run-command! cx "board-goals") (%board-off cx))))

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
     (lambda (cx) (if %board? (%start-nth cx n %start-open-board) (%board-off cx))))
   (bind-key-in "start-mode" digit (string-append "start-project-" digit))
   (bind-key-in "start-mode" (string-append "b " digit) (string-append "start-board-" digit)))
 (list 1 2 3 4 5 6 7 8 9))

(define-command "board-dock-board" "start"
  "Kept from the old Board, whose docked panels are gone: shows the board's goals, as board-open does."
  "M-x b o a r d - d o c k - b o a r d RET"
  (lambda (cx) (if %board? (run-command! cx "board-goals") (%board-off cx))))

(define-command "board-dock-needs-you" "start"
  "Kept from the old Board, whose docked panels are gone: shows the board's goals, as board-open does."
  "M-x b o a r d - d o c k - n e e d s - y o u RET"
  (lambda (cx) (if %board? (run-command! cx "board-goals") (%board-off cx))))

(define-command "board-dock-knowledge" "start"
  "Kept from the old Board, whose docked panels are gone: shows the board's goals, as board-open does."
  "M-x b o a r d - d o c k - k n o w l e d g e RET"
  (lambda (cx) (if %board? (run-command! cx "board-goals") (%board-off cx))))

(define-command "board-dock-deliverables" "start"
  "Kept from the old Board, whose docked panels are gone: shows the board's goals, as board-open does."
  "M-x b o a r d - d o c k - d e l i v e r a b l e s RET"
  (lambda (cx) (if %board? (run-command! cx "board-goals") (%board-off cx))))

(define-command "board-dock-settings" "start"
  "Kept from the old Board, whose docked panels are gone: shows the board's goals, as board-open does."
  "M-x b o a r d - d o c k - s e t t i n g s RET"
  (lambda (cx) (if %board? (run-command! cx "board-goals") (%board-off cx))))

;; The old Board's docked panels are gone (2026-12-17), so their keys are unbound: the new
;; board's buffers take `C-c b` (M56).
(bind-key "C-c v" "board-open")
(bind-key "C-c s" "start-screen")
(bind-key-in "start-mode" "b" "+boards")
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
  (append (list (list "TAB" "move") (list "RET" "press") (list "1–9" "open a project"))
          (if %board? (list (list "b 1–9" "its board")) (list))
          (list (list "q" "close"))))
