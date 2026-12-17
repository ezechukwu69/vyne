;; What Git says of files: the status line's part, and the commands for what has
;; changed since the last commit. Rust runs Git and compares the texts.

;; How many lines of each kind differ, such as " +3 ~1 -2", as spans, or none.
(define (%git-counts changes)
  (define (counted kinds field)
    (foldl (lambda (change sum)
             (if (member (car change) kinds) (+ sum (list-ref change field)) sum))
           0
           changes))
  (define (written sign count face)
    (if (= count 0) (list) (list (list (string-append " " sign (number->string count)) face))))
  (append (written "+" (counted (list "added") 2) "git-added")
          (written "~" (counted (list "changed") 2) "git-changed")
          (written "-" (counted (list "removed" "removed-after") 3) "git-removed")))

(define-status-segment! "git" 'left 3
  (lambda (cx)
    (define branch (git-branch cx))
    (and branch
         (let ([state (git-file-state cx)])
           (cons
            (list branch)
            (cond
              [(equal? state "added") (list (list " new" "git-added"))]
              [(equal? state "untracked") (list (list " untracked" "git-added"))]
              [(equal? state "ignored") (list (list " ignored" "muted"))]
              [else (%git-counts (git-changes cx))]))))))
;; The nano style has the branch beside the mode.
(%segment-only! "git" "classic")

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

;; What the vc package asks of Git: see vcs.rs.
(%document! "vc-root"
            "git"
            "path"
            "Return the root of the repository that holds the directory or file at a full path, and its kind, as a list of two strings: \"git\", or \"jj\" if the root has a .jj directory, even if it has a .git too. Return #f outside a repository."
            "(vc-root \"/work/vyne\")")

(%document! "vc-home-path"
            "git"
            "path"
            "Return a path as text for showing: with the home directory written ~ where the path is under it, else as it was."
            "(vc-home-path \"/Users/ada/work/vyne\")")

(%document! "vc-git-status"
            "git"
            "root"
            "Return the status of the Git repository at a full path as a list of lists of strings. The first holds the branch (\"\" if the head is detached), the commit, the upstream (\"\" if none), and how many commits the branch is ahead of it and behind it. Each of the others is a path: its kind (\"ordinary\", \"renamed\", \"copied\", \"unmerged\" or \"untracked\"), its state in the index and in the working tree as one letter each (\".\" for none, \"?\" for an untracked file), its name, and the name it had before if it was renamed or copied, else \"\". It fails with the reason if Git fails or takes too long. Nothing a repository's configuration names is run. It runs Git: call it in a task (see start-task!) if the repository is large."
            "(lambda () (vc-git-status \"/work/vyne\"))")

(%document! "vc-git-file-hunks"
            "git"
            "root path staged"
            "Return the changes of one file of the Git repository at a full path, as a list of lists of strings, one for each hunk: its @@ line, the line its old text starts at and how many lines that is, the same for its new text, and then its lines, each led by a space, + or - (or a backslash for a note that a line ends the file without a break). The path is as the repository names it. Changes not yet staged if staged is #f, and those staged if it is #t. The list is empty for a file with no text changes, a binary file or one Git does not know. It fails with the reason if Git fails or takes too long. It runs Git: call it in a task (see start-task!) if the file is large."
            "(lambda () (vc-git-file-hunks \"/work/vyne\" \"README.md\" #f))")

(%document! "vc-git-renamed-hunks"
            "git"
            "root from path"
            "Return the staged changes of a renamed or copied file of the Git repository at a full path as vc-git-file-hunks does (a list of lists of strings, a row for each hunk), but from Git's diff of the old name from and the new name path with renames found: a file moved without a change has none, and one moved and edited has the edits, not the whole file as new. The rows are for showing: no patch of them fits the index. It fails with the reason if Git fails or the text is not UTF-8. It runs Git: call it in a task."
            "(lambda () (vc-git-renamed-hunks \"/work/vyne\" \"old.md\" \"new.md\"))")

(%document! "vc-git-untracked-hunks"
            "git"
            "root path"
            "Return the one hunk of a file Git does not know (listed as untracked, not ignored) of the Git repository at a full path, as the rows of vc-git-file-hunks: every line added, as git diff shows the file once git add -N has made it known. The list is empty for an empty, binary or non-plain file, and it fails if the file is over 512 KiB, is not UTF-8 or is not untracked. It reads the file and runs Git: call it in a task."
            "(lambda () (vc-git-untracked-hunks \"/work/vyne\" \"scratch.txt\"))")

(%document! "vc-git-unmerged-hunks"
            "git"
            "root path"
            "Return a hunk for each conflict marked in a file of the Git repository at a full path, as the rows of vc-git-file-hunks: the marker lines as context, our side as removed lines and their side as added ones (a diff3 base as context), the @@ line ending in \"conflict N\". It reads the working file, whatever Git says of it, and fails if it is over 512 KiB or not UTF-8. It is for showing: nothing of it is staged."
            "(lambda () (vc-git-unmerged-hunks \"/work/vyne\" \"src/main.rs\"))")

(%document! "vc-git-trash-ready"
            "git"
            "root setting"
            "Return #t if a file of the Git repository at a full path can be moved to the trash the setting names, else #f: \"\" is the system's (the user's .Trash on macOS, the freedesktop trash elsewhere), \"none\" is no trash, and a full path is a directory used as one. The trash must be on the same disk as the repository (a file is renamed there, never copied) and be one this program may read."
            "(lambda () (vc-git-trash-ready \"/work/vyne\" \"\"))")

(%document! "vc-git-trash-untracked"
            "git"
            "root paths setting"
            "Move the files at these paths of the Git repository at a full path to the trash the setting names (see vc-git-trash-ready), under a name nothing there has, with the freedesktop note of where each came from when the trash has that layout. Each must be one Git lists as untracked and not ignored; it fails at the first that is not, or if there is no trash. Unlike vc-git-delete-untracked, the files can be got back."
            "(lambda () (vc-git-trash-untracked \"/work/vyne\" (list \"scratch.txt\") \"\"))")

(%document! "vc-git-discard-staged"
            "git"
            "root paths setting"
            "Discard the staged changes of these paths of the Git repository at a full path, and their working changes: a file the last commit has is put back as it has it; a new one, which has none, leaves the index and is moved to the trash the setting names (see vc-git-trash-ready), or deleted if there is none. This loses staged work."
            "(lambda () (vc-git-discard-staged \"/work/vyne\" (list \"README.md\") \"\"))")

;; What the vc package changes in a repository: see vcs.rs. Each fails with the reason if
;; Git refuses or takes too long, and runs Git.
(%document! "vc-git-apply-hunk"
            "git"
            "root path staged index action expected"
            "Stage, unstage or discard one hunk of a file of the Git repository at a full path. Index is the hunk's place in the list vc-git-file-hunks gives for the same staged, and expected is that hunk as it was read. Action is \"stage\" (staged must be #f), \"unstage\" (staged must be #t) or \"discard\", which puts the hunk's old text back in the working tree, and in the index too if staged is #t. It builds a patch of that hunk alone, checks that Git can apply it, and applies it only then. It fails, and changes nothing, if the file's diff no longer holds that hunk at that place, if the file is binary, or if its text is not UTF-8; a file that is deleted can have its lines staged but not unstaged or discarded (act on the whole file). The hunk of a file Git does not know (see vc-git-untracked-hunks) is staged by making the file known first, with no content (git add -N), so that its lines are staged as any file's; all of a new file unstaged, or all of a deletion staged, leaves no empty file in the index. The path is as the repository names it."
            "(lambda () (vc-git-apply-hunk \"/work/vyne\" \"README.md\" #f 0 \"stage\" (car (vc-git-file-hunks \"/work/vyne\" \"README.md\" #f))))")

(%document! "vc-git-apply-lines"
            "git"
            "root path staged index action expected lines"
            "As vc-git-apply-hunk, but for only some lines of the hunk: lines are the places of the changed lines to act on among the hunk's lines (0 is the first line after the five numbers of its row). Lines of the hunk not chosen are left as they are: they stay in the file or out of it as Git's add -p edit leaves them. It fails, and changes nothing, if no changed line is chosen (\"No changed lines in the region\"), or on any of the grounds of vc-git-apply-hunk. A removed line that ends the old file without a break, with a line chosen after it, is staged with the added line that replaces it, as the lines after it are not whole without it."
            "(lambda () (vc-git-apply-lines \"/work/vyne\" \"README.md\" #f 0 \"stage\" (car (vc-git-file-hunks \"/work/vyne\" \"README.md\" #f)) (list 5 6)))")

(%document! "vc-git-stage-files"
            "git"
            "root paths"
            "Stage the files at these paths of the Git repository at a full path, whole: new, changed and deleted ones alike, as git add does. A path is as the repository names it, and may not leave it."
            "(lambda () (vc-git-stage-files \"/work/vyne\" (list \"README.md\")))")

(%document! "vc-git-unstage-files"
            "git"
            "root paths"
            "Take the files at these paths of the Git repository at a full path out of the index, putting back what the last commit has there, or forgetting them if there is no commit yet. Their working files are not touched."
            "(lambda () (vc-git-unstage-files \"/work/vyne\" (list \"README.md\")))")

(%document! "vc-git-discard-files"
            "git"
            "root paths staged"
            "Put the working files at these paths of the Git repository at a full path back as the index has them, or as the last commit has them too if staged is #t, which loses their staged changes as well. This cannot be undone. Files Git does not know are not for this: see vc-git-delete-untracked."
            "(lambda () (vc-git-discard-files \"/work/vyne\" (list \"README.md\") #f))")

