# Font lock

How text is shown in faces by patterns that scripts declare. For use, see [colouring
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

A rule is data: Scheme declares it once (`Event::DeclareLocks`), with the pattern already
compiled, and the server matches it as it makes a view, over the lines the view holds
(decision [0009](../decisions/0009-features-in-scheme.md)). Matching itself is work the
core's thread does for every view, and nothing is kept between views. It is bounded by
what is looked through and found, not by time:

| Bound | Is |
|---|---|
| A compiled pattern | 1 MB |
| Text looked through in a view | 2 MB, counted once for each rule and line |
| Stretches in a view | `view::LOCKED` |

Both view bounds are shared among the windows and taken in the order of the rules. One
search of the `regex` crate takes time in proportion to the text, but finding every match
of some patterns in a line can take that time over for each match. The cost has not been
measured as part of key latency.

## To a client

A `TextWindow` has `font_lock` beside `highlights`, because they differ: these may
overlap, and lie under the selections. A client that does not know the field ignores it.
`layout::rows` marks each row with them first, then selections, then highlights, and a
client lays the faces over one another in that order.

## Faces

`define-face` is `StyleChange::DefaultFace`: the core lays it under each theme's own faces,
and `set-face!` over them. The script runtime keeps the names of all faces that have been
given a look, so that `font-lock!` can refuse one that would show nothing.

## Not yet

Rules that are Scheme procedures, given a stretch of text, which the plan asks for. They
must run beside typing, as [sources of candidates](prompts.md) do, and be stopped and
reported when slow or failing.

## Testing

| Test | Checks |
|---|---|
| `vyne-core`, `fontlock` | Matches, groups, empty matches, refused rules |
| `vyne-client`, `layout` | What is drawn over what |
| `vyne-script/tests/style.rs` | Declaring, replacing and removing rules; faces; errors |
| `vyne-script/tests/guides.rs` | The user page's examples run |
| `vyne-server`, the tests named for font lock | Views, lines sent in part, the bound on text looked through |
