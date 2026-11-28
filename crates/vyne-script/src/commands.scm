;; Vyne's built-in commands and their Emacs keys. Each command's example is a key
;; sequence that shows it at work. See docs/features/scheme-runtime.md.

;; Typing, moving and deleting run Rust helpers, so that those keys never wait for
;; Scheme. Defining one of these names again with define-command replaces it.
(define (built-in name category description example)
  (define-helper-command name name category description example #t))

;; Typing is not offered in the command menu: picked there, it would insert nothing.
(define-helper-command "self-insert-command" "self-insert-command"
  "editing"
  "Insert the typed text at every cursor, replacing selections."
  "a"
  #f)

(built-in "newline" "editing"
  "Break the line at every cursor."
  "a RET b")
(bind-key "RET" "newline")

(built-in "delete-backward-char" "editing"
  "Delete the character before every cursor, or the selections."
  "a b DEL")
(bind-key "DEL" "delete-backward-char")

(built-in "delete-char" "editing"
  "Delete the character after every cursor, or the selections."
  "a b C-b C-d")
(bind-key "C-d" "delete-char")
(bind-key "<delete>" "delete-char")

(built-in "forward-char" "movement"
  "Move every cursor forward one character."
  "a C-b C-f")
(bind-key "C-f" "forward-char")
(bind-key "<right>" "forward-char")

(built-in "backward-char" "movement"
  "Move every cursor back one character."
  "a b C-b")
(bind-key "C-b" "backward-char")
(bind-key "<left>" "backward-char")

(built-in "next-line" "movement"
  "Move every cursor down one line."
  "a RET b M-< C-n")
(bind-key "C-n" "next-line")
(bind-key "<down>" "next-line")

(built-in "previous-line" "movement"
  "Move every cursor up one line."
  "a RET b C-p")
(bind-key "C-p" "previous-line")
(bind-key "<up>" "previous-line")

(built-in "move-beginning-of-line" "movement"
  "Move every cursor to the start of its line."
  "a b C-a")
(bind-key "C-a" "move-beginning-of-line")
(bind-key "<home>" "move-beginning-of-line")

(built-in "move-end-of-line" "movement"
  "Move every cursor to the end of its line."
  "a b C-a C-e")
(bind-key "C-e" "move-end-of-line")
(bind-key "<end>" "move-end-of-line")

(built-in "beginning-of-buffer" "movement"
  "Move to the start of the buffer."
  "a b M-<")
(bind-key "M-<" "beginning-of-buffer")

(built-in "end-of-buffer" "movement"
  "Move to the end of the buffer."
  "a M-< M->")
(bind-key "M->" "end-of-buffer")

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

(define-command "keyboard-quit" "session"
  "Cancel: drop extra cursors and selections."
  "C-g"
  (lambda (cx)
    ;; The head of the primary selection stays, as the only cursor.
    (define primary (list-ref (selections cx) (primary-selection cx)))
    (define head (list-ref primary 1))
    (select! cx (list (list head head)) 0)
    (message! cx "Quit")))
(bind-key "C-g" "keyboard-quit")

(define-command "save-buffers-kill-client" "session"
  "Disconnect this client. The server keeps running."
  "C-x C-c"
  (lambda (cx) (disconnect! cx)))
(bind-key "C-x C-c" "save-buffers-kill-client")
