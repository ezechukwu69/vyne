# 0016: Font lock rules that are procedures

Date: 2026-11-29. Status: accepted.

## Decision

- **A procedure takes the text of one line** and returns stretches of it. Patterns are
  matched in one line at a time too, and a line's text is enough to tell whether an
  answer still holds.
- **It is asked beside typing, as a [task](0011-tasks.md),** with the time limit hooks
  have. A view is made at once with what has been answered, and again when more is.
- **Answers are remembered by the line's text,** so that scrolling and edits elsewhere
  ask nothing.
- **One that fails three times in a row loses its rule,** and every session is told, so
  that a broken one does not run for as long as its buffer is shown.

## Consequences

- A line that is edited loses the procedure's colouring until it has answered.
- A procedure cannot colour by what other lines say, such as a comment over several
  lines. That is for the syntax trees of a later milestone.
- A procedure whose answer depends on anything but the line is not asked again until its
  rule is declared again.
- A long command or three long tasks delay the colouring, not typing.
