;; The themes and settings Vyne ships, with their values taken from the owner's
;; design (docs/design/design-scheme.md). See docs/features/style.md.

(%document! "define-theme"
            "style"
            "name appearance faces"
            "Define a theme for a \"light\" or \"dark\" appearance, or replace the one of its name. Each face is a list: its name, then \"foreground\" or \"background\" each followed by a colour written #rrggbb, and \"weight\" followed by a number from \"100\" to \"900\", and \"scale\" followed by a size relative to the editor's from \"1.0\" to \"3.0\" (a client that draws lines of different heights uses it), and \"family\" followed by the name of a font family (such a client draws buffers' text in it), and any of \"bold\", \"italic\", \"underline\" and \"strikethrough\". The settings theme-light and theme-dark choose the themes used."
            "(define-theme 'plain 'dark\n  (list (list 'text 'foreground \"#ffffff\")\n        (list 'bg 'background \"#000000\")))")

;; By name, the appearance and the faces of each theme as it was declared.
(define %themes (hash))

(define (define-theme name appearance faces)
  (%define-theme! name appearance faces)
  (set! %themes
        (hash-insert %themes (%name name) (list (%name appearance) faces))))

(%document! "theme-names"
            "style"
            ""
            "Return the names of the themes there are, in order."
            "(theme-names)")

(define (theme-names)
  (sort (hash-keys->list %themes) string<?))

(%document! "derive-theme"
            "style"
            "name base faces"
            "Define a theme from another: it has the appearance and the faces of the theme named base, with those given here in place of its faces of the same names, and beside them. It is built from base as base is now."
            "(derive-theme 'midnight 'vyne-night\n  (list (list 'bg 'background \"#000000\")))")

(define (derive-theme name base faces)
  (define from (hash-try-get %themes (%name base)))
  (unless from
    (error "there is no theme" base))
  (define given (map (lambda (face) (%name (car face))) faces))
  (define kept
    (filter (lambda (face) (not (member (%name (car face)) given)))
            (cadr from)))
  (define-theme name (car from) (append kept faces)))

(%document! "set-face!"
            "style"
            "name . attributes"
            "Give a face this look in every theme, in place of what themes give it. The attributes are as in define-theme. With none, themes say again how it looks."
            "(set-face! 'current-line 'background \"#202830\")")

(define (set-face! name . attributes)
  (%set-face! name attributes))

(%document! "define-face"
            "style"
            "name . attributes"
            "Define a face, or the look of one in the themes that give it none. The attributes are as in define-theme. Themes and set-face! can give it another."
            "(define-face 'todo 'foreground \"#e5c07b\" 'bold)")

(define (define-face name . attributes)
  (%define-face! name attributes))

(%document! "font-lock!"
            "style"
            "name where pattern face . group"
            "Show the text a regular expression matches in a face, or with a group only that group of each match, replacing the rule of the same name. In place of the regular expression a procedure of the text of a line may be given, which returns a list of stretches, each a list of the character it starts at and the one it ends before; it runs beside typing. Where is (list \"mode\" mode), (list \"buffer\" buffer), (list \"pattern\" regexp) for buffers whose names match, or (list \"any\"). Rules are about one line at a time. The face must have a look: see define-face."
            "(font-lock! 'todo (list 'any) \"TODO\" 'prompt)")

(define (font-lock! name where pattern face . group)
  (unless (and (list? where) (not (null? where)))
    (error "font-lock! needs to know which buffers, such as (list \"any\"), not" where))
  (define kind (if (equal? (%name (car where)) "buffer") "name" (car where)))
  (define value (if (null? (cdr where)) "" (car (cdr where))))
  (cond
    [(procedure? pattern)
     (unless (null? group)
       (error "a procedure picks out its own text, and takes no group"))
     (%add-font-lock-procedure! name kind value face)
     (set! %lock-procedures (hash-insert %lock-procedures (%name name) pattern))]
    [else
     (%add-font-lock! name kind value pattern face (if (null? group) 0 (car group)))
     (set! %lock-procedures (hash-remove %lock-procedures (%name name)))]))

(%document! "remove-font-lock!"
            "style"
            "name"
            "Remove the rule of font lock of a name. If there is none, nothing happens."
            "(remove-font-lock! 'todo)")

(define (remove-font-lock! name)
  (%remove-font-lock! name)
  (set! %lock-procedures (hash-remove %lock-procedures (%name name))))

(%document! "define-setting"
            "style"
            "name value"
            "Define a setting that clients draw with, holding true or false, a whole number or a string, or give the one of its name this value, of whatever kind."
            "(define-setting 'gutter-columns 4)")

(define (define-setting name value)
  (%define-setting! name value))

;; What each setting is, as help says it.
(define %setting-descriptions (hash))

(%document! "document-setting!"
            "style"
            "name description"
            "Say what a setting is, for help, in place of anything said of it before. An empty description is an error."
            "(document-setting! 'font-size \"The size of the text, in pixels.\")")

(define (document-setting! name description)
  (if (equal? (trim description) "")
      (error "a setting needs a description:" name)
      (set! %setting-descriptions
            (hash-insert %setting-descriptions (%name name) description))))

(%document! "set-setting-for!"
            "style"
            "where name value"
            "Give a setting another value in some buffers: where is (list \"mode\" mode), (list \"buffer\" buffer) or (list \"pattern\" regexp) for buffers whose names match, or (list \"under\" directory) for those of files in a directory or below it. A buffer's rule counts before a directory's, the deepest first, that before a minor mode's, that before a major mode's, and that before a pattern's. Of Vyne's own settings only auto-pairs, code-lenses, comment-string, completion, completion-characters, cursor-blink, cursor-shape, cursorline, cursorline-unfocused, documentation-at-cursor, editing-state, fill-column, fold-markers, format-on-type, git-indicators, grammar, indent-guides, indent-unit, inlay-hints, inline-diagnostics, inline-diagnostics-lines, inline-diagnostics-style, language-servers, line-numbers, markdown-live, scroll-margin, self-insert, show-whitespace, signature-help, smart-indent, symbol-highlights, tab-width, wrap and wrap-keeps-indent can differ; any setting you define can, and buffer-setting reads it."
            "(set-setting-for! (list 'mode 'help-mode) 'line-numbers 'off)")

