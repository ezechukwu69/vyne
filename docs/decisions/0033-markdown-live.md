# 0033: Markdown is drawn as it reads while it is edited, by concealed ranges the server computes

Date: 2026-12-06. Status: accepted (the owner asked for Markdown drawn as Obsidian draws
it while editing, with tables, headings and lists, on 2026-12-06).

## Context

A Markdown buffer shows its marks: `#`, `**`, `` ` ``, `[text](url)`, `|` and `---`.
The owner asked that it read as it will render while it is still being edited, as
Obsidian's live preview does: headings at their sizes with the `#` hidden, bullets,
check boxes, emphasis and links with their marks hidden except on the line being
edited, block quotes and code blocks set apart, and tables in bordered columns.

The editor could already scale a face (`scale`, used by headings in the GUI) and
colour ranges (font lock, decorations). It had no way to hide text or draw other
text in place of a range: folding hides whole lines, and within-line notes (inlay
hints) are turned off when the window wraps or holds a fold, which prose always does.
Scheme reaches only the main Markdown tree, not the inline one, and decorations made
by beside hooks are dropped when typing moves the buffer on.

## Options

- **Scheme decorations from a hook**: in keeping with Scheme composing Rust, but
  Scheme cannot see the inline tree, each range needs its own key under a cap of
  5000, decorations lag a keystroke and are dropped while typing, and revealing the
  cursor's line needs a round trip on every move.
- **A separate rendered buffer** (the existing `markdown-preview`): not editing.
- **Concealed ranges computed in Rust per buffer version**, carried to clients in the
  window, revealed by the server on the lines being edited: one new display
  primitive, usable later by other modes (Org).

## Decision

Concealed ranges computed in Rust.

- **Primitive.** A conceal is a byte range of one line drawn as other text (possibly
  none) in a face. `TextWindow` carries `conceals`. The shared client layout applies
  them as it applies within-line notes, and maps rows back to buffer bytes, so
  cursors, clicks, selections and marks inside a concealed range land on its edges.
  Wrapping measures lines as they are drawn, with their conceals, so it works with
  wrapping on and with folds present.
- **Reveal.** The server leaves out the conceals of every line that holds a cursor or
  part of a selection, so marks show where the user edits. A table, and a fenced code
  block, is revealed whole when the cursor is anywhere in it, so its columns stay
  aligned.
- **Markdown.** `vyne-core` walks both trees, block and inline, by node kind (not by
  highlight captures), once per buffer version, cached, and yields conceals and faces:
  - headings: the `#` marks and their space hidden; faces `markdown-live-h1` to
    `markdown-live-h6` (scales 1.6, 1.4, 1.2, 1.1, 1.0, 1.0, bold);
  - list marks `-`, `*`, `+` drawn as `•`; ordered numbers kept; task boxes `[ ]` and
    `[x]` drawn as `☐` and `☒`;
  - emphasis, strong, strike-through and code-span delimiters hidden; links drawn as
    their text in the link face, with `[`, `](url)` hidden; autolinks kept;
  - block-quote marks drawn as `▎` in a muted face;
  - fenced code: the fence lines muted, every line of the block on a full-row
    background (`markdown-live-code-block`, added to the faces a row may fill);
  - tables: cells padded to their column's drawn width (after inline conceals), `|`
    drawn as `│`, the delimiter row as `├───┼───┤`, in a muted border face; the
    whole table is computed even when partly on screen.
- **Scheme** owns the setting `markdown-live` (default on in `markdown-mode`), the
  command `markdown-live-toggle`, and the faces in the theme. Buffers made by
  `markdown-preview` and help text are not in `markdown-mode` and are unaffected.
- **Terminal.** Conceals work the same; headings show bold and coloured instead of
  larger. Every glyph used is one cell wide.

No design canvas covers Markdown; the faces follow the theme's existing colours.

## Consequences

- A new display primitive that any mode can use later; Org's emphasis and links are
  the obvious next user.
- Vertical motion keeps buffer columns, so moving across a line with hidden marks can
  land a column or two off what is drawn.
- The cursor's line jumps between drawn and raw as the cursor enters and leaves it,
  as in Obsidian.

## Notes from building

- The decision held. Details it left open: a task item's `-` is hidden whole, so it reads
  `☐ a` and not `• ☐ a`; the marks of a block quote's later lines (the parser's
  `block_continuation`) are drawn as `▎` too; strike-through's marks are the same
  `emphasis_delimiter` nodes as emphasis's; images, reference links and setext headings
  are left as written.
- Glyphs: `•` and `▎` are East Asian ambiguous and `☐` and `☒` are neutral, so every one is
  one cell wide in `unicode-width`'s default (non-CJK) tables, which is what the layout and
  wrapping count by; none was changed.
- Wrapping: a `Span` in `wrap.rs` can say its bytes are drawn as so many columns
  (`shown`), counted at its first byte, and rows are parted by those. The server computes
  spans for any window of a buffer with live Markdown, whether or not its client draws scaled
  faces, and leaves the lines the window's selections touch as written, as the client draws
  them, so a line is parted one way while the cursor is on it and another when it is not.
- The conceals reach every client, with no capability: one that does not know them draws
  the marks and the faces.
- A table's cells are padded by drawing the blanks about each cell and its pipes in their
  place; where a cell has no blank beside a pipe (`|a|b|`), the padding is drawn with the pipe.
  Alignment colons of the delimiter row are not drawn.
- A text over 2 MiB is drawn as written.