(%document! "vc-git-delete-untracked"
            "git"
            "root paths"
            "Delete the files at these paths of the Git repository at a full path, each of which must be one Git lists as untracked and not ignored; it fails at the first that is not. The files are not kept anywhere, so this cannot be undone."
            "(lambda () (vc-git-delete-untracked \"/work/vyne\" (list \"scratch.txt\")))")

;; What the status buffer shows of each file: see vcs.rs.
(%document! "vc-git-numstat"
            "git"
            "root"
            "Return how many lines each changed file has added and removed, from one `git diff --numstat -z` of the index and one of the working tree, as a list of lists of strings: \"staged\" or \"unstaged\", the path, the lines added and the lines removed (\"-\" for both of a file Git calls binary)."
            "(lambda () (vc-git-numstat \"/work/vyne\"))")

(%document! "vc-hunk-draw"
            "git"
            "path lines"
            "Draw the lines of a hunk (each led by its sign, as the rows of vc-git-file-hunks hold them from the sixth) for a status buffer, coloured by the grammar the path's extension has: return a list of two strings for each line, its text, led by a gutter, and its faces as \"start end face\" triples joined by spaces, counted in bytes from the line's start. Each replaced line and the one in its place have their differing words marked. Give the faces to refresh-buffer-text-faced-at!."
            "(vc-hunk-draw \"main.rs\" (list \"-let a = 1;\" \"+let a = 2;\"))")

;; What the vc package reads and writes to make a commit: see vcs.rs.
(%document! "vc-git-recent"
            "git"
            "root count"
            "Return the latest commits of the Git repository at a full path, newest first, as a list of lists of strings: the abbreviated hash, the subject and the whole message. The list is empty for a repository with no commits, or if Git fails."
            "(vc-git-recent \"/work/vyne\" 10)")

(%document! "vc-git-log"
            "git"
            "root kind target options skip count lanes"
            "Read one page of the log of the Git repository at a full path, newest first, and lay out its graph. Commits come in topological order, so that no lane is left waiting for a parent that comes later. Kind is \"current\" (the branch checked out; no commits is an empty page), \"all\" (every ref but the stash), \"branches\" (the local branches), \"rev\" (the branch or commit target names) or \"range\" (target is A..B or A...B, each side a commit or empty). Options are switches, among --first-parent, --no-merges, --follow (one path), --max-count=N (1 to 1000000: no more commits in all), --no-graph and --no-decorate (which leave the graph or the refs of every row empty), --author=text and --grep=text (the last two match the text as it is, in any case), -Stext and -Gregexp (the pickaxe: the commits whose changes add or remove the text, or change a line that matches the regexp; the text or regexp is not empty and has no line break), then, after \"--\", the paths in the repository that the log is limited to; any other is refused, as is a name that starts with a dash. Skip commits are passed over and at most count (up to 1000) are read, by Git run with a fixed format and the same limits as every other question. Lanes is what the page before gave, or an empty list for the first. Return a list of lists of strings: the first is the lanes for the next page, and each other is a commit's row: its hash, short hash, graph (box characters, one cell of two characters to a lane), the graph's faces as \"start end face\" triples, its refs (each a letter, H for the branch HEAD is on, D a detached HEAD, l a branch, r a remote branch or t a tag, then the name, joined by the character 31), subject, author, age (such as 5m, 2d or 3mo), time in seconds and parents. A page shorter than count is the last."
            "(lambda () (vc-git-log \"/work/vyne\" \"current\" \"\" (list \"--first-parent\") 0 200 (list)))")

(%document! "vc-git-log-total"
            "git"
            "root kind target options"
            "Return how many commits the log of vc-git-log holds in all, as a string, for the same kind, target and options (--max-count caps it). It is \"\" with --follow or a pickaxe (-S, -G), which Git cannot count. It runs Git: call it in a task."
            "(lambda () (vc-git-log-total \"/work/vyne\" \"current\" \"\" (list \"--first-parent\")))")

(%document! "vc-git-diff-with"
            "git"
            "root kind spec paths options"
            "As vc-git-diff, with the switches of the diff menu as options: \"-w\" leaves out the changes of spacing alone, as git diff -w does; any other is refused. A \"history\" follows the file across renames. It runs Git many times: call it in a task (see start-task!)."
            "(lambda () (vc-git-diff-with \"/work/vyne\" \"staged\" \"\" (list) (list \"-w\")))")

(%document! "vc-log-lines"
            "git"
            "rows first"
            "Draw rows of vc-git-log (the commits' rows, not the lanes) as the lines of a log buffer: the graph, short hash, refs, subject, author and age, each in its face. Return a list of two lists: the first holds the text, with a line break between commits, and the second a line number and its faces in turn, in the form refresh-buffer-text-faced-at! takes, where first is the number of the line the first row is drawn on."
            "(vc-log-lines (list (list \"0123456789abcdef\" \"0123456\" \"●\" \"0 3 success\" \"Hmain\" \"fix: a bug\" \"Ann\" \"2d\" \"0\" \"\")) 2)")

(%document! "vc-git-act"
            "git"
            "root action rev mode"
            "Do one thing to the Git repository at a full path from a commit, which rev names: action is \"checkout\" (detached, at the commit), \"cherry-pick\" (onto HEAD), \"revert\" (with a new commit) or \"reset\" (the branch to the commit, mode being \"soft\", \"mixed\" or \"hard\"). For a cherry-pick or a revert mode is the mainline of a merge, the number from 1 of the parent that stays the mainline (Git is given -m): a merge is refused with no mainline, or one that is not from 1 to its parents, and a commit that is not a merge with one; mode is not read for checkout. The commit is made a full hash first, so a name that is an option is refused. No hook, signing program or editor is run, and it is refused, saying so, if the repository's own settings name a filter or a merge driver that would be, for checkout, hard reset, cherry-pick and revert. Git's reason is the error if it refuses, as it does for changes it would overwrite or a conflict, and the repository is then as Git left it. Return the commit's short hash. The change is not stopped when a task is dropped; ask for a hard reset only after the user has agreed to it, as it loses uncommitted changes."
            "(lambda () (vc-git-act \"/work/vyne\" \"reset\" \"HEAD~1\" \"soft\"))")

(%document! "vc-git-commit-parents"
            "git"
            "root rev"
            "Return the parents of the commit rev names in the Git repository at a full path, first parent first, each as a string of its short hash and its subject: none for the first commit, one for most, two or more for a merge, whose mainline is one of them (see vc-git-act). It runs Git: call it in a task or where a short wait is no matter."
            "(lambda () (vc-git-commit-parents \"/work/vyne\" \"HEAD\"))")

(%document! "vc-git-branches"
            "git"
            "root"
            "Return the branches of the Git repository at a full path, from one `git for-each-ref`, as a list of lists of strings, the local ones first and each kind newest first: the kind (\"local\" or \"remote\"), the name (origin/main for a remote one), the upstream it follows (\"\" for none), the commits it is ahead of it and behind it (0 when they are level or it has none), the short hash of its last commit, that commit's subject, its time in seconds, its age (such as 5m, 2d or 3mo), \"1\" for the branch checked out here, the full path of the worktree that has it checked out (\"\" for none) and \"1\" if its upstream is gone. A remote's HEAD is left out."
            "(lambda () (vc-git-branches \"/work/vyne\"))")

(%document! "vc-git-worktrees"
            "git"
            "root"
            "Return the worktrees of the Git repository at a full path, from `git worktree list --porcelain -z`, as a list of lists of strings, the main one first: its full path, short HEAD, branch (\"\" if detached), \"1\" for the main worktree, \"1\" if it is locked, why it is (\"\" for no reason), why it can be pruned (\"\" if it cannot; \"prunable\" when Git gives no reason), how many files have changed or are untracked in it (\"\" when that cannot be said) and \"1\" for the one at root. It asks Git in each worktree: call it in a task."
            "(lambda () (vc-git-worktrees \"/work/vyne\"))")

(%document! "vc-git-worktree-paths"
            "git"
            "root"
            "Return the worktrees of the Git repository at a full path, the main one first, as a list of lists of three strings: the full path, the branch (\"\" if detached) and \"1\" for the one at root. One that is bare or can be pruned is left out. Unlike vc-git-worktrees it asks Git once, for no state of the files."
            "(lambda () (vc-git-worktree-paths \"/work/vyne\"))")

(%document! "vc-git-branch-act"
            "git"
            "root action name other track"
            "Do one thing to the branch name of the Git repository at a full path: action is \"create\" (from the commit other names, or HEAD if it is empty), \"create-checkout\" (as it, and check it out), \"checkout\" (a local branch; one that is only on a remote is refused), \"rename\" (to other), \"delete\" (safe: Git refuses a branch that is not merged, saying so), \"delete-force\" (loses commits no other branch has: ask first, and only after \"delete\" was refused) \"upstream\" (follow the branch other, local or remote; \"\" stops following), \"checkout-force\" (check out the local branch whatever the files hold: uncommitted changes are thrown away, so ask first), \"spin-off\" (a new branch named name from HEAD is checked out and the branch that was checked out goes back to its upstream, which it must have) or \"reset\" (move the local branch name, which is not the one checked out, to the commit other names). With track #t a new branch follows the branch other names. A name is checked with `git check-ref-format --branch` and refused if it starts with a dash, is HEAD or is a shorthand such as @{-1}; Git is told where options end before any name. Checking out forces only as \"checkout-force\": otherwise Git refuses changes it would overwrite and its reason is the error, and it is refused, saying so, if the repository's own settings name a filter or a merge driver that would be run. No hook, signing program or editor is run. Return the branch's name afterwards."
            "(lambda () (vc-git-branch-act \"/work/vyne\" \"create\" \"spike\" \"\" #f))")

