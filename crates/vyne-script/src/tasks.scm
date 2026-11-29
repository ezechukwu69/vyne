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
            "(begin\n  (define-command \"say-sum\" \"user\" \"Say a task's sum.\" \"(say-sum cx)\"\n    (lambda (cx) (message! cx (car (command-data cx)))))\n  (start-task! cx \"sum\" \"say-sum\" (lambda () (number->string (+ 1 2)))))")

(define (start-task! cx name command procedure)
  (unless (function? procedure)
    (error "start-task! needs a procedure for" name))
  (%task-clear-dead!)
  (define id (%task-new! (%session cx) name (%name-of command)))
  (set! %task-work (hash-insert (%task-kept) id procedure))
  (%task-ready! id)
  (%task-fill!)
  id)

(%document! "cancel-task!"
            "tasks"
            "cx id"
            "Stop a task, whose command is then not run. Return #t, or #f if there is no waiting or running task of the number. Scheme code stops at once; a task inside a long function of Vyne's stops when that returns. Only a command can cancel a task, not a task."
            "(cancel-task! cx 1)")

(define (cancel-task! cx id)
  ;; An error unless the context is that of a command still running.
  (%session cx)
  (define worker (%task-cancel! id))
  (when worker
    (define thread (hash-try-get %workers worker))
    (when thread
      (thread-interrupt thread)
      (set! %workers (hash-remove %workers worker))))
  (%task-clear-dead!)
  ;; So that those waiting have as many to run them as before.
  (unless (null? (%task-ids))
    (%task-fill!))
  (if worker #t #f))

(%document! "running-tasks"
            "tasks"
            ""
            "Return the tasks waiting or running, in the order started, each as a list of its number and name."
            "(running-tasks)")

(define (running-tasks)
  (map (lambda (id) (list id (%task-name id))) (%task-ids)))
