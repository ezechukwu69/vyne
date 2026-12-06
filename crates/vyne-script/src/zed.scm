;; Importing Zed's themes: a theme file of Zed's, which is JSON, becomes Scheme that
;; defines themes of Vyne's, for the user to read, change and save. Nothing is run or
;; written until they do. See docs/site/themes.md.

;; Which of Zed's colours each face takes: the face, the attribute, then the names to
;; look for, the first found counting. A name is a key of a theme's style, or one
;; under "syntax" or the first of "players".
(define %zed-faces
  (list
    (list "bg" "background" "editor.background")
    (list "surface" "background" "surface.background")
    (list "raised" "background" "elevated_surface.background")
    (list "current-line" "background" "editor.active_line.background")
    (list "selection" "background" "players.selection")
    (list "menu" "background" "elevated_surface.background")
    (list "menu-selected" "background" "element.selected")
    (list "cursor" "background" "players.cursor")
    (list "border" "foreground" "border")
    (list "text" "foreground" "editor.foreground" "text")
    (list "muted" "foreground" "text.muted")
    (list "subtle" "foreground" "editor.line_number" "text.placeholder")
    (list "accent" "foreground" "text.accent")
    (list "prompt" "foreground" "text.accent")
    (list "key" "foreground" "text.accent")
    (list "error" "foreground" "error")
    (list "warning" "foreground" "warning")
    (list "info" "foreground" "info")
    (list "success" "foreground" "success")
    (list "keyword" "foreground" "syntax.keyword")
    (list "function" "foreground" "syntax.function")
    (list "type" "foreground" "syntax.type")
    (list "string" "foreground" "syntax.string")
    (list "number" "foreground" "syntax.number")
    (list "comment" "foreground" "syntax.comment")
    (list "code-lens" "foreground" "syntax.comment")
    (list "inlay-hint" "foreground" "syntax.comment")
    (list "link" "foreground" "syntax.link_uri")
    (list "compile-place" "foreground" "syntax.link_uri")
    (list "diff-heading" "background" "surface.background")
        (list "symbol-highlight" "background" "editor.document_highlight.read_background")
    (list "diff-added" "background" "created.background")
    (list "diff-removed" "background" "deleted.background")
    (list "git-added" "foreground" "created")
    (list "git-changed" "foreground" "modified")
    (list "git-removed" "foreground" "deleted")
    (list "diff-added-word" "background" "version_control.word_added")
    (list "diff-removed-word" "background" "version_control.word_deleted")
    (list "merge-ours" "background" "version_control.conflict_marker.ours")
    (list "merge-theirs" "background" "version_control.conflict_marker.theirs")
    (list "isearch" "background" "search.active_match_background")
    (list "diagnostic-error" "foreground" "error")
    (list "diagnostic-warning" "foreground" "warning")
    (list "diagnostic-info" "foreground" "info")
    (list "diagnostic-unused" "foreground" "syntax.comment")
    (list "misspelling" "foreground" "warning")
    (list "lazy-highlight" "background" "search.match_background")
    (list "terminal-background" "background" "terminal.background")
    (list "terminal-foreground" "foreground" "terminal.foreground")
    (list "terminal-black" "foreground" "terminal.ansi.black")
    (list "terminal-red" "foreground" "terminal.ansi.red")
    (list "terminal-green" "foreground" "terminal.ansi.green")
    (list "terminal-yellow" "foreground" "terminal.ansi.yellow")
    (list "terminal-blue" "foreground" "terminal.ansi.blue")
    (list "terminal-magenta" "foreground" "terminal.ansi.magenta")
    (list "terminal-cyan" "foreground" "terminal.ansi.cyan")
    (list "terminal-white" "foreground" "terminal.ansi.white")
    (list "terminal-bright-black" "foreground" "terminal.ansi.bright_black")
    (list "terminal-bright-red" "foreground" "terminal.ansi.bright_red")
    (list "terminal-bright-green" "foreground" "terminal.ansi.bright_green")
    (list "terminal-bright-yellow" "foreground" "terminal.ansi.bright_yellow")
    (list "terminal-bright-blue" "foreground" "terminal.ansi.bright_blue")
    (list "terminal-bright-magenta" "foreground" "terminal.ansi.bright_magenta")
    (list "terminal-bright-cyan" "foreground" "terminal.ansi.bright_cyan")
    (list "terminal-bright-white" "foreground" "terminal.ansi.bright_white")))

