;; What Git says of files: the status line's part, and the commands for what has
;; changed since the last commit. Rust runs Git and compares the texts.

;; How many lines of each kind differ, such as " +3 ~1 -2", or nothing.
(define (%git-counts changes)
  (define (counted kinds field)
    (foldl (lambda (change sum)
             (if (member (car change) kinds) (+ sum (list-ref change field)) sum))
           0
           changes))
  (define (written sign count)
    (if (= count 0) "" (string-append " " sign (number->string count))))
  (string-append (written "+" (counted (list "added") 2))
                 (written "~" (counted (list "changed") 2))
                 (written "-" (counted (list "removed" "removed-after") 3))))

(define-status-segment! "git" 'left 3
  (lambda (cx)
    (define branch (git-branch cx))
    (and branch
         (let ([state (git-file-state cx)])
           (string-append
            branch
            (cond
              [(equal? state "added") " new"]
              [(equal? state "untracked") " untracked"]
              [(equal? state "ignored") " ignored"]
              [else (%git-counts (git-changes cx))]))))))

;; Goes to the change marked past the cursor, the way that is wanted, or else round to
;; the first that way.
(define (%to-change cx later?)
  (define found (git-changes cx))
  (cond
    [(not (git-file-state cx)) (message! cx "Git says nothing of this buffer")]
    [(null? found) (message! cx "No changes since the last commit")]
    [else
     (define head (%syntax-head cx))
     (define line (line-at cx head))
     (define ordered (if later? found (reverse found)))
     (define past
       (filter (lambda (change)
                 (if later? (> (cadr change) line) (< (cadr change) line)))
               ordered))
     (unless (mark-active? cx)
       (push-mark! cx (list head)))
     (%syntax-move cx (line-start cx (cadr (car (if (null? past) ordered past)))))]))

;; Whether the buffer is a diff, whose parts the commands go between.
(define (%diff-buffer? cx)
  (define mode (major-mode cx))
  (if (member mode (list "diff-mode" "server-changes-mode" "git-change-mode")) #t #f))

(define-command "next-change" "git"
  "Go to the next lines changed since the last commit, going round at the end. In a diff, to its next changed part."
  "C-x v ]"
  (lambda (cx)
    (if (%diff-buffer? cx)
        (%to-diff cx (%diff-parts cx) >)
        (%to-change cx #t))))
(bind-key "C-x v ]" "next-change")

(define-command "previous-change" "git"
  "Go to the changed lines before the cursor, going round at the start. In a diff, to the part before."
  "C-x v ["
  (lambda (cx)
    (if (%diff-buffer? cx)
        (%to-diff cx (reverse (%diff-parts cx)) <)
        (%to-change cx #f))))
(bind-key "C-x v [" "previous-change")

;; Calls a procedure with the change on the cursor's line and its place among them, or
;; says that there is none.
(define (%with-change cx procedure)
  (define line (line-at cx (%syntax-head cx)))
  (define (holds? change)
    (define first (cadr change))
    (and (<= first line) (< line (+ first (max 1 (list-ref change 2))))))
  (let loop ([left (git-changes cx)] [at 0])
    (cond
      [(null? left) (message! cx "No change at the cursor")]
      [(holds? (car left)) (procedure (car left) at)]
      [else (loop (cdr left) (+ at 1))])))

(define-command "show-change" "git"
  "Show what the change on the cursor's line replaced, as a diff of the file in the last commit and that text with this change."
  "C-x v ="
  (lambda (cx)
    (%with-change cx
      (lambda (change at)
        (define texts (git-change-texts cx at))
        (set-diff-text! cx "*change*" (buffer-name cx) (car texts) (cadr texts)
                        (or (syntax-grammar cx) "") 3)
        (display-buffer cx "*change*")))))
(bind-key "C-x v =" "show-change")

(define-command "revert-change" "git"
  "Put back what the change on the cursor's line replaced. One undo takes it away again."
  "C-x v u"
  (lambda (cx)
    (%with-change cx
      (lambda (change at)
        (replace! cx (list-ref change 4) (list-ref change 5) (list-ref change 6))
        (message! cx "Put back what the last commit has")))))
(bind-key "C-x v u" "revert-change")

(define-major-mode "git-change-mode" "Change" "Read what a change replaced." (list "*change*"))
(set-setting-for! (list 'mode 'git-change-mode) 'line-numbers 'off)
(bind-key-in "git-change-mode" "q" "change-quit")
(define-command "change-quit" "git"
  "Close the window showing what a change replaced, or show what it showed before."
  "C-x v ] C-x v = C-x o q"
  (lambda (cx) (quit-window! cx)))
(display-rule! "change" (list "name" "*change*") (list "popup-bottom" "split-below") 40 #t)
