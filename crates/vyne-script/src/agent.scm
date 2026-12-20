;; The agent panel (M41): an ACP agent's transcript, the plan it follows, the edits and
;; commands it asks to make (approved per hunk and per command), a picker to start one and
;; an overview of the sessions. Rust (vyne-acp, acp.rs) speaks the protocol, keeps each
;; session and writes nothing before it is accepted; this is the view, made of the elements
;; of ui.scm, so it is the same in the window and in the terminal. See docs/features/agent.md.
;;
;; The rows of (acp-snapshot session), by their first cell:
;;   meta   version agent state title revision session-id prompts stop-reason why cwd name
;;   msg    role id text            note  text
;;   tool   id title kind status locations output input cancellable
;;   change tool-id path operation patch
;;   plan   content status          ask   id title detail kind whole-only can-always
;;   hunk   ask file hunk path state old new
;;   config id name current category   choice id value name   auth id name

(define %agent-panel "*agent*")
(define %agent-list "*agents*")
(define %agent-picker "*agent-start*")
(define %agent-seconds 1)
;; Beside the code, as the design draws it, not in place of it.
(display-rule! 'agent-panel (list 'name %agent-panel) (list 'panel-right) (list 'columns 60) #t)
;; The picker is docked beside the code.
(display-rule! 'agent-picker (list 'name %agent-picker) (list 'panel-right) (list 'columns 96) #t)
;; Accepted edits waiting to be put in a buffer, by path: lists of (session write).
(define %agent-writes (hash))
;; By session, the turns that wrote something, newest first: (turn agent open-files other-files).
(define %agent-turns (hash))
(define %agent-undoing 0)
;; By session, files with unsaved changes that a v2 agent changed on disk: ask first.
(define %agent-stale (hash))

(define (%agent-turns-of sid) (or (hash-try-get %agent-turns sid) (list)))
(define (%agent-stale-of sid) (or (hash-try-get %agent-stale sid) (list)))

;; Counts a write that was put in a buffer (slot 2) or in a file no buffer holds (slot 3).
(define (%agent-count! sid turn name slot)
  (define turns (%agent-turns-of sid))
  (define same (and (pair? turns) (= (car (car turns)) turn)))
  (define old (if same (car turns) (list turn name 0 0)))
  (define new (list turn name
                    (+ (list-ref old 2) (if (= slot 2) 1 0))
                    (+ (list-ref old 3) (if (= slot 3) 1 0))))
  (set! %agent-turns (hash-insert %agent-turns sid (cons new (if same (cdr turns) turns)))))

;; A number of this session's turn, apart from every other session's.
(define (%agent-group sid turn) (+ (* sid 1000000) turn))

(define (%agent-of kind rows) (filter (lambda (r) (equal? (car r) kind)) rows))
(define (%agent-meta rows) (car rows))
(define (%agent-cell row n) (list-ref row n))
(define (%agent-say cx failure) (message! cx (to-string failure)))

;; The first n lines of a text, with a mark where more were left out.
(define (%agent-head text n)
  (define lines (split-many (trim text) "\n"))
  (if (> (length lines) n)
      (string-append (string-join (take lines n) "\n") "\n...")
      (string-join lines "\n")))

(define (%agent-lines mark text)
  (if (equal? text "")
      (list)
      (map (lambda (line) (string-append mark line))
           ;; A last line ends in a newline, which is no line of its own.
           (take-upto (split-many (if (ends-with? text "\n") (substring text 0 (- (string-length text) 1)) text) "\n") 12))))

(define (take-upto items n) (if (> (length items) n) (take items n) items))

(define (%agent-chip word)
  (cond
    [(equal? word "running") "● running"]
    [(equal? word "needs-you") "⏸ needs you"]
    [(equal? word "idle") "○ idle"]
    [(equal? word "ended") "✕ ended"]
    [else "… starting"]))

(define (%agent-tool-mark status)
  (cond
    [(member status (list "completed" "done")) "✓"]
    [(equal? status "failed") "✗"]
    [(equal? status "cancelled") "–"]
    [(member status (list "in_progress" "running")) "◐"]
    [else "○"]))