;; The value under a name in an object read from JSON, or #f if there is none, it is
;; null, or what was given is no object.
(define (%zed-get object name)
  (define value (and (hash? object) (hash-try-get object (string->symbol name))))
  (if (void? value) #f value))

;; A text fit for a comment, which ends where its line does.
(define (%zed-line text)
  (list->string
    (map (lambda (character) (if (< (char->integer character) 32) #\space character))
         (string->list text))))

;; A theme's name written as Vyne's are: its letters and digits, with a dash between
;; the words. Of ASCII nothing else reaches the code that is written, so that nothing
;; in a name can end a symbol.
(define (%zed-name text)
  (define (kept? character)
    (define code (char->integer character))
    (or (<= 48 code 57) (<= 97 code 122) (> code 127)))
  (define kept
    (map (lambda (character) (if (kept? character) character #\space))
         (string->list (string->lower text))))
  (define words (split-whitespace (list->string kept)))
  (if (null? words) "imported" (string-join words "-")))

(define (%zed-hex-digits text)
  (map (lambda (character) (string->number (string character) 16)) (string->list text)))

;; The red, green, blue and opacity of a colour written #rrggbb or #rrggbbaa, each
;; from 0 to 255, or #f if it is not so written.
(define (%zed-colour text)
  (define digits
    (and (string? text)
         (or (= (string-length text) 7) (= (string-length text) 9))
         (starts-with? text "#")
         (%zed-hex-digits (substring text 1 (string-length text)))))
  (and digits
       (null? (filter (lambda (digit) (not digit)) digits))
       (let loop ([left digits] [found '()])
         (if (null? left)
             (let ([found (reverse found)])
               (if (= (length found) 3) (append found (list 255)) found))
             (loop (cdr (cdr left))
                   (cons (+ (* 16 (car left)) (car (cdr left))) found))))))

(define (%zed-two-digits number)
  (define written (number->string number 16))
  (if (< number 16) (string-append "0" written) written))

;; A colour as Vyne writes it, mixed with the colour under it as far as it is not
;; opaque; #f if it is not a colour, or cannot be seen at all.
(define (%zed-over text under)
  (define colour (%zed-colour text))
  (define below (or (%zed-colour under) (list 0 0 0 255)))
  (define opacity (and colour (list-ref colour 3)))
  (define (mixed channel)
    (quotient (+ (* (list-ref colour channel) opacity)
                 (* (list-ref below channel) (- 255 opacity))
                 127)
              255))
  (and colour
       (> opacity 0)
       (string-append "#"
                      (%zed-two-digits (mixed 0))
                      (%zed-two-digits (mixed 1))
                      (%zed-two-digits (mixed 2)))))

;; What a theme's style says under one of the names of %zed-faces: a colour's text,
;; and the entry of "syntax" it came from, if it did.
(define (%zed-lookup style name)
  (cond
    [(starts-with? name "players.")
     (define players (%zed-get style "players"))
     (define first (and (list? players) (not (null? players)) (car players)))
     (list (%zed-get first (substring name 8 (string-length name))) #f)]
    [(starts-with? name "syntax.")
     (define entry
       (%zed-get (%zed-get style "syntax") (substring name 7 (string-length name))))
     (list (%zed-get entry "color") entry)]
    [else (list (%zed-get style name) #f)]))

;; The line of code for a face, or #f if the style has no colour for it.
(define (%zed-face style background face)
  (define name (car face))
  (define attribute (car (cdr face)))
  ;; The background itself has nothing under it to be mixed with.
  (define under (if (equal? name "bg") #f background))
  (let loop ([names (cdr (cdr face))])
    (if (null? names)
        #f
        (let* ([said (%zed-lookup style (car names))]
               [colour (%zed-over (car said) under)]
               [entry (car (cdr said))]
               [weight (%zed-get entry "font_weight")])
          (if colour
              (string-append
                "    (list '" name " '" attribute " \"" colour "\""
                (if (equal? (%zed-get entry "font_style") "italic") " 'italic" "")
                (if (and (number? weight) (<= 100 weight 900))
                    (string-append " 'weight \"" (number->string (exact (round weight))) "\"")
                    "")
                (if (member name (list "link" "compile-place")) " 'underline" "")
                ")")
              (loop (cdr names)))))))

;; The names of a style that %zed-faces never looks at.
(define (%zed-unused style)
  (define used
    (apply append (map (lambda (face) (cdr (cdr face))) %zed-faces)))
  (define (names object prefix)
    (if (hash? object)
        (map (lambda (key) (string-append prefix (symbol->string key)))
             (hash-keys->list object))
        (list)))
  (define all
    (append
      (filter (lambda (name) (not (member name (list "syntax" "players"))))
              (names style ""))
      (names (%zed-get style "syntax") "syntax.")))
  (sort (filter (lambda (name) (not (member name used))) all) string<?))

;; Names in comment lines of a readable length.
(define (%zed-listed names)
  (let loop ([names names] [line ";;  "] [lines '()])
    (cond
      [(null? names)
       (reverse (if (equal? line ";;  ") lines (cons line lines)))]
      [else
       (define longer (string-append line " " (%zed-line (car names))))
       (if (and (> (string-length longer) 88) (not (equal? line ";;  ")))
           (loop names ";;  " (cons line lines))
           (loop (cdr names) longer lines))])))

;; One theme of a Zed file as lines of Scheme.
(define (%zed-theme theme)
  (define title (%zed-get theme "name"))
  (define style (%zed-get theme "style"))
  (unless (and (string? title) (hash? style))
    (error "a theme of Zed's has a name and a style, and one here lacks them"))
  (define light (equal? (%zed-get theme "appearance") "light"))
  (define background (%zed-get style "editor.background"))
  (define found
    (map (lambda (face) (list (car face) (%zed-face style background face))) %zed-faces))
  (define missing
    (map car (filter (lambda (face) (not (car (cdr face)))) found)))
  (define faces
    (filter string? (map (lambda (face) (car (cdr face))) found)))
  (append
    (list ""
          (string-append ";; " (%zed-line title))
          (string-append "(derive-theme '" (%zed-name title)
                         (if light " 'vyne-day" " 'vyne-night"))
          "  (list")
    faces
    (list "  ))")
    (if (null? missing)
        (list)
        (append (list ";; Faces the file gives no colour, which are as in Vyne's own theme:")
                (%zed-listed missing)))
    (list ";; Settings of Zed's not carried over, for which Vyne has no face:")
    (%zed-listed (%zed-unused style))))

;; The text of a Zed theme file as the text of a Scheme file defining its themes.
(define (%zed-import text)
  (define family (string->jsexpr text))
  (define themes (%zed-get family "themes"))
  (unless (and (list? themes) (not (null? themes)))
    (error "this is not a theme file of Zed's: it has no list of themes"))
  (define (said key label)
    (define value (%zed-get family key))
    (if (string? value)
        (list (string-append ";; " label ": " (%zed-line value)))
        (list)))
  (string-append
    (string-join
      (append
        (list ";; Themes imported from Zed. Evaluate this buffer with C-c C-b, then choose one"
              ";; with load-theme. Save it and load it from your init file to keep it."
              ";;")
        (said "name" "Name")
        (said "author" "Author")
        (said "license" "Licence")
        (list ";; Zed keeps the licence of a theme in a file beside it. If you pass this theme"
              ";; on, keep that notice and the author's name with it.")
        (apply append (map %zed-theme themes)))
      "\n")
    "\n"))

(display-rule! "zed-theme" (list "name" "*zed-theme*")
               (list "split-right" "split-below" "popup-bottom") #f #t)

(define-command "import-zed-theme" "style"
  "Turn the Zed theme file in this buffer into Vyne themes, shown as Scheme in another buffer to read, evaluate and save."
  "M-x i m p o r t - z e d - t h e m e RET"
  (lambda (cx)
    (define written
      (with-handler
        (lambda (failure)
          (message! cx (string-append "This buffer is not a theme file of Zed's: "
                                      (to-string failure)))
          #f)
        (%zed-import (buffer-substring cx 0 (buffer-size cx)))))
    (when written
      (set-buffer-text! cx "*zed-theme*" written)
      (display-buffer cx "*zed-theme*"))))
