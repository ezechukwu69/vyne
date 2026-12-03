;; Tasks: procedures run beside commands, by a few threads of this engine
;; (docs/decisions/0011-tasks.md). Rust keeps the queue; the procedures and the threads
;; stay here. Only commands change these tables, which is why starting and cancelling
;; take a command's context: the threads only read them.

;; Each waiting or running task's number to its procedure.
(define %task-work (hash))
;; Each worker's number to its thread.
(define %workers (hash))

(define (%task-result value)
  (cond [(void? value) (list)]
        [(string? value) (list value)]
        [(and (list? value) (null? (filter (lambda (part) (not (string? part))) value)))
         value]
        ;; Without the value, which may be too large to write, or refer to itself.
        [else (error "a task returns a string, a list of strings or nothing")]))

(define (%task-run id work)
  (with-handler
    (lambda (failure) (%task-failed! id (to-string failure)))
    (%task-done! id (%task-result (work)))))

;; What a worker does until it is told to end.
(define (%task-work-loop worker)
  (define id (%task-next! worker))
  (when id
    (%task-run id (hash-try-get %task-work id))
    (%task-work-loop worker)))

(define (%task-clear-dead!)
  (for-each (lambda (worker)
              (when (thread-finished? (hash-try-get %workers worker))
                (%task-lost! worker)
                (set! %workers (hash-remove %workers worker))))
            (hash-keys->list %workers)))

(define (%task-fill!)
  (define worker (%task-worker!))
  (when worker
    (define thread (spawn-native-thread (lambda () (%task-work-loop worker))))
    (set! %workers (hash-insert %workers worker thread))
    (%task-fill!)))

;; The procedures of the tasks there still are.
(define (%task-kept)
  (let loop ([ids (%task-ids)] [kept (hash)])
    (if (null? ids)
        kept
        (let ([work (hash-try-get %task-work (car ids))])
          (loop (cdr ids)
                (if work (hash-insert kept (car ids) work) kept))))))

(%document! "start-task!"
            "tasks"
            "cx name command procedure"
            "Run a procedure of no arguments beside the editor, and return the task's number. The name is what messages call it. The procedure returns a string, a list of strings or nothing; when it has, the command named, which must be one written in Scheme, is run in this session, once nothing else is going on there, and command-data gives it the strings. That command may change text and show a buffer, which never takes the keyboard; it may not ask, open a menu or a file, move between windows or run another command. The procedure has no command context: read what it needs first. Three tasks run at a time and the others wait. A task that fails is said so, and its command is not run."
            "(begin\n  (define-command 'say-sum 'user \"Say a task's sum.\" \"(say-sum cx)\"\n    (lambda (cx) (message! cx (car (command-data cx)))))\n  (start-task! cx \"sum\" \"say-sum\" (lambda () (number->string (+ 1 2)))))")

(define (start-task! cx name command procedure)
  (unless (function? procedure)
    (error "start-task! needs a procedure for" name))
  (%task-clear-dead!)
  (define id (%task-new! (%session cx) name (%name-of command)))
  (set! %task-work (hash-insert (%task-kept) id procedure))
  (%task-ready! id)
  (%task-fill!)
  id)

(%document! "http-request"
            "tasks"
            "method url headers body options"
            "Ask for a URL and return the list (status headers body encoding): the status number; the headers, a list of (name value) lists with lowercased names; the body; and the body's encoding, \"text\", or \"base64\" when the bytes are not UTF-8 text. method is GET, HEAD, POST, PUT, PATCH or DELETE; headers is a list of (name value) lists; body is a string (\"\" for none); options is a hash that may hold \"timeout\" (seconds, default 30, at most 120, connect included) and \"max-bytes\" (the body's size, default 8 MB, at most 64 MB; a larger response is an error, never cut short). Only https URLs are asked, and http only to localhost, 127.0.0.1 and [::1]; a redirect to anything else, or from https to http, is refused, at most 5 are followed, and a redirect to another host carries only the Accept, Accept-Language and Content-Type headers. No cookies are kept, no proxy is used, and an error never holds a header's value. It waits for the network, so it is an error in a command: call it in a task, or use http-request!."
            "(start-task! cx \"get\" \"say-reply\" (lambda () (list (caddr (http-request \"GET\" \"http://127.0.0.1:8080/\" (list (list \"accept\" \"text/plain\")) \"\" (hash))))))")

(%document! "http-request!"
            "tasks"
            "cx method url headers body then"
            "Start a task that asks as http-request does, with no options, and then run the command named then, which must be one written in Scheme, with command-data holding strings: \"ok\", the status, the body's encoding (\"text\" or \"base64\"), the body, then each header's name and value one after another; or \"error\" and the reason, which never holds a header's value. Return the task's number, which cancel-task! stops."
            "(begin\n  (define-command 'say-reply 'user \"Say a reply's status.\" \"(say-reply cx)\"\n    (lambda (cx) (message! cx (string-join (take (command-data cx) 2) \" \"))))\n  (http-request! cx \"GET\" \"http://127.0.0.1:8080/\" (list) \"\" \"say-reply\"))")

