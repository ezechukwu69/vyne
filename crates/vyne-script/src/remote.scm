;; Machines reached by name (M23): remote:NAME for a host kept, ssh:user@host typed, and the
;; panel that keeps the hosts. Connecting is what opening a remote name already does
;; (vyne_core::remote); the hosts and their checks are Rust's (remote-saved-hosts and the
;; rest), kept in remote-hosts.json in the state directory, which holds no password or
;; passphrase. M-x, find-file and the project switcher take ssh: and remote: through
;; %open-place-typed! (commands.scm). The panel is drawn as the agent picker is. See
;; docs/site/remote.md.

(define %remote-surface "*remote hosts*")
(display-rule! 'remote-hosts (list 'name %remote-surface) (list 'panel-right) (list 'columns 84) #t)

(define-major-mode "remote-hosts-mode" "Remote hosts"
  "Keep the machines remote:NAME reaches: TAB moves between the hosts, the fields and the actions, RET presses one."
  (list %remote-surface))

;; Why Rust refused, as a sentence.
(define (%remote-said failure)
  (if (error-object? failure) (error-object-message failure) (to-string failure)))

;; The transports a host has, as Rust keeps them and as the choice shows them.
(define %remote-transports (list "ssh" "tailscale"))
(define %remote-transport-labels (list "ssh" "tailscale ssh"))

