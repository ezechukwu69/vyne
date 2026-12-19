;; Vyne's built-in commands and their Emacs keys. Each command's example is a key
;; sequence that shows it at work. See docs/features/scheme-runtime.md.

;; Typing, moving and deleting run Rust helpers, so that those keys never wait for
;; Scheme. Defining one of these names again with define-command replaces it.
(define (%built-in name category description example)
  (define-helper-command name name category description example #t))

;; Typing is not offered in the command menu: picked there, it would insert nothing.
(define-helper-command "self-insert-command" "self-insert-command"
  "editing"
  "Insert the typed text at every cursor, replacing selections. A character of the setting auto-pairs brings its other with it, or goes around the selection."
  "a"
  #f)

(%built-in "newline" "editing"
  "Break the line at every cursor."
  "M-x n e w l i n e RET")

(%built-in "delete-backward-char" "editing"
  "Delete the character before every cursor, or the selections; between the two of a pair in auto-pairs, with nothing in it, both."
  "a b DEL")
(bind-key "DEL" "delete-backward-char")

(%built-in "delete-char" "editing"
  "Delete the character after every cursor, or the selections."
  "a b C-b C-d")
(bind-key "C-d" "delete-char")
(bind-key "<delete>" "delete-char")

(%built-in "forward-char" "movement"
  "Move every cursor forward one character."
  "a C-b C-f")
(bind-key "C-f" "forward-char")
(bind-key "<right>" "forward-char")

(%built-in "backward-char" "movement"
  "Move every cursor back one character."
  "a b C-b")
(bind-key "C-b" "backward-char")
(bind-key "<left>" "backward-char")

(%built-in "next-line" "movement"
  "Move every cursor down one line."
  "a RET b M-< C-n")
(bind-key "C-n" "next-line")
(bind-key "<down>" "next-line")

(%built-in "previous-line" "movement"
  "Move every cursor up one line."
  "a RET b C-p")
(bind-key "C-p" "previous-line")
(bind-key "<up>" "previous-line")

(%built-in "move-beginning-of-line" "movement"
  "Move every cursor to the start of its line."
  "a b C-a")
(bind-key "C-a" "move-beginning-of-line")
(bind-key "<home>" "move-beginning-of-line")

(%built-in "move-end-of-line" "movement"
  "Move every cursor to the end of its line."
  "a b C-a C-e")
(bind-key "C-e" "move-end-of-line")
(bind-key "<end>" "move-end-of-line")

(%built-in "beginning-of-buffer" "movement"
  "Move to the start of the buffer."
  "a b M-<")
(bind-key "M-<" "beginning-of-buffer")

(%built-in "end-of-buffer" "movement"
  "Move to the end of the buffer."
  "a M-< M->")
(bind-key "M->" "end-of-buffer")

;; Moves to the start of a line, counted from one: before the first is the first, and
;; past the last is the end of the buffer. The primary cursor is the only one left.
;; While selecting, the selection reaches there; otherwise the mark is left behind.
(define (%goto-line cx number)
  (define target
    (cond [(< number 2) 0]
          [(> number (line-count cx)) (buffer-size cx)]
          [else (line-start cx (- number 1))]))
  (define primary (list-ref (selections cx) (primary-selection cx)))
  (if (mark-active? cx)
      (select! cx (list (list (car primary) target)) 0)
      (begin
        (push-mark! cx (list (cadr primary)))
        (select! cx (list (list target target)) 0))))

(define-command "goto-line" "movement"
  "Move to the start of a line given by its number, or by a numeric argument, marking where the cursor was."
  "a RET b M-g g 1 RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define number (and answer (string->number (trim answer))))
    (cond
      [(and number (integer? number) (exact? number)) (%goto-line cx number)]
      [(and (not answer) (prefix-argument cx) (not (plain-prefix-argument? cx)))
       (%goto-line cx (prefix-argument cx))]
      [else
       (if answer (message! cx "Please enter a whole number") #f)
       (prompt-text! cx "Goto line: " "goto-line" "")])))
(bind-key "M-g g" "goto-line")
(bind-key "M-g M-g" "goto-line")

;; The rest are written here.

(define-command "undo" "editing"
  "Undo your latest change in this buffer."
  "a C-/"
  (lambda (cx) (undo! cx)))
(bind-key "C-/" "undo")
(bind-key "C-_" "undo")
(bind-key "C-x u" "undo")

(define-command "undo-redo" "editing"
  "Redo the change you last undid in this buffer."
  "a C-/ C-M-_"
  (lambda (cx) (redo! cx)))
(bind-key "C-M-_" "undo-redo")

(define-command "save-buffer" "files"
  "Save the buffer to its file."
  "a C-x C-s"
  (lambda (cx) (save! cx)))
(bind-key "C-x C-s" "save-buffer")

(define-command "save-buffer-anyway" "files"
  "Save the buffer to its file even if the file has changed on disk."
  "a C-x M-s"
  (lambda (cx) (save-anyway! cx)))
(bind-key "C-x M-s" "save-buffer-anyway")

;; A path ending in / names a directory: the file there has the name of the buffer's
;; file, or of the buffer if it has none.
(define (%file-to-write cx answer)
  (define path (buffer-path cx))
  (cond
    [(not (ends-with? answer "/")) answer]
    [path (string-append answer (last (split-many path "/")))]
    [else (string-append answer (buffer-name cx))]))

;; The command runs up to three times: to ask for the path, to write there, and, when
;; there is a file there already, to ask about replacing it and act on the answer. The
;; argument is then that file's path, and with the answer also the buffer asked about.
(define-command "write-file" "files"
  "Write the buffer to another file, which it visits from then on."
  "C-x C-w C-g"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define about (command-data cx))
    (define asked (not (null? about)))
    (cond
      [(and asked answer)
       (cond
         [(not (equal? answer "yes")) (message! cx "Not written")]
         [(equal? (buffer-name cx) (cadr about)) (write-file-anyway! cx (car about))]
         [else (message! cx "Not written: this is not the buffer that was asked about")])]
      [asked
       (prompt-with-data!
        cx (string-append "File " (car about) " exists; overwrite? ") "write-file"
        (list "no" "yes") (list (car about) (buffer-name cx)))
       ;; So that RET alone never writes over a file.
       (set-history-order! cx #f)]
      [answer (write-file! cx (%file-to-write cx answer) "write-file")]
      [else (prompt-file! cx "Write file: " "write-file" (default-directory cx))])))
(bind-key "C-x C-w" "write-file")

(define-command "recover-this-file" "files"
  "Put back the unsaved changes an earlier run of the server kept for this file."
  "C-x M-r"
  (lambda (cx) (recover! cx)))
(bind-key "C-x M-r" "recover-this-file")

(define-command "revert-buffer" "files"
  "Read the buffer's file again, in place of its text. With unsaved changes it asks first, unless given an argument. Undo brings back what there was."
  "C-x x g"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define data (command-data cx))
    (define id (buffer-id cx (buffer-name cx)))
    (cond
      [answer
       (cond
         [(not (equal? answer "yes")) #f]
         ;; Another may have changed it, or it is another buffer by now.
         [(equal? data (list (to-string id) (to-string (buffer-version cx id))))
          (revert! cx)]
         [else (message! cx "The buffer changed since the question; revert it again")])]
      [(not (buffer-file cx id)) (message! cx "This buffer visits no file")]
      [(and (buffer-modified? cx id) (not (prefix-argument cx)))
       (prompt-with-data!
        cx
        (string-append "Discard the changes to " (buffer-name cx) "? ")
        "revert-buffer"
        ;; Refusing comes first, so that RET alone loses nothing.
        (list "no" "yes")
        (list (to-string id) (to-string (buffer-version cx id))))
       (set-history-order! cx #f)]
      [else (revert! cx)])))
(bind-key "C-x x g" "revert-buffer")

(define-command "reload-view" "files"
  "Read this buffer again: run the reload command of its major mode, such as the directory listing's, or else read its file again. A file with unsaved changes is left as it is; revert-buffer asks before discarding them."
  "M-x r e l o a d - v i e w RET"
  (lambda (cx)
    (define id (buffer-id cx (buffer-name cx)))
    (define command (hash-try-get %reloads (or (major-mode cx) "")))
    (cond
      [command (run-command! cx command)]
      [(not (buffer-file cx id)) (message! cx "Nothing to reload here")]
      [(buffer-modified? cx id)
       (message! cx (string-append (buffer-name cx) " has unsaved changes; revert-buffer (C-x x g) asks before discarding them"))]
      [else (revert-buffer-by-id! cx id)])))

;; A command can only run in the buffer the window shows, so reload-all-views shows
;; each view in turn, and the command %reload-step reloads it and shows the next. What
;; is left to show, the buffer to come back to, and the counts for the message.
(define %reload-queue (list))
(define %reload-origin #f)
(define %reload-views 0)
(define %reload-files 0)
(define %reload-skipped 0)

(define (%reload-count n one many)
  (string-append (number->string n) " " (if (equal? n 1) one many)))

(define (%reload-message cx)
  (define done
    (append (if (> %reload-views 0) (list (%reload-count %reload-views "view" "views")) (list))
            (if (> %reload-files 0) (list (%reload-count %reload-files "file" "files")) (list))))
  (define reloaded
    (if (null? done) "Nothing to reload" (string-append "Reloaded " (string-join done " and "))))
  (message! cx
            (if (> %reload-skipped 0)
                (string-append reloaded "; "
                               (%reload-count %reload-skipped "file has" "files have")
                               " unsaved changes")
                reloaded)))

;; Runs the reload command of the buffer the window shows, if it still has one.
(define (%reload-here! cx)
  (define command (hash-try-get %reloads (or (major-mode cx) "")))
  (define procedure (and command (hash-try-get %commands command)))
  (when procedure
    (procedure cx)
    (set! %reload-views (+ %reload-views 1))))

(define-command "%reload-step" "prompts"
  "Reload the buffer shown, then show the next one reload-all-views has left, or the one it began in."
  "M-x % r e l o a d - s t e p RET"
  (lambda (cx)
    (when (and (pair? %reload-queue) (equal? (car %reload-queue) (buffer-name cx)))
      (%reload-here! cx))
    (when (pair? %reload-queue) (set! %reload-queue (cdr %reload-queue)))
    (cond
      [(pair? %reload-queue)
       (display-buffer cx (car %reload-queue))
       (run-command! cx "%reload-step")]
      [else
       (when (and %reload-origin (buffer-id cx %reload-origin)) (display-buffer cx %reload-origin))
       (%reload-message cx)])))

(define-command "reload-all-views" "files"
  "Read every buffer again, as reload-view does, without asking: a file with unsaved changes is left as it is, and counted. The window shows each view in turn, then comes back."
  "C-x x G"
  (lambda (cx)
    (set! %reload-queue (list))
    (set! %reload-origin (buffer-name cx))
    (set! %reload-views 0)
    (set! %reload-files 0)
    (set! %reload-skipped 0)
    (for-each
     (lambda (name)
       (define id (buffer-id cx name))
       (define command (hash-try-get %reloads (or (buffer-major-mode cx id) "")))
       (cond
         [(and command (hash-try-get %commands command))
          (if (equal? name %reload-origin)
              (%reload-here! cx)
              (set! %reload-queue (append %reload-queue (list name))))]
         [(not (buffer-file cx id)) #f]
         [(buffer-modified? cx id) (set! %reload-skipped (+ %reload-skipped 1))]
         [else (revert-buffer-by-id! cx id) (set! %reload-files (+ %reload-files 1))]))
     (buffer-names cx))
    (cond
      [(pair? %reload-queue)
       (display-buffer cx (car %reload-queue))
       (run-command! cx "%reload-step")]
      [else (%reload-message cx)])))
(bind-key "C-x x G" "reload-all-views")

(define-command "discard-recovery-data" "files"
  "Remove the unsaved changes an earlier run of the server kept for this file."
  "C-x M-k"
  (lambda (cx) (discard-recovery! cx)))
(bind-key "C-x M-k" "discard-recovery-data")

(display-rule! "messages" (list "name" "*messages*") (list "popup-bottom") #f #t)

(define-command "view-echo-area-messages" "buffers"
  "Show the messages buffer, which keeps what the message area has said."
  "C-h e"
  (lambda (cx) (display-buffer cx "*messages*")))
(bind-key "C-h e" "view-echo-area-messages")

;; Shows the buffer that many places after this one in the list of buffers, which
;; is in the order they were opened and wraps around.
(define (%show-neighbouring-buffer cx step)
  (define names (buffer-names cx))
  (define here (buffer-name cx))
  (define (place rest at)
    (if (equal? (car rest) here) at (place (cdr rest) (+ at 1))))
  (if (member here names)
      (let ([there (+ (place names 0) step (length names))])
        (display-buffer cx (list-ref names (modulo there (length names)))))
      ;; A prompt's input is none of them.
      (message! cx "A prompt has no neighbouring buffer")))

(define-command "next-buffer" "buffers"
  "Show the buffer opened after this one, or the first after the last."
  "C-x <right>"
  (lambda (cx) (%show-neighbouring-buffer cx 1)))
(bind-key "C-x <right>" "next-buffer")

(define-command "previous-buffer" "buffers"
  "Show the buffer opened before this one, or the last before the first."
  "C-x <left>"
  (lambda (cx) (%show-neighbouring-buffer cx -1)))
(bind-key "C-x <left>" "previous-buffer")

(define-command "alternate-buffer" "buffers"
  "Show the buffer this window showed before, with a file or not. Run again, it goes back."
  "C-^"
  (lambda (cx) (show-previous-buffer! cx)))
(bind-key "C-^" "alternate-buffer")

;; Commands that ask something run again with the answer.

;; How many of the commands chosen lately M-x offers first.
(define %recent-count 20)

(define (%without name names)
  (filter (lambda (other) (not (equal? other name))) names))

(define (%first-of names count)
  (if (or (null? names) (= count 0))
      '()
      (cons (car names) (%first-of (cdr names) (- count 1)))))

(define (%indented text)
  (string-append "  " (string-join (split-many text "\n") "\n  ")))

;; A command with its category and description, shown as a command with the first of its
;; keys.
(define (%annotated cx command)
  (define name (car command))
  (define keys (command-keys cx name))
  (define about (command-documentation cx name))
  (define note
    (if about
        (string-append (list-ref about 1) ": " (car (cdr command)))
        (car (cdr command))))
  (list name note "command" (if (null? keys) "" (car keys))))

;; Whether a command is of a way of editing that is off. Its switch is not.
(define (%off? cx command)
  (and (not (setting 'evil))
       (equal? (command-category cx (car command)) "evil")
       (not (equal? (car command) "evil-mode"))))

;; A place typed as ssh:user@host, remote:NAME or a file prompt's /ssh:user@host: opened as
;; the remote name it stands for (remote-target), or why not said; then #t. #f for other text,
;; which is a name of its own. A login that wants a key file asks for it (remote.scm).
(define (%open-place-typed! cx text)
  (define place
    (with-handler (lambda (failure)
                    (message! cx (if (error-object? failure) (error-object-message failure) (to-string failure)))
                    #t)
                  (remote-target text)))
  (when (string? place)
    ;; Each machine has a workspace of its own, which what is opened there opens in.
    (let ([machine (remote-machine place)])
      (when machine (%workspace-for! cx (cadr machine) (car machine))))
    (open-file! cx place))
  (if place #t #f))

;; Goes to the workspace whose directory is root, or makes one of a name for it, once the
;; command ends: what the command opens is opened there. #t when one was made.
(define (%workspace-for! cx name root)
  (define found
    (filter (lambda (space) (equal? (workspace-directory cx space) root))
            (workspace-names cx)))
  (cond
    [(null? found) (new-workspace! cx name root) #t]
    [(equal? (car found) (workspace-name cx)) #f]
    [else (switch-workspace! cx (car found)) #f]))

;; The hosts kept by name, as M-x and other prompts offer them: remote:NAME.
(define (%remote-candidates)
  (map (lambda (host)
         (list (string-append "remote:" (list-ref host 1))
               (string-append "connect over " (list-ref host 2) " to "
                              (if (equal? (list-ref host 3) "") "" (string-append (list-ref host 3) "@"))
                              (list-ref host 4))
               "directory"))
       (filter (lambda (host) (not (equal? (list-ref host 1) ""))) (remote-saved-hosts))))

;; The commands there are, those chosen lately first, and those of what is off last,
;; so that what is typed finds them after the others.
(define (%command-menu cx)
  (define commands (command-list cx))
  (define chosen
    (%first-of (%past-answers "execute-extended-command") %recent-count))
  (define recent
    (filter (lambda (found) found)
            (map (lambda (name) (assoc name commands)) chosen)))
  (define rest
    (filter (lambda (command) (not (member (car command) chosen))) commands))
  (define on (filter (lambda (command) (not (%off? cx command))) rest))
  (define off (filter (lambda (command) (%off? cx command)) rest))
  (append (map (lambda (command) (%annotated cx command)) (append recent on off))
          (%remote-candidates)))

(define-command "execute-extended-command" "commands"
  "Run a command chosen by name, from a list that shows each one's key, category and description, with those chosen lately first and, while Evil is off, its commands last; or connect to a machine typed as ssh:user@host[:port] or chosen as remote:NAME."
  "M-x"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [(not chosen)
       ;; ssh:user@host typed answers too, though nothing listed matches it.
       (prompt! cx "M-x " "execute-extended-command" (%command-menu cx))]
      [(%open-place-typed! cx chosen) #t]
      [(assoc chosen (command-list cx)) (run-command! cx chosen)]
      [else (message! cx "No match")])))
(bind-key "M-x" "execute-extended-command")

;; What the key hints call the prefixes: a key bound to a name after a + runs
;; nothing. Those of Evil and of the start screen are named where they are bound.
(for-each
 (lambda (named) (bind-key (car named) (cadr named)))
 (list (list "C-c" "+tools") (list "C-c @" "+folding") (list "C-c a" "+agent")
       (list "C-c b" "+board") (list "C-c c" "+code") (list "C-c d" "+debug")
       (list "C-c n" "+notes") (list "C-c t" "+test") (list "C-h" "+help") (list "C-x" "+files and windows")
       (list "C-x 4" "+other window") (list "C-x C-k" "+macros") (list "C-x c" "+cursors")
       (list "C-x p" "+project") (list "C-x r" "+registers, rectangles")
       (list "C-x t" "+workspaces") (list "C-x v" "+version control")
       (list "C-x w" "+tabs and popups") (list "C-x x" "+buffer") (list "M-g" "+go to")
       (list "M-s" "+search") (list "M-s a" "+select around")
       (list "M-s i" "+select inside")))

;; Evaluating Scheme as the editor runs (docs/features/configuration.md).

(define-command "eval-expression" "scheme"
  "Evaluate Scheme typed in a prompt, and show its value. The code may use cx to work on the buffer. What you evaluated before is listed, the latest first."
  "M-: 7 RET"
  (lambda (cx)
    (define code (prompt-answer cx))
    (cond
      [code (evaluate! cx code)]
      [else
       (prompt! cx "Eval: " "eval-expression" (prompt-history "eval-expression"))
       (%prompt-suggest! cx)])))
(bind-key "M-:" "eval-expression")

(define-command "eval-buffer" "scheme"
  "Evaluate the whole buffer as Scheme, such as the init file after changing it."
  "C-c C-b"
  (lambda (cx)
    (evaluate! cx (buffer-substring cx 0 (buffer-size cx)))))
(bind-key "C-c C-b" "eval-buffer")

(define-command "eval-region" "scheme"
  "Evaluate the selected text as Scheme."
  "7 C-x h C-c C-r"
  (lambda (cx)
    (define range (list-ref (selections cx) (primary-selection cx)))
    (define anchor (car range))
    (define head (car (cdr range)))
    (if (= anchor head)
        (message! cx "Nothing is selected")
        (evaluate! cx (buffer-substring cx (min anchor head) (max anchor head))))))
(bind-key "C-c C-r" "eval-region")

;; How far apart each buffer's indent guides were as they were turned off.
(define %guides-put-away (hash))

(define-command "toggle-indent-guides" "editing"
  "Draw lines through this buffer's indentation, or stop. They come back as far apart as they were, else as the setting indent-guides says, else one step of indentation apart."
  "M-x t o g g l e - i n d e n t - g u i d e s RET"
  (lambda (cx)
    (define name (buffer-name cx))
    (define shown (buffer-setting cx 'indent-guides))
    (define before (hash-try-get %guides-put-away name))
    ;; One step of the buffer's indentation, in columns: a tab takes eight.
    (define unit (buffer-setting cx 'indent-unit))
    (define step (if (starts-with? unit "\t")
                     (buffer-setting cx 'tab-width)
                     (max 1 (min 16 (string-length unit)))))
    (define wanted
      (cond
        [(> shown 0) 0]
        [before before]
        [(> (setting "indent-guides") 0) (setting "indent-guides")]
        [else step]))
    (when (> shown 0)
      (set! %guides-put-away (hash-insert %guides-put-away name shown)))
    (set-setting-for! (list 'buffer name) 'indent-guides wanted)
    (message! cx (if (= wanted 0)
                     "Indent guides off"
                     (string-append "Indent guides every " (number->string wanted) " columns")))))

;; Markdown drawn as it reads, in the buffer: the server computes it (see markdown-live).
(define-command "markdown-live-toggle" "editing"
  "Draw this Markdown buffer as it reads, with its marks hidden except on the lines being edited, or as it is written. The setting markdown-live says which for every buffer in markdown-mode."
  "M-x m a r k d o w n - l i v e - t o g g l e RET"
  (lambda (cx)
    (define on (not (equal? (buffer-setting cx 'markdown-live) #t)))
    (set-setting-for! (list 'buffer (buffer-name cx)) 'markdown-live on)
    (message! cx (if on "Markdown drawn as it reads" "Markdown drawn as it is written"))))

(define-command "toggle-relative-line-numbers" "editing"
  "Number the lines from the cursor's, or from the top of the buffer again, in every buffer. Turns the numbers on when they are off. A mode that hides them, such as a version control list, still does."
  "M-x t o g g l e - r e l a t i v e - l i n e - n u m b e r s RET"
  (lambda (cx)
    (define now (setting "line-numbers"))
    (define relative (or (equal? now "relative") (equal? now 'relative)))
    (set-setting! 'line-numbers (if relative "absolute" "relative"))
    (message! cx (if relative "Line numbers from the top" "Line numbers relative to the cursor"))))

;; Showing text larger or smaller. Each step is a tenth.
(define %text-scale-limit 10)

(define (%scale-text! cx to)
  (define step (max (- %text-scale-limit) (min %text-scale-limit to)))
  (set-setting! "text-scale" step)
  (message! cx (if (= step 0)
                   "Text size as set"
                   (string-append "Text scale " (if (> step 0) "+" "") (number->string step)))))

(define-command "text-scale-increase" "appearance"
  "Show text a step larger, in every window of this server."
  "C-x C-="
  (lambda (cx) (%scale-text! cx (+ (setting "text-scale") 1))))
(bind-key "C-x C-=" "text-scale-increase")
(bind-key "C-x C-+" "text-scale-increase")

(define-command "text-scale-decrease" "appearance"
  "Show text a step smaller, in every window of this server."
  "C-x C--"
  (lambda (cx) (%scale-text! cx (- (setting "text-scale") 1))))
(bind-key "C-x C--" "text-scale-decrease")

(define-command "text-scale-reset" "appearance"
  "Show text at the size set."
  "C-x C-0"
  (lambda (cx) (%scale-text! cx 0)))
(bind-key "C-x C-0" "text-scale-reset")

;; A buffer's name beside whether it has unsaved changes and the file it is of.
(define (%buffer-annotated cx name)
  (define id (buffer-id cx name))
  ;; A surface (*browser*, *processes*) has no buffer id and no file.
  (define file (and id (buffer-file cx id)))
  (list name
        (string-append (if (and file (buffer-modified? cx id)) "● " "") (if file file ""))
        "buffer"))

(define (%ask-buffer cx label command)
  (define here (buffer-name cx))
  ;; With several workspaces, those of this one are listed apart from the rest.
  (define space (and (not (null? (cdr (workspace-names cx)))) (workspace-name cx)))
  (define members (if space (workspace-buffers cx space) (list)))
  (define others (filter (lambda (name) (not (equal? name here))) (buffer-names cx)))
  (define (member? name) (member name members))
  ;; The others first, so that RET alone goes to another buffer: of them those of the
  ;; workspace, whose heading is then the first.
  (prompt! cx label command
           (map (lambda (name)
                  (define entry (%buffer-annotated cx name))
                  (if space
                      (append entry
                              (list "" "" ""
                                    (if (member name members) space "Other buffers")))
                      entry))
                (append (filter member? others)
                        (filter (lambda (name) (not (member? name))) others)
                        (list here)))))

(define-command "switch-to-buffer" "buffers"
  "Show a buffer chosen by name."
  "C-x b RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (display-buffer cx chosen)
        (%ask-buffer cx "Switch to buffer: " "switch-to-buffer"))))
(bind-key "C-x b" "switch-to-buffer")

;; Windows (docs/features/windows.md).

(define-command "split-window-below" "windows"
  "Split the window in two, one above the other."
  "C-x 2"
  (lambda (cx) (split-window! cx "below")))
(bind-key "C-x 2" "split-window-below")

(define-command "split-window-right" "windows"
  "Split the window in two, side by side."
  "C-x 3"
  (lambda (cx) (split-window! cx "right")))
(bind-key "C-x 3" "split-window-right")

(define-command "other-window" "windows"
  "Move the keyboard to the next window, or as many windows on as the argument says."
  "C-x 3 C-x o"
  (lambda (cx) (other-window! cx (or (prefix-argument cx) 1))))
(bind-key "C-x o" "other-window")

(define-command "other-window-backward" "windows"
  "Move the keyboard to the window before this one, or as many windows back as the argument says."
  "C-x 3 C-x O"
  (lambda (cx) (other-window! cx (- 0 (or (prefix-argument cx) 1)))))
(bind-key "C-x O" "other-window-backward")

(define-command "enlarge-window" "windows"
  "Make this window a line taller, or as many lines as the argument says; shorter if it is negative."
  "C-x 2 C-x ^"
  (lambda (cx) (resize-window! cx "below" (or (prefix-argument cx) 1))))
(bind-key "C-x ^" "enlarge-window")

(define-command "enlarge-window-horizontally" "windows"
  "Make this window wider by a percent of the width it shares, or as many as the argument says."
  "C-x 3 C-x }"
  (lambda (cx) (resize-window! cx "right" (or (prefix-argument cx) 1))))
(bind-key "C-x }" "enlarge-window-horizontally")

(define-command "shrink-window-horizontally" "windows"
  "Make this window narrower by a percent of the width it shares, or as many as the argument says."
  "C-x 3 C-x {"
  (lambda (cx) (resize-window! cx "right" (- 0 (or (prefix-argument cx) 1)))))
(bind-key "C-x {" "shrink-window-horizontally")

(define-command "shrink-window" "windows"
  "Make this window a line shorter, or as many lines as the argument says; taller if it is negative."
  "M-x s h r i n k - w i n d o w RET"
  (lambda (cx) (resize-window! cx "below" (- 0 (or (prefix-argument cx) 1)))))

(define-command "set-window-width" "windows"
  "Give this window a width in columns of text: as the argument says, or ask for it."
  "M-x s e t - w i n d o w - w i d t h RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define number
      (cond
        [answer (string->number (trim answer))]
        [(plain-prefix-argument? cx) #f]
        [else (prefix-argument cx)]))
    (cond
      [(and number (integer? number) (exact? number) (> number 0)) (set-window-width! cx number)]
      [else
       (if answer (message! cx "Please enter a whole number above zero") #f)
       (prompt-text! cx "Columns of text: " "set-window-width" "")])))

(define-command "maximize-window" "windows"
  "Give this window all the room it can have, in height and width."
  "M-x m a x i m i z e - w i n d o w RET"
  (lambda (cx) (maximize-window! cx "both")))

(define-command "maximize-window-horizontally" "windows"
  "Make this window as wide as it can be."
  "M-x m a x i m i z e - w i n d o w - h o r i z o n t a l l y RET"
  (lambda (cx) (maximize-window! cx "right")))

(define-command "maximize-window-vertically" "windows"
  "Make this window as tall as it can be."
  "M-x m a x i m i z e - w i n d o w - v e r t i c a l l y RET"
  (lambda (cx) (maximize-window! cx "below")))

(define-command "minimize-window" "windows"
  "Leave this window the least room, in height and width."
  "M-x m i n i m i z e - w i n d o w RET"
  (lambda (cx) (minimize-window! cx "both")))

(define-command "minimize-window-horizontally" "windows"
  "Make this window as narrow as it can be."
  "M-x m i n i m i z e - w i n d o w - h o r i z o n t a l l y RET"
  (lambda (cx) (minimize-window! cx "right")))

(define-command "minimize-window-vertically" "windows"
  "Make this window as short as it can be."
  "M-x m i n i m i z e - w i n d o w - v e r t i c a l l y RET"
  (lambda (cx) (minimize-window! cx "below")))

(define-command "balance-windows" "windows"
  "Give every window the room its split was made with again."
  "C-x 3 C-x +"
  (lambda (cx) (balance-windows! cx)))
(bind-key "C-x +" "balance-windows")

(define-command "delete-window" "windows"
  "Close this window, giving its room to its neighbour."
  "C-x 3 C-x 0"
  (lambda (cx) (delete-window! cx)))
(bind-key "C-x 0" "delete-window")

(define-command "delete-other-windows" "windows"
  "Close every window but this one."
  "C-x 1"
  (lambda (cx) (delete-other-windows! cx)))
(bind-key "C-x 1" "delete-other-windows")

(define-command "quit-window" "windows"
  "Put away what this window shows: close a window made for it, or show what it showed before."
  "C-x 3 C-x 4 q"
  (lambda (cx) (quit-window! cx)))
(bind-key "C-x 4 q" "quit-window")

(define-command "load-theme" "style"
  "Draw with a theme chosen from those there are, shown as you move through them. With C-u, only for the system appearance the theme is made for."
  "M-x l o a d - t h e m e RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [(not chosen)
       (prompt! cx "Theme: " "load-theme"
                (map (lambda (name) (list name (car (hash-ref %themes name))))
                     (theme-names)))
       (preview-themes! cx)]
      [else
       (define look (car (hash-ref %themes chosen)))
       (when (or (not (prefix-argument cx)) (equal? look "light"))
         (set-setting! 'theme-light chosen))
       (when (or (not (prefix-argument cx)) (equal? look "dark"))
         (set-setting! 'theme-dark chosen))])))

(define-command "toggle-popup" "windows"
  "Put the popup away, or bring back the one up last. Its buffer is kept."
  "C-x w p"
  (lambda (cx) (toggle-popup! cx)))
(bind-key "C-x w p" "toggle-popup")

(define-command "next-popup" "windows"
  "Bring up the next of the buffers that have been popups."
  "C-x w n"
  (lambda (cx) (next-popup! cx)))
(bind-key "C-x w n" "next-popup")

(define-command "popup-window" "windows"
  "Make this window a floating popup, or float the popup it is. A panel or window leaves its place until it is docked."
  "C-x 2 C-x w u"
  (lambda (cx) (popup-window! cx)))
(bind-key "C-x w u" "popup-window")

(define-command "dock-popup" "windows"
  "Put the popup back where its window was popped up from. One that was always a popup becomes a panel."
  "C-x 2 C-x w u C-x w d"
  (lambda (cx) (dock-popup! cx)))
(bind-key "C-x w d" "dock-popup")

(define (%popup-to name place where key)
  (define-command name "windows" (string-append "Have the popup come up " where ", or with no popup up, move this window there, beside the whole of the others.")
    (string-append "C-x 2 C-x w u " key)
    (lambda (cx) (move-popup! cx place)))
  (bind-key key name))

(%popup-to "popup-to-left" "left" "at the left edge" "C-x w H")
(%popup-to "popup-to-bottom" "bottom" "at the bottom" "C-x w J")
(%popup-to "popup-to-top" "top" "at the top" "C-x w K")
(%popup-to "popup-to-right" "right" "at the right edge" "C-x w L")

(define-command "tab-next" "tabs"
  "Show the buffer of the next tab of this window, going round at the end."
  "C-<next>"
  (lambda (cx) (select-tab! cx (or (prefix-argument cx) 1))))
(bind-key "C-<next>" "tab-next")
(bind-key "C-x w <right>" "tab-next")

(define-command "tab-previous" "tabs"
  "Show the buffer of the tab before this one, going round at the start."
  "C-<prior>"
  (lambda (cx) (select-tab! cx (- 0 (or (prefix-argument cx) 1)))))
(bind-key "C-<prior>" "tab-previous")
(bind-key "C-x w <left>" "tab-previous")

(define-command "tab-move-right" "tabs"
  "Move the tab shown to the right."
  "C-x w f"
  (lambda (cx) (move-tab! cx (or (prefix-argument cx) 1))))
(bind-key "C-x w f" "tab-move-right")

(define-command "tab-move-left" "tabs"
  "Move the tab shown to the left."
  "C-x w b"
  (lambda (cx) (move-tab! cx (- 0 (or (prefix-argument cx) 1)))))
(bind-key "C-x w b" "tab-move-left")

(define-command "tab-close" "tabs"
  "Take the tab shown off the line, and show its neighbour. The buffer stays open."
  "C-x w k"
  (lambda (cx) (close-tab! cx)))
(bind-key "C-x w k" "tab-close")

(define-command "tab-move-to-other-window" "tabs"
  "Move the tab shown to the next window, and go there with it."
  "C-x w o"
  (lambda (cx) (move-tab-to-other-window! cx)))
(bind-key "C-x w o" "tab-move-to-other-window")

(define-command "tab-keep" "tabs"
  "Make a preview tab one that stays."
  "C-x w RET"
  (lambda (cx) (keep-tab! cx)))
(bind-key "C-x w RET" "tab-keep")

(define-command "toggle-tab-line" "tabs"
  "Hide the line of tabs of every window, or show it again. The setting tab-line says which as Vyne starts."
  "M-x t o g g l e - t a b - l i n e RET"
  (lambda (cx)
    (define shown (setting "tab-line"))
    (set-setting! 'tab-line (not shown))
    (message! cx (if shown "Tab line off" "Tab line on"))))

(define-command "switch-to-buffer-other-window" "windows"
  "Show a buffer chosen by name in another window, and move the keyboard there."
  "C-x 4 b RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [chosen (use-other-window! cx)
              (display-buffer cx chosen)]
      [else (%ask-buffer cx "Switch to buffer in other window: "
                         "switch-to-buffer-other-window")])))
(bind-key "C-x 4 b" "switch-to-buffer-other-window")

(define-command "find-file-other-window" "windows"
  "Show a file chosen by its path in another window, and move the keyboard there."
  "C-x 4 C-f C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [chosen (use-other-window! cx)
              (%dired-wanted? cx)
              (open-file! cx chosen)]
      [else (prompt-file! cx "Find file in other window: " "find-file-other-window"
                          (default-directory cx))])))
(bind-key "C-x 4 C-f" "find-file-other-window")
(bind-key "C-x 4 f" "find-file-other-window")

;; Killing buffers and saving several (docs/features/buffers.md). A question keeps
;; the numbers of the buffers it is about, since another user may meanwhile kill one
;; and open another of the same name.

(define (%kill-buffer cx id)
  (if (and (buffer-file cx id) (buffer-modified? cx id))
      (begin
        (prompt-with-data!
         cx
         (string-append "Buffer " (buffer-name-of cx id) " modified; kill anyway? ")
         "kill-buffer"
         ;; Refusing comes first, so that RET alone loses nothing.
         (list "no" "yes" "save and then kill")
         (list (to-string id) (to-string (buffer-version cx id))))
        (set-history-order! cx #f))
      (kill-buffer! cx id)))

(define (%kill-answered cx answer id version)
  (cond
    [(not (buffer-name-of cx id)) (message! cx "That buffer has already been killed")]
    [(equal? answer "yes") (discard-buffer! cx id version)]
    [(equal? answer "save and then kill")
     (save-buffer-by-id! cx id)
     (kill-buffer! cx id)]
    [else #f]))

(define-command "kill-buffer" "buffers"
  "Close a buffer chosen by name, the current one by default, asking before unsaved changes are lost."
  "C-x k RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (define data (command-data cx))
    (define here (buffer-name cx))
    (cond
      [(not chosen)
       ;; The current one first, so that RET alone kills it.
       (prompt! cx (string-append "Kill buffer (default " here "): ") "kill-buffer"
                (cons here (filter (lambda (name) (not (equal? name here))) (buffer-names cx))))]
      [(not (null? data))
       (%kill-answered cx chosen (string->number (car data)) (string->number (cadr data)))]
      [(buffer-id cx chosen) (%kill-buffer cx (buffer-id cx chosen))]
      [else (message! cx (string-append "No buffer named " chosen))])))
(bind-key "C-x k" "kill-buffer")

;; Those of the buffers that have a file and changes to save.
(define (%unsaved cx ids)
  (filter (lambda (id) (and (buffer-file cx id) (buffer-modified? cx id))) ids))

;; Asks about the first of these, if there is one.
(define (%ask-to-save cx ids)
  (if (null? ids)
      #f
      (prompt-with-data!
       cx
       (string-append "Save file " (buffer-file cx (car ids)) "? ")
       "save-some-buffers"
       (list (list "y" "save it")
             (list "n" "leave it")
             (list "!" "save it and all the rest")
             (list "." "save it and stop")
             (list "q" "stop")
             (list "v" "show it and ask again"))
       (map to-string ids))))

;; The first of the buffers asked about is the one the answer is for.
(define (%save-answered cx answer ids)
  (define asked (%unsaved cx (list (car ids))))
  (define rest (%unsaved cx (cdr ids)))
  (define (save id) (save-buffer-by-id! cx id))
  (cond
    [(equal? answer "y") (for-each save asked) (%ask-to-save cx rest)]
    [(equal? answer "n") (%ask-to-save cx rest)]
    [(equal? answer "!") (for-each save (append asked rest))]
    [(equal? answer ".") (for-each save asked)]
    [(equal? answer "v")
     (for-each (lambda (id) (display-buffer cx (buffer-name-of cx id))) asked)
     (%ask-to-save cx (append asked rest))]
    [else #f]))

(define-command "save-some-buffers" "files"
  "Save buffers that have files and unsaved changes, asking about each."
  "a C-x s y RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (define data (command-data cx))
    (if (and chosen (not (null? data)))
        (%save-answered cx chosen (map string->number data))
        (let ([waiting (%unsaved cx (map (lambda (name) (buffer-id cx name)) (buffer-names cx)))])
          (if (null? waiting)
              (message! cx "(No files need saving)")
              (%ask-to-save cx waiting))))))
(bind-key "C-x s" "save-some-buffers")

(define-command "find-file" "files"
  "Show a file chosen by its path, creating it when first saved if it is not there; ssh:user@host and remote:NAME typed after the directory open the home there."
  "C-x C-f C-g"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (cond
      [chosen (%dired-wanted? cx)
              (%leave-explorer! cx)
              (unless (%open-place-typed! cx chosen) (open-file! cx chosen))]
      [else (prompt-file! cx "Find file: " "find-file" (default-directory cx))])))
(bind-key "C-x C-f" "find-file")

;; The keys of a prompt. Choosing runs Rust helpers, so that it never waits. Whoever
;; defines one of them again has prompt-candidates and accept-candidate! to do it with.
(define (%in-prompt name description example)
  (define-helper-command name name "prompts" description example #f))

(%in-prompt "minibuffer-accept"
  "Answer the prompt with the selected candidate, or the input if none is; on a directory, go into it."
  "C-x b RET")
(bind-key-in "minibuffer" "RET" "minibuffer-accept")

(%in-prompt "minibuffer-accept-input"
  "Answer the prompt with the input as it is, whatever is selected."
  "C-x C-f x M-RET")
(bind-key-in "minibuffer" "M-RET" "minibuffer-accept-input")

(%in-prompt "minibuffer-backward-delete"
  "Delete the character before the cursor. In a prompt for a file, right after a /, delete the whole name before it."
  "C-x C-f DEL")
(bind-key-in "minibuffer" "DEL" "minibuffer-backward-delete")

(%in-prompt "minibuffer-next-candidate"
  "Select the next candidate."
  "C-x b C-n C-g")
(bind-key-in "minibuffer" "C-n" "minibuffer-next-candidate")
(bind-key-in "minibuffer" "<down>" "minibuffer-next-candidate")

(%in-prompt "minibuffer-previous-candidate"
  "Select the previous candidate."
  "C-x b C-p C-g")
(bind-key-in "minibuffer" "C-p" "minibuffer-previous-candidate")
(bind-key-in "minibuffer" "<up>" "minibuffer-previous-candidate")

;; What had been typed to each command's prompt before an earlier answer took its place.
(define %typed (hash))

(define (%place past text)
  (let loop ([past past] [at 0])
    (cond [(null? past) -1]
          [(equal? (car past) text) at]
          [else (loop (cdr past) (+ at 1))])))

;; Puts in the input the answer that many places older than the one it holds.
(define (%recall! cx older)
  (define name (prompt-command cx))
  (if name
      (let* ([past (%past-answers name)]
             [input (buffer-substring cx 0 (buffer-size cx))]
             [at (%place past input)]
             [to (+ at older)])
        (when (= at -1)
          (set! %typed (hash-insert %typed name input)))
        (cond [(>= to (length past)) (message! cx "No older answer")]
              [(< to -1) (message! cx "No newer answer")]
              [else
               (replace! cx 0 (buffer-size cx)
                         (if (= to -1)
                             (or (hash-try-get %typed name) "")
                             (list-ref past to)))]))
      (message! cx "Not in a prompt")))

(define-command "minibuffer-previous-answer" "prompts"
  "Replace the input with the answer given before it to the same command."
  "M-x b e g i n n i n g - o f - b u f f e r RET M-x M-p C-g"
  (lambda (cx) (%recall! cx 1)))
(bind-key-in "minibuffer" "M-p" "minibuffer-previous-answer")

(define-command "minibuffer-next-answer" "prompts"
  "Replace an earlier answer in the input with the one given after it, or with what had been typed."
  "M-x b e g i n n i n g - o f - b u f f e r RET M-x M-p M-n C-g"
  (lambda (cx) (%recall! cx -1)))
(bind-key-in "minibuffer" "M-n" "minibuffer-next-answer")

(%in-prompt "minibuffer-insert-candidate"
  "Make the input the selected candidate."
  "C-x b TAB C-g")
(bind-key-in "minibuffer" "TAB" "minibuffer-insert-candidate")

;; The next way of matching after one.
(define (%next-style style)
  (let loop ([styles (append (list "words" "prefix" "substring" "regexp" "flex")
                             %matching-style-names
                             (list "words"))])
    (cond
      ;; One that is not there, as after the engine was replaced, goes to the first.
      [(null? (cdr styles)) "words"]
      [(equal? (car styles) style) (car (cdr styles))]
      [else (loop (cdr styles))])))

(define-command "minibuffer-cycle-matching" "prompts"
  "Match the input in the next way: words, prefix, substring, regexp, flex, then each style you define."
  "C-x b C-c C-s C-g"
  (lambda (cx)
    (define style (matching-style cx))
    (cond
      [style (define next (%next-style style))
             (set-matching-style! cx next)
             (message! cx (string-append "Matching: " next))]
      [else (message! cx "Not in a prompt")])))
(bind-key-in "minibuffer" "C-c C-s" "minibuffer-cycle-matching")

(define-command "minibuffer-toggle-history-order" "prompts"
  "List the choices you made before first, latest first, or return to the usual order."
  "C-x b C-c C-o C-g"
  (lambda (cx)
    (cond
      [(prompt-command cx)
       (define on (not (history-order cx)))
       (set-history-order! cx on)
       (message! cx (if on "Order: recently used first" "Order: usual"))]
      [else (message! cx "Not in a prompt")])))
(bind-key-in "minibuffer" "C-c C-o" "minibuffer-toggle-history-order")

(define-command "forget-history" "commands"
  "Forget the answers given to prompts, those saved between runs too."
  "M-x f o r g e t - h i s t o r y RET"
  (lambda (cx)
    (%forget-answers!)
    (%forget-history! cx)
    (message! cx "History forgotten")))

(define-command "history-order-mode" "appearance"
  "Turn on or off listing recently used choices first in every prompt."
  "M-x h i s t o r y - o r d e r - m o d e RET"
  (lambda (cx)
    (define on (not (setting "history-order")))
    (set-setting! "history-order" on)
    (message! cx (if on
                     "Prompts list recently used choices first"
                     "Prompts list choices in their usual order"))))

(display-rule! "candidates" (list "name" "*candidates*")
               (list "popup-bottom") #f #t)

(define-command "minibuffer-export" "prompts"
  "Close the prompt and show the candidates that match in a buffer, one to a line."
  "C-x b C-c C-e"
  (lambda (cx)
    (define offered (prompt-candidates cx))
    (cond
      [offered (set-buffer-text! cx "*candidates*"
                                 (apply string-append
                                        (map (lambda (line) (string-append line "\n"))
                                             offered)))
               (close-prompt! cx)
               (display-buffer cx "*candidates*")]
      [else (message! cx "Not in a prompt")])))
(bind-key-in "minibuffer" "C-c C-e" "minibuffer-export")

;; The mark and the kill ring. The region is what is selected, or else what lies
;; between each cursor and its mark.

(define (%heads cx)
  (map (lambda (selection) (list-ref selection 1)) (selections cx)))

(define (%select-at cx positions)
  (define primary (min (primary-selection cx) (- (length positions) 1)))
  (select! cx (map (lambda (at) (list at at)) positions) primary))

;; The marks and cursors that belong together: all of them if there are as many of
;; one as of the other, and otherwise the primary ones.
(define (%paired cx marks)
  (define heads (%heads cx))
  (define (nth list index) (list-ref list (min index (- (length list) 1))))
  (if (= (length marks) (length heads))
      (map list marks heads)
      (list (list (nth marks (primary-selection cx))
                  (nth heads (primary-selection cx))))))

;; Each pair of positions in order, or #f if there is no region.
(define (%in-order pair)
  (list (apply min pair) (apply max pair)))

(define (%region cx)
  (define chosen (selections cx))
  (cond
    [(not (equal? (filter (lambda (s) (not (= (car s) (cadr s)))) chosen) '()))
     (map %in-order chosen)]
    [(mark cx) (map %in-order (%paired cx (mark cx)))]
    [else #f]))

;; Ranges in order, with those that overlap made one.
(define (%merged ranges)
  (define (join done rest)
    (cond
      [(null? rest) (reverse done)]
      [(and (pair? done) (< (car (car rest)) (cadr (car done))))
       (join (cons (list (car (car done))
                         (max (cadr (car done)) (cadr (car rest))))
                   (cdr done))
             (cdr rest))]
      [else (join (cons (car rest) done) (cdr rest))]))
  (join '() (sort ranges (lambda (a b) (< (car a) (car b))))))

(define (%texts cx ranges)
  (map (lambda (range) (buffer-substring cx (car range) (cadr range))) ranges))

;; Where a position is once the ranges, which do not overlap, are gone.
(define (%after-removing ranges at)
  (define (gone range)
    (max 0 (- (min at (cadr range)) (car range))))
  (- at (apply + (map gone ranges))))

;; Removes the ranges, keeping their text, and leaves cursors with nothing
;; selected. Killing again at once adds to the kill.
(define (%kill cx ranges direction)
  (define merged (%merged ranges))
  (define heads (%heads cx))
  (for-each (lambda (range) (replace! cx (car range) (cadr range) "")) merged)
  (kill! cx (%texts cx merged) (if (last-command-killed? cx) direction "new"))
  (%select-at cx (map (lambda (at) (%after-removing merged at)) heads)))

;; Whether the primary cursor is at the start of its region, so that the region
;; goes before a kill made just now.
(define (%backward? cx)
  (define primary (list-ref (selections cx) (primary-selection cx)))
  (define marks (mark cx))
  (cond
    [(not (= (car primary) (cadr primary))) (< (cadr primary) (car primary))]
    [marks (let ([pair (car (%paired cx marks))])
             (< (cadr pair) (car pair)))]
    [else #f]))

(define (%no-region cx)
  (message! cx "The mark is not set, so there is no region"))

(define-command "set-mark-command" "editing"
  "Mark the places of the cursors, and select from them as you move; again, to stop. After C-u, go back to the mark, and to the one before it each time after."
  "C-SPC C-u C-SPC"
  (lambda (cx)
    (define heads (%heads cx))
    (cond
      [(prefix-argument cx) (pop-mark! cx)]
      [(and (mark-active? cx) (equal? (mark cx) heads))
       (set-mark-active! cx #f)
       (%select-at cx heads)]
      [else
       (push-mark! cx heads)
       (set-mark-active! cx #t)
       (%select-at cx heads)])))
(bind-key "C-SPC" "set-mark-command")
;; What a terminal sends for C-SPC.
(bind-key "C-@" "set-mark-command")

(define-command "exchange-point-and-mark" "editing"
  "Put the cursor where the mark is and the mark where the cursor was, selecting between."
  "C-SPC C-x C-x"
  (lambda (cx)
    (define marks (mark cx))
    (if marks
        (let ([pairs (%paired cx marks)])
          (set-mark! cx (map cadr pairs))
          (set-mark-active! cx #t)
          (select! cx
                   (map (lambda (pair) (list (cadr pair) (car pair))) pairs)
                   (min (primary-selection cx) (- (length pairs) 1))))
        (message! cx "No mark is set in this buffer"))))
(bind-key "C-x C-x" "exchange-point-and-mark")

(define-command "mark-whole-buffer" "editing"
  "Select the whole buffer, with the cursor at its start."
  "C-x h"
  (lambda (cx)
    (push-mark! cx (list (buffer-size cx)))
    (set-mark-active! cx #t)
    (select! cx (list (list (buffer-size cx) 0)) 0)))
(bind-key "C-x h" "mark-whole-buffer")

(define-setting 'kill-region-dwim #t)
(document-setting! 'kill-region-dwim
  "When true, kill-region, on C-w, with no region removes the word before each cursor, as backward-kill-word does, in place of saying the mark is not set.")

(define-command "kill-region" "killing"
  "Remove the region, keeping it to be yanked. With no region, remove the word before each cursor, unless the setting kill-region-dwim is false."
  "C-x h C-w"
  (lambda (cx)
    (define region (%region cx))
    (cond
      [region (%kill cx region (if (%backward? cx) "before" "after"))]
      [(buffer-setting cx 'kill-region-dwim) (%kill-words cx -1)]
      [else (%no-region cx)])))
(bind-key "C-w" "kill-region")

(define-command "kill-ring-save" "killing"
  "Keep a copy of the region to be yanked."
  "C-x h M-w"
  (lambda (cx)
    (define region (%region cx))
    (if region
        (begin
          (copy! cx (%texts cx (%merged region)))
          (set-mark-active! cx #f)
          (%select-at cx (%heads cx)))
        (%no-region cx))))
(bind-key "M-w" "kill-ring-save")

(define (%blank? text)
  (equal? (trim text) ""))

;; Kills the ranges, each a start and an end, going `forward` or back from the
;; cursors; with nothing in any of them, says which end of the text that is.
(define (%kill-toward cx ranges forward)
  (if (equal? (filter (lambda (r) (< (car r) (cadr r))) ranges) '())
      (message! cx (if forward "End of buffer" "Beginning of buffer"))
      (%kill cx ranges (if forward "after" "before"))))

(define-command "kill-line" "killing"
  "Remove the rest of the line, or the line break if only blanks are left before it. With an argument, remove that many lines, or back to the start of a line if it is not positive."
  "a C-a C-k"
  (lambda (cx)
    (define argument (prefix-argument cx))
    (define (to-kill at)
      (define line (line-at cx at))
      (define end (line-end cx line))
      (list at
            (if (and (< (+ line 1) (line-count cx))
                     (%blank? (buffer-substring cx at end)))
                (line-start cx (+ line 1))
                end)))
    ;; From the cursor to where the line that many on starts.
    (define (lines-to-kill at)
      (define target (+ (line-at cx at) argument))
      (define there
        (if (< target (line-count cx))
            (line-start cx (max 0 target))
            (buffer-size cx)))
      (list (min at there) (max at there)))
    (%kill-toward cx
                  (map (if argument lines-to-kill to-kill) (%heads cx))
                  (or (not argument) (> argument 0)))))
(bind-key "C-k" "kill-line")

;; Removes from each cursor over `count` words, back if it is negative.
(define (%kill-words cx count)
  (define step (if (< count 0) previous-word next-word))
  (define (over at left)
    (define further (step cx at))
    (if (or (= left 0) (= further at))
        at
        (over further (- left 1))))
  (%kill-toward cx
                (map (lambda (at)
                       (define to (over at (abs count)))
                       (list (min at to) (max at to)))
                     (%heads cx))
                (>= count 0)))

(define-command "kill-word" "killing"
  "Remove from each cursor to the end of the word after it, or over as many words as the argument says."
  "a C-a M-d"
  (lambda (cx)
    (%kill-words cx (or (prefix-argument cx) 1))))
(bind-key "M-d" "kill-word")

(define-command "backward-kill-word" "killing"
  "Remove from each cursor back to the start of the word before it, or over as many words as the argument says."
  "a M-DEL"
  (lambda (cx)
    (%kill-words cx (- 0 (or (prefix-argument cx) 1)))))
(bind-key "M-DEL" "backward-kill-word")

(%document! "command-reads-clipboard!"
            "killing"
            "name"
            "Have the command of a name wait for the system's clipboard before it runs, where the client reaches one and the setting clipboard is #t: what the clipboard holds becomes the latest kill, unless it is that already. yank does this."
            "(command-reads-clipboard! \"yank\")")

(define (command-reads-clipboard! name)
  (%declare-pasting! name))

(command-reads-clipboard! "yank")

;; Puts a piece at each cursor, in place of what is selected there, marking where each
;; begins, and leaves the cursors after them.
(define (%put-pieces! cx pieces)
  (define (place chosen pieces moved starts ends)
    (if (null? chosen)
        (begin
          (push-mark! cx (reverse starts))
          (set-mark-active! cx #f)
          (%select-at cx (reverse ends)))
        (let* ([from (apply min (car chosen))]
               [to (apply max (car chosen))]
               [size (text-size cx (car pieces))]
               [start (+ from moved)])
          (replace! cx from to (car pieces))
          (place (cdr chosen) (cdr pieces) (+ moved (- size (- to from)))
                 (cons start starts) (cons (+ start size) ends)))))
  (place (selections cx) pieces 0 '() '()))

;; Inserts the kill so many before the latest at every cursor.
(define (%yank-kill cx back)
  (define pieces (kill-ring-ref cx back))
  (cond
    [pieces (%put-pieces! cx pieces) (yanked! cx back)]
    [else (message! cx "The kill ring is empty")]))

(define-setting 'yank-reindent #f)
(document-setting! 'yank-reindent
  "When true, yank reindents what it inserts to fit the code around it, as yank-reindented does, in buffers whose syntax has rules to indent by.")

(define-command "yank" "killing"
  "Insert the latest kill at every cursor, replacing selections, and mark where it begins. With the setting yank-reindent true, the lines are reindented to fit the code around them."
  "a C-a C-k C-y"
  (lambda (cx)
    (%yank-kill cx 0)
    (when (buffer-setting cx 'yank-reindent) (run-command! cx "reindent-yanked"))))
(bind-key "C-y" "yank")

(define-command "yank-reindented" "killing"
  "Insert the latest kill as yank does, and then give its lines the indentation that the syntax gives them there, so that it fits the code around it. The first line is left as it is if text comes before it on its line."
  "M-x y a n k - r e i n d e n t e d RET"
  (lambda (cx)
    (%yank-kill cx 0)
    (run-command! cx "reindent-yanked")))

(define-command "reindent-yanked" "killing"
  "Give the lines of what was just yanked, from the mark to the cursor, the indentation the syntax gives them. Yank-reindented runs it after the yank."
  "M-x r e i n d e n t - y a n k e d RET"
  (lambda (cx)
    (define marks (mark cx))
    (define pairs (if marks (%paired cx marks) (list)))
    ;; The lines wholly made of what was put: one with text before the put keeps its
    ;; own, and one the put ends at the start of has nothing of it.
    (define (lines-of pair)
      (define from (apply min pair))
      (define to (apply max pair))
      (define first (line-at cx from))
      (define last (line-at cx to))
      (define head
        (if (equal? (trim (buffer-substring cx (line-start cx first) from)) "") first (+ first 1)))
      (define tail (if (and (> last first) (= to (line-start cx last))) (- last 1) last))
      (list head tail))
    (define found
      (for-each
       (lambda (lines)
         (when (<= (car lines) (cadr lines))
           (define changes
             (syntax-indentation cx (car lines) (cadr lines) (buffer-setting cx 'indent-unit)))
           (if changes
               (for-each (lambda (change)
                           (replace! cx (car change) (cadr change) (list-ref change 2)))
                         changes)
               (message! cx "This buffer has no syntax to reindent by"))))
       (map lines-of pairs)))
    (if (null? pairs) (message! cx "Nothing was yanked to reindent") found)))

(define-command "yank-pop" "killing"
  "Replace what was just yanked with the kill before it, going round to the latest; after anything else, choose a kill to insert, as yank-from-kill-ring does."
  "a C-a C-k C-y M-y"
  (lambda (cx)
    (define back (last-command-yanked cx))
    (define marks (mark cx))
    (define end (car (%heads cx)))
    (cond
      [(not back)
       (if (prompt-command cx)
           (message! cx "The command before was not a yank")
           (run-command! cx "yank-from-kill-ring"))]
      [(> (length (selections cx)) 1)
       (message! cx "Only one cursor can go through the kills")]
      ;; Only what was yanked is replaced, not what others typed since.
      [(not (and marks
                 (<= (car marks) end)
                 (equal? (buffer-substring cx (car marks) end)
                         (car (kill-ring-ref cx back)))))
       (message! cx "The yanked text has changed")]
      [else
       (let* ([next (modulo (+ back 1) (kill-ring-length cx))]
              [piece (car (kill-ring-ref cx next))]
              [start (car marks)])
         (replace! cx start end piece)
         (set-mark! cx (list start))
         (%select-at cx (list (+ start (text-size cx piece))))
         (yanked! cx next))])))
(bind-key "M-y" "yank-pop")

;; The whole of a kill, as the command's cursors would get it.
(define (%kill-whole cx back)
  (string-join (kill-ring-ref cx back) "\n"))

;; Each kill as a choice: its number, which tells equal beginnings apart, and as much
;; of it as goes on a line, with the whole of it beside.
(define (%kill-choices texts)
  (define (cut text most)
    (if (> (string-length text) most) (string-append (substring text 0 most) "…") text))
  (define (choice number text)
    (define lines (split-many (string-join (split-many text "\r") "") "\n"))
    (define one-line (string-join (split-many (string-join lines "⏎") "\t") " "))
    (list (string-append (number->string number) "  " (cut one-line 120))
          ""
          ""
          ""
          (cut text 4000)))
  (let loop ([rest texts] [number 1] [made (list)])
    (if (null? rest)
        (reverse made)
        (loop (cdr rest) (+ number 1) (cons (choice number (car rest)) made)))))

(define-command "yank-from-kill-ring" "killing"
  "Choose among the kills, the latest first, and insert the one chosen at every cursor."
  "M-x y a n k - f r o m - k i l l - r i n g RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    ;; The kill chosen is found again by its text, as others may have come in
    ;; meanwhile.
    (define (insert-chosen texts)
      (define text
        (let loop ([choices (%kill-choices texts)] [rest texts])
          (cond [(null? choices) #f]
                [(equal? (car (car choices)) answer) (car rest)]
                [else (loop (cdr choices) (cdr rest))])))
      (define back
        (let loop ([back 0])
          (cond [(or (not text) (>= back (kill-ring-length cx))) #f]
                [(equal? (%kill-whole cx back) text) back]
                [else (loop (+ back 1))])))
      (if back
          (%yank-kill cx back)
          (message! cx "No such kill")))
    (cond
      [answer (insert-chosen (command-data cx))]
      [(= (kill-ring-length cx) 0) (message! cx "The kill ring is empty")]
      [else
       (define texts
         (map (lambda (back) (%kill-whole cx back)) (range 0 (kill-ring-length cx))))
       (prompt-with-data! cx "Yank from kill ring: " "yank-from-kill-ring"
                          (%kill-choices texts) texts)
       (set-history-order! cx #f)])))
(command-reads-clipboard! "yank-from-kill-ring")

;; Changing the order and the case of text. Each cursor acts for itself; where two
;; would change the same text, the first does and they become one.

;; Where the character after a position ends. A carriage return before a line break,
;; which only a file that mixes line endings has, is a character of its own here.
(define (%character-end cx at)
  (define next (next-grapheme cx at))
  (define end (line-end cx (line-at cx at)))
  (if (and (< at end) (< end next)) end next))

;; The two characters to swap: those either side of the cursor, or at the end of a
;; line the two before it. At the start of the buffer there are not two, and the
;; answer is where the cursor goes instead, which is there.
(define (%characters cx at)
  (define at-end? (= at (line-end cx (line-at cx at))))
  (define middle (if at-end? (previous-grapheme cx at) at))
  (if (= middle 0)
      0
      (list (previous-grapheme cx middle) middle middle (%character-end cx middle))))

;; The two words to swap: the one before the cursor, or around it, and the one after
;; that. As in Emacs, the first starts at the start of the buffer if no word comes
;; before. Without two words, the answer is where the cursor stays.
(define (%words cx at)
  (let* ([first (previous-word cx at)]
         [first-end (next-word cx first)]
         [second-end (next-word cx first-end)]
         [second (previous-word cx second-end)])
    (if (< second first-end)
        at
        (list first first-end second second-end))))

;; Swaps at each cursor the two ranges that pieces finds there, as a list of the
;; start and end of each, and puts the cursor after the second. That place is the
;; same before and after, since only what lies before it changes places.
(define (%transpose cx pieces complaint)
  (define (put start end from to)
    (replace! cx start end (buffer-substring cx from to)))
  ;; Done is the end of the text that earlier cursors swap.
  (define (walk heads done places swapped? failed?)
    (if (null? heads)
        (begin
          (%select-at cx (reverse places))
          (if (and failed? (not swapped?)) (message! cx complaint) #f))
        (let* ([at (car heads)]
               [found (if (< at done) #f (pieces cx at))])
          (cond
            [(number? found)
             (walk (cdr heads) done (cons found places) swapped? #t)]
            [(and found (>= (car found) done))
             (let ([start (list-ref found 0)]
                   [middle (list-ref found 1)]
                   [other (list-ref found 2)]
                   [end (list-ref found 3)])
               (put start middle other end)
               (put other end start middle)
               (walk (cdr heads) end (cons end places) #t failed?))]
            [else
             (walk (cdr heads) done (cons done places) swapped? failed?)]))))
  (walk (%heads cx) 0 '() #f #f))

(define-command "transpose-chars" "editing"
  "Swap the characters around every cursor and move past them; at a line's end, the two before."
  "a b C-t"
  (lambda (cx) (%transpose cx %characters "Beginning of buffer")))
(bind-key "C-t" "transpose-chars")

(define-command "transpose-words" "editing"
  "Swap the words around every cursor, keeping what is between them, and move past both."
  "a SPC b M-b M-t"
  (lambda (cx) (%transpose cx %words "Don't have two things to transpose")))
(bind-key "M-t" "transpose-words")

(define (%upcase cx text)
  (string-upcase text))

(define (%downcase cx text)
  (string-downcase text))

;; Changes the case from each cursor to the end of the word after it, and moves the
;; cursor there.
(define (%recase-words cx recase)
  ;; Done is the end of the last word changed, and after is where that is now. Moved
  ;; is how far the changes so far have moved the text that follows them.
  (define (walk heads done after moved places)
    (cond
      [(null? heads) (%select-at cx (reverse places))]
      [(< (car heads) done)
       (walk (cdr heads) done after moved (cons after places))]
      [else
       (let* ([at (car heads)]
              [end (next-word cx at)]
              ;; What comes before the word has no case, and is left alone.
              [start (max at (previous-word cx end))]
              [old (buffer-substring cx start end)]
              [new (recase cx old)]
              [grown (- (text-size cx new) (- end start))]
              [there (+ end moved grown)])
         (if (equal? old new) #f (replace! cx start end new))
         (walk (cdr heads) end there (+ moved grown) (cons there places)))]))
  (set-mark-active! cx #f)
  (walk (%heads cx) 0 0 0 '()))

(define-command "upcase-word" "editing"
  "Make the text from every cursor to the end of the word after it upper case, and move there."
  "a C-a M-u"
  (lambda (cx) (%recase-words cx %upcase)))
(bind-key "M-u" "upcase-word")

(define-command "downcase-word" "editing"
  "Make the text from every cursor to the end of the word after it lower case, and move there."
  "A C-a M-l"
  (lambda (cx) (%recase-words cx %downcase)))
(bind-key "M-l" "downcase-word")

(define-command "capitalize-word" "editing"
  "Capitalize the text from every cursor to the end of the word after it, and move there."
  "a C-a M-c"
  (lambda (cx) (%recase-words cx capitalized)))
(bind-key "M-c" "capitalize-word")

;; Where a position is once ranges have changed case. The changes are in order, each
;; a start, an end and how many bytes longer the range becomes.
(define (%after-recasing cx recase changes at)
  (define (walk rest moved)
    (cond
      [(or (null? rest) (<= at (car (car rest)))) (+ at moved)]
      [(< at (cadr (car rest)))
       ;; Inside a range: after as much of its new text as was before.
       (let ([start (car (car rest))])
         (+ start moved
            (text-size cx (recase cx (buffer-substring cx start at)))))]
      [else (walk (cdr rest) (+ moved (list-ref (car rest) 2)))]))
  (walk changes 0))

(define (%recase-region cx recase)
  (define region (%region cx))
  (define (change range)
    (let* ([start (car range)]
           [end (cadr range)]
           [old (buffer-substring cx start end)]
           [new (recase cx old)])
      (if (equal? old new) #f (replace! cx start end new))
      (list start end (- (text-size cx new) (- end start)))))
  (if region
      (let ([changes (map change (%merged region))])
        (%select-at cx (map (lambda (at) (%after-recasing cx recase changes at))
                            (%heads cx)))
        (set-mark-active! cx #f))
      (%no-region cx)))

(define-command "upcase-region" "editing"
  "Make the region upper case."
  "a C-x h C-x C-u"
  (lambda (cx) (%recase-region cx %upcase)))
(bind-key "C-x C-u" "upcase-region")

(define-command "downcase-region" "editing"
  "Make the region lower case."
  "A C-x h C-x C-l"
  (lambda (cx) (%recase-region cx %downcase)))
(bind-key "C-x C-l" "downcase-region")

;; Comments.

;; What comes before and after the %s of the buffer's comment-string, or #f if it
;; has none.
(define (%comment-sides cx)
  (define sides (split-many (buffer-setting cx 'comment-string) "%s"))
  (and (= (length sides) 2) (not (%blank? (car sides))) sides))

;; The lines from one to another.
(define (%lines-between first last)
  (if (> first last) (list) (cons first (%lines-between (+ first 1) last))))

;; Pairs of a first and a last line, in order, with those that share a line as one.
(define (%merged-lines pairs)
  (let loop ([left (sort pairs (lambda (a b) (< (car a) (car b))))] [made (list)])
    (cond
      [(null? left) (reverse made)]
      [(and (pair? made) (<= (car (car left)) (cadr (car made))))
       (loop (cdr left)
             (cons (list (car (car made)) (max (cadr (car made)) (cadr (car left))))
                   (cdr made)))]
      [else (loop (cdr left) (cons (car left) made))])))

;; The lines of the region, as such pairs, or #f without one.
(define (%region-lines cx)
  (define region (%region cx))
  (define (of-range range)
    (define first (line-at cx (car range)))
    (define last (line-at cx (cadr range)))
    ;; A region that ends where a line starts has nothing of that line.
    (list first
          (if (and (> last first) (= (cadr range) (line-start cx last))) (- last 1) last)))
  (and region (%merged-lines (map of-range region))))

;; Whether there is something selected, or a region whose mark is on. A mark that is off
;; marks no region: it stays behind after one has been used.
(define (%selected? cx)
  (or (mark-active? cx)
      (not (null? (filter (lambda (s) (not (= (car s) (cadr s)))) (selections cx))))))

;; The lines a command about comments is for, in order: as many from each cursor as
;; the argument says, those of the region, or those of the cursors.
(define (%comment-lines cx)
  (define argument (prefix-argument cx))
  (define region (and (not argument) (%selected? cx) (%region-lines cx)))
  (define (from at)
    (define first (line-at cx at))
    (%lines-between first
                    (min (- (line-count cx) 1)
                         (+ first (max 0 (- (or argument 1) 1))))))
  (let loop ([left (sort (apply append
                                (if region
                                    (map (lambda (pair) (%lines-between (car pair) (cadr pair)))
                                         region)
                                    (map from (%heads cx))))
                         <)]
             [found (list)])
    (cond
      [(null? left) (reverse found)]
      [(and (pair? found) (= (car left) (car found))) (loop (cdr left) found)]
      [else (loop (cdr left) (cons (car left) found))])))

(define (%indentation-length text)
  (- (string-length text) (string-length (trim-start text))))

;; Takes the comment off the lines if each is one, and otherwise makes each one,
;; where the least indented of them starts. Blank lines among others are left alone.
(define (%toggle-comments cx lines before after)
  (define opened (trim before))
  (define closed (trim after))
  ;; Each line's start and text.
  (define entries
    (map (lambda (line)
           (define start (line-start cx line))
           (list start (buffer-substring cx start (line-end cx line))))
         lines))
  (define filled (filter (lambda (entry) (not (%blank? (cadr entry)))) entries))
  (define chosen (if (null? filled) entries filled))
  (define (commented? entry)
    (define text (trim (cadr entry)))
    (and (starts-with? text opened)
         (ends-with? text closed)
         (>= (string-length text) (+ (string-length opened) (string-length closed)))))
  (define (uncomment entry)
    (define indentation (%indentation-length (cadr entry)))
    (define at (+ (car entry) indentation))
    (define body (trim-end (substring (cadr entry) indentation)))
    ;; With the space beside it, if it is there.
    (define head (string-length (if (starts-with? body before) before opened)))
    (define rest (substring body head))
    (define tail (string-length (if (ends-with? rest after) after closed)))
    (define end (+ at (text-size cx body)))
    (replace! cx at (+ at head) "")
    (when (> tail 0) (replace! cx (- end tail) end "")))
  (define indentation
    (apply min (map (lambda (entry) (%indentation-length (cadr entry))) chosen)))
  (define (comment entry)
    (define at (+ (car entry) indentation))
    (define end (+ (car entry) (text-size cx (cadr entry))))
    (replace! cx at at before)
    (when (> (string-length after) 0) (replace! cx end end after)))
  (for-each
    (if (null? (filter (lambda (entry) (not (commented? entry))) chosen))
        uncomment
        comment)
    chosen)
  (set-mark-active! cx #f))

(define-command "toggle-read-only" "editing"
  "Stop this buffer's text being changed, or let it be changed again."
  "C-x C-q"
  (lambda (cx)
    (define on (not (buffer-read-only? cx (buffer-id cx (buffer-name cx)))))
    (set-buffer-read-only! cx on)
    (message! cx (if on "This buffer is read-only" "This buffer can be changed"))))
(bind-key "C-x C-q" "toggle-read-only")

(define-command "toggle-comment" "editing"
  "Make the lines of the cursors, or of the region, comments, or take their comments off if all of them are. With an argument, do so for that many lines from each cursor. The setting comment-string says how a comment is written."
  "a M-;"
  (lambda (cx)
    (define sides (%comment-sides cx))
    (if sides
        (%toggle-comments cx (%comment-lines cx) (car sides) (cadr sides))
        (message! cx "This buffer has no comment syntax"))))
(bind-key "M-;" "toggle-comment")
(bind-key "C-x C-;" "toggle-comment")

(%built-in "apply-server-changes" "languages"
  "Make the changes of a language server that were shown to you, in the buffer *server changes*, if the text is still as it was."
  "M-x a p p l y - s e r v e r - c h a n g e s RET")
(%built-in "discard-server-changes" "languages"
  "Drop the changes of a language server that were shown to you."
  "M-x d i s c a r d - s e r v e r - c h a n g e s RET")

(%built-in "newline-and-indent" "editing"
  "Break the line at every cursor and indent the new line by the syntax; where there are no rules for it, as the line was and a step further after an open bracket, if smart-indent is on. Between a pair of brackets the closing one gets a line of its own. With an argument, this is newline."
  "M-x n e w l i n e - a n d - i n d e n t RET")
(bind-key "RET" "newline-and-indent")

(%built-in "indent-for-tab" "editing"
  "Indent the lines of the cursors, or of the region, by the syntax; a cursor in its line's indentation goes to the end of it. Where the syntax says nothing of the line, insert one step of indentation. In a buffer without rules of indentation, insert a tab, or where a step of indent-unit is spaces, spaces up to the next step. With an argument, this is insert-tab."
  "TAB")
(bind-key "TAB" "indent-for-tab")

;; Moving by words and by windows, and inserting a tab, run directly in the core.
(%built-in "forward-word" "movement"
  "Move every cursor to the end of the word after it." "a C-a M-f")
(bind-key "M-f" "forward-word")

(%built-in "backward-word" "movement"
  "Move every cursor to the start of the word before it." "a M-b")
(bind-key "M-b" "backward-word")

(%built-in "scroll-up-command" "movement"
  "Show the text further down, keeping two lines in view." "a RET b RET c M-< C-v")
(bind-key "C-v" "scroll-up-command")
(bind-key "<next>" "scroll-up-command")

(%built-in "scroll-down-command" "movement"
  "Show the text further up, keeping two lines in view."
  "a RET b RET c M-< C-v M-v")
(bind-key "M-v" "scroll-down-command")
(bind-key "<prior>" "scroll-down-command")

(%built-in "insert-tab" "editing"
  "Insert a tab at every cursor." "M-x i n s e r t - t a b RET")

(define-command "recenter-top-bottom" "movement"
  "Scroll so that the cursor's line is in the middle, then at the top, then at the bottom, as the command is repeated. With a number, put the line that far from the top, or from the bottom if negative."
  "a RET b C-l C-l"
  (lambda (cx)
    (define lines (window-lines cx))
    (define middle (quotient lines 2))
    (define argument (prefix-argument cx))
    (cond
      [(not argument)
       (let* ([last (last-command-recentered cx)]
              [step (if last (modulo (+ last 1) 3) 0)])
         (show-cursor-at! cx (list-ref (list middle 0 (- lines 1)) step))
         (recentered! cx step))]
      [(plain-prefix-argument? cx) (show-cursor-at! cx middle)]
      [(< argument 0) (show-cursor-at! cx (max 0 (+ lines argument)))]
      [else (show-cursor-at! cx argument)])))
(bind-key "C-l" "recenter-top-bottom")

;; The universal argument: how many times the next command is to act, or what else it
;; is told. These are the core's own, so that typing it does not wait.
(define (%argument-command name description example)
  (define-helper-command name name "arguments" description example #f))

(%argument-command "universal-argument"
  "Give the next command the argument four, four times more each time again; digits typed then give it a number instead."
  "C-u a")
(bind-key "C-u" "universal-argument")
(bind-key-in "universal-argument" "C-u" "universal-argument")

(%argument-command "digit-argument"
  "Add a digit to the argument for the next command."
  "M-3 a")

(%argument-command "negative-argument"
  "Make the argument for the next command negative."
  "a b M-- C-f")
(bind-key "M--" "negative-argument")
(bind-key-in "universal-argument" "-" "negative-argument")

(for-each (lambda (digit)
            (bind-key (string-append "M-" digit) "digit-argument")
            (bind-key-in "universal-argument" digit "digit-argument"))
          (list "0" "1" "2" "3" "4" "5" "6" "7" "8" "9"))

(define-command "keyboard-quit" "session"
  "Cancel: drop extra cursors and selections."
  "C-g"
  (lambda (cx)
    ;; The head of the primary selection stays, as the only cursor.
    (define primary (list-ref (selections cx) (primary-selection cx)))
    (define head (list-ref primary 1))
    ;; So does its mark, where each cursor has one.
    (define marks (mark cx))
    (if (and marks (= (length marks) (length (selections cx))))
        (set-mark! cx (list (list-ref marks (primary-selection cx))))
        #f)
    (select! cx (list (list head head)) 0)
    (set-mark-active! cx #f)
    (message! cx "Quit")))
(bind-key "C-g" "keyboard-quit")

(define-command "save-buffers-kill-client" "session"
  "Disconnect this client. The server then quits, unless it is kept or others are connected; with files unsaved, you are asked first."
  "C-x C-c"
  (lambda (cx) (disconnect! cx)))
(bind-key "C-x C-c" "save-buffers-kill-client")

;; Run by the server, with the names of the buffers, when leaving would end it and
;; lose sight of unsaved changes.
(define-command "%ask-to-leave" "session" "Ask what to do with unsaved files before leaving."
  "M-x % a s k - t o - l e a v e RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define names (command-data cx))
    (cond
      [(equal? answer "save and quit")
       (for-each (lambda (id) (save-buffer-by-id! cx id))
                 (%unsaved cx (map (lambda (name) (buffer-id cx name)) (buffer-names cx))))
       (disconnect-saved! cx)]
      [(equal? answer "quit without saving") (disconnect-anyway! cx)]
      [(or answer (null? names)) (message! cx "Not quitting")]
      [else
       (prompt-with-data!
        cx
        (if (null? (cdr names))
            (string-append (car names) " has unsaved changes: ")
            (string-append (number->string (length names)) " files have unsaved changes: "))
        "%ask-to-leave"
        (list (list "stay" "do not quit")
              (list "save and quit" "")
              (list "quit without saving" "recovery copies keep the changes"))
        names)
       ;; RET alone must change nothing, whatever was answered before.
       (set-history-order! cx #f)])))

;; The input modes: what the keys go to for a while, whatever the buffer. The core
;; puts a session in them and takes it out; their keys are in the keymaps of their
;; names, and their hooks run on coming in and leaving.

(%define-input-mode "minibuffer" "Prompt"
  "Type the answer to a question. Its keys apply while a prompt is open.")
(%define-input-mode "isearch" "Isearch"
  "Search the buffer as the string is typed. Its keys apply while searching.")
(%define-input-mode "universal-argument" "Argument"
  "Give the next command an argument. Its keys apply while more can be added to it.")

;; Searching the buffer as the string is typed. These run Rust helpers: the search is
;; the core's, which has it done on another thread (docs/features/search.md).
(%built-in "isearch-forward" "search"
  "Search forward for what is typed, or go on to the next match."
  "a SPC a M-< C-s a C-s RET")
(bind-key "C-s" "isearch-forward")
(bind-key-in "isearch" "C-s" "isearch-forward")

(%built-in "isearch-backward" "search"
  "Search backward for what is typed, or go on to the match before."
  "a SPC a C-r a RET")
(bind-key "C-r" "isearch-backward")
(bind-key-in "isearch" "C-r" "isearch-backward")

(%built-in "isearch-forward-regexp" "search"
  "Search forward for the regular expression typed, or go on to the next match."
  "a 1 M-< C-M-s [ 0 - 9 ] RET")
(bind-key "C-M-s" "isearch-forward-regexp")
(bind-key-in "isearch" "C-M-s" "isearch-forward-regexp")

(%built-in "isearch-backward-regexp" "search"
  "Search backward for the regular expression typed, or go on to the match before."
  "a 1 C-M-r a . RET")
(bind-key "C-M-r" "isearch-backward-regexp")
(bind-key-in "isearch" "C-M-r" "isearch-backward-regexp")

;; The keys that apply during a search. Other keys end it and do what they always do.
(define (%in-search name description example)
  (define-helper-command name name "isearch" description example #f))

(%in-search "isearch-delete-char"
  "Take back the latest change to the search: a character, or a move to a match."
  "a b M-< C-s a x DEL RET")
(bind-key-in "isearch" "DEL" "isearch-delete-char")

(%in-search "isearch-exit"
  "End the search where it is, marking where it began."
  "a M-< C-s a RET")
(bind-key-in "isearch" "RET" "isearch-exit")

(%in-search "isearch-toggle-regexp"
  "Switch between searching for the string as it is and as a regular expression."
  "a b M-< C-s a . M-r RET")
(bind-key-in "isearch" "M-r" "isearch-toggle-regexp")

(%in-search "isearch-toggle-case-fold"
  "Switch between letters matching their other case and only their own."
  "A M-< C-s a M-c RET")
(bind-key-in "isearch" "M-c" "isearch-toggle-case-fold")

(%in-search "isearch-ring-retreat"
  "Search for the string searched for before this one."
  "a M-< C-s a RET M-< C-s M-p RET")
(bind-key-in "isearch" "M-p" "isearch-ring-retreat")

(%in-search "isearch-ring-advance"
  "Search for the string searched for after this one."
  "a SPC b M-< C-s a RET C-s b RET M-< C-s M-p M-p M-n RET")
(bind-key-in "isearch" "M-n" "isearch-ring-advance")

;; Completion of the word at the cursor, which the core offers as it is typed. These
;; run Rust helpers, so that no key waits for Scheme.
(%define-input-mode "completion" "Completion"
  "Choose among the completions of a word. Its keys apply while some are offered.")

(%built-in "complete" "completion"
  "Offer what can complete the word or file name before the cursor."
  "a b c SPC a C-M-i C-g")
(bind-key "C-M-i" "complete")

(define (%in-completion name description example keys)
  (define-helper-command name name "completion-list" description example #f)
  (for-each (lambda (key) (bind-key-in "completion" key name)) keys))

(%in-completion "completion-next"
  "Choose the next completion."
  "a b c SPC a b d SPC a b C-n C-g"
  (list "C-n" "<down>"))
(%in-completion "completion-previous"
  "Choose the completion before."
  "a b c SPC a b d SPC a b C-p C-g"
  (list "C-p" "<up>"))
(%in-completion "completion-accept"
  "Put the chosen completion in place of what was typed."
  "a b c SPC a b TAB"
  (list "TAB"))
(%in-completion "completion-accept-chosen"
  "Take the chosen completion, which is the first until you move to another; where it is what you have typed already, do what the key always does."
  "a b c SPC a C-M-i RET"
  (list "RET"))
(%in-completion "completion-close"
  "Stop offering completions."
  "a b c SPC a b C-g"
  (list "C-g"))

;; A snippet taken from the completions has places to fill in, and these keys go
;; between them while the cursor is in it.
(%built-in "snippet-next-place" "editing"
  "Select the next place of the snippet being filled in; at the last one it is done with. A snippet comes with a completion, and is left once the cursor goes out of it."
  "M-x s n i p p e t - n e x t - p l a c e RET")
(bind-key-in "snippet" "TAB" "snippet-next-place")

(%built-in "snippet-previous-place" "editing"
  "Select the place before this one in the snippet being filled in."
  "M-x s n i p p e t - p r e v i o u s - p l a c e RET")
(bind-key-in "snippet" "M-TAB" "snippet-previous-place")

;; Modes. Keys of a mode are bound in the keymap of its name.

(define-major-mode "fundamental-mode" "Fundamental"
  "Edit this buffer with no language in mind." (list "*"))
(define-major-mode "text-mode" "Text" "Edit this buffer as plain text."
  (list "*.txt"))

;; A mode for the files of a language, whose text a grammar parses.
;; Each language mode, newest first: its name, title and grammar, for language-health.
(define %language-modes (list))

(define (%language-mode name title grammar comment files)
  (define-major-mode name title (string-append "Edit this buffer as " title ".") files)
  (set! %language-modes
        (cons (list name title grammar)
              (filter (lambda (mode) (not (equal? (car mode) name))) %language-modes)))
  (set-setting-for! (list 'mode (string->symbol name)) 'grammar grammar)
  (set-setting-for! (list 'mode (string->symbol name)) 'comment-string comment))

(%language-mode "scheme-mode" "Scheme" "scheme" ";; %s" (list "*.scm" "*scratch*"))
(%language-mode "rust-mode" "Rust" "rust" "// %s" (list "*.rs"))
(%language-mode "c-mode" "C" "c" "// %s" (list "*.c"))
(%language-mode "c++-mode" "C++" "cpp" "// %s"
  (list "*.cc" "*.cpp" "*.cxx" "*.c++" "*.hh" "*.hpp" "*.hxx" "*.h++" "*.h" "*.ipp"
        "*.inl" "*.ino" "*.cu" "*.cuh"))
(%language-mode "css-mode" "CSS" "css" "/* %s */" (list "*.css" "*.postcss" "*.pcss"))
(%language-mode "dart-mode" "Dart" "dart" "// %s" (list "*.dart"))
(%language-mode "diff-mode" "Diff" "diff" "" (list "*.diff" "*.patch"))
(%language-mode "env-mode" "Environment" "env" "# %s" (list "*.env" ".env"))
(%language-mode "git-commit-mode" "Git Commit" "gitcommit" "# %s"
  (list "TAG_EDITMSG" "MERGE_MSG" "COMMIT_EDITMSG" "NOTES_EDITMSG" "EDIT_DESCRIPTION"))
(%language-mode "go-mode" "Go" "go" "// %s" (list "*.go"))
(%language-mode "go-mod-mode" "Go Module" "gomod" "// %s" (list "go.mod"))
(%language-mode "go-work-mode" "Go Workspace" "gowork" "// %s" (list "go.work"))
(%language-mode "javascript-mode" "JavaScript" "javascript" "// %s"
  (list "*.js" "*.jsx" "*.mjs" "*.cjs"))
;; Mostly found within comments, so no file's name asks for it.
(%language-mode "jsdoc-mode" "JSDoc" "jsdoc" "" (list))
(%language-mode "json-mode" "JSON" "json" ""
  (list "*.json" "*.geojson" "*.topojson" "*.json.dist" ".prettierrc" "flake.lock"
        "deno.lock"))
(%language-mode "jsonc-mode" "JSON with Comments" "jsonc" "// %s"
  (list "*.jsonc" "tsconfig.json" "devcontainer.json" "pyrightconfig.json" "bun.lock"
        ".babelrc" ".eslintrc" ".jshintrc" ".luaurc" ".stylelintrc" ".swcrc"))
(%language-mode "markdown-mode" "Markdown" "markdown" "<!-- %s -->"
  (list "*.md" "*.mdx" "*.markdown" "*.mdwn" "*.mkd"))
(%language-mode "python-mode" "Python" "python" "# %s" (list "*.py" "*.pyi" "*.mpy"))
;; Mostly found within other languages, as JSDoc is.
(%language-mode "regex-mode" "Regular Expression" "regex" "" (list))
(%language-mode "sh-mode" "Shell" "bash" "# %s"
  (list "*.sh" "*.bash" "*.zsh" "*.bats" "*.ebuild" ".bashrc" ".bash_aliases"
        ".bash_login" ".bash_logout" ".bash_profile" ".envrc" ".profile" ".zlogin"
        ".zprofile" ".zsh_profile" ".zshenv" ".zshrc" "APKBUILD" "PKGBUILD"))
(%language-mode "toml-mode" "TOML" "toml" "# %s" (list "*.toml"))
(%language-mode "tsx-mode" "TSX" "tsx" "// %s" (list "*.tsx"))
(%language-mode "typescript-mode" "TypeScript" "typescript" "// %s"
  (list "*.ts" "*.cts" "*.mts"))
(%language-mode "vue-mode" "Vue" "vue" "<!-- %s -->" (list "*.vue"))
(%language-mode "yaml-mode" "YAML" "yaml" "# %s" (list "*.yml" "*.yaml" "*.bst" ".clang-format" ".clangd" "pixi.lock"))
;; Where changes a language server asks for are shown before they are made.
(%language-mode "server-changes-mode" "Changes" "" "" (list))
(bind-key-in "server-changes-mode" "C-c C-c" "apply-server-changes")
(bind-key-in "server-changes-mode" "C-c C-k" "discard-server-changes")
;; A diff numbers its lines itself.
(set-setting-for! (list 'mode 'server-changes-mode) 'line-numbers 'off)
(display-rule! "server-changes" (list "name" "*server changes*")
               (list "popup-bottom" "split-right") #f #t)
;; Its grammar is of the catalogue (catalogue.scm), built the first time it is wanted.
(%language-mode "html-mode" "HTML" "html" "<!-- %s -->" (list "*.html" "*.htm"))

;; What saving does to the text, as .editorconfig files may ask: they set these in the
;; buffers of their files, and set-setting-for! can too.
(define-setting 'insert-final-newline #f)
(define-setting 'trim-trailing-whitespace #f)
(document-setting! 'insert-final-newline
  "When true, saving a buffer ends its text with a line break if it has none. A file's .editorconfig sets it with insert_final_newline.")
(document-setting! 'trim-trailing-whitespace
  "When true, saving a buffer takes spaces and tabs off the ends of its lines. A file's .editorconfig sets it with trim_trailing_whitespace.")

(add-hook! "before-save-hook" "save-tidying"
  (lambda (cx)
    (define size (buffer-size cx))
    (define text (buffer-substring cx 0 size))
    ;; At the end first, so that the lines trimmed after keep their places.
    (when (and (equal? (buffer-setting cx 'insert-final-newline) #t) (> size 0)
               (not (ends-with? text "\n")))
      (replace! cx size size "\n"))
    (when (equal? (buffer-setting cx 'trim-trailing-whitespace) #t)
      (for-each (lambda (found)
                  (define end (line-end cx (string->number (car found))))
                  (replace! cx (- end (string-length (caddr found))) end ""))
                (reverse (regexp-lines (list "^(.*?)([ \t]+)$") text))))))

;; Where one step of indentation is not four spaces.
(for-each
  (lambda (mode) (set-setting-for! (list 'mode mode) 'indent-unit "  "))
  (list 'css-mode 'html-mode 'javascript-mode 'json-mode 'jsonc-mode 'tsx-mode
        'typescript-mode 'vue-mode))
(set-setting-for! (list 'mode 'go-mode) 'indent-unit "\t")
;; Where more is typed in pairs than brackets and double quotes.
(for-each
  (lambda (mode) (set-setting-for! (list 'mode mode) 'auto-pairs "()[]{}\"\"''``"))
  (list 'javascript-mode 'sh-mode 'tsx-mode 'typescript-mode))
(set-setting-for! (list 'mode 'python-mode) 'auto-pairs "()[]{}\"\"''")
(set-setting-for! (list 'mode 'markdown-mode) 'auto-pairs "()[]{}\"\"``")
;; Where words have more in them than letters, digits and underscores.
(set-setting-for! (list 'mode 'scheme-mode) 'completion-characters "_-!?*<>=+/")
(set-setting-for! (list 'mode 'css-mode) 'completion-characters "_-")
(bind-key-in "scheme-mode" "C-c C-c" "eval-buffer")

;; Repeat maps: after a command that one holds, its keys work alone until any other key
;; is pressed (the setting repeat-mode, docs/site/repeat-maps.md).

(%document! "define-repeat-map!"
            "keys"
            "name keys"
            "Declare a repeat map, which is the keymap named repeat: and its name: after a command bound in it has run, whether by its own keys or by the ones that enter the map, each of keys runs its command alone, until any other key is pressed, which then does what it always does. Each of keys is a list of a key as typed and a command, given as bind-key takes it.  A map of a name already declared gains the keys; take one back with unbind-key-in on \"repeat:\" and the name. Maps do not work in Evil's states, in prompts and searches, or while the setting repeat-mode is off."
            "(define-repeat-map! \"scroll\" (list (list \"n\" \"next-line\") (list \"p\" \"previous-line\")))")

(define (define-repeat-map! name keys)
  (for-each (lambda (bound) (bind-key-in (string-append "repeat:" name) (car bound) (cadr bound)))
            keys))

(define-repeat-map! "windows"
  (list (list "o" "other-window") (list "O" "other-window-backward")))
(define-repeat-map! "resize"
  (list (list "^" "enlarge-window") (list "v" "shrink-window")
        (list "}" "enlarge-window-horizontally") (list "{" "shrink-window-horizontally")))
(define-repeat-map! "undo"
  (list (list "u" "undo") (list "r" "undo-redo")))
(define-repeat-map! "buffers"
  (list (list "<right>" "next-buffer") (list "<left>" "previous-buffer")))

;; Recent keys (docs/site/recent-keys.md): a buffer of the last keys and what they ran;
;; the core adds to it as keys are pressed while it exists (editor/recent.rs).

(define %recent-keys-buffer "*Recent keys*")
(define-major-mode "recent-keys-mode" "Recent keys"
  "Read the keys pressed lately and the commands they ran." (list %recent-keys-buffer))

(define (%recent-keys-show cx)
  (refresh-buffer-text-at! cx %recent-keys-buffer (recent-keys cx) 100000))

(define-command "view-recent-keys" "help"
  "Show the last three hundred keys pressed and the commands they ran, as they are pressed. Keys typed into a password prompt are left out."
  "C-h l"
  (lambda (cx)
    (%recent-keys-show cx)
    (display-buffer cx %recent-keys-buffer)))
(bind-key "C-h l" "view-recent-keys")
