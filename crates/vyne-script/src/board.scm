;; The board's screens (M56): goals, a new goal, a goal with its master, graph and swarm, and the
;; agents, each a buffer of the editor's own window (docs/design/board-graph.md). The engine is
;; asked on tasks, through %board-call, and what it says is read with %board-read; the graph
;; is laid out in Rust and drawn here as lines of spans. Everything is worked from the keyboard.

;; %board? is start.scm's: whether this build has the board. Without it none of these
;; commands is defined, so M-x and help do not offer them.
(define (%board-command name category description example procedure)
  (when %board? (define-command name category description example procedure)))
(define %board-goals-buffer "*board: goals*")
(define %board-new-buffer "*board: new goal*")
(define %board-agents-buffer "*board: agents*")
(define %board-seconds 5)

;; A count and its noun: 1 node, 2 nodes.
(define (%board-n n word) (string-append (number->string n) " " word (if (= n 1) "" "s")))

(define (%board-goal-buffer goal) (string-append "*" goal " · goal*"))

;; A value of a hash the engine answered with, or #f.
(define (%g h k) (if (and h (hash? h)) (hash-try-get h k) #f))
(define (%n h k) (let ([v (%g h k)]) (if (number? v) v 0)))
(define (%s h k) (let ([v (%g h k)]) (cond [(string? v) v] [(number? v) (number->string v)] [else ""])))
(define (%l h k) (let ([v (%g h k)]) (if (list? v) v (list))))

(define (%board-pad text width)
  (define n (string-length text))
  (if (>= n width) (substring text 0 width) (string-append text (make-string (- width n) #\space))))

(define (%board-age seconds)
  (cond [(< seconds 60) (string-append (number->string seconds) " s")]
        [(< seconds 3600) (string-append (number->string (quotient seconds 60)) " m")]
        [else (string-append (number->string (quotient seconds 3600)) " h")]))

;; Each status: its glyph, its word, the chip's face and the face of its text.
(define %board-statuses
  (list (list "pending" "○" "pending" "chip-muted" "subtle")
        (list "ready" "◇" "ready" "chip-info" "type")
        (list "running" "⟳" "running" "chip-info" "info")
        (list "blocked" "⏸" "blocked" "chip-warning" "warning")
        (list "needs_review" "◆" "needs review" "chip-warning" "keyword")
        (list "done" "✓" "done" "chip-success" "success")
        (list "failed" "✖" "failed" "chip-error" "error")
        (list "planning" "◌" "planning" "chip-muted" "subtle")
        (list "waiting" "◌" "waiting for you" "chip-warning" "warning")
        (list "proposed" "◆" "plan proposed" "chip-warning" "keyword")
        (list "needs_you" "⏸" "needs you" "chip-warning" "warning")))

(define (%board-status word)
  (define found (filter (lambda (s) (equal? (car s) word)) %board-statuses))
  (if (null? found) (list word "·" word "chip-muted" "subtle") (car found)))

(define (%board-chip word)
  (define s (%board-status word))
  (list (string-append " " (cadr s) " " (caddr s) " ") (list-ref s 3)))

;; Keys and what they do, as caps and muted words.
(define (%board-keys pairs)
  (apply append
         (map (lambda (pair) (list (list (string-append " " (car pair) " ") "vc-keycap")
                                   (list (string-append " " (cadr pair) "  ") "ui-muted")))
              pairs)))

;; Keys and what they do, spaced evenly: a cap, its word, and room before the next.
(define (%board-hints pairs)
  (apply append
         (map (lambda (pair) (list (list (string-append " " (car pair) " ") "vc-keycap")
                                   (list (string-append " " (cadr pair) "    ") "ui-muted")))
              pairs)))

;;; Asking the engine. A task asks; the command it names gets "ok", the answer's text and the
;;; ask's number, or "error" and why.

;; The asks so far, and the number of the newest shown of each thing that is read.
(define %board-asks 0)
(define %board-shown (hash))

(define (%board-work tool args)
  (set! %board-asks (+ %board-asks 1))
  (define ask (number->string %board-asks))
  (lambda ()
    (with-handler (lambda (failure) (list "error" (to-string failure)))
                  (list "ok" (%board-call tool args) ask))))

;; Whether the answer in data to a read of what was asked for before one shown already: tasks
;; end in any order. If not, it is the newest now. A failure is never late: it is always said.
(define (%board-late? what data)
  (define ask (and (pair? data) (equal? (car data) "ok") (string->number (caddr data))))
  (cond [(not ask) #f]
        [(< ask (or (hash-try-get %board-shown what) 0)) #t]
        [else (set! %board-shown (hash-insert %board-shown what ask)) #f]))

;; Args with the size of the window the answer is shown in, for the peeks of its agents.
;; A table drops RET and SPC while no row of it is chosen: the first is, when the cursor is on none.
(define (%board-choose-first! cx buffer model keys)
  (when (and (pair? keys) (not (member (ui-model-cursor cx buffer model) keys)))
    (ui-model-view! cx buffer model (car keys) (list))))

(define (%board-sized cx args)
  (define window (current-window cx))
  (define cols (window-width cx window))
  (define rows (window-height cx window))
  (if (and cols rows) (hash-insert (hash-insert args "cols" cols) "rows" rows) args))

(define (%board-ask! cx surface tool args then)
  (if surface
      (ui-task! cx surface tool then (%board-work tool args))
      (start-task! cx tool then (%board-work tool args))))

;; The answer a command was run with, or #f having said what went wrong.
(define (%board-answer cx)
  (define data (command-data cx))
  (cond [(and (pair? data) (equal? (car data) "ok")) (%board-read (cadr data))]
        [(pair? data) (message! cx (%board-why (cadr data))) #f]
        [else #f]))

;; As %board-answer, for a command that shows what it read: #f for a late answer too.
(define (%board-newest cx what)
  (if (%board-late? what (command-data cx)) #f (%board-answer cx)))

;; An engine's refusal without the frames Scheme puts round it: `Error: Generic: "…"`.
(define (%board-why text)
  (define (without prefix text)
    (if (starts-with? text prefix) (substring text (string-length prefix) (string-length text)) text))
  (define parts (split-many text "\n"))
  (define line (without "\"" (without "Generic: " (without "Error: " (if (null? parts) text (car parts))))))
  (if (ends-with? line "\"") (substring line 0 (- (string-length line) 1)) line))

;; Does what a key asked of the engine, then says so and refreshes what shows the board.
(define (%board-act! cx tool args said)
  (set! %board-said said)
  (%board-ask! cx #f tool args "%board-acted"))

(define %board-said "")

(%board-command "%board-acted" "board"
  "Say what the board did for a key, or why it did not, and refresh the board's buffers."
  "M-x b o a r d - a c t e d RET"
  (lambda (cx)
    (define answer (%board-answer cx))
    (when answer
      (message! cx (if (%g answer "host")
                       (string-append %board-said "; the agent's host: " (%s answer "host"))
                       %board-said)))
    (%board-refresh-all! cx)))

(define (%board-refresh-all! cx)
  (define open (buffer-names cx))
  (when (member %board-goals-buffer open) (%board-goals-refresh! cx))
  (when (member %board-agents-buffer open) (%board-agents-refresh! cx))
  (when (member %board-trees-buffer open) (%board-trees-refresh! cx))
  (for-each (lambda (name) (%board-goal-refresh! cx name))
            (filter (lambda (name) (hash-try-get %board-goal-of name)) open)))

;; Opens a surface's buffer in this window, or with C-u in another. Only a command run by a
;; key can: a task's command shows a buffer beside, without the keyboard.
(define (%board-show! cx component buffer)
  (define other (prefix-argument cx))
  (unless (member buffer (buffer-names cx)) (ui-open-hidden! cx component buffer))
  (when other (use-other-window! cx))
  (display-buffer cx buffer))

;;; The mode line: `● master + 3 workers · 1 needs you`, from what the last read of the goals
;;; said; a task reads them again every few seconds while the board is on.

(define-status-segment! "board" 'right 6
  (lambda (cx)
    (define s (%board-summary))
    (and %board?
         (let ([masters (car s)] [workers (cadr s)] [need (caddr s)])
           (and (> (+ masters workers need) 0)
                (list (list (string-append "● " (if (> masters 0) "master" "no master")
                                           " + " (number->string workers)
                                           (if (= workers 1) " worker" " workers")
                                           " · " (number->string need) " need you")
                            (if (> need 0) "warning" "muted"))
                      (list "  C-c b t")))))))

;;; Goals (`C-c b t`).

(define %board-goal-rows (list))

(define-component "board-goals"
  (lambda (state)
    (framed
     (list 'border 'none 'padding 1 'gap 1)
     (row (list 'gap 3)
          (text "Goals" 'face 'ui-heading)
          (text (hash-ref state 'summary) 'face 'ui-muted)
          (ui-fill)
          (text "One master agent plans each goal and runs its workers" 'face 'subtle))
     ;; The keys are in the row at the foot of the frame, as the design has them.
     (if (= (hash-ref state 'count) 0)
         (ui-card (list)
                  (text "No goals yet" 'face 'ui-text)
                  (text (append (list (list "Start one with " "subtle")) (ui-keycaps "n")
                                (list (list "here, or " "subtle") (list " C-c b n " "vc-keycap"))
                                (list (list " from any buffer." "subtle")))))
         (framed (list 'border 'rounded)
                 (ui-table "goals" (list "Status" "Goal" "Project" "Nodes" "Needs you" "Master")
                           'label "Goals" 'rows (min 16 (hash-ref state 'count))
                           'on-activate "board-goal-open-at")))))
  (lambda (state event)
    (if (equal? (ui-event-name event) "tick")
        (begin (%board-goals-refresh! (ui-event-context)) state)
        state))
  (hash 'summary "reading…" 'count 0))

(define (%board-goals-refresh! cx)
  (%board-ask! cx %board-goals-buffer "board.goals" (hash) "%board-goals-read"))

(define (%board-goal-key goal) (string-append (%s goal "project") "\t" (%s goal "goal")))

(define (%board-goal-row goal)
  (define chip (%board-chip (%s goal "status")))
  (define (plain text) (list text "ui-text"))
  (define need (%n goal "need_you"))
  (list (%board-goal-key goal) "" (car chip) "" #f (cadr chip)
        (plain (%s goal "title"))
        (plain (%board-folder (%s goal "project")))
        (plain (string-append (number->string (%n goal "done")) " of " (number->string (%n goal "nodes")) " done"))
        (list (if (> need 0) (number->string need) "") (if (> need 0) "warning" "ui-muted"))
        (plain (if (%g goal "master") "● running" "—"))))

(define (%board-folder path)
  (define parts (filter (lambda (part) (not (equal? part ""))) (split-many path "/")))
  (if (null? parts) path (list-ref parts (- (length parts) 1))))

(%board-command "%board-goals-read" "board"
  "Show the goals as the task that asked the board read them."
  "M-x b o a r d - g o a l s - r e a d RET"
  (lambda (cx)
    (define answer (%board-newest cx "goals"))
    (when answer
      (define goals (%l answer "goals"))
      (set! %board-goal-rows goals)
      (when (member %board-goals-buffer (buffer-names cx))
        (ui-model-set! cx %board-goals-buffer "goals" (map %board-goal-row goals))
        (%board-choose-first! cx %board-goals-buffer "goals" (map %board-goal-key goals))
        (ui-update! cx %board-goals-buffer
                    (lambda (state)
                      (hash-insert
                       (hash-insert state 'count (length goals))
                       'summary
                       (string-append (%board-n (length goals) "goal") " · "
                                      (%board-n (%n answer "masters") "master") ", "
                                      (%board-n (%n answer "workers") "worker") " · "
                                      (number->string (%n answer "need_you")) " need you"))))))))

(%board-command "board-goals" "board"
  "Show the board's goals in a buffer: each with its status, its nodes and what needs you. With C-u, in another window."
  "C-c b t"
  (lambda (cx)
    (if (not %board?)
        (message! cx "The Board is off in this build")
        (begin
          (%board-show! cx "board-goals" %board-goals-buffer)
          (ui-every! cx %board-goals-buffer %board-seconds "tick")
          (%board-goals-refresh! cx)))))

;; The goal (a hash of the last read) whose row the cursor is on, or #f.
(define (%board-goal-at cx)
  (define key (ui-model-cursor cx %board-goals-buffer "goals"))
  (define data (command-data cx))
  (define chosen (if (and (pair? data) (pair? (cdr data)) (string? (list-ref data 1))) (list-ref data 1) key))
  (define found (filter (lambda (g) (equal? (%board-goal-key g) chosen)) %board-goal-rows))
  (cond [(pair? found) (car found)]
        [(pair? %board-goal-rows) (car %board-goal-rows)]
        [else #f]))

(%board-command "board-goal-open-at" "board"
  "Open the goal whose row the cursor is on in the list of goals."
  "M-x b o a r d - g o a l - o p e n - a t RET"
  (lambda (cx)
    (define goal (%board-goal-at cx))
    (if goal (%board-goal-open! cx (%s goal "project") (%s goal "goal") #f) (message! cx "No goal here"))))

(define (%board-goals-move! cx step)
  (define keys (map %board-goal-key %board-goal-rows))
  (define at (ui-model-cursor cx %board-goals-buffer "goals"))
  (define (index-of key items n) (cond [(null? items) -1] [(equal? (car items) key) n] [else (index-of key (cdr items) (+ n 1))]))
  (when (pair? keys)
    (define next (max 0 (min (- (length keys) 1) (+ (max 0 (index-of at keys 0)) step))))
    (ui-model-view! cx %board-goals-buffer "goals" (list-ref keys next) (list))))

(%board-command "board-goals-next" "board" "Move to the next goal." "j"
  (lambda (cx) (%board-goals-move! cx 1)))
(%board-command "board-goals-previous" "board" "Move to the goal before." "k"
  (lambda (cx) (%board-goals-move! cx -1)))

(%board-command "board-goals-approve" "board"
  "Approve the plan the master of the goal at the cursor proposed: its nodes are made and the swarm starts."
  "A"
  (lambda (cx)
    (define goal (%board-goal-at cx))
    (if goal (%board-approve! cx (%s goal "project") (%s goal "goal")) (message! cx "No goal here"))))

;; Approving needs the plan node, which the goal's own read names.
(define %board-approving #f)
(define (%board-approve! cx project goal)
  (set! %board-approving goal)
  (%board-ask! cx #f "board.goal_view" (hash "project" project "goal" goal) "%board-approve-read"))

(%board-command "%board-approve-read" "board"
  "Approve the plan of the goal just read, if one is proposed."
  "M-x b o a r d - a p p r o v e - r e a d RET"
  (lambda (cx)
    (define view (%board-answer cx))
    (define plan (and view (%g view "plan")))
    (cond [(not view) #f]
          [(not (and plan (%board-proposed? view)))
           (message! cx (string-append "Goal " (or %board-approving "") " has no plan waiting for you"))]
          [else (%board-act! cx "board.node_action"
                             (hash "node" (%n plan "id") "action" "accept" "by" "user")
                             "Approved the plan: the swarm starts on its ready nodes")])))

;; A goal with no master (made of an old card, or whose master did not start) is waiting for
;; the user: R starts its master, which plans it.
(%board-command "board-goals-start" "board"
  "Start the master of the goal at the cursor, which plans it: for a goal that waits for one."
  "R"
  (lambda (cx)
    (define goal (%board-goal-at cx))
    (cond
      [(not goal) (message! cx "No goal here")]
      ;; Only a waiting goal: a running master is replaced from its goal, with R there.
      [(not (equal? (%s goal "status") "waiting"))
       (message! cx (string-append (%s goal "title") " has its master: R in the goal replaces it"))]
      [else
       (%board-act! cx "board.replace_master" (hash "project" (%s goal "project") "goal" (%s goal "goal"))
                    (string-append "Started the master of " (%s goal "title")))])))

(define %board-dropping #f)
(%board-command "board-goals-drop" "board"
  "Drop the goal at the cursor, after asking: it and its context go; its branches are kept."
  "D"
  (lambda (cx)
    (define goal (%board-goal-at cx))
    (if (not goal)
        (message! cx "No goal here")
        (begin
          (set! %board-dropping goal)
          (prompt! cx (string-append "Drop goal " (%s goal "title") "? It stops "
                                     (%board-n (%n goal "agents") "agent") " and removes "
                                     (%board-n (%n goal "nodes") "node") "; branches and worktrees are kept. ")
                   "%board-goals-drop-chosen" (list "Keep it" "Drop it"))))))

(%board-command "%board-goals-drop-chosen" "board"
  "Drop the goal if the user said so."
  "M-x b o a r d - g o a l s - d r o p - c h o s e n RET"
  (lambda (cx)
    (if (and %board-dropping (equal? (prompt-answer cx) "Drop it"))
        (%board-ask! cx #f "board.remove_deliverable"
                     (hash "project" (%s %board-dropping "project") "slug" (%s %board-dropping "goal"))
                     "%board-goal-dropped")
        (set! %board-dropping #f))))

(%board-command "%board-goal-dropped" "board"
  "Say what dropping the goal stopped and removed, close its buffer, and refresh the board."
  "M-x b o a r d - g o a l - d r o p p e d RET"
  (lambda (cx)
    (define answer (%board-answer cx))
    (define goal %board-dropping)
    (set! %board-dropping #f)
    (when (and answer goal)
      ;; The goal is gone: its buffer would show a dead goal, and is not read again.
      (set! %board-goal-of (hash-remove %board-goal-of (%board-goal-buffer (%s goal "goal"))))
      (ui-close! cx (%board-goal-buffer (%s goal "goal")))
      (message! cx (string-append "Dropped goal " (%s goal "title") ": "
                                  (%board-n (%n answer "agents") "agent") " stopped, "
                                  (%board-n (%n answer "nodes") "node") " removed; "
                                  (if (> (%n answer "worktrees") 0)
                                      (string-append "branches and " (%board-n (%n answer "worktrees") "worktree")
                                                     " kept: W in the goals cleans up")
                                      "branches are kept")
                                  (if (%g answer "host") (string-append "; an agent's host: " (%s answer "host")) ""))))
    (%board-refresh-all! cx)))

(%board-command "board-refresh" "board" "Read the board again; in a goal, the focus goes to what needs you if the node in focus needs nothing." "g"
  (lambda (cx)
    (define here (%board-here cx))
    (when here (ui-update! cx (car here) (lambda (state) (hash-insert state 'seek #t))))
    (%board-refresh-all! cx)))

(define-major-mode "board-goals-mode" "Goals"
  "The board's goals: j and k move, RET opens the goal, n a new goal, A approves a proposed plan, R starts the master of a waiting goal, D drops a goal, W lists the worktrees left behind, a the agents, g refreshes; ? shows them as a menu."
  (list %board-goals-buffer))
(for-each (lambda (binding) (bind-key-in "board-goals-mode" (car binding) (cadr binding)))
          (list (list "j" "board-goals-next") (list "k" "board-goals-previous")
                (list "n" "board-new-goal") (list "A" "board-goals-approve")
                (list "D" "board-goals-drop") (list "W" "board-worktrees") (list "R" "board-goals-start") (list "a" "board-agents") (list "g" "board-refresh")
                (list "?" "board-goals-menu")))

;;; The worktrees left behind (`W` in the goals): of goals dropped or completed, and of nodes
;;; done or removed, in every project the board knows. m chooses (a table keeps SPC to itself), x removes after asking.

(define %board-trees-buffer "*board: worktrees*")
(define %board-trees (list))
(define %board-trees-chosen (list))
;; What the last removal kept, each a name and why: shown in the box until the next move or choice.
(define %board-trees-kept (list))

(define (%board-tree-name tree)
  (string-append (%s tree "goal") " · "
                 (cond [(%g tree "node") (string-append "#" (%s tree "node") " " (%s tree "title"))]
                       [(%g tree "master") "master"]
                       [else "shared by its nodes"])))

;; What it holds: text and face. Only a clean one is removed.
(define (%board-tree-state tree)
  (define unmerged (%g tree "unmerged"))
  (define commits
    (cond [(not unmerged) "commits not known"]
          [(> unmerged 0) (string-append (number->string unmerged) " unmerged commit" (if (= unmerged 1) "" "s"))]
          [else #f]))
  (cond [(%board-tree-clean? tree) (if commits (list commits "warning") (list "clean" "success"))]
        [else (list (string-append (if (equal? (%s tree "holds") "uncommitted") "uncommitted changes" "changes not known")
                                   (if commits (string-append ", " commits) ""))
                    "error")]))

(define (%board-tree-clean? tree) (equal? (%s tree "holds") "clean"))

(define (%board-tree-branch tree)
  (if (equal? (%s tree "branch") "") "detached" (%s tree "branch")))

(define (%board-tree-row tree)
  (define (plain text) (list text "ui-text"))
  (define chosen (member (%s tree "path") %board-trees-chosen))
  (list (%s tree "path") "" (if chosen "✓" " ") "" #f "success"
        (plain (%board-tree-name tree))
        (list (%s tree "why") "ui-muted")
        (%board-tree-state tree)
        (plain (%board-folder (%s tree "project")))
        (plain (%board-tree-branch tree))))

(define-component "board-worktrees"
  (lambda (state)
    (framed
     (list 'border 'none 'padding 1 'gap 1)
     (row (list 'gap 3)
          (text "Worktrees left behind" 'face 'ui-heading)
          (text (hash-ref state 'summary) 'face 'ui-muted))
     (if (= (hash-ref state 'count) 0)
         (ui-card (list)
                  (text (hash-ref state 'empty) 'face 'ui-text)
                  (text "Those of goals dropped or completed, and of nodes done or removed, show here once no agent runs in them."
                        'face 'subtle 'wrap #t))
         (framed (list 'border 'rounded)
                 (ui-table "worktrees" (list "" "Goal · node" "Why" "Holds" "Project" "Branch")
                           'label "Worktrees left behind" 'rows (min (hash-ref state 'room) (hash-ref state 'count))
                           'on-activate "board-worktrees-choose" 'on-select "%board-worktrees-show")))
     ;; The one at the cursor in full: the table cuts what does not fit.
     (if (null? (hash-ref state 'detail))
         (spacer 0)
         (framed (list 'border 'rounded)
                 (apply column (list 'gap 0)
                        (map (lambda (line) (text line 'wrap #t)) (hash-ref state 'detail)))))))
  (lambda (state event) state)
  (hash 'summary "reading…" 'count 0 'room 16 'detail (list) 'empty "Reading the worktrees…"))

(define (%board-trees-refresh! cx)
  (%board-ask! cx %board-trees-buffer "board.worktrees" (hash) "%board-worktrees-read"))

(define (%board-tree-of key)
  (define found (filter (lambda (tree) (equal? (%s tree "path") key)) %board-trees))
  (cond [(pair? found) (car found)] [(pair? %board-trees) (car %board-trees)] [else #f]))

;; The worktree (a hash of the last read) whose row the cursor, or the event, is on, or #f.
(define (%board-tree-at cx)
  (define data (command-data cx))
  (%board-tree-of (if (and (pair? data) (pair? (cdr data)) (string? (list-ref data 1)))
                      (list-ref data 1)
                      (ui-model-cursor cx %board-trees-buffer "worktrees"))))

(define (%board-trees-draw! cx tree)
  (define chosen (length %board-trees-chosen))
  ;; The rows a short window leaves once the heading, the frames and the box below have theirs.
  (define room (max 2 (min 16 (- (or (window-height cx (current-window cx)) 31) 15))))
  (ui-model-set! cx %board-trees-buffer "worktrees" (map %board-tree-row %board-trees))
  (ui-update! cx %board-trees-buffer
              (lambda (state)
                (hash-insert
                 (hash-insert
                  (hash-insert
                   (hash-insert (hash-insert state 'count (length %board-trees)) 'room room)
                   'empty "No worktrees left behind")
                  'summary (string-append (%board-n (length %board-trees) "worktree") " · "
                                          (number->string chosen) " chosen"))
                 'detail (cond [(pair? %board-trees-kept) (%board-trees-kept-lines room)]
                                [tree (%board-tree-detail tree)]
                                [else (list)])))))

;; As many as the box has room for: the rest are still chosen in the list, which says what each holds.
(define (%board-trees-kept-lines room)
  (define shown (min (if (> room 8) 2 1) (length %board-trees-kept)))
  (define more (- (length %board-trees-kept) shown))
  (append (map (lambda (one) (list (list (string-append "Kept " (car one) ": " (cadr one)) "ui-text")))
               (take %board-trees-kept shown))
          (if (> more 0)
              (list (list (list (string-append "and " (number->string more) " more, still chosen above") "ui-muted")))
              (list))))

;; One run of text a line: a line of several faces is measured wrong when it wraps, and cut.
(define (%board-tree-detail tree)
  (list (list (list (%board-tree-name tree) "ui-text"))
        (list (list (string-append (%s tree "why") " · " (car (%board-tree-state tree)) " · branch " (%board-tree-branch tree)) "ui-muted"))
        (list (list (%s tree "path") "ui-muted"))))

(%board-command "%board-worktrees-read" "board"
  "Show the worktrees left behind as the task that asked the board read them."
  "M-x b o a r d - w o r k t r e e s - r e a d RET"
  (lambda (cx)
    (define answer (%board-newest cx "worktrees"))
    (when (and answer (member %board-trees-buffer (buffer-names cx)))
      (set! %board-trees (%l answer "worktrees"))
      (define paths (map (lambda (tree) (%s tree "path")) %board-trees))
      (set! %board-trees-chosen (filter (lambda (path) (member path paths)) %board-trees-chosen))
      (%board-trees-draw! cx (%board-tree-of (ui-model-cursor cx %board-trees-buffer "worktrees"))))))

(%board-command "%board-worktrees-show" "board"
  "Show in full the worktree the cursor moved to."
  "M-x b o a r d - w o r k t r e e s - s h o w RET"
  (lambda (cx)
    (define tree (%board-tree-at cx))
    (when tree
      (set! %board-trees-kept (list))
      (ui-update! cx %board-trees-buffer
                  (lambda (state) (hash-insert state 'detail (%board-tree-detail tree)))))))

(%board-command "board-worktrees" "board"
  "List the worktrees the board left behind, of goals dropped or completed and of nodes done or removed, in every project: what each holds, and keys to remove them. With C-u, in another window."
  "W"
  (lambda (cx)
    (if (not %board?)
        (message! cx "The Board is off in this build")
        (begin
          (set! %board-trees-kept (list))
          (%board-show! cx "board-worktrees" %board-trees-buffer)
          (%board-trees-refresh! cx)))))

(define (%board-trees-move! cx step)
  (define paths (map (lambda (tree) (%s tree "path")) %board-trees))
  (define at (ui-model-cursor cx %board-trees-buffer "worktrees"))
  (define (index-of key items n) (cond [(null? items) -1] [(equal? (car items) key) n] [else (index-of key (cdr items) (+ n 1))]))
  (when (pair? paths)
    (define next (list-ref paths (max 0 (min (- (length paths) 1) (+ (max 0 (index-of at paths 0)) step)))))
    (set! %board-trees-kept (list))
    (ui-model-view! cx %board-trees-buffer "worktrees" next (list))
    (ui-update! cx %board-trees-buffer
                (lambda (state) (hash-insert state 'detail (%board-tree-detail (%board-tree-of next)))))))

(%board-command "board-worktrees-next" "board" "Move to the next worktree." "j"
  (lambda (cx) (%board-trees-move! cx 1)))
(%board-command "board-worktrees-previous" "board" "Move to the worktree before." "k"
  (lambda (cx) (%board-trees-move! cx -1)))

(%board-command "board-worktrees-choose" "board"
  "Choose the worktree at the cursor to be removed, or leave it out again." "m"
  (lambda (cx)
    (define tree (%board-tree-at cx))
    (if (not tree)
        (message! cx "No worktree here")
        (let ([path (%s tree "path")])
          (set! %board-trees-chosen
                (if (member path %board-trees-chosen)
                    (filter (lambda (one) (not (equal? one path))) %board-trees-chosen)
                    (cons path %board-trees-chosen)))
          (set! %board-trees-kept (list))
          (%board-trees-draw! cx tree)))))

(%board-command "board-worktrees-choose-clean" "board"
  "Choose every clean worktree, its commits merged too, or none if they are chosen." "a"
  (lambda (cx)
    (define clean (map (lambda (tree) (%s tree "path")) (filter (lambda (tree) (equal? (car (%board-tree-state tree)) "clean")) %board-trees)))
    (define all? (null? (filter (lambda (path) (not (member path %board-trees-chosen))) clean)))
    (set! %board-trees-chosen (if all? (list) clean))
    (set! %board-trees-kept (list))
    (%board-trees-draw! cx (%board-tree-at cx))))

(define %board-trees-removing (list))
(%board-command "board-worktrees-remove" "board"
  "Remove the chosen worktrees, or the one at the cursor if none is chosen, after asking. Their branches are kept, and so is one with uncommitted changes."
  "x"
  (lambda (cx)
    (define tree (%board-tree-at cx))
    (if (not tree)
        (message! cx "No worktree here")
        (begin
          (set! %board-trees-removing
                (if (null? %board-trees-chosen) (list (%s tree "path")) %board-trees-chosen))
          ;; The box shows the one at the cursor again, which "this" names.
          (set! %board-trees-kept (list))
          (%board-trees-draw! cx tree)
          ;; One line, short enough for a narrow window: the minibuffer cuts a longer one.
          (prompt! cx (string-append "Remove "
                                     (if (null? %board-trees-chosen)
                                         "this worktree"
                                         (%board-n (length %board-trees-removing) "chosen worktree"))
                                     "? Branches and uncommitted changes stay; ignored files go. ")
                   "%board-worktrees-remove-chosen" (list "Keep" "Remove"))))))

(%board-command "%board-worktrees-remove-chosen" "board"
  "Remove the worktrees if the user said so."
  "M-x b o a r d - w o r k t r e e s - r e m o v e - c h o s e n RET"
  (lambda (cx)
    (when (and (pair? %board-trees-removing) (equal? (prompt-answer cx) "Remove"))
      (message! cx (string-append "Removing " (%board-n (length %board-trees-removing) "worktree") "…"))
      (%board-ask! cx #f "board.remove_worktrees" (hash "paths" %board-trees-removing) "%board-worktrees-removed"))
    (set! %board-trees-removing (list))))

(%board-command "%board-worktrees-removed" "board"
  "Say how many worktrees were removed, and name those kept and why."
  "M-x b o a r d - w o r k t r e e s - r e m o v e d RET"
  (lambda (cx)
    (define answer (%board-answer cx))
    (when answer
      (set! %board-trees-kept
            (map (lambda (one)
                   (define tree (filter (lambda (tree) (equal? (%s tree "path") (%s one "path"))) %board-trees))
                   (list (if (null? tree) (%s one "path") (%board-tree-name (car tree))) (%s one "why")))
                 (%l answer "kept")))
      (define kept (length %board-trees-kept))
      ;; The message line cuts a long one, so the box names them.
      (message! cx (string-append "Removed " (%board-n (length (%l answer "removed")) "worktree")
                                  (if (> kept 0) (string-append ", kept " (number->string kept)) "")
                                  (if (= kept 1) (string-append ": " (cadr (car %board-trees-kept))) ""))))
    (%board-refresh-all! cx)))

(%board-command "board-worktrees-refresh" "board" "Read the worktrees left behind again." "g"
  (lambda (cx) (%board-trees-refresh! cx)))

(define-key-row! %board-trees-buffer
  (list (list "m" "choose") (list "a" "choose clean") (list "x" "remove") (list "g" "refresh")))

(define-major-mode "board-worktrees-mode" "Worktrees"
  "The worktrees the board left behind: j and k move, m or RET chooses one, a every clean one, x removes the chosen (asking), or the one at the cursor, g refreshes; ? shows them as a menu."
  (list %board-trees-buffer))
(for-each (lambda (binding) (bind-key-in "board-worktrees-mode" (car binding) (cadr binding)))
          (list (list "j" "board-worktrees-next") (list "k" "board-worktrees-previous")
                (list "m" "board-worktrees-choose") (list "a" "board-worktrees-choose-clean")
                (list "x" "board-worktrees-remove") (list "g" "board-worktrees-refresh")
                (list "?" "board-worktrees-menu")))

;;; A new goal (`C-c b n`): a form, and context taken from where you came from.

(define %board-agents (list (list "claude-code" "Claude Code") (list "codex" "Codex") (list "opencode" "OpenCode")))
(define %board-starts (list "After I approve it" "At once"))
(define %board-reviewers (list "The master if unmarked" "Me, every node"))
(define %board-came-from #f)

;; A step of what happens next: its number in a chip and what it is, then how it goes, and
;; the key that does it. Wrapped text stands alone on its rows, where its height is known.
(define (%board-step number tone title words . key)
  (column
   (text (list (list (string-append " " number " ") (string-append "chip-" (symbol->string tone)))
               (list (string-append "  " title) "ui-text")))
   (text words 'face 'ui-muted 'wrap #t)
   (if (null? key)
       (spacer 0)
       (text (list (list (string-append " " (car key) " ") "vc-keycap")
                   (list (string-append " " (cadr key)) "ui-muted"))))))

(define-component "board-new-goal"
  (lambda (state)
    (define items (hash-ref state 'context))
    (define note (hash-ref state 'note))
    (define folder (%board-folder (hash-ref state 'project)))
    ;; A field's label, over it as the design has them.
    (define (label words) (text words 'face 'subtle))
    (framed (list 'border 'none 'padding 1 'full #t 'on-paste-image "board-new-goal-image")
     (row (list 'gap 2 'grow #t)
          (ui-card (list 'width 96)
                   (row (list 'gap 2)
                        (text "New goal" 'face 'ui-heading)
                        (if (equal? folder "") (spacer 0) (text folder 'face 'ui-muted))
                        (ui-fill)
                        (text (append (list (list "fields  " "subtle")) (ui-keycaps "TAB S-TAB"))))
                   (spacer 1)
                   (label "TITLE")
                   (row (ui-field "Title" (hash-ref state 'title) 'key "title" 'focus #t 'grow #t
                                  'placeholder "What the goal is, in a few words"))
                   (spacer 1)
                   (label "DESCRIPTION")
                   (row (ui-field "Description" (hash-ref state 'description) 'key "description" 'grow #t 'rows 3
                                  'placeholder "What done looks like, and what the master should keep in mind"))
                   (spacer 1)
                   (row (list 'gap 1)
                        (label (string-append "CONTEXT · " (number->string (length items))))
                        (ui-fill)
                        (text (%board-hints (list (list "C-c f" "file") (list "C-c s" "selection")
                                                  (list "C-c l" "link") (list "C-c n" "note")))))
                   (if (null? items)
                       (text (if %board-came-from
                                 (string-append "Nothing yet. C-c s adds the region you came from, " (car %board-came-from))
                                 "Nothing yet: files, the selection you came from, links, notes and pasted pictures")
                             'face 'subtle)
                       (ui-list "context" 'label "Context" 'rows (min 8 (length items))))
                   (%board-start-from state)
                   (ui-grid (list 'columns 3 'gap 0)
                            (text (list (list "MASTER AGENT  " "subtle") (list " C-c p " "vc-keycap")))
                            (label "START THE PLAN")
                            (text (list (list "WHO ACCEPTS NODES  " "subtle") (list " C-c w " "vc-keycap")))
                            (ui-choice "Master agent" (map cadr %board-agents) (hash-ref state 'agent)
                                       'key "agent" 'hide-label #t)
                            (ui-choice "Start the plan" %board-starts (hash-ref state 'start)
                                       'key "start" 'hide-label #t)
                            (ui-choice "Who accepts nodes" %board-reviewers (hash-ref state 'review)
                                       'key "review" 'hide-label #t))
                   ;; The buttons stand at the foot of the card, what stops them just above.
                   (framed (list 'border 'none 'grow #t))
                   (if (equal? note "")
                       (spacer 0)
                       (text (list (list "▲" "warning" "warning") (list (string-append "  " note) "warning"))))
                   (spacer (if (equal? note "") 0 1))
                   (row (list 'gap 2)
                        (ui-button "Create and plan" 'variant 'primary 'cap "C-c C-c" 'on-activate "board-new-goal-create")
                        (ui-button "Cancel" 'cap "C-c C-k" 'on-activate "board-new-goal-cancel")))
          (framed (list 'border 'none 'grow #t)
                  (ui-card (list)
                           (label "WHAT HAPPENS NEXT")
                           (%board-step "1" 'info "A master agent plans"
                                        "It starts in a terminal of its own, reads the goal and its context, and plans a graph.")
                           (spacer 1)
                           (%board-step "2" 'warning "You approve the graph"
                                        "Or edit it, or ask for another." "A" "approves it")
                           (spacer 1)
                           (%board-step "3" 'success "It runs the swarm"
                                        "The master sends out workers and checks their work; a node marked for your review stops for you." "w" "marks one")
                           (spacer 1)
                           (separator)
                           (label "AGENTS OUTLIVE VYNE")
                           (text "The master and every worker run under hosts of their own. Quit Vyne and they keep working; it reattaches when it starts."
                                 'face 'ui-muted 'wrap #t))))))
  (lambda (state event)
    (define name (ui-event-name event))
    (define key (ui-event-key event))
    (cond
      [(and (equal? name "input") (equal? key "title")) (hash-insert state 'title (ui-event-value event))]
      [(and (equal? name "input") (equal? key "description")) (hash-insert state 'description (ui-event-value event))]
      [(and (equal? name "choose") (equal? key "agent")) (hash-insert state 'agent (string->number (ui-event-value event)))]
      [(and (equal? name "choose") (equal? key "review")) (hash-insert state 'review (string->number (ui-event-value event)))]
      [(and (equal? name "choose") (equal? key "start")) (hash-insert state 'start (string->number (ui-event-value event)))]
      [else state]))
  (hash 'project "" 'title "" 'description "" 'context (list) 'agent 0 'start 0 'review 0 'note ""
        'git "loading" 'branches (list) 'base 0))

;; The branch the goal starts from, the default one until another is chosen in the minibuffer
;; (C-c r, or RET on the field), which lists them all whole; a long name is cut in the field. A folder that is no git
;; repository has none, which is said instead.
(define (%board-start-from state)
  (define branches (hash-ref state 'branches))
  (define git (hash-ref state 'git))
  (column
   (spacer 1)
   (row (list 'gap 1)
        (text (list (list "START FROM  " "subtle") (list " C-c r " "vc-keycap")))
        (ui-fill)
        (if (null? branches) (spacer 0) (text (string-append (number->string (length branches)) (if (= (length branches) 1) " branch" " branches")) 'face 'subtle)))
   (cond
     [(equal? git "no") (text "Not a git repository: the goal has no branch to start from" 'face 'subtle 'wrap #t)]
     [(null? branches) (text "Reading the project's branches…" 'face 'subtle)]
     ;; RET on it, or C-c r, asks in the minibuffer among all the branches, whole.
     [else (row (ui-button (%board-cut (%board-new-base state) 60) 'key "base"
                           'on-activate "board-new-goal-branch"))])
   (spacer 1)))

;; The branch chosen in the form, or #f for the project's default.
(define (%board-new-base state)
  (define branches (hash-ref state 'branches))
  (and (equal? (hash-ref state 'git) "yes") (pair? branches)
       (list-ref branches (min (hash-ref state 'base) (- (length branches) 1)))))

(define (%board-context-rows items)
  (let loop ([items items] [n 0] [rows (list)])
    (if (null? items)
        (reverse rows)
        (loop (cdr items) (+ n 1)
              (cons (list (number->string n) "" (string-append (%board-pad (car (car items)) 10) (cadr (car items))))
                    rows)))))

(define (%board-new-update! cx procedure)
  (ui-update! cx %board-new-buffer procedure)
  (ui-model-set! cx %board-new-buffer "context"
                 (%board-context-rows (hash-ref (procedure (ui-state %board-new-buffer)) 'context))))

(define (%board-add-context! cx kind title body)
  (%board-new-update! cx (lambda (state)
                           (hash-insert (hash-insert state 'note "") 'context
                                        (append (hash-ref state 'context) (list (list kind title body)))))))

(%board-command "board-new-goal" "board"
  "Start a goal: a form for its title, description, context and master agent; C-c C-c makes it and starts its master. The region of the buffer you came from is offered as context. With C-u, in another window."
  "C-c b n"
  (lambda (cx)
    (cond
      [(not %board?) (message! cx "The Board is off in this build")]
      [else
       ;; What the buffer you came from has selected, for C-c s.
       (define region (and (not (member (buffer-name cx) (list %board-new-buffer %board-goals-buffer %board-agents-buffer)))
                           (%region cx)))
       (set! %board-came-from
             (and region (pair? region)
                  (let* ([range (car region)] [start (car range)] [end (cadr range)]
                         [where (or (buffer-path cx) (buffer-name cx))])
                    (list (string-append (%board-folder where) ":" (number->string (+ 1 (line-at cx start)))
                                         "–" (number->string (+ 1 (line-at cx end))))
                          (buffer-substring cx start end)))))
       (define found (with-handler (lambda (failure) "") (or (current-project cx) "")))
       ;; From the form itself (no file, so no project), the form's own project stays.
       (define kept (let ([state (and (member %board-new-buffer (buffer-names cx)) (ui-state %board-new-buffer))])
                      (if (hash? state) (hash-try-get state 'project) #f)))
       (define project (if (and (equal? found "") (string? kept)) kept found))
       (%board-show! cx "board-new-goal" %board-new-buffer)
       (ui-set-state! cx %board-new-buffer
                      (hash 'project project 'title "" 'description "" 'context (list) 'agent 0 'start 0 'review 0
                            'git (if (equal? project "") "no" "loading") 'branches (list) 'base 0
                            'note (if (equal? project "") "Open a file of the project first: the goal is made in its project" "")))
       (ui-model-set! cx %board-new-buffer "context" (list))
       ;; A form left open keeps its focus: a new goal starts at its title.
       (ui-focus! cx %board-new-buffer "title")
       (%board-ask! cx #f "board.settings" (hash) "%board-new-goal-master")
       (unless (equal? project "")
         (%board-ask! cx #f "board.branches" (hash "project" project) "%board-new-goal-branches"))])))

;; The project's branches, for the form's START FROM, the default one chosen.
(%board-command "%board-new-goal-branches" "board" "Fill the New goal form's branches in." "M-x b o a r d - n e w - g o a l - b r a n c h e s RET"
  (lambda (cx)
    ;; Read quietly: a board that cannot answer leaves the project's default, unshown.
    (define data (command-data cx))
    (define answer (and (pair? data) (equal? (car data) "ok") (%board-read (cadr data))))
    (define branches (if answer (%l answer "branches") (list)))
    (define index (let loop ([left branches] [i 0])
                    (cond [(null? left) 0]
                          [(equal? (car left) (%s answer "default")) i]
                          [else (loop (cdr left) (+ i 1))])))
    (when (and (member %board-new-buffer (buffer-names cx)) (not (%board-late? "branches" data)))
      (ui-update! cx %board-new-buffer
                  (lambda (state)
                    (hash-insert (hash-insert (hash-insert state 'git (if (and answer (%g answer "git")) "yes" "no"))
                                              'branches branches)
                                 'base index))))))

(%board-command "board-new-goal-branch" "board"
  "Choose in the minibuffer the branch the new goal starts from, among all the project's branches, the one chosen now first."
  "C-c b n C-c r"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (define state (ui-state %board-new-buffer))
    (define branches (if state (hash-ref state 'branches) (list)))
    (define index (and chosen (let loop ([left branches] [i 0])
                                (cond [(null? left) #f]
                                      [(equal? (car left) chosen) i]
                                      [else (loop (cdr left) (+ i 1))]))))
    (cond
      [(not state) (message! cx "No new goal is open")]
      [index (ui-update! cx %board-new-buffer (lambda (s) (hash-insert s 'base index)))]
      [chosen (message! cx (string-append "There is no branch " chosen))]
      [(null? branches) (message! cx (if (equal? (hash-ref state 'git) "no")
                                         "The project is not a git repository: there is no branch to choose"
                                         "The project's branches are not read yet"))]
      ;; The branch chosen now comes first, so RET keeps it.
      [else (let ([current (%board-new-base state)])
              (prompt! cx "Start from branch: " "board-new-goal-branch"
                       (cons (list current "chosen") (filter (lambda (name) (not (equal? name current))) branches))))])))

;; The master agent the board-master-agent setting names, chosen in the new goal's form.
(%board-command "%board-new-goal-master" "board" "Choose the master agent of the settings in the New goal form." "M-x b o a r d - n e w - g o a l - m a s t e r RET"
  (lambda (cx)
    ;; Read quietly: a board that cannot answer leaves the form's first agent.
    (define data (command-data cx))
    (define settings (and (pair? data) (equal? (car data) "ok") (%board-read (cadr data))))
    (define agent (and settings (%s settings "master_agent")))
    (define index (let loop ([agents %board-agents] [i 0])
                    (cond [(null? agents) #f]
                          [(equal? (caar agents) agent) i]
                          [else (loop (cdr agents) (+ i 1))])))
    (when (and index (member %board-new-buffer (buffer-names cx)) (not (%board-late? "settings" data)))
      (ui-set-state! cx %board-new-buffer (hash-insert (ui-state %board-new-buffer) 'agent index)))))

(%board-command "board-new-goal-file" "board" "Add a file to the new goal's context." "C-c b n C-c f"
  (lambda (cx)
    (define path (prompt-answer cx))
    (if path
        (%board-add-context! cx "file" (%board-folder path) path)
        (prompt-file! cx "Context file: " "board-new-goal-file" (or (hash-ref (ui-state %board-new-buffer) 'project) "")))))

(%board-command "board-new-goal-selection" "board"
  "Add the region of the buffer you came from to the new goal's context."
  "C-c b n C-c s"
  (lambda (cx)
    (if %board-came-from
        (%board-add-context! cx "text" (string-append "selection " (car %board-came-from)) (cadr %board-came-from))
        (message! cx "No region was selected where you came from"))))

(%board-command "board-new-goal-link" "board" "Add a link to the new goal's context." "C-c b n C-c l"
  (lambda (cx)
    (define link (prompt-answer cx))
    (if link
        (unless (equal? (trim link) "") (%board-add-context! cx "link" (trim link) (trim link)))
        (prompt-text! cx "Link: " "board-new-goal-link" ""))))

(%board-command "board-new-goal-note" "board" "Add a note to the new goal's context." "C-c b n C-c n"
  (lambda (cx)
    (define note (prompt-answer cx))
    (if note
        (unless (equal? (trim note) "") (%board-add-context! cx "text" "note" (trim note)))
        (prompt-text! cx "Note: " "board-new-goal-note" ""))))

(%board-command "board-new-goal-image" "board"
  "Add a pasted picture to the new goal's context: paste one (Cmd-V in the window) while the form is shown."
  "M-x b o a r d - n e w - g o a l - i m a g e RET"
  (lambda (cx)
    (define data (command-data cx))
    (if (and (pair? data) (>= (length data) 4) (not (equal? (list-ref data 3) "")))
        (%board-add-context! cx "image" (%board-folder (list-ref data 3)) (list-ref data 3))
        (message! cx "Paste a picture into the new goal's form to add it"))))

(%board-command "board-new-goal-agent" "board" "Choose the next agent to be the new goal's master." "C-c b n C-c p"
  (lambda (cx)
    (ui-update! cx %board-new-buffer
                (lambda (state) (hash-insert state 'agent (modulo (+ 1 (hash-ref state 'agent)) (length %board-agents)))))))

(%board-command "board-new-goal-review" "board" "Choose whether every node of the new goal waits for your review, or only those marked for it." "C-c b n C-c w"
  (lambda (cx)
    (ui-update! cx %board-new-buffer (lambda (state) (hash-insert state 'review (- 1 (hash-ref state 'review)))))))

(%board-command "board-new-goal-remove" "board" "Take the context item at the cursor out of the new goal." "x"
  (lambda (cx)
    (define at (string->number (ui-model-cursor cx %board-new-buffer "context")))
    (when at
      (%board-new-update! cx (lambda (state)
                               (define items (hash-ref state 'context))
                               (hash-insert state 'context
                                            (append (take items at) (drop items (min (length items) (+ at 1))))))))))

(%board-command "board-new-goal-cancel" "board" "Leave the new goal unmade." "C-c C-k"
  (lambda (cx) (ui-close! cx %board-new-buffer) (message! cx "No goal made")))

(%board-command "board-new-goal-create" "board"
  "Make the goal of the form and start its master, which plans it."
  "C-c C-c"
  (lambda (cx)
    (define state (ui-state %board-new-buffer))
    (cond
      [(not state) (message! cx "No new goal is open")]
      [(equal? (trim (hash-ref state 'title)) "")
       (ui-update! cx %board-new-buffer (lambda (s) (hash-insert s 'note "The goal needs a title")))]
      [(equal? (hash-ref state 'project) "")
       (ui-update! cx %board-new-buffer (lambda (s) (hash-insert s 'note "There is no project to make the goal in")))]
      [else
       ;; The goal's buffer is opened now, by this key, and fills in once the board has it.
       (define slug (%board-slug (trim (hash-ref state 'title))))
       (define base (%board-new-base state))
       (set! %board-making (list (hash-ref state 'project) slug))
       (ui-close! cx %board-new-buffer)
       (%board-goal-open! cx (hash-ref state 'project) slug #f)
       (%board-ask! cx #f "board.new_goal"
                    ((lambda (args) (if base (hash-insert args "base" base) args))
                     (hash "project" (hash-ref state 'project)
                          "title" (trim (hash-ref state 'title))
                          "description" (hash-ref state 'description)
                          "context" (map (lambda (item) (hash "kind" (car item) "title" (cadr item) "body" (caddr item)))
                                         (hash-ref state 'context))
                          "agent" (car (list-ref %board-agents (hash-ref state 'agent)))
                          "review_all" (= (hash-ref state 'review) 1)
                          "at_once" (= (hash-ref state 'start) 1)))
                    "%board-new-goal-made")])))

(define %board-making #f)

(%board-command "%board-new-goal-made" "board"
  "Say whether the goal the form asked for was made and its master started, and show it."
  "M-x b o a r d - n e w - g o a l - m a d e RET"
  (lambda (cx)
    (define answer (%board-answer cx))
    (define making %board-making)
    (set! %board-making #f)
    (cond
      [(not answer)
       ;; The refusal was said; the goal's buffer, which has no goal, goes.
       (when making (ui-close! cx (%board-goal-buffer (cadr making))))]
      [else
       (when making (%board-goal-refresh! cx (%board-goal-buffer (cadr making))))
       (message! cx (if (%g answer "error")
                        (string-append "Made goal " (%s answer "goal") "; its master did not start: " (%s answer "error") " (R starts it)")
                        (string-append "Made goal " (%s answer "goal") "; its master is planning")))])))

;; Six keys fit the row on one line; ? shows the rest.
(define-key-row! %board-goals-buffer
  (list (list "RET" "open") (list "n" "new goal") (list "A" "approve plan")
        (list "D" "drop") (list "a" "agents") (list "?" "all keys")))

(define-key-row! %board-agents-buffer
  (list (list "RET" "terminal") (list "SPC" "peek") (list "m" "message") (list "K" "stop")
        (list "r" "restart") (list "?" "all keys")))

(define-key-row! %board-new-buffer
  (list (list "TAB" "next field") (list "C-c f" "add file") (list "C-c s" "add selection")
        (list "C-c C-c" "create and plan") (list "C-c C-k" "cancel")))

(define-major-mode "board-new-goal-mode" "New goal"
  "A new goal: TAB and M-TAB move between the fields; C-c f, C-c s, C-c l and C-c n add a file, the region you came from, a link and a note; C-c r, or RET on START FROM, chooses in the minibuffer the branch it starts from; C-c p chooses the master; C-c w chooses whether every node waits for your review; C-c C-c makes it, C-c C-k leaves it. In the context list, f s l n p w and x (remove) work without C-c."
  (list %board-new-buffer))
(for-each (lambda (binding) (bind-key-in "board-new-goal-mode" (car binding) (cadr binding)))
          (list (list "C-c C-c" "board-new-goal-create") (list "C-c C-k" "board-new-goal-cancel")
                (list "C-c f" "board-new-goal-file") (list "C-c s" "board-new-goal-selection")
                (list "C-c l" "board-new-goal-link") (list "C-c n" "board-new-goal-note")
                (list "C-c p" "board-new-goal-agent") (list "C-c w" "board-new-goal-review") (list "C-c r" "board-new-goal-branch")
                ;; A field takes plain keys first, so these work only where nothing is typed.
                (list "f" "board-new-goal-file") (list "s" "board-new-goal-selection")
                (list "l" "board-new-goal-link") (list "n" "board-new-goal-note")
                (list "p" "board-new-goal-agent") (list "w" "board-new-goal-review") (list "x" "board-new-goal-remove")))

;;; A goal (`C-c b g`, RET on a goal): the master panel and its timeline, the graph, and the
;;; swarm. The last read of each goal is kept here, by buffer; the surface's state holds what
;;; the keys move: the node in focus, and the graph or its outline.

;; Each goal buffer's project and goal, and the last read of it.
(define %board-goal-of (hash))
(define %board-views (hash))

(define (%board-view buffer) (hash-try-get %board-views buffer))

(define (%board-goal-open! cx project goal node)
  (define buffer (%board-goal-buffer goal))
  (define fresh (not (member buffer (buffer-names cx))))
  (set! %board-goal-of (hash-insert %board-goal-of buffer (list project goal)))
  (%board-show! cx "board-goal" buffer)
  (if fresh
      (ui-set-state! cx buffer (hash 'buffer buffer 'focus node 'outline #f 'rev 0 'region "graph" 'timeline 0 'seek (not node) 'need 0))
      ;; Opened again (RET in the goals): on the node asked for, else on what needs the user.
      (ui-update! cx buffer (lambda (state) (if node (hash-insert state 'focus node) (hash-insert state 'seek #t)))))
  (ui-every! cx buffer %board-chat-seconds "tick")
  (%board-goal-refresh! cx buffer))

;; Reads on in the chat of a goal's buffer, where it is shown.
(define (%board-chat-refresh! cx buffer state)
  (define of (hash-try-get %board-goal-of buffer))
  (when (and of state (%board-chat-place state (%board-view buffer)))
    (define chat (%board-chat buffer))
    (define args (hash "project" (car of) "goal" (cadr of)))
    (define work
      (%board-work "board.goal_chat"
                   (if (hash-ref chat 'session)
                       (hash-insert (hash-insert args "session" (hash-ref chat 'session)) "from" (hash-ref chat 'to))
                       args)))
    (ui-task! cx buffer "board.goal_chat" "%board-chat-read" (lambda () (cons buffer (work))))))

(%board-command "%board-chat-read" "board"
  "Show the chat with a goal's master as the task that asked the board read it."
  "M-x b o a r d - c h a t - r e a d RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (pair? data)
      (define buffer (car data))
      (define of (hash-try-get %board-goal-of buffer))
      (cond
        [(and of (%board-late? (string-append "chat " (%board-chat-key of)) (cdr data))) #f]
        [(and of (equal? (cadr data) "ok"))
         (define key (%board-chat-key of))
         (define was (%board-chat buffer))
         (define answer (%board-read (list-ref data 2)))
         (define now (%board-chat-with was answer))
         (set! %board-chats (hash-insert %board-chats key now))
         (define open
           (filter (lambda (name)
                     (define its (hash-try-get %board-goal-of name))
                     (and its (equal? (%board-chat-key its) key) (ui-state name)))
                   (buffer-names cx)))
         (unless (equal? (hash-ref was 'version) (hash-ref now 'version))
           (for-each (lambda (name) (ui-update! cx name (lambda (state) (hash-insert state 'rev (+ 1 (hash-ref state 'rev)))))) open))
         ;; The words of an answer from a place read past since it was asked are not taken.
         (define missed (not (or (%g answer "why") (equal? (%n answer "to") (hash-ref now 'to)))))
         ;; A long message or a long absence is read a part at a time.
         (when (and (or (%g answer "more") missed) (pair? open)) (%board-chat-refresh! cx buffer (ui-state buffer)))]
        [else (message! cx (%board-why (list-ref data 2)))]))))

(define (%board-goal-refresh! cx buffer)
  (define of (hash-try-get %board-goal-of buffer))
  (when of
    (%board-measure! cx buffer)
    (%board-chat-refresh! cx buffer (ui-state buffer))
    (ui-task! cx buffer "board.goal_view" "%board-goal-read"
              (let ([work (%board-work "board.goal_view"
                                       (hash-insert (%board-sized cx (hash "project" (car of) "goal" (cadr of)))
                                                    "node_width" (%board-wanted-node-width buffer)))])
                (lambda () (cons buffer (work)))))))

;; How wide the text graph's nodes should be for the goal's window and its last read layers.
(define (%board-wanted-node-width buffer)
  (define state (ui-state buffer))
  (define view (%board-view buffer))
  (%board-text-node-width (if state (%board-state-number state 'cols 120) 120)
                          (if view (length (%l (%g view "layout") "slots")) 4)))

(%board-command "%board-goal-read" "board"
  "Show a goal as the task that asked the board read it."
  "M-x b o a r d - g o a l - r e a d RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (pair? data)
      (define buffer (car data))
      (define rest (cdr data))
      (cond
        [(%board-late? (string-append "goal " buffer) rest) #f]
        [(and (pair? rest) (equal? (car rest) "ok"))
         (define view (%board-read (cadr rest)))
         (set! %board-views (hash-insert %board-views buffer view))
         ;; The panels the board keeps, once: a toggle since then is newer than a read in flight.
         (unless %board-panels-read
           (set! %board-panels-read #t)
           (when (string? (%g view "panels"))
             (set! %board-panels (filter (lambda (p) (member p (split-many (%s view "panels") ","))) %board-all-panels))))
         ;; Drawn for another width than its window now wants (the first read, or a resize):
         ;; asked again, once, as the layers it has are known now.
         (when (and (member buffer (buffer-names cx))
                    (not (equal? (%g (%g view "layout") "node_width") (%board-wanted-node-width buffer))))
           (%board-goal-refresh! cx buffer))
         ;; The chat has its place once the goal is read.
         (when (and (member buffer (buffer-names cx)) (= (hash-ref (%board-chat buffer) 'version) 0))
           (%board-chat-refresh! cx buffer (ui-state buffer)))
         (when (member buffer (buffer-names cx))
           (ui-update! cx buffer
                       (lambda (state)
                         (define order (%l (%g view "layout") "order"))
                         (define focus (hash-ref state 'focus))
                         (define kept (hash-insert (hash-insert state 'rev (+ 1 (hash-ref state 'rev)))
                                                   'focus (if (or (%board-large? state) (member focus order) (null? order)) focus (car order))))
                         ;; Opened, or g: the focus goes to what needs the user, once; a tick
                         ;; never moves it.
                         (if (equal? (hash-try-get state 'seek) #t)
                             (let ([sought (%board-sought kept view)])
                               (%board-scrolled (hash-insert (hash-insert (hash-insert kept 'seek #f) 'need (car sought)) 'focus (cadr sought)) view))
                             kept))))]
        [(pair? rest) (message! cx (%board-why (cadr rest)))]))))

(define (%board-goal-choice g) (string-append (%s g "title") " · " (%board-folder (%s g "project"))))

(%board-command "board-goal" "board"
  "Open a goal by name: its master and timeline, its graph and its swarm of workers. With C-u, in another window. Before the goals are read, it shows the list of them."
  "C-c b g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [(not %board?) (message! cx "The Board is off in this build")]
      [chosen
       (define found (filter (lambda (g) (equal? (%board-goal-choice g) chosen)) %board-goal-rows))
       (if (pair? found)
           (%board-goal-open! cx (%s (car found) "project") (%s (car found) "goal") #f)
           (message! cx "No such goal"))]
      ;; A task's command cannot ask, so the goals read last are offered.
      [(null? %board-goal-rows) (run-command! cx "board-goals")]
      [else
       (prompt! cx "Goal: " "board-goal"
                (map (lambda (g) (list (%board-goal-choice g) (caddr (%board-status (%s g "status")))))
                     %board-goal-rows))])))

;; The timeline's rows: a glyph and face for the kind, what happened, and why.
(define (%board-event-look kind data)
  (cond
    [(equal? kind "decision") (list "→" "accent" (string-append (%s data "tool") ": " (%s data "reason")))]
    [(equal? kind "user_action") (list "◆" "keyword" (string-append "You: " (if (equal? (%s data "action") "Cancel") "remove" (string-downcase (%board-words (%s data "action"))))))]
    [(equal? kind "master.replaced") (list "↻" "warning" "Master started again")]
    [(equal? kind "message") (list "✉" "info" (if (%g data "from_run") "Message from an agent" "Message to an agent"))]
    [(equal? kind "node.merged") (list "✓" "success" "Merged into the goal's branch")]
    [(equal? kind "conflict") (list "⇄" "error" "Merge conflict")]
    [(equal? kind "overlap") (list "⇄" "warning" "Overlap of files")]
    [(equal? kind "new_work") (list "+" "info" "New work reported")]
    [(equal? kind "node.added") (list "+" "subtle" "Node added")]
    [(equal? kind "plan.submitted") (list "◆" "keyword" "Plan proposed")]
    [(equal? kind "plan.approved") (list "◆" "success" "Plan approved")]
    [(starts-with? kind "run.") (list "↻" "subtle" (string-append "Run " (substring kind 4 (string-length kind))))]
    [(equal? kind "dispatch.failed") (list "✖" "error" "A worker did not start")]
    ;; A step in its own words, as its agent reported it.
    [(equal? kind "step.reported")
     (list (if (equal? (%s data "status") "failed") "✖" "▪") (if (equal? (%s data "status") "failed") "error" "info")
           (string-append (if (equal? (%s data "agent") "") "" (string-append (%s data "agent") ": "))
                          (if (equal? (%s data "title") "") "Step reported" (%s data "title"))))]
    ;; Any other kind in words: step.reported reads "Step reported".
    [else (let ([words (%board-words kind)])
            (list "·" "subtle" (if (equal? words "") kind
                                   (string-append (string-upcase (substring words 0 1)) (substring words 1 (string-length words))))))]))

;; A name in words: its dots and underscores as spaces, a space before each capital but the
;; first (SendBack reads "Send Back").
(define (%board-words name)
  (let loop ([cs (string->list name)] [first #t] [out (list)])
    (cond [(null? cs) (list->string (reverse out))]
          [(or (char=? (car cs) #\.) (char=? (car cs) #\_)) (loop (cdr cs) #f (cons #\space out))]
          [(and (not first) (let ([one (list->string (list (car cs)))]) (not (equal? one (string-downcase one))))) (loop (cdr cs) #f (cons (car cs) (cons #\space out)))]
          [else (loop (cdr cs) #f (cons (car cs) out))])))

(define (%board-timeline-rows view)
  (map (lambda (event)
         (define look (%board-event-look (%s event "kind") (%g event "data")))
         (define node (%g event "node"))
         (list (string-append (number->string (%n event "id")) (if node (string-append ":" (number->string node)) ""))
               ""
               ;; When, the node it is about (RET goes to it), then what.
               (string-append (%board-pad (%board-age (%n event "ago_s")) 5) " "
                              (if node (string-append "#" (number->string node) " ") "")
                              (caddr look))
               (car look) #f (cadr look)))
       (%l view "timeline")))

;; The node of the view by id, and the run working on it, if any.
(define (%board-node view id)
  (define found (filter (lambda (n) (equal? (%g n "id") id)) (append (%l view "nodes") (%l view "proposed"))))
  (if (null? found) #f (car found)))

;; A proposed plan's item #N has the id -N.
(define (%board-item? id) (and (number? id) (< id 0)))
(define (%board-number id) (number->string (abs id)))
(define %board-item-says "Not a node yet: the plan is proposed")
(define (%board-run-of view id)
  (define found (filter (lambda (r) (and (equal? (%g r "node") id)
                                         (not (equal? (%s r "role") "master"))
                                         (member (%s r "state") (list "starting" "running"))))
                        (%l view "runs")))
  (if (null? found) #f (car found)))
;; The engine says it of the master (master_json), not of the goal.
(define (%board-held? view) (%g (%g view "master") "held"))
(define (%board-master-run view)
  (define found (filter (lambda (r) (and (equal? (%s r "role") "master") (member (%s r "state") (list "starting" "running"))))
                        (%l view "runs")))
  (if (null? found) #f (car found)))

;; Who accepts a node once it is done, as the engine says it: the user (the node is marked for
;; their review, or the settings say so, or no master can) or the goal's master.
(define (%board-mine? node) (equal? (%s node "reviewer") "user"))
(define (%board-to-review? node) (and (equal? (%s node "shown") "needs_review") (not (equal? (%s node "reviewer") "master"))))
(define (%board-with-master? node) (and (equal? (%s node "shown") "needs_review") (equal? (%s node "reviewer") "master")))
(define (%board-review-words node)
  (define why (%s node "reviewer_why"))
  (cond
    [(not (%board-mine? node)) "the master accepts it (w marks it for your review)"]
    [(equal? why "mark") "waits for you: marked for your review (w takes the mark off)"]
    [(equal? why "setting") "waits for you: M-x board-who-accepts says you accept every node"]
    [(equal? why "paths") "waits for you: it touches paths you keep (M-x board-who-accepts)"]
    [(equal? why "held") "waits for you: the master is held (H lets it go)"]
    [(equal? why "paused") "waits for you: the master is paused"]
    [else "waits for you: no master runs to accept it (R starts one)"]))

;; Whether an unfinished node will stop for the user once it is done.
(define (%board-stops? node) (and (%board-mine? node) (not (equal? (%s node "shown") "needs_review"))))

;; A node's second line: that it will wait for the user, where it will, then its worker's live
;; state, or its status.
(define (%board-node-second view node)
  (define line (%board-node-state view node))
  (if (%board-stops? node)
      (string-append "  ◆ you review · " (substring line 2 (string-length line)))
      line))
(define (%board-node-state view node)
  (define run (%board-run-of view (%g node "id")))
  (cond
    [(%g node "proposed")
     (define files (%l node "files"))
     (string-append "  " (if (%g node "agent") (%s node "agent") "engine's choice")
                    (if (null? files) "" (string-append " · " (string-join files ", "))))]
    [run (string-append "  " (%s run "agent") " · " (if (%g run "paused") "paused" (%s run "live")))]
    [(%board-with-master? node) "  the master reviews it"]
    [(equal? (%s node "shown") "needs_review") "  waits for review: a / b"]
    [(> (%n node "attempt") 1) (string-append "  attempt " (number->string (%n node "attempt")))]
    [else (string-append "  " (caddr (%board-status (%s node "shown"))))]))

;; The graph's lines as spans: nodes in their status's face, the one in focus selected.
(define (%board-graph-lines view focus)
  (define layout (%g view "layout"))
  (map (lambda (line)
         (map (lambda (span)
                (define text (list-ref span 0))
                (define part (list-ref span 1))
                (define id (list-ref span 2))
                (cond
                  [(equal? part "node")
                   (define node (%board-node view id))
                   (define look (%board-status (%s node "shown")))
                   (define width (string-length text))
                   (if (= (list-ref span 3) 0)
                       (list (%board-pad (string-append (cadr look) (substring text 1 width)) width)
                             (if (equal? id focus) "ui-selected" (list-ref look 4)))
                       (list (%board-pad (%board-node-second view node) width)
                             (cond [(equal? id focus) "ui-selected"] [(%board-stops? node) "keyword"] [else "ui-muted"])))]
                  [(equal? part "edge") (list text "subtle")]
                  [(equal? part "dashed") (list text "ui-muted")]
                  [else (list text "ui-text")]))
              line))
       (%l layout "lines")))

;;; Room on the goal screen. Nothing is drawn past the window: the screen is measured from the
;;; window that shows it (kept in the state as 'cols and 'rows), the master panel and the graph
;;; take what the header, the swarm and the keys leave, and the timeline and the graph show the
;;; part of themselves that fits and say what is above, below or beside it.

(define (%board-clamp v lo hi) (max lo (min hi v)))
(define (%board-state-number state key otherwise)
  (let ([v (hash-try-get state key)]) (if (number? v) v otherwise)))

;; The size of the window that shows a buffer, else the current window's: (cols rows).
(define (%board-window-size cx buffer)
  (define shown (filter (lambda (w) (equal? (window-buffer cx w) buffer)) (window-ids cx)))
  (define window (if (null? shown) (current-window cx) (car shown)))
  (list (or (window-width cx window) 120) (or (window-height cx window) 40)))

;; Keeps the size of a goal's window in its state, when it changed.
(define (%board-measure! cx buffer)
  (define size (%board-window-size cx buffer))
  (define state (ui-state buffer))
  (when (and state (not (and (equal? (hash-try-get state 'cols) (car size))
                             (equal? (hash-try-get state 'rows) (cadr size)))))
    (ui-update! cx buffer (lambda (s) (hash-insert (hash-insert s 'cols (car size)) 'rows (cadr size))))))

;;; The panels the user shows: the master's card with its timeline, the graph and the agents.
;;; T t, T g and T a show or hide each; the board keeps the choice (its setting goal_panels),
;;; read when a goal is first opened.
(define %board-all-panels (list "timeline" "graph" "agents"))
(define %board-panels %board-all-panels)
(define %board-panels-read #f)
(define (%board-shown? name) (if (member name %board-panels) #t #f))

;; The master's card: a share of the window beside the graph, all of it without the graph.
(define (%board-master-width cols)
  (cond [(not (%board-shown? "timeline")) 0]
        [(not (%board-shown? "graph")) (max 24 (- cols 2))]
        [else (%board-clamp (quotient (* cols 3) 10) 24 44)]))
;; The graph panel's columns inside its border: the window less the padding, the master and the gap.
(define (%board-graph-cols cols)
  (max 12 (- cols 2 (if (%board-shown? "timeline") (+ (%board-master-width cols) 4) 2))))
;; How wide the text graph draws a node: a share of the panel, between 16 and 40.
(define (%board-text-node-width cols layers)
  (%board-clamp (- (quotient (+ (%board-graph-cols cols) 5) (max 1 layers)) 5) 16 40))

;; Lines no wider than width, broken between words, a word too long broken where the line ends.
(define (%board-wrap text width)
  (define room (max 1 width))
  (let loop ([words (filter (lambda (w) (not (equal? w ""))) (split-many text " "))] [line ""] [out (list)])
    (if (null? words)
        (reverse (if (equal? line "") out (cons line out)))
        (let* ([word (car words)]
               [joined (if (equal? line "") word (string-append line " " word))])
          (cond
            [(<= (string-length joined) room) (loop (cdr words) joined out)]
            [(not (equal? line "")) (loop words "" (cons line out))]
            [else (loop (cons (substring word room (string-length word)) (cdr words)) ""
                        (cons (substring word 0 room) out))])))))

;; At most n lines of the text wrapped to width, the last cut with … if there is more.
(define (%board-wrap-at-most text width n)
  (define lines (%board-wrap text width))
  (if (<= (length lines) n)
      lines
      (append (take lines (- n 1)) (list (%board-cut (string-join (drop lines (- n 1)) " ") width)))))

;; The items of a list from start, at most count of them.
(define (%board-part items start count)
  (define rest (if (>= start (length items)) (list) (drop items start)))
  (take rest (max 0 (min count (length rest)))))

;; The columns from..from+count of a line of spans (text face).
(define (%board-slice spans from count)
  (let loop ([spans spans] [at 0] [out (list)])
    (if (null? spans)
        (reverse out)
        (let* ([text (car (car spans))]
               [n (string-length text)]
               [start (max from at)]
               [end (min (+ from count) (+ at n))])
          (loop (cdr spans) (+ at n)
                (if (< start end) (cons (list (substring text (- start at) (- end at)) (cadr (car spans))) out) out))))))

;; Keys and what they do, packed into as few lines as fit width.
(define (%board-key-lines pairs width)
  (define (wide pair) (+ (string-length (car pair)) (string-length (cadr pair)) 5))
  (let loop ([pairs pairs] [line (list)] [used 0] [out (list)])
    (cond
      [(null? pairs) (reverse (if (null? line) out (cons (%board-keys (reverse line)) out)))]
      [(and (pair? line) (> (+ used (wide (car pairs))) width))
       (loop pairs (list) 0 (cons (%board-keys (reverse line)) out))]
      [else (loop (cdr pairs) (cons (car pairs) line) (+ used (wide (car pairs))) out)])))

;; The keys at the foot: ? for all of them, then the few that fit what is in focus.
;; While the chat's field is typed in, its own: the others would be typed.
(define %board-field-pairs (list (list "RET" "send to the master") (list "ESC" "leave the field") (list "PgUp PgDn" "scroll")))
(define (%board-foot-pairs state view)
  (if (equal? (hash-try-get state 'typing) #t) %board-field-pairs (%board-focus-pairs state view)))
(define (%board-focus-pairs state view)
  (define focus (hash-try-get state 'focus))
  (define node (and focus (%board-node view focus)))
  (define shown (if node (%s node "shown") ""))
  (define region (hash-try-get state 'region))
  (append
   (list (list "?" "all keys"))
   ;; A hidden panel says how it comes back.
   (map (lambda (name) (list (string-append "T " (substring name 0 1)) (string-append name " (hidden)")))
        (filter (lambda (name) (not (%board-shown? name))) %board-all-panels))
   (cond
     [(equal? region "master") (list (list "j k" "scroll") (list "RET" "go to its node") (list "t" "the whole timeline"))]
     [(equal? region "agents") (list (list "j k" "choose") (list "RET" "go to its node") (list "o" "terminal") (list "m" "message"))]
     [(not node) (list (list "RET" "detail"))]
     [(%board-item? focus) (list (list "RET" "detail") (list "w" (if (%g node "user_review") "let the master accept" "wait for my review")))]
     [else
      (append
       (if (%board-question-of view focus) (list (list "y" "answer")) (list))
       (cond [(equal? shown "needs_review") (list (list "a" "accept") (list "b" "send back"))]
             [(member shown (list "failed" "blocked")) (list (list "r" "retry"))]
             [else (list)])
       (if (%board-run-of view focus) (list (list "o" "terminal") (list "m" "message")) (list))
       (list (list "RET" "detail") (list "h j k l" "move")))])
   (list (list "i" "type to the master") (list "n" "next need") (list "TAB" "next panel"))))

;; The line of the master's Remote Control: on with its link, being turned on, or why it could
;; not be; #f when it is off. Cut to width: C s shows it whole.
(define (%board-remote-line view width)
  (define remote (%g view "remote"))
  (define state (%s remote "state"))
  (define link (%s remote "link"))
  (define why (%s remote "why"))
  (define (line chip face words keys)
    (define room (- width (string-length chip) 4 (apply + (map (lambda (k) (+ (string-length (car k)) (string-length (cadr k)) 5)) keys))))
    (%board-slice (append (list (list (string-append " " chip " ") face) (list (string-append "  " (%board-cut words (max 8 room)) "  ") "ui-muted"))
                          (%board-keys keys))
                  0 width))
  (cond
    [(equal? (%g remote "leaving") #t)
     (line "◉ Remote Control" "chip-warning" "choose Disconnect this session in the master's terminal" (list (list "o" "terminal")))]
    [(equal? state "on")
     (line "◉ Remote Control on" "chip-info" (if (equal? link "") "its link comes with the master's next step" link)
           (if (equal? link "") (list (list "C c" "turn off")) (list (list "C y" "copy") (list "C o" "open") (list "C c" "turn off"))))]
    [(not (equal? why ""))
     (line "Remote Control" "chip-warning" why (list (list "C s" "in full") (list "C c" "try again")))]
    [(equal? state "asked") (line "◌ Remote Control" "chip-info" "connecting…" (list))]
    [else #f]))

(define (%board-workers view)
  (filter (lambda (r) (and (not (equal? (%s r "role") "master"))
                           (member (%s r "state") (list "starting" "running"))))
          (%l view "runs")))

;; How the screen's rows and columns are shared out. The panels take at least 5 rows: more, and
;; a window of 14 rows would lose its keys below the last row (a live test, 2026-12-18).
(define %board-agent-most 6)
(define (%board-geometry state view)
  (define cols (%board-state-number state 'cols 120))
  (define rows (%board-state-number state 'rows 40))
  (define inner (max 10 (- cols 2)))
  (define runs (%board-agent-runs view))
  (define main? (or (%board-shown? "timeline") (%board-shown? "graph")))
  (define agents? (%board-shown? "agents"))
  ;; The proposal's banner, and the line of the master's Remote Control where there is room.
  (define remote? (and (>= rows 20) (%board-remote-line view inner) #t))
  (define banner (+ (if (%board-proposed? view) 1 0) (if remote? 1 0)))
  ;; The agents' line (or the line that says every panel is hidden) is there unless the main
  ;; row is and the agents are hidden.
  (define line (if (or agents? (not main?)) 1 0))
  ;; Between the header, the banner, the main row, the agents' line and the keys.
  (define gaps (+ banner (if main? 1 0) line 1))
  ;; The padding, the header, the banner's lines and the agents' line.
  (define fixed (+ 2 1 banner line))
  ;; The keys are one line; ? shows them all. A short window also leaves out the gaps between
  ;; the header, the panels, the agents and the keys: the master's card needs 8 rows, which a
  ;; 640 by 480 window has only without them.
  ;; The same for the chat with the master, which takes up to about half of what is left when the
  ;; main row keeps 12 rows and it has 9: beside the agents' list in a wide window, under it in a
  ;; narrow one.
  (define want (min (length runs) %board-agent-most))
  (define side (>= inner 100))
  (define least (- (if side 9 (+ 11 want)) 1))
  (define (chat-fits? left) (and agents? (>= (if main? (- left 12) left) least)))
  (define loose (- rows fixed gaps 1))
  (define tight (and main? (or (< loose 12) (and (not (chat-fits? loose)) (chat-fits? (- rows fixed 1))))))
  (define keys (list (car (%board-key-lines (%board-foot-pairs state view) inner))))
  (define gap (if tight 0 1))
  (define left (- rows fixed (* gap gaps) (length keys)))
  ;; The agents' panel: its border and a line an agent when the main row keeps 14 rows (all
  ;; the room when the main row is hidden); else their one line.
  (define list-height (+ 2 want))
  (define chat? (chat-fits? left))
  (define extra (cond [(not chat?) 0] [main? (max least (min (- left 13) (quotient left 2)))] [else left]))
  (define list-w (if (and chat? side) (%board-clamp (quotient (* inner 36) 100) 36 64) inner))
  (define agent-rows (cond [(not agents?) 0]
                           [chat? (if side (- extra 1) want)]
                           [(not main?) (max 0 (- left 1))]
                           [(>= (- left 1 want) 14) want]
                           [else 0]))
  (hash 'cols cols 'inner inner 'remote remote? 'keys keys 'tight tight 'gap gap 'main? main?
        'agent-rows agent-rows 'side (and chat? side) 'list-w list-w
        ;; The chat's card, its border too; 0 for none.
        'chat-rows (cond [(not chat?) 0] [side (+ 1 extra)] [else (- (+ 1 extra) list-height)])
        'chat-w (if side (- inner list-w 2) inner)
        'main (if main? (max 5 (- left (cond [chat? extra] [(> agent-rows 0) (+ 1 agent-rows)] [else 0]))) 0)
        'master-w (%board-master-width cols) 'graph-cols (%board-graph-cols cols)))

;; Where a node is in the layout's slots: (layer slot), or #f.
(define (%board-place-of slots id)
  (let loop ([layers slots] [l 0])
    (cond [(or (not id) (null? layers)) #f]
          [(member id (car layers))
           (list l (let find ([items (car layers)] [i 0]) (if (equal? (car items) id) i (find (cdr items) (+ i 1)))))]
          [else (loop (cdr layers) (+ l 1))])))

(define (%board-index-of items x)
  (let find ([items items] [i 0]) (cond [(null? items) 0] [(equal? (car items) x) i] [else (find (cdr items) (+ i 1))])))

;; The first of visible items to show so that at stays in view, moving as little as it can from first.
(define (%board-scroll-to first at visible)
  (max 0 (min at (max first (+ (- at visible) 1)))))

;; The focused node's detail under the graph: its whole title (two lines at most) and its state.
(define (%board-detail-lines view focus width . tight)
  (define node (and focus (%board-node view focus)))
  (if (not node)
      (list)
      (let ([look (%board-status (%s node "shown"))])
        (append (map (lambda (line) (list (list line "ui-text")))
                     (%board-wrap-at-most (string-append "#" (%board-number focus) " " (%s node "title")) width
                                          (if (and (pair? tight) (car tight)) 1 2)))
                (list (list (list (string-append (cadr look) " " (caddr look) " ·") (list-ref look 4))
                            (list (%board-cut (%board-node-second view node) (max 1 (- width (string-length (caddr look)) 4))) "ui-muted")))))))

;; The window paints the graph in tenths of a cell ('grid 10); these are its sizes, and how many
;; layers and slots fit the panel.
(define (%board-canvas-geometry view geo graph-rows)
  (define slots (%l (%g view "layout") "slots"))
  (define layers (max 1 (length slots)))
  (define gc (hash-ref geo 'graph-cols))
  (define cw (%board-clamp (- (quotient (+ gc 2) layers) 3) 20 44))
  (define pitch-cols (+ cw 3))
  (define tc (- cw 4))
  (define tall (pair? (filter (lambda (id) (> (string-length (%s (%board-node view id) "title")) tc))
                              (%l (%g view "layout") "order"))))
  (define height (if tall 34 24))
  (hash 'card (* cw 10) 'chars tc 'height height 'pitch (* pitch-cols 10) 'slot (+ height 6)
        'layers (max 1 (quotient (+ gc 2) pitch-cols))
        'slots (max 1 (quotient (- (* graph-rows 10) 6) (+ height 6)))))

;; The text graph's: a node as wide as the engine drew it, and three rows to a slot.
(define (%board-text-geometry view geo graph-rows)
  (define nw (let ([w (%g (%g view "layout") "node_width")]) (if (number? w) w 24)))
  (hash 'pitch (+ nw 5)
        'layers (max 1 (quotient (+ (hash-ref geo 'graph-cols) 5) (+ nw 5)))
        'slots (max 1 (quotient (+ graph-rows 1) 3))))

;; The graph's rows: the main row less the panel's border, the legend (not in a short window) and
;; the detail lines.
(define (%board-graph-rows geo view focus)
  (max 2 (- (hash-ref geo 'main) 2 (if (hash-ref geo 'tight) 0 1) (length (%board-detail-lines view focus (hash-ref geo 'graph-cols) (hash-ref geo 'tight))))))

;; Where a kept scroll starts, moved as little as keeps the node at `at` in view.
(define (%board-shown-from state key at sizes)
  (define was (let ([v (hash-try-get state key)]) (if (list? v) v (list 0 0))))
  (if at
      (list (%board-scroll-to (car was) (car at) (hash-ref sizes 'layers))
            (%board-scroll-to (cadr was) (cadr at) (hash-ref sizes 'slots)))
      (list 0 0)))

;; The state with where the canvas, the text and the outline start kept, so that the next move
;; scrolls only when the focus would leave the view. The keys that move the focus call it.
(define (%board-scrolled state view)
  (define focus (hash-ref state 'focus))
  (define geo (%board-geometry state view))
  (define rows (%board-graph-rows geo view focus))
  (define at (%board-place-of (%l (%g view "layout") "slots") focus))
  (define index (%board-index-of (%l (%g view "layout") "order") focus))
  (hash-insert (hash-insert (hash-insert state 'scroll-canvas (%board-shown-from state 'scroll-canvas at (%board-canvas-geometry view geo rows)))
                            'scroll-text (%board-shown-from state 'scroll-text at (%board-text-geometry view geo rows)))
               'scroll-outline (%board-scroll-to (%board-state-number state 'scroll-outline 0) index rows)))

;; What a part of the graph leaves out: "◂ 2 left", "1 right ▸", "▴ 1 above", "4 below ▾".
(define (%board-left-out first visible total first-row rows all-rows)
  (define (said n words) (if (> n 0) (list (string-append (number->string n) words)) (list)))
  (append (if (> first 0) (list (string-append "◂ " (number->string first) " left")) (list))
          (said (- total first visible) " right ▸")
          (if (> first-row 0) (list (string-append "▴ " (number->string first-row) " above")) (list))
          (said (- all-rows first-row rows) " below ▾")))

(define (%board-count n) (let loop ([i (- n 1)] [found (list)]) (if (< i 0) found (loop (- i 1) (cons i found)))))

(define (%board-cut text width)
  (cond [(<= (string-length text) width) text]
        [(< width 1) ""]
        [else (string-append (substring text 0 (- width 1)) "…")]))

(define (%board-trim-left text)
  (if (and (> (string-length text) 0) (equal? (substring text 0 1) " "))
      (%board-trim-left (substring text 1 (string-length text)))
      text))

;; Points of a curve leaving (xa ya) level and coming into (xb yb) level: a cubic with both
;; handles at the middle x, in 8 steps.
(define (%board-curve xa ya xb yb)
  (define xm (quotient (+ xa xb) 2))
  (apply append
         (map (lambda (i)
                (define u (- 8 i))
                (list (quotient (+ (* u u u xa) (* 3 u i (+ u i) xm) (* i i i xb)) 512)
                      (quotient (+ (* (+ (* u u u) (* 3 u u i)) ya) (* (+ (* 3 u i i) (* i i i)) yb)) 512)))
              (list 1 2 3 4 5 6 7 8))))

;; The graph as a window paints it (docs/design/board-graph.md, "The graph"): a rounded card
;; per node, layers left to right, and each edge a curve through the slots it crosses, solid
;; from a done node, dashed while it waits, accent at the node in focus. Units are tenths of a
;; column across and of a row up ('grid 10). A card is as wide as the panel's share for a layer
;; (20 to 44 columns), and a title too long for one line takes two. The bounds are the part of
;; the graph that fits the panel, from first (layer slot). A client that draws cells gets
;; `otherwise` instead.
(define (%board-graph-canvas view focus otherwise sizes first rows width)
  (define layout (%g view "layout"))
  (define slots (%l layout "slots"))
  (define paths (%l layout "paths"))
  (define card (hash-ref sizes 'card))
  (define card-height (hash-ref sizes 'height))
  (define pitch (hash-ref sizes 'pitch))
  (define slot-pitch (hash-ref sizes 'slot))
  (define chars (hash-ref sizes 'chars))
  (define deepest (apply max (cons 1 (map length slots))))
  (define top (+ 20 (* deepest slot-pitch)))
  (define (left layer) (+ 10 (* layer pitch)))
  (define (down slot) (+ 12 (* slot slot-pitch)))
  (define (middle slot) (- top (down slot) (quotient card-height 2)))
  (define first-layer (car first))
  (define first-slot (cadr first))
  (define view-left (- (left first-layer) 10))
  (define view-top (- top (* first-slot slot-pitch)))
  (define view-bottom (- view-top (* rows 10)))
  (define view-right (+ view-left (* width 10)))
  (define (shown? layer slot)
    (and (>= layer first-layer) (< layer (+ first-layer (hash-ref sizes 'layers)))
         (>= slot first-slot) (< slot (+ first-slot (hash-ref sizes 'slots)))))
  (define cards
    (apply append
           (map (lambda (layer ids)
                  (apply append
                         (map (lambda (slot id)
                                (if (or (not id) (not (shown? layer slot)))
                                    (list)
                                    (let* ([node (%board-node view id)]
                                           [look (%board-status (%s node "shown"))]
                                           [focused (equal? id focus)]
                                           [x (left layer)]
                                           [y (- top (down slot))]
                                           [title (%board-wrap-at-most (%s node "title") chars (if (> card-height 24) 2 1))])
                                      (append
                                       (list (canvas-box (cond [focused 'accent]
                                                               [(equal? (%s node "shown") "blocked") 'warning]
                                                               [else 'border])
                                                         x (- y card-height) (+ x card) y
                                                         (if focused 'menu-selected 'surface)
                                                         (if focused 2 1) #f)
                                             (canvas-text (list-ref look 4) (+ x 8) (- y 12) (cadr look)))
                                       (map (lambda (line n) (canvas-text 'ui-text (+ x 28) (- y 12 (* n 10)) line))
                                            title (%board-count (length title)))
                                       ;; The live state in its status's colour; done and pending stay quiet.
                                       (list (canvas-text (cond [(%board-stops? node) "keyword"]
                                                                [(member (%s node "shown") (list "done" "pending")) "ui-muted"]
                                                                [else (list-ref look 4)])
                                                          (+ x 8) (- y (- card-height 2))
                                                          (%board-cut (%board-trim-left (%board-node-second view node)) (+ chars 2))))))))
                              (%board-count (length ids)) ids)))
                (%board-count (length slots)) slots)))
  (define edges
    (map (lambda (path)
           (define via (%l path "via"))
           (define (at step) (list (car step) (cadr step)))
           (define origin (car via))
           (define start (list (+ (left (car origin)) card) (middle (cadr origin))))
           (define points
             (let walk ([from start] [left-over (cdr via)])
               (if (null? left-over)
                   (list)
                   (let* ([step (at (car left-over))]
                          [x (left (car step))]
                          [y (middle (cadr step))]
                          [curve (%board-curve (car from) (cadr from) x y)])
                     (if (null? (cdr left-over))
                         curve
                         ;; A slot the edge only crosses: straight over it.
                         (append curve (list (+ x card) y)
                                 (walk (list (+ x card) y) (cdr left-over))))))))
           (define focused (or (equal? (%g path "from") focus) (equal? (%g path "to") focus)))
           (apply (if (%g path "solid") canvas-line canvas-dashed)
                  (if focused 'accent 'subtle)
                  (append start points)))
         paths))
  ;; The heads stay at the top of the part shown.
  (define heads
    (map (lambda (layer) (canvas-text 'subtle (left layer) (- view-top 10) (string-append "LAYER " (number->string (+ layer 1)))))
         (%board-part (%board-count (length slots)) first-layer (hash-ref sizes 'layers))))
  (apply canvas (list 'bounds (list view-left view-bottom view-right view-top) 'grid 10 'rows rows 'otherwise otherwise
                      'label (string-append "Graph of " (number->string (length (%l layout "order"))) " nodes"))
         ;; Edges under the cards, the focused ones last so they show over the rest.
         (append heads
                 (filter (lambda (e) (not (equal? (cadr e) "accent"))) edges)
                 (filter (lambda (e) (equal? (cadr e) "accent")) edges)
                 cards)))

;; The canvas holds at most 512 items: a bigger graph is drawn as lines everywhere.
(define (%board-graph-fits? view)
  (define layout (%g view "layout"))
  (< (+ (* 5 (length (%l layout "order"))) (length (%l layout "paths")) (length (%l layout "slots")) 20) 500))

;; The outline: one row per node in dependency order, with what it needs written out.
(define (%board-outline-lines view focus)
  (map (lambda (id)
         (define node (%board-node view id))
         (define look (%board-status (%s node "shown")))
         (define needs (%l node "needs"))
         (list (list (string-append (if (equal? id focus) "▶ " "  ") (cadr look) " #" (%board-number id) " "
                                    (%s node "title"))
                     (if (equal? id focus) "ui-selected" (list-ref look 4)))
               (list (if (null? needs) "" (string-append (if (%board-item? id) "   after: " "   needs: ") (string-join (map %board-number needs) ", ")))
                     "ui-muted")
               (list (string-append "   " (%board-node-second view node)) "ui-muted")))
       (%l (%g view "layout") "order")))

;; The graph panel: the part of the graph (or the outline) that fits, the title saying what is
;; out of view, and the focused node's whole title and state under it.
;; What the glyphs and lines mean, as one line of text under the graph (cut at the panel's edge).
(define (%board-legend)
  (append (apply append
                 (map (lambda (word) (let ([look (%board-status word)])
                                       (list (list (string-append (cadr look) " " (if (equal? word "needs_review") "review" word))
                                                   (list-ref look 4))
                                             (list " " "ui-text"))))
                      (list "pending" "ready" "running" "blocked" "needs_review" "done" "failed")))
          (list (list "◆ you review " "keyword") (list "── done ┄┄ waiting ━ focused" "subtle"))))

(define (%board-graph-panel state view focus geo)
  (define layout (%g view "layout"))
  (define slots (%l layout "slots"))
  (define order (%l layout "order"))
  (define width (hash-ref geo 'graph-cols))
  (define rows (%board-graph-rows geo view focus))
  (define at (%board-place-of slots focus))
  (define deepest (apply max (cons 1 (map length slots))))
  (define outline (hash-ref state 'outline))
  (define canvas-sizes (%board-canvas-geometry view geo rows))
  ;; The canvas when it holds a whole card at least; else the text, as a terminal has it.
  (define canvas? (and (not outline) (%board-graph-fits? view)
                       (>= (* rows 10) (+ 12 (hash-ref canvas-sizes 'height)))))
  (define text-sizes (%board-text-geometry view geo rows))
  (define text-first (%board-shown-from state 'scroll-text at text-sizes))
  (define canvas-first (%board-shown-from state 'scroll-canvas at canvas-sizes))
  (define outline-first (%board-scroll-to (%board-state-number state 'scroll-outline 0) (%board-index-of order focus) rows))
  (define outline-rows (%board-part (%board-outline-lines view focus) outline-first rows))
  (define lines
    (map (lambda (spans) (%board-slice spans (* (car text-first) (hash-ref text-sizes 'pitch)) width))
         (%board-part (%board-graph-lines view focus) (* 3 (cadr text-first)) rows)))
  (define left-out
    (cond
      [outline (%board-left-out 0 1 1 outline-first (length outline-rows) (length order))]
      [canvas? (%board-left-out (car canvas-first) (hash-ref canvas-sizes 'layers) (length slots)
                                (cadr canvas-first) (hash-ref canvas-sizes 'slots) deepest)]
      [else (%board-left-out (car text-first) (hash-ref text-sizes 'layers) (length slots)
                             (cadr text-first) (hash-ref text-sizes 'slots) deepest)]))
  (define body
    (cond
      [(null? order)
       (text (if (%g view "master") "No nodes yet: the master is planning" "No master yet: R starts it") 'face 'ui-muted)]
      [outline (apply column (list 'gap 0) (map (lambda (spans) (text spans)) outline-rows))]
      [else
       (let ([as-lines (apply column (list 'gap 0) (map (lambda (spans) (text spans)) lines))])
         (if canvas?
             (%board-graph-canvas view focus as-lines canvas-sizes canvas-first rows width)
             as-lines))]))
  (apply framed (list 'border 'rounded 'grow #t
                      'face (if (equal? (hash-ref state 'region) "master") 'border 'accent)
                      'title (%board-cut (string-append (if (null? (%l view "proposed")) "" "PROPOSED ")
                                                        (if outline "OUTLINE" "GRAPH")
                                                        (if (null? left-out) "" (string-append " · " (string-join left-out " · "))))
                                         (max 1 (- width 2))))
         ;; A short window leaves the legend out: the detail line says the focused node's status.
         (cons body (append (if (hash-ref geo 'tight) (list) (list (text (%board-slice (%board-legend) 0 width))))
                            (map (lambda (spans) (text spans)) (%board-detail-lines view focus width (hash-ref geo 'tight)))))))

;; Removed nodes are left out of the count: the master took them out of the graph.
(define (%board-goal-header view state geo)
  (define all (filter (lambda (n) (not (equal? (%s n "kind") "plan"))) (%l view "nodes")))
  (define nodes (filter (lambda (n) (not (equal? (%s n "shown") "removed"))) all))
  (define (count word) (length (filter (lambda (n) (equal? (%s n "shown") word)) nodes)))
  ;; The title, what needs you and the counts come first: the branch, last, is what is cut
  ;; when the row is narrow.
  (define removed (- (length all) (length nodes)))
  (define needs (%board-needs view))
  (define at (%board-need-at state view))
  (define need (and at (cadr at)))
  ;; Its own keys only when they act on it; else n goes to it.
  (define own (if (and need (%board-need-acts? state need)) (caddr need) (list (list "n" "go to it"))))
  (define next (if (and need (%board-need-acts? state need) (> (length needs) 1)) (list (list "n" "next")) (list)))
  (define chip (%board-chip (%s view "status")))
  ;; A window too short for the Remote Control line still says that it is on: ? has its keys.
  (define remote (if (and (not (hash-ref geo 'remote)) (equal? (%s (%g view "remote") "state") "on")) " ◉ remote on " ""))
  (define counts (string-append (%board-n (length nodes) "node") ": " (number->string (count "done")) " done, "
                            (number->string (count "running")) " running, " (number->string (length (filter %board-to-review? nodes))) " to review, "
                            (let ([n (length (filter %board-with-master? nodes))])
                              (if (> n 0) (string-append (number->string n) " with the master, ") ""))
                            (number->string (count "blocked")) " blocked"
                            (if (> removed 0) (string-append ", " (number->string removed) " removed") "")))
  ;; What needs the user, after the chip: its words cut to what the row leaves (RET shows the
  ;; node whole), its keys, and n to the next when there are more.
  (define keys (append own next))
  (define more (if (> (length needs) 1) (string-append "+" (number->string (- (length needs) 1)) " more") ""))
  ;; It comes before the counts, which the row cuts after the branch: the panels count too.
  (define room (- (hash-ref geo 'inner) (string-length (%board-goal-title view)) (string-length (car chip))
                  (string-length more)
                  (if (equal? remote "") 0 (+ 2 (string-length remote)))
                  (apply + (map (lambda (k) (+ (string-length (car k)) (string-length (cadr k)) 5)) keys))
                  10 10))
  (apply row (list 'gap 2)
         (append
          (list (text (%board-goal-title view) 'face 'ui-heading) (text (list chip)))
          (if (equal? remote "") (list) (list (text (list (list remote "chip-info")))))
          (if need
              (list (text (append (list (list (%board-cut (cadr need) (max 16 room)) "warning") (list "  " "ui-muted"))
                                  (%board-keys own)
                                  (if (equal? more "") (list) (cons (list (string-append more " ") "ui-muted") (%board-keys next))))))
              (list))
          (list (text counts 'face 'ui-muted)
                (ui-fill)
                (text (string-append "⎇ " (%s view "branch")
                                    (if (equal? (%s view "base") "") "" (string-append " from " (%s view "base"))))
                     'face 'ui-muted)))))

(define (%board-goal-title view) (%s view "goal"))

;; Whether the master's plan waits for the user.
(define (%board-proposed? view)
  (or (equal? (%s view "status") "proposed")
      (equal? (%s (%g view "plan") "status") "needs_review")))

;; What waits for the user, in the order the header names them: each (node words keys), node
;; the one n puts the focus on (#f for the master). One item a node: its dialog, its question,
;; its review, or why it stopped. A proposed plan is not one: its banner, under the header,
;; says it with its keys.
(define (%board-needs view)
  (define master (%g view "master"))
  (define dialogs (filter (lambda (r) (%g r "at_prompt")) (%l view "runs")))
  (define (dialog? id) (pair? (filter (lambda (r) (and (equal? (%g r "node") id) (not (equal? (%s r "role") "master")))) dialogs)))
  (define (question-of id)
    (define found (filter (lambda (q) (equal? (%g q "node") id)) (%l view "questions")))
    (and (pair? found) (car found)))
  (define (item id)
    (define node (%board-node view id))
    (define shown (and node (%s node "shown")))
    (define q (question-of id))
    (define worker (%board-run-of view id))
    (define (said words) (string-append "#" (%board-number id) " " (%s node "title") words))
    (cond
      [(or (not node) (equal? (%s node "kind") "plan") (%board-item? id)) #f]
      [(dialog? id) (list id (said " waits at a dialog") (list (list "o" "its terminal") (list "SPC" "peek")))]
      [q (list id (said (string-append " asks: " (%s q "question")))
               (list (list "y" "answer") (list "RET" "detail")))]
      [(%board-to-review? node) (list id (said " to review") (list (list "a" "accept") (list "b" "send back")))]
      [(equal? shown "blocked") (list id (said " blocked") (list (list "RET" "why") (list "m" (if worker "message" "tell the master"))))]
      [(equal? shown "failed") (list id (said " failed") (list (list "r" "retry") (list "RET" "why")))]
      [else #f]))
  (append
   (if (and master (%g master "needs_you")) (list (list #f "The master stopped after its restarts" (list (list "R" "start it again")))) (list))
   (if (pair? (filter (lambda (r) (equal? (%s r "role") "master")) dialogs))
       (list (list #f "The master waits at a dialog" (list (list "C-c b a" "agents, then RET its terminal"))))
       (list))
   (filter (lambda (x) x) (map item (%l (%g view "layout") "order")))))

;; The item the header names and its index: the master's if n went to one, else the node in
;; focus's, else the one n last went to. (index item), or #f.
(define (%board-need-at state view)
  (define needs (%board-needs view))
  (define focus (hash-ref state 'focus))
  (define last (and (pair? needs) (%board-clamp (%board-state-number state 'need 0) 0 (- (length needs) 1))))
  (let loop ([l needs] [i 0])
    (cond [(null? needs) #f]
          [(not (car (list-ref needs last))) (list last (list-ref needs last))]
          [(null? l) (list last (list-ref needs last))]
          [(and (caar l) (equal? (caar l) focus)) (list i (car l))]
          [else (loop (cdr l) (+ i 1))])))

;; Whether the keys of an item act on it: its node is in focus, or it is the master's.
(define (%board-need-acts? state item)
  (or (not (car item)) (equal? (car item) (hash-ref state 'focus))))

;; The focus the screen opens on: kept if it needs the user or nothing does, else the first
;; node that does. (need focus)
(define (%board-sought state view)
  (define needs (%board-needs view))
  (define focus (hash-ref state 'focus))
  (define (index-where ok) (let loop ([l needs] [i 0]) (cond [(null? l) #f] [(ok (car l)) i] [else (loop (cdr l) (+ i 1))])))
  (define here (and focus (index-where (lambda (n) (equal? (car n) focus)))))
  (define first (index-where car))
  (cond [here (list here focus)]
        [first (list first (car (list-ref needs first)))]
        [else (list 0 focus)]))

;; The master panel, as tall as the main row: its state, its counts, and as much of the timeline
;; as fits from the entry kept at its top ('timeline), which j and k move when TAB gave it the keys.
(define (%board-master-panel state view geo)
  (define master (%g view "master"))
  (define run (%board-master-run view))
  (define held (%board-held? view))
  (define workers (length (%board-workers view)))
  (define need (+ (length (%board-needs view)) (if (%board-proposed? view) 1 0)))
  (define keyed (equal? (hash-ref state 'region) "master"))
  (define entries (%board-timeline-rows view))
  ;; Less the card's border and padding, the state, the counts, the timeline's head, the line of
  ;; what is out of view and the keys.
  (define room (%board-timeline-room geo))
  (define more? (cadr (%board-master-rows geo)))
  (define keys? (caddr (%board-master-rows geo)))
  (define top (%board-clamp (%board-state-number state 'timeline 0) 0 (max 0 (- (length entries) room))))
  (define shown (%board-part entries top room))
  (define below (- (length entries) top (length shown)))
  (define out-of-view
    (string-append (if (> top 0) (string-append "▴ " (number->string top) " newer  ") "")
                   (if (> below 0) (string-append "▾ " (number->string below) " older") "")
                   (if (and (not keyed) (> (+ top below) 0)) "  TAB j k" "")))
  (ui-card (list 'title (%board-cut (string-append "◉ MASTER " (if run (%s run "agent") (if master (%s master "agent") "none")))
                                    (max 1 (- (hash-ref geo 'master-w) 6)))
                 'face (if held "warning" "accent") 'width (hash-ref geo 'master-w))
           (text (cond [held "held: workers go on, nothing new starts"]
                       [run (%board-cut (string-append (%s run "live") " · up " (%board-age (%n run "up_s"))) (max 1 (- (hash-ref geo 'master-w) 4)))]
                       [(and master (%g master "needs_you")) "gone past its restarts: R starts it again"]
                       [else "not running: R starts it"])
                 'face (if held 'warning 'ui-muted))
           (text (string-append (%board-n (length (filter (lambda (n) (not (member (%s n "kind") (list "plan")))) (filter (lambda (n) (not (equal? (%s n "shown") "removed"))) (%l view "nodes")))) "node") "  "
                                (%board-n workers "worker") "  " (number->string need) " need you"))
           (text (if (or more? (= (+ top below) 0))
                     (string-append "TIMELINE (newest first)" (if keyed " · j k RET" ""))
                     ;; No row for what is out of view: the head says it, short enough to be read.
                     (string-append "TIMELINE" (if (> top 0) (string-append " ▴" (number->string top)) "")
                                    (if (> below 0) (string-append " ▾" (number->string below)) "")
                                    (if keyed " j k" " TAB")))
                 'face (if keyed 'accent 'ui-muted))
           ;; Lines, not a list: a list would take RET, which shows the node in focus.
           (apply column (list 'gap 0)
                  (if (null? shown)
                      (list (text "Nothing yet" 'face 'ui-muted))
                      ;; With the keys here the top entry is marked: RET goes to its node.
                      ;; A click goes to the entry's node (the master for one about none).
                      (map (lambda (row) (%board-click-row (list-ref row 2) (%board-entry-goes row)
                                                           (list (list (if (and keyed (eq? row (car shown))) "▸" "") "accent")
                                                                 (list (string-append (list-ref row 3) " ") (list-ref row 5))
                                                                 (list (%board-cut (list-ref row 2) (- (hash-ref geo 'master-w) (if (and keyed (eq? row (car shown))) 8 7))) "ui-text"))))
                           shown)))
           (if more? (text out-of-view 'face 'subtle) (spacer 0))
           (if keys?
               (text (%board-keys (list (list "M" "message") (list "H" (if held "let go" "hold")) (list "R" "replace"))))
               (spacer 0))))

;; The master card's rows inside its border and padding go to its state, its counts and the
;; timeline's head, then to the timeline; the line of what is out of view and the card's keys
;; (which the screen's keys also have) are left out first when it is short. (room more keys)
(define (%board-master-rows geo)
  (define inner (- (hash-ref geo 'main) 4))
  (cond [(>= (- inner 5) 1) (list (- inner 5) #t #t)]
        [(>= (- inner 4) 1) (list (- inner 4) #t #f)]
        [else (list (max 1 (- inner 3)) #f #f)]))
(define (%board-timeline-room geo) (car (%board-master-rows geo)))

;; The swarm: as many cards as fit side by side, each 31 columns or more, and how many more
;; there are; one line when the window is too short for cards.
;; The agents' overview, in place of the swarm: the master first, then each live worker, a line
;; each. Each is a run, or #f for a master that is not running.
(define (%board-agent-runs view)
  (cons (%board-master-run view) (%board-workers view)))

;; The agent row selected (TAB to the agents, j and k), kept in range.
(define (%board-agent-chosen state view)
  (%board-clamp (%board-state-number state 'agent 0) 0 (max 0 (- (length (%board-agent-runs view)) 1))))

;; The row of the agent working on a node, or #f.
(define (%board-agent-of view node)
  (let loop ([runs (%board-agent-runs view)] [i 0])
    (cond [(null? runs) #f]
          [(and (car runs) (> i 0) (equal? (%g (car runs) "node") node)) i]
          [else (loop (cdr runs) (+ i 1))])))

;; The last line of an agent's screen with something on it.
(define (%board-last-line text)
  (define lines (filter (lambda (line) (not (equal? (trim line) ""))) (split-many text "\n")))
  (if (null? lines) "" (trim (list-ref lines (- (length lines) 1)))))

;; An agent's line: its state, its node, who it is, what it is doing and since when, each cut
;; to its column (RET shows its node whole, o its screen).
(define (%board-agent-line view run master? width selected . part)
  (define node (and run (not master?) (%board-node view (%g run "node"))))
  (define shown (and node (%s node "shown")))
  (define state (cond [(not run) "not running"]
                      [(%g run "at_prompt") "at a dialog"]
                      [(%g run "paused") "paused"]
                      [(and node (%board-with-master? node)) "in review"]
                      [(equal? shown "needs_review") "needs review"]
                      [(equal? shown "done") "done"]
                      [else (%s run "live")]))
  (define face (cond [(member state (list "at a dialog" "needs review" "needs you" "paused")) "warning"]
                     [(equal? state "not running") "ui-muted"]
                     [(equal? state "done") "success"]
                     [else "info"]))
  (define what (if master? "◉ master" (string-append "#" (%s run "node") " " (if node (%s node "title") ""))))
  (define who (if run (string-append (%s run "agent") (if (equal? (%s run "model") "") "" (string-append " · " (%s run "model")))) ""))
  (define doing (cond [(not run) "R starts it"]
                      [(not (equal? (%s run "step") "")) (%s run "step")]
                      [else (%board-last-line (%s run "peek"))]))
  (define since (cond [(not run) ""]
                      [(number? (%g run "step_ago_s")) (string-append (%board-age (%n run "step_ago_s")) " ago")]
                      [else (string-append "up " (%board-age (%n run "up_s")))]))
  (define narrow (and (pair? part) (car part)))
  (define w-what (%board-clamp (quotient width 4) 12 30))
  (define w-who (%board-clamp (quotient width 6) 10 22))
  (define w-doing (max 0 (- width 2 13 w-what w-who 10 4)))
  (cond
    ;; Beside the chat: its node, and under it its state, since when and what it does.
    [(equal? narrow "who")
     (list (list (if selected "▸ " "  ") "accent")
           (list (%board-cut what (- width 3)) (if selected "accent" "ui-text")))]
    [(equal? narrow "doing")
     (define ago (if (equal? since "") "" (string-append " · " since)))
     (list (list "    " "ui-text") (list state face) (list ago "subtle")
           (list (%board-cut (string-append " · " (if (equal? doing "") who doing)) (max 0 (- width 5 (string-length state) (string-length ago)))) "ui-muted"))]
    [else
     (list (list (if selected "▸ " "  ") "accent")
           (list (%board-pad state 13) face)
           (list (%board-pad (%board-cut what w-what) (+ w-what 1)) (if selected "accent" "ui-text"))
           (list (%board-pad (%board-cut who w-who) (+ w-who 1)) "ui-muted")
           (list (%board-pad (%board-cut doing w-doing) (+ w-doing 1)) "ui-text")
           (list (%board-cut since 10) "subtle"))]))

(define (%board-agents-panel state view geo)
  (define runs (%board-agent-runs view))
  (define workers (- (length runs) 1))
  (define keyed (equal? (hash-ref state 'region) "agents"))
  (define at (%board-agent-chosen state view))
  ;; Beside the chat an agent has two lines, in rows that fill the card.
  (define side (hash-ref geo 'side))
  (define room (if side (max 1 (quotient (hash-ref geo 'agent-rows) 2)) (hash-ref geo 'agent-rows)))
  (define width (- (hash-ref geo 'list-w) 2))
  (define (goes i) (if (and (> i 0) (list-ref runs i)) (string-append "go:" (number->string (%g (list-ref runs i) "node"))) "go:master"))
  (define (agent-row i . part)
    (%board-click-row (string-append "Agent " (number->string (+ i 1))) (goes i)
                      (apply %board-agent-line view (list-ref runs i) (= i 0) (- width 3) (and keyed (= i at)) part)))
  (define listed (%board-part (%board-count (length runs)) (max 0 (- at (- room 1))) room))
  (define first (max 0 (- at (- room 1))))
  (define title (string-append "AGENTS · " (if (car runs) "master" "no master") " + " (%board-n workers "worker")))
  (cond
    ;; One line: the agent selected when the keys are here, else how many and where to see them.
    [(< room 1)
     (if keyed
         (text (%board-agent-line view (list-ref runs at) (= at 0) width #t))
         (text (string-append title ": TAB to them, C-c b a lists them") 'face 'ui-muted))]
    [else
     (apply framed
            (append (if side (list 'width (hash-ref geo 'list-w)) (list)) (list 'border 'rounded 'face (if keyed 'accent 'border)
                  'title (%board-cut (string-append title
                                                    (if (> (length runs) room)
                                                        (string-append " · " (number->string (+ first 1)) "–"
                                                                       (number->string (min (length runs) (+ first room)))
                                                                       " of " (number->string (length runs)) ", j k")
                                                        "")
                                                    (if keyed (if side "" " · RET node  o terminal  m message") ""))
                                     (max 1 (- width 2)))))
            (if side
                (append (apply append (map (lambda (i) (list (agent-row i "who") (agent-row i "doing"))) listed))
                        ;; The rows left: the keys in the first, when the keys are here.
                        (map (lambda (n) (text (list (list (if (and keyed (= n 0)) (%board-cut " RET node  o terminal  m message" (- width 1)) " ") "ui-muted"))))
                             (%board-count (- (hash-ref geo 'agent-rows) (* 2 (length listed))))))
                (map agent-row listed)))]))

;; A row the mouse goes from (a flat button, inset a column: cut its text one shorter): a click
;; runs board-goal-click with its key, and it never takes the
;; keyboard, so RET, TAB and j k stay the goal mode's.
(define (%board-click-row label goes spans)
  (ui-row-button label spans (list) 'click-only #t 'key goes 'on-activate "board-goal-click"))

;; Where a timeline entry goes: its node, or the master for one about none.
(define (%board-entry-goes row)
  (define parts (split-many (car row) ":"))
  (if (null? (cdr parts)) "go:master" (string-append "go:" (cadr parts))))

;;; The chat with the goal's master, beside the agents' list or large in a buffer of its own
;;; (c): what it says, what you said to it, and the goal's major actions, oldest first. What
;;; is typed there goes to the master. Its words come from its transcript, which its agent
;;; writes when each message is finished, so text arrives a message at a time, not a word.

;; What is kept of each goal's chat, by project and goal: 'session and 'to (how far its
;; transcript was read), 'said (the newest first: (at id how text)), 'since (nothing said since
;; the user's last turn), 'doing (the tool it uses), 'messages, 'actions, 'why (there are no words
;; of its), 'note (why its live state is not known), 'instead (then its status and its screen's last rows, or ""), 'version.
(define %board-chats (hash))
(define %board-chat-none
  (hash 'session #f 'to 0 'said (list) 'since #t 'doing #f 'count 0 'messages (list) 'actions (list) 'why #f 'note #f 'instead "" 'version 0))
(define %board-chat-seconds 2)
;; shortcut: what the master said before its last 200 messages is dropped, read further back
;; from the transcript when that is asked for.
(define %board-chat-most 200)

(define (%board-chat-buffer goal) (string-append "*" goal " · chat*"))
(define (%board-chat-key of) (string-append (car of) "\t" (cadr of)))
(define (%board-chat buffer)
  (define of (hash-try-get %board-goal-of buffer))
  (or (and of (hash-try-get %board-chats (%board-chat-key of))) %board-chat-none))

;; Takes one entry of the transcript in. Not every message stays: of what the master says while
;; it works only the latest is kept, replaced by the next. Its first words after the user's turn
;; stay, and its last ones before it waits or the user speaks.
(define (%board-chat-take chat entry)
  (define kind (%s entry "kind"))
  (define said (hash-ref chat 'said))
  (define how (if (null? said) #f (list-ref (car said) 2)))
  (define rest (if (null? said) (list) (cdr said)))
  (define (head-is new) (if (null? said) said (cons (list (car (car said)) (cadr (car said)) new (list-ref (car said) 3)) rest)))
  (define (push chat before how)
    (define n (+ 1 (hash-ref chat 'count)))
    (hash-insert (hash-insert chat 'count n)
                 'said (cons (list (%n entry "at_ms") (string-append "s" (number->string n)) how (%s entry "text"))
                             (take before (min (length before) (- %board-chat-most 1))))))
  (define (with chat said) (hash-insert chat 'said said))
  (cond
    [(equal? kind "said")
     (hash-insert (hash-insert (push chat (if (equal? how "progress") rest (if (equal? how "live") (head-is "keep") said))
                                     (if (hash-ref chat 'since) "keep" "live"))
                               'since #f)
                  'doing #f)]
    [(equal? kind "tool")
     (define waits (ends-with? (%s entry "text") "wait_events"))
     (hash-insert (if (equal? how "live") (with chat (head-is (if waits "keep" "progress"))) chat)
                  'doing (if waits #f (%s entry "text")))]
    [else
     (define settled (hash-insert (hash-insert chat 'since #t) 'doing #f))
     (define before (cond [(equal? how "live") (head-is "keep")] [(equal? how "progress") rest] [else said]))
     ;; Typed in its terminal, not sent from the board: the user's words too.
     (if (equal? kind "told") (push settled before "told") (with settled before))]))

;; Takes an answer of board.goal_chat in: the chat, the same one when nothing changed.
(define (%board-chat-with chat answer)
  (define entries (%l answer "entries"))
  (define why (%g answer "why"))
  (define fresh (or why (%g answer "fresh") (not (equal? (%g answer "session") (hash-ref chat 'session)))))
  ;; Two buffers may ask for the same part: the second answer is of one taken already.
  (define late (and (not fresh) (not (equal? (%g answer "from") (hash-ref chat 'to)))))
  (define base
    (cond [late chat]
          [fresh (hash-insert (hash-insert (hash-insert (hash-insert chat 'said (list)) 'since #t) 'doing #f) 'session (%g answer "session"))]
          [else chat]))
  (define told (if late base (let loop ([chat base] [entries entries])
                               (if (null? entries) chat (loop (%board-chat-take chat (car entries)) (cdr entries))))))
  (define (ids actions) (map (lambda (a) (%g a "id")) actions))
  (define messages (%l answer "messages"))
  (define actions (%l answer "actions"))
  (define instead
    (string-join (filter (lambda (part) (not (equal? (trim part) ""))) (list (%s answer "report") (%s answer "screen"))) "\n"))
  (define note (%g answer "note"))
  (define now (hash-insert (hash-insert (hash-insert (hash-insert (hash-insert told 'why why) 'note note) 'instead instead) 'messages messages) 'actions actions))
  (define placed (if late now (hash-insert now 'to (if why 0 (%n answer "to")))))
  (if (and (equal? (hash-ref chat 'said) (hash-ref placed 'said))
           (equal? (hash-ref chat 'doing) (hash-ref placed 'doing))
           (equal? (hash-ref chat 'messages) messages)
           (equal? (ids (hash-ref chat 'actions)) (ids actions))
           (equal? (hash-ref chat 'why) why)
           (equal? (hash-ref chat 'note) note)
           (equal? (hash-ref chat 'instead) instead)
           (> (hash-ref chat 'version) 0))
      (hash-insert placed 'version (hash-ref chat 'version))
      (hash-insert placed 'version (+ 1 (hash-ref chat 'version)))))

;; A major action in a line: (glyph face words).
(define (%board-action-look action)
  (define kind (%s action "kind"))
  (define data (%g action "data"))
  (define node (%g action "node"))
  (define about (if node (string-append "#" (number->string node) " " (%board-cut (%s action "title") 48)) "the goal"))
  (define (more text) (if (equal? (trim text) "") "" (string-append ": " text)))
  (define did (%s data "action"))
  (define tool (%s data "tool"))
  (cond
    [(equal? kind "step") (list "·" "subtle" (string-append "The master: " (%s action "title") (more (%s action "text"))))]
    [(equal? kind "plan.submitted") (list "◆" "keyword" (string-append "The master proposed a plan of " (%board-n (%n data "nodes") "node") (more (%s data "title"))))]
    [(equal? kind "plan.approved") (list "◆" "success" (string-append "Plan approved" (if (null? (%l data "nodes")) "" (string-append ": " (%board-n (length (%l data "nodes")) "node")))))]
    [(equal? kind "plan.rejected") (list "◆" "warning" "Plan sent back")]
    [(equal? kind "goal.completed") (list "✓" "success" (string-append "Goal done" (more (%s data "summary"))))]
    [(equal? kind "node.merged") (list "✓" "success" (string-append about " merged into the goal's branch"))]
    [(equal? kind "card.completed") (list "✓" "info" (string-append about " finished" (more (%s action "text"))))]
    [(equal? kind "card.failed") (list "✖" "error" (string-append about " failed" (more (%s action "text"))))]
    [(equal? kind "card.asked") (list "?" "warning" (string-append about " asks" (more (%s action "text"))))]
    [(equal? kind "escalated") (list "?" "warning" (string-append "The master asks you about " about (more (%s data "question"))))]
    [(equal? kind "dispatch.failed") (list "✖" "error" (string-append "No worker started on " about (more (%s data "why"))))]
    [(equal? kind "run.failed") (list "✖" "error" (string-append "The agent of " about " did not run" (more (%s data "why"))))]
    [(equal? kind "conflict") (list "⇄" "error" (string-append about " conflicts with the goal's branch" (more (string-join (%l data "files") ", "))))]
    [(equal? kind "new_work") (list "+" "info" (string-append about " found new work" (more (%s data "title")) (more (%s data "why"))))]
    [(equal? kind "decision")
     (list "→" "accent"
           (string-append
            (cond [(equal? tool "assign_node") (string-append "The master started a worker on " about)]
                  [(equal? tool "accept_node") (string-append "The master accepted " about)]
                  [(equal? tool "send_back") (string-append "The master sent back " about)]
                  [(equal? tool "retry_node") (string-append "The master retries " about)]
                  [(equal? tool "answer_worker") (string-append "The master answered " about)]
                  [(equal? tool "revise_graph") "The master changed the plan"]
                  [else (string-append "The master: " (%board-words tool) " " about)])
            (more (%s data "answer")) (more (%s data "reason"))))]
    [(equal? kind "user_action")
     (list "◆" "keyword"
           (string-append
            (cond [(equal? did "Accept") (string-append "You accepted " about)]
                  [(equal? did "SendBack") (string-append "You sent back " about)]
                  [(equal? did "Retry") (string-append "You retried " about)]
                  [(equal? did "Cancel") (string-append "You removed " about)]
                  [(equal? did "answer") (string-append "You answered " about)]
                  [(equal? did "edit") (string-append "You edited " about)]
                  [(equal? did "hold") "You held the master"]
                  [(equal? did "release") "You let the master go on"]
                  [else (string-append "You: " (string-downcase (%board-words did)) ", " about)])
            (more (%s data "answer")) (more (%s data "note"))))]
    [else (list "·" "subtle" (string-append (%board-words kind) " " about))]))

;; The chat's items, oldest first: each (at id who what), who being "master", "you",
;; "screen" (the master's, the last item, where there are no words of its), "note" (why its live
;; state is not known) or "action", and what its text, or an action's look.
(define (%board-chat-items chat)
  (define (merge a b)
    (let loop ([a a] [b b] [out (list)])
      (cond [(null? a) (append (reverse out) b)]
            [(null? b) (append (reverse out) a)]
            [(< (car (car b)) (car (car a))) (loop a (cdr b) (cons (car b) out))]
            [else (loop (cdr a) b (cons (car a) out))])))
  (define (id letter one) (string-append letter (number->string (%n one "id"))))
  (define instead (hash-ref chat 'instead))
  (define note (hash-ref chat 'note))
  (append
   (merge
    (merge (map (lambda (m) (list (%n m "at_ms") (id "m" m) (if (%g m "delivered") "you" "unread") (%s m "text"))) (hash-ref chat 'messages))
           (map (lambda (a) (list (%n a "at_ms") (id "a" a) "action" (%board-action-look a))) (hash-ref chat 'actions)))
    (map (lambda (s) (list (car s) (cadr s) (if (equal? (list-ref s 2) "told") "you" "master") (list-ref s 3)))
         (reverse (hash-ref chat 'said))))
   ;; The last, at a time past any other's.
   (if (equal? instead "") (list) (list (list 9000000000000 "screen" "screen" instead)))
   (if note (list (list 9000000000001 "note" "note" (string-append "What it does now is not known: " note "."))) (list))))

;; A text's lines wrapped to width, an indented line that fits kept as it is.
(define (%board-chat-wrap text width)
  (let loop ([lines (split-many text "\n")] [out (list)])
    (if (null? lines)
        (reverse out)
        (let* ([line (car lines)] [blank (equal? (trim line) "")])
          (loop (cdr lines)
                (cond [(and blank (or (null? out) (equal? (car out) ""))) out]
                      [blank (cons "" out)]
                      [(<= (string-length line) width) (cons line out)]
                      [else (append (reverse (%board-wrap line width)) out)]))))))

;; The chat's lines at a width, each (at id n spans): at, id and n say which line of which item
;; it is, so that a scrolled chat stays where it is read while text is added or taken away.
;; An action has at most two lines beside the goal, all of them in the large chat.
(define (%board-chat-draw chat width large)
  ;; Beside the goal it stands a column in from its card's border.
  (define in (if large "" " "))
  (let loop ([items (%board-chat-items chat)] [before #f] [out (list)])
    (if (null? items)
        (reverse out)
        (let* ([item (car items)]
               [who (list-ref item 2)]
               [what (list-ref item 3)]
               [side (if (equal? who "unread") "you" who)]
               [gap (if (or (not before) (and (equal? side "action") (equal? before "action"))) (list) (list (list (list " " "ui-text"))))]
               [label (cond [(equal? who "unread") (list (list (list (string-append in "YOU") "ui-muted") (list " · waits to be read" "subtle")))]
                            [(or (equal? side "action") (equal? side before)) (list)]
                            [(equal? side "you") (list (list (list (string-append in "YOU") "ui-muted")))]
                            [(equal? side "note") (list (list (list (string-append in "VYNE") "ui-muted")))]
                            [(equal? side "screen") (list (list (list (string-append in "THE MASTER'S SCREEN, its last rows") "ui-muted")))]
                            [else (list (list (list (string-append in "MASTER") "ui-muted")))])]
               [body (if (equal? side "action")
                         (let ([lines (%board-wrap-at-most (caddr what) (max 1 (- width 4)) (if large 200 2))])
                           (map (lambda (line n) (list (list (string-append in (if (= n 0) (car what) " ") " ") (cadr what)) (list line "ui-muted")))
                                lines (%board-count (length lines))))
                         (map (lambda (line) (list (list (string-append in line) "ui-text"))) (%board-chat-wrap what (max 1 (- width 2)))))]
               [lines (append gap label body)])
          (loop (cdr items) side
                (let add ([lines lines] [n 0] [out out])
                  (if (null? lines) out (add (cdr lines) (+ n 1) (cons (list (car item) (cadr item) n (car lines)) out)))))))))

;; The same, kept for each buffer until its text or its width changes.
(define %board-chat-drawn (hash))
(define (%board-chat-lines buffer width large)
  (define chat (%board-chat buffer))
  (define key (list (hash-ref chat 'version) width))
  (define kept (hash-try-get %board-chat-drawn buffer))
  (if (and kept (equal? (car kept) key))
      (cdr kept)
      (let ([lines (%board-chat-draw chat width large)])
        (set! %board-chat-drawn (hash-insert %board-chat-drawn buffer (cons key lines)))
        lines)))

;; Which line is at the top: the one kept in the state, or where the end is in view.
(define (%board-chat-first state lines room)
  (define most (max 0 (- (length lines) room)))
  (define top (hash-try-get state 'chat-top))
  (if (not (list? top))
      most
      (let loop ([l lines] [i 0])
        (cond [(or (null? l) (>= i most)) most]
              [(or (> (car (car l)) (car top))
                   (and (equal? (cadr (car l)) (cadr top)) (>= (list-ref (car l) 2) (list-ref top 2)))) i]
              [else (loop (cdr l) (+ i 1))]))))

(define (%board-chat-mark line) (list (car line) (cadr line) (list-ref line 2)))

(define (%board-large? state) (equal? (hash-try-get state 'large) #t))

;; Where the chat is drawn: (width room composer), its columns inside the border, its rows of
;; text and its composer's rows; #f when the goal's window has no room for it.
(define (%board-chat-place state view)
  (cond
    [(%board-large? state)
     (define rows (%board-state-number state 'rows 40))
     (define width (max 10 (- (%board-state-number state 'cols 120) 2)))
     (define composer (if (< rows 18) 1 3))
     ;; The padding, the title, the summary, the state and the keys.
     (list width (max 1 (- rows 2 1 (if (< rows 18) 1 2) 1 composer (length (%board-chat-keys state width)))) composer)]
    [(not view) #f]
    [else
     (define geo (%board-geometry state view))
     (define rows (hash-ref geo 'chat-rows))
     (define composer (if (< rows 14) 1 3))
     ;; The border, the summary and the state.
     (and (> rows 0) (list (- (hash-ref geo 'chat-w) 2) (- rows 4 composer) composer))]))

(define (%board-chat-keys state width)
  (define all
    (%board-key-lines (if (equal? (hash-try-get state 'typing) #t)
                          %board-field-pairs
                          (list (list "?" "all keys") (list "i" "type to the master") (list "j k" "scroll") (list "PgUp PgDn" "a page")
                                (list "G" "newest") (list "o" "its terminal") (list "c" "the goal")))
                      width))
  (if (< (%board-state-number state 'rows 40) 18) (list (car all)) all))

;; The state with the chat scrolled by so many lines; at its end it follows what is added.
(define (%board-chat-scrolled state view by)
  (define place (%board-chat-place state view))
  (if (not place)
      state
      (let* ([lines (%board-chat-lines (hash-ref state 'buffer) (car place) (%board-large? state))]
             [room (cadr place)]
             [next (max 0 (+ by (%board-chat-first state lines room)))])
        (if (>= next (max 0 (- (length lines) room)))
            (hash-insert (hash-insert state 'chat-top #f) 'chat-seen #f)
            (hash-insert (hash-insert state 'chat-top (%board-chat-mark (list-ref lines next)))
                         'chat-seen (or (hash-try-get state 'chat-seen) (%board-chat-mark (list-ref lines (- (length lines) 1)))))))))

;; The running summary: how far the goal is, then what its workers do now.
(define (%board-chat-summary view)
  (define nodes (filter (lambda (n) (not (or (equal? (%s n "kind") "plan") (equal? (%s n "shown") "removed")))) (%l view "nodes")))
  (define (count word) (length (filter (lambda (n) (equal? (%s n "shown") word)) nodes)))
  (define (part n words) (if (> n 0) (string-append " · " (number->string n) " " words) ""))
  (define now
    (map (lambda (run)
           (string-append "#" (%s run "node") " "
                          (if (equal? (%s run "step") "") (%s (or (%board-node view (%g run "node")) (hash)) "title") (%s run "step"))))
         (%board-workers view)))
  (list (string-append (number->string (count "done")) " of " (%board-n (length nodes) "node") " done"
                       (part (count "running") "running") (part (length (filter %board-to-review? nodes)) "to review")
                       (part (length (filter %board-with-master? nodes)) "with the master")
                       (part (count "blocked") "blocked") (part (count "failed") "failed")
                       (part (length (%board-needs view)) "need you"))
        (if (null? now) "No worker runs now" (string-append "Now: " (string-join now ", ")))))

;; What is said under the text: that there is more below, else what the master does.
(define (%board-chat-state state view chat lines first room width)
  (define below (- (length lines) first room))
  (define seen (hash-try-get state 'chat-seen))
  (define run (and view (%board-master-run view)))
  (define doing (hash-ref chat 'doing))
  (define line
    (cond
      [(> below 0)
       (define newer (and (list? seen) (not (equal? seen (%board-chat-mark (list-ref lines (- (length lines) 1)))))))
       (list (string-append "▾ " (if newer "newer text below" (string-append (%board-n below "line") " below")) " · "
                            (if (equal? (hash-try-get state 'typing) #t) "PgDn" "G") " goes to the newest")
             (if newer "warning" "ui-muted"))]
      [(and run (%g run "at_prompt")) (list "⏸ The master waits at a dialog: o opens its terminal. Messages wait until it is answered" "warning")]
      [(hash-ref chat 'why) (list (string-append "○ Steps" (if run " and screen" "") " only: " (hash-ref chat 'why) (if run ". o opens its terminal" "")) "ui-muted")]
      [(not view) (list "Reading the goal…" "ui-muted")]
      [(not run) (list "○ The master is not running: R on the goal starts it" "ui-muted")]
      ;; No ⟳: the window's font draws it wider than a cell, which cut the line's last words.
      [doing (list (string-append (%s run "live") ": " (last (split-many doing "__")) " · its text comes a message at a time") "info")]
      [else (list (string-append (if (equal? (%s run "live") "working") "" "○ ") (%s run "live") " · its text comes a message at a time") "ui-muted")]))
  (text (list (list (string-append (if (%board-large? state) "" " ") (%board-cut (car line) (max 1 (- width 1)))) (cadr line)))))

;; The text, the state and the field: exactly as many rows as the place has. The field is there
;; only while it is typed in: it would take every key of the screen otherwise.
(define (%board-chat-body state view place)
  (define buffer (hash-ref state 'buffer))
  (define chat (%board-chat buffer))
  (define width (car place))
  (define room (cadr place))
  (define lines (%board-chat-lines buffer width (%board-large? state)))
  (define first (%board-chat-first state lines room))
  (define shown (map (lambda (line) (text (list-ref line 3)))
                     (if (null? lines)
                         (list (list 0 "" 0 (list (list (%board-cut (if (= (hash-ref chat 'version) 0) " Reading the chat…" " Nothing yet: i types to the master") width) "ui-muted"))))
                         (%board-part lines first room))))
  (define draft (%board-chat-text state 'draft))
  (define field
    (if (equal? (hash-try-get state 'typing) #t)
        (ui-field "Message the master" draft 'key "say" 'width 10 'grow #t 'focus #t 'placeholder "Message the master…")
        (%board-click-row "Message the master" "type:"
                          (list (list "i " "accent")
                                (list (%board-cut (if (equal? draft "") "Message the master…" draft) (max 1 (- width 6)))
                                      (if (equal? draft "") "ui-muted" "ui-text"))))))
  (append shown
          (map (lambda (n) (text (list (list " " "ui-text")))) (%board-count (- room (length shown))))
          (list (%board-chat-state state view chat lines first room width))
          (cond [(not (= (caddr place) 3)) (list field)]
                ;; The field typed in draws its own box.
                [(equal? (hash-try-get state 'typing) #t) (list (spacer 1) field (spacer 1))]
                [else (list (framed (list 'border 'rounded) field))])))
(define (%board-chat-text state key) (let ([v (hash-try-get state key)]) (if (string? v) v "")))

;; The chat beside or under the agents' list.
(define (%board-chat-card state view geo)
  (define place (%board-chat-place state view))
  (apply framed
         (list 'border 'rounded 'grow #t 'face (if (equal? (hash-try-get state 'typing) #t) 'accent 'border)
               'title (%board-cut "CHAT · the master · i type  c large" (max 1 (- (hash-ref geo 'chat-w) 4))))
         (text (list (list (string-append " " (%board-cut (car (%board-chat-summary view)) (max 1 (- (car place) 1)))) "ui-text")))
         (%board-chat-body state view place)))

;; The chat alone, in a buffer of its own: its elements, one under another.
(define (%board-chat-large state view)
  (define place (%board-chat-place state view))
  (define width (car place))
  (define of (hash-try-get %board-goal-of (hash-ref state 'buffer)))
  (define summary (if view (%board-chat-summary view) (list "Reading the goal…" "")))
  (define chip (if view (%board-chip (%s view "status")) (list "" "ui-muted")))
  (append
          (list (text (list (list (string-append (%board-cut (if of (cadr of) "") (max 1 (- width 30))) " ") "ui-heading") chip (list "  the master" "ui-muted"))))
          (map (lambda (line) (text (list (list (%board-cut line width) "ui-muted"))))
               (if (< (%board-state-number state 'rows 40) 18) (list (car summary)) summary))
          (%board-chat-body state view place)
          (map (lambda (spans) (text spans)) (%board-chat-keys state width))))

(define-component "board-goal"
  (lambda (state)
    (define view (%board-view (hash-ref state 'buffer)))
    (define focus (hash-ref state 'focus))
    (define typing (equal? (hash-try-get state 'typing) #t))
    ;; TAB leaves the field while it is typed in; the wheel is the chat's where there is one.
    (define (root gap chat?)
      (append (list 'border 'none 'padding 1 'gap gap) (if typing (list 'tab-key "tab") (list)) (if chat? (list 'wheel #t) (list))))
    (cond
      [(%board-large? state) (apply framed (root 0 #t) (%board-chat-large state view))]
      [(not view) (framed (list 'border 'none 'padding 1) (text "Reading the goal…" 'face 'ui-muted))]
      [else
        (let ([geo (%board-geometry state view)])
          (apply framed
                 (root (hash-ref geo 'gap) (> (hash-ref geo 'chat-rows) 0))
                 (append
                  (list (%board-goal-header view state geo))
                  ;; Only with a banner: an empty item would still take a gap, a row the geometry
                  ;; does not count (a live test: the keys went below a 640 by 480 window).
                  (if (%board-proposed? view)
                      (list (row (list 'gap 2)
                                 (text (list (list " ◆ Plan proposed by the master " "chip-warning")))
                                 (text (%board-keys (list (list "A" "approve") (list "b" "ask again, with a note"))))))
                      (list))
                  (if (hash-ref geo 'remote) (list (text (%board-remote-line view (hash-ref geo 'inner)))) (list))
                  ;; The panels shown; those hidden give their room to the others.
                  (if (hash-ref geo 'main?)
                      (list (apply row (list 'gap 2)
                                   (append (if (%board-shown? "timeline") (list (%board-master-panel state view geo)) (list))
                                           (if (%board-shown? "graph") (list (%board-graph-panel state view focus geo)) (list)))))
                      (list))
                  (cond [(and (%board-shown? "agents") (> (hash-ref geo 'chat-rows) 0))
                         (list ((if (hash-ref geo 'side) row column) (list 'gap (if (hash-ref geo 'side) 2 0))
                                (%board-agents-panel state view geo) (%board-chat-card state view geo)))]
                        [(%board-shown? "agents") (list (%board-agents-panel state view geo))]
                        [(hash-ref geo 'main?) (list)]
                        [else (list (text (append (list (list "Every panel is hidden: " "ui-muted"))
                                                  (%board-keys (list (list "T t" "timeline") (list "T g" "graph") (list "T a" "agents"))))))])
                  (list (apply column (list 'gap 0) (map (lambda (spans) (text spans)) (hash-ref geo 'keys)))))))]))
  (lambda (state event)
    (define cx (ui-event-context))
    (define buffer (hash-ref state 'buffer))
    (define name (ui-event-name event))
    (cond
      [(equal? name "tick")
       ;; The chat each time, the whole goal every third.
       (define ticks (+ 1 (%board-state-number state 'ticks 0)))
       (define size (%board-window-size cx buffer))
       (define sized (hash-insert (hash-insert (hash-insert state 'ticks ticks) 'cols (car size)) 'rows (cadr size)))
       (if (= (modulo ticks 3) 0)
           (%board-goal-refresh! cx buffer)
           (%board-chat-refresh! cx buffer sized))
       sized]
      [(equal? name "input") (hash-insert state 'draft (ui-event-value event))]
      [(equal? name "submit") (%board-chat-send! cx state)]
      [(and (equal? name "activate") (equal? (ui-event-key event) "tab")) (hash-insert state 'typing #f)]
      [(equal? name "wheel") (%board-chat-scrolled state (%board-view buffer) (or (string->number (ui-event-value event)) 0))]
      [else state]))
  (hash 'buffer "" 'focus #f 'outline #f 'rev 0 'region "graph" 'timeline 0 'seek #t 'need 0 'agent 0))

(define-major-mode "board-goal-mode" "Goal"
  "A goal: ? shows every key as a menu, with what cannot be done to the node in focus said. The header names what needs you and its keys; n goes to the next, y answers a worker's question. TAB gives the keys to the graph, the master's timeline or the agents' overview in turn: in the graph h and l follow edges, j and k move in a layer, RET shows the node; in the timeline j and k scroll it and RET goes to its top entry's node; in the agents j and k choose one (the focus goes to its node) and RET goes to its node, o opens its terminal, m messages it. The chat under the graph is with the master: i types to it (RET sends, ESC or TAB leaves the field), PageUp and PageDown scroll it, G goes to its newest, c opens it large. T t, T g and T a show or hide the timeline, the graph, and the agents with the chat, for every goal. t shows the whole timeline, m messages its worker (or the master), M the master, a accepts, b sends back, w marks the node to wait for your review (or lets the master accept it) and W every node, r retries, p pauses or resumes, o opens the agent's terminal, SPC peeks, K stops (asking), P asks the master to re-plan the node, F asks it to fix a conflict, e edits its title and who accepts it, + adds a node, = and - add and remove an edge, D removes the node (asking), v the outline, A approves the plan, H holds the master, R replaces it, C c turns Claude Code's Remote Control of it on or off (C y copies its link, C o opens it, C s shows it in full), g refreshes."
  ;; Every goal's buffer, `*NAME · goal*`, by its ending.
  (list "* · goal*"))

;; The goal buffer the command runs in, its project and goal, its view and its node in focus.
(define (%board-here cx)
  (define buffer (buffer-name cx))
  (define of (hash-try-get %board-goal-of buffer))
  (and of
       (let ([state (ui-state buffer)])
         (list buffer (car of) (cadr of) (%board-view buffer) (and state (hash-ref state 'focus))))))

(define (%board-in-goal cx procedure)
  (define here (%board-here cx))
  (if here (apply procedure here) (message! cx "This is not a goal's buffer")))

;; As %board-in-goal, refusing a proposed item.
(define (%board-in-node cx procedure)
  (%board-in-goal cx (lambda (buffer project goal view focus)
                       (if (%board-item? focus)
                           (message! cx %board-item-says)
                           (procedure buffer project goal view focus)))))

;; Moves the focus as the layout says.
(define (%board-goal-move! cx how)
  (%board-in-goal cx
   (lambda (buffer project goal view focus)
     (define around (and view (%g (%g (%g view "layout") "around") (if focus (number->string focus) ""))))
     (define (first-of key) (let ([l (%l around key)]) (if (null? l) #f (car l))))
     (define order (if view (%l (%g view "layout") "order") (list)))
     (define next
       (cond [(not focus) (if (null? order) #f (car order))]
             [(not around) focus]
             [(equal? how "left") (first-of "needs")]
             [(equal? how "right") (first-of "needed_by")]
             [(equal? how "up") (%g around "up")]
             [(equal? how "down") (%g around "down")]
             [else focus]))
     (define state (begin (%board-measure! cx buffer) (ui-state buffer)))
     (cond
       ;; TAB gave the master's timeline the keys: j and k scroll it.
       [(and state view (equal? (hash-ref state 'region) "master") (member how (list "up" "down")))
        (define room (%board-timeline-room (%board-geometry state view)))
        (define most (max 0 (- (length (%l view "timeline")) room)))
        (define top (%board-state-number state 'timeline 0))
        (define moved (%board-clamp (+ top (if (equal? how "down") 1 -1)) 0 most))
        (if (= moved top)
            (message! cx (if (equal? how "down") "The oldest is shown" "The newest is shown"))
            (ui-update! cx buffer (lambda (state) (hash-insert state 'timeline moved))))]
       ;; With the agents' overview: j and k choose an agent, and the focus goes to its node.
       [(and state view (equal? (hash-ref state 'region) "agents") (member how (list "up" "down")))
        (define runs (%board-agent-runs view))
        (define at (%board-agent-chosen state view))
        (define moved (%board-clamp (+ at (if (equal? how "down") 1 -1)) 0 (- (length runs) 1)))
        (define run (list-ref runs moved))
        (if (= moved at)
            (message! cx (if (equal? how "down") "The last agent is chosen" "The master is chosen"))
            (ui-update! cx buffer
                        (lambda (state)
                          (define chosen (hash-insert state 'agent moved))
                          (if (and run (> moved 0))
                              (%board-scrolled (hash-insert chosen 'focus (%g run "node")) view)
                              chosen))))]
       [next
        (ui-update! cx buffer (lambda (state) (if view (%board-scrolled (hash-insert state 'focus next) view) (hash-insert state 'focus next))))]
       [else (message! cx (cond [(equal? how "left") "It needs nothing"]
                                [(equal? how "right") "Nothing needs it"]
                                [else "No node there"]))]))))

(define (%board-region-shown? region)
  (%board-shown? (cond [(equal? region "master") "timeline"] [else region])))
;; The next region of the keys that is shown: graph, the master's timeline, the agents.
(define (%board-next-region region)
  (define order (list "graph" "master" "agents"))
  (define after (append (cdr (member region order)) order))
  (define shown (filter %board-region-shown? after))
  (if (null? shown) "graph" (car shown)))

(%board-command "board-goal-region" "board" "Give the keys to the next panel shown: the graph, the master's timeline (j and k scroll it, RET goes to its top entry's node) or the agents (j and k choose one, RET goes to its node)." "TAB"
  (lambda (cx)
    (%board-in-goal cx (lambda (buffer project goal view focus)
                         (ui-update! cx buffer (lambda (state) (hash-insert state 'region (%board-next-region (hash-ref state 'region)))))))))

;; Goes to where an agent works: its node in the graph (its detail when the graph is hidden),
;; or the master's card for the master (its whole timeline when that is hidden).
(define (%board-go-to! cx buffer view node)
  (cond
    [(not node)
     (if (%board-shown? "timeline")
         (ui-update! cx buffer (lambda (state) (hash-insert state 'region "master")))
         (%board-timeline-show! cx view))]
    [else
     (ui-update! cx buffer
                 (lambda (state)
                   (define moved (hash-insert (hash-insert state 'focus node) 'region (if (%board-shown? "graph") "graph" (hash-ref state 'region))))
                   (define row (%board-agent-of view node))
                   (%board-scrolled (if row (hash-insert moved 'agent row) moved) view)))
     (unless (%board-shown? "graph")
       (%board-ask! cx #f "board.card" (hash "card_id" node) "%board-detail-read"))]))

;; T t, T g and T a: a panel shown or hidden, kept by the board for every goal.
(define (%board-toggle-panel! cx name)
  (%board-in-goal cx
   (lambda (buffer project goal view focus)
     (define on (not (%board-shown? name)))
     (set! %board-panels (filter (lambda (p) (if (equal? p name) on (%board-shown? p))) %board-all-panels))
     (set! %board-panels-read #t)
     (ui-update! cx buffer
                 (lambda (state)
                   (define region (hash-ref state 'region))
                   (hash-insert (hash-insert state 'rev (+ 1 (hash-ref state 'rev)))
                                'region (if (%board-region-shown? region) region (%board-next-region region)))))
     (%board-act! cx "board.set_setting" (hash "key" "goal_panels" "value" (string-join %board-panels ","))
                  (string-append (string-upcase (substring name 0 1)) (substring name 1 (string-length name))
                                 (if on " shown" " hidden")
                                 (if (null? %board-panels) ": T t, T g or T a brings a panel back" ""))))))

(%board-command "board-goal-click" "board" "Go to where the agent of a clicked row works: its node in the graph (its detail with the graph hidden), or the master's card." "a click on a row of the agents or the timeline"
  (lambda (cx)
    (define data (command-data cx))
    (define buffer (and (pair? data) (car data)))
    (define goes (and (pair? data) (pair? (cdr data)) (cadr data)))
    (define view (and buffer (%board-view buffer)))
    (when (equal? goes "type:") (%board-chat-type! cx buffer))
    (when (and view (string? goes) (starts-with? goes "go:"))
      (define to (substring goes 3 (string-length goes)))
      (%board-go-to! cx buffer view (if (equal? to "master") #f (string->number to))))))

(%board-command "board-goal-toggle-timeline" "board" "Show or hide the master's card and its timeline, on every goal." "T t"
  (lambda (cx) (%board-toggle-panel! cx "timeline")))
(%board-command "board-goal-toggle-graph" "board" "Show or hide the graph, on every goal." "T g"
  (lambda (cx) (%board-toggle-panel! cx "graph")))
(%board-command "board-goal-toggle-agents" "board" "Show or hide the agents' overview, on every goal." "T a"
  (lambda (cx) (%board-toggle-panel! cx "agents")))

(%board-command "board-goal-next-need" "board" "Go to the next thing that needs you, which the header names with its keys." "n"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define needs (if view (%board-needs view) (list)))
       (if (null? needs)
           (message! cx "Nothing needs you here")
           (ui-update! cx buffer
                       (lambda (state)
                         ;; From the item in focus to the next; else to the one the header names.
                         (define at (%board-need-at state view))
                         (define next (if (%board-need-acts? state (cadr at)) (modulo (+ 1 (car at)) (length needs)) (car at)))
                         (define node (car (list-ref needs next)))
                         (define moved (hash-insert state 'need next))
                         (if node (%board-scrolled (hash-insert moved 'focus node) view) moved))))))))

;; The open question of a node in the last read, or #f.
(define (%board-question-of view id)
  (define found (filter (lambda (q) (equal? (%g q "node") id)) (%l view "questions")))
  (and (pair? found) (car found)))

(define %board-answering #f)
(%board-command "board-goal-answer" "board"
  "Answer the question a worker asked: the node in focus's, else the first one asked. The worker is told, and runs on."
  "y"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (if (and answer %board-answering)
        (let ([node %board-answering])
          (set! %board-answering #f)
          (%board-act! cx "board.answer_node" (hash "node" node "answer" answer)
                       (string-append "Answered node #" (number->string node))))
        (%board-in-goal cx
         (lambda (buffer project goal view focus)
           (define asked (if view (%l view "questions") (list)))
           (define q (or (and view focus (%board-question-of view focus)) (and (pair? asked) (car asked))))
           (if (not q)
               (message! cx "No worker asks anything here")
               (begin
                 (set! %board-answering (%n q "node"))
                 ;; RET on the node shows a long question whole.
                 (prompt-text! cx (string-append "#" (%s q "node") " asks: " (%s q "question") "  Answer: ")
                               "board-goal-answer" ""))))))))

(%board-command "board-goal-left" "board" "Go to a node the node in focus needs." "h"
  (lambda (cx) (%board-goal-move! cx "left")))
(%board-command "board-goal-right" "board" "Go to a node that needs the node in focus." "l"
  (lambda (cx) (%board-goal-move! cx "right")))
(%board-command "board-goal-down" "board" "Go to the next node of the layer." "j"
  (lambda (cx) (%board-goal-move! cx "down")))
(%board-command "board-goal-up" "board" "Go to the node before in the layer." "k"
  (lambda (cx) (%board-goal-move! cx "up")))

(%board-command "board-goal-outline" "board" "Switch the goal between its graph and an outline of its nodes." "v"
  (lambda (cx)
    (%board-in-goal cx (lambda (buffer project goal view focus)
                         (ui-update! cx buffer (lambda (state) (hash-insert state 'outline (not (hash-ref state 'outline)))))))))

(define (%board-node-action! cx action said)
  (%board-in-node cx
   (lambda (buffer project goal view focus)
     (if focus
         (%board-act! cx "board.node_action" (hash "node" focus "action" action "by" "user")
                      (string-append said " node #" (number->string focus)))
         (message! cx "No node in focus")))))

(%board-command "board-goal-accept" "board" "Accept the node in focus: its work is merged into the goal's branch." "a"
  (lambda (cx) (%board-node-action! cx "accept" "Accepted")))
(%board-command "board-goal-retry" "board" "Retry the node in focus." "r"
  (lambda (cx) (%board-node-action! cx "retry" "Retrying")))

(%board-command "board-goal-send-back" "board" "Send the node in focus back to its worker, with a note." "b"
  (lambda (cx)
    (define note (prompt-answer cx))
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define plan (and view (%board-item? focus) (%g view "plan")))
       (cond [(not focus) (message! cx "No node in focus")]
             [(and note plan)
              (%board-act! cx "board.node_action"
                           (hash "node" (%n plan "id") "action" "send_back" "by" "user" "note" note)
                           "Asked the master to plan again")]
             [note (%board-act! cx "board.node_action"
                                (hash "node" focus "action" "send_back" "by" "user" "note" note)
                                (string-append "Sent node #" (number->string focus) " back"))]
             [plan (prompt-text! cx "Ask again, with the note: " "board-goal-send-back" "")]
             [else (prompt-text! cx "Send back, with the note: " "board-goal-send-back" "")])))))

(%board-command "board-goal-approve" "board" "Approve the plan the goal's master proposed." "A"
  (lambda (cx) (%board-in-goal cx (lambda (buffer project goal view focus) (%board-approve! cx project goal)))))

(%board-command "board-goal-hold" "board"
  "Hold the goal's master, or let it go: while it is held its workers go on and nothing new starts."
  "H"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define held (%board-held? view))
       (%board-act! cx "board.hold_master" (hash "project" project "goal" goal "held" (not held))
                    (if held "Let the master go" "Held the master: workers go on, nothing new starts"))))))

(%board-command "board-goal-replace" "board" "Start the goal's master again, a new run in place of the old." "R"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (%board-act! cx "board.replace_master" (hash "project" project "goal" goal) "Started the master again")))))

;; Messages a run of the goal (the master when run is #f), asking for the text.
(define %board-messaging #f)
(define (%board-message! cx project goal run who)
  (set! %board-messaging (list project goal run who))
  (prompt-text! cx (string-append "Message " who ": ") "%board-message-send" ""))

(%board-command "%board-message-send" "board" "Send the message typed to the agent it was asked for." "M-x b o a r d - m e s s a g e - s e n d RET"
  (lambda (cx)
    (define body (prompt-answer cx))
    (when (and %board-messaging body (not (equal? (trim body) "")))
      (define m %board-messaging)
      (%board-act! cx "board.say"
                   (if (list-ref m 2)
                       (hash "project" (car m) "goal" (cadr m) "to_run" (list-ref m 2) "body" body)
                       (hash "project" (car m) "goal" (cadr m) "body" body))
                   (string-append "Sent to " (list-ref m 3))))
    (set! %board-messaging #f)))

(%board-command "board-goal-message" "board" "Message the worker of the node in focus, or the master if none runs." "m"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define chosen (and view (%board-chosen-run buffer view)))
       (define run (if chosen (and (not (equal? (%s chosen "role") "master")) chosen) (and view focus (%board-run-of view focus))))
       (if run
           (%board-message! cx project goal (%n run "id") (string-append "the worker of #" (%s run "node")))
           (%board-message! cx project goal #f "the master"))))))

;; The agent chosen in the overview, when it has the keys: its run, or #f.
(define (%board-chosen-run buffer view)
  (define state (ui-state buffer))
  (cond [(not state) #f]
        ;; The large chat is with the master.
        [(%board-large? state) (%board-master-run view)]
        [else (and (equal? (hash-ref state 'region) "agents")
                   (list-ref (%board-agent-runs view) (%board-agent-chosen state view)))]))

(%board-command "board-goal-message-master" "board" "Message the goal's master." "M"
  (lambda (cx)
    (%board-in-goal cx (lambda (buffer project goal view focus) (%board-message! cx project goal #f "the master")))))

;; Asks the master about the node in focus, in words it can act on.
(define (%board-ask-master! cx words)
  (%board-in-node cx
   (lambda (buffer project goal view focus)
     (if focus
         (%board-act! cx "board.say" (hash "project" project "goal" goal
                                           "body" (string-append (words focus) " (asked by the user)"))
                      "Asked the master")
         (message! cx "No node in focus")))))

(%board-command "board-goal-replan" "board" "Ask the master to plan the node in focus again." "P"
  (lambda (cx) (%board-ask-master! cx (lambda (id) (string-append "Please re-plan node #" (number->string id) " with revise_graph.")))))
(%board-command "board-goal-fix" "board" "Ask the master to fix the merge conflict of the node in focus." "F"
  (lambda (cx) (%board-ask-master! cx (lambda (id) (string-append "Node #" (number->string id) " is blocked by a merge conflict: retry it with retry_node so a worker resolves it.")))))

(define (%board-run-key! cx action said)
  (%board-in-goal cx
   (lambda (buffer project goal view focus)
     (define run (and view focus (%board-run-of view focus)))
     (if run
         (%board-act! cx "board.run_action" (hash "run" (%n run "id") "action" action) said)
         (message! cx "No worker runs on the node in focus")))))

(%board-command "board-goal-pause" "board" "Pause the worker of the node in focus, or resume it." "p"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define run (and view focus (%board-run-of view focus)))
       (if (and run (%g run "paused"))
           (%board-run-key! cx "resume" "Resumed the worker")
           (%board-run-key! cx "pause" "Paused the worker"))))))

(define %board-stopping #f)
(%board-command "board-goal-stop" "board" "Stop the worker of the node in focus, after asking." "K"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define run (and view focus (%board-run-of view focus)))
       (if run
           (begin (set! %board-stopping (%n run "id"))
                  (prompt! cx "Stop this worker? Its node fails; r retries it. " "%board-stop-chosen" (list "Keep it running" "Stop it")))
           (message! cx "No worker runs on the node in focus"))))))

(%board-command "%board-stop-chosen" "board" "Stop the run if the user said so." "M-x b o a r d - s t o p - c h o s e n RET"
  (lambda (cx)
    (when (and %board-stopping (equal? (prompt-answer cx) "Stop it"))
      (%board-act! cx "board.run_action" (hash "run" %board-stopping "action" "stop") "Asked the agent to stop"))
    (set! %board-stopping #f)))

;; Opens a run's terminal: what it shows is replayed, keys go to it, and leaving it leaves the
;; agent running.
(define (%board-open-terminal! cx label dir)
  (define name (string-append "*agent " label "*"))
  (unless (and (member name (buffer-names cx)) (process-running? cx name))
    (start-terminal! cx name (list "@agent-run" dir) dir ""))
  (display-buffer cx name))

(%board-command "board-goal-terminal" "board" "Open the terminal of the worker of the node in focus, or the master's." "o"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define run (and view (or (%board-chosen-run buffer view) (and focus (%board-run-of view focus)) (%board-master-run view))))
       (if run
           (%board-open-terminal! cx (string-append goal " " (if (equal? (%s run "role") "master") "master" (string-append "#" (number->string (%n run "node")))))
                                  (%s run "dir"))
           (message! cx "No agent runs here"))))))

;; A node's detail, or a run's screen, in a buffer of text. Its long lines wrap at the window's edge.
(set-setting-for! (list 'buffer "*board: node*") 'wrap #t)
(set-setting-for! (list 'buffer "*board: peek*") 'wrap #t)
(define (%board-text! cx name lines)
  (set-linked-text! cx name (map (lambda (line) (string-append line "\n")) lines))
  (display-buffer cx name))

(%board-command "board-goal-peek" "board" "Show the last rows of the screen of the worker of the node in focus." "SPC"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define run (and view focus (%board-run-of view focus)))
       (if run
           (%board-ask! cx #f "board.run_tail" (%board-sized cx (hash "run" (%n run "id") "lines" 40)) "%board-peek-read")
           (message! cx "No worker runs on the node in focus"))))))

(%board-command "%board-peek-read" "board" "Show a run's screen as the task read it." "M-x b o a r d - p e e k - r e a d RET"
  (lambda (cx)
    (define answer (%board-newest cx "peek"))
    (when answer
      (%board-text! cx "*board: peek*" (cons (string-append "Run " (%s answer "run") " · its screen, last rows") (split-many (%s answer "text") "\n"))))))

(define (%board-timeline-show! cx view)
  (%board-text! cx "*board: timeline*"
                (map (lambda (row) (string-append (list-ref row 3) " " (list-ref row 2)))
                     (%board-timeline-rows view))))
(set-setting-for! (list 'buffer "*board: timeline*") 'wrap #t)

(%board-command "board-goal-timeline" "board" "Show the goal's whole timeline, each event in full." "t"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (if view (%board-timeline-show! cx view) (message! cx "Reading the goal…"))))))

(%board-command "board-goal-detail" "board" "Show the node in focus, or with the master in focus (TAB) the whole timeline." "RET"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define item (and view (%board-item? focus) (%board-node view focus)))
       (define state (ui-state buffer))
       (define region (hash-ref state 'region))
       (cond [(and view (equal? region "master"))
              ;; The top entry of the timeline: its node, else the whole timeline.
              (define rows (%l view "timeline"))
              (define top (%board-clamp (%board-state-number state 'timeline 0) 0 (max 0 (- (length rows) 1))))
              (define node (and (pair? rows) (%g (list-ref rows top) "node")))
              (if (number? node) (%board-go-to! cx buffer view node) (%board-timeline-show! cx view))]
             [(and view (equal? region "agents"))
              (define run (list-ref (%board-agent-runs view) (%board-agent-chosen state view)))
              (%board-go-to! cx buffer view (and run (not (equal? (%s run "role") "master")) (%g run "node")))]
             [item (%board-text! cx "*board: node*" (%board-item-lines item))]
             [focus (%board-ask! cx #f "board.card" (hash "card_id" focus) "%board-detail-read")]
             [else (message! cx "No node in focus")])))))

(define (%board-item-lines item)
  (define (listed key) (let ([l (%l item key)]) (if (null? l) "none" (string-join l ", "))))
  (define needs (%l item "needs"))
  (list (string-append "#" (%board-number (%g item "id")) " " (%s item "title") " (proposed)")
        (string-append "after: " (if (null? needs) "nothing" (string-join (map (lambda (id) (string-append "#" (%board-number id))) needs) ", ")))
        (string-append "agent: " (if (%g item "agent") (string-append (%s item "agent") (if (%g item "model") (string-append " · " (%s item "model")) "")) "the engine's choice"))
        (string-append "files: " (listed "files"))
        (string-append "tags: " (listed "tags"))
        (string-append "when done: " (%board-review-words item))
        "" (%s item "detail")))

(%board-command "%board-detail-read" "board" "Show a node's detail as the task read it." "M-x b o a r d - d e t a i l - r e a d RET"
  (lambda (cx)
    (define answer (%board-newest cx "detail"))
    (when answer
      (define card (or (%g answer "card") answer))
      (%board-text! cx "*board: node*"
                    (append (list (string-append "#" (%s card "id") " " (%s card "title"))
                                  (string-append "status: " (%s card "node") " · kind: " (%s card "kind")))
                            (if (%g answer "reviewer") (list (string-append "when done: " (%board-review-words answer))) (list))
                            (list "" (%s card "detail"))
                            (let ([open (filter (lambda (q) (not (string? (%g q "answer")))) (%l answer "questions"))])
                              (if (null? open) (list) (cons "" (cons "ASKS (y answers it)" (map (lambda (q) (%s q "text")) open)))))
                            (if (equal? (%s card "handoff") "") (list) (list "" "HANDOFF" (%s card "handoff")))
                            (if (equal? (%s card "review") "") (list) (list "" "REVIEW NOTE" (%s card "review")))
                            (let ([diff (%s (%g answer "worktree") "diff")])
                              (if (equal? diff "") (list) (cons "" (cons "CHANGES" (split-many diff "\n"))))))))))

;; e: the title, then who accepts the node; both are changed once the second is answered.
(define %board-editing #f)
(define %board-edit-accepts (list "The master accepts it" "It waits for my review"))
(%board-command "%board-goal-edit-accepts" "board" "Change the node to the title typed and who accepts it chosen." "M-x b o a r d - g o a l - e d i t - a c c e p t s RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (define it %board-editing)
    (set! %board-editing #f)
    (when (and it (member chosen %board-edit-accepts))
      (%board-act! cx "board.edit_node"
                   (hash "node" (car it) "title" (cadr it) "user_review" (equal? chosen (cadr %board-edit-accepts)))
                   "Changed the node"))))

;; w and W: which nodes wait for the user's review.
(%board-command "board-goal-review" "board"
  "Mark the node in focus, or of the proposed plan, for your review: once it is done it waits for you, and what needs it does not start before. On a marked node, let the master accept it."
  "w"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define node (and view focus (%board-node view focus)))
       (cond [(not node) (message! cx "No node in focus")]
             [(member (%s node "shown") (list "done" "removed"))
              (message! cx (string-append "#" (%board-number focus) " is " (%s node "shown") ": it is not reviewed any more"))]
             [else
              (define on (not (%g node "user_review")))
              (%board-act! cx "board.mark_review" (hash "project" project "goal" goal "node" focus "on" on)
                           (if on
                               (string-append "#" (%board-number focus) " waits for your review once it is done")
                               (string-append "#" (%board-number focus) " is not marked: the master accepts it, unless M-x board-who-accepts says you do")))])))))

(define %board-reviewing #f)
(define (%board-review-all! cx project goal on)
  (%board-act! cx "board.mark_review" (hash "project" project "goal" goal "on" on)
               (if on "Every node of the goal waits for your review once it is done"
                   "The master accepts the goal's nodes, unless M-x board-who-accepts says you do")))
(%board-command "board-goal-review-all" "board"
  "Mark every unfinished node of the goal for your review, and those it gets later; or, when they are, let the master accept them, after asking."
  "W"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (cond [(not view) (message! cx "The goal is not read yet")]
             [(not (%g view "review_all")) (%board-review-all! cx project goal #t)]
             [else
              (set! %board-reviewing (list project goal))
              (prompt! cx "Every node waits for your review. Let the master accept them instead? " "%board-goal-review-none"
                       (list "Keep them waiting for me" "Let the master accept them"))])))))
(%board-command "%board-goal-review-none" "board" "Take the mark off every node if the user said so." "M-x b o a r d - g o a l - r e v i e w - n o n e RET"
  (lambda (cx)
    (define it %board-reviewing)
    (set! %board-reviewing #f)
    (when (and it (equal? (prompt-answer cx) "Let the master accept them"))
      (%board-review-all! cx (car it) (cadr it) #f))))

;; Claude Code's Remote Control of the master: its session at claude.ai and in the mobile app.
(define (%board-remote-link cx view)
  (define link (%s (%g view "remote") "link"))
  (cond [(not (equal? link "")) link]
        [else (message! cx (if (equal? (%s (%g view "remote") "state") "on")
                               "The link comes with the master's next step"
                               "Remote Control is off: C c turns it on"))
              #f]))
(%board-command "board-goal-remote" "board"
  "Turn Claude Code's Remote Control of the goal's master on, so that you can go on with it at claude.ai or in the mobile app, under your own account; or, when it is on, open its panel in the master's terminal, where Disconnect this session turns it off."
  "C c"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define remote (%g view "remote"))
       (define cannot (%s remote "cannot"))
       (cond [(not view) (message! cx "The goal is not read yet")]
             [(not remote) (message! cx "No master runs: R starts one")]
             [(not (equal? cannot "")) (message! cx cannot)]
             [else
              (%board-ask! cx #f "board.remote_control"
                           (hash "project" project "goal" goal "on" (not (equal? (%s remote "state") "on")))
                           "%board-goal-remote-done")])))))
(%board-command "%board-goal-remote-done" "board" "Say how Remote Control went, and show the panel that turns it off." "M-x b o a r d - g o a l - r e m o t e - d o n e RET"
  (lambda (cx)
    (define answer (%board-answer cx))
    (when answer
      (cond [(%g answer "panel")
             (%board-open-terminal! cx "master: Remote Control" (%s answer "dir"))
             (message! cx "Choose Disconnect this session in the master's terminal: Claude Code turns it off only there")]
            [(%g answer "on") (message! cx "Remote Control is being turned on: its link shows on the goal's screen")]
            [else (message! cx "Remote Control is off")]))
    (%board-refresh-all! cx)))
(%board-command "board-goal-remote-copy" "board" "Copy the link of the master's Remote Control. Whoever opens it needs your claude.ai account." "C y"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define link (%board-remote-link cx view))
       (when link
         (copy! cx (list link))
         (message! cx "The link is copied"))))))
(%board-command "board-goal-remote-open" "board" "Open the master's Remote Control at claude.ai, in Vyne's browser or the system's." "C o"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define link (%board-remote-link cx view))
       (when link (open-link! cx link))))))
(%board-command "board-goal-remote-show" "board" "Show the link of the master's Remote Control in full, or why it could not be turned on." "C s"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (define remote (%g view "remote"))
       (define (one key) (let ([said (%s remote key)]) (if (equal? said "") #f said)))
       (%board-text! cx "*board: remote control*"
                     (list (string-append "Remote Control of the master of " goal) ""
                           (or (one "link") (one "why") (one "cannot")
                               (cond [(equal? (one "state") "on") "On. Its link comes with the master's next step."]
                                     [(equal? (one "state") "asked") "Connecting."]
                                     [else "Off. C c on the goal's screen turns it on."]))))))))
(set-setting-for! (list 'buffer "*board: remote control*") 'wrap #t)

(%board-command "board-goal-edit" "board" "Change the title of the node in focus, then whether you or the master accepts it." "e"
  (lambda (cx)
    (define title (prompt-answer cx))
    (%board-in-node cx
     (lambda (buffer project goal view focus)
       (cond [(not focus) (message! cx "No node in focus")]
             [title
              (set! %board-editing (list focus title))
              (define marked (%g (%board-node view focus) "user_review"))
              (define now (if marked (cadr %board-edit-accepts) (car %board-edit-accepts)))
              (prompt! cx "When it is done: " "%board-goal-edit-accepts"
                       (cons (list now "as now") (filter (lambda (words) (not (equal? words now))) %board-edit-accepts)))]
             [else (prompt-text! cx "Title: " "board-goal-edit" (%s (%board-node view focus) "title"))])))))

(%board-command "board-goal-add-node" "board" "Add a node to the goal, after the node in focus." "+"
  (lambda (cx)
    (define title (prompt-answer cx))
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (cond [title (%board-act! cx "board.add_node"
                                 (hash "project" project "goal" goal "title" title "needs" (if focus (list focus) (list)))
                                 "Added a node")]
             [else (prompt-text! cx "New node's title: " "board-goal-add-node" "")])))))

;; The nodes of the view as choices: "#id title".
(define (%board-node-choices view ids)
  (map (lambda (id) (string-append "#" (number->string id) " " (%s (%board-node view id) "title"))) ids))
(define (%board-choice-id text) (string->number (substring text 1 (min (string-length text) (or (%board-space text) (string-length text))))))
(define (%board-space text)
  (let loop ([i 0]) (cond [(>= i (string-length text)) #f] [(equal? (string-ref text i) #\space) i] [else (loop (+ i 1))])))

(define (%board-set-needs! cx edit prompt-label command)
  (define chosen (prompt-answer cx))
  (%board-in-node cx
   (lambda (buffer project goal view focus)
     (define node (and focus (%board-node view focus)))
     (define needs (if node (%l node "needs") (list)))
     (cond [(not node) (message! cx "No node in focus")]
           [chosen (%board-act! cx "board.set_needs" (hash "card_id" focus "needs" (edit needs (%board-choice-id chosen)))
                                "Changed what the node needs")]
           [else (define offered (if (equal? command "board-goal-add-edge")
                                     (filter (lambda (id) (not (or (equal? id focus) (member id needs)))) (%l (%g view "layout") "order"))
                                     needs))
                 (if (null? offered)
                     (message! cx "No node to choose")
                     (prompt! cx prompt-label command (%board-node-choices view offered)))]))))

(%board-command "board-goal-add-edge" "board" "Make the node in focus need another node." "="
  (lambda (cx) (%board-set-needs! cx (lambda (needs id) (append needs (list id))) "It needs: " "board-goal-add-edge")))
(%board-command "board-goal-remove-edge" "board" "Take a node out of what the node in focus needs." "-"
  (lambda (cx) (%board-set-needs! cx (lambda (needs id) (filter (lambda (n) (not (equal? n id))) needs)) "It no longer needs: " "board-goal-remove-edge")))

;; D: the node is removed (cancelled) once the user says so; what it is and who waits on it are
;; in the question.
(define %board-removing #f)
(define (%board-remove-question view node)
  (define id (%g node "id"))
  (define (gone? need) (let ([n (%board-node view need)]) (or (not n) (member (%s n "shown") (list "done" "removed")))))
  (define waiting (filter (lambda (n) (and (equal? (%s n "shown") "pending") (member id (%l n "needs")))) (%l view "nodes")))
  (define freed (filter (lambda (n) (null? (filter (lambda (need) (not (or (equal? need id) (gone? need)))) (%l n "needs")))) waiting))
  (define (named nodes) (string-join (map (lambda (n) (string-append "#" (%board-number (%g n "id")))) nodes) ", "))
  (string-append "Remove #" (%board-number id) " " (%board-cut (%s node "title") 32) "? "
                 (if (%board-run-of view id) "Its worker is stopped. " "")
                 (cond [(null? waiting) "No node waits on it. "]
                       [(null? freed) (string-append (named waiting) " still " (if (null? (cdr waiting)) "waits" "wait") " for others. ")]
                       [else (string-append (named freed) " can then start. ")])
                 "Its branch and worktree are kept. "))

(%board-command "board-goal-remove" "board"
  "Remove the node in focus from the goal, after asking: its worker is stopped, and nodes that waited on it no longer do. Its branch and worktree are kept. A done node stays, as its work is merged."
  "D"
  (lambda (cx)
    (%board-in-node cx
     (lambda (buffer project goal view focus)
       (define node (and view focus (%board-node view focus)))
       (define why (and node (%board-keeps node)))
       (cond [(not node) (message! cx "No node in focus")]
             [why (message! cx (string-append "#" (%board-number focus) " stays: " why))]
             [else
              (define around (%g (%g (%g view "layout") "around") (number->string focus)))
              (define near (filter number? (append (list (%g around "down") (%g around "up")) (%l around "needs") (%l around "needed_by"))))
              (set! %board-removing (list buffer focus (if (null? near) #f (car near))))
              (prompt! cx (%board-remove-question view node) "%board-goal-remove-chosen" (list "Keep it" "Remove it"))])))))

;; Why a node cannot be removed, or #f.
(define (%board-keeps node)
  (cond [(equal? (%s node "kind") "plan") "it is the goal's plan"]
        [(equal? (%s node "shown") "done") "its work is merged"]
        [(equal? (%s node "shown") "removed") "it is removed already"]
        [else #f]))

(%board-command "%board-goal-remove-chosen" "board" "Remove the node if the user said so." "M-x b o a r d - g o a l - r e m o v e - c h o s e n RET"
  (lambda (cx)
    (if (and %board-removing (equal? (prompt-answer cx) "Remove it"))
        (%board-ask! cx #f "board.node_action" (hash "node" (cadr %board-removing) "action" "cancel" "by" "user") "%board-goal-removed")
        (set! %board-removing #f))))

(%board-command "%board-goal-removed" "board" "Say the node is removed, put the focus on the one beside it, and refresh the board." "M-x b o a r d - g o a l - r e m o v e d RET"
  (lambda (cx)
    (define answer (%board-answer cx))
    (define it %board-removing)
    (set! %board-removing #f)
    (when (and answer it)
      (when (member (car it) (buffer-names cx))
        (ui-update! cx (car it) (lambda (state) (if (equal? (hash-ref state 'focus) (cadr it)) (hash-insert state 'focus (list-ref it 2)) state))))
      (message! cx (string-append "Removed node #" (number->string (cadr it)) "; its branch and worktree are kept"
                                  (if (%g answer "host") (string-append "; the agent's host: " (%s answer "host")) ""))))
    (%board-refresh-all! cx)))

;;; `?`: every key of a screen as a menu, made as it is opened, so that what cannot be done to
;;; what is in focus is said. A test holds each menu to its mode's bindings.

;; An entry that runs a command, with why it cannot now (#f when it can).
(define (%board-entry keys words command . why)
  (define entry (menu-action keys words (lambda (cx arguments) (run-command! cx command))))
  (if (and (pair? why) (car why)) (menu-unavailable entry (car why)) entry))
(define (%board-asking-entry keys words command . why)
  (define entry (apply %board-entry (cons keys (cons words (cons command why)))))
  (if (and (pair? why) (car why)) entry (menu-destructive entry)))

(define (%board-goal-groups cx)
  (define here (%board-here cx))
  (define buffer (car here))
  (define view (list-ref here 3))
  (define focus (list-ref here 4))
  (%board-measure! cx buffer)
  (define state (ui-state buffer))
  (define node (and view focus (%board-node view focus)))
  (define item (and node (%board-item? focus)))
  (define shown (if node (%s node "shown") ""))
  (define run (and node (%board-run-of view focus)))
  (define master (and view (%board-master-run view)))
  (define chosen (and view (%board-chosen-run buffer view)))
  ;; What o and m act on: the agent chosen with the agents' keys, else the node's worker.
  (define worker (if chosen (not (equal? (%s chosen "role") "master")) run))
  (define proposed (and view (%board-proposed? view)))
  (define around (and node (%g (%g (%g view "layout") "around") (number->string focus))))
  (define no-chat (if (and view (%board-chat-place state view)) #f "no room"))
  ;; Why not, for what acts on the node: none, a proposed item, or its status.
  (define no-node (cond [(not view) "reading the goal"] [(not node) "no node"] [item "only proposed"] [else #f]))
  (define (unless-node why) (or no-node why))
  (define no-run (if run #f "no worker"))
  (define remote (and view (%g view "remote")))
  (define no-link (if (equal? (%s remote "link") "") "no link" #f))
  (define (panel key name) (%board-entry key (string-append (if (%board-shown? name) "Hide the " "Show the ") name) (string-append "board-goal-toggle-" name)))
  (list
   (list (if node (string-append "Node #" (%board-number focus) (if item " (proposed)" (string-append " · " (caddr (%board-status shown))))) "Node")
         (%board-entry "RET" "Show in full" "board-goal-detail" (if (or node (not (equal? (hash-ref state 'region) "graph"))) #f "no node"))
         (%board-entry "a" "Accept" "board-goal-accept" (unless-node (if (equal? shown "needs_review") #f "not in review")))
         (%board-entry "b" "Send back, with a note" "board-goal-send-back" (if (and item proposed) #f (unless-node (if (equal? shown "needs_review") #f "not in review"))))
         (%board-entry "r" "Retry" "board-goal-retry" (unless-node (if (member shown (list "running" "failed" "blocked")) #f "it did not fail")))
         (%board-entry "w" (if (and node (%g node "user_review")) "Let the master accept it" "Wait for my review") "board-goal-review"
                       (cond [(not node) (if view "no node" "reading the goal")] [(member shown (list "done" "removed")) shown] [else #f]))
         (%board-entry "e" "Change its title and review" "board-goal-edit" no-node)
         (%board-asking-entry "D" "Remove" "board-goal-remove" (unless-node (and node (%board-keeps node)))))
   (list "Agent"
         (%board-entry "SPC" "See its screen" "board-goal-peek" no-run)
         (%board-entry "o" (if (or worker (not master)) "Open its terminal" "Open the master's terminal") "board-goal-terminal" (if (or chosen run master) #f "none runs"))
         (%board-entry "m" (if worker "Message it" "Message the master") "board-goal-message")
         (%board-entry "y" "Answer a worker" "board-goal-answer" (if (and view (pair? (%l view "questions"))) #f "none asked"))
         (%board-entry "p" (if (and run (%g run "paused")) "Resume" "Pause") "board-goal-pause" no-run)
         (%board-asking-entry "K" "Stop" "board-goal-stop" no-run))
   (list "Master"
         (%board-entry "i" "Type to it in the chat" "board-chat-type")
         (%board-entry "M" "Message it" "board-goal-message-master")
         (%board-entry "A" "Approve its plan" "board-goal-approve" (if proposed #f "none waits"))
         (%board-entry "P" "Plan the node again" "board-goal-replan" no-node)
         (%board-entry "F" "Fix its conflict" "board-goal-fix" (unless-node (if (equal? shown "blocked") #f "not blocked")))
         (%board-entry "H" (if (%board-held? view) "Let it go" "Hold it") "board-goal-hold")
         (%board-entry "R" "Start it again" "board-goal-replace")
         (%board-entry "W" (if (and view (%g view "review_all")) "Let it accept every node" "I review every node") "board-goal-review-all"
                       (if view #f "reading the goal")))
   (list "Remote Control"
         (%board-entry "C c" (if (equal? (%s remote "state") "on") "Turn it off" "Turn it on") "board-goal-remote"
                       (cond [(not view) "reading the goal"] [(not remote) "no master runs"] [(not (equal? (%s remote "cannot") "")) "only Claude Code has it"] [else #f]))
         (%board-entry "C y" "Copy its link" "board-goal-remote-copy" no-link)
         (%board-entry "C o" "Open its link" "board-goal-remote-open" no-link)
         (%board-entry "C s" "Show it in full" "board-goal-remote-show" (if view #f "reading the goal")))
   (list "Chat"
         (%board-entry "c" "Open it large" "board-chat")
         (%board-entry "G" "Go to its newest" "board-chat-newest" no-chat)
         (%board-entry "<prior>" "Page up" "board-chat-page-up" no-chat)
         (%board-entry "<next>" "Page down" "board-chat-page-down" no-chat)
         (%board-entry "M-v" "Page up" "board-chat-page-up" no-chat)
         (%board-entry "C-v" "Page down" "board-chat-page-down" no-chat)
         (%board-entry "ESC" "Leave its field" "board-chat-leave" (if (equal? (hash-try-get state 'typing) #t) #f "not typing")))
   (list "Graph"
         (%board-entry "+" "Add a node after it" "board-goal-add-node" (and item "only proposed"))
         (%board-entry "=" "Make it need a node" "board-goal-add-edge" no-node)
         (%board-entry "-" "Drop a need" "board-goal-remove-edge" (unless-node (if (and node (pair? (%l node "needs"))) #f "needs nothing")))
         (%board-entry "v" (if (hash-ref state 'outline) "As a graph" "As an outline") "board-goal-outline"))
   (list "Go to"
         (%board-entry "n" "What needs you next" "board-goal-next-need" (if (and view (pair? (%board-needs view))) #f "nothing does"))
         (%board-entry "h" "A node it needs" "board-goal-left" (if (and around (pair? (%l around "needs"))) #f "none"))
         (%board-entry "l" "A node that needs it" "board-goal-right" (if (and around (pair? (%l around "needed_by"))) #f "none"))
         (%board-entry "j" "Down, or scroll" "board-goal-down")
         (%board-entry "k" "Up, or scroll" "board-goal-up")
         (%board-entry "TAB" "The next panel" "board-goal-region")
         (%board-entry "t" "The whole timeline" "board-goal-timeline" (if view #f "reading the goal"))
         (%board-entry "g" "Read it again" "board-refresh"))
   (list "Panels" (panel "T t" "timeline") (panel "T g" "graph") (panel "T a" "agents"))))

(%board-command "board-goal-menu" "board" "Show every key of the goal's screen as a menu: a key runs its action on the node in focus, and what cannot be done to it says why." "?"
  (lambda (cx)
    (if (%board-here cx)
        (%menu-fresh cx "board-goal-menu" "Goal" (lambda () (%board-goal-groups cx)))
        (message! cx "This is not a goal's buffer"))))

(%board-command "board-chat-menu" "board" "Show every key of the large chat as a menu." "?"
  (lambda (cx)
    (%menu-fresh cx "board-chat-menu" "Chat with the master"
      (lambda ()
        (define here (%board-here cx))
        (define master (and here (list-ref here 3) (%board-master-run (list-ref here 3))))
        (list (list "Master"
                    (%board-entry "i" "Type to it" "board-chat-type")
                    (%board-entry "ESC" "Leave the field" "board-chat-leave" "not typing")
                    (%board-entry "o" "Open its terminal" "board-goal-terminal" (if master #f "not running"))
                    (%board-entry "c" "Back to the goal" "board-chat")
                    (%board-entry "g" "Read it again" "board-refresh"))
              (list "Scroll"
                    (%board-entry "j" "Down a line" "board-chat-down")
                    (%board-entry "k" "Up a line" "board-chat-up")
                    (%board-entry "<next>" "Page down" "board-chat-page-down")
                    (%board-entry "<prior>" "Page up" "board-chat-page-up")
                    (%board-entry "C-v" "Page down" "board-chat-page-down")
                    (%board-entry "M-v" "Page up" "board-chat-page-up")
                    (%board-entry "G" "The newest" "board-chat-newest")))))))

(%board-command "board-goals-menu" "board" "Show every key of the list of goals as a menu." "?"
  (lambda (cx)
    (%menu-fresh cx "board-goals-menu" "Goals"
      (lambda ()
        (define goal (%board-goal-at cx))
        (define none (if goal #f "no goal"))
        (define status (if goal (%s goal "status") ""))
        (list (list (if goal (%board-cut (%s goal "title") 40) "Goal")
                    (%board-entry "RET" "Open" "board-goal-open-at" none)
                    (%board-entry "A" "Approve its plan" "board-goals-approve" (or none (if (equal? status "proposed") #f "none waits")))
                    (%board-entry "R" "Start its master" "board-goals-start" (or none (if (equal? status "waiting") #f "it has one")))
                    (%board-asking-entry "D" "Drop" "board-goals-drop" none))
              (list "Goals"
                    (%board-entry "n" "New goal" "board-new-goal")
                    (%board-entry "j" "Next" "board-goals-next" none)
                    (%board-entry "k" "Previous" "board-goals-previous" none)
                    (%board-entry "a" "The agents" "board-agents")
                    (%board-entry "W" "Worktrees left behind" "board-worktrees")
                    (%board-entry "g" "Read again" "board-refresh")))))))

(%board-command "board-worktrees-menu" "board" "Show every key of the worktrees left behind as a menu." "?"
  (lambda (cx)
    (%menu-fresh cx "board-worktrees-menu" "Worktrees"
      (lambda ()
        (define none (if (%board-tree-at cx) #f "no worktree"))
        (list (list "Worktrees"
                    (%board-entry "m" "Choose, or leave out" "board-worktrees-choose" none)
                    (%board-entry "a" "Choose every clean one" "board-worktrees-choose-clean" none)
                    (%board-asking-entry "x" "Remove" "board-worktrees-remove" none)
                    (%board-entry "j" "Next" "board-worktrees-next" none)
                    (%board-entry "k" "Previous" "board-worktrees-previous" none)
                    (%board-entry "g" "Read again" "board-worktrees-refresh")))))))

(%board-command "board-agents-menu" "board" "Show every key of the agents' screen as a menu." "?"
  (lambda (cx)
    (%menu-fresh cx "board-agents-menu" "Agents"
      (lambda ()
        (define row (%board-agent-at cx))
        (define orphan (and row (equal? (cadr row) "orphan")))
        (define run (and row (not orphan) (caddr row)))
        (define none (cond [(not row) "no agent"] [orphan "an orphan"] [else #f]))
        (define live (and run (member (%s run "state") (list "starting" "running"))))
        (define not-live (or none (if live #f "it ended")))
        (list (list "Agent"
                    (%board-entry "RET" "Open its terminal" "board-agent-open" none)
                    (%board-entry "SPC" "Peek at its screen" "board-agent-peek" none)
                    (%board-entry "m" "Message it" "board-agent-message" not-live)
                    (%board-entry "p" (if (and run (%g run "paused")) "Resume" "Pause") "board-agent-pause" not-live)
                    (%board-entry "r" "Start it again" "board-agent-restart" none)
                    (%board-asking-entry "K" "Stop" "board-agent-stop" (if orphan #f not-live))
                    (%board-entry "x" "Dismiss" "board-agent-dismiss" (or none (if live "it runs" #f)))
                    (%board-entry "a" "Adopt" "board-agent-adopt" (if orphan #f "not an orphan")))
              (list "Go to"
                    (%board-entry "g" "Its goal, on its node" "board-agent-goto" none)
                    (%board-entry "j" "Next" "board-agents-next" (if row #f "no agent"))
                    (%board-entry "k" "Previous" "board-agents-previous" (if row #f "no agent"))))))))

;; What the key hints call the prefix.
(bind-key-in "board-goal-mode" "T" "+show or hide a panel")
(bind-key-in "board-goal-mode" "C" "+Remote Control")
(for-each (lambda (binding) (bind-key-in "board-goal-mode" (car binding) (cadr binding)))
          (list (list "TAB" "board-goal-region") (list "n" "board-goal-next-need") (list "y" "board-goal-answer")
                (list "T t" "board-goal-toggle-timeline") (list "T g" "board-goal-toggle-graph") (list "T a" "board-goal-toggle-agents") (list "h" "board-goal-left") (list "l" "board-goal-right") (list "j" "board-goal-down")
                (list "k" "board-goal-up") (list "v" "board-goal-outline") (list "a" "board-goal-accept")
                (list "b" "board-goal-send-back") (list "r" "board-goal-retry") (list "A" "board-goal-approve")
                (list "H" "board-goal-hold") (list "R" "board-goal-replace") (list "m" "board-goal-message")
                (list "M" "board-goal-message-master") (list "P" "board-goal-replan") (list "F" "board-goal-fix")
                (list "p" "board-goal-pause") (list "K" "board-goal-stop") (list "o" "board-goal-terminal")
                (list "SPC" "board-goal-peek") (list "RET" "board-goal-detail") (list "t" "board-goal-timeline") (list "e" "board-goal-edit")
                (list "+" "board-goal-add-node") (list "=" "board-goal-add-edge") (list "-" "board-goal-remove-edge")
                (list "i" "board-chat-type") (list "ESC" "board-chat-leave") (list "c" "board-chat") (list "G" "board-chat-newest")
                (list "<prior>" "board-chat-page-up") (list "M-v" "board-chat-page-up")
                (list "<next>" "board-chat-page-down") (list "C-v" "board-chat-page-down")
                (list "w" "board-goal-review") (list "W" "board-goal-review-all")
                (list "C c" "board-goal-remote") (list "C y" "board-goal-remote-copy")
                (list "C o" "board-goal-remote-open") (list "C s" "board-goal-remote-show")
                (list "D" "board-goal-remove") (list "?" "board-goal-menu") (list "g" "board-refresh")))

;;; The chat's keys, on the goal's screen and in its own buffer.

;; What the field says goes to the master; the field is empty at once, and has the words back
;; if the board refused them.
(define (%board-chat-send! cx state)
  (define buffer (hash-ref state 'buffer))
  (define of (hash-try-get %board-goal-of buffer))
  (define body (trim (%board-chat-text state 'draft)))
  (if (or (not of) (equal? body ""))
      state
      (let ([work (%board-work "board.say" (hash "project" (car of) "goal" (cadr of) "body" body))])
        (start-task! cx "board.say" "%board-chat-sent" (lambda () (cons buffer (cons body (work)))))
        (hash-insert (hash-insert (hash-insert state 'draft "") 'chat-top #f) 'chat-seen #f))))

(%board-command "%board-chat-sent" "board" "Say whether the board took what was typed to a goal's master." "M-x b o a r d - c h a t - s e n t RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (pair? data)
      (define buffer (car data))
      (define state (ui-state buffer))
      (define answer (and (equal? (list-ref data 2) "ok") (%board-read (list-ref data 3))))
      (cond
        [answer
         (message! cx (if (%g answer "host") (string-append "Kept for the master; its terminal did not take it: " (%s answer "host")) "Sent to the master"))
         (when state (%board-chat-refresh! cx buffer state))]
        [else
         (when state
           (ui-update! cx buffer (lambda (state) (if (equal? (%board-chat-text state 'draft) "") (hash-insert state 'draft (cadr data)) state))))
         (message! cx (string-append "Not sent: " (%board-why (list-ref data 3))))]))))

;; Gives the chat's field the keyboard; in a window with no room for it, the large chat's.
(define (%board-chat-type! cx buffer)
  (%board-measure! cx buffer)
  (if (%board-chat-place (ui-state buffer) (%board-view buffer))
      (ui-update! cx buffer (lambda (state) (hash-insert state 'typing #t)))
      (%board-chat-open! cx buffer)))

;; The chat of a goal's buffer, large in a buffer of its own, ready to type in.
(define (%board-chat-open! cx from)
  (define of (hash-try-get %board-goal-of from))
  (define buffer (%board-chat-buffer (cadr of)))
  (define fresh (not (member buffer (buffer-names cx))))
  (define view (%board-view from))
  (set! %board-goal-of (hash-insert %board-goal-of buffer of))
  (when view
    (set! %board-views (hash-insert %board-views buffer view))
    (set! %board-shown (hash-insert %board-shown (string-append "goal " buffer)
                                    (or (hash-try-get %board-shown (string-append "goal " from)) 0))))
  (%board-show! cx "board-goal" buffer)
  (if fresh
      (ui-set-state! cx buffer (hash 'buffer buffer 'large #t 'typing #t 'draft "" 'focus #f 'outline #f 'rev 0 'region "graph" 'timeline 0 'seek #f 'need 0))
      (ui-update! cx buffer (lambda (state) (hash-insert state 'typing #t))))
  (ui-every! cx buffer %board-chat-seconds "tick")
  (%board-goal-refresh! cx buffer))

(define (%board-in-chat cx procedure)
  (%board-in-goal cx
   (lambda (buffer project goal view focus)
     (%board-measure! cx buffer)
     (define state (ui-state buffer))
     (define place (%board-chat-place state view))
     (if place (procedure buffer view place) (message! cx "The chat has no room here: c opens it")))))

(define (%board-chat-scroll! cx by)
  (%board-in-chat cx
   (lambda (buffer view place)
     ;; A page keeps a line of the one before.
     (define lines (cond [(equal? by "page-up") (- 1 (max 2 (cadr place)))] [(equal? by "page-down") (- (max 2 (cadr place)) 1)] [else by]))
     (ui-update! cx buffer (lambda (state) (%board-chat-scrolled state view lines))))))

(%board-command "board-chat-type" "board" "Type to the goal's master in its chat: RET sends, ESC or TAB leaves the field." "i"
  (lambda (cx) (%board-in-goal cx (lambda (buffer project goal view focus) (%board-chat-type! cx buffer)))))
(%board-command "board-chat-leave" "board" "Leave the chat's field, keeping what is typed: the screen's keys work again." "ESC"
  (lambda (cx) (%board-in-goal cx (lambda (buffer project goal view focus) (ui-update! cx buffer (lambda (state) (hash-insert state 'typing #f)))))))
(%board-command "board-chat" "board" "Open the chat with the goal's master large, in a buffer of its own; from there, go back to the goal." "c"
  (lambda (cx)
    (%board-in-goal cx
     (lambda (buffer project goal view focus)
       (if (%board-large? (ui-state buffer))
           (%board-goal-open! cx project goal #f)
           (%board-chat-open! cx buffer))))))
(%board-command "board-chat-newest" "board" "Go to the newest text of the chat, and follow it." "G"
  (lambda (cx) (%board-in-chat cx (lambda (buffer view place)
                                    (ui-update! cx buffer (lambda (state) (hash-insert (hash-insert state 'chat-top #f) 'chat-seen #f)))))))
(%board-command "board-chat-page-up" "board" "Scroll the chat up a page: it stays there while text is added, until G." "PgUp"
  (lambda (cx) (%board-chat-scroll! cx "page-up")))
(%board-command "board-chat-page-down" "board" "Scroll the chat down a page." "PgDn"
  (lambda (cx) (%board-chat-scroll! cx "page-down")))
(%board-command "board-chat-up" "board" "Scroll the chat up a line." "k" (lambda (cx) (%board-chat-scroll! cx -1)))
(%board-command "board-chat-down" "board" "Scroll the chat down a line." "j" (lambda (cx) (%board-chat-scroll! cx 1)))

(define-major-mode "board-chat-mode" "Goal chat"
  "The chat with a goal's master: what it says, what you said to it, and the goal's major actions, with a summary on top. It opens ready to type: RET sends to the master, and ESC or TAB leaves the field for the keys: i types again, j and k scroll a line, PageUp and PageDown a page, G goes to the newest and follows it, o opens the master's terminal, c goes back to the goal, g refreshes, ? shows them as a menu. The master's text comes when each of its messages is finished; the goal's timeline has every step."
  (list "* · chat*"))
(for-each (lambda (binding) (bind-key-in "board-chat-mode" (car binding) (cadr binding)))
          (list (list "i" "board-chat-type") (list "ESC" "board-chat-leave") (list "c" "board-chat") (list "G" "board-chat-newest")
                (list "j" "board-chat-down") (list "k" "board-chat-up")
                (list "<prior>" "board-chat-page-up") (list "M-v" "board-chat-page-up")
                (list "<next>" "board-chat-page-down") (list "C-v" "board-chat-page-down")
                (list "o" "board-goal-terminal") (list "g" "board-refresh") (list "?" "board-chat-menu")))

;; `C-c b m` from anywhere: message the master of the goal you are in, or choose the goal.
(%board-command "board-message-master" "board"
  "Message the master of the goal whose buffer you are in, or of a goal you choose."
  "C-c b m"
  (lambda (cx)
    (define here (%board-here cx))
    (define chosen (prompt-answer cx))
    (cond
      [here (%board-message! cx (list-ref here 1) (list-ref here 2) #f "the master")]
      [chosen
       (define found (filter (lambda (g) (equal? (%s g "title") chosen)) %board-goal-rows))
       (when (pair? found) (%board-message! cx (%s (car found) "project") (%s (car found) "goal") #f "the master"))]
      [(null? %board-goal-rows) (message! cx "No goals: C-c b t lists them")]
      [else (prompt! cx "Master of goal: " "board-message-master" (map (lambda (g) (%s g "title")) %board-goal-rows))])))

;;; Agents (`C-c b a`): every run and every orphaned host.

(define %board-agent-rows (list))

(define-component "board-agents"
  (lambda (state)
    (framed
     (list 'border 'none 'padding 1 'gap 1 'full #t)
     (row (list 'gap 3)
          (text "Agents" 'face 'ui-heading)
          (text (hash-ref state 'summary) 'face 'ui-muted)
          (ui-fill)
          (text "Each runs under its own host and keeps running when Vyne is closed" 'face 'subtle))
     ;; The keys are in the row at the foot of the frame, as the design has them.
     (if (= (hash-ref state 'count) 0)
         (ui-card (list)
                  (text "No agents running" 'face 'ui-text)
                  (text "A goal's master and its workers show here once it starts: n on the goals, or C-c b n."
                        'face 'subtle 'wrap #t))
         (framed (list 'border 'rounded)
                 (ui-table "agents" (list "State" "Agent" "Goal · node" "Up" "Now")
                           'label "Agents" 'rows (min 16 (hash-ref state 'count)) 'on-activate "board-agent-open"
                           ;; SPC is the table's before it is the mode's.
                           'on-toggle "board-agent-peek")))
     (ui-card (list 'grow #t)
              (text (append (list (list (string-append "PEEK · " (hash-ref state 'peek-title) "  ") "subtle"))
                            (if (equal? (hash-ref state 'peek-title) "none")
                                (list)
                                (list (list " RET " "vc-keycap") (list " open its terminal" "subtle")))))
              (apply column (list 'gap 0)
                     (map (lambda (line) (text line)) (hash-ref state 'peek))))))
  (lambda (state event)
    (if (equal? (ui-event-name event) "tick")
        (begin (%board-agents-refresh! (ui-event-context)) state)
        state))
  (hash 'summary "reading…" 'count 0 'peek (list "SPC shows the screen of the agent at the cursor") 'peek-title "none"))

(define (%board-agents-refresh! cx)
  (%board-ask! cx %board-agents-buffer "board.agents" (%board-sized cx (hash)) "%board-agents-read"))

;; Each row: (key kind hash), kind "run" or "orphan".
(define (%board-agent-key row) (car row))

(define (%board-agent-cells row)
  (define (plain text) (list text "ui-text"))
  (define it (caddr row))
  (if (equal? (cadr row) "orphan")
      (list (car row) "" "⚠ orphan" "" #f "error"
            (plain (%board-folder (or (%g it "program") "?")))
            (plain (string-append "no node: " (or (%g it "cwd") "")))
            (plain "")
            (list (if (%g it "alive") "a adopt  K kill…" "its host is gone") "ui-muted"))
      (let* ([state (%s it "state")] [live (member state (list "starting" "running"))])
        (list (car row) ""
              (cond [(not live) (if (equal? (%s it "exit_code") "0") "✓ exited 0" (string-append "✖ " state))]
                    [(%g it "paused") "⏸ paused"]
                    [else (string-append (if (equal? (%s it "role") "master") "◉⟳ " "⟳ ") (%s it "live"))])
              "" #f (cond [(not live) (if (equal? (%s it "exit_code") "0") "success" "error")] [else "info"])
              (plain (%s it "agent"))
              (plain (string-append (%s it "goal") " · " (if (equal? (%s it "role") "master") "master" (%s it "title"))))
              (plain (if live (%board-age (%n it "up_s")) "ended"))
              (plain (let ([peek (split-many (%s it "peek") "\n")])
                       (if (and live (pair? peek)) (car (reverse peek)) (%s it "report"))))))))

(%board-command "%board-agents-read" "board"
  "Show the agents as the task that asked the board read them."
  "M-x b o a r d - a g e n t s - r e a d RET"
  (lambda (cx)
    (define answer (%board-newest cx "agents"))
    (when answer
      (define runs (%l answer "runs"))
      ;; Masters first, then the live, then the rest.
      (define (live? r) (member (%s r "state") (list "starting" "running")))
      (define ordered (append (filter (lambda (r) (and (live? r) (equal? (%s r "role") "master"))) runs)
                              (filter (lambda (r) (and (live? r) (not (equal? (%s r "role") "master")))) runs)
                              (filter (lambda (r) (not (live? r))) runs)))
      (define orphans (%l answer "strays"))
      (set! %board-agent-rows
            (append (map (lambda (r) (list (string-append "run:" (%s r "id")) "run" r)) ordered)
                    (map (lambda (o) (list (string-append "orphan:" (%s o "dir")) "orphan" o)) orphans)))
      (when (member %board-agents-buffer (buffer-names cx))
        (ui-model-set! cx %board-agents-buffer "agents" (map %board-agent-cells %board-agent-rows))
        (%board-choose-first! cx %board-agents-buffer "agents" (map car %board-agent-rows))
        (define live (length (filter live? runs)))
        (ui-update! cx %board-agents-buffer
                    (lambda (state)
                      (hash-insert
                       (hash-insert state 'count (length %board-agent-rows))
                       'summary (string-append (number->string live) " live · " (number->string (length orphans)) " orphans · "
                                               (number->string (- (length runs) live)) " ended"))))))))

(%board-command "board-agents" "board"
  "Show every agent the board started, live or ended, and any orphaned host, with keys to open, peek, message, pause, stop, restart, dismiss and adopt them. With C-u, in another window."
  "C-c b a"
  (lambda (cx)
    (if (not %board?)
        (message! cx "The Board is off in this build")
        (begin
          (%board-show! cx "board-agents" %board-agents-buffer)
          (ui-every! cx %board-agents-buffer %board-seconds "tick")
          (%board-agents-refresh! cx)))))

(define (%board-agent-at cx)
  (define data (command-data cx))
  (define key (if (and (pair? data) (pair? (cdr data)) (string? (list-ref data 1)))
                  (list-ref data 1)
                  (ui-model-cursor cx %board-agents-buffer "agents")))
  (define found (filter (lambda (r) (equal? (car r) key)) %board-agent-rows))
  (cond [(pair? found) (car found)] [(pair? %board-agent-rows) (car %board-agent-rows)] [else #f]))

(define (%board-with-run cx procedure)
  (define row (%board-agent-at cx))
  (cond [(not row) (message! cx "No agent here")]
        [(equal? (cadr row) "orphan") (message! cx "An orphan has no run: a adopts it, K kills it")]
        [else (procedure (caddr row))]))

(%board-command "board-agent-open" "board" "Open the terminal of the agent at the cursor." "M-x b o a r d - a g e n t - o p e n RET"
  (lambda (cx)
    (%board-with-run cx (lambda (run)
                          (%board-open-terminal! cx (string-append (%s run "goal") " " (if (equal? (%s run "role") "master") "master" (string-append "#" (%s run "node"))))
                                                 (%s run "dir"))))))

(%board-command "board-agent-peek" "board" "Show the last rows of the screen of the agent at the cursor." "SPC"
  (lambda (cx)
    (%board-with-run cx (lambda (run)
                          (ui-update! cx %board-agents-buffer
                                      (lambda (state)
                                        (define peek (split-many (%s run "peek") "\n"))
                                        (hash-insert (hash-insert state 'peek-title (string-append (%s run "goal") " · " (%s run "title")))
                                                     'peek (if (null? peek) (list "nothing to show: it is not running") peek))))))))

(%board-command "board-agent-message" "board" "Message the agent at the cursor." "m"
  (lambda (cx) (%board-with-run cx (lambda (run) (%board-message! cx (%s run "project") (%s run "goal") (%n run "id") (string-append "the agent of " (%s run "title")))))))

(%board-command "board-agent-pause" "board" "Pause the agent at the cursor, or resume it." "p"
  (lambda (cx)
    (%board-with-run cx (lambda (run)
                          (%board-act! cx "board.run_action" (hash "run" (%n run "id") "action" (if (%g run "paused") "resume" "pause"))
                                       (if (%g run "paused") "Resumed the agent" "Paused the agent"))))))

(%board-command "board-agent-goto" "board" "Open the goal of the agent at the cursor, on its node." "g"
  (lambda (cx)
    (%board-with-run cx (lambda (run)
                          (if (equal? (%s run "goal") "")
                              (message! cx "Its node is of no goal")
                              (%board-goal-open! cx (%s run "project") (%s run "goal") (%n run "node")))))))

(%board-command "board-agent-restart" "board" "Start the agent at the cursor again." "r"
  (lambda (cx) (%board-with-run cx (lambda (run) (%board-act! cx "board.run_action" (hash "run" (%n run "id") "action" "restart") "Restarting the agent")))))

(%board-command "board-agent-dismiss" "board" "Take an ended agent out of the list." "x"
  (lambda (cx) (%board-with-run cx (lambda (run) (%board-act! cx "board.run_action" (hash "run" (%n run "id") "action" "dismiss") "Dismissed")))))

(define %board-killing #f)
(%board-command "board-agent-stop" "board" "Stop the agent at the cursor, or kill an orphan, after asking." "K"
  (lambda (cx)
    (define row (%board-agent-at cx))
    (cond [(not row) (message! cx "No agent here")]
          [(equal? (cadr row) "orphan")
           (set! %board-killing (%s (caddr row) "dir"))
           (prompt! cx "Kill this orphaned agent? " "%board-agent-kill-chosen" (list "Keep it" "Kill it"))]
          [else
           (set! %board-stopping (%n (caddr row) "id"))
           (prompt! cx "Stop this agent? " "%board-stop-chosen" (list "Keep it running" "Stop it"))])))

(%board-command "%board-agent-kill-chosen" "board" "Kill the orphan if the user said so." "M-x b o a r d - a g e n t - k i l l - c h o s e n RET"
  (lambda (cx)
    (when (and %board-killing (equal? (prompt-answer cx) "Kill it"))
      (%board-act! cx "board.orphan" (hash "dir" %board-killing "action" "kill") "Asked the orphan to stop"))
    (set! %board-killing #f)))

(%board-command "board-agent-adopt" "board" "Adopt the orphaned agent at the cursor onto a node of its own." "a"
  (lambda (cx)
    (define row (%board-agent-at cx))
    (if (and row (equal? (cadr row) "orphan"))
        (%board-act! cx "board.orphan" (hash "dir" (%s (caddr row) "dir") "action" "adopt") "Adopted the agent")
        (message! cx "Only an orphan is adopted"))))

(define (%board-agents-move! cx step)
  (define keys (map car %board-agent-rows))
  (define at (ui-model-cursor cx %board-agents-buffer "agents"))
  (define (index-of key items n) (cond [(null? items) -1] [(equal? (car items) key) n] [else (index-of key (cdr items) (+ n 1))]))
  (when (pair? keys)
    (ui-model-view! cx %board-agents-buffer "agents"
                    (list-ref keys (max 0 (min (- (length keys) 1) (+ (max 0 (index-of at keys 0)) step)))) (list))))

(%board-command "board-agents-next" "board" "Move to the next agent." "j" (lambda (cx) (%board-agents-move! cx 1)))
(%board-command "board-agents-previous" "board" "Move to the agent before." "k" (lambda (cx) (%board-agents-move! cx -1)))

(define-major-mode "board-agents-mode" "Agents"
  "The board's agents: j and k move, RET opens its terminal, SPC peeks, m messages, p pauses or resumes, g goes to its node, K stops (asking), r restarts, x dismisses an ended one, a adopts an orphan; ? shows them as a menu."
  (list %board-agents-buffer))
(for-each (lambda (binding) (bind-key-in "board-agents-mode" (car binding) (cadr binding)))
          (list (list "j" "board-agents-next") (list "k" "board-agents-previous") (list "SPC" "board-agent-peek")
                (list "m" "board-agent-message") (list "p" "board-agent-pause") (list "g" "board-agent-goto")
                (list "K" "board-agent-stop") (list "r" "board-agent-restart") (list "x" "board-agent-dismiss")
                (list "a" "board-agent-adopt") (list "?" "board-agents-menu")))

;;; Links: `vyne board` and `vyne://board/PROJECT/GOAL` open the goal, or the goals. The
;;; server keeps what the link asked for, with the project's folder found, until this takes it.

(define-command "board-open-link" "board"
  "Open what a vyne://board link or vyne board asked for: a goal by its project and name, or the list of goals."
  "M-x b o a r d - o p e n - l i n k RET"
  (lambda (cx)
    (define link (%board-link-take))
    (cond
      [(not %board?) (message! cx "The Board is off in this build")]
      [(and link (not (equal? (car link) "")) (not (equal? (cadr link) "")))
       (%board-goal-open! cx (car link) (cadr link) #f)]
      [(and link (not (equal? (cadr link) "")))
       (message! cx (string-append "No goal " (cadr link) " on the board"))
       (run-command! cx "board-goals")]
      [else (run-command! cx "board-goals")])))

;; The desktop notifications the server shows when an agent needs you or a goal is done
;; (vyne-server's board.rs), kept in the board's own settings.
(%board-command "board-notifications" "board"
  "Turn the board's desktop notifications on or off: one when an agent needs you, and one when a goal is done. They never take the keyboard."
  "M-x b o a r d - n o t i f i c a t i o n s RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [(not %board?) (message! cx "The Board is off in this build")]
      [chosen
       (%board-act! cx "board.set_setting"
                    (hash "key" "notify" "value" (if (equal? chosen "On") "true" "false"))
                    (string-append "Board notifications are " (string-downcase chosen)))]
      [else (prompt! cx "Board notifications: " "board-notifications" (list "On" "Off"))])))

;; Claude Code's Remote Control on every new master: the board's remote_control setting.
(%board-command "board-remote-control" "board"
  "Start every new goal's master with Claude Code's Remote Control, or not (as it is until you choose): its session is then at claude.ai and in the mobile app, under your account. C c on a goal's screen turns it on or off for one."
  "M-x b o a r d - r e m o t e - c o n t r o l RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [(not %board?) (message! cx "The Board is off in this build")]
      [chosen
       (%board-act! cx "board.set_setting"
                    (hash "key" "remote_control" "value" (if (equal? chosen "On") "true" "false"))
                    (if (equal? chosen "On")
                        "New Claude Code masters start with Remote Control"
                        "New masters start without Remote Control"))]
      [else (prompt! cx "Remote Control of new masters, through your claude.ai account: " "board-remote-control" (list "Off" "On"))])))

;; The agent a new goal's master is (M58): the board's master_agent setting.
(%board-command "board-master-agent" "board"
  "Choose the agent a new goal's master is, unless the New goal form picks another."
  "M-x b o a r d - m a s t e r - a g e n t RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (define agent (and chosen (assoc chosen (map (lambda (a) (list (cadr a) (car a))) %board-agents))))
    (cond
      [(not %board?) (message! cx "The Board is off in this build")]
      [agent
       (%board-act! cx "board.set_setting" (hash "key" "master_agent" "value" (cadr agent))
                    (string-append "New goals' masters are " chosen))]
      [else (prompt! cx "Master agent: " "board-master-agent" (map cadr %board-agents))])))

;; Who accepts a finished node (M53, set here since M58): the board's who_accepts setting,
;; and for "the master, but not these paths" the paths the user keeps. A node marked for the
;; user's review (w on a goal) waits for them whatever it says.
(define %board-accepts
  (list (list "The master" "master") (list "The master, but not some paths" "master_except") (list "Me, every node" "user")))

(%board-command "board-who-accepts" "board"
  "Choose who accepts the finished nodes that are not marked for your review: the master (as it is until you choose), the master but for nodes that touch paths you name, or you. A marked node (w on a goal's screen) waits for you whatever you choose."
  "M-x b o a r d - w h o - a c c e p t s RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (define who (and chosen (assoc chosen %board-accepts)))
    (cond
      [(not %board?) (message! cx "The Board is off in this build")]
      [(and who (equal? (cadr who) "master_except"))
       (prompt-text! cx "Paths you accept, by commas: " "%board-accept-paths" "")]
      [who
       (%board-act! cx "board.set_setting" (hash "key" "who_accepts" "value" (cadr who))
                    (if (equal? (cadr who) "user")
                        "You accept every finished node"
                        "The master accepts finished nodes, but those marked for your review wait for you"))]
      [else (prompt! cx "Who accepts finished nodes (one marked for your review, w, always waits for you): " "board-who-accepts" (map car %board-accepts))])))

(%board-command "%board-accept-paths" "board" "Keep the paths typed, and let the master accept the other nodes." "M-x b o a r d - a c c e p t - p a t h s RET"
  (lambda (cx)
    (define paths (prompt-answer cx))
    (when paths
      (%board-act! cx "board.set_setting" (hash "key" "accept_paths" "value" (trim paths)) "")
      (%board-act! cx "board.set_setting" (hash "key" "who_accepts" "value" "master_except")
                   (string-append "The master accepts finished nodes, but not those touching " (trim paths))))))

;; The machine the goals' workers run on (M57), and the folder there that holds the projects:
;; the board's agent_host and agent_root settings. A node's or a goal's own host wins.
(define %board-run-on #f)

(%board-command "board-agents-run-on" "board"
  "Choose the machine the goals' workers run on, such as ssh:devbox, or local for this one, and the folder there that holds the projects (empty for the home folder)."
  "M-x b o a r d - a g e n t s - r u n - o n RET"
  (lambda (cx)
    (if %board?
        (prompt-text! cx "Agents run on (a host such as ssh:devbox, or local): " "%board-run-on-host" "")
        (message! cx "The Board is off in this build"))))

(%board-command "%board-run-on-host" "board" "Keep the host typed and ask for the folder there." "M-x b o a r d - r u n - o n - h o s t RET"
  (lambda (cx)
    (define host (prompt-answer cx))
    (when host
      (set! %board-run-on (trim host))
      (prompt-text! cx "Folder there (empty for the home folder): " "%board-run-on-root" ""))))

(%board-command "%board-run-on-root" "board" "Set where the goals' workers run." "M-x b o a r d - r u n - o n - r o o t RET"
  (lambda (cx)
    (define root (prompt-answer cx))
    (when (and %board-run-on root)
      (define host (if (equal? %board-run-on "local") "" %board-run-on))
      (%board-act! cx "board.set_setting" (hash "key" "agent_root" "value" (trim root)) "")
      (%board-act! cx "board.set_setting" (hash "key" "agent_host" "value" host)
                   (if (equal? host "") "Agents run on this machine"
                       (string-append "Agents run on " host)))
      (set! %board-run-on #f))))

(when %board?
  (bind-key "C-c b t" "board-goals")
  (bind-key "C-c b n" "board-new-goal")
  (bind-key "C-c b g" "board-goal")
  (bind-key "C-c b a" "board-agents")
  (bind-key "C-c b m" "board-message-master"))