(define (%remote-pad text width)
  (if (>= (string-length text) width)
      text
      (string-append text (make-string (- width (string-length text)) #\space))))

;; A row of remote-saved-hosts: key, name, transport, user, host, port, key file.
(define (%remote-login host)
  (string-append (if (equal? (list-ref host 3) "") "" (string-append (list-ref host 3) "@"))
                 (list-ref host 4)
                 (if (equal? (list-ref host 5) "") "" (string-append ":" (list-ref host 5)))))

;; What the list says of a host: how it is reached, and with which key.
(define (%remote-about host)
  (string-append (if (equal? (list-ref host 2) "tailscale") "tailscale ssh" "ssh")
                 " · " (%remote-login host)
                 (if (equal? (list-ref host 6) "") "" (string-append " · key " (%remote-file-name (list-ref host 6))))))

;; The last part of a path: the list names a key file by it, the form by its whole path.
(define (%remote-file-name path)
  (define parts (split-many path "/"))
  (list-ref parts (- (length parts) 1)))

;; The panel's state: the hosts, and the form filled from one of them (#f for a new one).
(define (%remote-state hosts host note bad)
  (define row (or host (list "" "" "ssh" "" "" "" "")))
  (hash 'hosts hosts 'key (list-ref row 0) 'name (list-ref row 1)
        'method (if (equal? (list-ref row 2) "tailscale") 1 0)
        'user (list-ref row 3) 'host (list-ref row 4) 'port (list-ref row 5)
        'identity (list-ref row 6) 'note note 'bad bad))

(define (%remote-find hosts key)
  (let loop ([left hosts])
    (cond [(null? left) #f]
          [(equal? (car (car left)) key) (car left)]
          [else (loop (cdr left))])))

;; The form is in a card without padding, as a panel is short; the hosts are rows of a list,
;; which are drawn taller than a card's rows and so stand outside one.
;; A host of the list: chosen (its form is the one below) or not.
(define (%remote-row host chosen)
  (define name (list-ref host 1))
  (ui-row-button (if (equal? name "") (%remote-login host) name)
            (list (list (if chosen "  ▸ " "  ○ ") (if chosen "success" "ui-muted"))
                  (list (%remote-pad (if (equal? name "") "(remembered)" name) 18)
                        (if chosen "ui-heading" "ui-text"))
                  (list (%remote-about host) "ui-muted")
                  (list (if chosen "  (open)" "") "ui-muted"))
            (if (equal? name "") (list) (list (list (string-append "remote:" name) "link")))
            'key (string-append "host:" (car host))))

(define-component "remote-hosts"
  (lambda (state)
    (define hosts (hash-ref state 'hosts))
    (define key (hash-ref state 'key))
    (define ssh? (= (hash-ref state 'method) 0))
    ;; A field with its label beside it: a field with a placeholder draws none of its own.
    (define (field label name hint)
      (row (list 'gap 1)
           (text (%remote-pad label 10) 'face 'ui-muted)
           (ui-field label (hash-ref state name) 'key (symbol->string name) 'width 40 'grow #t
                     'placeholder hint)))
    (define note (hash-ref state 'note))
    (framed
     (list 'border 'none 'padding 1)
     (column
      (list 'gap 0)
      (row (list 'gap 1)
           (text "Remote hosts" 'face 'ui-heading)
           (ui-fill)
           (text (append (ui-keycaps "TAB") (list (list "next   " "ui-muted"))
                         (ui-keycaps "RET") (list (list "press" "ui-muted")))))
      (spacer 1)
      (text (string-append "HOSTS · " (number->string (length hosts))) 'face 'subtle)
      (if (null? hosts)
          (text "None kept yet: fill in the form below and save it." 'face 'subtle)
          (apply column (map (lambda (host) (%remote-row host (equal? (car host) key))) hosts)))
      (ui-row-button "New host" (list (list "  +  " "link") (list "New host" "ui-text")) (list) 'key "new")
      (spacer 1)
      (framed (list 'border 'rounded)
               (text (if (equal? key "") "NEW HOST" (string-append "HOST " (string-upcase (hash-ref state 'name))))
                     'face 'subtle)
               (field "Name" 'name "what remote:NAME calls it")
               (row (list 'gap 1)
                    (text (%remote-pad "Transport" 10) 'face 'ui-muted)
                    (ui-choice "Transport" %remote-transport-labels (hash-ref state 'method) 'key "method" 'hide-label #t))
               (field "Host" 'host (if ssh? "an address, or a name of ~/.ssh/config" "the machine's tailnet name"))
               (field "User" 'user "the one ssh would use")
               (field "Port" 'port "22")
               (if ssh?
                   (field "Key file" 'identity "optional: ~/.ssh/id_ed25519; asked for if the login wants one")
                   (spacer 0))
               (if ssh?
                   (spacer 0)
                   (text "tailscale ssh logs in as your tailnet allows, with no key file, and needs Tailscale SSH on that machine. Without it, choose ssh and its MagicDNS name."
                         'face 'subtle 'wrap #t))
               (text "No password or passphrase is kept: ssh-agent or the prompt asks for them." 'face 'subtle 'wrap #t))
      (spacer 1)
      ;; What the last action said, just over the actions: a warning when it failed.
      (if (equal? note "")
          (spacer 0)
          (if (hash-ref state 'bad)
              (text (string-append "▲  " note) 'face 'warning 'wrap #t)
              (text (string-append "✓  " note) 'face 'ui-muted 'wrap #t)))
      (column
       (ui-row-button "Save" (list (list "Save" "success")) (ui-keycaps "C-c C-s") 'key "save")
       (ui-row-button "Connect" (list (list "Save and connect" "ui-text")) (ui-keycaps "C-c C-c") 'key "connect")
       (if (equal? key "")
           (spacer 0)
           (ui-row-button "Remove" (list (list "Remove" "warning")) (ui-keycaps "C-c C-d") 'key "remove"))
       (ui-row-button "Leave" (list (list "Close" "ui-muted")) (ui-keycaps "C-g") 'key "leave")))))
  (lambda (state event)
    (define cx (ui-event-context))
    (define name (ui-event-name event))
    (define key (ui-event-key event))
    (define (pressed what) (and (equal? name "activate") (equal? key what)))
    (cond
      [(equal? name "input") (hash-insert state (string->symbol key) (ui-event-value event))]
      [(equal? name "choose") (hash-insert state 'method (string->number (ui-event-value event)))]
      [(or (equal? name "submit") (pressed "save")) (%remote-do cx state "save")]
      [(pressed "connect") (%remote-do cx state "connect")]
      [(pressed "remove") (%remote-do cx state "remove")]
      [(pressed "new") (%remote-state (hash-ref state 'hosts) #f "" #f)]
      [(pressed "leave") (%remote-do cx state "leave")]
      [(and (equal? name "activate") (starts-with? key "host:"))
       (define hosts (hash-ref state 'hosts))
       (%remote-state hosts (%remote-find hosts (substring key 5 (string-length key))) "" #f)]
      [else state]))
  (%remote-state (list) #f "" #f))

;; What a button of the form does, and so what its key does.
(define (%remote-do cx state what)
  (cond [(equal? what "save") (%remote-save cx state #f)]
        [(equal? what "connect") (%remote-save cx state #t)]
        [(equal? what "remove") (if (equal? (hash-ref state 'key) "") state (%remote-remove state))]
        [else (ui-close! cx %remote-surface) state]))

;; Keeps the form's host, and with `connect` opens its home there.
(define (%remote-save cx state connect)
  (define saved
    (with-handler
     (lambda (failure) (list (%remote-said failure)))
     (remote-host-save! (hash-ref state 'key) (hash-ref state 'name)
                        (list-ref %remote-transports (hash-ref state 'method))
                        (hash-ref state 'user) (hash-ref state 'host)
                        (hash-ref state 'port) (hash-ref state 'identity))))
  (cond
    [(pair? saved) (hash-insert (hash-insert state 'note (car saved)) 'bad #t)]
    [else
     (define hosts (remote-saved-hosts))
     (when connect
       (ui-close! cx %remote-surface)
       (%open-place-typed! cx (string-append "remote:" saved)))
     (%remote-state hosts (%remote-find hosts saved)
                    (string-append "Saved; remote:" saved " connects to it") #f)]))

(define (%remote-remove state)
  (define key (hash-ref state 'key))
  (define removed (with-handler (lambda (failure) (%remote-said failure)) (remote-host-remove! key)))
  (if (string? removed)
      (hash-insert (hash-insert state 'note removed) 'bad #t)
      (%remote-state (remote-saved-hosts) #f
                     (string-append "Removed " (hash-ref state 'name)) #f)))

(define-command "remote-hosts-edit" "files"
  "Show the machines kept for remote:NAME, to add, change and remove them: each has a name, ssh or tailscale ssh, the host, the user, the port and a key file."
  "M-x r e m o t e - h o s t s - e d i t RET"
  (lambda (cx)
    (ui-open! cx "remote-hosts" %remote-surface)
    (ui-set-state! cx %remote-surface (%remote-state (remote-saved-hosts) #f "" #f))))

;; The quick ssh: connections whose key file was remembered, as ssh:user@host[:port].
(define (%remote-remembered)
  (map (lambda (host)
         (list (string-append "ssh:" (%remote-login host))
               (string-append "key " (list-ref host 6))
               "directory"))
       (filter (lambda (host) (and (equal? (list-ref host 1) "") (equal? (list-ref host 2) "ssh")))
               (remote-saved-hosts))))

(define-command "remote-connect" "files"
  "Connect to a machine and show its home there: ssh:user@host, with :port when it is not 22, or remote:NAME for a host kept; a bare host is taken as ssh:host. A login that wants a key file asks for it, and keeps it."
  "M-x r e m o t e - c o n n e c t RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (unless (%open-place-typed! cx chosen)
          (%open-place-typed! cx (string-append "ssh:" chosen)))
        (begin
          (prompt! cx "Connect to: " "remote-connect"
                   (append (%remote-candidates) (%remote-remembered)))
          ;; What is typed is what RET connects to, until a host listed is moved to: typed
          ;; ssh:root@1.2.3.4 is not the ssh:root@1.2.3.40 it would match.
          (%prompt-suggest! cx)))))

(define-command "remote-key-ask" "files"
  "Ask for the key file of a machine whose ssh login was refused for want of one, keep its path for that machine, and open again what was being opened. Vyne runs it when a login is refused so."
  "M-x r e m o t e - k e y - a s k RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (define data (command-data cx))
    (cond
      [(and chosen (pair? data))
       (define kept
         (with-handler (lambda (failure) (message! cx (%remote-said failure)) #f)
                       (remote-key-remember! (car data) chosen)))
       (when kept
         (message! cx (string-append "Kept " kept " as the key for " (car data)))
         (open-file! cx (car data)))]
      [else
       (define wanted (remote-key-wanted))
       (cond
         [wanted
          (prompt-file! cx (string-append "Key file for " (car wanted) ": ") "remote-key-ask"
                        (cadr wanted))
          (%prompt-keep! cx (list (car wanted)))]
         [else (message! cx "No login is waiting for a key file")])])))

;; The buttons' keys, which work from a field too. A command is documented by how M-x types it.
(define (%remote-spell name)
  (string-join (map (lambda (c) (list->string (list c))) (string->list name)) " "))

(define (%remote-key! command what doc key)
  (define-command command "files" doc (string-append "M-x " (%remote-spell command) " RET")
    (lambda (cx)
      (if (ui-state %remote-surface)
          (ui-update! cx %remote-surface (lambda (state) (%remote-do cx state what)))
          (message! cx "Open the remote hosts panel first (M-x remote-hosts-edit)"))))
  (bind-key-in "remote-hosts-mode" key command))

(%remote-key! "remote-hosts-save" "save" "Keep the host of the form in the remote hosts panel." "C-c C-s")
(%remote-key! "remote-hosts-connect" "connect" "Keep the host of the form and connect to it, from the remote hosts panel." "C-c C-c")
(%remote-key! "remote-hosts-remove" "remove" "Remove the host of the form from the remote hosts panel." "C-c C-d")
(%remote-key! "remote-hosts-close" "leave" "Close the remote hosts panel; what is saved stays." "C-g")
