;; Vyne's init file. The server reads it as it starts.
;;
;; Every setting below holds its default value: change what you like. To apply the
;; changes at once, open this file in Vyne and press C-c C-b. To try one expression,
;; press M-: and type it. C-h v describes a setting, C-h f a function, and C-h k
;; what a key does.

;; Themes, for the system's light and dark appearance
(set-setting! 'theme-light 'vyne-day)
(set-setting! 'theme-dark 'vyne-night)

;; Fonts. An empty family is the platform's monospace font, and
;; `vyne --list-fonts` lists those installed.
(set-setting! 'font-family "")
(set-setting! 'font-size 14)
(set-setting! 'font-weight 400)
(set-setting! 'font-style 'normal)    ; or "italic"
(set-setting! 'line-height 24)
(set-setting! 'ligatures #f)
;; The font of menus and the status line: empty and 0 follow the editor's.
(set-setting! 'interface-font-family "")
(set-setting! 'interface-font-size 0)

;; The window
(set-setting! 'cursor-shape 'block)   ; or "bar" or "underline"
(set-setting! 'cursorline 'row)       ; or "text", "number" or "off"
(set-setting! 'cursorline-unfocused #f)
(set-setting! 'line-numbers 'absolute) ; or "relative" or "off"
;; A face of your own in every theme, such as a stronger current line:
;; (set-face! 'current-line 'background "#202830")
;; Cursor and line number settings can differ by mode, buffer or buffer name pattern:
;; (set-setting-for! (list 'mode 'help-mode) 'line-numbers 'off)
;; Colour what a pattern matches, in a face of a theme or one made with define-face:
;; (font-lock! 'todo (list 'any) "TODO|FIXME" 'prompt)
(set-setting! 'cursor-blink #f)
(set-setting! 'show-whitespace #f)    ; mark spaces and tabs
(set-setting! 'indent-guides 0)       ; columns apart; 0 draws none
(set-setting! 'scroll-margin 0)       ; lines kept around the cursor
(set-setting! 'window-padding 4)
(set-setting! 'margin-width 2)        ; columns for signs; widened to fit them
(set-setting! 'title-bar #t)
(set-setting! 'wrap #f)               ; long lines go on to further rows
(set-setting! 'grammar "")            ; set it by mode: see Syntax
(set-setting! 'grammar-directory "")  ; where your own grammars are built
(set-setting! 'comment-string "")     ; "// %s": set it by mode
(set-setting! 'indent-unit "    ")    ; one step of indentation; modes set their own
(set-setting! 'tab-width 8)           ; columns between tab stops
(set-setting! 'auto-pairs "()[]{}\"\"")  ; typed in pairs; "" for none
(set-setting! 'smart-indent #t)       ; indent around brackets as you type
(set-setting! 'evil #f)               ; #t for Vim's keys: see Evil
(set-setting! 'self-insert #t)        ; whether unbound keys type their characters
(set-setting! 'completion-documentation #f) ; say more of the chosen completion
(set-setting! 'preview-server-changes #f)   ; show a diff before a server's changes
(set-setting! 'semantic-highlighting #t)    ; colour by what a language server knows
(set-setting! 'read-only-libraries #t) ; open a library you jump into read-only
;; What makes a project's root where no version control does, and where the known
;; projects are kept, "" meaning with Vyne's state: see Projects
(set-setting! 'project-markers "Cargo.toml,package.json,go.mod,pyproject.toml,pubspec.yaml,.project")
(set-setting! 'project-state-directory "")
(set-setting! 'scrollbar #f)          ; mark which lines of the buffer a window shows
(set-setting! 'tab-line #t)           ; tabs above each window: see Tabs
(set-setting! 'prompt-position 'bottom) ; or 'top
(set-setting! 'window-opacity 100)    ; percent, behind the text
(set-setting! 'window-blur #f)        ; blur what shows through
(set-setting! 'window-width 0)        ; as it opens; 0 is the usual size
(set-setting! 'window-height 0)
(set-setting! 'candidate-rows 10)
(set-setting! 'window-limit 2)        ; windows made for buffers: see Display rules

;; Help as you type
(set-setting! 'which-key #t)
(set-setting! 'which-key-delay 500)    ; milliseconds
(set-setting! 'documentation-at-cursor #t)
;; How prompts match: 'words, 'prefix, 'substring, 'regexp or 'flex
(set-setting! 'matching-style 'words)
;; Whether prompts list recently used choices first (C-c C-o changes one prompt)
(set-setting! 'history-order #f)
;; Whether those choices and earlier answers are saved for the next time Vyne runs
(set-setting! 'save-history #f)
;; Whether workspaces, their windows and files, are there again the next time
(set-setting! 'save-workspaces #t)
;; Whether that session is brought back as Vyne starts: ask (the start screen offers it),
;; always or never
(set-setting! 'session-restore 'ask)

;; Whether language servers run for the files they serve. A server runs with your
;; permissions and may run a project's own code.
(set-setting! 'language-servers #t)
(set-setting! 'code-lenses #t)   ; what it offers beside lines
(set-setting! 'inlay-hints #f)   ; types and argument names beside lines
(set-setting! 'symbol-highlights #t) ; the other uses of what is at the cursor
(set-setting! 'signature-help #t) ; a function's, as its arguments are typed
(set-setting! 'format-on-type #f) ; language servers lay out what you type
(set-setting! 'completion #t)     ; of the word being typed; C-M-i asks
;; Whether what a server says is written in the text, not only marked.
(set-setting! 'inline-diagnostics #t)
(set-setting! 'inline-diagnostics-lines 'all) ; or "current", the cursor's only
;; The symbols beside lines a server says something of; "" shows none.
(set-setting! 'completion-icons #t)   ; a symbol for what each completion is
(set-setting! 'diagnostic-error-sign "✖")
(set-setting! 'diagnostic-warning-sign "▲")
(set-setting! 'diagnostic-info-sign "●")
(set-setting! 'diagnostic-hint-sign "·")

;; Whether killing and yanking in a window reach the system's clipboard
(set-setting! 'clipboard #t)

;; Whether the server, with your sessions, stays after the last window closes
(set-setting! 'keep-server-running #f)

;; Where buffers open, chosen by name, pattern or mode: "split-below", "panel-right",
;; "popup-bottom", "popup-float" and others. C-x w p shows or hides the popup.
;; (display-rule! 'help (list 'name "*help*") (list 'popup-float) 60 #t)
;; (display-rule! 'messages (list 'name "*messages*") (list 'popup-bottom) 30 #f)

;; Keys and commands of your own. Remove the semicolons to try these.
;; (bind-key "C-c s" 'save-buffer)
;; (define-command 'greet 'user "Say hello." "C-c g" (lambda (cx) (message! cx "Hello")))
;; (bind-key "C-c g" 'greet)
