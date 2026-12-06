;; Web pages: opening a link, in a page of Vyne's own or in the browser of the system.
;; Rust draws the `browser` element (ui.scm); this is only what asks and opens.

(define %browser-pending #f)

;; Runs what is added to browser-visited-hook, which hook-data tells the address of.
(define (%browser-visited! cx address)
  (%run-hooks (list (list "browser-visited-hook" address)) cx))

(define (%browser-web-address? text)
  (or (starts-with? text "http://") (starts-with? text "https://")))

;; A word with the brackets, quotes and stops that go with it in prose taken off.
(define (%browser-trim word)
  (define last (- (string-length word) 1))
  (cond
    [(< last 0) word]
    [(member (substring word last (+ last 1)) (list "." "," ";" ":" ")" "]" ">" "\"" "'"))
     (%browser-trim (substring word 0 last))]
    [(member (substring word 0 1) (list "(" "[" "<" "\"" "'"))
     (%browser-trim (substring word 1 (+ last 1)))]
    [else word]))

(%document! "link-at"
            "browser"
            "cx"
            "Return the web address (http or https) under the cursor, else the first on its line, or #f if there is none."
            "(link-at cx)")

;; The cursor's line and the word around the cursor on it.
(define (%browser-line-and-word cx)
  (define position (car (cdr (list-ref (selections cx) (primary-selection cx)))))
  (define line (line-at cx position))
  (define start (line-start cx line))
  (define text (buffer-substring cx start (line-end cx line)))
  (define size (string-length text))
  (define column (min (max (- position start) 0) size))
  (define (blank? at) (member (string-ref text at) (list #\space #\tab)))
  (define (back at) (if (and (> at 0) (not (blank? (- at 1)))) (back (- at 1)) at))
  (define (forward at) (if (and (< at size) (not (blank? at))) (forward (+ at 1)) at))
  (list text (%browser-trim (substring text (back column) (forward column)))))

(define (link-at cx)
  (define both (%browser-line-and-word cx))
  (define under (cadr both))
  (define found
    (filter %browser-web-address? (map %browser-trim (split-whitespace (car both)))))
  (cond
    [(%browser-web-address? under) under]
    [(null? found) #f]
    [else (car found)]))

(define-component "browser"
  (lambda (state)
    (browser (list 'url (hash-ref state 'url)
                   'label "Web page"
                   'on-navigated "browser-navigated"
                   'on-link "browser-link")))
  #f
  (hash 'url "about:blank"))

(%document! "browse!"
            "browser"
            "cx address"
            "After the command ends, show a web address (http or https) in the surface *browser*, in the window on macOS; any other client shows the address as a line. An address of another kind is an error."
            "(browse! cx \"https://example.com\")")

(define (browse! cx address)
  (unless (%browser-web-address? address)
    (error "only http and https addresses are browsed:" address))
  (ui-open! cx "browser" "*browser*")
  (ui-set-state! cx "*browser*" (hash 'url address))
  (%browser-visited! cx address))

(%document! "open-external!"
            "browser"
            "cx address"
            "Open a web address (http or https) in the browser of the system, which open (macOS), xdg-open (Linux) or start (Windows, through a shell that has sh) finds. An address of another kind is an error."
            "(open-external! cx \"https://example.com\")")

(define (open-external! cx address)
  (unless (%browser-web-address? address)
    (error "only http and https addresses are opened:" address))
  ;; The address is an argument of the shell, never part of its script.
  (start-process! cx "*open-link*"
                  (list "sh" "-c" "open \"$1\" 2>/dev/null || xdg-open \"$1\" 2>/dev/null || cmd.exe /c start \"\" \"$1\"" "sh" address)
                  "/" "" #f)
  (%browser-visited! cx address))

(define-command "browser-navigated" "browser"
  "Note the address the page in *browser* has gone to, so that the surface is not sent back to the one it had."
  "M-x b r o w s e r - n a v i g a t e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (>= (length data) 4) (%browser-web-address? (list-ref data 3)))
      (ui-set-state! cx "*browser*" (hash 'url (list-ref data 3)))
      (%browser-visited! cx (list-ref data 3)))))

(define-command "browser-link" "browser"
  "Ask where to open a link chosen in the page in *browser*, by a click, a right click or Enter, as open-link does."
  "M-x b r o w s e r - l i n k RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (>= (length data) 4) (%browser-web-address? (list-ref data 3)))
      (open-link! cx (list-ref data 3)))))

(%document! "open-link!"
            "browser"
            "cx address"
            "Ask whether to open a web address (http or https) in Vyne's browser or in the browser of the system, and open it there. An address of another kind is an error."
            "(open-link! cx \"https://example.com\")")

(define (open-link! cx address)
  (unless (%browser-web-address? address)
    (error "only http and https addresses are opened:" address))
  (set! %browser-pending address)
  (prompt! cx (string-append "Open " address " in: ") "open-link-run"
           (list (list "Vyne's browser") (list "The system's browser"))))

(define-command "open-link" "browser"
  "Ask whether to open the web address under the cursor, else the first on this line, in Vyne's browser or in the browser of the system, and open it there."
  "C-c RET"
  (lambda (cx)
    (define address (link-at cx))
    (if address
        (open-link! cx address)
        (message! cx "no web address on this line"))))

(bind-key "C-c RET" "open-link")

(define-command "open-link-run" "browser"
  "Open the link open-link asked about, where it was told."
  "M-x o p e n - l i n k - r u n RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (when (and %browser-pending answer)
      (if (equal? answer "Vyne's browser")
          (browse! cx %browser-pending)
          (open-external! cx %browser-pending))
      (set! %browser-pending #f))))

(define-context-entry! 'text "Open link" "open-link")

;; Enter on a link in a read-only buffer asks where to open it; anywhere else it is the newline it was.
(define-command "newline-or-open-link" "browser"
  "In a read-only buffer with a web address under the cursor, ask where to open it (open-link); otherwise break the line as newline-and-indent does."
  "M-x n e w l i n e - o r - o p e n - l i n k RET"
  (lambda (cx)
    (if (and (buffer-read-only? cx (buffer-id cx (buffer-name cx))) (link-at cx))
        (run-command! cx "open-link")
        (run-command! cx "newline-and-indent"))))

(bind-key "RET" "newline-or-open-link")

;; A click in a read-only buffer that lands on a link asks where to open it; the editor
;; runs this after each such click.
(define-command "open-link-clicked" "browser"
  "Ask where to open the web address a click in a read-only buffer landed on, if it landed on one. The editor runs it after such a click."
  "M-x o p e n - l i n k - c l i c k e d RET"
  (lambda (cx)
    (define under (cadr (%browser-line-and-word cx)))
    (when (%browser-web-address? under)
      (open-link! cx under))))

;; Evil's gx: a web address on the line, else the language server's document link.
(define-command "follow-link" "browser"
  "Ask where to open the web address under the cursor; with none on the line, follow the language server's document link."
  "M-x f o l l o w - l i n k RET"
  (lambda (cx)
    (run-command! cx (if (link-at cx) "open-link" "follow-document-link"))))

;; A program in a terminal listens on a port, and the user answered the question of
;; where to open it (C-] 1 and C-] 2).
(define-command "terminal-port-embedded" "browser"
  "Open the port a program in a terminal listens on in Vyne's browser."
  "M-x t e r m i n a l - p o r t - e m b e d d e d RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (pair? data)
      (browse! cx (string-append "http://localhost:" (car data))))))

(define-command "terminal-port-external" "browser"
  "Open the port a program in a terminal listens on in the browser of the system."
  "M-x t e r m i n a l - p o r t - e x t e r n a l RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (pair? data)
      (open-external! cx (string-append "http://localhost:" (car data))))))

;; A web address in a terminal was clicked: ask where to open it, as open-link does.
(define-command "terminal-open-link" "browser"
  "Ask whether to open the web address clicked in a terminal in Vyne's browser or in the browser of the system."
  "M-x t e r m i n a l - o p e n - l i n k RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (%browser-web-address? (car data)))
      (set! %browser-pending (car data))
      ;; The target, not the text that was clicked, which a program can make say anything.
      (prompt! cx (string-append "Open " (car data) " in: ") "open-link-run"
               (list (list "Vyne's browser") (list "The system's browser"))))))
