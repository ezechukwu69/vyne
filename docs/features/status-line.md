# Status line

How the status line works inside Vyne. What it does for the user is in
[the user page](../site/status-line.md).

## Where things are

| Part | Holds |
|---|---|
| `vyne-script/src/status.scm` | `define-status-segment!` and the segments Vyne declares, each of one style or both (`%segment-only!`) |
| `vyne-core/src/status.rs` | The segments declared, in order |
| `vyne-core` `OpenBuffer` | The text each segment was last given for a buffer, and its spans |
| `vyne-server/src/view.rs` | The segments sent with each window, those of the other style left out; `badge`, `context`, `encoding` and `progress` |
| `vyne-client/src/status.rs` | What the client writes itself, and fitting to the width |
| `vyne-client/src/look.rs` | `Palette::segment`: the colours of a segment, for both clients |
| `vyne-gui/src/app/panels.rs` | Drawing |

## Values

A segment's procedure runs as an entry of `status-hook`, one of the hooks that run beside
typing ([decision 0013](../decisions/0013-hooks.md)). It ends in `Action::SetSegment`,
the one action such a run may ask for; a command may ask for it too. The core keeps the
text by buffer and name, so building a view runs no script. Declaring or removing a
segment forgets what was kept under its name.

The hook is owed to a session when it starts, when its buffer changes, when it pauses
after doing something, when a task of its own ends, when segments are declared and when
a language server reports on its buffer. It is
a hook of its own, not an entry of `idle-hook`, so that a stuck segment turns off only
the status line's procedures.

`state` has no procedure: while nothing sets it, the server writes it from the
`editing-state` setting, which Evil gives the mode of each of its states, so that it is
right in every window as soon as the mode is. The server leaves a mode out of the
window's modes when its name is what `state` reads.

Only the buffer a session is on is worked out. Another window keeps what was said when
its buffer was last current.

## Styles and placement

`status-line-style` and `status-line-position` are style settings, sent to clients with the
rest. The server alone chooses the segments by style, so both clients follow. The client
draws the nano bar (flush badge, one column between the left segments, no labels, columns
from zero) and places the line: a window keeps its one status row, above its text or under
it, so the server's row counts are the same either way.

## Protocol

`TextWindow.status` is a list of `Segment { name, text, spans, right, priority }`, left out when
empty. `spans` is `text` cut where its face changes, and is left out where it does not, so
that a client that knows nothing of it still has the words. `progress` is the same in
every window: the first of the pieces of work a language server says it is doing. `buffer`, `position` and `modes` are sent with no text, and the client writes them
from the window, so that they are right with every key. A client sent no segments shows
those three. Segments that read nothing are not sent.

## Colours

`Palette::segment` cuts a segment into pieces with a look each. Over the colour of the line
it lays what the design gives the editing state, the face `status-NAME`, for the state
`status-state-WORD`, and the face of the span. No theme has to name any of these: the
defaults are the roles every theme has. The line of a window without the keyboard gets none.

## Fitting

`status::segments` in `vyne-client` takes the window's width in columns, which
`Frontend::frame` shares out along splits. While the segments and two columns between
each are wider than that, the one of the highest priority number (the later of equals)
is cut to what fits, or dropped if fewer than four characters would be left. The width
is an estimate: characters are counted, not measured, and the graphical client clips
what still does not fit.
