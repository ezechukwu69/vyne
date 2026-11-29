;; Vyne's init file. The server reads it as it starts.
;;
;; Every setting below holds its default value: change what you like. To apply the
;; changes at once, open this file in Vyne and press C-c C-b. To try one expression,
;; press M-: and type it. C-h v describes a setting, C-h f a function, and C-h k
;; what a key does.

;; Themes, for the system's light and dark appearance
(set-setting! "theme-light" "vyne-day")
(set-setting! "theme-dark" "vyne-night")

;; Fonts. An empty family is the platform's monospace font, and
;; `vyne-gui --list-fonts` lists those installed.
(set-setting! "font-family" "")
(set-setting! "font-size" 14)
(set-setting! "font-weight" 400)
(set-setting! "line-height" 20)
(set-setting! "ligatures" #f)
;; The font of menus and the status line: empty and 0 follow the editor's.
(set-setting! "interface-font-family" "")
(set-setting! "interface-font-size" 0)

;; The window
(set-setting! "cursor-shape" "block")   ; or "bar" or "underline"
(set-setting! "window-padding" 4)
(set-setting! "candidate-rows" 10)

;; Help as you type
(set-setting! "which-key" #t)
(set-setting! "which-key-delay" 500)    ; milliseconds
(set-setting! "documentation-at-cursor" #t)
;; How prompts match: "words", "prefix", "substring", "regexp" or "flex"
(set-setting! "matching-style" "words")

;; Whether the server, with your sessions, stays after the last window closes
(set-setting! "keep-server-running" #f)

;; Keys and commands of your own. Remove the semicolons to try these.
;; (bind-key "C-c s" "save-buffer")
;; (define-command "greet" "user" "Say hello." "C-c g" (lambda (cx) (message! cx "Hello")))
;; (bind-key "C-c g" "greet")
