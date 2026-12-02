;; Open any web address, not only one under the cursor. `browse-url` asks for one: what you
;; type is offered first, then the addresses visited, the latest first, narrowed by what
;; you typed. Choosing one asks, as open-link does, whether to open it in Vyne's browser or
;; the system's. Every address opened in either, by any command or by a click in a page,
;; goes into the history (kept between runs if the setting save-history is on).
;; Core gives only the pieces: browser-visited-hook, open-link!, prompt-history.

(define browse-url-history "browse-url")

;; What was typed as an address, or #f. A word with a dot and no spaces gets https://;
;; shortcut: no check that the host exists, upgrade if bad guesses annoy.
(define (browse-url-address text)
  (define word (trim text))
  (cond
    [(or (starts-with? word "http://") (starts-with? word "https://")) word]
    [(and (not (equal? word "")) (string-contains? word ".") (not (string-contains? word " ")))
     (string-append "https://" word)]
    [else #f]))

;; The prompt's candidates for what is typed so far: the address it makes, if it makes
;; one, then the history that holds the text, with no address twice.
(define (browse-url-source input)
  (define typed (browse-url-address input))
  (define seen
    (filter (lambda (address) (or (equal? input "") (string-contains? address input)))
            (prompt-history browse-url-history)))
  (if (and typed (not (member typed seen)))
      (cons (list typed "new address") seen)
      seen))

(define-command "browse-url" "browser"
  "Ask for a web address, offering those visited, the latest first, and open it in Vyne's browser or the system's, as you choose."
  "C-c B"
  (lambda (cx)
    (prompt! cx "Browse URL: " "browse-url-open" browse-url-source)))
(bind-key "C-c B" "browse-url")

(define-command "browse-url-open" "browser"
  "Open the address chosen in the browse-url prompt."
  "M-x b r o w s e - u r l - o p e n RET"
  (lambda (cx)
    (define address (browse-url-address (or (prompt-answer cx) "")))
    (if address
        (open-link! cx address)
        (message! cx "Not a web address"))))

(add-hook! "browser-visited-hook" "browse-url"
           (lambda (cx)
             (prompt-history-add! cx browse-url-history (car (hook-data cx)))))
