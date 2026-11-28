# Prompts

**Vyne has no window yet.** Prompts can be tried through the
[command-line client](running.md), which prints them below the window.

Some commands ask for something at the bottom of the window, most with a list to choose from:

| Press | To |
|---|---|
| `M-x` | Run any command by name |
| `C-x b` | Show another buffer |
| `C-x C-f` | Open a file, or begin a new one |
| `C-x k`, `C-x s` | [Kill a buffer, or save several](buffers.md) |
| `C-x C-w` | [Write the buffer to another file](write-file.md) |
| `M-g g` | [Go to a line](goto-line.md) |

`M-g g` has no list: type the answer and press `RET`. The command-line client counts its
matches as `[0/0]`.

## Choosing

Type to narrow the list. Words separated by spaces may come in any order: `buf sw` finds
`switch-to-buffer`. A word typed without capitals matches capitals too. The count shows
which match is selected and how many there are.

| Key | Does |
|---|---|
| `C-n` or down, `C-p` or up | Select the next or previous candidate |
| `RET` | Choose the selected candidate |
| `TAB` | Copy the selected candidate into the input |
| `M-RET` | Use the input as typed |
| `C-g` | Close the prompt and do nothing |

The usual editing keys work in the input.

## Files

`C-x C-f` starts in the directory of the file you are looking at, or in `/`. Choosing a
directory goes into it; delete back past its `/` to go up. Type a dot to see hidden files.

To create a file, type its name and press `RET`. If the name is part of an existing one,
which is then selected, press `M-RET`. Paths must be written in full: `~` is not expanded.