(%document! "vc-git-worktree-act"
            "git"
            "root action path branch start"
            "Do one thing to the worktrees of the Git repository at a full path: action is \"add\" (a worktree at path for the local branch branch), \"add-new\" (with the new branch branch, starting from the commit start names, or HEAD if it is empty), \"remove\" (the worktree at path, which Git refuses while it has changes or is locked, saying so; the main worktree and the one at root are always refused), \"remove-force\" (also with changes, which are lost: ask first, and only after \"remove\" was refused) \"prune\" (forget the worktrees whose directories are gone; path, branch and start are not read), \"add-detached\" (a worktree at path with a detached HEAD at the commit branch names), \"move\" (the worktree at path to the path branch gives; the main worktree and the one at root stay, and Git refuses a locked one), \"lock\" (with the one-line reason branch gives, which may be empty) or \"unlock\". A path is a full path, or one from the directory the repository is in, and may not have .. or .git in it or be in the repository's git directory. Branch names are checked as vc-git-branch-act does, and Git is told where options end. No hook runs, and it is refused, saying so, if the repository's own settings name a filter or a merge driver. Return the path, or \"\" for prune."
            "(lambda () (vc-git-worktree-act \"/work/vyne\" \"add\" \"vyne-spike\" \"spike\" \"\"))")

(%document! "vc-git-remotes"
            "git"
            "root"
            "Return the names of the remotes of the Git repository at a full path, as a list of strings."
            "(lambda () (vc-git-remotes \"/work/vyne\"))")

(%document! "vc-git-operation"
            "git"
            "root"
            "Return what is going on in the Git repository at a full path, as a list of six strings: \"rebase\", \"merge\", \"cherry-pick\", \"revert\" or \"bisect\" (\"\" if nothing is), the step and the count of steps of a rebase (\"2\" and \"5\"; \"\" for the others; for a bisect the commits left in its range and about how many steps, \"0\" and \"0\" while it waits for a bad and a good commit), the branch it is for (for a bisect the branch or commit it was started on), what it is onto (a short hash) or, for a merge, the first line of its message (\"\" if not known; for a bisect the short hash of the first bad commit once it is found), and a sixth that is \"1\" for an interactive rebase."
            "(lambda () (vc-git-operation \"/work/vyne\"))")

(%document! "vc-git-conflicts"
            "git"
            "root"
            "Return the paths, from the root of the Git repository at a full path, of the files that have a conflict a merge, a rebase or a pull stopped at, as a list of strings."
            "(lambda () (vc-git-conflicts \"/work/vyne\"))")

(%document! "vc-git-behind"
            "git"
            "root remote branch"
            "Return, as a string, how many commits the branch of a remote has, as last fetched, that HEAD has not: those a push to it would be rejected for, until they are fetched and merged. \"0\" if the remote's branch is not known here. The remote must be one that vc-git-remotes lists, and the branch is checked as vc-git-branch-act checks a name."
            "(lambda () (vc-git-behind \"/work/vyne\" \"origin\" \"main\"))")

(%document! "vc-git-command"
            "git"
            "root verb options remote branch"
            "Check and build the line that runs Git's fetch, pull, push, merge or rebase, or continue, skip or abort for what is going on (vc-git-operation), or the verbs of a bisect: \"bisect-start\" (nothing marked yet), \"bisect-good\", \"bisect-bad\" and \"bisect-skip\" (branch is the commit to mark, \"\" for the one checked out; the mark is told in the terms the bisect was started with, and Git is given its full hash), \"bisect-run\" (branch is the command to run at each step, which is the user's own and is given to the shell as one argument, \"sh -c\"; refused until a bad and a good commit are marked) and \"bisect-reset\" (back to where it was started); each is refused if no bisect is going on, or one is and it is start, or another operation is going on, or the repository's own settings name a filter or a merge driver; or the verbs of the interactive rebase and the stash: \"rebase-i\" (branch is what to rebase onto; the todo kept by vc-git-rebase-save is checked once more and Git is given a copy of it by /bin/cp, as its todo), \"stash-push\" (branch is the message, \"\" for none; options --include-untracked and --keep-index), \"stash-apply\", \"stash-pop\" and \"stash-drop\" (remote is the stash, as stash@{N} with N a position of vc-git-stashes) and \"stash-branch\" (as they, and branch the new branch's name; refused as vc-git-branch-act refuses names), for a task to start with start-process! after the first string, which is the command as people read it; the rest is the program and its arguments, that start-process! takes. Nothing is run. options is a list of the arguments of the verb that Vyne allows: --prune for fetch; --rebase, --ff-only and --autostash for pull; --set-upstream and --force-with-lease for push (never --force), and for push and push-delete --verify, which runs the hooks; the verb \"push-delete\" deletes the branch of a remote (remote and branch are both named; run as git push --delete, with the branch as a full ref); --no-ff, --ff-only and --autostash for merge; --autostash, --rebase-merges and --update-refs for rebase and the interactive rebase (whose todo, made with vc-git-rebase-todo-for and the same switches, has the lines that keep the merges and move the branches). remote is a name vc-git-remotes lists (\"\" for the upstream, and for fetch all remotes) and branch the branch to reach, or for merge and rebase the commit to merge or rebase onto; names are refused if they start with a dash, have a line break or NUL, or have .. in them, and Git is told where options end. A command that reaches a remote runs with the protocols limited to https, ssh, git and file (ext:: is never allowed), no prompt, no editor, no signing, no hook and no submodule, with --progress so that its output shows how far it is. With --verify the hooks of a push run as Git would run them, and no setting that turns hooks or signing off is given; without it, a push of a repository that has a pre-push hook is refused if the commits going to the remote add files of Git LFS, whose contents only that hook sends; it is refused, with the reason, if the repository's own settings (not the user's) name core.sshCommand, core.gitProxy, a credential helper, a remote's uploadpack, receivepack or vcs, or a URL rewrite to ext::. Pull, merge, rebase, continue, skip, abort and every stash verb but drop are refused if the repository's own settings name a filter or a merge driver. A password or passphrase is asked for, masked, through vyne askpass when the running window can be reached; otherwise ssh-agent and a credential helper are used."
            "(lambda () (vc-git-command \"/work/vyne\" \"push\" (list \"--set-upstream\") \"origin\" \"spike\"))")

(%document! "vc-git-summary"
            "git"
            "root verb output code"
            "Say what a run of vc-git-command came to, from the verb, what it printed and its exit code (-1 if it was ended): a list of four strings. The state is \"ok\", \"failed\" or \"stopped\" (a conflict that is to be settled, with the rebase or merge still going on). Next a line to show (\"3 new commits on main\", \"rejected: the remote has commits you do not have\", \"stopped at 2/5 on a conflict\", or why it failed; a missing password or passphrase is said in plain words), then a hint of what to offer (\"rejected\", \"conflict\", \"credentials\", \"edit\" for an interactive rebase that stopped to change a commit, \"reword\" for one that stopped at a commit its todo said to reword (the editor opens its message), \"stash-conflict\" for a stash that conflicts with the files, or \"\"), and the output with the user and password of any URL taken out."
            "(lambda () (vc-git-summary \"/work/vyne\" \"fetch\" \"Already up to date.\" 0))")

(%document! "vc-git-stashes"
            "git"
            "root"
            "Return the stashes of the Git repository at a full path, newest first, from `git stash list -z`, as a list of lists of strings: the position (\"0\"), the name (\"stash@{0}\"), the message Git gave it (\"WIP on main: 1a2b3c4 subject\"), the time it was made in seconds, its age (such as 5m or 2d) and the branch the message names (\"\" if it names none)."
            "(lambda () (vc-git-stashes \"/work/vyne\"))")

(%document! "vc-git-stash-preview"
            "git"
            "root stash"
            "Return a preview of a stash of the Git repository at a full path, as a list of strings: its name, its branch, the number of files it changes, the lines it adds and removes, the number of untracked files it holds, \"1\" if it kept what was staged apart from the rest, and its changes as the stash buffer draws them: a line `▾ path` for each file (with (new file), (deleted), (binary) or (renamed from ...) after it), then its hunks as Git wrote them, up to 400 lines. stash must be exactly stash@{N} with N a position vc-git-stashes lists, or it is refused. It asks Git several things: call it in a task."
            "(lambda () (vc-git-stash-preview \"/work/vyne\" \"stash@{0}\"))")

(%document! "vc-git-file-versions"
            "git"
            "root path"
            "Return the versions of a file of the Git repository at a full path, newest first, up to a hundred, as a list of lists of strings: for each commit that changed it, its hash, its short hash, its author, its date (as 2026-12-02), its subject and the name the file had in it (a rename is followed). It asks Git: call it in a task."
            "(lambda () (vc-git-file-versions \"/work/vyne\" \"src/lib.rs\"))")

(%document! "vc-git-file-version-lines"
            "git"
            "root rev path whole"
            "Return the lines of a file of the Git repository at a full path in a commit, drawn as the review of a pull request draws a patch, as a list of lists of four strings: the text of the line (led by its number and its sign), its faces as \"start end face\" triples joined by spaces, its number in the old text and its number in the new (\"\" for none). With whole false they are what the commit changed in the file against its first parent (nothing, for a first commit), each hunk led by its `@@` line, which has no faces or numbers; with whole true, every line of the file as the commit has it. An error for a file that is not text. It asks Git: call it in a task."
            "(lambda () (vc-git-file-version-lines \"/work/vyne\" \"HEAD\" \"src/lib.rs\" #f))")

