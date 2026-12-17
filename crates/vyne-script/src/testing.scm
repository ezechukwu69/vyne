;; Testing: the test at point, a file's tests or a project's, run as a compilation (see
;; compile.scm: the output, the places it names and next-error are that machinery's), and
;; the results as a panel of tests with a mark each, failures with a place to go to.
;; Runners are data: define-test-runner! makes one, and what parses a runner's output is
;; Scheme too. See docs/site/testing.md.

(set! %origin "vyne")

;; The runners there are, those defined last first. Each is a hash of strings.
(define %test-runners (list))

;; The output of a run is in this buffer; it ends the way *compilation* does, so that
;; compilation-mode's keys and the places in it are the same.
(define %test-buffer "*test compilation*")
(define %test-surface "*test results*")

;; What the last run is: a hash of its "root", "runner", "label", "command", "state"
;; ("running", "passed", "failed" or "stopped"), "results", "started", "time" and
;; "exit", or #f before any.
(define %test-last #f)
;; The keys of the failures whose output shows in the panel.
(define %test-open (list))

(define (%test-opt runner key)
  (define found (hash-try-get runner key))
  (and found (not (void? found)) found))

(define (%test-get key)
  (and %test-last (%test-opt %test-last key)))

(define (%test-put! key value)
  (set! %test-last (hash-insert %test-last key value)))

;;; Runners.

(%document! "define-test-runner!"
            "testing"
            "name . options"
            "Define a runner of tests, in place of any of this name; the runner defined last that fits counts first. Options come as names and values: 'markers, the files of a project's root that mean it uses this runner; 'extensions, the endings of the names of files it runs; 'detect, a procedure of the project's root and a file name or #f that says if it fits otherwise; 'project, a procedure of the root that returns the command line for every test; 'file, one of the root and a file that returns the command line for that file's tests; 'point, one of the root, a file and a command's context that returns the command line for the test at the cursor, or #f if there is none; 'failed, one of the root and the names of the tests that failed that returns the command line for those; and 'parse, one of the output that returns what each test came to: a list of lists of the test's name, \"pass\", \"fail\" or \"skip\", its file and line (\"\" if unknown) and what it printed. Without 'parse the output is shown as it is, and the run passes or fails as the command exits."
            "(define-test-runner! \"lua\" 'markers (list \"init.lua\") 'extensions (list \".lua\")\n  'project (lambda (root) \"busted\"))")

(define (%test-options options)
  (let loop ([rest options] [found (hash)])
    (cond [(null? rest) found]
          [(null? (cdr rest)) (error "define-test-runner! takes names and values, not" options)]
          [else (loop (cddr rest) (hash-insert found (%name (car rest)) (cadr rest)))])))

(define (define-test-runner! name . options)
  (define runner (hash-insert (%test-options options) "name" name))
  (set! %test-runners
        (cons runner
              (filter (lambda (one) (not (equal? (%test-opt one "name") name)))
                      %test-runners))))

(define (%test-fits? root file runner)
  (define detect (%test-opt runner "detect"))
  (or (and file
           (pair? (filter (lambda (ending) (ends-with? file ending))
                          (or (%test-opt runner "extensions") (list)))))
      (pair? (filter (lambda (marker) (%file-there? (%compile-join root marker)))
                     (or (%test-opt runner "markers") (list))))
      (and detect (detect root file) #t)))

;; The runner for a file, which the file's ending picks out before the root's files do.
(define (%test-runner-for root file)
  (define (first-fit ok)
    (define found (filter ok %test-runners))
    (and (pair? found) (car found)))
  (or (and file
           (first-fit (lambda (runner)
                        (pair? (filter (lambda (ending) (ends-with? file ending))
                                       (or (%test-opt runner "extensions") (list)))))))
      (first-fit (lambda (runner) (%test-fits? root #f runner)))))

;;; Helpers of the runners.

;; Text as one word for the shell: in single quotes, each ' as '\''.
(define (%test-quote text)
  (string-append "'" (string-replace text "'" "'\\''") "'"))

(define (%test-parent path)
  (string-join (reverse (cdr (reverse (split-many path "/")))) "/"))

(define (%test-indent line)
  (- (string-length line) (string-length (trim-start line))))

;; A file's name under a directory, without the slash.
(define (%test-under directory file)
  (if (starts-with? file (string-append directory "/"))
      (substring file (+ (string-length directory) 1) (string-length file))
      file))

(define (%test-head cx)
  (cadr (list-ref (selections cx) (primary-selection cx))))

;; The lines of the buffer up to the end of the cursor's line, the last first.
(define (%test-lines-above cx)
  (reverse (split-many (buffer-substring cx 0 (line-end cx (line-at cx (%test-head cx)))) "\n")))

;; The first group of the first line above that a pattern fits, and the line's number
;; of lines from the cursor's, or #f. Lines are tried from the cursor's up.
(define (%test-find-above cx pattern)
  (let loop ([lines (%test-lines-above cx)])
    (cond [(null? lines) #f]
          [else
           (let ([found (regexp-lines (list pattern) (car lines))])
             (if (pair? found) (cadr (car found)) (loop (cdr lines))))])))

(define (%test-lines text) (split-many text "\n"))

;; The lines from a line up to, and not with, another, as text, ends cut.
(define (%test-block lines from to)
  (trim (string-join (take (list-tail lines from) (max 0 (- to from))) "\n")))

;; The first number of those that a list holds that is greater than a limit, or the count.
(define (%test-end-after limits at count)
  (define later (filter (lambda (limit) (> limit at)) limits))
  (if (null? later) count (car later)))

(define (%test-numbers found) (map (lambda (one) (string->number (car one))) found))

;;; Rust: cargo test.

(define (%test-cargo-crate root file)
  (let loop ([directory (%test-parent file)])
    (cond [(%file-there? (string-append directory "/Cargo.toml")) directory]
          [(or (equal? directory root) (equal? directory "") (not (starts-with? directory root))) root]
          [else (loop (%test-parent directory))])))

(define (%test-cargo-in crate)
  (if (%file-there? (string-append crate "/Cargo.toml"))
      (string-append "cargo test --manifest-path " (%test-quote (string-append crate "/Cargo.toml")))
      "cargo test"))

;; The modules a file's name makes, as a list of names, from the crate's directory.
(define (%test-cargo-file-modules crate file)
  (define rel (%test-under crate file))
  (if (and (starts-with? rel "src/") (ends-with? rel ".rs"))
      (let* ([parts (split-many (substring rel 4 (- (string-length rel) 3)) "/")]
             [last (car (reverse parts))])
        (cond [(and (null? (cdr parts)) (or (equal? last "lib") (equal? last "main"))) (list)]
              [(equal? last "mod") (reverse (cdr (reverse parts)))]
              [else parts]))
      (list)))

(define (%test-cargo-file root file)
  (define crate (%test-cargo-crate root file))
  (define rel (%test-under crate file))
  (define modules (%test-cargo-file-modules crate file))
  (cond [(and (starts-with? rel "tests/") (ends-with? rel ".rs") (not (string-contains? (substring rel 6 (string-length rel)) "/")))
         (string-append (%test-cargo-in crate) " --test "
                        (%test-quote (substring rel 6 (- (string-length rel) 3))))]
        [(null? modules) (%test-cargo-in crate)]
        [else (string-append (%test-cargo-in crate) " -- "
                             (%test-quote (string-append (string-join modules "::") "::")))]))

(define (%test-rust-test-attribute? line)
  (define text (trim line))
  (or (equal? text "#[test]") (starts-with? text "#[test(")
      (string-contains? text "::test]") (string-contains? text "::test(")))

;; Whether the attributes above where a function starts make it a test.
(define (%test-rust-attributed? cx start)
  (let loop ([lines (cdr (reverse (%test-lines (buffer-substring cx 0 start))))])
    (cond [(null? lines) #f]
          [(%test-rust-test-attribute? (car lines)) #t]
          [(or (starts-with? (trim (car lines)) "#[") (starts-with? (trim (car lines)) "//"))
           (loop (cdr lines))]
          [else #f])))

;; The names of the modules around a function that starts at a position, outermost first.
(define (%test-rust-modules cx start)
  (define lines (reverse (%test-lines (buffer-substring cx 0 start))))
  (let loop ([rest (cdr lines)] [indent (%test-indent (car lines))] [found (list)])
    (cond [(null? rest) found]
          [(equal? (trim (car rest)) "") (loop (cdr rest) indent found)]
          [else
           (let ([module (regexp-lines (list "^\\s*(?:pub(?:\\([^)]*\\))?\\s+)?mod\\s+(\\w+)\\s*\\{")
                                       (car rest))])
             (if (and (pair? module) (< (%test-indent (car rest)) indent))
                 (loop (cdr rest) (%test-indent (car rest)) (cons (cadr (car module)) found))
                 (loop (cdr rest) indent found)))])))

;; The path of the test the cursor is in, as a list of module names and the function's,
;; and where the function starts; or #f. The syntax says where the function is.
(define (%test-rust-at cx)
  (define head (%test-head cx))
  (define functions (syntax-captures cx "function"))
  (define holding
    (if functions
        (filter (lambda (one) (and (<= (car one) head) (<= head (cadr one))
                                   (%test-rust-attributed? cx (car one))))
                functions)
        (list)))
  (and (pair? holding)
       (let* ([one (car (reverse holding))]
              [header (buffer-substring cx (car one) (min (cadr one) (+ (car one) 400)))]
              [named (regexp-lines (list "\\bfn\\s+(\\w+)") header)])
         (and (pair? named)
              (append (%test-rust-modules cx (car one)) (list (cadr (car named))))))))

(define (%test-cargo-point root file cx)
  (define path (%test-rust-at cx))
  (define crate (%test-cargo-crate root file))
  (define rel (%test-under crate file))
  (and path
       (let* ([in-src (and (starts-with? rel "src/") (not (starts-with? rel "src/bin/")))]
              [full (append (if in-src (%test-cargo-file-modules crate file) (list)) path)])
         (cond [(and (starts-with? rel "tests/") (not (string-contains? (substring rel 6 (string-length rel)) "/")))
                (string-append (%test-cargo-in crate) " --test " (%test-quote (substring rel 6 (- (string-length rel) 3)))
                               " -- " (%test-quote (string-join path "::")))]
               [in-src (string-append (%test-cargo-in crate) " -- --exact "
                                      (%test-quote (string-join full "::")))]
               [else (string-append (%test-cargo-in crate) " -- " (%test-quote (string-join path "::")))]))))

(define (%test-cargo-failed root names)
  (define usable (filter (lambda (name) (not (string-contains? name " "))) names))
  (and (pair? usable)
       (string-append "cargo test -- --exact "
                      (string-join (map %test-quote usable) " "))))

;; What cargo's lines say: each test's mark, and for a failure what it printed and the
;; place its panic names.
(define (%test-cargo-parse text)
  (define lines (%test-lines text))
  (define count (length lines))
  (define tests (regexp-lines (list "^test (.+) \\.\\.\\. (ok|FAILED|ignored)") text))
  (define heads (regexp-lines (list "^---- (.+) stdout ----") text))
  (define stops (append (%test-numbers heads)
                        (%test-numbers (regexp-lines (list "^failures:") text))))
  (define panics (regexp-lines (list "panicked at ([^\\s:]+\\.\\w+):(\\d+):(\\d+)") text))
  (define (failure name)
    (define head (filter (lambda (one) (equal? (cadr one) name)) heads))
    (if (null? head)
        (list "" "" "")
        (let* ([from (+ 1 (string->number (car (car head))))]
               [to (%test-end-after (sort stops <) from count)]
               [inside (filter (lambda (one)
                                 (let ([at (string->number (car one))])
                                   (and (>= at from) (< at to))))
                               panics)])
          (list (if (pair? inside) (cadr (car inside)) "")
                (if (pair? inside) (caddr (car inside)) "")
                (%test-block lines from to)))))
  (map (lambda (one)
         (define name (cadr one))
         (define mark (caddr one))
         (cond [(equal? mark "ok") (list name "pass" "" "" "")]
               [(equal? mark "ignored") (list name "skip" "" "" "")]
               [else (cons name (cons "fail" (failure name)))]))
       tests))

(define-test-runner! "cargo"
  'markers (list "Cargo.toml")
  'extensions (list ".rs")
  'project (lambda (root) "cargo test")
  'file %test-cargo-file
  'point %test-cargo-point
  'failed %test-cargo-failed
  'parse %test-cargo-parse)

;;; Python: pytest.

(define (%test-pytest-parse text)
  (define lines (%test-lines text))
  (define count (length lines))
  (define tests
    (regexp-lines (list "^(\\S+::\\S+) (PASSED|FAILED|SKIPPED|ERROR|XFAIL|XPASS)") text))
  (define heads (regexp-lines (list "^_{2,} (.+?) _{2,}$") text))
  (define stops (append (%test-numbers heads) (%test-numbers (regexp-lines (list "^={3,} ") text))))
  (define places (regexp-lines (list "^(\\S+\\.py):(\\d+): ") text))
  (define (last-part name) (car (reverse (split-many name "::"))))
  (define (failure name)
    (define head
      (filter (lambda (one)
                (equal? (car (reverse (split-many (cadr one) "."))) (car (reverse (split-many (last-part name) ".")))))
              heads))
    (if (null? head)
        (list "" "" "")
        (let* ([from (+ 1 (string->number (car (car head))))]
               [to (%test-end-after (sort stops <) from count)]
               [inside (filter (lambda (one)
                                 (let ([at (string->number (car one))])
                                   (and (>= at from) (< at to))))
                               places)])
          (list (if (pair? inside) (cadr (car (reverse inside))) "")
                (if (pair? inside) (caddr (car (reverse inside))) "")
                (%test-block lines from to)))))
  (map (lambda (one)
         (define name (cadr one))
         (define mark (caddr one))
         (cond [(or (equal? mark "PASSED") (equal? mark "XFAIL")) (list name "pass" "" "" "")]
               [(equal? mark "SKIPPED") (list name "skip" "" "" "")]
               [else (cons name (cons "fail" (failure name)))]))
       tests))

(define (%test-pytest-point root file cx)
  (define name (%test-find-above cx "^\\s*(?:async\\s+)?def\\s+(test\\w*)\\s*\\("))
  (define lines (%test-lines-above cx))
  (and name
       (let ([classes
              (let loop ([rest lines] [indent 100000] [found (list)] [seen #f])
                (cond [(null? rest) found]
                      [else
                       (let ([own (regexp-lines (list "^(\\s*)(?:async\\s+)?def\\s+test\\w*\\s*\\(") (car rest))]
                             [class (regexp-lines (list "^(\\s*)class\\s+(\\w+)") (car rest))])
                         (cond [(and (not seen) (pair? own))
                                (loop (cdr rest) (string-length (cadr (car own))) found #t)]
                               [(and seen (pair? class) (< (string-length (cadr (car class))) indent))
                                (loop (cdr rest) (string-length (cadr (car class)))
                                      (cons (caddr (car class)) found) #t)]
                               [else (loop (cdr rest) indent found seen)]))]))])
         (string-append "pytest -v "
                        (%test-quote (string-join (append (list (%test-under root file)) classes (list name))
                                                  "::"))))))

(define-test-runner! "pytest"
  'markers (list "pytest.ini" "pyproject.toml" "setup.cfg" "tox.ini" "setup.py")
  'extensions (list ".py")
  'project (lambda (root) "pytest -v")
  'file (lambda (root file) (string-append "pytest -v " (%test-quote (%test-under root file))))
  'point %test-pytest-point
  'failed (lambda (root names) "pytest -v --lf")
  'parse %test-pytest-parse)

;;; Go.

(define (%test-go-dir root file)
  (define directory (%test-under root (%test-parent file)))
  (if (or (equal? directory "") (equal? directory (%test-parent file))) "./" (string-append "./" directory)))

(define (%test-go-parse text)
  (define lines (%test-lines text))
  (define results (regexp-lines (list "^\\s*--- (PASS|FAIL|SKIP): (\\S+)") text))
  (define places (regexp-lines (list "^\\s+(\\S+\\.go):(\\d+):") text))
  (let loop ([rest results] [before 0] [found (list)])
    (if (null? rest)
        (reverse found)
        (let* ([one (car rest)]
               [at (string->number (car one))]
               [mark (cadr one)]
               [inside (filter (lambda (place)
                                 (let ([line (string->number (car place))])
                                   (and (>= line before) (< line at))))
                               places)])
          (loop (cdr rest) (+ at 1)
                (cons (cond [(equal? mark "PASS") (list (caddr one) "pass" "" "" "")]
                            [(equal? mark "SKIP") (list (caddr one) "skip" "" "" "")]
                            [else (list (caddr one) "fail"
                                        (if (pair? inside) (cadr (car (reverse inside))) "")
                                        (if (pair? inside) (caddr (car (reverse inside))) "")
                                        (%test-block lines before at))])
                      found))))))

(define-test-runner! "go"
  'markers (list "go.mod")
  'extensions (list ".go")
  'project (lambda (root) "go test -v ./...")
  'file (lambda (root file) (string-append "go test -v " (%test-quote (%test-go-dir root file))))
  'point (lambda (root file cx)
           (define name (%test-find-above cx "^func\\s+(Test\\w*)\\s*\\("))
           (and name (string-append "go test -v -run " (%test-quote (string-append "^" name "$"))
                                    " " (%test-quote (%test-go-dir root file)))))
  'failed (lambda (root names)
            (define tops (filter (lambda (name) (not (string-contains? name "/"))) names))
            (and (pair? tops)
                 (string-append "go test -v -run "
                                (%test-quote (string-append "^(" (string-join tops "|") ")$")) " ./...")))
  'parse %test-go-parse)

;;; JavaScript and TypeScript: vitest, jest or what npm test runs.

(define (%test-js-has? root names)
  (pair? (filter (lambda (name) (%file-there? (%compile-join root name))) names)))

;; The command that runs a JavaScript project's tests, and the words that name one.
(define (%test-js-base root)
  (cond [(or (%test-js-has? root (list "vitest.config.ts" "vitest.config.js" "vitest.config.mts" "vitest.config.mjs"))
             (and (not (%test-js-has? root (list "jest.config.js" "jest.config.ts" "jest.config.cjs" "jest.config.mjs" "jest.config.json")))
                  (%file-there? (%compile-join root "node_modules/.bin/vitest"))))
         "npx vitest run"]
        [(or (%test-js-has? root (list "jest.config.js" "jest.config.ts" "jest.config.cjs" "jest.config.mjs" "jest.config.json"))
             (%file-there? (%compile-join root "node_modules/.bin/jest")))
         "npx jest --verbose"]
        [else "npm test --"]))

(define (%test-js-parse text)
  (define passed (regexp-lines (list "^\\s*[✓√] (.+?)(?: \\(\\d+ ?ms\\))?$") text))
  (define failed (regexp-lines (list "^\\s*[✕×] (.+?)(?: \\(\\d+ ?ms\\))?$") text))
  (define (result mark)
    (lambda (one) (list (string->number (car one)) (list (cadr one) mark "" "" ""))))
  (map cadr (sort (append (map (result "pass") passed) (map (result "fail") failed))
                  (lambda (a b) (< (car a) (car b))))))

(define-test-runner! "js"
  'markers (list "package.json")
  'extensions (list ".js" ".jsx" ".ts" ".tsx" ".mjs" ".cjs")
  'project (lambda (root)
             (define base (%test-js-base root))
             (if (equal? base "npm test --") "npm test" base))
  'file (lambda (root file)
          (string-append (%test-js-base root) " " (%test-quote (%test-under root file))))
  'point (lambda (root file cx)
           (define name (%test-find-above cx "^\\s*(?:it|test)(?:\\.\\w+)?\\(\\s*['\"`](.+?)['\"`]"))
           (and name (string-append (%test-js-base root) " " (%test-quote (%test-under root file))
                                    " -t " (%test-quote name))))
  'parse %test-js-parse)

;;; Dart and Flutter.

(define (%test-dart-tool root)
  (if (or (%file-there? (%compile-join root ".metadata"))
          (%file-there? (%compile-join root "ios"))
          (%file-there? (%compile-join root "android")))
      "flutter test"
      "dart test"))

(define-test-runner! "dart"
  'markers (list "pubspec.yaml")
  'extensions (list ".dart")
  'project (lambda (root) (%test-dart-tool root))
  'file (lambda (root file)
          (string-append (%test-dart-tool root) " " (%test-quote (%test-under root file))))
  'point (lambda (root file cx)
           (define name (%test-find-above cx "^\\s*(?:test|testWidgets)\\(\\s*['\"](.+?)['\"]"))
           (and name (string-append (%test-dart-tool root) " " (%test-quote (%test-under root file))
                                    " --plain-name " (%test-quote name)))))

;;; Running.

(define (%test-time-text milliseconds)
  (define tenths (quotient milliseconds 100))
  (string-append (number->string (quotient tenths 10)) "." (number->string (remainder tenths 10)) "s"))

(define (%test-count results mark)
  (length (filter (lambda (one) (equal? (cadr one) mark)) results)))

;; How the last run is told of in a line.
(define (%test-summary)
  (define results (or (%test-get "results") (list)))
  (define state (%test-get "state"))
  (cond [(not state) "No tests have been run"]
        [(equal? state "running") "running..."]
        [(null? results)
         (string-append (cond [(equal? state "passed") "passed"]
                              [(equal? state "stopped") "stopped"]
                              [else "failed"])
                        ", no results of single tests found: the output is in "
                        %test-buffer "  ·  " (%test-get "time"))]
        [else
         (string-append "✓ " (number->string (%test-count results "pass")) " passed   ✗ "
                        (number->string (%test-count results "fail")) " failed   ○ "
                        (number->string (%test-count results "skip")) " ignored   "
                        (%test-get "time"))]))

(define (%test-run! cx runner root label command)
  (set! %test-open (list))
  (set! %test-last (hash "root" root "runner" runner "label" label "command" command
                         "state" "running" "results" (list) "started" (vc-now-ms) "time" ""))
  (%compile-finally! cx %test-buffer command root
                     (lambda (cx kind detail) (%test-finished! cx kind detail)))
  (%test-redraw! cx))

(define (%test-finished! cx kind detail)
  (when %test-last
    (let* ([id (buffer-id cx %test-buffer)]
           [text (if id (buffer-substring-of cx id 0 (buffer-size-of cx id)) "")]
           [parse (%test-opt (%test-get "runner") "parse")]
           [results (if parse (with-handler (lambda (_) (list)) (parse text)) (list))]
           [exited (and (equal? kind "exited") (equal? detail "0"))]
           [failures (%test-count results "fail")])
      (%test-put! "results" results)
      (%test-put! "exit" detail)
      (%test-put! "time" (%test-time-text (- (vc-now-ms) (%test-get "started"))))
      (%test-put! "state" (cond [(equal? kind "signalled") "stopped"]
                                [(and exited (= failures 0)) "passed"]
                                [else "failed"]))
      (message! cx (string-append "Tests " (%test-get "state") ": " (%test-summary)))
      (%test-redraw! cx))))

;; The root a run is for: that of the last when asked from the panel.
(define (%test-root cx)
  (if (and %test-last (equal? (buffer-name cx) %test-surface))
      (%test-get "root")
      (project-directory cx)))

(define (%test-start! cx scope)
  (define root (%test-root cx))
  (define file (and (not (equal? scope "project")) (buffer-path cx)))
  (define runner (%test-runner-for root file))
  (cond
    [(and (not (equal? scope "project")) (not file))
     (message! cx "This buffer is not a file, whose tests could be run")]
    [(not runner)
     (message! cx (string-append "No test runner fits " root ": define one with define-test-runner!"))]
    [else
     (let* ([for (lambda (key) (%test-opt runner key))]
            [project (lambda () ((for "project") root))]
            [command (cond [(equal? scope "project") (project)]
                           [(equal? scope "file")
                            (if (for "file") ((for "file") root file) (project))]
                           [(for "point") ((for "point") root file cx)]
                           [else #f])])
       (if command
           (%test-run! cx runner root
                       (if (equal? scope "project") "project" (string-append scope " " (%test-under root file)))
                       command)
           (message! cx (if (equal? scope "point")
                            (string-append "No test at the cursor, which the " (%test-opt runner "name") " runner could run")
                            "This runner does not run that"))))]))

(define-command "test-at-point" "testing"
  "Run the test the cursor is in, with the test runner of the project, and show how it went."
  "C-c t t"
  (lambda (cx) (%test-start! cx "point")))

(define-command "test-file" "testing"
  "Run the tests of the file of this buffer, with the test runner of the project."
  "C-c t f"
  (lambda (cx) (%test-start! cx "file")))

(define-command "test-project" "testing"
  "Run every test of the project, with its test runner: cargo test, pytest, npm test, vitest or jest, go test, dart test or flutter test, or one defined with define-test-runner!."
  "C-c t p"
  (lambda (cx) (%test-start! cx "project")))

(define-command "test-rerun" "testing"
  "Run the last run of tests again, as it ran."
  "C-c t r"
  (lambda (cx)
    (if %test-last
        (%test-run! cx (%test-get "runner") (%test-get "root") (%test-get "label") (%test-get "command"))
        (message! cx "No tests have been run yet"))))

(define (%test-failed-names)
  (map car (filter (lambda (one) (equal? (cadr one) "fail")) (or (%test-get "results") (list)))))

(define-command "test-rerun-failed" "testing"
  "Run only the tests that failed in the last run, where the test runner can."
  "C-c t R"
  (lambda (cx)
    (define failed (%test-opt (or (%test-get "runner") (hash)) "failed"))
    (define names (if %test-last (%test-failed-names) (list)))
    (cond [(not %test-last) (message! cx "No tests have been run yet")]
          [(null? names) (message! cx "No test failed in the last run")]
          [(not failed) (message! cx "This test runner cannot run the tests that failed alone")]
          [else
           (let ([command (failed (%test-get "root") names)])
             (if command
                 (%test-run! cx (%test-get "runner") (%test-get "root") "failed" command)
                 (message! cx "These tests cannot be run alone")))])))

;;; The panel of results.

(define-major-mode "test-panel-mode" "Tests"
  "Keys of the results of tests: RET goes to a failure, TAB shows or hides what it printed, n and p go to the next and previous failure, r runs again, R runs the failures again, o shows the output, q leaves."
  (list "*test results*"))

(display-rule! 'test-panel (list 'pattern "^\\*test results\\*$") (list 'panel-right) 46 #t)
(display-rule! 'test-output (list 'pattern "^\\*test compilation\\*$") (list "popup-bottom") 30 #t)

(define-component "test-results"
  (lambda (state)
    ;; TAB is every surface's, to move between controls, unless the root names a key for it.
    (column (list 'gap 0 'cursor-on-focus #t 'tab-key "tab")
      (text (hash-ref state 'title) 'face 'ui-heading)
      (text (hash-ref state 'summary) 'face 'ui-muted)
      (separator)
      (ui-tree "results" 'label "Tests" 'rows 1000 'on-activate "test-go")))
  (lambda (state event)
    (when (and (equal? (ui-event-name event) "activate") (equal? (ui-event-key event) "tab"))
      (%test-toggle! (ui-event-context)))
    state)
  (hash 'title "Tests" 'summary ""))

(define (%test-row-key index) (number->string index))
(define (%test-key-index key) (string->number (car (split-many key ":"))))

;; The rows of the tree: a test each, and under a failure what it printed.
(define (%test-rows results)
  (let loop ([rest results] [index 0] [rows (list)])
    (if (null? rest)
        (reverse rows)
        (let* ([one (car rest)]
               [key (%test-row-key index)]
               [mark (cadr one)]
               [place (if (equal? (caddr one) "") ""
                          (string-append "  " (caddr one) ":" (cadddr one)))]
               [output (filter (lambda (line) (not (equal? (trim line) "")))
                               (%test-lines (list-ref one 4)))]
               [lines (if (> (length output) 60) (take output 60) output)]
               [row (list key "" (string-append (cond [(equal? mark "pass") "✓ "]
                                                      [(equal? mark "fail") "✗ "]
                                                      [else "○ "])
                                                (car one) place)
                          "" (and (equal? mark "fail") (pair? lines))
                          (cond [(equal? mark "pass") "muted"]
                                [(equal? mark "fail") "diagnostic-error"]
                                [else "muted"]))]
               [children (let kids ([ls lines] [at 0] [made (list)])
                           (if (null? ls)
                               (reverse made)
                               (kids (cdr ls) (+ at 1)
                                     (cons (list (string-append key ":" (number->string at)) key
                                                 (car ls) "" #f "muted")
                                           made))))])
          (if (equal? mark "fail")
              (loop (cdr rest) (+ index 1) (append (reverse children) (cons row rows)))
              (loop (cdr rest) (+ index 1) (cons row rows)))))))

(define (%test-shown? cx) (and (buffer-id cx %test-surface) #t))

(define (%test-redraw! cx)
  (when (%test-shown? cx) (%test-draw! cx)))

(define (%test-draw! cx)
  (define runner (%test-get "runner"))
  (ui-set-state! cx %test-surface
                 (hash 'title (if %test-last
                                  (string-append "Tests  " (%test-opt runner "name") " · " (%test-get "label"))
                                  "Tests")
                       'summary (%test-summary)))
  (ui-model-set! cx %test-surface "results"
                 (if %test-last (%test-rows (or (%test-get "results") (list))) (list))))

(define-command "test-results" "testing"
  "Show the results of the last run of tests: a count of those that passed, failed and were ignored, and each with a mark, the failures with the place to go to and what they printed."
  "C-c t v"
  (lambda (cx)
    (define new (not (%test-shown? cx)))
    (ui-open! cx "test-results" %test-surface)
    (%test-draw! cx)
    (ui-focus! cx %test-surface "results")))

(define (%test-result-at key)
  (define index (and (not (equal? key "")) (%test-key-index key)))
  (define results (or (%test-get "results") (list)))
  (and index (< index (length results)) (list-ref results index)))

;; Shows the output of the last run, if there was one.
(define (%test-show-output cx)
  (if (buffer-id cx %test-buffer)
      (display-buffer cx %test-buffer)
      (message! cx "No tests have been run yet")))

(define-command "test-go" "testing"
  "In the results of tests, go to the place a failure names, or else show the output of the run."
  "M-x t e s t - g o RET"
  (lambda (cx)
    (define data (command-data cx))
    (define one (and (pair? data) (>= (length data) 2) (%test-result-at (cadr data))))
    (cond
      [(and one (not (equal? (caddr one) "")))
       (let ([path (%compile-join (%test-get "root") (caddr one))])
         (if (%file-there? path)
             (begin (open-file-beside! cx path)
                    (show-at-line! cx (string->number (cadddr one))))
             (message! cx (string-append "No file " path))))]
      [else (%test-show-output cx)])))

(define (%test-failed-indexes)
  (let loop ([rest (or (%test-get "results") (list))] [index 0] [found (list)])
    (cond [(null? rest) (reverse found)]
          [(equal? (cadr (car rest)) "fail") (loop (cdr rest) (+ index 1) (cons index found))]
          [else (loop (cdr rest) (+ index 1) found)])))

(define (%test-step cx forward)
  (define key (ui-model-cursor cx %test-surface "results"))
  (define at (if (equal? key "") (if forward -1 100000000) (%test-key-index key)))
  (define failed (%test-failed-indexes))
  (define found (if forward
                    (filter (lambda (index) (> index at)) failed)
                    (reverse (filter (lambda (index) (< index at)) failed))))
  (if (null? found)
      (message! cx (if forward "No more failures" "No failures before this one"))
      (ui-model-view! cx %test-surface "results" (%test-row-key (car found)) %test-open)))

(define-command "test-next-failure" "testing"
  "In the results of tests, move to the next failure."
  "M-x t e s t - n e x t - f a i l u r e RET"
  (lambda (cx) (%test-step cx #t)))

(define-command "test-previous-failure" "testing"
  "In the results of tests, move to the failure before."
  "M-x t e s t - p r e v i o u s - f a i l u r e RET"
  (lambda (cx) (%test-step cx #f)))

(define (%test-toggle! cx)
  (define key (ui-model-cursor cx %test-surface "results"))
  (define index (and (not (equal? key "")) (%test-key-index key)))
  (define chosen (and index (number->string index)))
  (when (and chosen (%test-result-at chosen) (equal? (cadr (%test-result-at chosen)) "fail"))
    (set! %test-open
          (if (member chosen %test-open)
              (filter (lambda (one) (not (equal? one chosen))) %test-open)
              (cons chosen %test-open)))
    (ui-model-view! cx %test-surface "results" chosen %test-open)))

(define-command "test-toggle-output" "testing"
  "In the results of tests, show what a failure printed, or hide it again. TAB does it in the results."
  "M-x t e s t - t o g g l e - o u t p u t RET"
  (lambda (cx) (%test-toggle! cx)))

(define-command "test-output" "testing"
  "Show the output of the last run of tests, whose places next-error goes to."
  "M-x t e s t - o u t p u t RET"
  (lambda (cx) (%test-show-output cx)))

(for-each (lambda (pair) (bind-key (car pair) (cadr pair)))
          (list (list "C-c t t" "test-at-point") (list "C-c t f" "test-file")
                (list "C-c t p" "test-project") (list "C-c t r" "test-rerun")
                (list "C-c t R" "test-rerun-failed") (list "C-c t v" "test-results")))

(for-each (lambda (pair) (bind-key-in "test-panel-mode" (car pair) (cadr pair)))
          (list (list "n" "test-next-failure") (list "p" "test-previous-failure")
                (list "r" "test-rerun")
                (list "R" "test-rerun-failed") (list "o" "test-output")
                (list "q" "quit-window")))

(define-key-row! (lambda (cx) (equal? (buffer-name cx) %test-surface))
  (list (list "RET" "go to") (list "TAB" "output") (list "n" "next failure")
        (list "p" "previous") (list "r" "rerun") (list "R" "rerun failed")
        (list "o" "output buffer") (list "q" "leave")))

;; The mode line shows a run that is going, and how the last came out.
(define-status-segment! "tests" 'right 6
  (lambda (cx)
    (define state (%test-get "state"))
    (define results (or (%test-get "results") (list)))
    (cond [(not state) #f]
          [(equal? state "running") (list (list "◐ tests running" "warning") (list "  C-c t v"))]
          [(equal? state "passed") (list (list "✓ tests passed" "success"))]
          [(equal? state "stopped") (list (list "○ tests stopped" "warning"))]
          [else (list (list (string-append "✗ tests "
                                           (if (null? results) "failed"
                                               (string-append (number->string (%test-count results "fail")) " failed")))
                            "error")
                      (list "  C-c t v"))])))
