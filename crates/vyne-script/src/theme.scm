;; The themes and settings Vyne ships, with their values taken from the owner's
;; design (docs/design/design-scheme.md). See docs/features/style.md.

(%document! "define-theme"
            "style"
            "name appearance faces"
            "Define a theme for a \"light\" or \"dark\" appearance, or replace the one of its name. Each face is a list: its name, then \"foreground\" or \"background\" each followed by a colour written #rrggbb, and \"weight\" followed by a number from \"100\" to \"900\", and any of \"bold\", \"italic\" and \"underline\". The settings theme-light and theme-dark choose the themes used."
            "(define-theme \"plain\" \"dark\"\n  (list (list \"text\" \"foreground\" \"#ffffff\")\n        (list \"bg\" \"background\" \"#000000\")))")

(define (define-theme name appearance faces)
  (%define-theme! name appearance faces))

(%document! "set-face!"
            "style"
            "name . attributes"
            "Give a face this look in every theme, in place of what themes give it. The attributes are as in define-theme. With none, themes say again how it looks."
            "(set-face! \"current-line\" \"background\" \"#202830\")")

(define (set-face! name . attributes)
  (%set-face! name attributes))

(%document! "define-face"
            "style"
            "name . attributes"
            "Define a face, or the look of one in the themes that give it none. The attributes are as in define-theme. Themes and set-face! can give it another."
            "(define-face \"todo\" \"foreground\" \"#e5c07b\" \"bold\")")

(define (define-face name . attributes)
  (%define-face! name attributes))

(%document! "font-lock!"
            "style"
            "name where pattern face . group"
            "Show the text a regular expression matches in a face, or with a group only that group of each match, replacing the rule of the same name. Where is (list \"mode\" mode), (list \"buffer\" buffer), (list \"pattern\" regexp) for buffers whose names match, or (list \"any\"). Patterns are matched in one line at a time. The face must have a look: see define-face."
            "(font-lock! \"todo\" (list \"any\") \"TODO\" \"prompt\")")

(define (font-lock! name where pattern face . group)
  (unless (and (list? where) (not (null? where)))
    (error "font-lock! needs to know which buffers, such as (list \"any\"), not" where))
  (%add-font-lock! name
                   (if (equal? (car where) "buffer") "name" (car where))
                   (if (null? (cdr where)) "" (car (cdr where)))
                   pattern
                   face
                   (if (null? group) 0 (car group))))

(%document! "remove-font-lock!"
            "style"
            "name"
            "Remove the rule of font lock of a name. If there is none, nothing happens."
            "(remove-font-lock! \"todo\")")

(define (remove-font-lock! name)
  (%remove-font-lock! name))

(%document! "define-setting"
            "style"
            "name value"
            "Define a setting that clients draw with, holding true or false, a whole number or a string, or give the one of its name this value, of whatever kind."
            "(define-setting \"gutter-columns\" 4)")

(define (define-setting name value)
  (%define-setting! name value))

;; What each setting is, as help says it.
(define %setting-descriptions (hash))

(%document! "document-setting!"
            "style"
            "name description"
            "Say what a setting is, for help, in place of anything said of it before. An empty description is an error."
            "(document-setting! \"font-size\" \"The size of the text, in pixels.\")")

(define (document-setting! name description)
  (if (equal? (trim description) "")
      (error "a setting needs a description:" name)
      (set! %setting-descriptions
            (hash-insert %setting-descriptions name description))))

(%document! "set-setting-for!"
            "style"
            "where name value"
            "Give a setting another value in some buffers: where is (list \"mode\" mode), (list \"buffer\" buffer) or (list \"pattern\" regexp) for buffers whose names match. A buffer's rule counts before a minor mode's, that before a major mode's, and that before a pattern's. Only cursor-shape, cursorline, cursorline-unfocused and line-numbers can differ."
            "(set-setting-for! (list \"mode\" \"help-mode\") \"line-numbers\" \"off\")")

(define (set-setting-for! where name value)
  (%set-local-setting! (%local-kind where) (%local-value where) name value))

(%document! "unset-setting-for!"
            "style"
            "where name"
            "Take back what set-setting-for! said for the same buffers and setting. If it said nothing, nothing happens."
            "(unset-setting-for! (list \"mode\" \"help-mode\") \"line-numbers\")")

(define (unset-setting-for! where name)
  (%unset-local-setting! (%local-kind where) (%local-value where) name))

(define (%local-kind where)
  (unless (and (list? where) (not (null? where)) (not (null? (cdr where))))
    (error "which buffers is a list such as (list \"mode\" \"text-mode\"), not" where))
  (if (equal? (car where) "buffer") "name" (car where)))

(define (%local-value where)
  (car (cdr where)))

(%document! "setting-documentation"
            "style"
            "name"
            "Return what document-setting! said of a setting, or #f."
            "(setting-documentation \"font-size\")")

(define (setting-documentation name)
  (hash-try-get %setting-descriptions name))