(%document! "vc-git-file-restore"
            "git"
            "root rev path"
            "Put a file of the Git repository at a full path back to the text it has in a commit, in the working tree only: nothing is staged or committed. Return the full hash of the commit. A buffer that visits the file reads it again. It asks Git: call it in a task."
            "(lambda () (vc-git-file-restore \"/work/vyne\" \"HEAD\" \"src/lib.rs\"))")

(%document! "vc-merge-files"
            "git"
            "root"
            "Return the files of the Git repository at a full path that have a conflict (from `git ls-files -u`), each as a list of two strings: its path and \"text\" if the merge editor can open it, or why it cannot (deleted by us or them, renamed, binary, a link or a submodule). Those that are not conflicts of text are for Git, or for a terminal."
            "(lambda () (vc-merge-files \"/work/vyne\"))")

(%document! "vc-merge-open"
            "git"
            "root path"
            "Read the conflict of a file of the Git repository at a full path, as the merge editor opens it, from the three versions Git keeps (the common ancestor, ours and theirs, not the markers in the file), asking Git, in a task. path is as vc-merge-files lists it and is checked to be a file inside the work tree. Return a list of strings: the path, the line ending (\"\\n\" or \"\\r\\n\"), the number of conflicts, the result the editor starts with (the lines both sides agree on, and each conflict between <<<<<<< ours, ||||||| base, ======= and >>>>>>> theirs markers; the file as Git left it if it holds the same conflicts), a note (\"\" for none), then twelve strings for each conflict: the line that base, ours and theirs start on (from one), the text of base, of ours and of theirs, then the lines before and after the conflict (up to three each) in ours, in base and in theirs. A file that is not a conflict of text (deleted on one side, binary, a link, a submodule or over 4 MiB) is an error that says so and names vc-merge-conflicts. Nothing is written."
            "(lambda () (vc-merge-open \"/work/vyne\" \"src/lib.rs\"))")

(%document! "vc-merge-labels"
            "git"
            "root"
            "Return what to call the sides of a conflict in the repository at a full path, as a list of three strings: ours (\"HEAD · main\" or what a rebase is onto), the common ancestor (\"common ancestor 1cce0fc\") and theirs (the commit being replayed or merged, with its branch or its subject), from the rebase, merge, cherry-pick or revert that is going on. It asks Git: call it in a task."
            "(lambda () (vc-merge-labels \"/work/vyne\"))")

(%document! "vc-merge-choose"
            "git"
            "result which how"
            "Say how to take a side of a conflict in a merge result: result is its text and which counts its blocks of conflict from zero, or is -1 for all of them; how is \"ours\", \"theirs\", \"both\" (ours, then theirs) or \"neither\". Return four strings: the byte where the text to replace starts, where it ends, what to put there (for -1, from the start of the first block to the end of the last, with the text between them kept) and the whole text that makes. Replace that span of the buffer, and undo undoes the choice. It is an error if the result has no such block."
            "(vc-merge-choose \"a\\n<<<<<<< ours\\nx\\n=======\\ny\\n>>>>>>> theirs\\nb\\n\" 0 \"both\")")

(%document! "vc-merge-standing"
            "git"
            "model result"
            "Say where the conflicts of a model (what vc-merge-open returns) stand in a result that may have been edited: a list with a list of four strings for each block of conflict left in it, in order: the number of the conflict it is, counted from zero (found by its ours and theirs, else the one after the last), the line its first marker is on and the line of its last, counted from zero, and the byte its first marker starts at."
            "(vc-merge-standing (list \"f\" \"\\n\" \"1\" \"\" \"\" \"2\" \"2\" \"2\" \"b\\n\" \"x\\n\" \"y\\n\") \"a\\n<<<<<<< ours\\nx\\n=======\\ny\\n>>>>>>> theirs\\n\")")

(%document! "vc-merge-taken"
            "git"
            "model result hows"
            "Say which lines of a result a choice put there, for tags in the margin: a list with a list of three strings for each run, in order: its first line (counted from zero), the line after its last and \"ours\" or \"theirs\" (a choice of both is two runs). hows is a list with what each conflict was given (\"ours\", \"theirs\", \"both\" or \"neither\"), or an empty string where it is not known, then the text is read to find out. The result is read against the text the model began with, so a conflict still between markers, or one chosen and then edited, has no run."
            "(vc-merge-taken (list \"f\" \"\\n\" \"1\" \"a\\n<<<<<<< ours\\nx\\n=======\\ny\\n>>>>>>> theirs\\n\" \"\" \"2\" \"2\" \"2\" \"b\\n\" \"x\\n\" \"y\\n\") \"a\\nx\\n\" (list \"ours\"))")

(%document! "vc-merge-markers"
            "git"
            "result"
            "Return the lines of a merge result that are conflict markers (<<<<<<<, |||||||, ======= and >>>>>>> with nothing after the equals signs), counted from one, as a list of strings: none if the result is free of them. Marking a file resolved asks first when there are some."
            "(vc-merge-markers \"a\\n<<<<<<< ours\\nx\\n=======\\ny\\n>>>>>>> theirs\\n\")")

(%document! "vc-merge-panes"
            "git"
            "model index width heading ours base theirs rows"
            "Lay out conflict index of a model (what vc-merge-open returns), counted from zero, as the panes of the merge editor, width characters wide: a heading line, a line with the names of the three sides (ours, base, theirs), then their lines side by side with their line numbers, with up to three lines of context before and after the conflict (in no face, the conflict's own in its side's), at most rows of them and a note of the rest. Each side has the face of its colour (merge-ours, merge-base, merge-theirs), and the words that differ from the base, found word by word, the faces of a diff's changed words. Return a list: the text, then each line's number (counted from zero) and its faces written as \"start end face\", joined by spaces, as refresh-buffer-text-faced-at! takes them."
            "(vc-merge-panes (list \"f\" \"\\n\" \"1\" \"\" \"\" \"2\" \"2\" \"2\" \"let a = 1;\\n\" \"let a = 2;\\n\" \"let b = 1;\\n\" \"\" \"\" \"\" \"\" \"\" \"\") 0 90 \"conflict 1 of 1\" \"Ours\" \"Base\" \"Theirs\" 8)")

(%document! "vc-merge-resolve"
            "git"
            "root path text"
            "Write text as the file of the Git repository at a full path, whole (a temporary file in its directory, renamed over it, keeping its mode), then stage it with `git add`, and return \"Staged path\". It is refused if the file has no conflict left, if its path is not a plain one inside the work tree, if the file is a link, or if the repository's own settings name a filter or a merge driver; if the staging fails, the result stays written and the error says so. It writes the work tree and the index: call it in a task, after asking."
            "(lambda () (vc-merge-resolve \"/work/vyne\" \"src/lib.rs\" \"fn main() {}\\n\"))")

(%document! "vc-merge-conflicts"
            "git"
            "root"
            "Return every file of the Git repository at a full path that has a conflict, for the conflicts buffer, each as a list of 13 strings, classified from Git's stages 1 to 3 (the common ancestor, ours and theirs): the path; its kind (\"text\", \"deleted by them\", \"deleted by us\", \"deleted by both\", \"added by us\", \"added by them\", \"renamed\" where a rename shows between the common ancestor and either side, \"binary\" where Git's attributes (diff or merge unset) or a NUL in a version say so, \"link\" or \"submodule\"); \"text\" if the merge editor opens it, else \"other\"; what ours is and what theirs is, as one line each (\"changed, 412 lines\", \"deleted\", \"1280×800 · 182 KB\"); for a file that is not text, the commit that changed it on each side (its short hash, a space and its subject; for a side that deleted it, the commit that deleted it); the lines each side changed from the common ancestor; the path it was renamed from and \"ours\" or \"theirs\" for the side that renamed it; which sides have it (\"both\", \"ours\", \"theirs\" or \"none\"); and \"1\" if it is binary. At most 400 files. It reads the versions and asks Git several things: call it in a task. Nothing is written."
            "(lambda () (vc-merge-conflicts \"/work/vyne\"))")

(%document! "vc-merge-act"
            "git"
            "root path how"
            "Settle a conflict of the Git repository at a full path that is not one of text, and return a list of two strings: what was done, and the path to open (\"\" unless how is \"edit\"). how is \"ours\" or \"theirs\" (the file of that side is written with `git checkout --ours` or `--theirs` and staged with `git add`; if that side has no file, it is deleted), \"edit\" (as ours, or as theirs if only theirs has the file, and the path of the file is returned for it to be opened) or \"delete\" (taken out of the index and removed from the work tree). Nothing is forced. It is refused if the path is not one Git lists as unmerged, if it is not a plain path inside the work tree, is a link there or is a submodule, and if the repository's own settings name a filter or a merge driver, which Git would run. It writes the work tree and the index: call it in a task, after asking if a side's changes are lost."
            "(lambda () (vc-merge-act \"/work/vyne\" \"src/old.rs\" \"ours\"))")

(%document! "vc-merge-side-diff"
            "git"
            "root path side"
            "Return what one side (\"ours\" or \"theirs\") changed in an unmerged file of the Git repository at a full path, from the common ancestor to that side, as a heading line and the diff's hunks, or a note that there is nothing to show for a binary file. It is an error if the common ancestor or that side has no file. It asks Git: call it in a task."
            "(lambda () (vc-merge-side-diff \"/work/vyne\" \"src/lib.rs\" \"ours\"))")

(%document! "vc-askpass-next"
            "git"
            ""
            "Take the next question that `vyne askpass` has put to the editor and that the user has not been shown, as a list of two strings: its number and the text Git or ssh gave, cleaned of control characters and cut to a line. An empty list if there is none. The question then waits for vc-askpass-answer. Nothing is read of any file."
            "(vc-askpass-next)")

