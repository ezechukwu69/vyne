;; The themes and settings Vyne ships, with their values taken from the owner's
;; design (docs/design/design-scheme.md). See docs/features/style.md.

(%document! "define-theme"
            "style"
            "name appearance faces"
            "Define a theme for a \"light\" or \"dark\" appearance, or replace the one of its name. Each face is a list: its name, then \"foreground\" or \"background\" each followed by a colour written #rrggbb, and any of \"bold\", \"italic\" and \"underline\". The settings theme-light and theme-dark choose the themes used."
            "(define-theme \"plain\" \"dark\"\n  (list (list \"text\" \"foreground\" \"#ffffff\")\n        (list \"bg\" \"background\" \"#000000\")))")

(define (define-theme name appearance faces)
  (%define-theme! name appearance faces))

(%document! "define-setting"
            "style"
            "name value"
            "Define a setting that clients draw with, holding true or false, a whole number or a string, or give the one of its name this value, of whatever kind."
            "(define-setting \"gutter-columns\" 4)")

(define (define-setting name value)
  (%define-setting! name value))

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
(define-setting "interface-font-family" "")
(define-setting "font-size" 14)
(define-setting "line-height" 20)
(define-setting "ligatures" #f)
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
        (%back "isearch" "#3a2f4a" "underline")
        (%back "lazy-highlight" "#1d2b3c")))

(define-theme "vyne-day" "light"
  (list (%back "bg" "#fbfaf7")
        (%back "surface" "#efede6")
        (%back "raised" "#ffffff")
        (%back "current-line" "#f3f1ea")
        (%back "selection" "#d3ead7")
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
        (%back "isearch" "#e8daf5" "underline")
        (%back "lazy-highlight" "#e6f0fc")))
