;; The themes and settings Vyne ships, with their values taken from the owner's
;; design (docs/design/design-scheme.md). See docs/features/style.md.

(%document! "define-theme"
            "style"
            "name appearance faces"
            "Define a theme for a \"light\" or \"dark\" appearance, or replace the one of its name. Each face is a list: its name, then \"foreground\" or \"background\" each followed by a colour written #rrggbb, and \"weight\" followed by a number from \"100\" to \"900\", and any of \"bold\", \"italic\" and \"underline\". The settings theme-light and theme-dark choose the themes used."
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
            "Give a setting another value in some buffers: where is (list \"mode\" mode), (list \"buffer\" buffer) or (list \"pattern\" regexp) for buffers whose names match. A buffer's rule counts before a minor mode's, that before a major mode's, and that before a pattern's. Of Vyne's own settings only cursor-shape, cursorline, cursorline-unfocused, documentation-at-cursor and line-numbers can differ; any setting you define can, and buffer-setting reads it."
            "(set-setting-for! (list 'mode 'help-mode) 'line-numbers 'off)")

(define (set-setting-for! where name value)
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
(define-setting 'line-height 22)
(define-setting 'ligatures #f)
;; "platform", "grayscale" or "subpixel". Empty is the platform's choice.
(define-setting 'text-rendering 'system)
;; Steps of a tenth by which text is shown larger, or smaller if negative.
(define-setting 'text-scale 0)
;; "block", "bar" or "underline".
(define-setting 'cursor-shape 'block)
;; What of the cursor's line is marked: "row", "text", "number" or "off"; and whether
;; windows without the keyboard mark theirs too.
(define-setting 'cursorline 'row)
(define-setting 'cursorline-unfocused #f)
;; Beside each line: "absolute", "relative" to the cursor's line, or "off".
(define-setting 'line-numbers 'absolute)
;; Whether the cursor blinks, whether spaces and tabs are marked, and how many columns
;; apart the lines through a line's indentation are, 0 for none.
(define-setting 'cursor-blink #f)
(define-setting 'show-whitespace #f)
(define-setting 'indent-guides 0)
;; How many lines a window keeps above and below the cursor.
(define-setting 'scroll-margin 0)
;; Space around the text, in pixels.
(define-setting 'window-padding 4)
;; The window: whether it has a title bar, how opaque it is behind the text in percent,
;; whether what shows through is blurred, and its size as it opens, 0 for the usual one.
(define-setting 'title-bar #t)
;; Whether a window marks where in its buffer it is, and where a prompt is shown.
(define-setting 'scrollbar #f)
;; Whether lines longer than a window is wide go on to further rows.
(define-setting 'wrap #f)
(define-setting 'prompt-position 'bottom)
(define-setting 'window-opacity 100)
(define-setting 'window-blur #f)
(define-setting 'window-width 0)
(define-setting 'window-height 0)
;; Whether the server goes on running when its last client has left.
(define-setting 'keep-server-running #f)
;; Whether the signature of the function being typed is shown in the message area.
(define-setting 'documentation-at-cursor #t)
;; Whether the keys that can follow a prefix are shown, and how long after it, in
;; milliseconds.
(define-setting 'which-key #t)
(define-setting 'which-key-delay 500)
;; How a prompt's input is matched against its candidates.
(define-setting 'matching-style 'words)
;; Whether prompts list what was chosen before first, the latest first.
(define-setting 'history-order #f)
(define-setting 'directory-view 'dired)
(define-setting 'explorer-follow #t)
;; Whether answers to prompts are kept between runs of the server, in a file of the
;; state directory.
(define-setting 'save-history #f)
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

;; The last two faces of each theme are not in the design: the current match of a
;; search and the others near it, in colours the design has for merges.

;; A face by its foreground or background, with any attributes.
(define (%fore name colour . attributes)
  (append (list name "foreground" colour) attributes))

(define (%back name colour . attributes)
  (append (list name "background" colour) attributes))

(define-theme "vyne-night" "dark"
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
        (%back "diff-added" "#132b22")
        (%back "diff-removed" "#331c24")
        (%back "diff-added-word" "#1f4a37" "underline")
        (%back "diff-removed-word" "#5c2a36" "underline")
        (%back "merge-ours" "#142439")
        (%back "merge-base" "#1d212a")
        (%back "merge-theirs" "#2a2140")
        (%fore "mention" "#ff9ecf" "bold")
        (%fore "link" "#74b8ff" "underline")
        (%back "isearch" "#2a2140" "underline")
        (%back "lazy-highlight" "#142439")))

(define-theme "vyne-day" "light"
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
        (%back "diff-added" "#dff3e6")
        (%back "diff-removed" "#fbe3e4")
        (%back "diff-added-word" "#aadfbd" "underline")
        (%back "diff-removed-word" "#f3b9bd" "underline")
        (%back "merge-ours" "#e5effd")
        (%back "merge-base" "#edeef1")
        (%back "merge-theirs" "#efe5fb")
        (%fore "mention" "#96135f" "bold")
        (%fore "link" "#1857b0" "underline")
        (%back "isearch" "#efe5fb" "underline")
        (%back "lazy-highlight" "#e5effd")))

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
(document-setting! 'cursorline
                   "What of the cursor's line is drawn in the face current-line: row, text, number or off.")
(document-setting! 'line-numbers
                   "What is shown beside each line: absolute, relative to the cursor's line, or off.")
(document-setting! 'cursorline-unfocused
                   "Whether windows without the keyboard mark their cursor's line too.")
(document-setting! 'cursor-blink
                   "Whether the cursor blinks.")
(document-setting! 'show-whitespace
                   "Whether spaces and tabs are marked.")
(document-setting! 'indent-guides
                   "How many columns apart lines are drawn through a line's indentation, from 0, which draws none, to 16.")
(document-setting! 'scroll-margin
                   "How many lines a window keeps above and below the cursor as it moves, as far as the window is high and the text goes.")
(document-setting! 'window-padding
                   "The space above and left of the text, in pixels.")
(document-setting! 'title-bar
                   "Whether the window has a title bar with its buttons.")
(document-setting! 'wrap
                   "Whether a line longer than its window is wide goes on to further rows, parted after a space where it can be. It can differ by mode or buffer.")
(document-setting! 'scrollbar
                   "Whether a window with more lines than it shows marks at its right edge which of them are shown. The mark cannot be dragged.")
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
(document-setting! 'documentation-at-cursor
                   "Whether the function being typed in a call is described in the message area.")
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
(document-setting! 'directory-view
                   "What opening a directory shows: dired, a listing, or explorer, a tree in a panel.")
(document-setting! 'explorer-follow
                   "Whether the explorer, while on screen, moves to the file you come to.")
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