(%document! "vc-askpass-answer"
            "git"
            "ticket secret"
            "Give the secret typed for a question that vc-askpass-next returned, by its number, to the waiting `vyne askpass`, which prints it on its standard output for Git or ssh and nothing else. Return #t, or #f if no such question waits for an answer (the secret is dropped). Use it as the prompt-secret! answer is got and do not keep the secret anywhere: not in a buffer, a message, a file, a command's arguments or a log."
            "(vc-askpass-answer \"1\" \"not a real secret\")")

(%document! "vc-mergetool-asked"
            "git"
            ""
            "Take what `vyne mergetool` has asked of the editor since this was last called, as a list with a list of five strings for each request: the full paths of BASE, LOCAL, REMOTE and MERGED, and of the file the answer is to be written in. The server queues a request and runs vc-mergetool-open, which takes them. Nothing is read of the files."
            "(vc-mergetool-asked)")

(%document! "vc-mergetool-open"
            "git"
            "base local remote merged done"
            "Read the merge editor's model for Git's merge tool, from four files that `git mergetool` gives (full paths): the versions in BASE (which may not exist, as for a file added on both sides), LOCAL (ours) and REMOTE (theirs), not Git's stages, and MERGED as Git left it with its markers. LOCAL, REMOTE and MERGED must exist, and each of the four must be a plain file that is not a link, text and at most 4 MiB. MERGED must lie inside a work tree and not under .git. done is the file `vyne mergetool` waits for, which must be named done in a directory that only the current user can enter. Return a list of strings: the work tree, then what vc-merge-open returns, with MERGED's path from the work tree. If anything is refused, the reason is written as the answer, \"error: ...\", and is the error. It reads files and asks Git: call it in a task."
            "(lambda () (vc-mergetool-open \"/work/vyne/f_BASE_1.rs\" \"/work/vyne/f_LOCAL_1.rs\" \"/work/vyne/f_REMOTE_1.rs\" \"/work/vyne/f.rs\" \"/tmp/vyne-mergetool-1/done\"))")

(%document! "vc-mergetool-resolve"
            "git"
            "done text"
            "Write text as the MERGED file of the merge tool that waits on the answer file done, whole (a temporary file in its directory, renamed over it, keeping its mode), then answer \"resolved\" so that `vyne mergetool` exits with 0, and return what was written. Nothing is staged: `git mergetool` does that. It is an error if no merge tool waits on done. It writes a file: call it in a task."
            "(lambda () (vc-mergetool-resolve \"/tmp/vyne-mergetool-1/done\" \"fn main() {}\\n\"))")

(%document! "vc-mergetool-leave"
            "git"
            "done"
            "Leave MERGED as it is and answer \"left\" to the merge tool that waits on the answer file done, so that `vyne mergetool` exits with 1 and Git takes the file as not merged. Return \"Left\". It writes a file: call it in a task."
            "(lambda () (vc-mergetool-leave \"/tmp/vyne-mergetool-1/done\"))")

(%document! "vc-jj-mergetool-open"
            "git"
            "base local remote merged done root path"
            "As vc-mergetool-open, for Jujutsu's `jj resolve --tool` (Vyne gives the tool on jj's command line, never in a configuration): MERGED is the empty output file in the directory of its own that jj made (named jj-resolve-..., owned by the current user), not a file of a work tree, and root and path say which file of which Jujutsu repository it is for. BASE, LOCAL and REMOTE are jj's base, left and right. Return a list of strings: the repository's root, then what vc-merge-open returns. If anything is refused, the reason is written as the answer, \"error: ...\", and is the error. The result is written with vc-mergetool-resolve and left with vc-mergetool-leave. It reads files: call it in a task."
            "(lambda () (vc-jj-mergetool-open \"/tmp/jj-resolve-a/base_f.rs\" \"/tmp/jj-resolve-a/left_f.rs\" \"/tmp/jj-resolve-a/right_f.rs\" \"/tmp/jj-resolve-a/output_f.rs\" \"/tmp/vyne-mergetool-1/done\" \"/work/vyne\" \"src/f.rs\"))")

(%document! "vc-jj-conflict-labels"
            "git"
            "root path"
            "The names Jujutsu gives the three sides of a conflicted file of the working copy, as it writes them in the conflict markers (a change's short id and the first line of its description): a list of three strings, base, left and right, each of which is \"base\", \"left\" or \"right\" if the markers do not name it. It asks jj without snapshotting: call it in a task."
            "(lambda () (vc-jj-conflict-labels \"/work/vyne\" \"src/f.rs\"))")

(%document! "vc-jj-change-line"
            "git"
            "root revision"
            "A change as the diff editor's title names it: a list of three strings, the first eight characters of its id, how many of them tell it from every other change, and the first line of its description (\"\" for none). It asks jj without snapshotting: call it in a task."
            "(lambda () (vc-jj-change-line \"/work/vyne\" \"@\"))")

(%document! "vc-diffedit-asked"
            "git"
            ""
            "Take what `vyne diffedit` has asked of the editor since this was last called, as a list with a list of strings for each request: the full paths of the left tree and the right tree, and of the file the answer is to be written in, then the repository's root, the verb (split or squash) and the change that jj's own run gave, or nothing if it was started by hand. The server queues a request and runs vc-diffedit-start, which takes them. Nothing is read of the trees."
            "(vc-diffedit-asked)")

(%document! "vc-diffedit-open"
            "git"
            "left right done"
            "Read the diff editor's model from the two trees that jj gives its diff editor (full paths of directories; `jj split -i` and `jj squash -i`), the right one holding the change and the left one what it is made from. Neither may be a link or hold a link that points out of it, and done must be named done in a directory that only the current user can enter. Return a list of rows, each a list of strings with a kind first: `file index path state language whole note` for each changed file (state is modified, added, deleted, binary, link, mode, too-big or large, and whole is \"1\" for a file that is chosen whole and not by lines: a binary file, a link, a mode change, one over 4 MiB or with too many changed lines), `hunk file number header`, `item file id parent label kind newness direct short` for each Tree-sitter item of a file with a grammar that a changed line is in or inside (newness is new, gone or \"\"), and `line file number item hunk sign text left right` for each changed line, numbered from zero in the order of the diff. If anything is refused the reason is written as the answer, \"error: ...\", and is the error. The note jj leaves in the right tree (JJ-INSTRUCTIONS) is not a file of the change. It reads files: call it in a task."
            "(lambda () (vc-diffedit-open \"/tmp/jj-diff-a/left\" \"/tmp/jj-diff-a/right\" \"/tmp/vyne-diffedit-1/done\"))")

(%document! "vc-diffedit-apply"
            "git"
            "done chosen"
            "Write what was chosen into the right tree of the diff editor that waits on the answer file done, and answer \"applied\" so that `vyne diffedit` exits with 0 and jj goes on. chosen is a list of strings: for each file with a line chosen, its path, how many numbers follow, and the numbers of its changed lines (those of vc-diffedit-open's rows); a file chosen whole is its line 0. Each changed file is written whole or not at all (a temporary file beside it, renamed over it), with nothing written outside the tree or through a link, and one with nothing chosen is made as the left tree has it. Return what was done. It is an error if no diff editor waits on done. It writes files: call it in a task."
            "(lambda () (vc-diffedit-apply \"/tmp/vyne-diffedit-1/done\" (list \"src/vcs.rs\" \"2\" \"1\" \"2\")))")

(%document! "vc-diffedit-cancel"
            "git"
            "done"
            "Give up the diff editor that waits on the answer file done and answer \"cancelled\", so that `vyne diffedit` exits with 1 and jj stops without changing anything. Return \"Cancelled\". It writes a file: call it in a task."
            "(lambda () (vc-diffedit-cancel \"/tmp/vyne-diffedit-1/done\"))")

(%document! "vc-git-rebase-todo"
            "git"
            "root base"
            "Start the todo of an interactive rebase of the Git repository at a full path onto base (a commit as vc-git-command takes it for a rebase), and return it as a list of five strings: the file it is kept in, the branch (\"\" if HEAD is detached), the short hash of base, the number of commits, and the text for the buffer: a comment saying what it is, a line `pick hash subject` for each commit that base..HEAD has that is not a merge, oldest first, and comments saying what each verb does. Refused while a rebase, merge, cherry-pick or revert is going on, and when there is nothing to rebase."
            "(lambda () (vc-git-rebase-todo \"/work/vyne\" \"main\"))")

(%document! "vc-git-rebase-todo-for"
            "git"
            "root base options"
            "As vc-git-rebase-todo, with options, the switches of the rebase menu that the todo depends on: --rebase-merges and --update-refs (and --autostash, which changes nothing here); any other is refused. With either of the first two the lines are Git's own todo for them, as Git would write it, so that the shape of the merges is kept: label, reset and merge lines, and update-ref lines for the branches that point into the commits (the comments Git adds, which name verbs that are not allowed, are left out). Git makes it by an editor that copies the todo out and fails, so that nothing is changed; Git then needs a clean working tree, and says so if it is not (the error begins \"Git cannot make the todo\"). With no options it is vc-git-rebase-todo. It runs Git: call it in a task."
            "(lambda () (vc-git-rebase-todo-for \"/work/vyne\" \"main\" (list \"--rebase-merges\")))")