;; The grammar of each major mode that has one, which vyne health reads.
(define %mode-grammars (hash))

(define (set-setting-for! where name value)
  (when (and (equal? (%name name) "grammar") (equal? (%name (%local-kind where)) "mode"))
    (set! %mode-grammars
          (hash-insert %mode-grammars (%name (%local-value where)) (%name value))))
  (%set-local-setting! (%local-kind where) (%local-value where) name value))

(%document! "unset-setting-for!"
            "style"
            "where name"
            "Take back what set-setting-for! said for the same buffers and setting. If it said nothing, nothing happens."
            "(unset-setting-for! (list 'mode 'help-mode) 'line-numbers)")

(define (unset-setting-for! where name)
  (%unset-local-setting! (%local-kind where) (%local-value where) name))

(define (%local-kind where)
  (unless (and (list? where) (not (null? where)) (not (null? (cdr where))))
    (error "which buffers is a list such as (list \"mode\" \"text-mode\"), not" where))
  (if (equal? (%name (car where)) "buffer") "name" (car where)))

(define (%local-value where)
  (car (cdr where)))

(%document! "setting-documentation"
            "style"
            "name"
            "Return what document-setting! said of a setting, or #f."
            "(setting-documentation 'font-size)")

(define (setting-documentation name)
  (hash-try-get %setting-descriptions (%name name)))

(%document! "buffer-setting"
            "style"
            "cx name"
            "Return a setting's value in the command's buffer: what set-setting-for! says for it, or else the setting's value. A name that is not a setting is an error."
            "(buffer-setting cx 'line-numbers)")

(define (buffer-setting cx name)
  (%buffer-setting cx (%name name)))

(%document! "set-setting!"
            "style"
            "name value"
            "Change a setting. A name that is not a setting, a value of another kind than it holds, or a word or number it does not take, is an error and changes nothing."
            "(set-setting! 'font-size 16)")

(define (set-setting! name value)
  (%set-setting! name value))

(%document! "setting"
            "style"
            "name"
            "Return a setting's value. A name that is not a setting is an error."
            "(setting 'font-size)")

(define (setting name)
  (%setting name))

