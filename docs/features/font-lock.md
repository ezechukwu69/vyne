# Font lock

How text is shown in faces by rules that scripts declare. For use, see [colouring
text](../site/font-lock.md).

## Parts

| What | Where |
|---|---|
| Rules and matching one line | `vyne-core/src/fontlock.rs` |
| Which rules are about a buffer | `Editor::locks_of`, with the matchers of [display rules](display-rules.md) |
| Matching the lines of a view | `vyne-server/src/view.rs` |
| Order of faces in a row | `vyne-client/src/layout.rs` |
| `font-lock!`, `define-face` | `vyne-script/src/theme.scm`, `runtime.rs`, `style.rs` |

## Typing never waits for a script

A rule with a pattern is data: Scheme declares it once (`Event::DeclareLocks`), with
the pattern already compiled, and the server matches it as it makes a view, over the
lines the view holds (decision [0009](../decisions/0009-features-in-scheme.md)). Matching
itself is work the core's thread does for every view, and nothing a pattern finds is kept
between views. It is bounded by what is looked through and found, not by time:

| Bound | Is |
|---|---|
| A compiled pattern | 1 MB |
| Text looked through in a view | 2 MB, counted once for each rule and line |
| Stretches in a view | `view::LOCKED` |

Both view bounds are shared among the windows and taken in the order of the rules. One
search of the `regex` crate takes time in proportion to the text, but finding every match
of some patterns in a line can take that time over for each match.

On 2026-11-29 plain typing was [timed](gui.md#timing-keys) once more with 95 rules for all
buffers, each a short pattern matching words that are common in the Rust file shown:

| 250 keys, from the key to | Median | 99th percentile |
|---|---|---|
| the server's view, no rules | 1.0 ms | 10.6 ms |
| the server's view, 95 rules | 2.6 ms | 17.7 ms |
| painted, no rules | 16.5 ms | 22.2 ms |
| painted, 95 rules | 16.2 ms | 31.6 ms |

The two runs were minutes apart on a busy machine, and busier without the rules than with
them. Long lines and slow patterns were not tried.

## Rules that are procedures

See decision [0016](../decisions/0016-procedure-font-lock.md). Rust holds the rule, what
its procedure has said and the bounds (`fontlock::Locks`); the procedure itself stays in
Scheme, in `%lock-procedures`.

1. Making a view, `view.rs` looks each line up by its text. A line not answered for is
   put among those wanted.
2. After the views are sent, the server gives the core `Event::MatchLines` for each rule
   wanted. The core asks about one batch of a rule at a time and gives
   `Effect::MatchLines`.
3. `Runtime::match_lines` adds a task at once, so that the server's watch for overdue
   tasks counts it, and `%lock-match!` runs it on the [tasks'](tasks.md) threads.
4. `Event::LinesMatched` brings, for each line, its stretches in characters. The core
   checks them, keeps them as bytes and makes views again.

| Bound | Is |
|---|---|
| Lines in a batch | 200 |
| Time for a batch | The hooks' limit, `server::OVERRUN` |
| Lines remembered for a rule | 4 MiB of text, then all are forgotten |
| Failures in a row before the rule is removed | 3 |

A rule the core removes keeps its name among those the script runtime counts towards the
most there may be, until one of that name is declared again.

## To a client

A `TextWindow` has `font_lock` beside `highlights`, because they differ: these may
overlap, and lie under the selections. A client that does not know the field ignores it.
`layout::rows` marks each row with them first, then selections, then highlights, and a
client lays the faces over one another in that order.

## Faces

`define-face` is `StyleChange::DefaultFace`: the core lays it under each theme's own faces,
and `set-face!` over them. The script runtime keeps the names of all faces that have been
given a look, so that `font-lock!` can refuse one that would show nothing.

## Testing

| Test | Checks |
|---|---|
| `vyne-core`, `fontlock` | Matches, groups, empty matches, refused rules, what is remembered of a procedure |
| `vyne-client`, `layout` | What is drawn over what |
| `vyne-script/tests/style.rs` | Declaring, replacing and removing rules; faces; errors |
| `vyne-script/tests/guides.rs` | The user page's examples run |
| `vyne-server`, the tests named for font lock | Views, lines sent in part, the bound on text looked through, procedures and one that never ends |