(%document! "vc-git-rebase-save"
            "git"
            "root base text"
            "Check the text of an interactive rebase's buffer and keep it as the todo Git is to be given, and return it as it is kept. A line is blank, a comment (#), or one of pick, reword, edit, squash, fixup and drop (or their letters) and a commit of base..HEAD that is not on another line, by 4 or more letters of its hash; it is written with the verb, the full hash and the commit's own subject, so that nothing the user typed after the hash is kept. A fixup may be `fixup -C` (the message of this commit replaces the one it is folded into) or `fixup -c` (the same, and the message is opened in the commit buffer to be edited, where the rebase stops as it does after a squash); the flag goes with no other verb. Or it is one of the lines of a rebase of merges: `label name` (a name of letters, digits and - _ . that is not made twice), `reset name` (of a label made above; a squash or a fixup right after it has nothing above it), `merge -C commit name...` (a merge commit of the range, which the line is written with in full and with its subject, and labels made above; `merge -c`, which opens an editor, is refused) and `update-ref refs/heads/branch` (a local branch other than the one checked out, whose tip is a commit of the range). A reword is given to Git as an edit, so that the rebase stops there; Vyne keeps which commits were reworded, and vc-git-summary then says the stop is \"reword\" (the editor opens that commit's message). exec, break and every other line are refused, with the line and why, as a squash or fixup with no commit above it is, and a todo with no line that picks a commit. A line left out drops that commit. It is refused while a rebase is going on, and when no todo was started with vc-git-rebase-todo."
            "(lambda () (vc-git-rebase-save \"/work/vyne\" \"main\" \"pick 1a2b3c4 subject\"))")

(%document! "vc-git-rebase-forget"
            "git"
            "root"
            "Forget the todo that vc-git-rebase-todo started for the Git repository at a full path, and delete its file. Return #t."
            "(lambda () (vc-git-rebase-forget \"/work/vyne\"))")

(%document! "vc-git-squash-message"
            "git"
            "root"
            "Return the joined message of a rebase that is stopped after a squash (the message of the commit as it is, then the message of each commit folded into it), or an empty string if the Git repository at a full path is stopped anywhere else."
            "(lambda () (vc-git-squash-message \"/work/vyne\"))")

(%document! "vc-strip-userinfo"
            "git"
            "text"
            "Return the text with the user and password taken out of every URL in it: https://me:token@host/x becomes https://host/x."
            "(vc-strip-userinfo \"From https://me:token@host.org/x.git\")")

(%document! "vc-now-ms"
            "git"
            ""
            "Return the time now as the milliseconds since 1970, for the time a Git run took."
            "(vc-now-ms)")

(%document! "vc-git-hooks"
            "git"
            "root"
            "Return the full paths of the hooks Git would run for the repository at a full path: the executable files, those named *.sample apart, in the directory core.hooksPath names (in the repository's own or the user's configuration) or else in the repository's hooks directory; then, as \"hook.NAME\", each hook the settings give a command (hook.NAME.command). For a repository on another machine the files are those there, named /method:host:/path, and are listed over the connection that is already open. Nothing is run but that listing."
            "(lambda () (vc-git-hooks \"/work/vyne\"))")

(%document! "vc-git-hook-text"
            "git"
            "root path"
            "Return the text of a hook that vc-git-hooks lists for the repository at a full path, for showing it: the file's, or for \"hook.NAME\" its settings. Any other path is an error."
            "(lambda () (vc-git-hook-text \"/work/vyne\" (car (vc-git-hooks \"/work/vyne\"))))")

(%document! "vc-git-write-message"
            "git"
            "root name text"
            "Write a commit message into the git directory of the repository at a full path and return the full path of the file. The name is \"COMMIT_EDITMSG\", the file the message is edited in, or \"VYNE_COMMIT_MSG\", the one git commit -F reads. Any other name is an error."
            "(lambda () (vc-git-write-message \"/work/vyne\" \"VYNE_COMMIT_MSG\" \"fix: a bug\\n\"))")

(%document! "vc-git-diff"
            "git"
            "root kind spec paths"
            "Return the changes of the Git repository at a full path as a flat list of strings, six for each file or commit header, for set-diff-files!: the status letter, the old and new paths, \"text\", \"note\" or \"left-out\" or \"commit\", and the old and new texts. kind is \"unstaged\" (the files against the index), \"staged\" (the index against HEAD), \"worktree\" (against HEAD), \"commit\" (spec names it; its header comes first), \"range\" (spec is A..B, or A...B from the merge base) or \"history\" (the last 20 commits that changed the file spec, by its name now). paths, if not empty, limit the files. Files past 50, or past 2 MB of text, are \"left-out\", and a file past 4 MB or that is not text is a \"note\". It runs Git many times: call it in a task (see start-task!)."
            "(start-task! cx \"diff\" \"show-rows\" (lambda () (vc-git-diff \"/work/vyne\" \"staged\" \"\" (list))))")

(%document! "vc-diff-hunk-text"
            "git"
            "old new hunk mode"
            "Return a file's new text with one hunk of the change from old to new reverted (mode \"revert\") or with only that hunk kept (mode \"keep\"), and how many hunks there are, as a list of two strings: the text and the count. Hunks are those a diff buffer shows, counted from 0; one past the last fails with no such hunk."
            "(lambda () (vc-diff-hunk-text \"a\\n\" \"b\\n\" 0 \"revert\"))")

(%document! "vc-git-integration-base"
            "git"
            "root"
            "Return what the branch of the Git repository at a full path is compared with for the changes of its own: its upstream, else the default branch, and the commit it has in common with that, as a list of the name and the hash. It runs Git: call it in a task."
            "(lambda () (vc-git-integration-base \"/work/vyne\"))")

(%document! "vc-git-staged-diff"
            "git"
            "root"
            "Return the plain text of what is staged in the Git repository at a full path, as git diff --cached prints it. It fails with the reason if Git fails or takes too long."
            "(lambda () (vc-git-staged-diff \"/work/vyne\"))")

(%document! "forge-of"
            "git"
            "root hosts"
            "Return the forge of the repository at a full path as the list (kind host owner repo branch upstream): its kind (\"github\" or \"gitlab\"), the host, owner and name of its remote (the one the current branch follows, else origin), the current branch (\"\" when detached) and the branch it follows on the remote, which is the one a pull request is opened from. hosts is the text of the forge-hosts setting, host=kind pairs separated by commas, which says what a self-hosted host is; github.com, gitlab.com and codeberg.org are known. An error says why there is no forge, and for a Forgejo or Gitea that Vyne cannot review them yet. It asks Git only."
            "(lambda () (forge-of \"/work/vyne\" \"git.example.com=github\"))")

(%document! "forge-pull-for-branch"
            "git"
            "root hosts base"
            "Return the number, as text, of the open pull request whose head is the branch the repository at a full path follows, or \"\" if there is none. It asks the forge for it with the token of the signed-in user, which `gh auth token` (GitHub) or `glab config get token` (GitLab) gives if the tool is signed in, else the system keychain (service vyne-forge, account the host), and which never reaches Scheme; only reads are sent. base is \"\" except for a test against a server on this machine. It waits for the network, so it is an error in a command: call it in a task."
            "(start-task! cx \"find\" \"found\" (lambda () (forge-pull-for-branch \"/work/vyne\" \"\" \"\")))")

(%document! "forge-review"
            "git"
            "root hosts base number"
            "Return what reviewing a pull request needs, read from its forge (see forge-pull-for-branch for the sign-in and for hosts and base): a flat list of strings, a record being its kind, the number of its fields and the fields. \"pull\": number, title, author, state, draft (\"true\" or \"false\"), base branch, head branch, head commit, URL, description, the commits since your last review (a number, \"none\" if you made no review, \"unknown\" if its commit is no longer among them), your login, the base and start commits of the diff (\"\" on GitHub) and the commit of your last review (\"\" if none). Then \"reviewer\" (login, \"approved\", \"changes\" or \"requested\"), \"label\" (name), \"merge\" (\"ready\", \"blocked\" or \"unknown\", and the forge's words for it), \"check\" (name, state, the number its log is asked by or \"\", its page or \"\"), \"commit\" (hash, subject, author), \"file\" (path, previous path, status, lines added, lines removed, \"patch\", \"left-out\" or \"none\") each followed by its \"line\" records (text, faces as hunk_draw writes them, number in the old text, number in the new text; a hunk's @@ line has no numbers), \"thread\" (id, path, the index of its line among its file's \"line\" records or \"\", line, first line, side, outdated, resolved, the forge's number of its first comment, which a reply names, or \"\"; a thread on no line, GitLab's general discussion, has an empty path; then author, text and time of each comment), and \"note\" (what was cut short). Every string is without escape sequences and control characters. It waits for the network, so it is an error in a command: call it in a task."
            "(start-task! cx \"review\" \"show-review\" (lambda () (forge-review \"/work/vyne\" \"\" \"\" 12)))")

(%document! "forge-changes"
            "git"
            "root hosts base kind from to"
            "Return what changed in one commit of a pull request (kind \"commit\", from its hash), or from one commit to another (kind \"since\": from is the commit of your last review and to the head), as the \"file\", \"line\" and \"note\" records forge-review has, with no threads, which are on the whole pull request's lines. The comparison is direct, between the two commits, where the forge can say so (GitLab); GitHub's is from their merge base, so it is refused, saying so, once a force-push has left the first out of the history; Forgejo and Gitea cannot compare two commits and say so. A hash is hexadecimal. See forge-pull-for-branch for the sign-in and for hosts and base. It waits for the network, so it is an error in a command: call it in a task."
            "(start-task! cx \"commit\" \"show-changes\" (lambda () (forge-changes \"/work/vyne\" \"\" \"\" \"commit\" \"5c19e02\" \"\")))")

