;; The status line, the tab line and the workspace bar. Segments are declared here and
;; kept by Rust, which draws them; what a procedure says is worked out beside typing and kept until it is
;; asked again, so that drawing never waits for it.

(%document! "define-status-segment!"
            "status"
            "name side priority . procedure"
            "Declare a segment of every window's status line, in the place of any of its name, or after those there are. The side is 'left or 'right. The priority is a number from 1 to 255: where there is too little room, the segment of the highest is shortened or left out first. A procedure is given a command's context and returns the text to show for that buffer, or #f to show nothing. The text is a string, or a list of spans, each a list of a string and, if it has a colour of its own, the name of a face. The whole segment is in the face status- and its name, such as status-project, if there is one. It is run beside typing, as the hook status-hook, when the text changes, when your window turns to another buffer, once you pause and when a task of yours ends, so what it said last stays until then. Without a procedure the segment reads what set-segment! gives it; \"badge\", \"buffer\", \"context\", \"position\", \"modes\", \"progress\" and \"encoding\" are written by Vyne while nothing else is."
            "(define-status-segment! \"lines\" 'right 5\n  (lambda (cx) (string-append (number->string (line-count cx)) \" lines\")))")

(define (define-status-segment! name side priority . procedure)
  (%define-segment! "define-status-segment!" "status" name side priority procedure))

(%document! "define-tab-segment!"
            "status"
            "name side priority . procedure"
            "Declare a segment of every tab line: before the tabs where the side is 'left, after them at the far end where it is 'right. It is otherwise as a segment of define-status-segment!, whose names it shares: declaring a name anew moves that segment here. The procedure is asked about the buffer a window shows."
            "(define-tab-segment! \"folder\" 'right 5\n  (lambda (cx) (default-directory cx)))")

(define (define-tab-segment! name side priority . procedure)
  (%define-segment! "define-tab-segment!" "tab" name side priority procedure))

(%document! "define-workspace-segment!"
            "status"
            "name side priority . procedure"
            "Declare a segment of the workspace bar: before the workspaces where the side is 'left, at the far end where it is 'right. It is otherwise as a segment of define-status-segment!, whose names it shares. The procedure is asked about the buffer of the window with the keyboard. While any such segment is declared, the bar is shown for one workspace too, unless the setting workspace-line is off."
            "(define-workspace-segment! \"count\" 'right 5\n  (lambda (cx) (number->string (line-count cx))))")

(define (define-workspace-segment! name side priority . procedure)
  (%define-segment! "define-workspace-segment!" "workspace" name side priority procedure))

