;; The HTTP client of .http and .rest files: http-mode to write requests in, and a panel for
;; the response. Rust reads the requests, fills in their variables, sends one and keeps the
;; history (http_client.rs); this is the mode, the commands and the panel. Only https, or
;; http to this machine, is asked: see http-request. See docs/site/http-client.md.

(define-setting 'http-timeout 30)
(define-setting 'http-keep-responses #t)
(define-setting 'http-open-sign-in #t)
(document-setting! 'http-open-sign-in
  "When true, signing in to an OAuth 2.0 auth through the browser, or on another device, opens its page in the browser of the system; when false the address is only shown, to open where you choose, such as on the machine you are at when Vyne runs over ssh.")
(document-setting! 'http-keep-responses
  "When true, each response of an .http file is kept, with its secrets masked, in a folder .http-responses beside the file, which has a .gitignore of its own; the 200 newest are kept. http-history lists them and RET there shows one again.")
(document-setting! 'http-timeout
  "How many seconds a request of an .http file may take, connect included, from 1 to 120, before it is given up with an error.")

;; Rust's functions of the client, in the order http_client.rs registers them.
(%document! "%http-requests"
            "internal"
            "text"
            "Return the requests of an .http file's text, each as the strings name, method, URL as written, the first and last line of its block and the line of its request line, from 0."
            "(%http-requests \"GET http://127.0.0.1/\")")
(%document! "%http-resolve"
            "internal"
            "text line environment-file environment"
            "Return the request whose block holds a line, with its variables filled in, as three lists of strings: the name, method, URL, body and URL as written; the names and values of the headers one after another; and the secrets (values of the environment, and of Authorization, Cookie and Proxy-Authorization headers) to mask. A failure is one list, error and its reason, such as which variable has no value."
            "(%http-resolve \"GET http://127.0.0.1/\" 0 \"\" \"\")")
(%document! "%http-environments"
            "internal"
            "file"
            "Return the names of the environments in an http-client.env.json file, without $shared, and of the .env.NAME files beside it but for templates such as .env.example; or an empty list."
            "(%http-environments \"/tmp/http-client.env.json\")")
(%document! "%http-send"
            "internal"
            "method url headers body seconds directory"
            "Send a request as http-request does, in a task, and return strings: ok, the status, the milliseconds, the body's size in bytes, json, text or binary, the body as it is shown (a JSON one laid out), and each header's name and value. A body line < ./file is the file's bytes, read from the directory; a multipart form's lines end in CRLF, and a urlencoded form's are joined and encoded. The bytes are kept for %http-save."
            "(lambda () (%http-send \"GET\" \"http://127.0.0.1:8080/\" (list) \"\" 30 \"/tmp\"))")
(%document! "%http-create-environment"
            "internal"
            "file"
            "Write a sample http-client.env.json, with $shared, dev and prod, at a path unless a file is there: return created, exists, or why it could not be written."
            "(%http-create-environment \"/tmp/http-client.env.json\")")
(%document! "%http-variable-targets"
            "internal"
            "file"
            "Return where a variable can be added beside a file of requests, given the path of its http-client.env.json: rows of what to offer, the file, and the JSON environment (an empty string for a .env file)."
            "(%http-variable-targets \"/tmp/http-client.env.json\")")
(%document! "%http-set-variable"
            "internal"
            "file environment name value overwrite"
            "Set a variable in a .env file (environment an empty string) or in an environment of a JSON file, making it if missing and keeping the rest as it is written: return done, exists if it has a value and overwrite is #f, or why it was not written."
            "(%http-set-variable \"/tmp/.env\" \"\" \"token\" \"abc\" #f)")
(%document! "%http-value-on-line"
            "internal"
            "line"
            "Return the value a line of an .http file offers to be made a variable (a header's, the token alone after Bearer or Basic, or an @name = value's), as its start and end in the line's bytes and a name to suggest; or an empty list."
            "(%http-value-on-line \"X-Key: abc\")")
(%document! "%http-variable-name?"
            "internal"
            "name"
            "Return whether a text can name a variable of an .http file: letters, digits, _, - and ., and not empty."
            "(%http-variable-name? \"api_key\")")
(%document! "%http-mask"
            "internal"
            "text secrets"
            "Return a text with each of the secrets in it replaced by four dots."
            "(%http-mask \"Bearer abcd1234\" (list \"abcd1234\"))")
(%document! "%http-private-header?"
            "internal"
            "name"
            "Return whether the value of a header of this name is never shown without being asked for."
            "(%http-private-header? \"Authorization\")")
(%document! "%http-curl"
            "internal"
            "method url headers body"
            "Return a curl command for a request, headers as names and values one after another."
            "(%http-curl \"GET\" \"http://127.0.0.1/\" (list) \"\")")
(%document! "%http-save"
            "internal"
            "path overwrite"
            "Write the last response's bytes to a file, and return exists if one is there and overwrite is #f, else a sentence saying what was done."
            "(%http-save \"/tmp/body.json\" #f)")
(%document! "%http-remember!"
            "internal"
            "name method url status milliseconds file line kept"
            "Add a request to the history in the state directory, with the file its response is kept in (or an empty string): never a header, a body, the URL's query or a variable's value."
            "(%http-remember! \"\" \"GET\" \"{{host}}/a\" \"200\" \"5\" \"/tmp/a.http\" 1 \"\")")
(%document! "%http-history"
            "internal"
            ""
            "Return the history, newest first, as rows of strings: how long ago, name, method, URL as written, status, milliseconds, file, line and the file its response is kept in (or an empty string)."
            "(%http-history)")
(%document! "%http-keep!"
            "internal"
            "fields headers secrets"
            "Keep a response in .http-responses beside its file, which has a .gitignore of its own, with the secrets masked and at most 200 kept: fields are the directory, file, line, name, method, URL as written, status, milliseconds, size, kind and body as shown; headers their names and values one after another. Return the kept file, or an empty string."
            "(%http-keep! (list \"/tmp\" \"/tmp/a.http\" \"1\" \"\" \"GET\" \"{{host}}/\" \"200\" \"5\" \"2\" \"text\" \"ok\") (list) (list))")
(%document! "%http-kept"
            "internal"
            "file"
            "Return a kept response: its name, method, URL as written, file and line, then as %http-send returns one (ok, status, milliseconds, size, kind, body and the headers); or an empty list if it cannot be read."
            "(%http-kept \"/tmp/.http-responses/1-000-GET.200.json\")")
(%document! "%http-auth-begin"
            "internal"
            "text environment-file environment id"
            "Begin signing in to an auth of Security.Auth in http-client.env.json, with no network: return (\"fetch\") to call %http-auth-fetch in a task, (\"browser\" address) once a listener on 127.0.0.1 waits for the browser to come back from the address, (\"device\") to call %http-auth-device-start in a task, or (\"error\" why)."
            "(%http-auth-begin \"GET /\" \"/tmp/http-client.env.json\" \"dev\" \"api\")")
(%document! "%http-auth-fetch"
            "internal"
            "text environment-file environment id"
            "In a task, ask for the token of an auth of Security.Auth in http-client.env.json, by its refresh token if one is kept, else by its Grant Type (Client Credentials or Password), and keep it in memory. Return (\"ok\"), (\"again\") if a refresh token was refused and dropped, or (\"error\" why)."
            "(%http-auth-fetch \"GET {{$auth.token(\\\"api\\\")}}\" \"/tmp/http-client.env.json\" \"dev\" \"api\")")
(%document! "%http-auth-wait"
            "internal"
            "text environment-file environment id"
            "In a task, wait up to five minutes for the browser to come back from signing in by Authorization Code, its state checked, and trade the code (with PKCE's verifier) for a token kept in memory. Return (\"ok\") or (\"error\" why)."
            "(%http-auth-wait \"GET /\" \"/tmp/http-client.env.json\" \"dev\" \"api\")")
(%document! "%http-auth-device-start"
            "internal"
            "text environment-file environment id"
            "In a task, ask the Device Auth URL for a code to sign in with on another device. Return (\"code\" user-code address) or (\"error\" why)."
            "(%http-auth-device-start \"GET /\" \"/tmp/http-client.env.json\" \"dev\" \"api\")")
(%document! "%http-auth-device-poll"
            "internal"
            "text environment-file environment id"
            "In a task, ask the Token URL for the device's token until it is given, refused or five minutes have gone, and keep it in memory. Return (\"ok\") or (\"error\" why)."
            "(%http-auth-device-poll \"GET /\" \"/tmp/http-client.env.json\" \"dev\" \"api\")")
(%document! "%http-auth-forget"
            "internal"
            ""
            "Forget every OAuth token kept in memory; return how many there were."
            "(%http-auth-forget)")

;;; The mode.

(define-major-mode "http-mode" "HTTP"
  "Write requests to send: a request line, headers, a blank line and a body, with ### between requests. C-c C-c sends the one at the cursor."
  (list "*.http" "*.rest"))
(set-setting-for! (list 'mode 'http-mode) 'comment-string "# %s")

(font-lock! "http-comment" (list "mode" "http-mode") "^\\s*(?:#|//).*$" 'comment)
(font-lock! "http-method" (list "mode" "http-mode")
            "^(GET|HEAD|POST|PUT|PATCH|DELETE|OPTIONS|TRACE)\\b" 'keyword 1)
(font-lock! "http-url" (list "mode" "http-mode")
            "^(?:(?:GET|HEAD|POST|PUT|PATCH|DELETE|OPTIONS|TRACE)\\s+)?(https?://\\S+|\\{\\{[^}]+\\}\\}\\S*)" 'string 1)
(font-lock! "http-header" (list "mode" "http-mode") "^([A-Za-z][A-Za-z0-9-]*)\\s*:" 'function 1)
(font-lock! "http-define" (list "mode" "http-mode") "^\\s*(@[A-Za-z0-9_.-]+)\\s*=" 'keyword 1)
(font-lock! "http-name" (list "mode" "http-mode") "^\\s*(?:#|//)\\s*(@name)\\b" 'keyword 1)
(font-lock! "http-variable" (list "mode" "http-mode") "\\{\\{[^}]*\\}\\}" 'type)

;;; Sending.

(define %http-sent (hash))
(define %http-count 0)
;; The requests of http-send-all still to send, and the one the panel shows.
(define %http-queue (list))
(define %http-shown #f)
(define %http-folded #f)
(define %http-revealed #f)
(define %http-environments-chosen (hash))
(define %http-history-rows (list))

(define %http-name "*http-response*")
(define %http-model "http-body")
;; The most lines of a body put in the panel's list: the rest is for w.
(define %http-most-lines 3000)

(define (%http-text cx) (buffer-substring cx 0 (buffer-size cx)))
(define (%http-head cx) (cadr (list-ref (selections cx) (primary-selection cx))))
(define (%http-line cx) (line-at cx (%http-head cx)))

(define (%http-environment-file cx)
  (define path (buffer-path cx))
  (if path
      (let loop ([at (- (string-length path) 1)])
        (cond [(< at 0) ""]
              [(equal? (substring path at (+ at 1)) "/")
               (string-append (substring path 0 (+ at 1)) "http-client.env.json")]
              [else (loop (- at 1))]))
      ""))

(define (%http-directory cx)
  (define file (%http-environment-file cx))
  (if (equal? file "") "" (substring file 0 (- (string-length file) (string-length "http-client.env.json")))))

(define (%http-environment cx)
  (or (hash-try-get %http-environments-chosen (or (buffer-path cx) "")) ""))

;; The id of the auth a failure asks to sign in to, or #f.
(define %http-needs "needs sign-in: ")
(define (%http-needed reason)
  (define n (string-length %http-needs))
  (and (> (string-length reason) n)
       (equal? (substring reason 0 n) %http-needs)
       (substring reason n (string-length reason))))

;; The sign-in under way, as what to send once it ends; and the auth just signed in to,
;; while the request is filled in again, so that it is not signed in to twice.
(define %http-pending #f)
(define %http-signing-in #f)

;; The request at a line, filled in; or #f, having said why not. A request whose token is
;; not there yet starts signing in, and after it ends then is done again: "send" the request,
;; "all" of the file, or "curl" to copy it.
(define (%http-request-at cx line then)
  (define found
    (%http-resolve (%http-text cx) line (%http-environment-file cx) (%http-environment cx)))
  (define reason (if (equal? (car (car found)) "error") (cadr (car found)) #f))
  (define id (and reason (%http-needed reason)))
  (cond [(not reason) found]
        [(not id) (message! cx reason) #f]
        [(equal? id %http-signing-in)
         (message! cx (string-append "Signed in to " id ", but no token came that can be used"))
         #f]
        [%http-pending
         (message! cx (string-append "Signing in to " (hash-ref %http-pending 'id)
                                     ": waiting; M-x http-sign-out stops it"))
         #f]
        [else
         (%http-sign-in! cx (hash 'id id 'path (or (buffer-path cx) "") 'line line 'then then
                                  'text (%http-text cx) 'file (%http-environment-file cx)
                                  'environment (%http-environment cx)))
         #f]))

(define (%http-sign-in! cx then)
  (define id (hash-ref then 'id))
  (define begun (%http-auth-begin (hash-ref then 'text) (hash-ref then 'file)
                                  (hash-ref then 'environment) id))
  (define kind (car begun))
  (set! %http-pending then)
  (cond
    [(equal? kind "error") (set! %http-pending #f) (message! cx (cadr begun))]
    [(equal? kind "browser")
     (%http-open-sign-in! cx (cadr begun))
     (message! cx (string-append "Sign in to " id " in the browser, at " (cadr begun)))
     (%http-auth-task! cx then "%http-signed-in" %http-auth-wait)]
    [(equal? kind "device")
     (message! cx (string-append "Asking for a code to sign in to " id " ..."))
     (%http-auth-task! cx then "%http-device-code" %http-auth-device-start)]
    [else
     (message! cx (string-append "Signing in to " id " ..."))
     (%http-auth-task! cx then "%http-signed-in" %http-auth-fetch)]))

(define (%http-auth-task! cx then done call)
  (start-task! cx "http" done
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "error" (to-string failure)))
                  (call (hash-ref then 'text) (hash-ref then 'file) (hash-ref then 'environment)
                        (hash-ref then 'id))))))

(define (%http-open-sign-in! cx address)
  (when (setting 'http-open-sign-in)
    (with-handler (lambda (failure) #f) (open-external! cx address))))

(define-command "%http-device-code" "http"
  "Show the code to sign in with on another device, and wait for that sign-in."
  "M-x % h t t p - d e v i c e - c o d e RET"
  (lambda (cx)
    (define data (command-data cx))
    (define then %http-pending)
    (when (and then (pair? data))
      (cond
        [(equal? (car data) "code")
         (%http-open-sign-in! cx (caddr data))
         (message! cx (string-append "Enter " (cadr data) " at " (caddr data) " to sign in to "
                                     (hash-ref then 'id)))
         (%http-auth-task! cx then "%http-signed-in" %http-auth-device-poll)]
        [else (set! %http-pending #f) (message! cx (cadr data))]))))

(define-command "%http-signed-in" "http"
  "Send the request that waited for a sign-in, once the sign-in has ended."
  "M-x % h t t p - s i g n e d - i n RET"
  (lambda (cx)
    (define data (command-data cx))
    (define then %http-pending)
    (set! %http-pending #f)
    (when (and then (pair? data))
      (define id (hash-ref then 'id))
      (cond
        [(equal? (car data) "again") (%http-sign-in! cx then)]
        [(not (equal? (car data) "ok")) (message! cx (cadr data))]
        [(not (equal? (or (buffer-path cx) "") (hash-ref then 'path)))
         (message! cx (string-append "Signed in to " id ": send the request again"))]
        [else
         (set! %http-signing-in id)
         (define line (hash-ref then 'line))
         (define after (hash-ref then 'then))
         (cond [(equal? after "all") (%http-send-all! cx)]
               [(equal? after "curl") (%http-copy-curl-at! cx line)]
               [else (%http-send-line! cx line)])
         (set! %http-signing-in #f)]))))

(define-command "http-sign-out" "http"
  "Forget the OAuth tokens of .http files, which are kept in memory only, and stop waiting for a sign-in: the next request that uses one signs in again."
  "M-x h t t p - s i g n - o u t RET"
  (lambda (cx)
    (define count (%http-auth-forget))
    (define waiting %http-pending)
    (set! %http-pending #f)
    (message! cx (cond [waiting (string-append "Stopped signing in to " (hash-ref waiting 'id)
                                               "; forgot " (number->string count) " token(s)")]
                       [(= count 0) "No token to forget"]
                       [else (string-append "Forgot " (number->string count) " token(s)")]))))

(define (%http-context cx request line)
  (define head (car request))
  (hash 'name (car head) 'method (cadr head) 'url (caddr head) 'body (cadddr head)
        'written (list-ref head 4) 'headers (cadr request) 'secrets (caddr request)
        'file (or (buffer-path cx) "") 'line (+ line 1) 'directory (%http-directory cx)))

(define (%http-start! cx context)
  (set! %http-count (+ %http-count 1))
  (define id (number->string %http-count))
  (define seconds (setting 'http-timeout))
  (set! %http-sent (hash-insert %http-sent id context))
  (message! cx (string-append (hash-ref context 'method) " " (hash-ref context 'written) " ..."))
  (start-task! cx "http" "%http-done"
               (lambda ()
                 (with-handler
                  (lambda (failure) (list id "error" (to-string failure)))
                  (cons id (%http-send (hash-ref context 'method) (hash-ref context 'url)
                                       (hash-ref context 'headers) (hash-ref context 'body) seconds
                                       (hash-ref context 'directory)))))))

(define (%http-send-line! cx line)
  (define request (%http-request-at cx line "send"))
  (when request (%http-start! cx (%http-context cx request line))))

(define (%http-send-at! cx) (%http-send-line! cx (%http-line cx)))

(define-command "http-send" "http"
  "Send the request the cursor is in, in an .http file, and show the response in a panel. The editor does not wait: the request is given up after http-timeout seconds. Only https URLs, and http to this machine, are asked."
  "M-x h t t p - s e n d RET"
  (lambda (cx) (%http-send-at! cx)))

(define-command "http-send-all" "http"
  "Send every request of this .http file one after another, showing each response in the panel in turn; one that fails is shown and the others still go."
  "M-x h t t p - s e n d - a l l RET"
  (lambda (cx) (%http-send-all! cx)))

(define (%http-send-all! cx)
  (define lines (map (lambda (row) (string->number (list-ref row 5))) (%http-requests (%http-text cx))))
  (define requests (map (lambda (line) (%http-request-at cx line "all")) lines))
  (cond
    [(null? lines) (message! cx "No request in this buffer")]
    [(member #f requests) #f]
    [else
     (define contexts (map (lambda (request line) (%http-context cx request line)) requests lines))
     (set! %http-queue (cdr contexts))
     (%http-start! cx (car contexts))]))

;; The task has ended: data is the id, then ok, the status, milliseconds, size, kind, body and
;; the headers one after another; or the id, error and why.
(define-command "%http-done" "http" "Show the response of a request that was sent."
  "M-x % h t t p - d o n e RET"
  (lambda (cx)
    (define data (command-data cx))
    (when (and (pair? data) (hash-contains? %http-sent (car data)))
      (define context (hash-ref %http-sent (car data)))
      (set! %http-sent (hash-remove %http-sent (car data)))
      (define ok (equal? (cadr data) "ok"))
      (define kept
        (if (and ok (setting 'http-keep-responses))
            (%http-keep! (list (hash-ref context 'directory) (hash-ref context 'file)
                               (number->string (hash-ref context 'line)) (hash-ref context 'name)
                               (hash-ref context 'method) (hash-ref context 'written)
                               (caddr data) (cadddr data) (list-ref data 4) (list-ref data 5)
                               (list-ref data 6))
                         (list-tail data 7) (hash-ref context 'secrets))
            ""))
      (%http-remember! (hash-ref context 'name) (hash-ref context 'method) (hash-ref context 'written)
                       (if ok (caddr data) "error") (if ok (cadddr data) "0")
                       (hash-ref context 'file) (hash-ref context 'line) kept)
      (set! %http-shown
            (if ok
                (hash 'context context 'status (string->number (caddr data)) 'ms (cadddr data)
                      'size (list-ref data 4) 'kind (list-ref data 5) 'body (list-ref data 6)
                      'headers (list-tail data 7))
                (hash 'context context 'status 0 'error (caddr data))))
      (set! %http-folded #t)
      (set! %http-revealed #f)
      (%http-show! cx)
      (message! cx (string-append (hash-ref context 'method) " " (hash-ref context 'written) ": "
                                  (if ok (string-append (caddr data) " in " (cadddr data) " ms") (caddr data))
                                  " (C-c C-r shows the response)"))
      (unless (null? %http-queue)
        (define next (car %http-queue))
        (set! %http-queue (cdr %http-queue))
        (%http-start! cx next)))))

;;; The panel.

(define (%http-size-text bytes)
  (define n (string->number bytes))
  (cond [(< n 1000) (string-append bytes " B")]
        [(< n 1000000) (string-append (number->string (/ (round (/ n 100)) 10.0)) " kB")]
        [else (string-append (number->string (/ (round (/ n 100000)) 10.0)) " MB")]))

(define (%http-status-chip status)
  (cond [(= status 0) "chip-error"]
        [(< status 300) "chip-success"]
        [(< status 400) "chip-info"]
        [(< status 500) "chip-warning"]
        [else "chip-error"]))

(define (%http-status-text status)
  (cond [(= status 0) "error"] [else (number->string status)]))

(define (%http-hidden text)
  (define context (hash-ref %http-shown 'context))
  (if %http-revealed text (%http-mask text (hash-ref context 'secrets))))

(define (%http-pairs flat)
  (if (or (null? flat) (null? (cdr flat)))
      (list)
      (cons (cons (car flat) (cadr flat)) (%http-pairs (cddr flat)))))

(define (%http-row key text face)
  (list key "" text "" #f face))

(define (%http-split-lines text)
  (split-many text "\n"))

(define (%http-body-rows shown)
  (define lines (%http-split-lines (%http-hidden (hash-ref shown 'body))))
  (define kept (if (> (length lines) %http-most-lines) (take lines %http-most-lines) lines))
  (append
   (list (%http-row "b" "Body" "ui-heading"))
   (if (equal? (hash-ref shown 'kind) "binary")
       (list (%http-row "b0" (string-append "  binary, " (%http-size-text (hash-ref shown 'size)) ": w saves it") "ui-muted"))
       (let loop ([left kept] [n 1] [rows (list)])
         (if (null? left)
             (reverse rows)
             (loop (cdr left) (+ n 1)
                   (cons (%http-row (string-append "b" (number->string n)) (string-append "  " (car left)) "ui-text") rows)))))
   (if (> (length lines) %http-most-lines)
       (list (%http-row "bm" (string-append "  ... " (number->string (- (length lines) %http-most-lines)) " more lines: w saves them all") "ui-muted"))
       (list))))

(define (%http-rows)
  (define shown %http-shown)
  (if (hash-contains? shown 'error)
      (list (%http-row "e" (string-append "  " (hash-ref shown 'error)) "ui-text")
            (%http-row "e1" "  r sends it again" "ui-muted"))
      (let ([pairs (%http-pairs (hash-ref shown 'headers))])
        (append
         (list (%http-row "h" (string-append (if %http-folded "▸ " "▾ ") "Headers (" (number->string (length pairs)) ")") "ui-heading"))
         (if %http-folded
             (list)
             (let loop ([left pairs] [n 1] [rows (list)])
               (if (null? left)
                   (reverse rows)
                   (loop (cdr left) (+ n 1)
                         (cons (%http-row (string-append "h" (number->string n))
                                          (string-append "  " (car (car left)) ": "
                                                         (if (and (not %http-revealed) (%http-private-header? (car (car left))))
                                                             "••••"
                                                             (%http-hidden (cdr (car left)))))
                                          "ui-text")
                               rows)))))
         (%http-body-rows shown)))))

(define (%http-state)
  (define shown %http-shown)
  (define context (hash-ref shown 'context))
  (hash 'chips (list (list (string-append " " (%http-status-text (hash-ref shown 'status)) " ")
                           (%http-status-chip (hash-ref shown 'status))))
        'time (if (hash-contains? shown 'ms) (string-append (hash-ref shown 'ms) " ms") "")
        'size (if (hash-contains? shown 'size) (%http-size-text (hash-ref shown 'size)) "")
        'request (string-append (hash-ref context 'method) " "
                                (if %http-revealed (hash-ref context 'url) (hash-ref context 'written)))
        'name (hash-ref context 'name)
        'revealed %http-revealed))

(define (%http-keys-row)
  (define (cap key label)
    (list (text (%ui-keycaps key)) (text label 'face 'ui-muted)))
  (list (apply row (cons (list 'gap 1) (append (cap "TAB" "fold") (cap "w" "save") (cap "r" "resend"))))
        (apply row (cons (list 'gap 1) (append (cap "c" "curl") (cap "v" "reveal") (cap "y" "copy line"))))
        (apply row (cons (list 'gap 1) (append (cap "o" "open as text") (cap "q" "leave"))))))

;; As the design's Debug panel: the title and the keys above, a rule, then the sections.
(define-component "http-response"
  (lambda (state)
    (framed
     (list 'border 'none 'full #t 'tab-key "tab" 'background 'agenda-panel)
     (framed (list 'border 'none 'padding 1)
             (column (list 'gap 0)
                     (text "HTTP response" 'face 'ui-heading)
                     (apply column (cons (list 'gap 0) (%http-keys-row)))
                     (separator)
                     (row (list 'gap 1)
                          (text (append (hash-ref state 'chips)
                                        (if (equal? (hash-ref state 'time) "") (list) (list (list (string-append " " (hash-ref state 'time) " ") "chip-muted")))
                                        (if (equal? (hash-ref state 'size) "") (list) (list (list (string-append " " (hash-ref state 'size) " ") "chip-muted")))
                                        (if (hash-ref state 'revealed) (list (list " revealed " "chip-warning")) (list)))))
                     (text (string-append (hash-ref state 'request)
                                          (if (equal? (hash-ref state 'name) "") "" (string-append "   # " (hash-ref state 'name))))
                           'face 'ui-muted)))
     (framed (list 'border 'none 'padding 1 'grow #t)
             (ui-list %http-model 'label "Response" 'rows 1 'grow #t 'focus #t))))
  ;; TAB is the panel's, to fold the headers, and does not move between elements.
  (lambda (state event)
    (when (and (equal? (ui-event-name event) "activate") (equal? (ui-event-key event) "tab"))
      (run-command! (ui-event-context) "http-response-fold"))
    state)
  (hash 'chips (list) 'time "" 'size "" 'request "" 'name "" 'revealed #f))

(define-major-mode "http-response-mode" "HTTP response"
  "Keys of the response panel: TAB folds the headers, w saves the body, r sends the request again, c copies it as curl, v shows what is masked, y copies the line at the cursor, o opens the response as text, j and k move, q leaves."
  (list %http-name))
(display-rule! 'http-response (list 'name %http-name) (list 'panel-right) (list 'columns 52) #t)
(set-setting-for! (list 'mode 'http-response-mode) 'line-numbers 'off)

(define (%http-show! cx)
  (ui-open! cx "http-response" %http-name)
  (ui-set-state! cx %http-name (%http-state))
  (ui-model-set! cx %http-name %http-model (%http-rows))
  (ui-focus! cx %http-name %http-model))

(define (%http-redraw! cx)
  (when %http-shown
    (ui-set-state! cx %http-name (%http-state))
    (ui-model-set! cx %http-name %http-model (%http-rows))))

;; Gives the keyboard to the panel, which a response that comes while you type does not take.
(define-command "http-response-panel" "http"
  "Go to the response panel, showing the last response; its keys are TAB, w, r, c, v, y, o, j, k and q."
  "M-x h t t p - r e s p o n s e - p a n e l RET"
  (lambda (cx)
    (if %http-shown
        (begin (%http-show! cx) (%http-redraw! cx))
        (message! cx "No response yet"))))

(define-command "http-response-fold" "http"
  "Fold the headers of the response in the panel, or open them."
  "M-x h t t p - r e s p o n s e - f o l d RET"
  (lambda (cx)
    (set! %http-folded (not %http-folded))
    (%http-redraw! cx)))

(define-command "http-response-reveal" "http"
  "Show what the response panel masks (the values of Authorization and Cookie headers, and of your environment) as it is, or mask it again."
  "M-x h t t p - r e s p o n s e - r e v e a l RET"
  (lambda (cx)
    (set! %http-revealed (not %http-revealed))
    (%http-redraw! cx)))

(define-command "http-response-resend" "http"
  "Send the request of the response in the panel again, as it was sent."
  "M-x h t t p - r e s p o n s e - r e s e n d RET"
  (lambda (cx)
    (cond [(not %http-shown) (message! cx "No response to send again")]
          [(hash-contains? (hash-ref %http-shown 'context) 'kept) (message! cx %http-kept-note)]
          [else (%http-start! cx (hash-ref %http-shown 'context))])))

(define %http-kept-note
  "This response was kept from before: send its request from its file, which o in http-history opens")

(define (%http-copy-curl! cx context)
  (copy! cx (list (%http-curl (hash-ref context 'method) (hash-ref context 'url)
                              (hash-ref context 'headers) (hash-ref context 'body))))
  (message! cx "Copied the request as curl"))

(define-command "http-response-copy-as-curl" "http"
  "Copy the request of the response in the panel as a curl command, with its secrets in it."
  "M-x h t t p - r e s p o n s e - c o p y - a s - c u r l RET"
  (lambda (cx)
    (cond [(not %http-shown) (message! cx "No response to copy")]
          [(hash-contains? (hash-ref %http-shown 'context) 'kept) (message! cx %http-kept-note)]
          [else (%http-copy-curl! cx (hash-ref %http-shown 'context))])))

(define-command "http-response-save" "http"
  "Ask for a file and write the body of the response in the panel to it, exactly as it came; one that exists is replaced only after you say yes."
  "M-x h t t p - r e s p o n s e - s a v e RET"
  (lambda (cx)
    (cond [(not %http-shown) (message! cx "No response to save")]
          [(hash-contains? (hash-ref %http-shown 'context) 'kept)
           (message! cx (string-append "This response was kept from before, in " (hash-ref (hash-ref %http-shown 'context) 'kept)))]
          [else (prompt-file! cx "Save body to: " "%http-response-saved" (default-directory cx))])))

(define %http-saving #f)

(define-command "%http-response-saved" "http" "Write the response's body to the file that was asked for."
  "M-x % h t t p - r e s p o n s e - s a v e d RET"
  (lambda (cx)
    (define path (prompt-answer cx))
    (when (and path (not (equal? path "")))
      (set! %http-saving path)
      (define done (%http-save path #f))
      (if (equal? done "exists")
          (prompt! cx (string-append path " exists; overwrite? ") "%http-response-overwrite" (list "yes" "no"))
          (message! cx done)))))

(define-command "%http-response-overwrite" "http" "Replace the file the body was to be saved to, if it was said yes."
  "M-x % h t t p - r e s p o n s e - o v e r w r i t e RET"
  (lambda (cx)
    (if (and %http-saving (equal? (prompt-answer cx) "yes"))
        (message! cx (%http-save %http-saving #t))
        (message! cx "Not saved"))))

;; The row of the list at its cursor, or the first.
(define (%http-row-at cx)
  (define rows (%http-rows))
  (define on (ui-model-cursor cx %http-name %http-model))
  (let loop ([left rows])
    (cond [(null? left) (if (null? rows) #f (car rows))]
          [(equal? (car (car left)) on) (car left)]
          [else (loop (cdr left))])))

;; Moves the cursor of the list by so many rows, as j and k do with Evil on.
(define (%http-step! cx step)
  (define keys (map car (%http-rows)))
  (define on (ui-model-cursor cx %http-name %http-model))
  (define here
    (let loop ([left keys] [n 0])
      (cond [(null? left) #f]
            [(equal? (car left) on) n]
            [else (loop (cdr left) (+ n 1))])))
  (unless (null? keys)
    (define to (if here (max 0 (min (- (length keys) 1) (+ here step))) 0))
    (ui-model-view! cx %http-name %http-model (list-ref keys to) (list))))

(define-command "http-response-next-line" "http"
  "Move the cursor of the response panel down a line; j with Evil on."
  "M-x h t t p - r e s p o n s e - n e x t - l i n e RET"
  (lambda (cx) (if %http-shown (%http-step! cx 1) (message! cx "No response yet"))))

(define-command "http-response-previous-line" "http"
  "Move the cursor of the response panel up a line; k with Evil on."
  "M-x h t t p - r e s p o n s e - p r e v i o u s - l i n e RET"
  (lambda (cx) (if %http-shown (%http-step! cx -1) (message! cx "No response yet"))))

(define-command "http-response-copy-line" "http"
  "Copy the line of the response panel at the cursor, as it is shown: what is masked stays masked unless v has shown it."
  "M-x h t t p - r e s p o n s e - c o p y - l i n e RET"
  (lambda (cx)
    (define found (and %http-shown (%http-row-at cx)))
    (if found
        (let* ([shown (list-ref found 2)]
               [line (if (starts-with? shown "  ") (substring shown 2 (string-length shown)) shown)])
          (copy! cx (list line))
          (message! cx (string-append "Copied " line)))
        (message! cx "No response to copy from"))))

;; The response as text: the request, the status, every header and the whole body, masked
;; as the panel masks them.
(define (%http-response-text)
  (define shown %http-shown)
  (define state (%http-state))
  (define head
    (string-append (hash-ref state 'request) "\n"
                   (if (hash-contains? shown 'error)
                       (hash-ref shown 'error)
                       (string-append (%http-status-text (hash-ref shown 'status))
                                      (if (equal? (hash-ref state 'time) "") "" (string-append "  " (hash-ref state 'time)))
                                      (if (equal? (hash-ref state 'size) "") "" (string-append "  " (hash-ref state 'size)))))
                   "\n"))
  (if (hash-contains? shown 'error)
      head
      (string-append
       head "\n"
       (apply string-append
              (map (lambda (pair)
                     (string-append (car pair) ": "
                                    (if (and (not %http-revealed) (%http-private-header? (car pair)))
                                        "••••"
                                        (%http-hidden (cdr pair)))
                                    "\n"))
                   (%http-pairs (hash-ref shown 'headers))))
       "\n"
       (if (equal? (hash-ref shown 'kind) "binary")
           "(not text: w in the panel saves it)\n"
           (%http-hidden (hash-ref shown 'body))))))

(define-major-mode "http-response-text-mode" "HTTP response text"
  "The last response as text, to search, select and copy in: q leaves."
  (list "*http-response-text*"))
(bind-key-in "http-response-text-mode" "q" "quit-window")

(define-command "http-response-open" "http"
  "Open the last response as text in a buffer, the whole body and every header, to search, select and copy in as in any buffer; masked as the panel is, unless v has shown it."
  "M-x h t t p - r e s p o n s e - o p e n RET"
  (lambda (cx)
    (if %http-shown
        (begin
          (set-buffer-text! cx "*http-response-text*" (%http-response-text))
          (display-buffer cx "*http-response-text*"))
        (message! cx "No response yet"))))

(for-each
 (lambda (binding) (bind-key-in "http-response-mode" (car binding) (cadr binding)))
 (list (list "TAB" "http-response-fold")
       (list "y" "http-response-copy-line")
       (list "o" "http-response-open")
       (list "j" "http-response-next-line")
       (list "k" "http-response-previous-line")
       (list "w" "http-response-save")
       (list "r" "http-response-resend")
       (list "c" "http-response-copy-as-curl")
       (list "v" "http-response-reveal")
       (list "q" "quit-window")))

;;; The other commands of the mode.

(define-command "http-copy-as-curl" "http"
  "Copy the request the cursor is in as a curl command, with its variables filled in and its secrets in it."
  "M-x h t t p - c o p y - a s - c u r l RET"
  (lambda (cx) (%http-copy-curl-at! cx (%http-line cx))))

(define (%http-copy-curl-at! cx line)
  (define request (%http-request-at cx line "curl"))
  (when request (%http-copy-curl! cx (%http-context cx request line))))

(define-command "http-environment" "http"
  "Choose the environment of this .http file: one of those in the http-client.env.json beside it, or a .env.NAME file beside it, whose variables fill {{name}} (those of $shared and of .env are always there, and the .env files win over the JSON). Variables the file defines with @name = value win over the environment's."
  "M-x h t t p - e n v i r o n m e n t RET"
  (lambda (cx)
    (define names (%http-environments (%http-environment-file cx)))
    (if (null? names)
        (message! cx "No http-client.env.json or .env.NAME file beside this file: C-c C-n makes one")
        (prompt! cx "Environment: " "%http-environment-set" names))))

(define-command "http-environment-file" "http"
  "Open the http-client.env.json beside this .http file, first writing one with $shared, dev and prod if there is none. Keep secrets in .env files beside it instead, which most projects leave out of Git."
  "M-x h t t p - e n v i r o n m e n t - f i l e RET"
  (lambda (cx)
    (define path (%http-environment-file cx))
    (if (equal? path "")
        (message! cx "Save this buffer as a file first")
        (let ([done (%http-create-environment path)])
          (when (member done (list "created" "exists")) (open-file! cx path))
          (message! cx (cond [(equal? done "created") "Wrote http-client.env.json: C-c C-e chooses an environment"]
                             [(equal? done "exists") "http-client.env.json"]
                             [else done]))))))

(define-command "%http-environment-set" "http" "Use the environment that was chosen for this .http file."
  "M-x % h t t p - e n v i r o n m e n t - s e t RET"
  (lambda (cx)
    (define name (prompt-answer cx))
    (when (and name (buffer-path cx))
      (set! %http-environments-chosen (hash-insert %http-environments-chosen (buffer-path cx) name))
      (message! cx (string-append "Environment " name)))))

(define (%http-jump! cx line)
  (define at (line-start cx line))
  (select! cx (list (list at at)) 0))

(define (%http-move! cx forward)
  (define here (%http-line cx))
  (define starts (map (lambda (row) (string->number (list-ref row 5))) (%http-requests (%http-text cx))))
  (define found
    (if forward
        (filter (lambda (at) (> at here)) starts)
        (reverse (filter (lambda (at) (< at here)) starts))))
  (if (null? found)
      (message! cx (if forward "No later request" "No earlier request"))
      (%http-jump! cx (car found))))

(define-command "http-next-request" "http" "Move to the request line of the next request in this .http file."
  "M-x h t t p - n e x t - r e q u e s t RET"
  (lambda (cx) (%http-move! cx #t)))
(define-command "http-previous-request" "http" "Move to the request line of the request before the cursor in this .http file."
  "M-x h t t p - p r e v i o u s - r e q u e s t RET"
  (lambda (cx) (%http-move! cx #f)))

(for-each
 (lambda (binding) (bind-key-in "http-mode" (car binding) (cadr binding)))
 (list (list "C-c C-c" "http-send")
       (list "C-c C-a" "http-send-all")
       (list "C-c C-e" "http-environment")
       (list "C-c C-n" "http-environment-file")
       (list "C-c C-v" "http-add-variable")
       (list "C-c C-k" "http-copy-as-curl")
       (list "C-c C-r" "http-response-panel")
       (list "M-n" "http-next-request")
       (list "M-p" "http-previous-request")))

;;; A value made a variable: the selection, or the value on the cursor's line, goes to a .env
;;; file or the JSON file beside this one, and {{name}} takes its place.

(define-setting 'http-code-lenses #t)
(document-setting! 'http-code-lenses
  "When true, a row above each request of an .http file offers to make the selected value a variable, as C-c C-v does.")

;; While the prompts are open: the buffer, where the value is, the value, and the places offered.
(define %http-adding #f)

;; The selected value, or the one on the cursor's line: (start end value suggested-name), or #f.
(define (%http-value-to-add cx)
  (define chosen (filter (lambda (s) (not (= (car s) (cadr s)))) (selections cx)))
  (if (pair? chosen)
      (let* ([one (car chosen)]
             [start (min (car one) (cadr one))]
             [end (max (car one) (cadr one))])
        (list start end (buffer-substring cx start end) ""))
      (let* ([line (%http-line cx)]
             [from (line-start cx line)]
             [found (%http-value-on-line (buffer-substring cx from (line-end cx line)))])
        (if (null? found)
            #f
            (let ([start (+ from (string->number (car found)))]
                  [end (+ from (string->number (cadr found)))])
              (list start end (buffer-substring cx start end) (caddr found)))))))

(define-command "http-add-variable" "http"
  "Make the selected value, or with none the value of the header or @name = value on the cursor's line, a variable: name it, choose where it goes (a .env file, which most projects leave out of Git, or an environment of http-client.env.json, made if missing), and {{name}} takes its place. A name that has a value there is replaced only if you say so."
  "M-x h t t p - a d d - v a r i a b l e RET"
  (lambda (cx)
    (define path (%http-environment-file cx))
    (define found (%http-value-to-add cx))
    (cond
      [(equal? path "") (message! cx "Save this buffer as a file first")]
      [(not found) (message! cx "Select a value, or put the cursor on a header or @name = value line")]
      [(equal? (trim (list-ref found 2)) "") (message! cx "The selection is empty")]
      [else
       (set! %http-adding (list (buffer-name cx) found (%http-variable-targets path)))
       (prompt-text! cx "Variable name: " "%http-add-variable-named" (list-ref found 3))])))

(define-command "%http-add-variable-named" "http" "Ask where the variable being added goes."
  "M-x % h t t p - a d d - v a r i a b l e - n a m e d RET"
  (lambda (cx)
    (define name (trim (or (prompt-answer cx) "")))
    (cond
      [(not %http-adding) #f]
      [(or (equal? name "") (not (%http-variable-name? name)))
       (set! %http-adding #f)
       (message! cx "A variable's name is letters, digits, _, - and ., with no space")]
      [else
       (set! %http-adding (append %http-adding (list name)))
       (prompt! cx (string-append "Add " name " to: ") "%http-add-variable-to"
                (map car (list-ref %http-adding 2)))])))


;; Writes the variable, asking first to replace one; force is whether that was said yes to.
(define (%http-add-variable-in! cx target force)
  (define found (list-ref %http-adding 1))
  (define name (list-ref %http-adding 3))
  (define done (%http-set-variable (cadr target) (caddr target) name (list-ref found 2) force))
  (cond
    [(equal? done "exists")
     (set! %http-adding (append %http-adding (list target)))
     (prompt! cx (string-append name " has a value in " (car target) ". Replace it? ")
              "%http-add-variable-replace" (list "no" "yes"))]
    [(equal? done "done")
     (set! %http-adding #f)
     (replace! cx (car found) (cadr found) (string-append "{{" name "}}"))
     (message! cx (string-append "Added " name " to " (car target)))]
    [else (set! %http-adding #f) (message! cx done)]))

(define-command "%http-add-variable-to" "http" "Add the variable to the place chosen."
  "M-x % h t t p - a d d - v a r i a b l e - t o RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define target
      (and %http-adding answer
           (let ([rows (filter (lambda (row) (equal? (car row) answer)) (list-ref %http-adding 2))])
             (and (pair? rows) (car rows)))))
    (if target
        (%http-add-variable-in! cx target #f)
        (begin (set! %http-adding #f) (message! cx "Nothing was added")))))

(define-command "%http-add-variable-replace" "http" "Replace the variable's value, if it was said yes."
  "M-x % h t t p - a d d - v a r i a b l e - r e p l a c e RET"
  (lambda (cx)
    (if (and %http-adding (equal? (prompt-answer cx) "yes"))
        (%http-add-variable-in! cx (list-ref %http-adding 4) #t)
        (begin (set! %http-adding #f) (message! cx "Nothing was added")))))

;; The rows above each request that offer C-c C-v, for the mouse; the key does the same.
(define (%http-draw-lenses! cx)
  (define name (buffer-name cx))
  (undecorate! cx name "http-lens")
  (when (buffer-setting cx 'http-code-lenses)
    (for-each (lambda (row)
                (decorate-line! cx name "http-lens" (string->number (list-ref row 5)) 'above
                                "Add the selected value as a variable  C-c C-v" 'code-lens
                                "http-add-variable"))
              (%http-requests (%http-text cx)))))

(add-hook! "http-mode-hook" "http-lenses" %http-draw-lenses!)
(add-hook! "file-saved-hook" "http-lenses"
           (lambda (cx) (when (equal? (major-mode cx) "http-mode") (%http-draw-lenses! cx))))

;;; The history.

(define-major-mode "http-history-mode" "HTTP history"
  "The requests sent from .http files, newest first: RET shows the response kept of one, d compares it with the one kept before it of the same request, o opens the request in its file, g lists them again, q leaves."
  (list "*http-history*"))

(define-command "http-history" "http"
  "List the requests sent from .http files, newest first, with their status and time: RET shows the response kept of one in the panel, d compares it with the one before, o opens the request in its file. The list keeps the method, the URL as written without its query, the status and the time, never a header, a body or the value of a variable; the responses are kept, masked, beside their files (see http-keep-responses)."
  "M-x h t t p - h i s t o r y RET"
  (lambda (cx)
    (set! %http-history-rows (%http-history))
    (set-buffer-text! cx "*http-history*"
                      (if (null? %http-history-rows)
                          "No request sent yet\n"
                          (apply string-append
                                 (map (lambda (row)
                                        (string-append (list-ref row 0) "  " (list-ref row 2) " " (list-ref row 3)
                                                       "  " (list-ref row 4) "  " (list-ref row 5) " ms"
                                                       (if (equal? (list-ref row 1) "") "" (string-append "  # " (list-ref row 1)))
                                                       (if (equal? (list-ref row 8) "") "" "  ●")
                                                       "\n"))
                                      %http-history-rows))))
    (display-buffer cx "*http-history*")))

(define-command "http-history-open" "http" "Open the request the cursor is on in the history in its file, in another window."
  "M-x h t t p - h i s t o r y - o p e n RET"
  (lambda (cx)
    (define n (%http-line cx))
    (if (< n (length %http-history-rows))
        (let ([row (list-ref %http-history-rows n)])
          (use-other-window! cx)
          (open-file! cx (list-ref row 6))
          (show-at-line! cx (string->number (list-ref row 7))))
        (message! cx "No request here"))))
(define (%http-history-row cx)
  (define n (%http-line cx))
  (and (< n (length %http-history-rows)) (list-ref %http-history-rows n)))

;; A kept response as the panel shows one, from what %http-kept returns.
(define (%http-shown-of data path)
  (define context
    (hash 'name (list-ref data 0) 'method (list-ref data 1) 'url (list-ref data 2)
          'written (list-ref data 2) 'file (list-ref data 3)
          'line (or (string->number (list-ref data 4)) 1) 'headers (list) 'body ""
          'secrets (list) 'directory "" 'kept path))
  (define sent (list-tail data 5))
  (hash 'context context 'status (string->number (list-ref sent 1)) 'ms (list-ref sent 2)
        'size (list-ref sent 3) 'kind (list-ref sent 4) 'body (list-ref sent 5)
        'headers (list-tail sent 6)))

(define-command "http-history-show" "http"
  "Show in the response panel the response kept of the request the cursor is on in the history, as it came, its secrets masked."
  "M-x h t t p - h i s t o r y - s h o w RET"
  (lambda (cx)
    (define row (%http-history-row cx))
    (define path (if row (list-ref row 8) ""))
    (define data (if (equal? path "") (list) (%http-kept path)))
    (cond [(not row) (message! cx "No request here")]
          [(equal? path "") (message! cx "No response was kept of this request")]
          [(null? data) (message! cx "Its kept response is gone")]
          [else
           (set! %http-shown (%http-shown-of data path))
           (set! %http-folded #t)
           (set! %http-revealed #f)
           (%http-show! cx)])))

;; A kept response as text to compare: the status, the headers and the body.
(define (%http-kept-text data)
  (define sent (list-tail data 5))
  (string-append (list-ref sent 1) "\n"
                 (apply string-append
                        (map (lambda (pair) (string-append (car pair) ": " (cdr pair) "\n"))
                             (%http-pairs (list-tail sent 6))))
                 "\n" (list-ref sent 5)))

(define-command "http-history-compare" "http"
  "Compare the response kept of the request the cursor is on in the history with the one kept before it of the same request (the same method, URL as written and file), as a diff."
  "M-x h t t p - h i s t o r y - c o m p a r e RET"
  (lambda (cx)
    (define row (%http-history-row cx))
    (define same
      (and row
           (filter (lambda (other)
                     (and (equal? (list-ref other 2) (list-ref row 2))
                          (equal? (list-ref other 3) (list-ref row 3))
                          (equal? (list-ref other 6) (list-ref row 6))
                          (not (equal? (list-ref other 8) ""))))
                   (list-tail %http-history-rows (+ (%http-line cx) 1)))))
    (cond [(not row) (message! cx "No request here")]
          [(equal? (list-ref row 8) "") (message! cx "No response was kept of this request")]
          [(null? same) (message! cx "No response of this request was kept before it")]
          [else
           (define now (%http-kept (list-ref row 8)))
           (define before (%http-kept (list-ref (car same) 8)))
           (if (or (null? now) (null? before))
               (message! cx "A kept response is gone")
               (begin
                 (set-diff-text! cx "*http-compare*"
                                 (string-append (list-ref row 2) " " (list-ref row 3) ", "
                                                (list-ref (car same) 0) " and " (list-ref row 0))
                                 (%http-kept-text before) (%http-kept-text now) "" 3)
                 (display-buffer cx "*http-compare*")))])))

(define-command "http-history-refresh" "http"
  "List the requests sent from .http files again, with those sent since."
  "M-x h t t p - h i s t o r y - r e f r e s h RET"
  (lambda (cx) (run-command! cx "http-history")))

(bind-key-in "http-history-mode" "RET" "http-history-show")
(bind-key-in "http-history-mode" "o" "http-history-open")
(bind-key-in "http-history-mode" "d" "http-history-compare")
(bind-key-in "http-history-mode" "g" "http-history-refresh")
(define-reload! "http-history-mode" "http-history-refresh")
(bind-key-in "http-history-mode" "q" "quit-window")