(%document! "forge-check-log"
            "git"
            "root hosts base id"
            "Return the log of a check of a pull request, by the number forge-review gives it, read for what went wrong: records \"log\" (the lines the log has, and how many are kept, the last 5000), \"problem\" (\"error\" or \"warning\", what it says, and where as path:line:column or \"\"), errors first, and a \"line\" (text) for each line kept. Where it is found is only a name to look for among the files of the pull request: nothing in a log is run, opened or fetched. GitHub's is the log of the job that ran the check, else what the check says of itself and its annotations; GitLab's is the job's trace; Forgejo and Gitea keep none and the error says so. Every string is without escape sequences and control characters. See forge-pull-for-branch for the sign-in and for hosts and base. It waits for the network, so it is an error in a command: call it in a task."
            "(start-task! cx \"log\" \"show-log\" (lambda () (forge-check-log \"/work/vyne\" \"\" \"\" \"4242\")))")

(%document! "forge-check-rerun"
            "git"
            "root hosts base ids pages"
            "Start failed checks of a pull request again, given their numbers and the addresses of their pages in turn, as forge-review has them, and return what was started. GitHub re-runs the failed jobs of each Actions run a page belongs to; GitLab retries each job; Forgejo and Gitea cannot and the error says so. It changes things on the forge: ask first. See forge-pull-for-branch for the sign-in and for hosts and base. It waits for the network, so it is an error in a command: call it in a task."
            "(start-task! cx \"rerun\" \"rerun-done\" (lambda () (forge-check-rerun \"/work/vyne\" \"\" \"\" (list \"102\") (list \"https://github.com/o/r/actions/runs/55/job/102\"))))")

(%document! "forge-signin"
            "git"
            "root hosts base"
            "Return where a token for the forge of the repository at a full path may come from, and whether each holds one, as records: \"forge\" (kind, host, and what to run to sign in with the forge's own tool), \"env\" (the name of a variable that may hold the token and \"set\" or \"not set\"; a variable of github.com's or gitlab.com's own is read only for that host), \"tool\" (gh, glab or tea, and \"has a token\" or \"has no token\") and \"keychain\" (the service and account, whether it holds one, and on macOS the command that keeps a token there, which asks for it without showing it, else \"\"). Only whether there is a token is said, never the token, which does not reach Scheme: Vyne takes none through a prompt. It runs the forge's tool, which may take a few seconds, so call it in a task. base is \"\" except for a test against a server on this machine, where nothing is asked and each state is \"not asked\"."
            "(lambda () (forge-signin \"/work/vyne\" \"\" \"\"))")

(%document! "forge-anchor"
            "git"
            "first-old first-new last-old last-new"
            "Return where a comment goes in a pull request's diff, as the list (line side first-line first-side), from the rows of drawn lines it spans: each row's number in the old text and in the new, as texts, \"\" for none (see forge-review). A row with a number in the new text is on the \"RIGHT\" (the added lines and the context), else with one in the old text on the \"LEFT\" (the removed lines). For one row first-line and first-side are \"\". A row with neither, a hunk's @@ line, is an error. It asks nothing."
            "(forge-anchor \"\" \"5\" \"\" \"8\")")

(%document! "forge-ago"
            "git"
            "created"
            "Return how long ago a time a forge gave (RFC 3339, as a review's comments have it) was, in a few words: \"just now\", \"5 minutes ago\", \"2 hours ago\", \"yesterday\", \"3 days ago\", and its date (YYYY-MM-DD) from a month on, or for text that is not a time. It asks nothing."
            "(forge-ago \"2026-12-01T10:00:00Z\")")

(%document! "forge-suggestions"
            "git"
            "kind line start body"
            "Return the suggestion blocks of a review comment's text (kind is the forge's, as forge-of says it): a list of (first-line last-line text) for each, the lines of the new text it replaces, and the text it proposes with a line break after each of its lines (empty if it deletes). Blocks are fences of ``` or ~~~ that begin suggestion (GitHub, Forgejo, Gitea) or suggestion:-A+B (GitLab: A lines above the thread's line and B below). line is the thread's line and start its first line if it spans several, as texts (\"\" for none). On GitLab the block says the lines; elsewhere the thread does. A block never closed, and fences of other kinds with what they hold, are not suggestions. It asks nothing."
            "(forge-suggestions \"github\" \"7\" \"5\" \"Try:\\n```suggestion\\nlet x = 1;\\n```\")")

(%document! "vc-apply-suggestions"
            "git"
            "root head suggestions"
            "Apply suggestions to the working tree of the repository at a full path, and return the sorted paths changed. Each suggestion is the list (path first-line last-line text expected), the lines first to last of the file (from 1) being replaced by text, with a line break after each of its lines, once they read as expected does (the lines the review shows there). Nothing is written unless every check passes: the repository's HEAD is head (the pull request's head commit), each path is a plain file inside the repository that Git keeps, not a link and not under .git, has no changes staged or not, still holds the expected lines, and the suggestions on one file do not overlap. They are applied from the bottom of a file up, and a file is written whole beside itself and renamed over, with its mode and line breaks kept. It stages nothing and sends nothing: see vc-git-stage-files. An error says what was refused."
            "(lambda () (vc-apply-suggestions \"/work/vyne\" \"0123abc\" (list (list \"src/lib.rs\" \"2\" \"3\" \"let x = 1;\\n\" \"let x = 0;\\nlet y = 0;\\n\"))))")

(%document! "forge-pending"
            "git"
            "root owner repo number op fields"
            "Read or change the pending review of a pull request: the comments and replies written and not yet submitted, kept in the file vyne/review-OWNER-REPO-NUMBER.json of the git directory of the repository at a full path, which survives a restart. It sends nothing to the forge. op is \"load\", which returns records as forge-review does: \"pending\" (the commit the review began on, the summary), \"comment\" (id, path, line, side, first line, first side, text) and \"reply\" (id, thread, number of the thread's first comment, text); \"comment\", whose fields are the commit, path, line, side, first line, first side and text, \"reply\" (commit, thread, number, text), \"body\" (commit, summary), each returning the new id; \"begin\" (commit, base, start), which keeps the commits a GitLab review is placed against; and \"remove\" (id). The commit is kept the first time and the comments are placed on it when the review is submitted."
            "(lambda () (forge-pending \"/work/vyne\" \"acme\" \"widgets\" 7 \"load\" (list)))")

(%document! "forge-submit"
            "git"
            "root hosts base number event current"
            "Submit the pending review of a pull request (see forge-pending) to its forge, which is what sends its comments and replies: each reply at once, then the comments and the summary as one review of the commit it began on (GitLab has no such review: each comment goes at once as a discussion, then the summary as a note, and \"approve\" approves, \"request-changes\" removes your approval), as event says, \"comment\", \"approve\" or \"request-changes\". current is the head commit the screen shows, to say if the pull request has moved since. On success the pending file is removed and a sentence says what was sent; on failure it is kept, but for replies already sent, and the error says what the forge said. See forge-pull-for-branch for the sign-in. It waits for the network, so it is an error in a command: call it in a task."
            "(start-task! cx \"submit\" \"done\" (lambda () (forge-submit \"/work/vyne\" \"\" \"\" 12 \"approve\" \"abc123\")))")

(%document! "forge-resolve"
            "git"
            "root hosts base thread resolved"
            "Resolve a review thread on the forge, by the id forge-review gives it, when resolved is \"true\", and reopen it when it is \"false\". It sends at once. It waits for the network, so it is an error in a command: call it in a task."
            "(start-task! cx \"resolve\" \"done\" (lambda () (forge-resolve \"/work/vyne\" \"\" \"\" \"PRRT_x\" \"true\")))")

(%document! "forge-viewed"
            "git"
            "root hosts base number path viewed"
            "Mark a file of a pull request viewed on the forge when viewed is \"true\", or not viewed when it is \"false\". It sends at once; but for GitLab, whose API keeps no viewed files, Vyne keeps the mark in the pending review's file and sends nothing. It waits for the network, so it is an error in a command: call it in a task."
            "(start-task! cx \"viewed\" \"done\" (lambda () (forge-viewed \"/work/vyne\" \"\" \"\" 12 \"src/lib.rs\" \"true\")))")

(%document! "%forge-test-token!"
            "internal"
            "token"
            "Keep a token in memory for tests of the forge, which uses it only for a server on this machine (the base of forge-review) and never touches gh or the keychain then."
            "(%forge-test-token! \"test\")")

(%document! "vc-git-blame"
            "git"
            "root path rev contents"
            "Blame a file of the Git repository at a full path, with `git blame --porcelain` (no -M or -C), and return rows of strings: first the lines of the file (without their line breaks), then a row of one string that is the margin of a line that does not begin a run (blank, and as wide as the others), then a row for each run of lines one commit is blamed for: its first line (from zero), how many lines, the commit's full hash and its short one, the author, the age (\"40 min ago\", \"yesterday\", \"2 Dec\", with the year if it is not this one; days are those of UTC), the pull request its subject names (\"#214\", from \"(#214)\" at its end or \"Merge pull request #214\"; \"\" if none; nothing is asked of a forge), the subject, the commit the lines were in before and the path they had there (both \"\" when the commit is where they began), \"boundary\", \"uncommitted\" or \"\", and the margin of its first line. path is as the repository holds it (not full, and not out of it); rev is a commit, or \"\" for HEAD; if contents is not empty it is taken as the file's text, and the lines it changed are blamed as not committed. It waits for Git, so it is an error in a command: call it in a task."
            "(lambda () (vc-git-blame \"/work/vyne\" \"src/lib.rs\" \"\" \"\"))")

(%document! "vc-blame-age"
            "git"
            "now then"
            "Say how long before now a time was, both in seconds since 1970, in a few words as blame shows it: \"just now\", \"40 min ago\", \"3 h ago\" on the same day (UTC), \"yesterday\", and otherwise the date, \"2 Dec\", with the year if it is not the one of now."
            "(vc-blame-age 1796385600 1796383200)")

