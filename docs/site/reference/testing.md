<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: testing

## `define-test-runner!`

```scheme
(define-test-runner! name . options)
```

Define a runner of tests, in place of any of this name; the runner defined last that fits counts first. Options come as names and values: 'markers, the files of a project's root that mean it uses this runner; 'extensions, the endings of the names of files it runs; 'detect, a procedure of the project's root and a file name or #f that says if it fits otherwise; 'project, a procedure of the root that returns the command line for every test; 'file, one of the root and a file that returns the command line for that file's tests; 'point, one of the root, a file and a command's context that returns the command line for the test at the cursor, or #f if there is none; 'failed, one of the root and the names of the tests that failed that returns the command line for those; and 'parse, one of the output that returns what each test came to: a list of lists of the test's name, "pass", "fail" or "skip", its file and line ("" if unknown) and what it printed. Without 'parse the output is shown as it is, and the run passes or fails as the command exits.

Example:

```scheme
(define-test-runner! "lua" 'markers (list "init.lua") 'extensions (list ".lua")
  'project (lambda (root) "busted"))
```
