# Going to a line

`goto-line` on `M-g g` and `M-g M-g`. For how it looks to a user, see
[going to a line](../site/goto-line.md).

## Who does what

| Part | Does |
|---|---|
| Scheme (`commands.scm`) | Asks, reads the number, moves the cursor and sets the mark |
| Core (`prompt.rs`) | The [prompt for any text](prompts.md#asking) |
| Core (`editor.rs`) | Brings the window to the cursor, as after any command |

The command runs twice, as [prompting commands do](prompts.md#asking). The answer is
trimmed and read with `string->number`; only exact whole numbers are taken, of any size.
Anything else says so and asks again. Line `n` is `(line-start cx (- n 1))`, a number below
2 is position 0 and one past `line-count` is the end of the text.

The line is counted in the text as it is when the answer is given. Changes made by others
while the command runs move the destination with the text.

A numeric argument is the line, with no question; a bare `C-u` asks as usual. Without an
active mark, the mark is set at the primary cursor's old place with `push-mark!`, so the
marks before it are kept. With one, the
primary selection keeps its anchor. Either way one selection remains.

## Differences from Emacs

Compared with the source of Emacs 32.0.50.

- No default taken from a number at the cursor, and no history of answers.
- A bare `C-u` does not go to a line in another buffer.
- No narrowing, so no relative lines.
- No `Mark set` message.
- The window moves as little as needed; the line is not centred.

## Testing

`vyne-script/tests/goto_write.rs` (the command, ends, bad answers, arguments, the marks
kept, selections, the window, a second session), `vyne-core/tests/prompt.rs` (the prompt for text) and
`vyne-cli/tests/cli.rs`.
