;; The agenda: the headings of notes and Org files that carry a state (TODO, NEXT, DONE) or a
;; SCHEDULED or DEADLINE date, listed by day for a week, with the outline of the file of the
;; one at the cursor beside them. Rust reads the headings (agenda.rs, vyne-core/src/agenda.rs);
;; this draws the list and asks. See docs/decisions/0035-agenda.md and docs/site/agenda.md.

(define-setting 'todo-keywords "TODO NEXT | DONE")
(document-setting! 'todo-keywords
  "The states a heading of a note or an Org file may start with, as words separated by spaces: those before a | are open, those after it done. The first open one is drawn in the agenda's todo colour, the other open ones in its next colour and the done ones in its done colour. Without a |, the last is a done one. C-c C-t goes through them in this order.")
(define-setting 'agenda-files "")
(document-setting! 'agenda-files
  "More files and folders for the agenda to read besides the notes folder, as full paths or ones beginning with ~/, separated by commas. A folder is read for its .md and .org files, in folders too; one that is named is read as it is on disk. Empty means only the notes folder.")
(define-setting 'agenda-deadline-warning-days 14)
(document-setting! 'agenda-deadline-warning-days
  "How many days ahead the agenda shows a deadline on today's list, with how many days are left. Deadlines past are always shown there, with how late they are.")

;; Rust's functions of the agenda, in the order agenda.rs registers them.
(%document! "%agenda-today"
            "internal"
            ""
            "Return today's date as YYYY-MM-DD: the day VYNE_TODAY holds, when it holds one (for checks and tests that need a day that stays), and else the local date."
            "(%agenda-today)")
(%document! "%agenda-week"
            "internal"
            "root files keywords first today warn"
            "Return the agenda of the week of the day first (a date YYYY-MM-DD, or an empty string for today's week) as rows of strings: title (the week's heading, its dates, how many items and the Monday), day (the label and 1 for today), item (the day, the time or kind, the whole path of the file, the line from 0, the keyword, its tier from 0 to 3, the title, the tags, the note, how it is marked and 1 if done), empty (the labels of days with nothing) and nothing. The headings are those of the notes folder root, if it is not empty, and of the files and folders of files, which are separated by commas; keywords is the setting todo-keywords; warn is how many days ahead deadlines are shown."
            "(%agenda-week \"\" \"\" \"TODO NEXT | DONE\" \"2026-12-02\" \"2026-12-02\" 14)")
(%document! "%agenda-outline"
            "internal"
            "path focus keywords opened closed"
            "Return the headings of a file as an outline around the one at the line focus (from 0): each as its line, level, tier, keyword, title, tags, line of dates, first line of its text, 1 if it is open, how many headings are hidden under it and 1 if it is the focus. The focus and what it is under are open, as the lines of the list opened are, and those of the list closed are not."
            "(%agenda-outline \"/tmp/none.org\" 0 \"TODO | DONE\" (list) (list))")
(%document! "%agenda-change"
            "internal"
            "text org line what value today keywords"
            "Return the changes of a text that edit the heading at a line, from 0: what is cycle (the next keyword), state (the keyword value, which is taken off if the heading has it), scheduled or deadline (the date value as typed, as %agenda-dates reads it, or an empty string to take it away). Each change is the byte where it starts, where it ends and what takes the place; org says whether the text is Org's. A date that cannot be read is an error."
            "(%agenda-change \"## Task\\n\" #f 0 \"cycle\" \"\" \"2026-12-02\" \"TODO | DONE\")")
(%document! "%agenda-heading-at"
            "internal"
            "text org line"
            "Return the line, from 0, of the heading that a line of a text is in or is, or -1 if no heading is above it."
            "(%agenda-heading-at \"# A\\ntext\\n\" #f 1)")
(%document! "%agenda-shift"
            "internal"
            "date days"
            "Return the date YYYY-MM-DD that is this many days after a date."
            "(%agenda-shift \"2026-12-02\" 7)")
(%document! "%agenda-dates"
            "internal"
            "typed today old"
            "Return what a prompt for a date offers for what has been typed, each a list of the date as a heading has it written, <2026-12-14 Mon 18:00>, and how far off it is: two if the day and the month could be either way round, and the days near today if nothing is typed. The date old, or an empty string, is the one there was: a time alone keeps its day, and \"No date\" is offered to take it away. What is no date is returned as typed, with why."
            "(%agenda-dates \"6pm monday\" \"2026-12-12\" \"\")")
(%document! "%agenda-planned"
            "internal"
            "path text org line what"
            "Return the scheduled or deadline date (which is what) that the heading at a line, from 0, has, as it is written, or an empty string. The text is that of the file at path, or if path is empty, the text given, which org says is Org's."
            "(%agenda-planned \"\" \"# A\nDEADLINE: <2026-12-14 Mon>\n\" #f 0 \"deadline\")")

(define %agenda-name "*agenda*")
(define %agenda-model "agenda")

;;; The commands that edit a heading, in a note or an Org file.

;; What the prompt for a date is for: the edit, then the file and the line, or #f for the
;; buffer the command was run in.
(define %agenda-pending #f)

(define (%agenda-org? cx)
  (define path (buffer-path cx))
  (and path (ends-with? (string-downcase path) ".org")))

(define (%agenda-keywords) (setting 'todo-keywords))

;; Edits the heading at a line of the buffer that is current.
(define (%agenda-apply! cx what value line)
  (with-handler
   (lambda (failure) (message! cx (to-string failure)))
   (let ([text (buffer-substring cx 0 (buffer-size cx))])
     (if (< (%agenda-heading-at text (%agenda-org? cx) line) 0)
         (message! cx "No heading here")
         ;; From the end, so that the places of those before stay.
         (for-each (lambda (one)
                     (replace! cx (string->number (car one)) (string->number (cadr one)) (caddr one)))
                   (reverse (%agenda-change text (%agenda-org? cx) line what value (%agenda-today) (%agenda-keywords))))))))

;; Starts an edit: in this buffer, or in the file of an item of the agenda, which is shown
;; in the other window, edited and saved there, and the keyboard goes back to the agenda.
(define (%agenda-start! cx what value file line)
  (cond
    [(not file)
     (%agenda-apply! cx what value (%agenda-line-here cx))]
    [else
     (set! %agenda-pending (list what value file line))
     (use-other-window! cx)
     (open-file! cx file)
     (show-at-line! cx line)
     (run-command! cx "%agenda-edit")]))

(define (%agenda-line-here cx)
  (line-at cx (%notes-head cx)))

;; Does the edit that was asked for, if the buffer is the file it is for: when the file is
;; read later than the command that queued this, the hook of opening it does it.
(define (%agenda-do-pending! cx)
  (define one %agenda-pending)
  (when (and one (equal? (buffer-path cx) (caddr one)))
    (set! %agenda-pending #f)
    (%agenda-apply! cx (car one) (cadr one) (cadddr one))
    (save-buffer-by-id! cx (buffer-id cx (buffer-name cx)))
    (with-handler (lambda (failure) #f) (run-command! cx "other-window"))))

(define-command "%agenda-edit" "notes" "Make the edit the agenda asked for in this buffer, and save it."
  "M-x % a g e n d a - e d i t RET"
  (lambda (cx) (%agenda-do-pending! cx)))

(add-hook! "file-opened-hook" "agenda-pending" (lambda (cx) (%agenda-do-pending! cx)))
(add-hook! "file-saved-hook" "agenda-redraw" (lambda (cx) (%agenda-redraw! cx #t)))

(define-command "notes-todo-cycle" "notes"
  "Change the state of the heading the cursor is in to the next of todo-keywords: none, TODO, NEXT, DONE and none again. It works in notes and in Org files."
  "M-x n o t e s - t o d o - c y c l e RET"
  (lambda (cx) (%agenda-start! cx "cycle" "" #f 0)))

;; The answer of a prompt for a date, for the edit that was asked.
(define-command "%agenda-dated" "notes" "Set the date typed."
  "M-x % a g e n d a - d a t e d RET"
  (lambda (cx)
    (define answer (prompt-answer cx))
    (define pending %agenda-pending)
    (set! %agenda-pending #f)
    (when (and pending answer)
      (%agenda-start! cx (car pending) answer (caddr pending) (cadddr pending)))))

;; Asks for a date, showing under what is typed the date it is read as, which is the
;; answer.
(define (%agenda-ask-date! cx what file line)
  (define old
    (if file
        (%agenda-planned file "" #f line what)
        (%agenda-planned "" (buffer-substring cx 0 (buffer-size cx)) (%agenda-org? cx) (%agenda-line-here cx) what)))
  (define today (%agenda-today))
  (set! %agenda-pending (list what "" file line))
  (prompt! cx
           (string-append (if (equal? what "scheduled") "Schedule on" "Deadline on")
                          (if (equal? old "") ": " (string-append " (now " old "): ")))
           "%agenda-dated"
           (lambda (input) (%agenda-dates input today old)))
  ;; RET before the date is shown gives what is typed, which is read the same way.
  (accept-any-input! cx))

(define-command "notes-schedule" "notes"
  "Ask for the date a heading is scheduled on and write it under the heading as SCHEDULED: <2026-12-10 Thu>; if it has a date, an empty answer removes it. The date is read as you type it and shown as it will be written: 6pm monday, 06:00 21/12, 12/12, tomorrow noon, in 2 weeks, next friday, 21 dec, +3d or 2026-12-10, with a time, a span of time (9-10:30am) and a repeater (+1w) where you want them."
  "M-x n o t e s - s c h e d u l e RET"
  (lambda (cx) (%agenda-ask-date! cx "scheduled" #f 0)))

(define-command "notes-deadline" "notes"
  "Ask for the date a heading is due and write it under the heading as DEADLINE: <2026-12-10 Thu>; if it has a date, an empty answer removes it. The date is read as notes-schedule reads it."
  "M-x n o t e s - d e a d l i n e RET"
  (lambda (cx) (%agenda-ask-date! cx "deadline" #f 0)))

(for-each
 (lambda (mode)
   (bind-key-in mode "C-c C-t" "notes-todo-cycle")
   (bind-key-in mode "C-c C-s" "notes-schedule")
   (bind-key-in mode "C-c C-d" "notes-deadline"))
 (list "markdown-mode" "org-mode"))

;;; Colour in the files: a heading's state, its tags and the line of its dates.

(define (%agenda-alternatives words)
  (let loop ([left words] [out ""])
    (cond [(null? left) out]
          [(equal? out "") (loop (cdr left) (car left))]
          [else (loop (cdr left) (string-append out "|" (car left)))])))

;; The words of todo-keywords before a bar, and after it.
(define (%agenda-words setting-text)
  (define words (filter (lambda (word) (not (equal? word ""))) (split-many setting-text " ")))
  (define bar (let loop ([left words] [n 0])
                (cond [(null? left) #f] [(equal? (car left) "|") n] [else (loop (cdr left) (+ n 1))])))
  (define (head from count) (if (or (= count 0) (null? from)) (list) (cons (car from) (head (cdr from) (- count 1)))))
  (cond
    [bar (list (head words bar) (list-tail words (+ bar 1)))]
    [(null? words) (list (list) (list))]
    [else (list (head words (- (length words) 1)) (list (list-ref words (- (length words) 1))))]))

(define (%agenda-font-lock!)
  (define parts (%agenda-words (%agenda-keywords)))
  (define open (car parts))
  (define done (cadr parts))
  (define first (if (null? open) (list) (list (car open))))
  (define others (if (null? open) (list) (cdr open)))
  (for-each
   (lambda (mode)
     (define stars (if (equal? mode "org-mode") "^\\*+ +" "^#{1,6} +"))
     (for-each
      (lambda (rule)
        (if (null? (car rule))
            (remove-font-lock! (string-append mode "-agenda-" (cadr rule)))
            (font-lock! (string-append mode "-agenda-" (cadr rule)) (list "mode" mode)
                        (string-append stars "(" (%agenda-alternatives (car rule)) ")\\b")
                        (string->symbol (caddr rule)) 1)))
      (list (list first "todo" "agenda-todo")
            (list others "next" "agenda-next")
            (list done "done" "agenda-done")))
     (font-lock! (string-append mode "-agenda-plan") (list "mode" mode)
                 "^\\s*(?:SCHEDULED|DEADLINE):.*$" 'agenda-muted)
     (font-lock! (string-append mode "-agenda-tags") (list "mode" mode)
                 (string-append stars ".*?\\s(:[\\w@#%-]+(?::[\\w@#%-]+)*:)\\s*$") 'agenda-tag 1))
   (list "markdown-mode" "org-mode")))

(%agenda-font-lock!)

;;; The agenda.

(define-major-mode "agenda-mode" "Agenda"
  "Show this buffer as the agenda."
  (list %agenda-name))
(display-rule! 'agenda (list 'name %agenda-name) (list 'this-window) #f #t)
(set-setting-for! (list 'mode 'agenda-mode) 'line-numbers 'off)

;; The Monday of the week shown, as a date, or "" for this week's; the items of it by their
;; number, as Rust gave them; and what was last drawn, to leave a screen alone that is the same.
(define %agenda-first "")
(define %agenda-items (list))
(define %agenda-selected 0)
(define %agenda-drawn #f)
;; How the outline's headings were opened or folded: lists of a file, a line and #t or #f.
(define %agenda-folds (list))

(define (%agenda-root) (%notes-root))

;; Reads the notes folder again, if it was not read within this many seconds.
(define (%agenda-reindex! age)
  (unless (equal? (%agenda-root) "")
    (%notes-refresh! (%agenda-root) age)))

(define (%agenda-week-rows)
  (%agenda-week (%agenda-root) (setting 'agenda-files) (%agenda-keywords)
                %agenda-first (%agenda-today) (setting 'agenda-deadline-warning-days)))

(define (%agenda-face tier)
  (cond [(equal? tier "0") "agenda-todo"]
        [(equal? tier "1") "agenda-next"]
        [(equal? tier "2") "agenda-done"]
        [else "ui-text"]))

(define (%agenda-mark-face how)
  (cond [(or (equal? how "late") (equal? how "due")) "agenda-late"]
        [else "agenda-warning"]))

;; A day's heading: one cell, so that it goes across the table; the canvas rules it.
(define (%agenda-heading key first face)
  (list key "" first "" #f face))

;; The rows of the table for the rows Rust gave, and the items among them.
(define (%agenda-model-rows rows)
  (let loop ([left rows] [n 0] [out (list)] [items (list)])
    (if (null? left)
        (list (reverse out) (reverse items))
        (let* ([one (car left)] [kind (car one)] [key (string-append "r" (number->string n))])
          (cond
            [(or (equal? kind "day") (equal? kind "empty"))
             (let ([today (and (equal? kind "day") (equal? (caddr one) "1"))])
               (loop (cdr left) (+ n 2)
                     (append
                      (list (%agenda-heading key
                                             (if today (string-append (cadr one) "  ·  today") (cadr one))
                                             (cond [(equal? kind "empty") "agenda-muted"] [today "agenda-today"] [else "agenda-day"])))
                      ;; The space above a day, but for the first.
                      (if (null? out) (list) (list (%agenda-heading (string-append key "b") "" "ui-text")))
                      out)
                     items))]
            [(equal? kind "nothing")
             (loop (cdr left) (+ n 1)
                   (cons (list key "" "nothing" "" #f "agenda-muted" (list "" "ui-text")) out) items)]
            [(equal? kind "item")
             (let* ([number (length items)]
                    [done (equal? (list-ref one 11) "1")]
                    [ink (lambda (face) (if done "agenda-muted" face))])
               (loop (cdr left) (+ n 1)
                     (cons (list (string-append "i" (number->string number)) "" (list-ref one 2) "" #f (ink "agenda-time")
                                 (list (list-ref one 5) (%agenda-face (list-ref one 6)))
                                 ;; The title, its tags right after it, the warning after them.
                                 (append
                                  (list (list (list-ref one 7) (ink "ui-text")))
                                  (if (equal? (list-ref one 8) "") (list) (list (list "  " "ui-text") (list (list-ref one 8) (ink "agenda-tag"))))
                                  (if (equal? (list-ref one 9) "") (list) (list (list "  " "ui-text") (list (list-ref one 9) (%agenda-mark-face (list-ref one 10)))))))
                           out)
                     (cons one items)))]
            [else (loop (cdr left) n out items)])))))

(define (%agenda-basename path)
  (car (reverse (split-many path "/"))))

;; The outline beside the list, for the item of a number.
(define (%agenda-outline-of number)
  (if (and (>= number 0) (< number (length %agenda-items)))
      (let* ([item (list-ref %agenda-items number)]
             [file (list-ref item 3)]
             [line (string->number (list-ref item 4))]
             [mine (filter (lambda (fold) (equal? (car fold) file)) %agenda-folds)]
             [lines (lambda (state)
                      (map cadr (filter (lambda (fold) (eq? (caddr fold) state)) mine)))])
        (hash 'file file
              'line line
              'rows (%agenda-outline file line (%agenda-keywords) (lines #t) (lines #f))))
      (hash 'file "" 'line 0 'rows (list))))

(define (%agenda-state-of week outline)
  (define title (car week))
  (hash 'week (cadr title)
        'range (caddr title)
        'count (string->number (cadddr title))
        'rows 17
        'outline outline))

;; Brings the model and the state to what the files say, keeping the cursor on its item;
;; returns the state, or #f when nothing is different from what is drawn.
(define (%agenda-build! cx)
  (define week (%agenda-week-rows))
  (define kept (and (< %agenda-selected (length %agenda-items)) (list-ref %agenda-items %agenda-selected)))
  (define built (%agenda-model-rows (cdr week)))
  (define items (cadr built))
  (set! %agenda-first (list-ref (car week) 4))
  (define number
    (let loop ([left items] [n 0])
      (cond [(null? left) 0]
            [(and kept (equal? (list-ref (car left) 3) (list-ref kept 3))
                  (equal? (list-ref (car left) 4) (list-ref kept 4))) n]
            [else (loop (cdr left) (+ n 1))])))
  (set! %agenda-items items)
  (set! %agenda-selected number)
  (define outline (%agenda-outline-of number))
  (define drawn (list week outline number))
  (cond
    [(equal? drawn %agenda-drawn) #f]
    [else
     (set! %agenda-drawn drawn)
     (ui-model-set! cx %agenda-name %agenda-model (car built))
     (when (not (null? items))
       (ui-model-view! cx %agenda-name %agenda-model (string-append "i" (number->string number)) (list)))
     (%agenda-state-of week outline)]))

;; Draws the agenda again if the files changed.
(define (%agenda-redraw! cx force)
  (when (buffer-id cx %agenda-name)
    (when force (set! %agenda-drawn #f))
    (%agenda-reindex! (if force 0 3))
    (define state (%agenda-build! cx))
    (when state (ui-set-state! cx %agenda-name state))))

;; The outline's heading of a row, drawn as the canvas draws it.
(define (%agenda-outline-lines state)
  (define file (hash-ref state 'file))
  (define org (ends-with? (string-downcase file) ".org"))
  (define marks (if org "*" "#"))
  (define (repeat text n) (if (<= n 0) "" (string-append text (repeat text (- n 1)))))
  (define first #t)
  (apply
   append
   (map
    (lambda (row)
      (define level (string->number (list-ref row 1)))
      (define open (equal? (list-ref row 8) "1"))
      (define hidden (string->number (list-ref row 9)))
      (define inks (if (= level 1) "agenda-day" "agenda-sub"))
      (define indent (repeat " " (* 2 (- level 1))))
      (define keyword (list-ref row 3))
      (define tags (list-ref row 5))
      (define head
        (text (append
               (list (list (string-append indent (if open "▾ " "▸ ") (repeat marks level) " ") inks))
               (if (equal? keyword "") (list) (list (list keyword (%agenda-face (list-ref row 2))) (list " " inks)))
               (list (list (list-ref row 4) inks))
               (if (equal? tags "") (list) (list (list "  " "ui-text") (list tags "agenda-tag")))
               (cond [open (list)]
                     [(> hidden 0) (list (list (string-append "  … " (number->string hidden) " hidden") "agenda-muted"))]
                     [else (list (list "  …" "agenda-muted"))]))))
      (define lead (if (or first (> level 1)) (list) (list (spacer 1))))
      (set! first #f)
      (append lead (list head)
              (if (and open (not (equal? (list-ref row 6) "")))
                  (list (text (string-append indent "    " (list-ref row 6)) 'face 'agenda-time))
                  (list))
              (if (and open (not (equal? (list-ref row 7) "")))
                  (list (text (string-append indent "    " (list-ref row 7)) 'face 'ui-text))
                  (list))))
    (hash-ref state 'outline-rows))))

(define (%agenda-keys-row)
  (define (cap key label)
    (list (text (%ui-keycaps key)) (text label 'face 'ui-muted)))
  (append (cap "t" "state") (cap "s" "schedule") (cap "d" "deadline")
          (cap "TAB" "fold") (cap "f b" "week") (cap "RET" "open")
          (list (%ui-grow))))

(define-component "agenda"
  (lambda (state)
    (define outline (hash-ref state 'outline))
    (define count (hash-ref state 'count))
    (define pane (hash 'file (hash-ref outline 'file) 'outline-rows (hash-ref outline 'rows)))
    (framed
     (list 'border 'none 'full #t)
      (framed (list 'border 'none 'padding 1)
              (row (list 'gap 2)
                   (text (string-append " " (hash-ref state 'week)) 'face 'ui-heading)
                   (text (hash-ref state 'range) 'face 'ui-muted)))
      (ui-split
       'row 94
       (framed (list 'border 'none 'padding 1 'grow #t)
               (row (list 'grow #t)
                    (spacer 1)
                    (ui-table %agenda-model (list "" "" "")
                              'label "Agenda"
                              'rows 1
                              'grow #t
                              'on-activate "agenda-open"
                              'on-select "agenda-select"
                              'focus #t)))
       (framed (list 'border 'none 'padding 1 'background 'agenda-panel)
               (row (list 'gap 0)
                    (spacer 1)
                    (apply column
                           (cons (list 'gap 0)
                                 (cons (text (list (list (if (equal? (hash-ref outline 'file) "") "" (%agenda-basename (hash-ref outline 'file))) "agenda-time")
                                                   (list "  outline" "agenda-muted")))
                                       (cons (spacer 1) (%agenda-outline-lines pane))))))))
      (framed (list 'border 'none 'background 'agenda-panel)
               (separator)
               (apply row
                      (append
                       (list (list 'gap 1))
                       (list (spacer 1))
                       (%agenda-keys-row)
                       (list (text (string-append " " (number->string count) (if (= count 1) " item " " items ")) 'face 'chip-muted)
                             (text "Agenda " 'face 'ui-muted)))))))
  (lambda (state event)
    (when (equal? (ui-event-name event) "tick")
      (%agenda-redraw! (ui-event-context) #f))
    state)
  (hash 'week "" 'range "" 'count 0 'rows 4
        'outline (hash 'file "" 'line 0 'rows (list))))

(define (%agenda-open-surface! cx)
  (set! %agenda-drawn #f)
  (set! %agenda-selected 0)
  (set! %agenda-items (list))
  (%notes-follow-folder! cx)
  (ui-open! cx "agenda" %agenda-name)
  (define state (%agenda-build! cx))
  (when state (ui-set-state! cx %agenda-name state))
  (ui-every! cx %agenda-name 3 "tick")
  (display-buffer cx %agenda-name))

(define-command "agenda" "notes"
  "Show the agenda: the headings of your notes and Org files that have a state or a SCHEDULED or DEADLINE date, by day for a week, with deadlines near and late and scheduled items missed on today's list, and the outline of the file of the one at the cursor beside them. t changes its state, s its schedule, d its deadline, TAB folds its heading in the outline, f and b go to the next and the earlier week, . to today, RET opens the heading, g reads again and q closes. It follows changes of the files."
  "C-c n a"
  (lambda (cx) (%agenda-open-surface! cx)))
(bind-key "C-c n a" "agenda")

;; The item of the row the cursor is on, or #f.
(define (%agenda-item-at cx)
  (define data (command-data cx))
  (define key (if (> (length data) 1)
                  (list-ref data 1)
                  (ui-model-cursor cx %agenda-name %agenda-model)))
  (and key (starts-with? key "i")
       (let ([number (string->number (substring key 1 (string-length key)))])
         (and number (< number (length %agenda-items)) (cons number (list-ref %agenda-items number))))))

(define-command "agenda-select" "notes"
  "Show the outline of the file of the item the cursor moved to."
  "M-x a g e n d a - s e l e c t RET"
  (lambda (cx)
    (define found (%agenda-item-at cx))
    (when found
      (set! %agenda-selected (car found))
      (define outline (%agenda-outline-of (car found)))
      (set! %agenda-drawn #f)
      (ui-update! cx %agenda-name (lambda (state) (hash-insert state 'outline outline))))))

(define (%agenda-with-item cx procedure)
  (define found (%agenda-item-at cx))
  (if found
      (procedure (cdr found))
      (message! cx "No item is chosen")))

(define-command "agenda-open" "notes"
  "Open the heading of the item the cursor is on in its file, in another window."
  "M-x a g e n d a - o p e n RET"
  (lambda (cx)
    (%agenda-with-item
     cx
     (lambda (item)
       (use-other-window! cx)
       (open-file! cx (list-ref item 3))
       (show-at-line! cx (string->number (list-ref item 4)))))))

(define-command "agenda-state" "notes"
  "Change the state of the heading of the item the cursor is on to the next of todo-keywords, in its file, which is saved."
  "M-x a g e n d a - s t a t e RET"
  (lambda (cx)
    (%agenda-with-item
     cx
     (lambda (item)
       (%agenda-start! cx "cycle" "" (list-ref item 3) (string->number (list-ref item 4)))))))

(define (%agenda-date-command cx what)
  (%agenda-with-item
   cx
   (lambda (item)
     (%agenda-ask-date! cx what (list-ref item 3) (string->number (list-ref item 4))))))

(define-command "agenda-schedule" "notes"
  "Ask for the date the heading of the item the cursor is on is scheduled on, as notes-schedule does, and write it in its file, which is saved."
  "M-x a g e n d a - s c h e d u l e RET"
  (lambda (cx) (%agenda-date-command cx "scheduled")))

(define-command "agenda-deadline" "notes"
  "Ask for the date the heading of the item the cursor is on is due, as notes-deadline does, and write it in its file, which is saved."
  "M-x a g e n d a - d e a d l i n e RET"
  (lambda (cx) (%agenda-date-command cx "deadline")))

(define-command "agenda-fold" "notes"
  "Open or fold the heading of the item the cursor is on in the outline beside the list."
  "M-x a g e n d a - f o l d RET"
  (lambda (cx)
    (%agenda-with-item
     cx
     (lambda (item)
       (define file (list-ref item 3))
       (define line (string->number (list-ref item 4)))
       (define outline (hash-ref (ui-state %agenda-name) 'outline))
       (define now
         (let loop ([left (hash-ref outline 'rows)])
           (cond [(null? left) #t]
                 [(equal? (string->number (car (car left))) line) (equal? (list-ref (car left) 8) "1")]
                 [else (loop (cdr left))])))
       (set! %agenda-folds
             (cons (list file line (not now))
                   (filter (lambda (fold) (not (and (equal? (car fold) file) (equal? (cadr fold) line))))
                           %agenda-folds)))
       (set! %agenda-drawn #f)
       (ui-update! cx %agenda-name
                   (lambda (state) (hash-insert state 'outline (%agenda-outline-of %agenda-selected))))))))

(define (%agenda-move-week! cx days)
  (set! %agenda-first (if days (%agenda-shift (if (equal? %agenda-first "") (%agenda-today) %agenda-first) days) ""))
  (set! %agenda-selected 0)
  (set! %agenda-items (list))
  (%agenda-redraw! cx #t))

(define-command "agenda-next-week" "notes" "Show the next week in the agenda."
  "M-x a g e n d a - n e x t - w e e k RET"
  (lambda (cx) (%agenda-move-week! cx 7)))
(define-command "agenda-previous-week" "notes" "Show the week before in the agenda."
  "M-x a g e n d a - p r e v i o u s - w e e k RET"
  (lambda (cx) (%agenda-move-week! cx -7)))
(define-command "agenda-today" "notes" "Show the week of today in the agenda."
  "M-x a g e n d a - t o d a y RET"
  (lambda (cx) (%agenda-move-week! cx #f)))
(define-command "agenda-refresh" "notes" "Read the files of the agenda again."
  "M-x a g e n d a - r e f r e s h RET"
  (lambda (cx)
    (%agenda-redraw! cx #t)))

(for-each
 (lambda (binding) (bind-key-in "agenda-mode" (car binding) (cadr binding)))
 (list (list "t" "agenda-state")
       (list "s" "agenda-schedule")
       (list "d" "agenda-deadline")
       (list "TAB" "agenda-fold")
       (list "f" "agenda-next-week")
       (list "b" "agenda-previous-week")
       (list "." "agenda-today")
       (list "g" "agenda-refresh")
       (list "q" "quit-window")))

(define-reload! "agenda-mode" "agenda")
