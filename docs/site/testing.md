# Testing

Run the test at the cursor, the tests of a file or those of the whole project, and see
how each went. A run is a [compilation](processes.md): its output is in the buffer
`*test compilation*`, the places it names are underlined and `M-g e` goes to the next
error, as after `C-x p c`. On top of that, the results are read from the output and shown
as a panel.

## Running

| Keys | Command | Runs |
|---|---|---|
| `C-c t t` | `test-at-point` | The test the cursor is in |
| `C-c t f` | `test-file` | The tests of this file |
| `C-c t p` | `test-project` | Every test of the project |
| `C-c t r` | `test-rerun` | The last run again, as it ran |
| `C-c t R` | `test-rerun-failed` | Only what failed in the last run, where the runner can |
| `C-c t v` | `test-results` | Shows the panel of the last run |

While a run goes, the status line shows `◐ tests running`; afterwards `✓ tests passed`
or `✗ tests 2 failed`.

## Runners

The runner is found from the project. For a file's tests and the test at the cursor, the
ending of the file's name counts first.

| Runner | Found by | Project | File | At the cursor | Failed alone |
|---|---|---|---|---|---|
| `cargo` | `Cargo.toml`, `.rs` | `cargo test` | the module, or `--test` for a file of `tests/` | `#[test]` function and its modules, from the syntax | yes |
| `pytest` | `pyproject.toml`, `pytest.ini`, `setup.py`, `.py` | `pytest -v` | the file | the function and its class | `--lf` |
| `js` | `package.json`, `.js` `.ts` `.tsx` | `npx vitest run`, `npx jest --verbose` or `npm test` | the file | `it(` or `test(` above, with `-t` | no |
| `go` | `go.mod`, `.go` | `go test -v ./...` | the package | `func TestX` above | yes |
| `dart` | `pubspec.yaml`, `.dart` | `flutter test` or `dart test` | the file | `test(` above, with `--plain-name` | no |

The JavaScript runner takes `vitest` if the project has a `vitest.config.*`, `jest` if it
has a `jest.config.*`, and otherwise whichever is in `node_modules/.bin`, or `npm test`.
Dart takes `flutter test` in a Flutter project (one with `.metadata`, `ios` or `android`).

Cargo, pytest, Go and the JavaScript runners are read test by test: cargo's
`test x ... ok` and `FAILED` lines, pytest's `PASSED` and `FAILED`, Go's `--- FAIL`, and
the ✓ and ✕ lines of jest and vitest. For a failure, cargo's panic place, pytest's last
`file:line` and Go's `file.go:line` are where RET goes. Dart's output is shown as it is,
and the run passes or fails as the command exits.

### Your own runner

`define-test-runner!` takes a name and options, and replaces a runner of that name; a
runner defined later counts before an earlier one.

```scheme
(define-test-runner! "busted"
  'markers (list ".busted")
  'extensions (list ".lua")
  'project (lambda (root) "busted -o TAP")
  'file (lambda (root file) (string-append "busted " file))
  'parse (lambda (output)
           ;; each: name, "pass" "fail" or "skip", file, line, what it printed
           (map (lambda (line) (list line "pass" "" "" ""))
                (list))))
```

`'detect` is a procedure of the root and a file that says if the runner fits when markers
and endings do not. `'point` takes the root, the file and the command's context and
returns a command line, or `#f`; `'failed` takes the root and the names of the tests that
failed. Without `'parse` the output is shown as it is.

## The results

`C-c t v` shows the results under the code: a title, a count of tests that passed, failed
and were ignored with the time, and a tree of the tests, `✓` for those that passed, `✗`
for failures with the place of the failure, and `○` for those ignored.

| Keys | Does |
|---|---|
| `RET` | Go to the place of a failure, beside the panel; with none, show the output |
| `TAB` | Show or hide what a failure printed |
| `n` `p` | Go to the next or previous failure |
| `r` `R` | Run again, or run what failed again |
| `o` | Show the output buffer |
| `q` | Leave |

The keys are in the hint bar at the foot of the frame.

## Limits

- Names in the commands are put in single quotes, so a path with a `'` in it is not run.
- The test at the cursor in Rust is found from a function with `#[test]` or another
  `::test` attribute; the modules around it are read from `mod x {` lines.
- Going to a failure with `n` or `p` closes outputs opened with the arrow keys, not `TAB`.