(define (http-request! cx method url headers body then)
  (start-task! cx "http" then
               (lambda ()
                 (with-handler
                  (lambda (failure) (list "error" (to-string failure)))
                  (let ([reply (http-request method url headers body (hash))])
                    (append (list "ok" (number->string (car reply)) (cadddr reply) (caddr reply))
                            (apply append (cadr reply))))))))

(%document! "cancel-task!"
            "tasks"
            "cx id"
            "Stop a task, whose command is then not run. Return #t, or #f if there is no waiting or running task of the number. Scheme code stops at once; a task inside a long function of Vyne's stops when that returns. Only a command can cancel a task, not a task."
            "(cancel-task! cx 1)")

(define (cancel-task! cx id)
  ;; An error unless the context is that of a command still running.
  (%session cx)
  ;; A task that finds a prompt's candidates has no name, and ends with its prompt.
  (define worker (and (%task-name id) (%task-cancel! id)))
  (%task-stop! worker)
  (if worker #t #f))

;; Ends the worker that was at a task now dropped, if one was: #f and 0 are none.
(define (%task-stop! worker)
  (when (and worker (> worker 0))
    (define thread (hash-try-get %workers worker))
    (when thread
      (thread-interrupt thread)
      (set! %workers (hash-remove %workers worker))))
  (%task-clear-dead!)
  ;; So that those waiting have as many to run them as before.
  (unless (null? (%task-ids))
    (%task-fill!)))

(%document! "running-tasks"
            "tasks"
            ""
            "Return the tasks waiting or running, in the order started, each as a list of its number and name."
            "(running-tasks)")

(define (running-tasks)
  (let loop ([ids (reverse (%task-ids))] [listed (list)])
    (if (null? ids)
        listed
        (let ([name (%task-name (car ids))])
          (loop (cdr ids)
                (if name (cons (list (car ids) name) listed) listed))))))

;; A hook that follows typing runs as a task, with a command's context of its own.
;; run-hooks! rather than %run-hooks, which sets what commands read.
(define (%hook-beside! id hook cx)
  (%task-clear-dead!)
  (set! %task-work (hash-insert (%task-kept) id (lambda () (run-hooks! cx hook))))
  (%task-ready! id)
  (%task-fill!))

;; The stretches a rule's procedure gave for a line, written for Rust to read.
(define (%stretches found)
  (unless (list? found)
    (error "a font lock procedure returns a list of stretches, not" found))
  (let loop ([left found] [written ""])
    (cond
      [(null? left) written]
      [else
       (define stretch (car left))
       (unless (and (list? stretch)
                    (= (length stretch) 2)
                    (integer? (car stretch))
                    (integer? (car (cdr stretch))))
         (error "a stretch is a list of two numbers, where it starts and ends, not" stretch))
       (loop (cdr left)
             (string-append written " " (number->string (car stretch))
                            " " (number->string (car (cdr stretch)))))])))

;; Starts the task of a number that Rust has added.
(define (%task-start! id work)
  (%task-clear-dead!)
  (set! %task-work (hash-insert (%task-kept) id work))
  (%task-ready! id)
  (%task-fill!))

;; A font lock rule's procedure is asked about lines by a task, beside typing.
(define (%lock-match! id name lines)
  (define procedure (hash-try-get %lock-procedures name))
  (%task-start! id
                (lambda ()
                  (unless procedure
                    (error "the procedure of this rule is gone"))
                  (map (lambda (line) (%stretches (procedure line))) lines))))

;; So is a matching style, about the candidates of a prompt.
(define (%style-match! id name query candidates)
  (define procedure (hash-try-get %matching-styles name))
  (%task-start! id
                (lambda ()
                  (unless procedure
                    (error "there is no matching style" name))
                  (procedure query candidates))))

;; A prompt's candidates are found by a task of their own. The core asks again once
;; an answer has come and the input has changed since, so a slow source is not
;; stopped at each key.
(define (%source-ask! request source input)
  (%task-clear-dead!)
  (define procedure (hash-try-get %sources source))
  (define id (%source-task-new! request))
  (define work
    (lambda ()
      (unless procedure
        (error "the source of these candidates is gone"))
      (%source-found! id (%candidate-list (procedure input)))
      void))
  (set! %task-work (hash-insert (%task-kept) id work))
  (%task-ready! id)
  (%task-fill!))

;; So are the completions of a word, by every source scripts have defined.
(define (%completion-ask! request word mode)
  (%task-clear-dead!)
  (define id (%source-task-new! request))
  (define names %completion-source-names)
  (define sources %completion-sources)
  (define snippet-names %snippet-source-names)
  (define snippet-sources %snippet-sources)
  (define work
    (lambda ()
      (define (ask name)
        (%candidate-list ((hash-ref sources name) word)))
      (define (ask-snippets name)
        (map %snippet-candidate ((hash-ref snippet-sources name) word mode)))
      (%source-found! id
                      (apply append
                             (append (map ask names) (map ask-snippets snippet-names))))
      void))
  (set! %task-work (hash-insert (%task-kept) id work))
  (%task-ready! id)
  (%task-fill!))

;; Called when the prompt of a source has closed. A request of 0 is none.
(define (%source-end! source request)
  (set! %sources (hash-remove %sources source))
  (%task-stop! (%source-task-cancel! request)))
