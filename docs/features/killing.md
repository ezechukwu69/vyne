# The mark, the kill ring, words and pages

For how they look to a user, see [killing and yanking](../site/killing.md).

## Who does what

| Part | Does |
|---|---|
| Scheme (`commands.scm`) | What the region is, what each command removes, joining, yanking, cycling |
| Core (`editor.rs`, `kill.rs`, `commands.rs`) | Holds the marks and each session's kill ring; moving by word and page |

State is plain data in the core ([decision 0010](../decisions/0010-state-between-keys.md)),
held in typed fields and not in the named values that decision proposes. Moving by word and
page and inserting a tab are Rust helpers, since they are key presses
([decision 0009](../decisions/0009-features-in-scheme.md)). Everything that touches the
kill ring is Scheme, and so waits for any Scheme command already running.

## The mark

`Window::mark` is a view of the session's own whose cursors are the marks: one for each
cursor that set them. A buffer keeps a view's selection, so each buffer has its own marks,
which move with everyone's edits. The buffer learns of the view with the first mark.

`Window::mark_active` says that moving selects from the mark: a motion then keeps each
range's anchor and moves its head. It ends when the session changes the text, undoes,
switches buffers or quits. Others' edits do not end it. A command that finishes after its
window has turned to another buffer says nothing about selecting there.

A script reads marks with `mark` and sets them with `set-mark!`, in the text after its
edits. They go with the transaction (`Transaction::mark`), so they are checked and moved
past others' changes like the selection. Undo does not restore them.

`Window::rings` keeps earlier marks, up to `MARKS` (16) for each window and buffer, as
further views, so that they move with edits too. `push-mark!`, the end of a search, and
`M-<` and `M->` keep the mark they replace; `set-mark!` does not, which is what
`yank-pop`, `exchange-point-and-mark` and quitting want. `C-u C-SPC` (`pop-mark!`) puts
the cursor at the mark and takes the latest kept one as the mark, the one left becoming
the oldest, so that repeating it goes round. The views are detached when the session ends.

## The kill ring

`Session::kills` (`KillRing`) keeps at most `KILLS` entries and `KILL_BYTES` bytes, always the
newest whole. An entry is one string for each cursor that killed, as the buffer held it;
`kill-ring-ref` gives them with the line endings of the buffer asking, one for each selection
of the command, or all of them joined if the counts differ.

Commands change the ring only through actions (`kill!`, `copy!`), which are applied after
the command's edits. A command that does nothing, because the text changed under it or the
buffer is read-only, leaves the ring alone.

## What the command before did

`Session::last` is taken by each command as it starts and given to scripts. `kill!` and
`yanked!` set it. So consecutive kills join, and `yank-pop` knows what was yanked. A key
bound to nothing and quitting a prompt clear it. `yank-pop` replaces the text between the
mark and the cursor only if it still is what was yanked.

## Words and pages

A word is a run of grapheme clusters starting with a letter or digit
(`Text::next_word_end`, `Text::prev_word_start`). A page is the window's height less two
lines. With the last line already in view, scrolling down says so and moves nothing. The cursors move only as far as keeps the primary one in view, all by the same
number of lines.

## Rectangles, registers and macros

`rectangles.scm` works in columns counted in characters: `%region-rectangle` finds the
corners and each line's part, `%change-rectangle!` replaces those parts, and `%put-block!`
inserts one. Evil's visual block uses the same column functions and `%put-block!`.

`registers.scm` holds `%registers` (name to a text, a list of what each cursor took, or a
place), `%macros` (name to keys) and the recording under way. Evil keeps its registers and
macros there too, so each set of keys sees the other's. A place is a marker of its buffer,
with the file and line to fall back on once the buffer is closed.

A macro is the keys typed between two counts (`key-count`, `keys-since`), without those
that ended it, fed back with `feed-keys!`. `run-after-keys!` queues a command behind the
keys fed, and that command's `offer-key!` gives `e` to `call-last-kbd-macro` if it is the
next key; any other key, a click or a paste ends the offer and does what it always does.

## Limits

- One kill ring per session. Another session of the same user does not see it, except
  through the [system clipboard](clipboard.md).
- No global mark ring across buffers and no syntax-aware words.
- Columns of a rectangle count characters, not cells. Registers are not kept between runs.
  [Arguments](arguments.md) count lines and words killed; `C-y` takes none.
- The command-line client does not show selections, so the region cannot be seen there.
- `yank-pop` works with one cursor.
- Typing with a selection replaces it, as before.
- In a file that mixes line endings, a carriage return counts as part of its line, so
  `C-k` takes it and leaves the line feed.
- Yanked into a prompt, line breaks become spaces.
- A word motion looks at every character it crosses, on the thread that serves every
  session: about 90 ms forward and 175 ms back across 2 MiB with no letter or digit in it
  (release build, one machine). It grows with the distance, not faster.

Walks over many grapheme clusters go through `Text::boundaries_after` and
`boundary_preceding`. Asking for one boundary after another instead takes time that grows
with the square of a run of flag characters (0.7 s for 128 KiB), and keeping one cursor of
`unicode-segmentation` 1.13.3 for the walk gives wrong boundaries where two pieces of the
rope meet inside such a run.

## Testing

| Test | Checks |
|---|---|
| `vyne-core/src/kill.rs`, `text.rs` | The ring's rules and limits; word boundaries |
| `vyne-core/tests/kill.rs` | Marks, motions while selecting, paging, what commands are told and may ask |
| `vyne-script/tests/killing.rs` | The commands as bound to keys, with several cursors, two users, mixed line endings and prompts |
| `vyne-cli/tests/cli.rs` | Killing and yanking through the command-line client |