(%document! "vc-blame-pull-of"
            "git"
            "subject"
            "Return the pull request a commit's subject names, as \"#214\", from \"(#214)\" at its end or \"Merge pull request #214 from ...\"; \"\" if it names none."
            "(vc-blame-pull-of \"fix: a thing (#219)\")")

(%document! "vc-git-bisect"
            "git"
            "root"
            "Read the bisect going on in the Git repository at a full path, from the refs Git keeps and `git rev-list --bisect-vars`, as rows of strings. The first row is: \"none\" (no bisect is going on; the row has nothing else), \"waiting\" (a bad or a good commit is still to be marked), \"testing\" (a commit is to be tried), \"done\" (the first bad commit is found) or \"skipped\" (only skipped commits are left); the term for a bad commit and for a good one (\"bad\" and \"good\" unless the bisect was started with others); where it was started; about how many steps are left; how many commits are in the range; the bad commit's full hash (\"\" if none); which of \"bad\", \"good\" or \"both\" is still to be marked (\"\" if none); and the full hash of the commit checked out. Each row after it is a commit: \"bad\", \"skip\", \"testing\" (the one checked out), \"good\" or \"\", its full hash and its subject, the range from the newest and then the good commits; at most 400 of the range, and then a row \"more\" with how many were left out. It waits for Git, so it is an error in a command: call it in a task."
            "(lambda () (vc-git-bisect \"/work/vyne\"))")

(%document! "vc-jj-status"
            "git"
            "root"
            "Read the status of the Jujutsu repository at a full path, without taking a snapshot of the working copy (jj --ignore-working-copy, with an empty configuration of its own that passes your user.email on, so that mine() works), as rows of strings. \"working\" is the working-copy change and \"parent\" each of its parents: the text drawn (\"Working:  xk qlzmnv 3f2a9c1e (no description set)\"), its faces as \"start end face\" triples by byte, the change id, the commit id, how many characters of the change id tell it from the others, and its bookmarks, with those of remotes, apart by spaces. \"colocated\" says in its one cell \"1\" or \"0\" whether a .git is beside the .jj. \"file\" is each file the working copy changes (limited to 500): its path, how (added, deleted, renamed, copied or modified), the lines added and removed (\"\" for a binary file) and where a renamed or copied file came from (\"\" if not). \"conflict\" is each file of the working copy in conflict: its path and how many sides (\"2-sided\"). It waits for jj, so it is an error in a command: call it in a task."
            "(lambda () (vc-jj-status \"/work/vyne\"))")

(%document! "vc-jj-file-hunks"
            "git"
            "root revision path"
            "Read the hunks of a file's diff in a change of the Jujutsu repository, as vc-git-file-hunks reads them for Git: a row for each hunk, its @@ line, the old start and count, the new start and count, and then its lines, each led by its sign. The change is a revision such as \"@\" (not an option), and the path is as the repository holds it, not full and not out of it. A change that merges is shown against the automatic merge of its parents, and a renamed file as a new one. It waits for jj, so it is an error in a command: call it in a task."
            "(lambda () (vc-jj-file-hunks \"/work/vyne\" \"@\" \"src/lib.rs\"))")

(%document! "vc-jj-log"
            "git"
            "root revset limit"
            "Read the log of a revset of the Jujutsu repository, at most `limit` changes of it, with its graph as jj draws it in curved box characters. The first row is \"more\" and \"1\" if there are changes beyond those read, else \"0\". Each row after it is a line of the graph: \"node\" for a change, or \"link\" for a line that only joins others, then the text drawn (the graph, the change id with its shortest prefix set apart, the commit id, bookmarks, \"conflict\" or \"divergent\" and the description), its faces as \"start end face\" triples by byte, the change id, the commit id and \"1\" if it is the working copy, else \"0\"; a link has the last three empty or \"0\". Past `limit` the lines are left out, so the next page is read by asking for more. It waits for jj, so it is an error in a command: call it in a task."
            "(lambda () (vc-jj-log \"/work/vyne\" \"mine() | trunk()\" 30))")

(%document! "vc-jj-show"
            "git"
            "root revision"
            "Read one change of the Jujutsu repository to be shown: its header, author, description, and each file it changes with the lines of its hunks, as strings in pairs: a line of text and its faces as \"start end face\" triples by byte (\"\" for none). The revision must be one change. It waits for jj, so it is an error in a command: call it in a task."
            "(lambda () (vc-jj-show \"/work/vyne\" \"@-\"))")

(%document! "vc-jj-operations"
            "git"
            "root limit"
            "Read the operation log of the Jujutsu repository, the newest first, at most `limit` operations, as rows of five strings: the operation's id (12 characters), how long ago it began (\"4 minutes ago\"), the first line of what it did, who did it and \"1\" for the operation the repository is at, else \"0\". Nothing is snapshotted."
            "(lambda () (vc-jj-operations \"/work/vyne\" 20))")

(%document! "vc-jj-bookmarks"
            "git"
            "root"
            "Read the bookmarks of the Jujutsu repository, local and those of remotes, but not the copy Git keeps for itself, as rows of four strings: the name, the remote (\"\" for a local bookmark), \"1\" if a remote bookmark is followed by a local one, else \"0\", and the start of the commit it is at (\"\" if it is in conflict)."
            "(lambda () (vc-jj-bookmarks \"/work/vyne\"))")

(%document! "vc-jj-workspaces"
            "git"
            "root"
            "Read the workspaces of the Jujutsu repository, as rows of four strings: the name, the change it is at (8 characters), its commit (8 characters) and the first line of its description."
            "(lambda () (vc-jj-workspaces \"/work/vyne\"))")

(%document! "vc-jj-remotes"
            "git"
            "root"
            "Read the Git remotes of the Jujutsu repository, as rows of two strings: the name and the address, with no user or password in it."
            "(lambda () (vc-jj-remotes \"/work/vyne\"))")

(%document! "vc-jj-description"
            "git"
            "root revision"
            "Return the whole description of a change of the Jujutsu repository, without the line break at its end, for the message that is written to change it."
            "(lambda () (vc-jj-description \"/work/vyne\" \"@\"))")

(%document! "vc-jj-push-plan"
            "git"
            "root remote bookmark"
            "Ask what a push would do, with jj git push --dry-run, run as the push would be (so it takes the snapshot every writing command takes), as rows of strings: \"remote\" and the name of the remote it would go to; \"move\" for each bookmark, how it moves (add, forward, backward, sideways or delete), its name, where from and where to (the short commit ids); \"note\" for a line jj said that is not one of these, with no user or password in it; and one row \"rewrite\" if a move replaces commits the remote has (backward, sideways or delete), which is asked about again. remote is one of vc-jj-remotes (\"\" for the repository's own default), and bookmark is a name, \"--all\" or \"\" for what jj pushes by itself. It is refused, with the reason, if the repository's own settings (not the user's) name a program to reach a remote, as vc-git-command refuses. It reaches no remote, but waits for jj, so call it in a task unless the answer is wanted at once."
            "(lambda () (vc-jj-push-plan \"/work/vyne\" \"origin\" \"main\"))")

(%document! "vc-jj-command"
            "git"
            "root verb args"
            "Check and build the line that runs a verb of Jujutsu, for a task to start with start-process! after the first string, which is the command as people read it; the rest is the program and its arguments, that start-process! takes. Nothing is run. The verbs and their args are: \"describe\" (revision, message), \"new\" (revision or \"\", message or \"\"), \"squash\" (the change, into which change or \"\" for its parent, then paths), \"split\" (revision, message, then the paths that go into a change of their own), \"edit\" and \"abandon\" (revision), \"bookmark-create\" (name, revision), \"bookmark-move\" (name, revision), \"bookmark-delete\", \"bookmark-track\" and \"bookmark-untrack\" (name, as name@remote for a remote one), \"workspace-add\" (folder, name or \"\"), \"workspace-forget\" (name), \"git-fetch\" (remote, \"\" for all), \"git-push\" (remote, then the bookmarks to push by name), \"undo\" and \"op-restore\" (an operation id). A message is one argument (--message=...), never read by a shell or taken for an option, and revisions and names are refused if they begin with a dash, have a line break or NUL, or a name begins with @. It runs with no pager, colour, editor or prompt, the way git is run here, and with your own configuration (your name and email, signing) as jj finds it. A command that reaches a remote is refused, with the reason, if the repository's own settings name a program to reach it, as vc-git-command refuses; git push gets --ignore-working-copy, as it follows the question that showed what it moves."
            "(lambda () (vc-jj-command \"/work/vyne\" \"describe\" (list \"@\" \"feat: a thing\")))")

(%document! "vc-jj-summary"
            "git"
            "output code"
            "Say what a run of jj came to, as vc-git-summary does for Git: a list of the state (\"ok\" or \"failed\"), a line saying what it did or why it did not, a hint for the process buffer (\"credentials\" if it could not be asked for a password, else \"\") and the output, without a user or password in an address."
            "(vc-jj-summary \"Working copy now at: xk 3f2a9c1e\" 0)")

(%document! "vc-jj-take-snapshot"
            "git"
            "root"
            "Take a snapshot of the working copy of the Jujutsu repository (jj util snapshot), which is the one read that does not use --ignore-working-copy. It waits for jj, so it is an error in a command: call it in a task."
            "(lambda () (vc-jj-take-snapshot \"/work/vyne\"))")

(%document! "vc-jj-write-message"
            "git"
            "root text"
            "Write the text of a message to .jj/COMMIT_EDITMSG in the Jujutsu repository, and return its full path, for a message buffer to open: the way Git's COMMIT_EDITMSG is kept in its git directory."
            "(lambda () (vc-jj-write-message \"/work/vyne\" \"feat: a thing\"))")