;; Settings. An empty font family is the platform's monospace font, or for the
;; interface the editor's font. Sizes are in pixels.
(define-setting 'theme-light 'vyne-day)
(define-setting 'theme-dark 'vyne-night)
(define-setting 'font-family "")
(define-setting 'font-weight 400)
;; "normal" or "italic".
(define-setting 'font-style 'normal)
;; Families to look in for characters the font lacks, separated by commas.
(define-setting 'font-fallbacks "")
;; OpenType features, such as "ss01, zero, cv05=2, calt=0", separated by commas.
(define-setting 'font-features "")
(define-setting 'interface-font-family "")
;; Zero is the editor's size.
(define-setting 'interface-font-size 0)
(define-setting 'font-size 14)
(define-setting 'line-height 24)
(define-setting 'ligatures #f)
;; "platform", "grayscale" or "subpixel". Empty is the platform's choice.
(define-setting 'text-rendering 'system)
;; Steps of a tenth by which text is shown larger, or smaller if negative.
(define-setting 'text-scale 0)
;; "block", "bar" or "underline".
(define-setting 'cursor-shape 'block)
;; The word the status line's state segment reads, which what gives keys a state sets
;; for each of its modes.
(define-setting 'editing-state "")
;; What of the cursor's line is marked: "row", "text", "number" or "off"; and whether
;; windows without the keyboard mark theirs too.
(define-setting 'cursorline 'row)
(define-setting 'cursorline-unfocused #f)
;; Beside each line: "absolute", "relative" to the cursor's line, or "off".
(define-setting 'line-numbers 'absolute)
;; Whether the cursor blinks, whether the window scrolls smoothly, whether spaces and tabs are marked, and how many columns
;; apart the lines through a line's indentation are, 0 for none.
(define-setting 'cursor-blink #f)
(define-setting 'smooth-scrolling #t)
(define-setting 'show-whitespace #f)
(define-setting 'indent-guides 0)
;; How many lines a window keeps above and below the cursor.
(define-setting 'scroll-margin 0)
;; Space around the text, in pixels.
(define-setting 'window-padding 4)
;; The columns before the line numbers, where signs are shown; never narrower than the
;; widest sign and a column after it.
(define-setting 'margin-width 2)
;; The window: whether it has a title bar, how opaque it is behind the text in percent,
;; whether what shows through is blurred, and its size as it opens, 0 for the usual one.
(define-setting 'title-bar #t)
;; Whether a window marks where in its buffer it is, and where a prompt is shown.
(define-setting 'scrollbar #f)
;; Whether each window has a line of tabs above its text.
(define-setting 'tab-line #t)
;; Whether each window has its status line, and the bar of workspaces is shown.
(define-setting 'status-line #t)
(define-setting 'status-line-style 'nano)
(define-setting 'status-line-position 'auto)
(define-setting 'workspace-line #t)
;; What a workspace reads in the bar.
(define-setting 'workspace-label "{number} {name}")
;; Whether lines longer than a window is wide go on to further rows.
(define-setting 'wrap #f)
(define-setting 'wrap-keeps-indent #t)
(define-setting 'fold-markers #f)
;; Whether Markdown is drawn as it reads while it is edited, in markdown-mode.
(define-setting 'markdown-live #t)
;; The grammar a buffer's text is parsed by, for its syntax; none if empty.
(define-setting 'grammar "")
;; Where grammars of your own are built; empty means a directory with Vyne's state.
(define-setting 'grammar-directory "")
;; Whether a grammar of Vyne's catalogue is fetched and built when a file wants it.
(define-setting 'grammar-fetching #t)
;; How a comment is written, with %s for what it holds; none if empty.
(define-setting 'comment-string "")
;; What one step of indentation is made of.
(define-setting 'indent-unit "    ")
;; How many columns apart tab stops are.
(define-setting 'tab-width 8)
;; The column that filling keeps lines within.
(define-setting 'fill-column 80)
;; The characters typed in pairs, two by two, and whether lines are indented around
;; brackets and where a grammar has no rules.
(define-setting 'auto-pairs "()[]{}\"\"")
(define-setting 'smart-indent #t)
;; Whether the keys of a repeat map work alone after a command of the map.
(define-setting 'repeat-mode #t)
;; Whether Vim's keys are used, as Evil provides them, and whether a key nothing is
;; bound to types its character.
(define-setting 'evil #f)
;; What Vim calls mapleader and maplocalleader: the keys that mappings of the user's
;; own begin with (evil-leader-bind, evil-local-leader-bind).
(define-setting 'evil-leader "SPC")
(define-setting 'evil-local-leader "M-SPC")
(define-setting 'self-insert #t)
;; Whether what is said of the chosen completion is shown under the candidates.
(define-setting 'completion-documentation #f)
;; Whether changes a language server asks for are shown before they are made.
(define-setting 'preview-server-changes #f)
(define-setting 'semantic-highlighting #t)
(define-setting 'prompt-position 'bottom)
(define-setting 'window-opacity 100)
(define-setting 'window-blur #f)
(define-setting 'window-width 0)
(define-setting 'window-height 0)
;; Whether the server goes on running when its last client has left.
(define-setting 'keep-server-running #f)
;; Whether the signature of the function being typed is shown in the message area.
(define-setting 'documentation-at-cursor #t)
;; Whether the other uses of what is at the cursor are marked as you pause.
(define-setting 'symbol-highlights #t)
;; Whether the keys that can follow a prefix are shown, and how long after it, in
;; milliseconds.
(define-setting 'which-key #t)
(define-setting 'which-key-delay 500)
;; How a prompt's input is matched against its candidates.
(define-setting 'matching-style 'words)
;; Whether prompts list what was chosen before first, the latest first.
(define-setting 'history-order #f)
(define-setting 'directory-view 'dired)
;; The files that make a directory the root of a project where no version control
;; does, separated by commas, and where the projects known are kept, empty meaning
;; with Vyne's state.
(define-setting 'project-markers
                "Cargo.toml,package.json,go.mod,pyproject.toml,pubspec.yaml,.project")
(define-setting 'project-state-directory "")
;; The shell that runs compile's command lines.
(define-setting 'compile-shell "/bin/sh")
(define-setting 'explorer-follow #t)
;; Whether answers to prompts are kept between runs of the server, in a file of the
;; state directory.
(define-setting 'save-history #f)
;; Whether language servers run for the files they serve.
(define-setting 'language-servers #t)
;; Whether what a language server says is written in the text, not only marked.
(define-setting 'inline-diagnostics #t)
(define-setting 'inline-diagnostics-lines 'all)
(define-setting 'inline-diagnostics-style 'end)
;; Whether what a language server offers beside lines is shown.
(define-setting 'code-lenses #t)
(define-setting 'inlay-hints #f)
;; Whether Git is asked about files, and the lines changed since the last commit
;; marked.
(define-setting 'git-indicators #t)
;; Whether the signature of a function is asked for as its arguments are typed.
(define-setting 'signature-help #t)
(define-setting 'format-on-type #f)
;; Whether completions are offered as a word is typed, and what words are made of
;; beside letters and digits.
(define-setting 'completion #t)
(define-setting 'completion-characters "_")
;; Whether each completion has a symbol for what it is.
(define-setting 'completion-icons #t)
;; Whether a library's file that is jumped to is opened read-only.
(define-setting 'read-only-libraries #t)
;; What is shown beside a line a language server says something of, for each severity.
(define-setting 'diagnostic-error-sign "✖")
(define-setting 'diagnostic-warning-sign "▲")
(define-setting 'diagnostic-info-sign "●")
(define-setting 'diagnostic-hint-sign "·")
(define-setting 'save-workspaces #t)
(define-setting 'session-restore 'ask)
;; Whether killing, copying and yanking reach the system's clipboard.
(define-setting 'clipboard #t)
(define-setting 'spacing 4)
(define-setting 'border-width 1)
(define-setting 'popup-radius 10)
(define-setting 'status-line-height 32)
(define-setting 'message-area-height 30)
(define-setting 'menu-row-height 28)
;; How many candidates of a prompt are shown at a time.
(define-setting 'candidate-rows 10)
;; The most windows that showing a buffer comes to, panels and popups aside.
(define-setting 'window-limit 2)

;; The last two faces of each theme are not in the design: the current match of a
;; search and the others near it, in colours the design has for merges.

;; A face by its foreground or background, with any attributes.
(define (%fore name colour . attributes)
  (append (list name "foreground" colour) attributes))

(define (%back name colour . attributes)
  (append (list name "background" colour) attributes))

;; The faces of the blame margin and of the card under a line: each piece of the margin has the
;; tint of its group (1 or 2, alternating) behind it; the card's rows have its fill.
(define (%blame tints hash who age pr new card muted info mark)
  (define (pieces n tint)
    (list (list (string-append "vc-blame-hash-" n) "foreground" hash "background" tint)
          (list (string-append "vc-blame-who-" n) "foreground" who "background" tint)
          (list (string-append "vc-blame-age-" n) "foreground" age "background" tint)
          (list (string-append "vc-blame-pr-" n) "foreground" pr "background" tint)
          (list (string-append "vc-blame-new-" n) "foreground" new "background" tint)))
  (append (pieces "1" (car tints)) (pieces "2" (cadr tints))
          (list (list "vc-card" "foreground" who "background" card)
                (list "vc-card-muted" "foreground" muted "background" card)
                (list "vc-card-info" "foreground" info "background" card)
                (list "vc-card-bold" "foreground" who "background" card "bold")
                ;; The start screen's title and the mark before it, larger than the text.
                (list "vc-title" "foreground" who "bold" "scale" "1.7")
                (list "vc-title-mark" "foreground" mark "scale" "1.7"))))

(define-theme "vyne-night" "dark"
  (append
  (list (%back "bg" "#0f1115")
        (%back "surface" "#151821")
        (%back "raised" "#1c2029")
        (%back "current-line" "#171b23")
        (%back "selection" "#22403a")
        (%back "menu" "#151821")
        (%back "menu-selected" "#1e2637")
        (%fore "prompt" "#f2c97d")
        (%fore "key" "#ffab7a")
        (%fore "border" "#262b36")
        (%fore "text" "#e4e7ee")
        (%fore "muted" "#a2aaba")
        (%fore "subtle" "#6f788a")
        (%fore "accent" "#6ee7a8")
        (%back "cursor" "#8cf0bc")
        (%fore "error" "#ff7a85")
        (%fore "warning" "#f2c97d")
        (%fore "info" "#74b8ff")
        (%fore "success" "#6ee7a8")
        (%fore "keyword" "#c7a0ff")
        (%fore "function" "#74b8ff")
        (%fore "type" "#5fdccd")
        (%fore "string" "#bfe085")
        (%fore "number" "#ffab7a")
        (%fore "comment" "#868fa2")
        (%fore "code-lens" "#868fa2")
        (%fore "fold-marker" "#6f788a")
        (%fore "inlay-hint" "#868fa2")
        (%back "diff-heading" "#151821")
        (%back "symbol-highlight" "#1e2637")
        (%back "diff-added" "#132b22")
        (%back "diff-removed" "#331c24")
        (%back "diff-added-word" "#1f4a37" "underline")
        (%back "diff-removed-word" "#5c2a36" "underline")
        (%fore "git-added" "#6ee7a8")
        (%fore "git-changed" "#f2c97d")
        (%fore "git-removed" "#ff7a85")
        (%back "merge-ours" "#142439")
        (%back "merge-base" "#1d212a")
        (%back "merge-theirs" "#2a2140")
        (%fore "terminal-black" "#6f788a")
        (%fore "terminal-red" "#ff7a85")
        (%fore "terminal-green" "#6ee7a8")
        (%fore "terminal-yellow" "#f2c97d")
        (%fore "terminal-blue" "#74b8ff")
        (%fore "terminal-magenta" "#c7a0ff")
        (%fore "terminal-cyan" "#5fdccd")
        (%fore "terminal-white" "#e4e7ee")
        (%fore "terminal-bright-black" "#868fa2")
        (%fore "terminal-bright-red" "#ff7a85")
        (%fore "terminal-bright-green" "#6ee7a8")
        (%fore "terminal-bright-yellow" "#f2c97d")
        (%fore "terminal-bright-blue" "#74b8ff")
        (%fore "terminal-bright-magenta" "#c7a0ff")
        (%fore "terminal-bright-cyan" "#5fdccd")
        (%fore "terminal-bright-white" "#e4e7ee")
        ;; The design has no yellow behind text: a plain one stands in.
        (%back "terminal-on-black" "#1c2029")
        (%back "terminal-on-red" "#5c2a36")
        (%back "terminal-on-green" "#1f4a37")
        (%back "terminal-on-yellow" "#1d212a")
        (%back "terminal-on-blue" "#142439")
        (%back "terminal-on-magenta" "#2a2140")
        (%back "terminal-on-cyan" "#22403a")
        (%back "terminal-on-white" "#1e2637")
        (list "terminal-bold" "bold")
        (%fore "mention" "#ff9ecf" "bold")
        (%fore "ui-heading" "#e4e7ee" "bold")
        (list "status-badge" "foreground" "#0f1115" "background" "#6f788a")
        (list "status-badge-modified" "foreground" "#0f1115" "background" "#f2c97d")
        (list "status-badge-read-only" "foreground" "#0f1115" "background" "#74b8ff")
        (list "status-name" "bold")
        (%fore "status-branch" "#6f788a")
        (list "vc-keycap" "foreground" "#ffab7a" "background" "#1c2029")
        ;; A state as a chip with a border in its own colour, as the design's lists have them.
        (list "chip-success" "foreground" "#6ee7a8" "background" "#132b22")
        (list "chip-warning" "foreground" "#f2c97d" "background" "#1c2029")
        (list "chip-info" "foreground" "#74b8ff" "background" "#142439")
        (list "chip-error" "foreground" "#ff7a85" "background" "#2a1a20")
        (list "chip-muted" "foreground" "#868fa2" "background" "#1c2029")
        (%fore "vc-heading" "#74b8ff" "bold")
        (%fore "agenda-todo" "#ff7a85" "bold")
        (%fore "agenda-next" "#f2c97d" "bold")
        (%fore "agenda-done" "#6ee7a8" "bold")
        (%fore "agenda-day" "#74b8ff" "bold")
        (%fore "agenda-today" "#ffab7a" "bold")
        (%fore "agenda-sub" "#c7a0ff" "bold")
        (%fore "agenda-tag" "#5fdccd")
        (%fore "agenda-time" "#a2aaba")
        (%fore "agenda-muted" "#6f788a")
        (%fore "agenda-warning" "#f2c97d")
        (%fore "agenda-late" "#ff7a85")
        (%back "agenda-panel" "#151821")
        (%fore "link" "#74b8ff" "underline")
        (%fore "markdown-live-bullet" "#6ee7a8")
        (%fore "markdown-live-task" "#6ee7a8")
        (%fore "markdown-live-quote" "#6f788a")
        (%fore "markdown-live-fence" "#6f788a")
        (%fore "markdown-live-table" "#6f788a")
        (%fore "markdown-live-link-missing" "#ff7a85" "underline")
        (%back "markdown-live-code-block" "#151821")
        (%fore "compile-place" "#74b8ff" "underline")
        (%fore "diagnostic-error" "#ff7a85" "underline")
        (%fore "diagnostic-warning" "#f2c97d" "underline")
        (%fore "diagnostic-info" "#74b8ff" "underline")
        (%fore "diagnostic-unused" "#868fa2" "underline")
        (%fore "misspelling" "#f2c97d" "underline")
        (%back "isearch" "#2a2140" "underline")
        (%back "lazy-highlight" "#142439"))
  (%blame (list "#151821" "#1a1f2b") "#ffab7a" "#e4e7ee" "#6f788a" "#74b8ff" "#f2c97d"
          "#151821" "#6f788a" "#74b8ff" "#6ee7a8")))

(define-theme "vyne-day" "light"
  (append
  (list (%back "bg" "#ffffff")
        (%back "surface" "#f5f6f8")
        (%back "raised" "#eef0f4")
        (%back "current-line" "#f2f4f7")
        (%back "selection" "#cdeedd")
        (%back "menu" "#f5f6f8")
        (%back "menu-selected" "#e3ecfd")
        (%fore "prompt" "#805000")
        (%fore "key" "#9a420a")
        (%fore "border" "#e1e4ea")
        (%fore "text" "#1a1e27")
        (%fore "muted" "#4b5365")
        (%fore "subtle" "#737c8d")
        (%fore "accent" "#0f7048")
        (%back "cursor" "#0f7a4d")
        (%fore "error" "#b4232c")
        (%fore "warning" "#805000")
        (%fore "info" "#1857b0")
        (%fore "success" "#0f7048")
        (%fore "keyword" "#6f35b0")
        (%fore "function" "#1857b0")
        (%fore "type" "#0a655f")
        (%fore "string" "#43650a")
        (%fore "number" "#9a420a")
        (%fore "comment" "#5a6272")
        (%fore "code-lens" "#5a6272")
        (%fore "fold-marker" "#737c8d")
        (%fore "inlay-hint" "#5a6272")
        (%back "diff-heading" "#f5f6f8")
        (%back "symbol-highlight" "#e3ecfd")
        (%back "diff-added" "#dff3e6")
        (%back "diff-removed" "#fbe3e4")
        (%back "diff-added-word" "#aadfbd" "underline")
        (%back "diff-removed-word" "#f3b9bd" "underline")
        (%fore "git-added" "#0f7048")
        (%fore "git-changed" "#805000")
        (%fore "git-removed" "#b4232c")
        (%back "merge-ours" "#e5effd")
        (%back "merge-base" "#edeef1")
        (%back "merge-theirs" "#efe5fb")
        (%fore "terminal-black" "#737c8d")
        (%fore "terminal-red" "#b4232c")
        (%fore "terminal-green" "#0f7048")
        (%fore "terminal-yellow" "#805000")
        (%fore "terminal-blue" "#1857b0")
        (%fore "terminal-magenta" "#6f35b0")
        (%fore "terminal-cyan" "#0a655f")
        (%fore "terminal-white" "#1a1e27")
        (%fore "terminal-bright-black" "#5a6272")
        (%fore "terminal-bright-red" "#b4232c")
        (%fore "terminal-bright-green" "#0f7048")
        (%fore "terminal-bright-yellow" "#805000")
        (%fore "terminal-bright-blue" "#1857b0")
        (%fore "terminal-bright-magenta" "#6f35b0")
        (%fore "terminal-bright-cyan" "#0a655f")
        (%fore "terminal-bright-white" "#1a1e27")
        (%back "terminal-on-black" "#eef0f4")
        (%back "terminal-on-red" "#f3b9bd")
        (%back "terminal-on-green" "#aadfbd")
        (%back "terminal-on-yellow" "#edeef1")
        (%back "terminal-on-blue" "#e5effd")
        (%back "terminal-on-magenta" "#efe5fb")
        (%back "terminal-on-cyan" "#cdeedd")
        (%back "terminal-on-white" "#e3ecfd")
        (list "terminal-bold" "bold")
        (%fore "mention" "#96135f" "bold")
        (%fore "ui-heading" "#1a1e27" "bold")
        (list "status-badge" "foreground" "#ffffff" "background" "#737c8d")
        (list "status-badge-modified" "foreground" "#ffffff" "background" "#805000")
        (list "status-badge-read-only" "foreground" "#ffffff" "background" "#1857b0")
        (list "status-name" "bold")
        (%fore "status-branch" "#737c8d")
        (list "vc-keycap" "foreground" "#9a420a" "background" "#eef0f4")
        (list "chip-success" "foreground" "#0f7048" "background" "#e2f5ea")
        (list "chip-warning" "foreground" "#805000" "background" "#fbf3df")
        (list "chip-info" "foreground" "#1857b0" "background" "#e5effd")
        (list "chip-error" "foreground" "#b4232c" "background" "#fbe5e7")
        (list "chip-muted" "foreground" "#5d6679" "background" "#eef0f4")
        (%fore "vc-heading" "#1857b0" "bold")
        (%fore "agenda-todo" "#b4232c" "bold")
        (%fore "agenda-next" "#805000" "bold")
        (%fore "agenda-done" "#0f7048" "bold")
        (%fore "agenda-day" "#1857b0" "bold")
        (%fore "agenda-today" "#9a420a" "bold")
        (%fore "agenda-sub" "#6b3fb0" "bold")
        (%fore "agenda-tag" "#0a655f")
        (%fore "agenda-time" "#5d6679")
        (%fore "agenda-muted" "#737c8d")
        (%fore "agenda-warning" "#805000")
        (%fore "agenda-late" "#b4232c")
        (%back "agenda-panel" "#f5f6f8")
        (%fore "link" "#1857b0" "underline")
        (%fore "markdown-live-bullet" "#0f7048")
        (%fore "markdown-live-task" "#0f7048")
        (%fore "markdown-live-quote" "#737c8d")
        (%fore "markdown-live-fence" "#737c8d")
        (%fore "markdown-live-table" "#737c8d")
        (%fore "markdown-live-link-missing" "#b4232c" "underline")
        (%back "markdown-live-code-block" "#f5f6f8")
        (%fore "compile-place" "#1857b0" "underline")
        (%fore "diagnostic-error" "#b4232c" "underline")
        (%fore "diagnostic-warning" "#805000" "underline")
        (%fore "diagnostic-info" "#1857b0" "underline")
        (%fore "diagnostic-unused" "#5a6272" "underline")
        (%fore "misspelling" "#805000" "underline")
        (%back "isearch" "#efe5fb" "underline")
        (%back "lazy-highlight" "#e5effd"))
  (%blame (list "#f5f6f8" "#eef0f4") "#9a420a" "#1a1e27" "#737c8d" "#1857b0" "#805000"
          "#f5f6f8" "#737c8d" "#1857b0" "#0f7048")))

;; What Markdown marks, where it is shown formatted: see set-markdown-text!.
;; A state as a chip: for a theme that has none of its own, the colours of the night theme.
(define-face 'chip-success 'foreground "#6ee7a8" 'background "#132b22")
(define-face 'chip-warning 'foreground "#f2c97d" 'background "#1c2029")
(define-face 'chip-info 'foreground "#74b8ff" 'background "#142439")
(define-face 'chip-error 'foreground "#ff7a85" 'background "#2a1a20")
(define-face 'chip-muted 'foreground "#868fa2" 'background "#1c2029")
;; The nano status line's faces, for a theme that has none of its own: a badge dark enough
;; for white, and a grey that reads on light and dark.
(define-face 'status-badge 'foreground "#ffffff" 'background "#6f788a")
(define-face 'status-badge-modified 'foreground "#0f1115" 'background "#f2c97d")
(define-face 'status-badge-read-only 'foreground "#0f1115" 'background "#74b8ff")
(define-face 'status-name 'bold)
(define-face 'status-branch 'foreground "#7b8496")
;; The agenda's faces, and those of a heading's keyword in notes and Org files, for a theme
;; that has none of its own: the colours of the night theme.
(define-face 'agenda-todo 'foreground "#ff7a85" 'bold)
(define-face 'agenda-next 'foreground "#f2c97d" 'bold)
(define-face 'agenda-done 'foreground "#6ee7a8" 'bold)
(define-face 'agenda-day 'foreground "#74b8ff" 'bold)
(define-face 'agenda-today 'foreground "#ffab7a" 'bold)
(define-face 'agenda-sub 'foreground "#c7a0ff" 'bold)
(define-face 'agenda-tag 'foreground "#5fdccd")
(define-face 'agenda-time 'foreground "#a2aaba")
(define-face 'agenda-muted 'foreground "#6f788a")
(define-face 'agenda-warning 'foreground "#f2c97d")
(define-face 'agenda-late 'foreground "#ff7a85")
(define-face 'agenda-panel 'background "#151821")
;; The faces of the blame margin, its card and the start screen's title, for a theme that has none
;; of its own: the colours of the night theme.
(for-each
 (lambda (face) (apply define-face face))
 (%blame (list "#151821" "#1a1f2b") "#ffab7a" "#e4e7ee" "#6f788a" "#74b8ff" "#f2c97d"
         "#151821" "#6f788a" "#74b8ff" "#6ee7a8"))
;; Markdown drawn as it reads: the levels of headings, and what is drawn for the rest in a
;; theme that has none of its own, in the colours of the night theme.
(define-face 'markdown-live-h1 'bold 'scale "1.6")
(define-face 'markdown-live-h2 'bold 'scale "1.4")
(define-face 'markdown-live-h3 'bold 'scale "1.2")
(define-face 'markdown-live-h4 'bold 'scale "1.1")
(define-face 'markdown-live-h5 'bold 'scale "1.0")
(define-face 'markdown-live-h6 'bold 'scale "1.0")
(define-face 'markdown-live-emphasis 'italic)
(define-face 'markdown-live-strong 'bold)
(define-face 'markdown-live-strike 'strikethrough)
(define-face 'markdown-live-bullet 'foreground "#6ee7a8")
(define-face 'markdown-live-task 'foreground "#6ee7a8")
(define-face 'markdown-live-quote 'foreground "#6f788a")
(define-face 'markdown-live-fence 'foreground "#6f788a")
(define-face 'markdown-live-table 'foreground "#6f788a")
(define-face 'markdown-live-table-header 'bold)
(define-face 'markdown-live-link-missing 'foreground "#ff7a85" 'underline)
(define-face 'markdown-live-code-block 'background "#151821")
(define-face 'markdown-heading 'bold)
(define-face 'markdown-strong 'bold)
(define-face 'markdown-emphasis 'italic)
;; The levels of `#` headings in a Markdown file, larger in the app's window.
(define-face 'syntax.title.markup.h1 'scale "1.4")
(define-face 'syntax.title.markup.h2 'scale "1.2")
;; The same two levels where Markdown is shown formatted, and the sections of *help*.
(define-face 'markdown-h1 'scale "1.4")
(define-face 'markdown-h2 'scale "1.2")
(define-face 'help-heading 'bold 'scale "1.2")
;; What a language server says is not to be used any more.
(define-face 'deprecated 'strikethrough)

(document-setting! 'theme-light
                   "The theme used when the system's appearance is light.")
(document-setting! 'theme-dark
                   "The theme used when the system's appearance is dark.")
(document-setting! 'font-family
                   "The editor font, by name; empty for the platform's monospace font.")
(document-setting! 'font-style
                   "Whether the text is upright or slanted: normal or italic.")
(document-setting! 'font-weight
                   "The weight of the editor font, from 100, thin, to 900, black.")
(document-setting! 'font-fallbacks
                   "Fonts tried for characters the editor font lacks, separated by commas.")
(document-setting! 'font-features
                   "OpenType features of the fonts, such as ss01, zero or cv05=2, separated by commas.")
(document-setting! 'interface-font-family
                   "The font of menus and the status line, by name; empty for the editor font.")
(document-setting! 'interface-font-size
                   "The size of the interface font, in pixels; 0 for the editor's.")
(document-setting! 'font-size
                   "The size of the editor font, in pixels.")
(document-setting! 'line-height
                   "The height of a line of text, in pixels; raised if the font would not fit.")
(document-setting! 'ligatures
                   "Whether fonts may join characters.")
(document-setting! 'text-rendering
                   "How text is smoothed: grayscale, subpixel, or empty for the system's choice.")
(document-setting! 'text-scale
                   "Steps of a tenth by which text is shown larger, or smaller if negative, from -10 to 10.")
(document-setting! 'cursor-shape
                   "The shape of the cursor: block, bar or underline.")
(document-setting! 'editing-state
                   "What the status line's state segment reads, as Evil sets it for the mode of each of its states. Empty shows nothing.")
(document-setting! 'cursorline
                   "What of the cursor's line is drawn in the face current-line: row, text, number or off.")
(document-setting! 'line-numbers
                   "What is shown beside each line: absolute, relative to the cursor's line, or off.")
(document-setting! 'cursorline-unfocused
                   "Whether windows without the keyboard mark their cursor's line too.")
(document-setting! 'cursor-blink
                   "Whether the cursor blinks.")
(document-setting! 'smooth-scrolling
                   "Whether the window scrolls by parts of a line, and slides when it jumps.")
(document-setting! 'show-whitespace
                   "Whether spaces and tabs are marked.")
(document-setting! 'indent-guides
                   "How many columns apart lines are drawn through a line's indentation, from 0, which draws none, to 16.")
(document-setting! 'scroll-margin
                   "How many lines a window keeps above and below the cursor as it moves, as far as the window is high and the text goes.")
(document-setting! 'window-padding
                   "The space above and left of the text, in pixels.")
(document-setting! 'margin-width
                   "How many columns the margin before the line numbers takes, where signs such as diagnostics' are shown, from 0 to 16. It is never narrower than the widest sign set and a column after it.")
(document-setting! 'title-bar
                   "Whether the window has a title bar with its buttons.")
(document-setting! 'grammar
                   "The grammar the text of a buffer is parsed by, such as \"rust\", which colours it by its syntax. It is meant to differ by mode or buffer, with set-setting-for!; empty means none.")
(document-setting! 'grammar-fetching
                   "Whether opening a file of a language whose grammar is in Vyne's catalogue, and not yet built, fetches its source and compiles it beside the editor. A grammar is native code from its repository, at the commit Helix names, and runs with all of your permissions. Off, M-x install-grammar builds one when asked.")
(document-setting! 'grammar-directory
                   "The directory where grammars of your own are fetched and built, by its whole path. Empty means the grammars directory where Vyne keeps its state.")
(document-setting! 'indent-unit
                   "What one step of indentation is made of: spaces, as many as are written, or a tab. With spaces, TAB inserts them rather than a tab. A file's .editorconfig counts before what is set for its mode.")
(document-setting! 'tab-width
                   "How many columns apart tab stops are, from 1 to 16, which is how wide a tab is shown. A file's .editorconfig counts before what is set for its mode.")
(document-setting! 'fill-column
                   "The column no line is to go past when fill-paragraph, or gq in Evil, breaks the lines of a paragraph anew, from 1 to 1000. It can differ by mode or buffer.")
(document-setting! 'comment-string
                   "How a comment is written, with %s for what it holds, such as \"// %s\" or \"/* %s */\": what toggle-comment adds and takes away. It is meant to differ by mode or buffer, with set-setting-for!; empty means none.")
(document-setting! 'fold-markers
                   "Whether the margin marks each line that starts a part that may be folded with a triangle, pointing down where it is open and right where it is folded, and a click on it opens or closes the fold. A line with a diagnostic's or a plugin's sign shows that instead. Without a grammar, or where its parts name none, the lines indented under another are the parts; those a language server names are not marked. It needs margin-width of 1 or more and can differ by mode or buffer.")
(document-setting! 'wrap-keeps-indent
                   "Whether the rows a wrapped line goes on to start where its text does: after its indentation and, for a list item or a comment, after the marker or the comment string (up to half the window's width). It can differ by mode or buffer.")
(document-setting! 'wrap
                   "Whether a line longer than its window is wide goes on to further rows, parted after a space where it can be. It can differ by mode or buffer.")
(document-setting! 'markdown-live
                   "Whether a buffer in markdown-mode is drawn as it reads: headings larger with their marks hidden, bullets, check boxes, emphasis and links without their marks, and tables in bordered columns, aligned as their colons say, which stay drawn while a cell is edited, and [[links]] to notes as the words they show. The marks of a line show where the cursor or a selection is, and a table or code block shows as written while it holds one. It can differ by buffer; markdown-live-toggle turns it off or on in one.")
(document-setting! 'scrollbar
                   "Whether a window with more lines than it shows marks at its right edge which of them are shown. The mark cannot be dragged.")
(document-setting! 'tab-line
                   "Whether each window has a line of tabs above its text, one for each buffer it has shown, in a client that draws them. toggle-tab-line turns it off or on.")
(document-setting! 'status-line
                   "Whether each window has a status line. Without it, a line is still left between windows one above the other.")
(document-setting! 'status-line-style
                   "How the status line looks: nano, a quiet bar as N Λ N O Emacs has it, with a badge (RW, RO or **), the buffer's name, its mode and branch, and the cursor's line and column, counted from 0; or classic, with the project, the Git changes, the language server and the encoding too.")
(document-setting! 'status-line-position
                   "Where each window's status line is: top, bottom, or auto, which is top for the nano style and bottom for the classic one.")
(document-setting! 'workspace-line
                   "Whether the bar of workspaces is shown, once there are two or more, in a client that draws it. toggle-workspace-line turns it off or on.")
(document-setting! 'workspace-label
                   "What a workspace reads in the bar, with {number} for its place there and {name} for its name. Empty reads the same as \"{number} {name}\".")
(document-setting! 'prompt-position
                   "Where a prompt and its candidates are shown: bottom, below the windows, or top, above them.")
(document-setting! 'window-opacity
                   "How opaque the window is behind the text, in percent, from 20 to 100.")
(document-setting! 'window-blur
                   "Whether what shows through a window that is not opaque is blurred.")
(document-setting! 'window-width
                   "How wide a window opens, in pixels; 0 for the usual width.")
(document-setting! 'window-height
                   "How high a window opens, in pixels; 0 for the usual height.")
(document-setting! 'keep-server-running
                   "Whether the server goes on running, with your sessions, after the last client leaves.")
(document-setting! 'symbol-highlights
                   "Whether, as you pause, the other places in the buffer that use what is at the cursor are marked, where a language server says them.")
(document-setting! 'documentation-at-cursor
                   "Whether the message area describes what is at the cursor: the function being typed in a Scheme call, and what a language server says where you pause.")
(document-setting! 'which-key
                   "Whether the keys that can follow a prefix are listed after a pause.")
(document-setting! 'which-key-delay
                   "How long after a prefix the keys that can follow it are listed, in milliseconds.")
(document-setting! 'matching-style
                   "How prompts match what is typed: words, prefix, substring, regexp or flex.")
(document-setting! 'clipboard
                   "Whether killing, copying and yanking reach the system's clipboard, in a window.")
(document-setting! 'save-history
                   "Whether answers to prompts are saved, and are there the next time Vyne runs.")
(document-setting! 'diagnostic-error-sign
                   "The symbol beside a line a language server finds an error on. An empty string shows none.")
(document-setting! 'diagnostic-warning-sign
                   "The symbol beside a line with a warning. An empty string shows none.")
(document-setting! 'diagnostic-info-sign
                   "The symbol beside a line with a note. An empty string shows none.")
(document-setting! 'diagnostic-hint-sign
                   "The symbol beside a line with a hint. An empty string shows none.")
(document-setting! 'language-servers
                   "Whether language servers run for the files they serve. A server may run a project's own code.")
(document-setting! 'inline-diagnostics
                   "Whether what a language server says is written in the text: briefly at the end of each line, and in full under the cursor's line.")
(document-setting! 'inline-diagnostics-lines
                   "Which lines inline diagnostics are written on: all, each briefly and the cursor's in full, or current, the cursor's only.")
(document-setting! 'inline-diagnostics-style
                   "Where inline diagnostics are written: end, briefly at the end of each line and in full under the cursor's, or under, each in full on rows of their own under its line with a mark pointing at its column.")
(document-setting! 'inlay-hints
                   "Whether what a language server would say of the code, such as the types of names and the names of arguments, is written within the lines, or in a window that wraps them at their ends. The command toggle-inlay-hints turns it on and off for one buffer.")
(document-setting! 'git-indicators
                   "Whether Git is asked about the files shown: the lines added, changed and removed since the last commit are marked beside their numbers, and the status line says the branch. Nothing a repository's configuration names is run.")
(document-setting! 'code-lenses
                   "Whether what a language server offers beside lines, such as running a test there, is shown at their ends.")
(document-setting! 'format-on-type
                   "Whether a language server lays out what you have just typed, after the characters it names, such as a new line or a closing bracket. Its changes are undone on their own.")
(document-setting! 'signature-help
                   "Whether the signature of a function is shown as its arguments are typed, where a language server gives it. The command signature-help asks for it either way.")
(document-setting! 'completion
                   "Whether completions of the word at the cursor are offered as it is typed. The command complete offers them either way.")
(document-setting! 'auto-pairs
                   "The characters typed in pairs, each opening one followed by its closing one: typing the first adds the second, or goes around a selection, typing the second goes over one that is there, and Backspace between them takes both. Empty for none. It can differ by mode or buffer.")
(document-setting! 'smart-indent
                   "Whether a line is indented again as a closing bracket is typed at its start, a line broken between brackets gives the closing one its own line, and Return indents where a grammar has no rules. It can differ by mode or buffer.")
(document-setting! 'evil
                   "Whether Vim's way of editing is used, in the buffers visited from then on. The command evil-mode turns it on or off in every buffer at once.")
(document-setting! 'evil-leader
                   "The key that begins Evil's leader keys, as bind-key writes it. evil-leader-bind reads it and moves Evil's own leader keys to it, so set it before calling that.")
(document-setting! 'evil-local-leader
                   "The key that begins the keys evil-local-leader-bind binds in a mode, as bind-key writes it. It is read as each is bound, so set it before them.")
(document-setting! 'repeat-mode
                   "Whether repeat maps work: after a command of a map has run, the map's keys alone run its commands until any other key is pressed.")
(document-setting! 'self-insert
                   "Whether a key that nothing is bound to types its character into the buffer. Evil turns it off in the states whose keys are commands. It can differ by mode or buffer.")
(document-setting! 'read-only-libraries
                   "Whether a file a language server has you go to is opened read-only when it is a library's: one a package manager or a toolchain keeps, or one outside the project you came from. toggle-read-only, C-x C-q, lets it be changed.")
(document-setting! 'completion-documentation
                   "Whether what a language server says of the chosen completion is shown under the candidates, formatted, in a few rows.")
(document-setting! 'preview-server-changes
                   "Whether the changes a language server asks for, as in renaming, formatting and code actions, are shown as a diff and made only once you say so.")
(document-setting! 'semantic-highlighting
                   "Whether text is coloured by what a language server says each part of it is, over the colours of its grammar.")
(document-setting! 'completion-icons
                   "Whether each completion in the list at the cursor has a symbol before it that says what it is, such as a function or a file.")
(document-setting! 'completion-characters
                   "The characters beside letters and digits that the words offered as completions are made of.")
(document-setting! 'save-workspaces
                   "Whether workspaces, with their windows and files, are there again the next time Vyne runs.")
(document-setting! 'session-restore
                   "Whether the session of the last run, with its workspaces, windows and files, is brought back when Vyne starts: ask offers it on the start screen, always brings it back at once, never leaves it to session-restore.")
(document-setting! 'directory-view
                   "What opening a directory shows: dired, a listing, or explorer, a tree in a panel.")
(document-setting! 'explorer-follow
                   "Whether the explorer, while on screen, moves to the file you come to.")
(document-setting! 'project-markers
                   "Files that make their directory a project's root where no version control does, separated by commas.")
(document-setting! 'compile-shell
                   "The shell that runs the command lines of compile, by name or by path. It is given -c and the line, as sh, bash, zsh and fish take them.")
(document-setting! 'project-state-directory
                   "Where the known projects and trusted settings files are kept; empty means with Vyne's state.")
(document-setting! 'history-order
                   "Whether prompts list the choices made before first, the latest first.")
(document-setting! 'spacing
                   "The unit of space between parts of the window, in pixels.")
(document-setting! 'border-width
                   "The width of borders, in pixels.")
(document-setting! 'popup-radius
                   "How round the corners of popups are, in pixels.")
(document-setting! 'status-line-height
                   "The height of the status line, in pixels.")
(document-setting! 'message-area-height
                   "The height of the message area, in pixels.")
(document-setting! 'menu-row-height
                   "The height of a row in lists and menus, in pixels.")
(document-setting! 'candidate-rows
                   "How many choices a prompt shows at a time, from 1 to 100.")
(document-setting! 'window-limit
                   "How many windows showing a buffer comes to at most, panels and popups aside, from 1 to 16. At that many, a buffer meant for a window of its own takes one there is, never the first, at the left or the top. Windows you split off or ask for are not limited.")
