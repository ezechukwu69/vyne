;; Workspaces: sets of windows and buffers for separate tasks. The editor keeps them
;; in Rust; these are the commands (docs/features/workspaces.md). The keys are those
;; Emacs gives its tab bar.

(define (%other-workspaces cx)
  (define here (workspace-name cx))
  (filter (lambda (name) (not (equal? name here))) (workspace-names cx)))

;; A workspace's name beside its directory, if it has one.
(define (%workspace-candidate cx name)
  (list name (or (workspace-directory cx name) "") "workspace"))

(define-command "workspace-new" "workspaces"
  "Make a workspace and go to it. It begins with what the window shows. An empty name numbers it."
  "C-x t 2 C-g"
  (lambda (cx)
    (define name (prompt-answer cx))
    (if name
        (new-workspace! cx name "")
        (prompt-text! cx "New workspace: " "workspace-new" ""))))
(bind-key "C-x t 2" "workspace-new")

(define-command "workspace-switch" "workspaces"
  "Go to a workspace chosen by name."
  "C-x t RET C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [chosen (switch-workspace! cx chosen)]
      [(null? (%other-workspaces cx)) (message! cx "This is the only workspace")]
      [else (prompt! cx "Switch to workspace: " "workspace-switch"
                     (map (lambda (name) (%workspace-candidate cx name))
                          (%other-workspaces cx)))])))
(bind-key "C-x t RET" "workspace-switch")

(define-command "workspace-next" "workspaces"
  "Go to the next workspace, going round at the end. A number given first goes that many on."
  "C-x t o"
  (lambda (cx) (step-workspace! cx (or (prefix-argument cx) 1))))
(bind-key "C-x t o" "workspace-next")

(define-command "workspace-previous" "workspaces"
  "Go to the workspace before, going round at the start."
  "C-x t O"
  (lambda (cx) (step-workspace! cx (- 0 (or (prefix-argument cx) 1)))))
(bind-key "C-x t O" "workspace-previous")

(define-command "workspace-close" "workspaces"
  "Do away with this workspace and go to its neighbour. Its buffers stay open."
  "C-x t 0"
  (lambda (cx) (close-workspace! cx)))
(bind-key "C-x t 0" "workspace-close")

(define-command "workspace-rename" "workspaces"
  "Give this workspace another name."
  "C-x t r C-g"
  (lambda (cx)
    (define name (prompt-answer cx))
    (if name
        (rename-workspace! cx name)
        (prompt-text! cx "Rename workspace to: " "workspace-rename" (workspace-name cx)))))
(bind-key "C-x t r" "workspace-rename")

(define-command "workspace-move" "workspaces"
  "Move this workspace along the bar: one place right, or as many as a number given first, left if negative."
  "C-x t m"
  (lambda (cx) (move-workspace! cx (or (prefix-argument cx) 1))))
(bind-key "C-x t m" "workspace-move")

;; What stands among the workspaces for one that is yet to be made.
(define %new-workspace "(new workspace)")

(define-command "workspace-move-buffer" "workspaces"
  "Move the buffer the window shows to another workspace, which may be a new one."
  "C-x t M C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [(not chosen)
       (prompt! cx "Move buffer to workspace: " "workspace-move-buffer"
                (append (map (lambda (name) (%workspace-candidate cx name))
                             (%other-workspaces cx))
                        (list (list %new-workspace))))]
      ;; The name of a new one has been typed.
      [(equal? (command-data cx) (list "new"))
       (unless (equal? chosen "") (move-buffer-to-workspace! cx chosen))]
      [(equal? chosen %new-workspace)
       (prompt-text! cx "Name of the new workspace: " "workspace-move-buffer" "")
       (%prompt-keep! cx (list "new"))]
      [else (move-buffer-to-workspace! cx chosen)])))
(bind-key "C-x t M" "workspace-move-buffer")

(define-command "workspace-for-project" "workspaces"
  "Go to the workspace of the current project, making one if it has none, and then open one of its files."
  "C-x t P C-g"
  (lambda (cx)
    (define root (current-project cx))
    (cond
      [(not root)
       (message! cx (string-append (default-directory cx) " is in no project"))]
      [(%workspace-for! cx (project-name root) root) (run-command! cx "project-find-file")])))
(bind-key "C-x t P" "workspace-for-project")

(define-command "toggle-workspace-line" "workspaces"
  "Hide the bar of workspaces, or show it again once there are two or more. The setting workspace-line says which as Vyne starts."
  "M-x t o g g l e - w o r k s p a c e - l i n e RET"
  (lambda (cx)
    (define shown (setting "workspace-line"))
    (set-setting! 'workspace-line (not shown))
    (message! cx (if shown "Workspace bar off" "Workspace bar on"))))

;; The session: what Vyne had open when it last stopped, kept as the workspaces are. The
;; setting session-restore says whether it is brought back as Vyne starts (docs/site/sessions.md).
(define-command "session-save" "workspaces"
  "Keep the workspaces, with their windows, files, cursors and tabs, as the session to restore, now. Vyne keeps them as it stops and after you pause; this does it at once."
  "C-x t S"
  (lambda (cx)
    (cond
      [(setting 'save-workspaces) (session-save! cx) (message! cx "Session saved")]
      [else (message! cx "Not saved: the setting save-workspaces is off")])))
(bind-key "C-x t S" "session-save")

(define-command "session-restore" "workspaces"
  "Bring back the session of the last run: its workspaces, windows, files, cursors and tabs. What this window shows stays in front."
  "C-x t R"
  (lambda (cx) (session-restore! cx)))
(bind-key "C-x t R" "session-restore")

(define-command "session-forget" "workspaces"
  "Forget the session of the last run, so that the start screen does not offer it."
  "C-x t F"
  (lambda (cx) (session-forget! cx)))
(bind-key "C-x t F" "session-forget")