(%document! "set-setting!"
            "style"
            "name value"
            "Change a setting. A name that is not a setting, or a value of another kind than it holds, is an error."
            "(set-setting! \"font-size\" 16)")

(define (set-setting! name value)
  (%set-setting! name value))

(%document! "setting"
            "style"
            "name"
            "Return a setting's value. A name that is not a setting is an error."
            "(setting \"font-size\")")

(define (setting name)
  (%setting name))

;; Settings. An empty font family is the platform's monospace font, or for the
;; interface the editor's font. Sizes are in pixels.
(define-setting "theme-light" "vyne-day")
(define-setting "theme-dark" "vyne-night")
(define-setting "font-family" "")
(define-setting "font-weight" 400)
;; "normal" or "italic".
(define-setting "font-style" "normal")
;; Families to look in for characters the font lacks, separated by commas.
(define-setting "font-fallbacks" "")
;; OpenType features, such as "ss01, zero, cv05=2, calt=0", separated by commas.
(define-setting "font-features" "")
(define-setting "interface-font-family" "")
;; Zero is the editor's size.
(define-setting "interface-font-size" 0)
(define-setting "font-size" 14)
(define-setting "line-height" 20)
(define-setting "ligatures" #f)
;; "platform", "grayscale" or "subpixel". Empty is the platform's choice.
(define-setting "text-rendering" "")
;; Steps of a tenth by which text is shown larger, or smaller if negative.
(define-setting "text-scale" 0)
;; "block", "bar" or "underline".
(define-setting "cursor-shape" "block")
;; What of the cursor's line is marked: "row", "text", "number" or "off"; and whether
;; windows without the keyboard mark theirs too.
(define-setting "cursorline" "row")
(define-setting "cursorline-unfocused" #f)
;; Beside each line: "absolute", "relative" to the cursor's line, or "off".
(define-setting "line-numbers" "absolute")
;; Space around the text, in pixels.
(define-setting "window-padding" 4)
;; Whether the server goes on running when its last client has left.
(define-setting "keep-server-running" #f)
;; Whether the signature of the function being typed is shown in the message area.
(define-setting "documentation-at-cursor" #t)
;; Whether the keys that can follow a prefix are shown, and how long after it, in
;; milliseconds.
(define-setting "which-key" #t)
(define-setting "which-key-delay" 500)
;; How a prompt's input is matched against its candidates.
(define-setting "matching-style" "words")
;; Whether prompts list what was chosen before first, the latest first.
(define-setting "history-order" #f)
;; Whether answers to prompts are kept between runs of the server, in a file of the
;; state directory.
(define-setting "save-history" #f)
(define-setting "spacing" 4)
(define-setting "border-width" 1)
(define-setting "popup-radius" 6)
(define-setting "status-line-height" 24)
(define-setting "message-area-height" 20)
(define-setting "menu-row-height" 22)
;; How many candidates of a prompt are shown at a time.
(define-setting "candidate-rows" 10)

;; The last two faces of each theme are not in the design: the current match of a
;; search and the others near it, in colours the design has for merges.

;; A face by its foreground or background, with any attributes.
(define (%fore name colour . attributes)
  (append (list name "foreground" colour) attributes))

(define (%back name colour . attributes)
  (append (list name "background" colour) attributes))

(define-theme "vyne-night" "dark"
  (list (%back "bg" "#16191d")
        (%back "surface" "#1f242a")
        (%back "raised" "#272d35")
        (%back "current-line" "#1e2328")
        (%back "selection" "#2f4a3a")
        (%back "menu" "#121417")
        (%back "menu-selected" "#25344a")
        (%fore "prompt" "#e5c07b")
        (%fore "key" "#f0a875")
        (%fore "border" "#333a43")
        (%fore "text" "#d6dde4")
        (%fore "muted" "#9aa5b1")
        (%fore "subtle" "#6e7a88")
        (%fore "accent" "#7fc78a")
        (%back "cursor" "#a8e6a3")
        (%fore "error" "#f27983")
        (%fore "warning" "#e5c07b")
        (%fore "info" "#6cb6ff")
        (%fore "success" "#7fc78a")
        (%fore "keyword" "#c99cf0")
        (%fore "function" "#6cb6ff")
        (%fore "type" "#5fd0c5")
        (%fore "string" "#c3d982")
        (%fore "number" "#f0a875")
        (%fore "comment" "#8a96a5")
        (%back "diff-added" "#1f3527")
        (%back "diff-removed" "#3d2429")
        (%back "diff-added-word" "#2a4d35" "underline")
        (%back "diff-removed-word" "#683540" "underline")
        (%back "merge-ours" "#1d2b3c")
        (%back "merge-base" "#2a2e34")
        (%back "merge-theirs" "#3a2f4a")
        (%fore "mention" "#ff9ecb" "bold")
        (%fore "link" "#6cb6ff" "underline")
        (%back "isearch" "#3a2f4a" "underline")
        (%back "lazy-highlight" "#1d2b3c")))

(define-theme "vyne-day" "light"
  (list (%back "bg" "#fbfaf7")
        (%back "surface" "#efede6")
        (%back "raised" "#ffffff")
        (%back "current-line" "#f3f1ea")
        (%back "selection" "#d3ead7")
        (%back "menu" "#ffffff")
        (%back "menu-selected" "#dce7f7")
        (%fore "prompt" "#7f5200")
        (%fore "key" "#97460a")
        (%fore "border" "#d6d2c7")
        (%fore "text" "#23272e")
        (%fore "muted" "#4f5863")
        (%fore "subtle" "#767f8b")
        (%fore "accent" "#246b3c")
        (%back "cursor" "#1f6e3a")
        (%fore "error" "#b3261e")
        (%fore "warning" "#7f5200")
        (%fore "info" "#1a5aa8")
        (%fore "success" "#246b3c")
        (%fore "keyword" "#74389f")
        (%fore "function" "#1a5aa8")
        (%fore "type" "#0c6660")
        (%fore "string" "#48650f")
        (%fore "number" "#97460a")
        (%fore "comment" "#5c6571")
        (%back "diff-added" "#dcefdc")
        (%back "diff-removed" "#f8dedc")
        (%back "diff-added-word" "#a6d7a9" "underline")
        (%back "diff-removed-word" "#f0b8b4" "underline")
        (%back "merge-ours" "#e6f0fc")
        (%back "merge-base" "#eae8e1")
        (%back "merge-theirs" "#e8daf5")
        (%fore "mention" "#94135f" "bold")
        (%fore "link" "#1a5aa8" "underline")
        (%back "isearch" "#e8daf5" "underline")
        (%back "lazy-highlight" "#e6f0fc")))

(document-setting! "theme-light"
                   "The theme used when the system's appearance is light.")
(document-setting! "theme-dark"
                   "The theme used when the system's appearance is dark.")
(document-setting! "font-family"
                   "The editor font, by name; empty for the platform's monospace font.")
(document-setting! "font-style"
                   "Whether the text is upright or slanted: normal or italic.")
(document-setting! "font-weight"
                   "The weight of the editor font, from 100, thin, to 900, black.")
(document-setting! "font-fallbacks"
                   "Fonts tried for characters the editor font lacks, separated by commas.")
(document-setting! "font-features"
                   "OpenType features of the fonts, such as ss01, zero or cv05=2, separated by commas.")
(document-setting! "interface-font-family"
                   "The font of menus and the status line, by name; empty for the editor font.")
(document-setting! "interface-font-size"
                   "The size of the interface font, in pixels; 0 for the editor's.")
(document-setting! "font-size"
                   "The size of the editor font, in pixels.")
(document-setting! "line-height"
                   "The height of a line of text, in pixels; raised if the font would not fit.")
(document-setting! "ligatures"
                   "Whether fonts may join characters.")
(document-setting! "text-rendering"
                   "How text is smoothed: grayscale, subpixel, or empty for the system's choice.")
(document-setting! "text-scale"
                   "Steps of a tenth by which text is shown larger, or smaller if negative, from -10 to 10.")
(document-setting! "cursor-shape"
                   "The shape of the cursor: block, bar or underline.")
(document-setting! "cursorline"
                   "What of the cursor's line is drawn in the face current-line: row, text, number or off.")
(document-setting! "line-numbers"
                   "What is shown beside each line: absolute, relative to the cursor's line, or off.")
(document-setting! "cursorline-unfocused"
                   "Whether windows without the keyboard mark their cursor's line too.")
(document-setting! "window-padding"
                   "The space above and left of the text, in pixels.")
(document-setting! "keep-server-running"
                   "Whether the server goes on running, with your sessions, after the last client leaves.")
(document-setting! "documentation-at-cursor"
                   "Whether the function being typed in a call is described in the message area.")
(document-setting! "which-key"
                   "Whether the keys that can follow a prefix are listed after a pause.")
(document-setting! "which-key-delay"
                   "How long after a prefix the keys that can follow it are listed, in milliseconds.")
(document-setting! "matching-style"
                   "How prompts match what is typed: words, prefix, substring, regexp or flex.")
(document-setting! "save-history"
                   "Whether answers to prompts are saved, and are there the next time Vyne runs.")
(document-setting! "history-order"
                   "Whether prompts list the choices made before first, the latest first.")
(document-setting! "spacing"
                   "The unit of space between parts of the window, in pixels.")
(document-setting! "border-width"
                   "The width of borders, in pixels.")
(document-setting! "popup-radius"
                   "How round the corners of popups are, in pixels.")
(document-setting! "status-line-height"
                   "The height of the status line, in pixels.")
(document-setting! "message-area-height"
                   "The height of the message area, in pixels.")
(document-setting! "menu-row-height"
                   "The height of a row in lists and menus, in pixels.")
(document-setting! "candidate-rows"
                   "How many choices a prompt shows at a time, from 1 to 100.")
