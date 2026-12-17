;; The process monitor (M30): every process Vyne started, with what it uses, in the style
;; of btop: totals with a short history above a table that can be sorted and filtered.
;; Rust reads the figures and stops processes (monitor.rs); this is the view, made of the
;; elements of ui.scm. Figures are read only while a window shows the view, by the timer
;; of ui-every!. See docs/features/process-monitor.md.

(define %monitor-surface "*processes*")
(define-major-mode "process-monitor-mode" "Processes"
  "Show this buffer as the process monitor." (list %monitor-surface))
(define %monitor-seconds 2)
;; How many readings the history keeps.
(define %monitor-history 60)

(define (%monitor-keep history value)
  (define all (append history (list value)))
  (if (> (length all) %monitor-history)
      (cdr all)
      all))

(define (%monitor-peak history floor)
  (foldl (lambda (value peak) (if (> value peak) value peak)) floor history))

;; x y x y ... for a history, oldest at the left.
(define (%monitor-points history)
  (define (go rest x)
    (if (null? rest)
        (list)
        (cons x (cons (car rest) (go (cdr rest) (+ x 1))))))
  (go history 0))

;; A history as wide as the chart: the newest reading at the right, and before the first
;; reading `before` (#f: the first one again), so a new view is not a spike at the left.
(define (%monitor-filled history before)
  (define missing (- %monitor-history (length history)))
  (if (or (null? history) (<= missing 0))
      history
      (append (map (lambda (n) (or before (car history))) (range 0 missing)) history)))

;; low is the reading at the foot of the chart; a chart with an area is shaded down to it.
(define (%monitor-chart label caption face history top low before area?)
  (define points (%monitor-points (%monitor-filled history before)))
  ;; An area and a line need two points; before any reading there are none.
  (define shown (if (null? history) (list 0 0 1 0) points))
  ;; Headroom above the highest reading, so a level line is not drawn at the very top.
  (define high (+ top (quotient (- top low) 4)))
  (canvas (list 'bounds (list 0 low (- %monitor-history 1) high) 'label label 'rows 6)
          (canvas-axes 'ui-border 0 2)
          (if area? (apply canvas-area face 0 shown) (apply canvas-line face shown))
          (apply canvas-line face shown)
          ;; What it is and its last reading, in its top corner, as btop has it. Text
          ;; stands above its point, so it goes a row (a sixth of the height) down.
          (canvas-text 'ui-text 1 (+ low (quotient (* (- high low) 5) 6)) caption)))

;; Where a chart of readings that hardly move starts, so that its line is not drawn flat
;; against a solid block: a little under the lowest, never under nothing.
(define (%monitor-floor history top)
  (define lowest (foldl (lambda (value low) (if (< value low) value low)) top history))
  (max 0 (- lowest (max 1 (- top lowest) (quotient top 10)))))

;; What the two ends of a chart are, as the design has them: how long ago the first reading
;; was, and now.
(define (%monitor-ends)
  (define minutes (quotient (* %monitor-history %monitor-seconds) 60))
  (row (text (string-append (number->string minutes) " min ago") 'face 'ui-muted)
       (%ui-grow)
       (text "now" 'face 'ui-muted)))

(define (%monitor-last history)
  (if (null? history) 0 (list-ref history (- (length history) 1))))

;; The head of the view as the design has it: what it is in the heading's face, then the
;; totals and how often they are read in muted, each figure in the text's colour. One
;; element, so that it is not cut to a share of the width.
(define (%monitor-head totals)
  (define (figure value what) (list (list value "ui-text") (list what "ui-muted")))
  (define dot (list (list " · " "ui-muted")))
  (text (append (list (list "Processes Vyne started" "ui-heading") (list "  " "ui-text"))
                (figure (number->string (list-ref totals 3)) " running") dot
                (figure (string-append (number->string (quotient (list-ref totals 0) 10)) "%") " CPU") dot
                (figure (string-append (number->string (quotient (list-ref totals 1) 1024)) " MiB") " memory")
                (list (list (string-append " · read every " (number->string %monitor-seconds) " s")
                            "ui-muted")
                      (list "  GPU n/a: per-process GPU needs root on macOS" "ui-muted")))))

(define-component "process-monitor"
  (lambda (state)
    (define cpu (hash-ref state 'cpu))
    (define mem (hash-ref state 'mem))
    ;; Its parts are the box's own, with a row between them: a column in the box would be as
    ;; wide as what it holds, and the box is to take the width.
    (framed
     (list 'border 'none 'padding 1)
     (%monitor-head (hash-ref state 'totals))
     (spacer 1)
     (row (list 'gap 2)
          (framed (list 'border 'rounded 'grow #t)
                  (%monitor-chart "CPU use of what Vyne started, over the last readings"
                                  (string-append "CPU " (number->string (%monitor-last cpu)) "%")
                                  'ui-button cpu (%monitor-peak cpu 100) 0 0 #t)
                  (%monitor-ends))
          (framed (list 'border 'rounded 'grow #t)
                  (%monitor-chart "Memory of what Vyne started, in MiB, over the last readings"
                                  (string-append "Memory " (number->string (%monitor-last mem)) " MiB")
                                  'keyword mem (%monitor-peak mem 64)
                                  (%monitor-floor mem (%monitor-peak mem 64)) #f #f)
                  (%monitor-ends)))
     (spacer 1)
     (ui-field "Filter" (hash-ref state 'filter) 'width 24)
     (spacer 1)
     (framed (list 'border 'rounded 'padding 1)
             (ui-table "procs"
                       (list "Process" "PID" "CPU %" "Mem MiB" "GPU" "Kind" "Started by" "For")
                       'label "Processes Vyne started" 'rows 14 'on-activate "process-monitor-details"))
     (spacer 1)
     (if (equal? (hash-ref state 'note) "")
         (spacer 0)
         (text (hash-ref state 'note) 'face 'ui-error 'wrap #t))
     (if (equal? (hash-ref state 'asked) "")
         (spacer 0)
         (ui-button "Force it to end: it did not end when asked" 'on-activate "process-monitor-force"))
     (text (string-append "Stopping a language server or a script's process takes away what it gives, "
                          "such as completion or diagnostics; you are told first.")
           'face 'ui-muted 'wrap #t)))
  (lambda (state event)
    (define name (ui-event-name event))
    (cond
      [(equal? name "tick") (%monitor-refresh (ui-event-context) state)]
      [(equal? name "input")
       (ui-model-filter! (ui-event-context) %monitor-surface "procs" (ui-event-value event))
       (hash-insert state 'filter (ui-event-value event))]
      [else state]))
  (hash 'cpu (list) 'mem (list) 'totals (list 0 0 1 0) 'filter "" 'note "" 'asked ""
        'pending "" 'gpu ""))

(define (%monitor-row cells)
  (apply ui-table-row
         (list-ref cells 0)
         (list-ref cells 1)
         (list (list-ref cells 0) (list-ref cells 2) (list-ref cells 3) (list-ref cells 4)
               (list-ref cells 5) (list-ref cells 6) (list-ref cells 7))))

;; Reads the system once, fills the table, and returns the state with its history longer.
;; A failure to read is said in the view, not hidden as no use.
(define (%monitor-refresh cx state)
  (define rows
    (with-handler
     (lambda (failure) (to-string failure))
     (process-sample)))
  (cond
    [(string? rows) (hash-insert state 'note (string-append "Cannot read figures: " rows))]
    [else
     (ui-model-set! cx %monitor-surface "procs" (map %monitor-row rows))
     (define totals (process-totals))
     (define still-there
       (and (not (equal? (hash-ref state 'asked) ""))
            (not (null? (filter (lambda (cells) (equal? (list-ref cells 0) (hash-ref state 'asked))) rows)))))
     (hash-insert
      (hash-insert
       (hash-insert
        (hash-insert
         (hash-insert
          (hash-insert state 'cpu (%monitor-keep (hash-ref state 'cpu) (quotient (list-ref totals 0) 10)))
          'mem (%monitor-keep (hash-ref state 'mem) (quotient (list-ref totals 1) 1024)))
         'totals totals)
        'note (if (or still-there (equal? (hash-ref state 'asked) "")) (hash-ref state 'note) ""))
       'asked (if still-there (hash-ref state 'asked) ""))
      'gpu (process-gpu-note))]))

(define-command "process-monitor" "processes"
  "Show every process Vyne has started, and what each uses, with a short history of the totals. Figures are read only while the view is shown."
  "M-x p r o c e s s - m o n i t o r RET"
  (lambda (cx)
    (ui-open! cx "process-monitor" %monitor-surface)
    (ui-every! cx %monitor-surface %monitor-seconds "tick")
    (ui-set-state! cx %monitor-surface
                   (%monitor-refresh cx (hash 'cpu (list) 'mem (list) 'totals (list 0 0 1 0)
                                              'filter "" 'note "" 'asked "" 'pending "" 'gpu "")))))

(define-command "process-monitor-close" "processes"
  "Close the process monitor, which stops it reading figures."
  "M-x p r o c e s s - m o n i t o r - c l o s e RET"
  (lambda (cx) (ui-close! cx %monitor-surface)))

;; A field of the monitor's state, or "" once it is closed.
(define (%monitor-field key)
  (define state (ui-state %monitor-surface))
  (if state (hash-ref state key) ""))

(define (%monitor-say cx failure)
  (message! cx (to-string failure)))

;; The number of the process of the row the command is for: the row it was given, or the one the
;; cursor is on, or "" if there is none.
(define (%monitor-pid cx)
  (define data (command-data cx))
  (if (and (pair? data) (pair? (cdr data)))
      (list-ref data 1)
      (with-handler (lambda (failure) "") (ui-model-cursor cx %monitor-surface "procs"))))

;; RET on a row: what the process is, and what stopping it would take away.
(define-command "process-monitor-details" "processes"
  "Say what the process of the row the cursor is on in the process monitor is, what started it and what it uses, and what stopping it would take away from the interface."
  "M-x p r o c e s s - m o n i t o r - d e t a i l s RET"
  (lambda (cx)
    (define pid (%monitor-pid cx))
    (define found
      (with-handler (lambda (failure) (list))
                    (filter (lambda (cells) (equal? (list-ref cells 0) pid)) (process-sample))))
    (cond
      [(equal? pid "") #f]
      [(null? found) (message! cx "There is no process here")]
      [else
       (define cells (car found))
       (define affects (with-handler (lambda (failure) "") (process-stop-warning (string->number pid))))
       (message! cx (string-append (list-ref cells 1) ", process " pid ": " (list-ref cells 5)
                                   ", started by " (list-ref cells 6) ", " (list-ref cells 2)
                                   "% CPU, " (list-ref cells 3) " MiB"
                                   (if (equal? affects "") "" (string-append ". Stopping it: " affects))))])))

;; k on a row: says what stopping it will affect and asks, naming the process.
(define-command "process-monitor-stop" "processes"
  "Ask whether to stop the process of the row the cursor is on in the process monitor, saying what stopping it would take away from the interface. Only a process Vyne started can be stopped, and some never."
  "M-x p r o c e s s - m o n i t o r - s t o p RET"
  (lambda (cx)
    (define pid (%monitor-pid cx))
    (unless (equal? pid "")
      (with-handler
       (lambda (failure) (%monitor-say cx failure))
       (let ([affects (process-stop-warning (string->number pid))])
         (ui-update! cx %monitor-surface (lambda (state) (hash-insert state 'pending pid)))
         (prompt! cx (string-append "Stop process " pid "? ") "process-monitor-stopped"
                  (list (list "Yes, ask it to end"
                              (if (equal? affects "") "nothing the interface needs is lost" affects))
                        (list "No" "leave it running"))))))))

(define-command "process-monitor-read" "processes"
  "Read the figures of the process monitor now, without waiting for its next turn."
  "M-x p r o c e s s - m o n i t o r - r e a d RET"
  (lambda (cx)
    (when (ui-state %monitor-surface)
      (ui-update! cx %monitor-surface (lambda (state) (%monitor-refresh cx state))))))

(define-command "process-monitor-stopped" "processes"
  "Stop the process the process monitor asked about, if the answer was yes: it is asked to end, and if it does not, the view offers to force it."
  "M-x p r o c e s s - m o n i t o r - s t o p p e d RET"
  (lambda (cx)
    (define pid (%monitor-field 'pending))
    (when (and (equal? (prompt-answer cx) "Yes, ask it to end") (not (equal? pid "")))
      (with-handler
       (lambda (failure) (%monitor-say cx failure))
       (begin
         (process-stop! (string->number pid) #f)
         (message! cx (string-append "Asked process " pid " to end"))
         (ui-update! cx %monitor-surface
                     (lambda (state)
                       (hash-insert
                        (hash-insert state 'asked pid)
                        'note (string-append "Asked process " pid " to end; if it is still there in a few seconds it can be forced.")))))))))

(define-command "process-monitor-force" "processes"
  "Ask whether to force the process the process monitor asked to end, which did not end."
  "M-x p r o c e s s - m o n i t o r - f o r c e RET"
  (lambda (cx)
    (define pid (%monitor-field 'asked))
    (unless (equal? pid "")
      (prompt! cx (string-append "Process " pid " did not end. Force it? ") "process-monitor-forced"
               (list (list "Yes, force it" "it is killed at once and cannot save anything")
                     (list "No" "leave it running"))))))

(define-command "process-monitor-forced" "processes"
  "Force the process that did not end when asked, if the answer was yes."
  "M-x p r o c e s s - m o n i t o r - f o r c e d RET"
  (lambda (cx)
    (define pid (%monitor-field 'asked))
    (when (and (equal? (prompt-answer cx) "Yes, force it") (not (equal? pid "")))
      (with-handler
       (lambda (failure) (%monitor-say cx failure))
       (begin
         (process-stop! (string->number pid) #t)
         (message! cx (string-append "Forced process " pid " to end"))
         (ui-update! cx %monitor-surface
                     (lambda (state) (hash-insert (hash-insert state 'asked "") 'note ""))))))))

(bind-key-in "process-monitor-mode" "k" "process-monitor-stop")
(bind-key-in "process-monitor-mode" "K" "process-monitor-force")
(bind-key-in "process-monitor-mode" "g" "process-monitor-read")
(define-key-row! %monitor-surface
  (list (list "RET" "details") (list "k" "stop…") (list "K" "force (after asking)")
        (list "s" "sort") (list "g" "read now")))