;; The state a surface starts in for a session.
(define (%agent-fresh sid)
  (hash 'sid sid 'rows (list) 'rev -1 'draft "" 'note "" 'full #f 'tail 40 'stale (%agent-stale-of sid)
        'mentions (list) 'folded (list) 'opened (list) 'lines (list) 'menu #f 'pause #f))

(define (%agent-refresh state)
  (define sid (hash-ref state 'sid))
  (define rows
    (with-handler
     (lambda (failure) (to-string failure))
     (acp-snapshot sid)))
  (if (string? rows)
      (hash-insert (hash-insert state 'rows (list)) 'note rows)
      (hash-insert (hash-insert state 'rows rows) 'rev (string->number (%agent-cell (car rows) 5)))))

;;; The view.

(define (%agent-count-to-from from to)
  (let loop ([i from] [acc (list)]) (if (>= i to) (reverse acc) (loop (+ i 1) (cons i acc)))))

(define (%agent-count-to n)
  (let loop ([i 0] [acc (list)]) (if (>= i n) (reverse acc) (loop (+ i 1) (cons i acc)))))

(define (%agent-turn-state rows) (%agent-cell (%agent-meta rows) 3))

;; Whether p and e act with nothing typed: while a plan runs, as the panel's design shows them.
(define (%agent-quick? state rows)
  (and (equal? (hash-ref state 'draft) "")
       (null? (hash-ref state 'lines))
       (null? (%agent-of "ask" rows))
       (equal? (%agent-turn-state rows) "running")
       (pair? (filter (lambda (s) (equal? (%agent-cell s 2) "in_progress")) (%agent-of "plan" rows)))))

;; What the step running now is doing, from the step of the tool that has not ended.
(define (%agent-step-doing rows)
  (define going (filter (lambda (t) (member (%agent-cell t 4) (list "running" "pending"))) (%agent-of "tool" rows)))
  (if (null? going)
      ""
      (let ([t (car (reverse going))])
        (string-append (cond [(equal? (%agent-cell t 3) "edit") "editing "]
                             [(equal? (%agent-cell t 3) "execute") "running "]
                             [(equal? (%agent-cell t 3) "read") "reading "]
                             [else ""])
                       (%agent-cut (%agent-tool-target rows t) 40)))))

(define (%agent-last-said rows)
  (define said (filter (lambda (r) (and (equal? (car r) "msg") (equal? (%agent-cell r 1) "agent"))) rows))
  (if (null? said) "" (%agent-head (%agent-cell (car (reverse said)) 3) 2)))

(define (%agent-plan-view state rows)
  (define steps (%agent-of "plan" rows))
  (define (counted status) (length (filter (lambda (s) (equal? (%agent-cell s 2) status)) steps)))
  (define done (counted "completed"))
  (define going (counted "in_progress"))
  (define quick (%agent-quick? state rows))
  (define doing (%agent-step-doing rows))
  (define said (%agent-last-said rows))
  (if (null? steps)
      (spacer 0)
      (column
       (row (list 'gap 2)
            (text "Plan" 'face 'ui-heading)
            (text (string-append (number->string done) " done · " (number->string going) " in progress · "
                                 (number->string (- (length steps) done going)) " to go")
                  'face 'ui-muted))
       (ui-progress (quotient (* 100 done) (length steps)) 'label "Plan progress")
       (apply column
              (map (lambda (s)
                     (define now (equal? (%agent-cell s 2) "in_progress"))
                     (row (list 'gap 1)
                          (text (list (list (string-append (%agent-tool-mark (%agent-cell s 2)) " ")
                                            (if (equal? (%agent-cell s 2) "completed") "success" "ui-muted"))
                                      (list (%agent-cell s 1) (if now "ui-heading" "ui-text"))))
                          (ui-fill)
                          (if (and now (not (equal? doing "")))
                              (text doing 'face 'ui-link)
                              (spacer 0))))
                   steps))
       (if (and (> going 0) (not (equal? said "")))
           (framed (list 'border 'rounded)
                   (text "NOW" 'face 'ui-muted)
                   (text (string-join (split-many said "\n") " ") 'wrap #t)
                   (if (null? (%agent-of "ask" rows))
                       (text "Nothing here needs your approval." 'face 'ui-muted)
                       (spacer 0)))
           (spacer 0))
       ;; A row of buttons that goes on to a second line keeps a gap between the lines.
       (column (list 'gap 1)
         (row (list 'gap 1)
              (%agent-button "C-c C-k" "Stop" "stop")
              (%agent-button (if quick "p" "C-c a p") (if (hash-ref state 'pause) "Stop pausing" (if quick "Pause after this step" "Pause after step")) "pause")
              (if quick (%agent-button "e" "Edit plan" "editplan") (spacer 0)))
         (if quick (spacer 0) (%agent-button "C-c a e" "Edit plan" "editplan"))
         (text "Stop interrupts this turn. Edits already accepted stay; proposed ones are dropped." 'face 'ui-muted 'wrap #t)))))

;; Keys as the design draws them: a cap, then what it does.
(define (%agent-keys items)
  (text (apply append
               (map (lambda (k) (list (list (string-append " " (car k) " ") "key")
                                      (list (string-append " " (cadr k) "   ") "ui-muted")))
                    items))))

;; The agent as Vyne knows it ("OpenCode"); the meta row's agent is its own name and version.
(define (%agent-name rows) (%agent-cell (%agent-meta rows) 11))

;; The model the session runs, by its name, or "" if the agent does not say.
(define (%agent-model rows)
  (define options (filter (lambda (o) (equal? (%agent-cell o 4) "model")) (%agent-of "config" rows)))
  (define chosen
    (if (null? options)
        (list)
        (filter (lambda (c) (and (equal? (%agent-cell c 1) (%agent-cell (car options) 1))
                                 (equal? (%agent-cell c 2) (%agent-cell (car options) 3))))
                (%agent-of "choice" rows))))
  (if (null? chosen) "" (%agent-cell (car chosen) 3)))

(define (%agent-state-label word)
  (cond [(equal? word "running") "⟳ working"]
        [(equal? word "needs-you") "⏸ waiting for you"]
        [(equal? word "idle") "○ idle"]
        [(equal? word "ended") "✖ ended"]
        [else "… starting"]))

(define (%agent-state-chip word)
  (cond [(equal? word "needs-you") "chip-warning"]
        [(equal? word "running") "chip-info"]
        [(equal? word "ended") "chip-error"]
        [else "chip-muted"]))

(define (%agent-chip-face word)
  (cond
    [(equal? word "needs-you") 'warning]
    [(equal? word "running") 'info]
    [(equal? word "ended") 'error]
    [else 'ui-muted]))

(define (%agent-status-face status)
  (cond
    [(member status (list "completed" "done")) "success"]
    [(equal? status "failed") "error"]
    [(member status (list "in_progress" "running")) "info"]
    [else "ui-muted"]))

(define (%agent-entry-view entry rows state)
  (define kind (car entry))
  (define name (string-upcase (%agent-name rows)))
  (cond
    [(equal? kind "msg")
     (define role (%agent-cell entry 1))
     (column (spacer 1)
             (text (cond [(equal? role "you") "YOU"]
                         [(equal? role "thought") (string-append name " THINKING")]
                         [else name])
                   'face 'ui-muted)
             (text (%agent-cell entry 3)
                   'face (if (equal? role "thought") 'ui-muted 'ui-text) 'wrap #t))]
    [(equal? kind "note") (text (%agent-cell entry 1) 'face 'ui-muted 'wrap #t)]
    [(equal? kind "tool") (%agent-tool-view entry rows state)]
    [else (spacer 0)]))


;;; Tool steps: one line each, as the design draws them, folded or open with TAB.

(define (%agent-cut text n)
  (if (> (string-length text) n) (string-append (substring text 0 (- n 1)) "…") text))

(define (%agent-path-short rows path)
  (define cwd (%agent-cell (%agent-meta rows) 10))
  (define base (string-append cwd "/"))
  (if (and (not (equal? cwd "")) (starts-with? path base))
      (substring path (string-length base) (string-length path))
      path))

(define (%agent-tool-verb kind)
  (cond [(equal? kind "execute") "run"] [(equal? kind "") "step"] [else kind]))

(define (%agent-tool-target rows entry)
  (define where (%agent-cell entry 5))
  (define title (%agent-cell entry 2))
  (cond [(and (equal? (%agent-cell entry 3) "execute") (or (starts-with? title "Run ") (starts-with? title "run ")))
         (substring title 4 (string-length title))]
        [(or (equal? where "") (equal? (%agent-cell entry 3) "execute")) title]
        [else (%agent-path-short rows where)]))

(define (%agent-tool-changes entry rows)
  (filter (lambda (c) (and (equal? (car c) "change") (equal? (%agent-cell c 1) (%agent-cell entry 1)))) rows))

(define (%agent-ask-hunks ask rows)
  (filter (lambda (h) (and (equal? (car h) "hunk") (equal? (%agent-cell h 1) (%agent-cell ask 1)))) rows))

(define (%agent-splittable ask rows)
  (filter (lambda (h) (not (equal? (%agent-cell h 5) "whole"))) (%agent-ask-hunks ask rows)))

;; The question the agent asks about this step's edit, if it does: its hunks name a file the step changes.
(define (%agent-tool-ask entry rows)
  (define paths (map (lambda (c) (%agent-cell c 2)) (%agent-tool-changes entry rows)))
  (define found
    (if (null? paths)
        (list)
        (filter (lambda (a)
                  (pair? (filter (lambda (h) (member (%agent-cell h 4) paths)) (%agent-ask-hunks a rows))))
                (%agent-of "ask" rows))))
  (if (null? found) #f (car found)))

;; The asks drawn inside their step: an edit of one hunk, as the panel's design has it.
(define (%agent-inline-asks rows)
  (filter (lambda (a) a)
          (map (lambda (t)
                 (define a (%agent-tool-ask t rows))
                 (and a (= 1 (length (%agent-splittable a rows))) a))
               (%agent-of "tool" rows))))

(define (%agent-tool-shut? state rows entry)
  (define id (%agent-cell entry 1))
  (define status (%agent-cell entry 4))
  (cond [(member id (hash-ref state 'opened)) #f]
        [(member id (hash-ref state 'folded)) #t]
        [(%agent-tool-ask entry rows) #f]
        [else (and (member status (list "done" "cancelled" "pending")) #t)]))

(define (%agent-set-shut state id shut)
  (hash-insert (hash-insert state 'folded (if shut (cons id (hash-ref state 'folded)) (filter (lambda (i) (not (equal? i id))) (hash-ref state 'folded))))
               'opened (if shut (filter (lambda (i) (not (equal? i id))) (hash-ref state 'opened)) (cons id (hash-ref state 'opened)))))

(define (%agent-tool-ids rows) (map (lambda (r) (%agent-cell r 1)) (%agent-of "tool" rows)))

(define (%agent-tool-chip entry rows ask)
  (define status (%agent-cell entry 4))
  (define n (if ask (length (%agent-splittable ask rows)) 0))
  (cond
    [ask (list (string-append "◌ proposed" (if (> n 0) (string-append " · " (number->string n) (if (= n 1) " hunk" " hunks")) "")) "success")]
    [(equal? status "done") (if (equal? (%agent-cell entry 3) "edit") (list "✓ applied" "success") (list "✓" "success"))]
    [(equal? status "failed") (list "✖ failed" "error")]
    [(equal? status "cancelled") (list "– cancelled" "ui-muted")]
    [(equal? status "running") (list "◐ running" "info")]
    [(pair? (filter (lambda (a) (equal? (%agent-cell a 2) (%agent-cell entry 2))) (%agent-of "ask" rows))) (list "⏸ waiting for you" "chip-warning")]
    [else (list "○ queued" "ui-muted")]))

(define (%agent-inline-hunk h)
  (define key (string-append (%agent-cell h 1) ":" (%agent-cell h 2) ":" (%agent-cell h 3)))
  (framed (list 'border 'rounded 'face 'success)
          (apply column
                 (append (map (lambda (l) (text l 'face 'diff-removed)) (%agent-lines "- " (%agent-cell h 6)))
                         (map (lambda (l) (text l 'face 'diff-added)) (%agent-lines "+ " (%agent-cell h 7)))))
          (row (list 'gap 1)
               (%agent-button "y" "accept" (string-append "accept:" key) 'focus #t)
               (%agent-button "n" "reject" (string-append "reject:" key))
               (%agent-button "d" "full diff" "full"))))

(define (%agent-tool-view entry rows state)
  (define id (%agent-cell entry 1))
  (define status (%agent-cell entry 4))
  (define ask (%agent-tool-ask entry rows))
  (define shut (%agent-tool-shut? state rows entry))
  (define chip (%agent-tool-chip entry rows ask))
  (define detail
    (if (and (equal? status "done") (not (equal? (%agent-cell entry 3) "edit")) (not (equal? (%agent-cell entry 6) "")))
        (%agent-cut (car (split-many (trim (%agent-cell entry 6)) "\n")) 28)
        ""))
  (define verb (%agent-tool-verb (%agent-cell entry 3)))
  (define target (%agent-tool-target rows entry))
  (define undecided (if ask (filter (lambda (h) (equal? (%agent-cell h 5) "undecided")) (%agent-splittable ask rows)) (list)))
  (column
   (ui-row-button (string-append verb " " target)
             (list (list (if shut "▸ " "▾ ") "ui-muted")
                   (list verb "ui-link")
                   (list (string-append " " target) (if (equal? status "cancelled") "ui-muted" "ui-text")))
             (list (list (string-append "  " (if (equal? detail "") "" (string-append detail "  "))) "ui-muted")
                   (list (car chip) (cadr chip)))
             'key (string-append "fold:" id))
   (if shut
       (spacer 0)
       (column
        (if (equal? (%agent-cell entry 6) "")
            (spacer 0)
            (text (if (hash-ref state 'full) (%agent-cell entry 6) (%agent-head (%agent-cell entry 6) 3)) 'face 'ui-muted 'wrap #t))
        (if (and (equal? (%agent-cell entry 8) "yes") (equal? status "running"))
            (ui-button "Cancel" 'key (string-append "cancel-tool:" id))
            (spacer 0))
        (if (and ask (member ask (%agent-inline-asks rows)) (pair? undecided))
            (%agent-inline-hunk (car undecided))
            (apply column
                   (map (lambda (c) (text (string-append "  " (%agent-cell c 3) " " (%agent-cell c 2)) 'face 'ui-muted))
                        (%agent-tool-changes entry rows))))))))

(define (%agent-hunk-mark state)
  (cond
    [(equal? state "accepted") (list "✓ accepted" "success")]
    [(equal? state "rejected") (list "✗ rejected" "error")]
    [else (list "◌ proposed" "success")]))

(define (%agent-hunk-view h n total first)
  (define key (string-append (%agent-cell h 1) ":" (%agent-cell h 2) ":" (%agent-cell h 3)))
  (define state (%agent-cell h 5))
  (define mark (%agent-hunk-mark state))
  (framed (list 'border 'line)
   (text (list (list (string-append "▾ hunk " (number->string n) " of " (number->string total)
                                    (if (equal? (%agent-cell h 8) "") "" (string-append " · line " (%agent-cell h 8))) "  ")
                     "ui-text")
               mark))
   (apply column
          (append (map (lambda (l) (text l 'face 'diff-removed)) (%agent-lines "- " (%agent-cell h 6)))
                  (map (lambda (l) (text l 'face 'diff-added)) (%agent-lines "+ " (%agent-cell h 7)))))
   (if (equal? state "undecided")
       (row (list 'gap 1)
            (%agent-button "y" "accept hunk" (string-append "accept:" key) 'focus first)
            (%agent-button "n" "reject hunk" (string-append "reject:" key)))
       (spacer 0))))

;; What a button's key cap and word are, with the colour of its border.
(define (%agent-button cap word key . options)
  (apply ui-button word 'cap cap 'key key options))

;; A command asked for: the box with it, where it would run, and that it may change files
;; (every command may: nothing sandboxes it).
(define (%agent-command-view ask id)
  (define command (%agent-cell ask 7))
  (define first (car (split-many command " ")))
  (framed (list 'border 'rounded 'face 'warning)
          (row (list 'gap 1)
               (text (list (list "run " "info") (list "shell command" "ui-heading")))
               (ui-fill)
               (text " ▲ changes files " 'face 'chip-warning))
          (framed (list 'border 'line)
                  (text (list (list "$ " "success") (list command "ui-text")) 'wrap #t))
          (text (list (list "in " "ui-muted") (list (%agent-cell ask 8) "ui-text")) 'wrap #t)
          (spacer 1)
          (row (list 'gap 1)
               (%agent-button "y" "Allow once" (string-append "once:" id) 'focus #t 'face 'success)
               (if (equal? (%agent-cell ask 6) "yes")
                   (%agent-button "a" (string-append "Always allow in " (%agent-folder-name (%agent-cell ask 8))) (string-append "always:" id))
                   (spacer 0))
               (%agent-button "n" "Deny" (string-append "deny:" id) 'face 'error))
          (if (equal? (%agent-cell ask 6) "yes")
              (text (string-append "“Always allow” covers " first " in this project. The agent keeps that rule; take it back in the agent's own settings.")
                    'face 'ui-muted 'wrap #t)
              (spacer 0))))

(define (%agent-ask-view ask rows)
  (define id (%agent-cell ask 1))
  (define hunks (filter (lambda (h) (and (equal? (car h) "hunk") (equal? (%agent-cell h 1) id))) rows))
  (define splittable (filter (lambda (h) (not (equal? (%agent-cell h 5) "whole"))) hunks))
  (define undecided (filter (lambda (h) (equal? (%agent-cell h 5) "undecided")) splittable))
  ;; The first undecided hunk has the keyboard, so y and n act on it.
  (define first (if (null? undecided) #f (car undecided)))
  (define command? (and (null? splittable) (null? hunks) (not (equal? (%agent-cell ask 7) ""))))
  (set! %agent-asker (%agent-name rows))
  (column
   (text (string-append (string-upcase (%agent-name rows))
                        (cond [command? " wants to run a command"]
                              [(pair? hunks) " wants to edit a file"]
                              [else " is waiting for you"]))
         'face 'ui-muted)
   (if command? (%agent-command-view ask id) (%agent-ask-frame ask id hunks splittable undecided first))))

;; A question that is not about a command: its title, what it says and the hunks of an edit.
(define %agent-asker "the agent")
(define (%agent-name-of-ask) %agent-asker)

(define (%agent-ask-frame ask id hunks splittable undecided first)
   ;; The title is a wrapped line inside: a frame's own title is one line and a long path ran over its border.
   (framed (list 'border 'rounded)
           (if (null? splittable)
               (text (%agent-cell ask 2) 'face 'ui-heading 'wrap #t)
               (row (list 'gap 1)
                    (text (list (list "edit " "info") (list (%agent-cell (car splittable) 4) "ui-heading")))
                    (ui-fill)
                    (text (string-append (number->string (length splittable)) (if (= 1 (length splittable)) " hunk" " hunks")) 'face 'ui-muted)))
           (if (equal? (%agent-cell ask 3) "")
               (spacer 0)
               (text (%agent-head (%agent-cell ask 3) 6) 'face 'diff-heading 'wrap #t))
           (if (equal? (%agent-cell ask 5) "yes")
               (text "This agent changes files itself: you can allow or refuse its whole edit, not hunk by hunk."
                     'face 'ui-muted 'wrap #t)
               (spacer 0))
           (apply column (list 'gap 1)
                  (map (lambda (h n) (%agent-hunk-view h (+ n 1) (length splittable) (eq? h first)))
                       splittable (%agent-count-to (length splittable))))
           (if (null? splittable)
               (row (list 'gap 1)
                    (%agent-button "y" "Allow once" (string-append "once:" id) 'focus #t 'face 'success)
                    (if (equal? (%agent-cell ask 6) "yes")
                        (%agent-button "a" "Always allow" (string-append "always:" id))
                        (spacer 0))
                    (%agent-button "n" "Deny" (string-append "deny:" id) 'face 'error))
               (row (list 'gap 1)
                    (%agent-button "A" "Accept all" (string-append "acceptall:" id) 'focus (not first))
                    (%agent-button "R" "Reject all" (string-append "rejectall:" id))
                    (%agent-button "d" "Full diff" "full")))
           (if (null? hunks)
               (spacer 0)
               (text (string-append "Nothing is written to disk until you accept. Rejecting tells " (%agent-name-of-ask) " you said no.") 'face 'ui-muted 'wrap #t))))

(define (%agent-config-view option rows)
  (define id (%agent-cell option 1))
  (define choices (filter (lambda (c) (and (equal? (car c) "choice") (equal? (%agent-cell c 1) id))) rows))
  (define current
    (let loop ([cs choices] [n 0])
      (cond [(null? cs) 0]
            [(equal? (%agent-cell (car cs) 2) (%agent-cell option 3)) n]
            [else (loop (cdr cs) (+ n 1))])))
  (if (null? choices)
      (spacer 0)
      (ui-choice (%agent-cell option 2) (map (lambda (c) (%agent-cell c 3)) choices) current 'key id)))

(define (%agent-stale-view path)
  (framed (list 'title "Changed on disk by the agent" 'border 'rounded)
          (text (string-append path " has unsaved changes. Reloading discards them; undo brings them back.")
                'wrap #t)
          (row (list 'gap 1)
               (ui-button "Reload" 'key (string-append "reload:" path))
               (ui-button "Keep mine" 'key (string-append "keep:" path)))))

(define (%agent-view state rows)
  (define meta (%agent-meta rows))
  (define entries (filter (lambda (r) (member (car r) (list "msg" "note" "tool"))) rows))
  (define inline (%agent-inline-asks rows))
  (define asks (%agent-of "ask" rows))
  (define tail (hash-ref state 'tail))
  (define hidden (if (> (length entries) tail) (- (length entries) tail) 0))
  (define shown (if (> hidden 0) (drop entries hidden) entries))
  (define why (%agent-cell meta 9))
  (define model (%agent-model rows))
  (define name (%agent-name rows))
  (define failed (not (and (equal? why "") (equal? (hash-ref state 'note) ""))))
  ;; Follows: in a short window the latest reply and the message field stay in view.
  ;; A cell of padding all round, so nothing touches the panel's edges.
  (framed
   (list 'border 'none 'padding 1 'gap 1 'follow #t 'tab-key "tab" 'newline-key "newline" 'empty-keys (if (%agent-quick? state rows) "pe" ""))
   ;; One line, as the design has it: who, which model, what it is doing, and the keys.
   (row (list 'gap 2)
        (text (list (list name "ui-heading")
                    (list (string-append "  " (cond [(not (equal? model "")) model]
                                              ;; Its own name and version: the version, the name being there already.
                                              [(starts-with? (%agent-cell meta 2) (string-append name " "))
                                               (substring (%agent-cell meta 2) (+ 1 (string-length name)) (string-length (%agent-cell meta 2)))]
                                              [else (%agent-cell meta 2)]))
                          "ui-muted")))
        (text (list (list (string-append " " (%agent-state-label (%agent-cell meta 3)) " ") (%agent-state-chip (%agent-cell meta 3)))))
        (%agent-keys (append (list (list "C-c C-k" "stop"))
                             (if (null? (%agent-turns-of (hash-ref state 'sid))) (list) (list (list "C-c a u" "undo turn"))))))
   (if (equal? why "") (spacer 0) (text (string-append "Ended: " why) 'face 'error 'wrap #t))
   (if (equal? (hash-ref state 'note) "") (spacer 0) (text (hash-ref state 'note) 'face 'warning 'wrap #t))
   ;; Signing in is offered until the agent first answers, and when something went wrong:
   ;; an agent that is not signed in fails its first prompt inside, saying nothing here.
   (if (or (null? (%agent-of "auth" rows))
           (and (not failed)
                (pair? (filter (lambda (r) (and (equal? (car r) "msg") (equal? (%agent-cell r 1) "agent"))) rows))))
       (spacer 0)
       (row (list 'gap 1)
            (text "Sign in:" 'face 'ui-muted)
            (apply row (map (lambda (a) (ui-button (%agent-cell a 2) 'key (string-append "login:" (%agent-cell a 1))))
                            (%agent-of "auth" rows)))
            (ui-button "Sign out" 'key "logout")))
   (%agent-plan-view state rows)
   (if (> hidden 0)
       (ui-button (string-append (number->string hidden) " earlier entries hidden: show all") 'key "all")
       (spacer 0))
   (apply column (map (lambda (e) (%agent-entry-view e rows state)) shown))
   (apply column (list 'gap 1) (map (lambda (a) (%agent-ask-view a rows)) (filter (lambda (a) (not (member a inline))) asks)))
   (apply column (list 'gap 1) (map %agent-stale-view (hash-ref state 'stale)))
   ;; The composer: what is mentioned, the message, and the session's settings under it.
   (framed (list 'border 'rounded)
           (if (null? (hash-ref state 'mentions))
               (spacer 0)
               (apply row (cons (list 'gap 1)
                                (map (lambda (m n) (ui-button (string-append "@ " (car (cdr m)) " ×") 'key (string-append "unmention:" (number->string n))))
                                     (hash-ref state 'mentions)
                                     (%agent-count-to (length (hash-ref state 'mentions)))))))
           (apply column (map (lambda (l) (text l 'face 'ui-text 'wrap #t)) (hash-ref state 'lines)))
           (if (hash-ref state 'menu)
               (ui-list "mentions" 'label "Mentions" 'rows 4 'on-activate "agent-mention-pick")
               (spacer 0))
           (apply ui-field "Message" (hash-ref state 'draft) 'width 40 'grow #t
                     'placeholder (string-append "Tell " name " something…")
                     'focus (null? asks)
                     (if (hash-ref state 'menu) (list 'list "mentions") (list)))
           (apply row (cons (list 'gap 2) (map (lambda (o) (%agent-config-view o rows)) (%agent-of "config" rows))))
           (%agent-keys (list (list "@" "mention") (list "RET" "send") (list "S-RET" "newline")
                              (list "TAB" "fold"))))))

(define-component "agent-panel"
  (lambda (state)
    (if (null? (hash-ref state 'rows))
        (framed (list 'border 'none 'padding 1)
                (text (if (equal? (hash-ref state 'note) "") "No agent is running." (hash-ref state 'note))
                      'face 'ui-muted 'wrap #t)
                (ui-button "Start an agent (C-c a s)" 'key "start"))
        (%agent-view state (hash-ref state 'rows))))
  (lambda (state event) (%agent-event state event))
  (%agent-fresh 0))

;;; What the user does: one place for the buttons, the keys and the commands.

;; Runs thunk; a failure is said in the panel, not hidden.
(define (%agent-try state thunk)
  (with-handler
   (lambda (failure) (hash-insert state 'note (to-string failure)))
   (begin (thunk) (hash-insert state 'note ""))))

(define (%agent-parse key)
  (map (lambda (part) (if (equal? (string->number part) #f) part (string->number part)))
       (split-many key ":")))

(define (%agent-undecided rows ask)
  (filter (lambda (h) (and (equal? (car h) "hunk") (equal? (%agent-cell h 1) ask)
                           (equal? (%agent-cell h 5) "undecided")))
          rows))

(define (%agent-decide-hunks! sid hunks accept)
  (for-each (lambda (h)
              (acp-decide! sid (string->number (%agent-cell h 1)) (string->number (%agent-cell h 2))
                           (string->number (%agent-cell h 3)) accept))
            hunks))

;; What each mention hands the agent: a path (or a name) and its text.
(define (%agent-attachment cx m)
  (define kind (car m))
  (cond
    [(equal? kind "file") (list (list-ref m 2) (acp-read-file (list-ref m 2)))]
    [(equal? kind "buffer")
     (define id (buffer-id cx (list-ref m 2)))
     (unless id (error "the buffer " (list-ref m 2) " is not open any more"))
     (list (or (buffer-file cx id) (list-ref m 2)) (buffer-substring-of cx id 0 (buffer-size-of cx id)))]
    [else (list (list-ref m 2) (list-ref m 3))]))

(define (%agent-send! cx state)
  (define draft (trim (string-join (append (hash-ref state 'lines) (list (hash-ref state 'draft))) "\n")))
  (if (and (equal? draft "") (null? (hash-ref state 'mentions)))
      state
      (let ([next (%agent-try state
                              (lambda ()
                                (acp-prompt! (hash-ref state 'sid) (if (equal? draft "") "See the mentioned files." draft)
                                             (map (lambda (m) (%agent-attachment cx m)) (hash-ref state 'mentions)))))])
        (hash-insert (hash-insert (hash-insert next 'draft "") 'lines (list)) 'mentions (if (equal? (hash-ref next 'note) "") (list) (hash-ref state 'mentions))))))

(define (%agent-without items n)
  (let loop ([rest items] [i 0] [acc (list)])
    (cond [(null? rest) (reverse acc)]
          [(= i n) (loop (cdr rest) (+ i 1) acc)]
          [else (loop (cdr rest) (+ i 1) (cons (car rest) acc))])))

(define (%agent-toggle items x)
  (if (member x items) (filter (lambda (i) (not (equal? i x))) items) (cons x items)))

;; The steps of the plan that are not done, as the words to edit.
(define (%agent-remaining rows)
  (map (lambda (s) (%agent-cell s 1))
       (filter (lambda (s) (not (equal? (%agent-cell s 2) "completed"))) (%agent-of "plan" rows))))

(define (%agent-completed rows)
  (length (filter (lambda (s) (equal? (%agent-cell s 2) "completed")) (%agent-of "plan" rows))))

;; p: after the step that is running now ends, the agent is asked to stop its turn. Again: not.
(define (%agent-toggle-pause state)
  (define rows (hash-ref state 'rows))
  (if (hash-ref state 'pause)
      (hash-insert (hash-insert state 'pause #f) 'note "")
      (if (null? (%agent-of "plan" rows))
          (hash-insert state 'note "The agent has made no plan to pause in")
          (hash-insert (hash-insert state 'pause (+ 1 (%agent-completed rows)))
                       'note "Pausing after this step: the agent is asked to stop when it ends"))))

;; Looks at the plan: past the step that was running when pause was asked for, stop the turn.
(define (%agent-pause-check state)
  (define pause (hash-ref state 'pause))
  (define rows (hash-ref state 'rows))
  (if (and pause (pair? rows) (>= (%agent-completed rows) pause))
      (begin
        (with-handler (lambda (failure) (void)) (acp-cancel! (hash-ref state 'sid)))
        (hash-insert (hash-insert state 'pause #f)
                     'note "Paused after that step. Send a message, or edit the plan (e), to go on."))
      state))

(define (%agent-act cx state key)
  (define sid (hash-ref state 'sid))
  (define rows (hash-ref state 'rows))
  (define parts (split-many key ":"))
  (define verb (car parts))
  (cond
    [(equal? verb "accept")
     (%agent-try state (lambda ()
                         (acp-decide! sid (string->number (list-ref parts 1)) (string->number (list-ref parts 2))
                                      (string->number (list-ref parts 3)) #t)))]
    [(equal? verb "reject")
     (%agent-try state (lambda ()
                         (acp-decide! sid (string->number (list-ref parts 1)) (string->number (list-ref parts 2))
                                      (string->number (list-ref parts 3)) #f)))]
    [(equal? verb "acceptall")
     (%agent-try state (lambda () (%agent-decide-hunks! sid (%agent-undecided rows (list-ref parts 1)) #t)))]
    [(equal? verb "rejectall")
     (%agent-try state (lambda () (%agent-decide-hunks! sid (%agent-undecided rows (list-ref parts 1)) #f)))]
    [(member verb (list "once" "always" "deny"))
     (%agent-try state (lambda () (acp-answer! sid (string->number (list-ref parts 1)) verb)))]
    [(equal? verb "cancel-tool") (%agent-try state (lambda () (acp-cancel-tool! sid (list-ref parts 1))))]
    [(equal? verb "login") (%agent-try state (lambda () (acp-login! sid (list-ref parts 1))))]
    [(equal? verb "logout") (%agent-try state (lambda () (acp-logout! sid)))]
    [(equal? verb "send") (%agent-send! cx state)]
    [(equal? verb "undo") (run-command! cx "agent-undo-turn") state]
    [(member verb (list "reload" "keep"))
     (define path (substring key (+ 1 (string-length verb)) (string-length key)))
     (define id (and (equal? verb "reload") (%agent-buffer-of cx path)))
     (when id (revert-buffer-by-id! cx id))
     (set! %agent-stale
           (hash-insert %agent-stale sid (filter (lambda (p) (not (equal? p path))) (%agent-stale-of sid))))
     (hash-insert state 'stale (%agent-stale-of sid))]
    [(equal? verb "fold")
     (define t (filter (lambda (t) (equal? (%agent-cell t 1) (list-ref parts 1))) (%agent-of "tool" rows)))
     (if (null? t) state (%agent-set-shut state (list-ref parts 1) (not (%agent-tool-shut? state rows (car t)))))]
    [(equal? verb "tab") (%agent-tab state)]
    [(equal? verb "newline") (%agent-newline state)]
    [(equal? verb "quick") (if (equal? (list-ref parts 1) "p") (%agent-toggle-pause state) (begin (run-command! cx "agent-edit-plan") state))]
    [(equal? verb "pause") (%agent-toggle-pause state)]
    [(equal? verb "editplan") (run-command! cx "agent-edit-plan") state]
    [(equal? verb "mention") (run-command! cx "agent-mention") state]
    [(equal? verb "unmention")
     (hash-insert state 'mentions (%agent-without (hash-ref state 'mentions) (string->number (list-ref parts 1))))]
    [(equal? verb "full") (hash-insert state 'full (not (hash-ref state 'full)))]
    [(equal? verb "all") (hash-insert state 'tail 100000)]
    [(equal? verb "stop") (run-command! cx "agent-stop") state]
    [(equal? verb "sessions") (run-command! cx "agent-sessions") state]
    [(equal? verb "close") (run-command! cx "agent-close") state]
    [(equal? verb "start") (run-command! cx "agent-start") state]
    [else state]))

(define (%agent-tab state)
  (define rows (hash-ref state 'rows))
  (define tools (%agent-of "tool" rows))
  (define open (filter (lambda (t) (not (%agent-tool-shut? state rows t))) tools))
  ;; TAB folds the newest open step; with every step folded it opens them all again.
  (if (null? open)
      (foldl (lambda (t st) (%agent-set-shut st (%agent-cell t 1) #f)) state tools)
      (%agent-set-shut state (%agent-cell (car (reverse open)) 1) #t)))

;; Mentions typed in the message: an @ that starts a word opens a list of what may be mentioned, which
;; the words after the @ narrow; DOWN and UP choose and RET takes the one chosen.
;; Returns the words after that @, or #f when none is being typed.
(define (%agent-mention-token value)
  (define parts (split-many value "@"))
  (if (< (length parts) 2)
      #f
      (let* ([query (car (reverse parts))]
             [before (substring value 0 (- (string-length value) (string-length query) 1))])
        (if (and (not (starts-with? query " ")) (= 1 (length (split-many query " ")))
                 (or (equal? before "") (ends-with? before " ")))
            query
            #f))))

(define (%agent-mention-rows cx query)
  (define q (string-downcase query))
  (define (fits text) (or (equal? q "") (string-contains? (string-downcase text) q)))
  (define buffers
    (filter (lambda (n) (and (not (member n (list %agent-panel %agent-list %agent-picker)))
                             (let ([id (buffer-id cx n)]) (and id (buffer-file cx id)))
                             (fits n)))
            (buffer-names cx)))
  (append
   (if (and %agent-selection (fits "selection"))
       (list (list "selection" "" (string-append "▌ @selection  lines " (substring (cadr %agent-selection) 10 (string-length (cadr %agent-selection)))) "" #f))
       (list))
   (map (lambda (n) (list (string-append "buffer:" n) "" (string-append "▣ @" n "  buffer") "" #f)) buffers)
   (if (fits "file") (list (list "file" "" "▤ @file…  choose a file" "" #f)) (list))))

(define (%agent-event state event)
  (define cx (ui-event-context))
  (define name (ui-event-name event))
  (cond
    [(equal? name "tick") (%agent-tick cx state)]
    [(equal? name "input")
     (define value (ui-event-value event))
     (define query (%agent-mention-token value))
     (when query (ui-model-set! cx %agent-panel "mentions" (%agent-mention-rows cx query)))
     (hash-insert (hash-insert state 'draft value) 'menu query)]
    [(equal? name "submit") (%agent-refresh (%agent-send! cx state))]
    [(equal? name "choose")
     (define id (ui-event-key event))
     (define choices
       (filter (lambda (c) (and (equal? (car c) "choice") (equal? (%agent-cell c 1) id))) (hash-ref state 'rows)))
     (define n (string->number (ui-event-value event)))
     (%agent-refresh
      (if (and n (< n (length choices)))
          (%agent-try state (lambda () (acp-set-config! (hash-ref state 'sid) id (%agent-cell (list-ref choices n) 2))))
          state))]
    [(equal? name "activate") (%agent-refresh (%agent-act cx state (ui-event-key event)))]
    [else state]))

;;; Keeping up with the agent: the panel looks once a second, while a window shows it.

;; The unsaved text of open files, given to the agent to read in place of the disk.
(define (%agent-buffers cx)
  (filter
   (lambda (entry) entry)
   (map (lambda (name)
          (define id (buffer-id cx name))
          (define file (and id (buffer-file cx id)))
          (and file (buffer-modified? cx id)
               (list file (buffer-substring-of cx id 0 (buffer-size-of cx id)))))
        (buffer-names cx))))

;; macOS reaches /tmp and /var as /private/tmp and /private/var: the same file.
(define (%agent-plain-path path)
  (if (starts-with? path "/private/") (substring path 8 (string-length path)) path))

(define (%agent-buffer-of cx path)
  (let loop ([names (buffer-names cx)])
    (cond
      [(null? names) #f]
      [else (define id (buffer-id cx (car names)))
            (define file (and id (buffer-file cx id)))
            (if (and file (equal? (%agent-plain-path file) (%agent-plain-path path))) id (loop (cdr names)))])))

;; A v2 agent changed these files itself: read the buffers again, or ask where that loses work.
(define (%agent-reload! cx sid paths)
  (for-each
   (lambda (path)
     (define id (%agent-buffer-of cx path))
     (cond
       [(not id) (void)]
       [(not (buffer-modified? cx id)) (revert-buffer-by-id! cx id)]
       [(not (member path (%agent-stale-of sid)))
        (set! %agent-stale (hash-insert %agent-stale sid (append (%agent-stale-of sid) (list path))))]))
   paths))

;; What the agent proposes, drawn in the buffer of the file: the lines it would replace marked, the lines
;; it would write under them, and a note that none of it is in the file yet.
(define %agent-deco (list))
(define %agent-deco-sig #f)

(define (%agent-undraw! cx)
  (for-each (lambda (d) (with-handler (lambda (failure) (void)) (undecorate! cx (car d) (cadr d)))) %agent-deco)
  (set! %agent-deco (list))
  (set! %agent-deco-sig #f))

(define (%agent-text-lines text)
  (if (equal? text "")
      (list)
      (split-many (if (ends-with? text "\n") (substring text 0 (- (string-length text) 1)) text) "\n")))

(define (%agent-draw-hunk! cx id h n name)
  (let* ([buffer (buffer-name-of cx id)]
         [at (- (string->number (%agent-cell h 8)) 1)]
         [old (take-upto (%agent-text-lines (%agent-cell h 6)) 12)]
         [new (take-upto (%agent-text-lines (%agent-cell h 7)) 12)]
         [last (if (null? old) (- at 1) (+ at (length old) -1))]
         [mark! (lambda (key line kind text face)
                  (decorate-line! cx buffer key line kind text face)
                  (set! %agent-deco (cons (list buffer key) %agent-deco)))])
    (map (lambda (l i) (mark! (string-append "agent-old-" (number->string n) "-" (number->string i)) (+ at i) 'gutter "−" 'error))
              old (%agent-count-to (length old)))
    ;; The replaced lines in the face of a removed line.
    (map (lambda (l i)
           (define span (buffer-line-range-of cx id (+ at i)))
           (when span
             (decorate-range! cx buffer (string-append "agent-red-" (number->string n) "-" (number->string i)) (car span) (cadr span) 'diff-removed)
             (set! %agent-deco (cons (list buffer (string-append "agent-red-" (number->string n) "-" (number->string i))) %agent-deco))))
         old (%agent-count-to (length old)))
    (map (lambda (l i)
                (mark! (string-append "agent-new-" (number->string n) "-" (number->string i)) (max last 0) 'below
                       (string-append "◌ " (number->string (+ at 1 i)) "  " l) 'diff-added))
              new (%agent-count-to (length new)))
    (mark! (string-append "agent-note-" (number->string n)) (max last 0) 'below
           (string-append "◌ proposed by " (string-upcase (substring name 0 1)) (substring name 1 (string-length name)) ", not yet in the file")
           'ui-muted)))

(define (%agent-draw! cx rows)
  (define hunks (filter (lambda (h) (and (equal? (car h) "hunk") (equal? (%agent-cell h 5) "undecided")
                                         (not (equal? (%agent-cell h 8) ""))))
                        rows))
  (define name (if (null? rows) "agent" (%agent-name rows)))
  (define sig (cons name (map (lambda (h) (list (%agent-cell h 4) (%agent-cell h 8) (%agent-cell h 6) (%agent-cell h 7))) hunks)))
  (unless (equal? sig %agent-deco-sig)
    (%agent-undraw! cx)
    (map
     (lambda (h n)
       (define id (%agent-buffer-of cx (%agent-cell h 4)))
       (if id (%agent-draw-hunk! cx id h n name) (void)))
     hunks (%agent-count-to (length hunks)))
    (set! %agent-deco-sig sig)))

(define (%agent-sync! cx state)
  (define sid (hash-ref state 'sid))
  (define rows (hash-ref state 'rows))
  (acp-overlay! sid (%agent-buffers cx))
  (%agent-draw! cx rows)
  (%agent-reload! cx sid (acp-take-changed! sid))
  (for-each
   (lambda (write)
     (define path (list-ref write 1))
     (define meta (if (null? rows) #f (%agent-meta rows)))
     (define name (if meta (%agent-cell meta 11) "agent"))
     (define turn (if meta (string->number (%agent-cell meta 7)) 0))
     (set! %agent-writes
           (hash-insert %agent-writes path
                        (append (or (hash-try-get %agent-writes path) (list))
                                (list (list sid (string->number (list-ref write 0)) turn name)))))
     (agent-write! cx name (%agent-group sid turn) path (list-ref write 2) "agent-wrote"))
   (acp-take-writes! sid)))

(define (%agent-tick cx state)
  (define sid (hash-ref state 'sid))
  (if (= sid 0)
      state
      (with-handler
       (lambda (failure) (hash-insert state 'note (to-string failure)))
       (begin
         (%agent-sync! cx state)
         (define next
           (hash-insert state 'stale (%agent-stale-of sid)))
         (if (= (acp-revision sid) (hash-ref state 'rev))
             next
             (%agent-pause-check (%agent-refresh next)))))))

;; The editor has put an accepted write in the buffer of its file, or not.
(define-command "agent-wrote" "agents"
  "Tell the agent that an edit it was allowed to make has been made in the buffer of its file, or write the file itself when no buffer holds it."
  "M-x a g e n t - w r o t e RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (= (length data) 4))
      (define path (list-ref data 1))
      (define waiting (or (hash-try-get %agent-writes path) (list)))
      (when (pair? waiting)
        (define sid (car (car waiting)))
        (define write (car (cdr (car waiting))))
        (define turn (list-ref (car waiting) 2))
        (define name (list-ref (car waiting) 3))
        (set! %agent-writes (hash-insert %agent-writes path (cdr waiting)))
        (define status (list-ref data 2))
        (with-handler
         (lambda (failure) (%agent-say cx failure))
         (cond
           [(equal? status "done") (%agent-count! sid turn name 2) (acp-wrote! sid write "")]
           [(equal? status "not-open") (acp-write-to-disk! sid write) (%agent-count! sid turn name 3)]
           [else (acp-wrote! sid write (list-ref data 3))]))))))

;;; Commands.

(define (%agent-files n) (string-append (number->string n) (if (= n 1) " file" " files")))

(define-command "agent-undo-turn" "agents"
  "Take back what the agent's last writing turn changed, in every buffer it touched, as one. Your own changes stay. Files that were written while no buffer held them are not undone."
  "M-x a g e n t - u n d o - t u r n RET"
  (lambda (cx)
    (define sid (%agent-current))
    (define turns (%agent-turns-of sid))
    (if (null? turns)
        (message! cx "The agent has written nothing to undo")
        (let ([last (car turns)])
          (set! %agent-undoing sid)
          (agent-undo! cx (list-ref last 1) (%agent-group sid (car last)) "agent-turn-undone")))))

(define-command "agent-turn-undone" "agents"
  "Say what agent-undo-turn did."
  "M-x a g e n t - t u r n - u n d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define turns (%agent-turns-of %agent-undoing))
    (when (and (pair? data) (= (length data) 3) (pair? turns))
      (cond
        [(equal? (list-ref data 1) "blocked")
         (message! cx (string-append "Cannot undo the agent's turn: later changes in "
                                     (list-ref data 2) " are in the way"))]
        [else
         (define others (list-ref (car turns) 3))
         (set! %agent-turns (hash-insert %agent-turns %agent-undoing (cdr turns)))
         (message! cx (string-append
                       "Undid the agent's turn in " (%agent-files (string->number (list-ref data 2)))
                       (if (= others 0)
                           ""
                           (string-append "; " (%agent-files others) " written to disk stay as written"))))
         (when (ui-state %agent-panel)
           (ui-update! cx %agent-panel (lambda (state) (hash-insert state 'rev -1))))]))))

;; The selection of the buffer the panel was opened from, as a mention: its label, buffer and text.
(define %agent-selection #f)

(define (%agent-selection-of cx)
  (define region (and (not (member (buffer-name cx) (list %agent-panel %agent-list %agent-picker))) (%region cx)))
  (and region
       (let ([range (car region)])
         (list "selection"
               (string-append "selection " (number->string (+ 1 (line-at cx (car range)))) "–" (number->string (+ 1 (line-at cx (cadr range)))))
               (buffer-name cx) (buffer-substring cx (car range) (cadr range))))))

(define (%agent-open! cx sid)
  (set! %agent-selection (%agent-selection-of cx))
  (ui-open! cx "agent-panel" %agent-panel)
  (ui-every! cx %agent-panel %agent-seconds "tick")
  (ui-set-state! cx %agent-panel (%agent-refresh (%agent-fresh sid))))

;; What the user chose at a prompt!, as a list of it (empty if nothing was): the answer
;; comes through prompt-answer; command-data is only for prompt-with-data!.
(define (%agent-answer cx)
  (define answer (prompt-answer cx))
  (if answer (list answer) (list)))

(define (%agent-current)
  (define state (ui-state %agent-panel))
  (if state (hash-ref state 'sid) 0))

(define-command "agent-panel" "agents"
  "Show the panel of the agent you were last working with, or the sessions if there is none."
  "C-c a a"
  (lambda (cx)
    (define current (%agent-current))
    (define known (acp-sessions))
    (cond
      [(> current 0) (%agent-open! cx current)]
      [(pair? known) (%agent-open! cx (string->number (car (car known))))]
      [else (run-command! cx "agent-start")])))

(define-command "agent-close" "agents"
  "Close the agent panel. The agent keeps running; open the panel again from the sessions."
  "M-x a g e n t - c l o s e RET"
  (lambda (cx) (%agent-undraw! cx) (ui-close! cx %agent-panel)))

;; The one or two commands every key of the panel goes through.
;; In the sessions list the keys act on the session of the row the cursor is on, with no panel.
(define (%agent-with-state cx procedure)
  (define listed (and (equal? (buffer-name cx) %agent-list) (%agent-session-of cx)))
  (define state (if listed (%agent-refresh (%agent-fresh listed)) (ui-state %agent-panel)))
  (cond [(not (and state (> (hash-ref state 'sid) 0)))
         (message! cx (if (equal? (buffer-name cx) %agent-list) "No session is chosen" "No agent panel is open"))]
        [listed (procedure state) (ui-set-state! cx %agent-list (%agent-sessions-refresh cx (ui-state %agent-list)))]
        [else (ui-set-state! cx %agent-panel (%agent-refresh (procedure state)))]))

(define (%agent-first-ask state)
  (define asks (%agent-of "ask" (hash-ref state 'rows)))
  (if (null? asks) #f (car asks)))

(define (%agent-answer-first cx verb hunk-accept)
  (%agent-with-state
   cx
   (lambda (state)
     (define ask (%agent-first-ask state))
     (cond
       [(not ask) (hash-insert state 'note "Nothing is waiting for you")]
       [else
        (define pending (%agent-undecided (hash-ref state 'rows) (%agent-cell ask 1)))
        (if (and (pair? pending) hunk-accept)
            (%agent-act cx state (string-append (if (eq? hunk-accept 'yes) "accept:" "reject:")
                                                (%agent-cell (car pending) 1) ":" (%agent-cell (car pending) 2) ":"
                                                (%agent-cell (car pending) 3)))
            (%agent-act cx state (string-append verb ":" (%agent-cell ask 1))))]))))

(define-command "agent-yes" "agents"
  "Accept the hunk the agent waits on, or allow the command it waits on once."
  "M-x a g e n t - y e s RET"
  (lambda (cx) (%agent-answer-first cx "once" 'yes)))

(define-command "agent-no" "agents"
  "Reject the hunk the agent waits on, or deny the command it waits on."
  "M-x a g e n t - n o RET"
  (lambda (cx) (%agent-answer-first cx "deny" 'no)))

(define-command "agent-always" "agents"
  "Allow the command the agent waits on for the rest of this session."
  "M-x a g e n t - a l w a y s RET"
  (lambda (cx) (%agent-answer-first cx "always" #f)))

(define-command "agent-accept-all" "agents"
  "Accept every hunk of the edit the agent waits on."
  "M-x a g e n t - a c c e p t - a l l RET"
  (lambda (cx)
    (%agent-with-state
     cx
     (lambda (state)
       (define ask (%agent-first-ask state))
       (if ask (%agent-act cx state (string-append "acceptall:" (%agent-cell ask 1))) state)))))

(define-command "agent-reject-all" "agents"
  "Reject every hunk of the edit the agent waits on."
  "M-x a g e n t - r e j e c t - a l l RET"
  (lambda (cx)
    (%agent-with-state
     cx
     (lambda (state)
       (define ask (%agent-first-ask state))
       (if ask (%agent-act cx state (string-append "rejectall:" (%agent-cell ask 1))) state)))))

(define-command "agent-full-output" "agents"
  "Show the whole output of the agent's tool calls, or only the first lines."
  "M-x a g e n t - f u l l - o u t p u t RET"
  (lambda (cx)
    (define listed (and (equal? (buffer-name cx) %agent-list) (%agent-session-of cx)))
    (cond [listed (%agent-open! cx listed)
                  (ui-update! cx %agent-panel (lambda (state) (hash-insert state 'full #t)))]
          [else (%agent-with-state cx (lambda (state) (%agent-act cx state "full")))])))

(define-command "agent-session-retry" "agents"
  "Start the agent of the failed session of the row the cursor is on again, in the same folder, and forget the failed one."
  "M-x a g e n t - s e s s i o n - r e t r y RET"
  (lambda (cx)
    (define sid (%agent-session-of cx))
    (define found (if sid (filter (lambda (r) (equal? (list-ref r 0) (number->string sid))) (acp-sessions)) (list)))
    (cond
      [(null? found) (message! cx "No session is chosen")]
      [(not (equal? (list-ref (car found) 3) "ended")) (message! cx "That session has not failed")]
      [else
       (with-handler
        (lambda (failure) (%agent-say cx failure))
        (let ([row (car found)])
          (acp-stop! sid)
          (%agent-open! cx (acp-start! (list-ref row 1) (list-ref row 4)))))])))

(define-command "agent-send" "agents"
  "Send what is typed in the panel's message field to the agent."
  "M-x a g e n t - s e n d RET"
  (lambda (cx) (%agent-with-state cx (lambda (state) (%agent-send! cx state)))))

;; Stopping is asked about: an interruption keeps the session, ending it loses it.
(define-command "agent-stop" "agents"
  "Interrupt what the agent is doing, or end its session. Asks first."
  "C-c C-k"
  (lambda (cx)
    (define sid (%agent-current))
    (if (= sid 0)
        (message! cx "No agent panel is open")
        (prompt! cx "Stop the agent? " "agent-stopped"
                 (list (list "Interrupt this turn" "the agent stops what it is doing, the session stays")
                       (list "End the session" "the agent's process ends and what it was doing is lost")
                       (list "No" "leave it running"))))))

(define-command "agent-stopped" "agents"
  "Do what the answer to the question of agent-stop was."
  "M-x a g e n t - s t o p p e d RET"
  (lambda (cx)
    (define data (%agent-answer cx))
    (define sid (%agent-current))
    (when (and (pair? data) (> sid 0))
      (with-handler
       (lambda (failure) (%agent-say cx failure))
       (cond
         [(equal? (car data) "Interrupt this turn") (acp-cancel! sid) (message! cx "Asked the agent to stop this turn")]
         [(equal? (car data) "End the session")
          (acp-stop! sid)
          (ui-set-state! cx %agent-panel (hash-insert (%agent-fresh 0) 'note "That session ended."))]
         [else (void)])))))

(define-command "agent-model" "agents"
  "Choose the model of the agent, among those it offers."
  "C-c m"
  (lambda (cx)
    (define state (ui-state %agent-panel))
    (define rows (if state (hash-ref state 'rows) (list)))
    (define models (filter (lambda (c) (and (equal? (car c) "choice") (equal? (%agent-cell c 1) "model"))) rows))
    (if (null? models)
        (message! cx "This agent offers no choice of model")
        (prompt! cx "Model: " "agent-model-chosen" (map (lambda (c) (%agent-cell c 3)) models)))))

(define-command "agent-model-chosen" "agents"
  "Set the model the user chose."
  "M-x a g e n t - m o d e l - c h o s e n RET"
  (lambda (cx)
    (define data (%agent-answer cx))
    (define state (ui-state %agent-panel))
    (when (and (pair? data) state)
      (define found
        (filter (lambda (c) (and (equal? (car c) "choice") (equal? (%agent-cell c 1) "model")
                                 (equal? (%agent-cell c 3) (car data))))
                (hash-ref state 'rows)))
      (when (pair? found)
        (with-handler
         (lambda (failure) (%agent-say cx failure))
         (acp-set-config! (hash-ref state 'sid) "model" (%agent-cell (car found) 2)))))))

;;; The picker: which agent, in which project, with what first words.

;; What the picker offers: the agents of the agent panel (ACP) and those that run in a terminal.
;; A row is (kind name detail found program args), kind being "acp" or "terminal".
;; Those that can start come first, so the first is one that can, and those not found follow.
(define (%agent-choices)
  (define all (%agent-all-choices))
  (append (filter (lambda (c) (list-ref c 3)) all) (filter (lambda (c) (not (list-ref c 3))) all)))

(define (%agent-all-choices)
  (append
   (map (lambda (a)
          (list "acp" (string-append (car a) " (ACP)") "agent panel"
                (equal? (list-ref a 4) "yes") (list-ref a 1) (car a) (list-ref a 2) (equal? (list-ref a 3) "yes")))
        (acp-agents))
   (map (lambda (a)
          (list "terminal" (car a) "in a terminal" (program-on-path? (list-ref a 1)) (list-ref a 1) (car a) "" #f))
        %agent-terminal-agents)))

(define (%agent-choice-view n choice chosen? remote)
  (define found (list-ref choice 3))
  (define acp? (equal? (car choice) "acp"))
  (ui-row-button (list-ref choice 1)
            (list (list (string-append (if (< n 9) "  " " ") (number->string (+ n 1)) " ") "vc-keycap")
                  (list "  ▣ " (if found "link" "ui-muted"))
                  (list (%agent-pad (list-ref choice 1) 20) (cond [chosen? "ui-heading"] [(or found remote) "ui-text"] [else "ui-muted"]))
                  (list (%agent-pad (list-ref choice 2) 16) "ui-muted")
                  (list (cond [remote "Runs on that machine; its terminal is here"]
                              [(not found) ""]
                              [acp? "Vyne's panel: plan, diffs and approvals inline"]
                              [else "Its own interface, in a Vyne terminal"])
                        "ui-muted"))
            (cond [remote (list (list "checked there" "ui-muted"))]
                  [(not found) (list (list "▲ not found on PATH" "warning"))]
                  [acp? (list (list "✓ ready" "success"))]
                  [else (list (list "✓ installed" "success"))])
            'key (string-append "pick:" (number->string n)) 'focus chosen?))

;; "Start Claude Code in a new worktree": what pressing RET will do.
(define (%agent-start-label state)
  (define agents (hash-ref state 'agents))
  (string-append "Start " (if (null? agents) "the agent" (list-ref (list-ref agents (hash-ref state 'agent)) 5))
                 (if (hash-ref state 'worktree) " in a new worktree" "")
                 (if (equal? (%agent-host state) "") "" (string-append " on " (%agent-login state)))))

;; On another machine an agent runs in a terminal only: its files and commands are then all
;; of that machine, with nothing for Vyne to serve over ssh. The first terminal agent, for a
;; choice that is not one.
(define (%agent-first-terminal agents)
  (let loop ([n 0] [rest agents])
    (cond [(null? rest) 0]
          [(equal? (car (car rest)) "terminal") n]
          [else (loop (+ n 1) (cdr rest))])))

(define (%agent-remote-ready state)
  (define agents (hash-ref state 'agents))
  (if (or (equal? (%agent-host state) "") (null? agents)
          (equal? (car (list-ref agents (hash-ref state 'agent))) "terminal"))
      state
      (hash-insert state 'agent (%agent-first-terminal agents))))

(define (%agent-pad text width)
  (if (>= (string-length text) width)
      text
      (string-append text (make-string (- width (string-length text)) #\space))))

;; How an agent in a terminal is started with an approval mode, which only some take on their
;; command line: by program, each mode as its label and the arguments it adds. An agent not
;; listed has its mode set in the agent itself.
(define %agent-terminal-modes
  (list (list "claude" (list "plan only" (list "--permission-mode" "plan"))
              (list "accept edits" (list "--permission-mode" "acceptEdits")))
        (list "codex" (list "ask first" (list "--ask-for-approval" "untrusted")))
        (list "gemini" (list "accept edits" (list "--approval-mode" "auto_edit")))))

;; The modes the chosen agent can be started in, after its own: a list of (label arguments).
(define (%agent-modes-of choice)
  (define found (and choice (equal? (car choice) "terminal") (assoc (list-ref choice 4) %agent-terminal-modes)))
  (if found (cdr found) (list)))

;; How to get an agent that is not on the PATH, by its program; said by `i`, and not run.
(define %agent-install-hints
  (list (list "claude" "npm install -g @anthropic-ai/claude-code")
        (list "codex" "npm install -g @openai/codex")
        (list "gemini" "npm install -g @google/gemini-cli")
        (list "copilot" "npm install -g @github/copilot")
        (list "amp" "npm install -g @sourcegraph/amp")
        (list "goose" "see https://block.github.io/goose for its installer")
        (list "opencode" "npm install -g opencode-ai")
        (list "aider" "python -m pip install aider-install, then aider-install")))

(define (%agent-install-text choice)
  (define hint (assoc (list-ref choice 4) %agent-install-hints))
  (string-append (list-ref choice 1) " is not on the PATH. "
                 (if hint
                     (string-append "To install it: " (cadr hint) ". Vyne does not run it for you.")
                     (string-append "Install " (list-ref choice 4) " or put it on the PATH."))))

;; A key cap as spans.
(define (%agent-cap key) (list (list (string-append " " key " ") "vc-keycap")))

;; One row of the Where block: the cap of its key, its label, then what it holds, and `right`.
(define (%agent-where cap label middle right key)
  (ui-row-button label
            (append (%agent-cap cap) (list (list (string-append "  " (%agent-pad label 24)) "ui-text")) middle)
            right 'key key))

(define (%agent-mode-spans choice mode)
  (define modes (%agent-modes-of choice))
  (cond
    [(null? modes)
     (list (list (if (and choice (equal? (car choice) "acp"))
                     "chosen in the agent's panel once it is open (Mode)"
                     "set in the agent; Vyne draws no cards for terminal agents")
                 "ui-muted"))]
    [else
     (apply append
            (map (lambda (n label)
                   (list (list (string-append (if (= n mode) "● " "○ ") label (if (= n 0) " (default)" "") "   ")
                               (if (= n mode) "success" "ui-muted"))))
                 (%agent-count-to (+ 1 (length modes)))
                 (cons "agent's own" (map car modes))))]))

(define-component "agent-picker"
  (lambda (state)
    (define agents (hash-ref state 'agents))
    (define chosen (and (pair? agents) (list-ref agents (hash-ref state 'agent))))
    (define editing (%agent-get state 'editing ""))
    (define acp? (and chosen (equal? (car chosen) "acp")))
    (define project (hash-ref state 'project))
    (framed
     (list 'border 'none 'padding 1)
     (column
     (list 'gap 0)
     (row (list 'gap 1)
          (text "Start an agent" 'face 'ui-heading)
          (ui-fill)
          (text (ui-keycaps "C-g") 'face 'ui-muted)
          (text "leave   " 'face 'ui-muted)
          (text (ui-keycaps "?") 'face 'ui-muted)
          (text "help for an entry" 'face 'ui-muted))
     (text "Agent" 'face 'ui-muted)
     (cond
      [(null? agents) (text "No agent is set up." 'face 'ui-muted)]
      ;; On a host, the terminal agents only, all of them: PATH there is checked at the start.
      [(not (equal? (%agent-host state) ""))
       (apply column
              (filter (lambda (v) v)
                      (map (lambda (n c)
                             (and (equal? (car c) "terminal")
                                  (%agent-choice-view n c (= n (hash-ref state 'agent)) #t)))
                           (%agent-count-to (length agents)) agents)))]
      [else
         ;; Agents not found on PATH are folded under one row until it is pressed, or one
         ;; of them is chosen; if none is found, all are shown.
         (let* ([found (length (filter (lambda (c) (list-ref c 3)) agents))]
                [all (or (hash-try-get state 'all) (= found 0) (>= (hash-ref state 'agent) found))]
                [shown (if all (length agents) found)])
           (apply column
                  (append
                   (map (lambda (n c) (%agent-choice-view n c (= n (hash-ref state 'agent)) #f))
                        (%agent-count-to shown) (take agents shown))
                   (if all
                       (list)
                       (list (ui-row-button "more not found on PATH"
                                       (list (list (string-append "     " (number->string (- (length agents) found))
                                                                  " more not found on PATH…") "ui-muted"))
                                       (list)
                                       'key "more"))))))])
     (if (and chosen acp?)
         (column
          (text (string-append "Command: " (list-ref chosen 4) " " (list-ref chosen 6)) 'face 'ui-muted 'wrap #t)
          (ui-toggle "Try ACP version 2 (a preview); an agent that does not speak it uses version 1"
                     (list-ref chosen 7) 'key "v2"))
         (spacer 0))
     (%agent-machine-view state editing)
     (text "Where" 'face 'ui-muted)
     (%agent-where "p" (if (equal? (%agent-host state) "") "Project" "Project here")
                   (list (list (%agent-project-name project) "link")
                         (list (string-append "  " project
                                              (if (equal? (%agent-get state 'project-branch "") "") ""
                                                  (string-append " · ⎇ " (%agent-get state 'project-branch ""))))
                               "ui-muted"))
                   (list) "project")
     (%agent-remote-where state)
     (%agent-where "w" (string-append (if (hash-ref state 'worktree) "[x]" "[ ]") " Use a new worktree")
                   (list (list (string-append "Edits stay off "
                                              (if (equal? (%agent-get state 'project-branch "") "") "your branch" (%agent-get state 'project-branch ""))
                                              " until you merge them")
                               "ui-muted"))
                   (list) "worktree")
     (if (hash-ref state 'worktree)
         (row (list 'gap 1)
              (ui-field "Branch name  " (hash-ref state 'branch) 'key "branch" 'width 30 'focus (equal? editing "branch"))
              (text (string-append "in " (let ([made (%agent-worktree-of state)]) (if made (list-ref made 1) ""))) 'face 'ui-muted))
         (spacer 0))
     (%agent-where "m" "Approval mode" (%agent-mode-spans chosen (%agent-get state 'mode 0)) (list) "mode")
     (%agent-where "t" "First prompt"
                   (list (if (equal? (hash-ref state 'prompt) "")
                             (list (if acp? "optional: sent to the agent as its first message"
                                       "optional: type it in the agent once it opens")
                                   "ui-muted")
                             (list (hash-ref state 'prompt) "ui-text")))
                   (list) "prompt")
     (if (and acp? (equal? editing "prompt"))
         (ui-field "First message " (hash-ref state 'prompt) 'key "prompt" 'width 60 'focus #t)
         (spacer 0))
     (text "Start" 'face 'ui-muted)
     (column
      (ui-row-button "Start" (list (list (%agent-start-label state) "success")) (ui-keycaps "RET") 'key "start")
      (ui-row-button "Cancel" (list (list "Cancel, nothing is created" "ui-muted")) (ui-keycaps "C-g") 'key "cancel"))
     (if (equal? (hash-ref state 'note) "") (spacer 0) (text (hash-ref state 'note) 'face 'ui-heading 'wrap #t)))))
  (lambda (state event)
    (define cx (ui-event-context))
    (define name (ui-event-name event))
    (define key (ui-event-key event))
    (cond
      [(equal? name "input")
       (%agent-remote-ready
        (hash-insert state (cond [(equal? key "project") 'project] [(equal? key "branch") 'branch]
                                [(equal? key "host") 'host] [(equal? key "folder") 'folder]
                                [(equal? key "user") 'user] [else 'prompt])
                    (ui-event-value event)))]
      [(equal? name "choose") (hash-insert state 'agent (string->number (ui-event-value event)))]
      [(and (equal? name "toggle") (equal? key "v2"))
       (define chosen (list-ref (hash-ref state 'agents) (hash-ref state 'agent)))
       (acp-set-v2! (list-ref chosen 5) (equal? (ui-event-value event) "true"))
       (hash-insert state 'agents (%agent-choices))]
      [(and (equal? name "activate") (> (string-length key) 5) (equal? (substring key 0 5) "pick:"))
       (%agent-picker-do cx state (string-append "pick-" (substring key 5 (string-length key))))]
      [(or (equal? name "submit") (and (equal? name "activate") (equal? key "start")))
       (%agent-begin! cx state)]
      [(equal? name "activate") (%agent-picker-do cx state key)]
      [else state]))
  (hash 'agents (list) 'agent 0 'project "" 'prompt "" 'note "" 'worktree #f 'branch "" 'mode 0 'editing "" 'project-branch ""
        'host "" 'user "" 'hosts (list) 'folder "" 'clone #t 'carry #f))

;; What a key of the picker (or a click on its row) does to its state.
(define (%agent-get state key default)
  (or (hash-try-get state key) default))

(define (%agent-picker-do cx state what)
  (define agents (hash-ref state 'agents))
  (define chosen (and (pair? agents) (list-ref agents (hash-ref state 'agent))))
  (cond
    [(equal? what "more") (hash-insert state 'all #t)]
    [(equal? what "cancel") (ui-close! cx %agent-picker) state]
    ;; Folders are chosen in the minibuffer: the file prompt here, the host's folders there.
    [(equal? what "project")
     (define now (trim (hash-ref state 'project)))
     (prompt-file! cx "Project: " "agent-project-chosen"
                   (if (equal? now "") "/" (string-append (%agent-no-slash now) "/")))
     state]
    [(equal? what "folder")
     (cond [(equal? (%agent-host state) "") (hash-insert state 'note "The folder there is for an agent on another machine: choose one first.")]
           [else
            (define host (%agent-login state))
            (prompt! cx (string-append "Folder on " host " (TAB goes in): ") "agent-folder-chosen"
                     (%agent-remote-folders host))
            state])]
    [(member what (list "host" "user"))
     (if (and (equal? what "user") (equal? (%agent-host state) ""))
         (hash-insert state 'note "A user is for an agent on another machine: choose one first.")
         (hash-insert state 'editing (if (equal? (%agent-get state 'editing "") what) "" what)))]
    [(member what (list "clone" "carry"))
     (if (equal? (%agent-host state) "")
         (hash-insert state 'note "Cloning and bringing work over are for an agent on another machine.")
         (let ([key (if (equal? what "clone") 'clone 'carry)])
           (hash-insert state key (not (%agent-get state key #f)))))]
    [(starts-with? what "host:")
     (define n (string->number (substring what 5 (string-length what))))
     (%agent-remote-ready
      (hash-insert (hash-insert state 'editing "")
                   'host (if (< n 0) "" (car (%agent-host-cells (list-ref (hash-ref state 'hosts) n))))))]
    [(equal? what "prompt")
     (if (and chosen (equal? (car chosen) "acp"))
         (hash-insert state 'editing (if (equal? (%agent-get state 'editing "") "prompt") "" "prompt"))
         (hash-insert state 'note "A terminal agent takes its first prompt in its own interface."))]
    [(equal? what "worktree")
     (define on (not (hash-ref state 'worktree)))
     (hash-insert
      (hash-insert (hash-insert state 'worktree on) 'editing (if on "branch" ""))
      'branch (if (and on (equal? (hash-ref state 'branch) "") (pair? agents))
                  (%agent-branch-of agents (hash-ref state 'agent))
                  (hash-ref state 'branch)))]
    [(equal? what "mode")
     (define count (+ 1 (length (%agent-modes-of chosen))))
     (if (= count 1)
         (hash-insert state 'note (if (and chosen (equal? (car chosen) "acp"))
                                      "An ACP agent's approval mode is chosen in its panel once it is open (Mode)."
                                      "This agent's approval mode is set in the agent; Vyne cannot start it in one."))
         (hash-insert state 'mode (modulo (+ 1 (%agent-get state 'mode 0)) count)))]
    [(equal? what "install")
     (cond [(not chosen) state]
           [(list-ref chosen 3) (hash-insert state 'note (string-append (list-ref chosen 1) " is installed."))]
           [else (hash-insert state 'note (%agent-install-text chosen))])]
    [(and (> (string-length what) 5) (equal? (substring what 0 5) "pick-"))
     (define n (- (string->number (substring what 5 (string-length what))) 1))
     (cond [(not (and n (>= n 0) (< n (length agents)))) state]
           [(and (not (equal? (%agent-host state) "")) (not (equal? (car (list-ref agents n)) "terminal")))
            (hash-insert state 'note "On another machine an agent runs in a terminal: choose one that does.")]
           [else (hash-insert (hash-insert (hash-insert state 'agent n) 'mode 0) 'note "")])]
    [else state]))


;; The branch a worktree of this agent is offered: agent/ and the name with dashes for spaces.
(define (%agent-branch-of agents n)
  (string-append "agent/" (string-join (split-many (list-ref (list-ref agents n) 5) " ") "-")))

;; The folder the agent works in: the project, or a new worktree of it beside it.
;; The worktree the picker is to make for the agent, as (root folder branch), or #f for none:
;; a folder beside the project's, named for the branch.
(define (%agent-worktree-of state)
  (define project (hash-ref state 'project))
  (cond
    [(not (hash-ref state 'worktree)) #f]
    [else
     (define branch (trim (hash-ref state 'branch)))
     (define root (if (and (> (string-length project) 1) (equal? (substring project (- (string-length project) 1) (string-length project)) "/"))
                      (substring project 0 (- (string-length project) 1))
                      project))
     (list root (string-append root "-wt/" (string-join (split-many branch "/") "-")) branch)]))

;; Takes away a worktree the picker made for an agent that did not start, and its branch, and
;; says so for the end of a note. Git's own checks stay: what the agent wrote is not thrown away.
(define (%agent-unmake-worktree! made)
  (if (not made)
      ""
      (with-handler
       (lambda (failure)
         (string-append " The worktree " (list-ref made 1) " and its branch " (list-ref made 2)
                        " are kept: " (to-string failure)))
       (begin
         (vc-git-worktree-act (list-ref made 0) "remove" (list-ref made 1) "" "")
         (vc-git-branch-act (list-ref made 0) "delete" (list-ref made 2) "" #f)
         (string-append " The new worktree and its branch " (list-ref made 2) " were removed.")))))

;; The host chosen or typed in the picker, "" for this machine.
(define (%agent-host state) (trim (or (hash-try-get state 'host) "")))

;; The host to start the agent on, with the user in it when one is given: user@name.
(define (%agent-login state)
  (define host (%agent-host state))
  (define user (trim (or (hash-try-get state 'user) "")))
  (define (with prefix)
    (string-append prefix user "@" (substring host (string-length prefix) (string-length host))))
  (cond [(or (equal? host "") (equal? user "") (string-contains? host "@")) host]
        [(starts-with? host "ssh:") (with "ssh:")]
        [(starts-with? host "tailscale:") (with "tailscale:")]
        [else (string-append user "@" host)]))

;; Starting waits for the agent, so it is a task; its answer is "ok" and the session's
;; number, or "failed", why, and the worktree made for it (as text) if one was.
(define (%agent-begin! cx state)
  (define agents (hash-ref state 'agents))
  (cond
    [(null? agents) (hash-insert state 'note "No agent is set up.")]
    [(equal? (hash-ref state 'project) "") (hash-insert state 'note "Say which project the agent works in.")]
    ;; A project on another machine is worked on there, by a terminal agent run in it.
    [(and (remote-machine (hash-ref state 'project))
          (not (equal? (car (list-ref agents (hash-ref state 'agent))) "terminal")))
     (hash-insert state 'note "In a project on another machine an agent runs in a terminal there: choose one that does.")]
    [(and (equal? (%agent-host state) "") (not (remote-machine (hash-ref state 'project)))
          (not (list-ref (list-ref agents (hash-ref state 'agent)) 3)))
     (hash-insert state 'note "That program is not on the PATH, so it cannot start.")]
    [(and (hash-ref state 'worktree) (equal? (trim (hash-ref state 'branch)) ""))
     (hash-insert state 'note "Name the branch of the new worktree.")]
    [(and (not (equal? (%agent-host state) ""))
          (not (equal? (car (list-ref agents (hash-ref state 'agent))) "terminal")))
     (hash-insert state 'note "On another machine an agent runs in a terminal: choose one that does.")]
    [(not (equal? (%agent-host state) ""))
     (%agent-begin-remote! cx state (list-ref agents (hash-ref state 'agent)))]
    [else
     (define choice (list-ref agents (hash-ref state 'agent)))
     (define name (list-ref choice 5))
     (define prompt (hash-ref state 'prompt))
     (define wanted (%agent-worktree-of state))
     ;; Made first, alone: a worktree that could not be made has nothing to take away.
     (define made
       (with-handler
        (lambda (failure) (to-string failure))
        (begin
          (when wanted (vc-git-worktree-act (list-ref wanted 0) "add-new" (list-ref wanted 1) (list-ref wanted 2) ""))
          wanted)))
     (define dir (if wanted (list-ref wanted 1) (hash-ref state 'project)))
     (cond
       [(string? made) (hash-insert state 'note made)]
       [(equal? (car choice) "terminal")
        (with-handler
         (lambda (failure)
           (hash-insert state 'note (string-append (to-string failure) (%agent-unmake-worktree! made))))
         (begin
           (agent-terminal-launch! name (list-ref choice 4)
                                   (append (list-ref (car (filter (lambda (a) (equal? (car a) name)) %agent-terminal-agents)) 2)
                                           (let ([modes (%agent-modes-of choice)] [n (or (hash-try-get state 'mode) 0)])
                                             (if (and (> n 0) (<= n (length modes))) (cadr (list-ref modes (- n 1))) (list))))
                                   dir)
           (let ([started (%agent-terminals-start! cx)])
             (when (pair? started)
               (display-buffer cx (car (reverse started)))
               (message! cx (%agent-started-text name (car (reverse started)) dir))))
           state))]
       [else
        (ui-task! cx %agent-picker "agent" "agent-started"
                  (lambda ()
                    (with-handler
                     (lambda (failure)
                       (append (list "failed" (to-string failure)) (if made made (list))))
                     (let ([sid (acp-start! name dir)])
                       (when (not (equal? (trim prompt) ""))
                         (acp-prompt! sid (trim prompt) (list)))
                       (list "ok" (number->string sid))))))
        (hash-insert state 'note (string-append "Starting " name "..."))])]))

(define-command "agent-started" "agents"
  "Show the agent that was started, or say why it did not start, taking away the worktree made for it."
  "M-x a g e n t - s t a r t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (pair? data)
      (cond
        [(equal? (car data) "ok")
         (ui-close! cx %agent-picker)
         (%agent-open! cx (string->number (list-ref data 1)))]
        [(equal? (car data) "terminal")
         (%agent-terminal-on! cx (list-ref data 1) (list-ref data 2) (list-ref data 3) (list-ref data 4) (list-tail data 5))]
        [else
         (define why (string-append (list-ref data 1)
                                    (%agent-unmake-worktree! (if (= (length data) 5) (drop data 2) #f))))
         (ui-update! cx %agent-picker (lambda (state) (hash-insert state 'note why)))]))))

(define-command "agent-start" "agents"
  "Start an agent: pick which, in which project, and what to ask it first."
  "C-c a s"
  (lambda (cx)
    (ui-open! cx "agent-picker" %agent-picker)
    (ui-set-state! cx %agent-picker
                   (hash 'agents (%agent-choices) 'agent 0 'project (%agent-default-project cx) 'prompt "" 'note "" 'worktree #f 'branch ""
                         'mode 0 'editing "" 'project-branch (%agent-project-branch cx)
                         'host "" 'user "" 'hosts (list) 'folder "" 'clone #t 'carry #f))
    ;; Reading the tailnet runs a program: a task, so the picker opens at once.
    (ui-task! cx %agent-picker "hosts" "agent-hosts-listed"
              (lambda () (map (lambda (h) (string-join h "\t")) (remote-hosts))))))

(define-command "agent-hosts-listed" "agents"
  "Show the machines an agent can run on in the picker: the hosts of ~/.ssh/config and the tailnet's."
  "M-x a g e n t - h o s t s - l i s t e d RET"
  (lambda (cx)
    (when (ui-state %agent-picker)
      (define hosts (command-data cx))
      (ui-update! cx %agent-picker (lambda (state) (hash-insert state 'hosts hosts))))))

;; A path without the / it ends with, but / itself; ~/ is ~.
(define (%agent-no-slash path)
  (define n (string-length path))
  (cond [(<= n 1) path]
        [(equal? (substring path (- n 1) n) "/") (%agent-no-slash (substring path 0 (- n 1)))]
        [else path]))

;; The candidates of the folder prompt on a host, a source given the input: the folder the
;; input names up to its last /, then the folders in it, each ending with / so TAB goes
;; in, and the input as typed. It lists the host each time the input changes.
;; shortcut: one ssh call per change of the input, over the shared connection; cache
;; listings by folder if it feels slow.
(define (%agent-remote-folders host)
  (lambda (input)
    (define cut (let loop ([i (- (string-length input) 1)])
                  (cond [(< i 0) -1] [(char=? (string-ref input i) #\/) i] [else (loop (- i 1))])))
    (define base (if (< cut 0) "~/" (substring input 0 (+ cut 1))))
    (define typed (if (or (equal? input "") (equal? input base)) (list) (list (list input "as typed"))))
    (define listed (with-handler (lambda (failure) (to-string failure)) (cdr (folder-list host base))))
    (append
     (list (list base (if (string? listed) listed "this folder") "directory"))
     typed
     (if (string? listed)
         (list)
         (map (lambda (name) (list (string-append base name "/") "" "directory")) listed)))))

(define-command "agent-project-chosen" "agents"
  "Put the folder chosen at the prompt in the agent picker's Project field."
  "M-x a g e n t - p r o j e c t - c h o s e n RET"
  (lambda (cx)
    (define path (prompt-answer cx))
    (when (and path (ui-state %agent-picker))
      (ui-update! cx %agent-picker (lambda (state) (hash-insert state 'project (%agent-no-slash path)))))))

(define-command "agent-folder-chosen" "agents"
  "Put the folder chosen at the prompt in the agent picker's Folder there field."
  "M-x a g e n t - f o l d e r - c h o s e n RET"
  (lambda (cx)
    (define path (prompt-answer cx))
    (when (and path (ui-state %agent-picker))
      (ui-update! cx %agent-picker (lambda (state) (hash-insert state 'folder (trim (%agent-no-slash path))))))))

;; A listed host's cells: the host as agent-terminal-launch-on! takes it, its name and what it is.
(define (%agent-host-cells line) (split-many line "\t"))

;; Where the agent runs: this machine, or a host listed (ssh config, tailnet) or typed.
(define (%agent-machine-view state editing)
  (define host (%agent-host state))
  (define hosts (take-upto (or (hash-try-get state 'hosts) (list)) 6))
  (define (choice key label detail on)
    (ui-row-button label
              (list (list (if on "  ● " "  ○ ") (if on "success" "ui-muted"))
                    (list (%agent-pad label 28) (if on "ui-heading" "ui-text"))
                    (list detail "ui-muted"))
              (list) 'key key))
  (column
   (text "Machine" 'face 'ui-muted)
   (apply column
          (cons (choice "host:-1" "This machine" "" (equal? host ""))
                (map (lambda (n line)
                       (define cells (%agent-host-cells line))
                       (choice (string-append "host:" (number->string n)) (cadr cells) (caddr cells)
                               (equal? host (car cells))))
                     (%agent-count-to (length hosts)) hosts)))
   (%agent-where "h" "Host"
                 (list (if (equal? host "")
                           (list "this machine; or ssh:name, tailscale:name, a name of ~/.ssh/config" "ui-muted")
                           (list host "link")))
                 (list) "host")
   (if (equal? editing "host")
       (ui-field "Host          " host 'key "host" 'width 40 'grow #t 'focus #t)
       (spacer 0))
   (if (equal? host "")
       (spacer 0)
       (column
        (%agent-where "u" "User"
                      (list (let ([user (%agent-get state 'user "")])
                              (if (equal? user "") (list "the one ssh would use" "ui-muted") (list user "ui-text"))))
                      (list) "user")
        (if (equal? editing "user")
            (ui-field "User          " (%agent-get state 'user "") 'key "user" 'width 40 'grow #t 'focus #t)
            (spacer 0))
        (text "A password, passphrase or host key is asked here when it starts. With tmux there, the agent keeps running when the connection drops."
              'face 'ui-muted 'wrap #t)))))

;; The rows of Where for another machine: the folder there, and what to bring to it.
(define (%agent-remote-where state)
  (define (box on) (if on "[x] " "[ ] "))
  (if (equal? (%agent-host state) "")
      (spacer 0)
      (column
       (%agent-where "f" "Folder there"
                     (list (let ([folder (%agent-get state 'folder "")])
                             (if (equal? folder "")
                                 (list "the project's path, there (~ is the home there)" "ui-muted")
                                 (list folder "link"))))
                     (list) "folder")
       (%agent-where "c" (string-append (box (%agent-get state 'clone #f)) "Clone it there")
                     (list (list "when the folder is missing" "ui-muted")) (list) "clone")
       (%agent-where "b" (string-append (box (%agent-get state 'carry #f)) "Bring my work")
                     (list (list "uncommitted changes, to a new clone or worktree" "ui-muted")) (list) "carry"))))

;; Starts a terminal agent on another machine: on a task, is it installed there, then the
;; folder (cloned, a new worktree, the uncommitted work carried); then agent-started starts
;; its terminal here, on this thread, running it there over ssh.
(define (%agent-begin-remote! cx state choice)
  (define host (%agent-login state))
  (define project (hash-ref state 'project))
  (define folder (trim (or (hash-try-get state 'folder) "")))
  (define clone (or (hash-try-get state 'clone) #f))
  (define carry (or (hash-try-get state 'carry) #f))
  (define branch (if (hash-ref state 'worktree) (trim (hash-ref state 'branch)) ""))
  (define name (list-ref choice 5))
  (define program (list-ref choice 4))
  (define mode-args (let ([modes (%agent-modes-of choice)] [n (%agent-get state 'mode 0)])
                      (if (and (> n 0) (<= n (length modes))) (cadr (list-ref modes (- n 1))) (list))))
  (ui-task! cx %agent-picker "agent" "agent-started"
            (lambda ()
              (with-handler
               (lambda (failure) (list "failed" (to-string failure)))
               (begin
                 (remote-check! host program)
                 (let ([ready (remote-prepare! host project folder clone carry branch)])
                   (append (list "terminal" name program (car ready) host) mode-args))))))
  (hash-insert state 'note (string-append "Starting " name " on " host "...")))

;; Starts a terminal agent the task readied on a host, in a terminal here.
(define (%agent-terminal-on! cx name program dir host args)
  (define found (filter (lambda (a) (equal? (car a) name)) %agent-terminal-agents))
  (with-handler
   (lambda (failure) (ui-update! cx %agent-picker (lambda (state) (hash-insert state 'note (to-string failure)))))
   (begin
     (agent-terminal-launch-on! name program (append (if (pair? found) (list-ref (car found) 2) (list)) args) dir host)
     (let ([started (%agent-terminals-start! cx)])
       (ui-close! cx %agent-picker)
       (when (pair? started)
         (display-buffer cx (car (reverse started)))
         (message! cx (string-append "Started " name " on " host " in " (car (reverse started)))))))))

;; The branch checked out where the buffer is, or "" (not asked of a project the user types).
(define (%agent-project-branch cx)
  (with-handler (lambda (failure) "") (or (git-branch cx) "")))

;; The last folder of a project's path: what it is called.
(define (%agent-project-name path)
  (define parts (filter (lambda (part) (not (equal? part ""))) (split-many path "/")))
  (if (null? parts) path (car (reverse parts))))

;; The project of the directory files are asked in, or else the one opened last.
(define (%agent-default-project cx)
  (with-handler
   (lambda (failure) "")
   (or (current-project cx)
       (let ([known (known-projects)]) (if (pair? known) (car known) "")))))

;;; The sessions: every agent that is running or ended, and what each waits for.

(define-component "agent-sessions"
  (lambda (state)
    (define rows (hash-ref state 'rows))
    (define (counted word) (length (filter (lambda (r) (equal? (list-ref r 3) word)) rows)))
    (define failed (length (filter (lambda (r) (not (equal? (list-ref r 7) ""))) rows)))
    (define (part n what) (if (= n 0) #f (string-append (number->string n) " " what)))
    (define counts
      (filter (lambda (x) x)
              (list (part (counted "running") "running") (part (counted "needs-you") "needs you")
                    (part (counted "idle") "idle") (part failed "failed"))))
    ;; A cell of padding all round, so nothing touches the window's edges.
    (framed
     (list 'border 'none 'padding 1 'gap 1)
     (row (list 'gap 3)
          (text "Agent sessions" 'face 'ui-heading)
          (text (if (null? counts) "none yet" (string-join counts " · ")) 'face 'ui-muted))
     ;; As tall as its rows, so the cards are under the table, not past an empty part.
     (framed (list 'border 'rounded)
             (ui-table "sessions" (list "State" "Agent" "Kind" "Project" "Files" "Running" "Waiting for" (if (null? %agent-held-cards) "" "Card") "Actions")
                       'label "Agent sessions"
                       'rows (max 1 (min 12 (+ (length rows) (length (agent-terminals)))))
                       'on-activate "agent-session-open"))
     (row (list 'gap 2)
          (if (car (hash-ref state 'cards)) (%agent-card (car (hash-ref state 'cards)) "border") (spacer 0))
          (if (cadr (hash-ref state 'cards)) (%agent-card (cadr (hash-ref state 'cards)) "error") (spacer 0)))
     (framed (list 'border 'rounded)
             (row (list 'gap 2)
                  (text "Mode line shows it from any buffer:" 'face 'ui-muted)
                  (let ([n (counted "needs-you")])
                    (text (list (list (if (= n 0) " no agent needs you now " (string-append " ⏸ " (number->string n) (if (= n 1) " agent needs you " " agents need you ")))
                                      (if (= n 0) "chip-muted" "chip-warning")))))
                  (text (ui-keycaps "C-c j"))
                  (text "opens this list" 'face 'ui-muted)))
     (row (list 'gap 1)
          (ui-button "Jump (RET)" 'key "open")
          (ui-button "Diff (d)" 'key "diff")
          (ui-button "Retry (r)" 'key "retry")
          (ui-button "Start another (s)" 'key "start")
          (ui-button "Stop (k)" 'key "stop")
          (ui-button "Close (x)" 'key "close"))))
  (lambda (state event)
    (define cx (ui-event-context))
    (define name (ui-event-name event))
    (cond
      [(equal? name "tick") (%agent-sessions-refresh cx state)]
      [(and (equal? name "activate") (equal? (ui-event-key event) "start")) (run-command! cx "agent-start") state]
      [(and (equal? name "activate") (equal? (ui-event-key event) "open")) (run-command! cx "agent-session-open") state]
      [(and (equal? name "activate") (equal? (ui-event-key event) "diff")) (run-command! cx "agent-full-output") state]
      [(and (equal? name "activate") (equal? (ui-event-key event) "retry")) (run-command! cx "agent-session-retry") state]
      [(and (equal? name "activate") (equal? (ui-event-key event) "stop")) (run-command! cx "agent-session-stop") state]
      [(and (equal? name "activate") (equal? (ui-event-key event) "close")) (run-command! cx "agent-session-close") state]
      [else state]))
  (hash 'rows (list) 'cards (list #f #f)))

;; How long ago, in seconds, as the list says it: 40 s, 6 min, 2 h.
(define (%agent-age seconds)
  (cond [(< seconds 60) (string-append (number->string seconds) " s")]
        [(< seconds 3600) (string-append (number->string (quotient seconds 60)) " min")]
        [else (string-append (number->string (quotient seconds 3600)) " h")]))

;; A folder by its last name, as the list shows a project.
(define (%agent-folder-name path)
  (define parts (filter (lambda (part) (not (equal? part ""))) (split-many path "/")))
  (if (null? parts) path (list-ref parts (- (length parts) 1))))

;; The state as a chip: the theme's colour behind it, as the design draws it.
(define (%agent-state-cell word)
  (list (string-append " " (%agent-chip word) " ")
        (cond [(equal? word "needs-you") "chip-warning"]
              [(equal? word "running") "chip-info"]
              [(equal? word "ended") "chip-error"]
              [else "chip-muted"])))

;; The Card cell of an agent: the board card it holds, else a quiet "link". An agent panel is
;; known by its folder, a terminal by its tab.
(define (%agent-card-cell cards folder tab)
  (define held
    (filter (lambda (c) (if (equal? tab "") (and (equal? (car c) folder) (equal? (cadr c) "")) (equal? (cadr c) tab)))
            cards))
  (cond
    ;; No board hosted (no card held anywhere): nothing to link, so nothing is drawn.
    [(null? cards) (list "" "ui-muted")]
    [(null? held)
      (list "▭ link" "ui-muted")]
    [else
      (list (string-append "▭ " (list-ref (car held) 2)) "ui-text")]))

;; The Actions cell: each key as a cap beside its label, only keys that do it in this list.
(define (%agent-actions ended failed)
  (apply append
         (map (lambda (action)
                (list (list (string-append " " (car action) " ") "vc-keycap")
                      (list (string-append " " (cadr action) "  ") "ui-muted")))
              (if failed
                  (list (list "r" "retry") (list "d" "diff") (list "x" "close"))
                  (list (list "RET" "jump") (list "d" "diff") (if ended (list "x" "close") (list "k" "stop")))))))

(define (%agent-session-row cards cells)
  (define state (%agent-state-cell (list-ref cells 3)))
  ;; Each cell names its face, or it takes the chip's from the first.
  (define (plain text) (list text "ui-text"))
  (list (list-ref cells 0) "" (car state) "" #f (cadr state)
        (plain (list-ref cells 1))
        (plain (string-append "ACP v" (list-ref cells 2)))
        (plain (%agent-folder-name (list-ref cells 4)))
        (plain (list-ref cells 5))
        (plain (if (equal? (list-ref cells 3) "ended")
                   "ended"
                   (%agent-age (or (string->number (list-ref cells 8)) 0))))
        (plain (if (equal? (list-ref cells 7) "") (list-ref cells 6) (list-ref cells 7)))
        (%agent-card-cell cards (list-ref cells 4) "")
        (%agent-actions (equal? (list-ref cells 3) "ended") (not (equal? (list-ref cells 7) "")))))

(define (%agent-terminal-row cards t)
  (ui-table-row (string-append "t:" (car t))
                (if (equal? (cadr t) "running") "● running" "✕ ended")
                (car t) "terminal" (%agent-at-host "" (if (> (length t) 2) (list-ref t 2) "")) "" "" "" (%agent-card-cell cards "" (car t)) (%agent-actions (not (equal? (cadr t) "running")) #f)))

;; A project as the list shows it, with the host it is on when not this machine.
(define (%agent-at-host folder host)
  (cond [(equal? host "") folder]
        [(equal? folder "") (string-append "@ " host)]
        [else (string-append folder " @ " host)]))

;; Cards for what the cursor is on and for the first session that failed, from the rows.
(define (%agent-session-cards cx rows)
  (define selected
    (with-handler (lambda (failure) #f) (ui-model-cursor cx %agent-list "sessions")))
  (define chosen (and selected (filter (lambda (r) (equal? (car r) selected)) rows)))
  (define failed (filter (lambda (r) (and (equal? (list-ref r 3) "ended") (not (equal? (list-ref r 7) "")))) rows))
  (define (who r) (string-append (list-ref r 1) ", " (%agent-folder-name (list-ref r 4))))
  ;; Each card is its heading, its body, and the keys it offers (a list of key and label).
  (list (if (and chosen (pair? chosen))
            (let ([r (car chosen)])
              (list (string-append "SELECTED · " (who r))
                    (cond [(not (equal? (list-ref r 6) "")) (string-append "Wants to " (list-ref r 6) ".")]
                          [else (string-append (%agent-chip (list-ref r 3)) ".")])
                    (if (equal? (list-ref r 6) "")
                        (list (list "RET" "jump") (list "d" "diff") (list "k" "stop"))
                        (list (list "y" "allow once") (list "a" "always") (list "n" "deny") (list "RET" "jump")))))
            #f)
        (if (pair? failed)
            (list (string-append "✖ ERROR · " (who (car failed)))
                  (list-ref (car failed) 7)
                  (list (list "r" "retry") (list "x" "close it") (list "RET" "jump")))
            #f)))

;; A card: a rounded box with a heading in the muted face, its body, and its keys as caps.
(define (%agent-card card face)
  (framed (list 'border 'rounded 'face face 'grow #t)
          (column
           (text (car card) 'face (if (equal? face "border") 'ui-muted (string->symbol face)))
           (text (cadr card) 'wrap #t)
           (text (apply append
                        (map (lambda (key) (list (list (string-append " " (car key) " ") "vc-keycap")
                                                 (list (string-append " " (cadr key) "  ") "ui-muted")))
                             (caddr card)))))))

;; The cards agents hold, as the last task read them: the board engine is asked off the
;; command path, and the next tick draws what it said.
(define %agent-held-cards (list))
(define %agent-cards-asked #f)

(define-command "agent-cards-read" "agents"
  "Keep the cards the agents hold, for the sessions list to show: what the task that asks the board runs."
  "M-x a g e n t - c a r d s - r e a d RET"
  (lambda (cx)
    (set! %agent-held-cards (map (lambda (line) (split-many line "\t")) (command-data cx)))
    (set! %agent-cards-asked #f)))

(define (%agent-sessions-refresh cx state)
  (define rows (acp-sessions))
  (%agent-terminals-refresh! cx)
  (unless %agent-cards-asked
    (set! %agent-cards-asked #t)
    (start-task! cx "agent cards" "agent-cards-read"
                 (lambda ()
                   (map (lambda (row) (string-join row "\t"))
                        (with-handler (lambda (failure) (list)) (%agent-cards))))))
  (define cards %agent-held-cards)
  (ui-model-set! cx %agent-list "sessions"
                 (append (map (lambda (r) (%agent-session-row cards r)) rows)
                         (map (lambda (t) (%agent-terminal-row cards t)) (agent-terminals))))
  (hash-insert (hash-insert state 'rows rows) 'cards (%agent-session-cards cx rows)))

(define-command "agent-sessions" "agents"
  "Show every agent session, what each is doing and which wait for you."
  "C-c j"
  (lambda (cx)
    (ui-open! cx "agent-sessions" %agent-list)
    (ui-every! cx %agent-list %agent-seconds "tick")
    (ui-set-state! cx %agent-list (%agent-sessions-refresh cx (hash 'rows (list) 'cards (list #f #f))))))

;; The session of the row the cursor is on, from its key (the second item of the data).
(define (%agent-session-of cx)
  (define data (command-data cx))
  (if (and (pair? data) (pair? (cdr data)) (string->number (list-ref data 1)))
      (string->number (list-ref data 1))
      (with-handler
       (lambda (failure) #f)
       (let ([selected (ui-model-cursor cx %agent-list "sessions")])
         (and selected (string->number selected))))))

;; The buffer of the agent terminal of the row the cursor is on, or #f.
(define (%agent-terminal-of cx)
  (define selected (with-handler (lambda (failure) #f) (ui-model-cursor cx %agent-list "sessions")))
  (and selected (> (string-length selected) 2) (equal? (substring selected 0 2) "t:")
       (substring selected 2 (string-length selected))))

(define-command "agent-session-open" "agents"
  "Open the panel of the agent session of the row the cursor is on; for an agent in a terminal, show its terminal."
  "M-x a g e n t - s e s s i o n - o p e n RET"
  (lambda (cx)
    (define sid (%agent-session-of cx))
    (define tab (%agent-terminal-of cx))
    (cond [sid (%agent-open! cx sid)]
          [tab (%agent-jump! cx tab)]
          [else (message! cx "No session is chosen")])))

(define-command "agent-session-stop" "agents"
  "Ask whether to end the agent session of the row the cursor is on."
  "M-x a g e n t - s e s s i o n - s t o p RET"
  (lambda (cx)
    (define sid (%agent-session-of cx))
    (if sid
        (prompt-with-data! cx (string-append "End agent session " (number->string sid) "? ")
                           "agent-session-stopped"
                           (list (list "Yes, end it" "its process ends and what it was doing is lost")
                                 (list "No" "leave it running"))
                           (list (number->string sid)))
        (message! cx "No session is chosen"))))

(define-command "agent-session-stopped" "agents"
  "End the agent session that agent-session-stop asked about, if the answer was yes."
  "M-x a g e n t - s e s s i o n - s t o p p e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (equal? (car data) "Yes, end it") (pair? (cdr data)))
      (with-handler
       (lambda (failure) (%agent-say cx failure))
       (acp-stop! (string->number (list-ref data 1)))))))

(define-command "agent-session-close" "agents"
  "Forget the ended agent session of the row the cursor is on."
  "M-x a g e n t - s e s s i o n - c l o s e RET"
  (lambda (cx)
    (define sid (%agent-session-of cx))
    (define row
      (and sid (let ([found (filter (lambda (r) (equal? (list-ref r 0) (number->string sid))) (acp-sessions))])
                 (and (pair? found) (car found)))))
    (cond
      [(not row) (message! cx "No session is chosen")]
      [(not (equal? (list-ref row 3) "ended")) (message! cx "That session has not ended: stop it first (k)")]
      [else (acp-stop! sid)])))

;;; Mentions, pause and edit of the plan, folds, resume, and the mode line.

(define (%agent-panel-update! cx procedure)
  (if (ui-state %agent-panel)
      (ui-update! cx %agent-panel procedure)
      (message! cx "Open an agent panel first (C-c a a)")))

(define (%agent-add-mention! cx mention)
  (%agent-panel-update! cx (lambda (state) (hash-insert state 'mentions (append (hash-ref state 'mentions) (list mention))))))

(define-command "agent-mention" "agents"
  "Add what the agent should look at to your message: in a buffer with a selection, that selection; otherwise a file or an open buffer, which you choose."
  "C-c a @"
  (lambda (cx)
    (define selected (%agent-selection-of cx))
    (cond
      [selected
       (%agent-add-mention! cx selected)
       (message! cx "Mentioned the selection")]
      [else (prompt! cx "Mention: " "agent-mention-kind" (list "File" "Buffer"))])))

(define-command "agent-mention-pick" "agents"
  "Mention what the user chose in the list that an @ typed in the message opens."
  "M-x a g e n t - m e n t i o n - p i c k RET"
  (lambda (cx)
    (define data (command-data cx))
    (define key (and (pair? data) (pair? (cdr data)) (cadr data)))
    (when key
     (%agent-panel-update!
     cx
     (lambda (state)
       (define value (hash-ref state 'draft))
       (define query (or (%agent-mention-token value) ""))
       (define closed
         (hash-insert (hash-insert state 'menu #f) 'draft (substring value 0 (max 0 (- (string-length value) (string-length query) 1)))))
       (cond
         [(starts-with? key "buffer:")
          (define name (substring key 7 (string-length key)))
          (hash-insert closed 'mentions (append (hash-ref closed 'mentions) (list (list "buffer" name name))))]
         [(and (equal? key "selection") %agent-selection)
          (hash-insert closed 'mentions (append (hash-ref closed 'mentions) (list %agent-selection)))]
         [else (run-command! cx "agent-mention-kind-file") closed]))))))

(define-command "agent-mention-kind-file" "agents"
  "Ask which file to mention."
  "M-x a g e n t - m e n t i o n - k i n d - f i l e RET"
  (lambda (cx)
    (prompt-file! cx "Mention file: " "agent-mention-file" (with-handler (lambda (f) "/") (string-append (project-root cx) "/")))))

(define-command "agent-mention-kind" "agents"
  "Ask which file or buffer to mention, after agent-mention asked what kind."
  "M-x a g e n t - m e n t i o n - k i n d RET"
  (lambda (cx)
    (define data (%agent-answer cx))
    (when (pair? data)
      (if (equal? (car data) "File")
          (prompt-file! cx "Mention file: " "agent-mention-file" (with-handler (lambda (f) "/") (string-append (project-root cx) "/")))
          (prompt! cx "Mention buffer: " "agent-mention-buffer" (buffer-names cx))))))

(define-command "agent-mention-file" "agents"
  "Mention the file the user chose."
  "M-x a g e n t - m e n t i o n - f i l e RET"
  (lambda (cx)
    (define path (prompt-answer cx))
    (when path
      (with-handler
       (lambda (failure) (%agent-say cx failure))
       (begin (acp-read-file path)
              (%agent-add-mention! cx (list "file" path path)))))))

(define-command "agent-mention-buffer" "agents"
  "Mention the open buffer the user chose."
  "M-x a g e n t - m e n t i o n - b u f f e r RET"
  (lambda (cx)
    (define data (%agent-answer cx))
    (when (pair? data) (%agent-add-mention! cx (list "buffer" (car data) (car data))))))

(define (%agent-newline state)
  (hash-insert (hash-insert state 'lines (append (hash-ref state 'lines) (list (hash-ref state 'draft)))) 'draft ""))

(define-command "agent-newline" "agents"
  "Start another line of the message in the agent panel (S-RET; M-RET and C-j do the same where a terminal cannot tell S-RET): RET still sends the whole of it."
  "M-x a g e n t - n e w l i n e RET"
  (lambda (cx) (%agent-panel-update! cx %agent-newline)))

(define-command "agent-pause" "agents"
  "Ask the agent to stop when the plan step that is running now ends, or take that back."
  "C-c a p"
  (lambda (cx) (%agent-with-state cx (lambda (state) (%agent-toggle-pause state)))))

(define-command "agent-edit-plan" "agents"
  "Change the steps of the plan that are left: type them separated by semicolons, and the agent is told to go on from them."
  "C-c a e"
  (lambda (cx)
    (define state (ui-state %agent-panel))
    (if (and state (pair? (%agent-of "plan" (hash-ref state 'rows))))
        (prompt-text! cx "Plan, steps separated by ; : " "agent-plan-edited"
                      (string-join (%agent-remaining (hash-ref state 'rows)) "; "))
        (message! cx "The agent has made no plan to edit"))))

(define-command "agent-plan-edited" "agents"
  "Tell the agent the plan the user wrote."
  "M-x a g e n t - p l a n - e d i t e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (when (and answer (not (equal? (trim answer) "")))
      (%agent-with-state
       cx
       (lambda (state)
         (define steps (filter (lambda (s) (not (equal? s ""))) (map trim (split-many answer ";"))))
         (hash-insert
          (%agent-try state (lambda ()
                              (acp-prompt! (hash-ref state 'sid)
                                           (string-append "Change your plan. The steps left are now, in order: "
                                                          (string-join steps "; ") ". Go on from there.")
                                           (list))))
          'pause #f))))))

(define-command "agent-fold-step" "agents"
  "Fold the output of every step of the agent's work, or unfold them all. A step's own arrow folds just that one."
  "C-c a f"
  (lambda (cx)
    (%agent-with-state
     cx
     (lambda (state)
       (define rows (hash-ref state 'rows))
       (define tools (%agent-of "tool" rows))
       (define any-open (pair? (filter (lambda (t) (not (%agent-tool-shut? state rows t))) tools)))
       (foldl (lambda (t st) (%agent-set-shut st (%agent-cell t 1) any-open)) state tools)))))

;; Sessions the agents panel remembers, to bring one back: its agent and folder and the id it saved.
(define (%agent-saved)
  (filter
   (lambda (s) s)
   (map (lambda (row)
          (define sid (string->number (car row)))
          (with-handler
           (lambda (failure) #f)
           (let ([meta (car (acp-snapshot sid))])
             (and (not (equal? (%agent-cell meta 6) ""))
                  (list (string-append (%agent-cell meta 11) " in " (%agent-cell meta 10) "  #" (%agent-cell meta 6))
                        (%agent-cell meta 11) (%agent-cell meta 10) (%agent-cell meta 6))))))
        (acp-sessions))))

(define-command "agent-resume" "agents"
  "Bring back an earlier agent session of this run: pick which, and a new session of that agent in that folder loads or resumes it."
  "C-c a r"
  (lambda (cx)
    (define saved (%agent-saved))
    (if (null? saved)
        (message! cx "No earlier agent session to resume")
        (prompt! cx "Resume: " "agent-resume-chosen" (map car saved)))))

(define-command "agent-resume-chosen" "agents"
  "Start the agent of the session the user chose again, and resume that session in it."
  "M-x a g e n t - r e s u m e - c h o s e n RET"
  (lambda (cx)
    (define data (%agent-answer cx))
    (define found (if (pair? data) (filter (lambda (s) (equal? (car s) (car data))) (%agent-saved)) (list)))
    (when (pair? found)
      (define saved (car found))
      (ui-open! cx "agent-sessions" %agent-list)
      (ui-every! cx %agent-list %agent-seconds "tick")
      (ui-set-state! cx %agent-list (%agent-sessions-refresh cx (hash 'rows (list) 'cards (list #f #f))))
      (ui-task! cx %agent-list "agent" "agent-resumed"
                (lambda ()
                  (with-handler
                   (lambda (failure) (list "failed" (to-string failure)))
                   (let ([sid (acp-start! (list-ref saved 1) (list-ref saved 2))])
                     (acp-resume! sid (list-ref saved 3))
                     (list "ok" (number->string sid)))))))))

(define-command "agent-resumed" "agents"
  "Show the session that agent-resume brought back, or say why it could not."
  "M-x a g e n t - r e s u m e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (pair? data)
      (if (equal? (car data) "ok")
          (%agent-open! cx (string->number (list-ref data 1)))
          (message! cx (list-ref data 1))))))

;; The mode line says from any buffer when agents wait for you.
(define-status-segment! "agents" 'right 6
  (lambda (cx)
    (define waiting
      (length (filter (lambda (r) (equal? (list-ref r 3) "needs-you")) (acp-sessions))))
    (and (> waiting 0)
         (list (list (string-append "⏸ " (number->string waiting)
                                    (if (= waiting 1) " agent needs you" " agents need you"))
                     "warning")
               (list "  C-c a a")))))

;; "◐ Claude step 3 of 5" in the mode line while the plan runs.
(define-status-segment! "agent-step" 'right 5
  (lambda (cx)
    (define state (ui-state %agent-panel))
    (define rows (if state (hash-ref state 'rows) (list)))
    (define steps (%agent-of "plan" rows))
    (and (pair? steps)
         (pair? (filter (lambda (s) (equal? (%agent-cell s 2) "in_progress")) steps))
         (string-append "◐ " (%agent-name rows) " step "
                        (number->string (+ 1 (%agent-completed rows))) " of " (number->string (length steps))))))

;;; Agents in terminals (M46): a coding agent such as `claude` in a Vyne terminal, started with
;;; the variable that makes its `vyne mcp` session one of a Vyne terminal. Rust (terminals.rs)
;;; queues and records the launch; this starts it, and shows the terminal again on request.

(define %agent-terminal-agents
  (list (list "Claude Code" "claude" (list))
        (list "Codex" "codex" (list))
        (list "Gemini CLI" "gemini" (list))
        (list "Copilot CLI" "copilot" (list))
        (list "Amp" "amp" (list))
        (list "Goose" "goose" (list "session"))
        (list "OpenCode" "opencode" (list))
        (list "Aider" "aider" (list))))

;; Starts every queued agent terminal in this editor. Returns the buffer names started.
(define (%agent-terminals-start! cx)
  (map (lambda (r)
         (%terminal-started! (list-ref r 0))
         (start-terminal! cx (list-ref r 0) (drop r 2) (list-ref r 1) "")
         (list-ref r 0))
       (agent-terminal-take!)))

;; Notes which agent terminals have ended, as the buffers say.
(define (%agent-terminals-refresh! cx)
  (for-each
   (lambda (t)
     (when (equal? (list-ref t 1) "running")
       (define tab (list-ref t 0))
       (cond
         [(not (member tab (buffer-names cx))) (agent-terminal-ended! tab #t)]
         [(not (process-running? cx tab)) (agent-terminal-ended! tab #f)])))
   (agent-terminals)))

(define-command "agent-terminal" "agents"
  "Start a coding agent in a terminal, in this project, with the Board's MCP server set up for it."
  "C-c a t"
  (lambda (cx)
    (prompt! cx "Agent in a terminal: " "agent-terminal-chosen" (map car %agent-terminal-agents))))

(define-command "agent-terminal-chosen" "agents"
  "Start the agent the user chose in a terminal."
  "M-x a g e n t - t e r m i n a l - c h o s e n RET"
  (lambda (cx)
    (define data (%agent-answer cx))
    (define found (if (pair? data) (filter (lambda (a) (equal? (car a) (car data))) %agent-terminal-agents) (list)))
    (when (pair? found)
      (define agent (car found))
      (with-handler
       (lambda (failure) (%agent-say cx failure))
       (begin
         (agent-terminal-launch! (car agent) (list-ref agent 1) (list-ref agent 2)
                                 (or (current-project cx) (default-directory cx)))
         (define started (%agent-terminals-start! cx))
         (when (pair? started)
           (display-buffer cx (car (reverse started)))
           (message! cx (%agent-started-text (car agent) (car (reverse started))
                                             (or (current-project cx) (default-directory cx))))))))))

;; What is said of a terminal agent started in a folder: one on another machine runs
;; there, and reports to the Board only if Vyne is there for it.
(define (%agent-started-text name tab dir)
  (define machine (remote-machine dir))
  (if machine
      (string-append "Started " name " on " (cadr machine) " in " tab)
      (string-append "Started " name " in " tab "; C-] then a key leaves it; it reports to the Board")))

(define-command "agent-terminal-start-queued" "agents"
  "Start the agent terminals asked for from outside the editor, such as the Board's start agent, and show the last."
  "M-x a g e n t - t e r m i n a l - s t a r t - q u e u e d RET"
  (lambda (cx)
    (define started (%agent-terminals-start! cx))
    (when (pair? started)
      (display-buffer cx (car (reverse started)))
      (message! cx (string-append "Started an agent in " (car (reverse started)) "; C-] then a key leaves it; it reports to the Board")))))

(define-command "agent-terminal-start-quietly" "agents"
  "Start the agent terminals the Board asked for, for cards that wait, without showing them; C-c a o shows one."
  "M-x a g e n t - t e r m i n a l - s t a r t - q u i e t l y RET"
  (lambda (cx)
    (define started (%agent-terminals-start! cx))
    (when (pair? started)
      (message! cx (string-append "The Board started an agent in " (car (reverse started)) " for a waiting card; C-c a o shows it")))))

;; The terminals of the board's agent runs (M55): each attaches to the run's host, which the
;; agent outlives the editor in. Killing the buffer only leaves the agent; C-] k asks first.
(define %agent-runs-read (list))
(define %agent-run-stopping #f)

(define (%agent-run-label row) (string-append (car row) "  " (list-ref row 2)))

(define-command "agent-run-open" "agents"
  "Open the terminal of one of the board's running agents, a goal's master or a worker: what it shows is replayed, and keys go to it. Leaving or killing the buffer leaves the agent running; C-] k stops it, after asking."
  "C-c a g"
  (lambda (cx)
    (start-task! cx "agent runs" "agent-run-open-read"
                 (lambda ()
                   (map (lambda (row) (string-join row "\t"))
                        (with-handler (lambda (failure) (list)) (%agent-runs)))))))

(define-command "agent-run-open-read" "agents"
  "Offer the board's running agents to open, as the task that asks the board read them."
  "M-x a g e n t - r u n - o p e n - r e a d RET"
  (lambda (cx)
    (define rows (filter (lambda (row) (member (list-ref row 2) (list "starting" "running")))
                         (map (lambda (line) (split-many line "\t")) (command-data cx))))
    (set! %agent-runs-read rows)
    (if (null? rows)
        (message! cx "No agent of the board is running")
        (prompt! cx "Agent to open: " "agent-run-open-chosen" (map %agent-run-label rows)))))

(define-command "agent-run-open-chosen" "agents"
  "Open the terminal of the agent run the user chose."
  "M-x a g e n t - r u n - o p e n - c h o s e n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define found (filter (lambda (row) (equal? (%agent-run-label row) answer)) %agent-runs-read))
    (when (pair? found)
      (define row (car found))
      (define name (string-append "*agent " (car row) "*"))
      (unless (and (member name (buffer-names cx)) (process-running? cx name))
        (start-terminal! cx name (list "@agent-run" (list-ref row 1)) (list-ref row 1) ""))
      (display-buffer cx name)
      (message! cx "C-] then a key is an editor key; killing this buffer leaves the agent running; C-] k stops it"))))

(define-command "agent-run-stop" "agents"
  "Stop the board agent whose terminal this is, after asking, as C-] k in it does: it is asked to quit, and its worktree is kept."
  "M-x a g e n t - r u n - s t o p RET"
  (lambda (cx)
    (set! %agent-run-stopping (buffer-name cx))
    (prompt! cx "Stop this agent? " "agent-run-stop-chosen" (list "Keep it running" "Stop it"))))

(define-command "agent-run-stop-chosen" "agents"
  "Stop the agent if the user said so."
  "M-x a g e n t - r u n - s t o p - c h o s e n RET"
  (lambda (cx)
    (when (and %agent-run-stopping (equal? (prompt-answer cx) "Stop it"))
      (signal-process! cx %agent-run-stopping "TERM")
      (message! cx "Asked the agent to quit; the board records how it ends"))
    (set! %agent-run-stopping #f)))

(define-command "agent-terminal-wake" "agents"
  "Type what the Board's wake-up asked into the agent terminals still running: a card for an agent idle at its prompt."
  "M-x a g e n t - t e r m i n a l - w a k e RET"
  (lambda (cx)
    (%agent-terminals-refresh! cx)
    (for-each
     (lambda (w)
       (define tab (car w))
       (when (and (member tab (buffer-names cx)) (process-running? cx tab))
         (send-to-process! cx tab (cadr w) #t)))
     (agent-terminal-wakes-take!))))

(define-command "agent-terminal-jump" "agents"
  "Show the terminal of an agent: the one a Board window asked for, else one you choose."
  "C-c a o"
  (lambda (cx)
    (%agent-terminals-refresh! cx)
    (define asked (agent-terminal-jump-asked))
    (define tabs (map car (agent-terminals)))
    (cond
      [(pair? asked) (%agent-jump! cx (car asked))]
      [(null? tabs) (message! cx "No agent has been started in a terminal")]
      [else (prompt! cx "Jump to terminal: " "agent-terminal-jumped" tabs)])))

(define (%agent-jump! cx tab)
  (if (member tab (buffer-names cx))
      (display-buffer cx tab)
      (message! cx (string-append tab " is not open any more"))))

(define-command "agent-terminal-jumped" "agents"
  "Show the agent terminal the user chose."
  "M-x a g e n t - t e r m i n a l - j u m p e d RET"
  (lambda (cx)
    (define data (%agent-answer cx))
    (when (pair? data) (%agent-jump! cx (car data)))))

;;; Keys.

(define-major-mode "agent-mode" "Agent"
  "Show this buffer as an agent surface."
  (list "*agent*" "*agents*"))

(define-major-mode "agent-picker-mode" "Agent"
  "Choose an agent to start: p the project, w a new worktree, m the approval mode, t the first prompt, i how to install, 1 to 9 the agent; on another machine h the host, u the user, f the folder there, c cloning it there, b bringing your work."
  (list "*agent-start*"))

(for-each
 (lambda (binding) (bind-key-in "agent-mode" (car binding) (cadr binding)))
 (list (list "y" "agent-yes")
       (list "n" "agent-no")
       (list "a" "agent-always")
       (list "A" "agent-accept-all")
       (list "R" "agent-reject-all")
       (list "d" "agent-full-output")
       (list "u" "agent-undo-turn")
       (list "p" "agent-pause")
       (list "e" "agent-edit-plan")
       (list "f" "agent-fold-step")
       (list "@" "agent-mention")
       (list "k" "agent-session-stop")
       (list "r" "agent-session-retry")
       (list "x" "agent-session-close")
       (list "s" "agent-start")
       (list "C-c C-k" "agent-stop")
       (list "M-RET" "agent-newline")
       (list "C-j" "agent-newline")
       (list "C-c m" "agent-model")))

;; The keys of the picker while it is open, as its rows show them.
(define (%agent-picker-key! command what doc key)
  (define-command command "agents" doc (string-append key)
    (lambda (cx) (ui-update! cx %agent-picker (lambda (state) (%agent-picker-do cx state what)))))
  (bind-key-in "agent-picker-mode" key command))

(%agent-picker-key! "agent-picker-project" "project" "Edit the project the picker starts the agent in." "p")
(%agent-picker-key! "agent-picker-worktree" "worktree" "Turn on or off a new worktree for the agent, and name its branch." "w")
(%agent-picker-key! "agent-picker-approval" "mode" "Choose the approval mode the agent starts in, where it takes one at its start." "m")
(%agent-picker-key! "agent-picker-prompt" "prompt" "Edit the first prompt of an agent in the panel." "t")
(%agent-picker-key! "agent-picker-install" "install" "Say how to install the agent chosen, when it is not on the PATH." "i")
(%agent-picker-key! "agent-picker-host" "host" "Edit the machine the picker starts the agent on: ssh:name, tailscale:name or a name of ~/.ssh/config." "h")
(%agent-picker-key! "agent-picker-user" "user" "Edit the user the agent runs as on another machine." "u")
(%agent-picker-key! "agent-picker-folder" "folder" "Choose the folder on the other machine, in the minibuffer from the folders there." "f")
(%agent-picker-key! "agent-picker-clone" "clone" "Turn on or off cloning the project to the other machine when the folder is missing." "c")
(%agent-picker-key! "agent-picker-carry" "carry" "Turn on or off bringing the uncommitted work to the other machine." "b")
(for-each
 (lambda (n)
   (define digit (number->string n))
   (%agent-picker-key! (string-append "agent-picker-pick-" digit) (string-append "pick-" digit)
                       (string-append "Choose agent " digit " of the picker's list.") digit))
 (%agent-count-to-from 1 10))

(bind-key "C-c a a" "agent-panel")
(bind-key "C-c a s" "agent-start")
(bind-key "C-c a t" "agent-terminal")
(bind-key "C-c a g" "agent-run-open")
(bind-key "C-c a @" "agent-mention")
(bind-key "C-c a y" "agent-yes")
(bind-key "C-c a n" "agent-no")
(bind-key "C-c a p" "agent-pause")
(bind-key "C-c a e" "agent-edit-plan")
(bind-key "C-c a f" "agent-fold-step")
(bind-key "C-c a r" "agent-resume")
(bind-key "C-c a u" "agent-undo-turn")
(bind-key "C-c a o" "agent-terminal-jump")
(bind-key "C-c j" "agent-sessions")
(bind-key "C-c C-k" "agent-stop")
(bind-key "C-c m" "agent-model")

(define-key-row! %agent-panel
  (list (list "C-c a a" "agent panel") (list "C-c C-k" "stop") (list "TAB" "fold a step") (list "C-c m" "model")
        (list "C-c j" "sessions")))
(define-key-row! %agent-picker
  (list (list "1-9" "pick an agent") (list "p" "project") (list "w" "worktree") (list "m" "approval") (list "t" "prompt")
        (list "h" "host") (list "i" "how to install") (list "RET" "start")))
(define-key-row! %agent-list
  (list (list "RET" "jump") (list "d" "diff") (list "y/a/n" "answer") (list "r" "retry") (list "k" "stop…") (list "x" "close")
        (list "s" "start another")))
