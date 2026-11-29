# 0017: The server wraps long lines

Date: 2026-11-29. Status: accepted.

## Decision

- **The server parts lines into rows,** because it decides what a window starts with and
  keeps the cursor in view. A client that wrapped by itself would show fewer lines than
  the server thinks, and the cursor could be out of sight.
- **A client says how many columns each window has room for.** It alone knows its font and
  gutter. Until it does, and for a client that never does, lines are not wrapped.
- **Widths are counted as characters in cells:** tabs to stops of eight, East Asian wide
  characters and emoji two. A row ends after a blank where it can.
- **Off unless asked for,** with the `wrap` setting, which can differ by mode or buffer.

## Consequences

- Where the client draws a character wider than counted, a row runs past the edge, and
  the window moves sideways when the cursor is there.
- Moving between lines still moves by lines. Moving by rows would be a command of its own.
- Two sessions showing one buffer at different widths wrap it differently, which is why
  rows are worked out per window and not kept with the buffer.