(define (%define-segment! function line name side priority procedure)
  (define called (%name name))
  (define right
    (cond
      [(equal? (%name side) "right") #t]
      [(equal? (%name side) "left") #f]
      [else (error "a segment stands on the left or the right, not" side)]))
  (unless (or (null? procedure) (function? (car procedure)))
    (error (string-append function " needs a procedure for") name))
  (%declare-segment! called line right priority)
  (if (null? procedure)
      (remove-hook! "status-hook" called)
      (add-hook! "status-hook" called
                 (lambda (cx)
                   (set-segment! cx called (%segment-text called (car procedure) cx))))))

;; Whether it is text in faces: a list of spans, each a list of a string and perhaps a face.
(define (%spans? said)
  (and (pair? said)
       (null? (filter (lambda (span)
                        (not (and (pair? span) (string? (car span))
                                  (or (null? (cdr span))
                                      (and (null? (cddr span))
                                           (or (symbol? (cadr span)) (string? (cadr span))))))))
                      said))))

;; What a segment's procedure says. One that fails says so on the line, and leaves the
;; others their turn.
(define (%segment-text name procedure cx)
  (with-handler (lambda (failure) (string-append name ": failed"))
                (let ([said (procedure cx)])
                  (cond
                    [(or (string? said) (%spans? said)) said]
                    [(not said) ""]
                    [else (string-append name ": not text")]))))

(%document! "remove-status-segment!"
            "status"
            "name"
            "Take the segment of a name off whichever line it is on: the status line, the tab line or the workspace bar. If there is none, nothing happens."
            "(remove-status-segment! \"project\")")

(define (remove-status-segment! name)
  (%remove-segment! (%name name))
  (remove-hook! "status-hook" (%name name)))

(%document! "define-tab-label!"
            "status"
            "procedure"
            "Say what tabs read. The procedure is given a command's context and returns the label of that buffer's tab, or #f for the usual one: the buffer's name, with directories where two files share a name. It is run as a status line segment's procedure is, so a tab reads the usual label until its buffer has been looked at, and the segment name \"tab-label\" is taken. A procedure that returns #f for every buffer gives the usual labels back."
            "(define-tab-label!\n  (lambda (cx) (and (buffer-path cx) (string-append \"· \" (buffer-name cx)))))")

(define (define-tab-label! procedure)
  (unless (function? procedure)
    (error "define-tab-label! needs a procedure"))
  (add-hook! "status-hook" "tab-label"
             (lambda (cx)
               (set-segment! cx "tab-label" (%segment-text "tab-label" procedure cx)))))

;; The nano style's badge: RW, RO or ** for unsaved changes. Vyne writes it, as it does the
;; context below.
(define-status-segment! "badge" 'left 1)
(%segment-only! "badge" "nano")
;; Reads the editing-state setting, which Evil sets for its states' modes.
(define-status-segment! "state" 'left 1)
(define-status-segment! "buffer" 'left 1)
;; The nano style's "(Rust, #main)": the major mode and the Git branch.
(define-status-segment! "context" 'left 4)
(%segment-only! "context" "nano")
(define-status-segment! "project" 'left 4
  (lambda (cx)
    (define root (current-project cx))
    (and root (project-name root))))
(%segment-only! "project" "classic")
(define-status-segment! "position" 'right 2)
(define-status-segment! "diagnostics" 'right 3
  (lambda (cx)
    (define (counted severity sign)
      (define found
        (length (filter (lambda (one) (equal? (list-ref one 2) severity)) (diagnostics cx))))
      (if (= found 0) #f (list (string-append sign " " (number->string found)) severity)))
    (define errors (counted "error" "✖"))
    (define warnings (counted "warning" "▲"))
    (cond
      [(and errors warnings) (list errors (list "  ") warnings)]
      [(or errors warnings) (list (or errors warnings))]
      [else #f])))
(define-status-segment! "modes" 'right 6)
(%segment-only! "modes" "classic")
(define-status-segment! "server" 'right 7
  (lambda (cx)
    (define names (buffer-language-servers cx))
    (cond
      [(null? names) #f]
      [(null? (cdr names)) (car names)]
      [else (string-append (car names) " +" (number->string (length (cdr names))))])))
(%segment-only! "server" "classic")
(define-status-segment! "tasks" 'right 7
  (lambda (cx)
    (define tasks (running-tasks))
    (cond
      [(null? tasks) #f]
      [(null? (cdr tasks)) (string-append (car (cdr (car tasks))) "…")]
      [else (string-append (number->string (length tasks)) " tasks…")])))
(define-status-segment! "progress" 'right 9)
(define-status-segment! "encoding" 'right 8)
(%segment-only! "encoding" "classic")

;;; The row of keys at the foot of the frame (set-key-row!), for views that have no mode
;;; of their own to set it: each is found by its buffer's name or a test of the buffer.

(define %key-rows (list))

(%document! "define-key-row!"
            "status"
            "which keys"
            "Give the buffers which picks out a row of keys at the foot of the frame, set when you come to one: which is a buffer's name or a procedure of a command's context. Each of keys is a list of a key as typed and what it does. A later row for the same which takes the place of the first."
            "(define-key-row! \"*notes*\" (list (list \"RET\" \"open\") (list \"q\" \"leave\")))")

(define (define-key-row! which keys)
  (set! %key-rows (append (filter (lambda (row) (not (equal? (car row) which))) %key-rows)
                          (list (list which keys)))))

(define (%key-row-matches? cx which)
  (if (procedure? which) (which cx) (equal? (buffer-name cx) which)))

(define (%key-row-set! cx)
  (define found (filter (lambda (row) (%key-row-matches? cx (car row))) %key-rows))
  (when (pair? found) (set-key-row! cx (cadr (car found)))))

(add-hook! "buffer-switched-hook" "key-row" %key-row-set!)

(define-key-row! (lambda (cx) (member (buffer-name cx) %terminal-names))
  (list (list "C-]" "editor key next") (list "C-] [" "copy mode") (list "C-] C-y" "paste") (list "C-] k" "end process")))

(define-key-row! %remote-surface
  (list (list "TAB" "next") (list "RET" "press") (list "C-c C-s" "save") (list "C-c C-c" "save and connect")
        (list "C-c C-d" "remove") (list "C-g" "close")))
