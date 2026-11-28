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

## Changing what the keys do

Each key above runs a command, which can be [defined again in Scheme](scheme.md). A
command run in a prompt works on the input, and can also read the candidates, select one
and answer. With this, `TAB` answers at once when only one candidate is left:

```scheme
(define-command "minibuffer-insert-candidate" "prompts"
  "Answer with the only candidate left, or else copy the selected one into the input."
  "C-x b TAB C-g"
  (lambda (cx)
    (define candidates (prompt-candidates cx))
    (define selected (prompt-selected cx))
    (cond
      [(not selected) (message! cx "No match")]
      [(null? (cdr candidates)) (accept-candidate! cx)]
      [else
       (let* ([chosen (list-ref candidates selected)]
              [end (text-size cx chosen)])
         (replace! cx 0 (buffer-size cx) chosen)
         (select! cx (list (list end end)) 0))])))
```

| Function | Does |
|---|---|
| `(prompt-candidates cx)` | The candidates that match, best first, each as the answer it would give (with its directory, for a file); `#f` outside a prompt |
| `(prompt-selected cx)` | Which of them is selected, counting from zero, or `#f` |
| `(select-candidate! cx n)` | Select one of them |
| `(accept-candidate! cx)` | Do what `RET` does |
| `(accept-input! cx)` | Do what `M-RET` does |

The last three happen after the command ends, and after its changes to the input. If a
change to the input leaves the candidate you selected out of the list, you are told, and
`accept-candidate!` then does nothing. See the [reference](reference/prompts.md).

A key you change this way runs Scheme, so it can take longer, and it waits while anyone's
command is running. `C-g` gives up on it. How candidates are matched cannot be changed
yet.

## Files

`C-x C-f` starts in the directory of the file you are looking at, or in `/`. Choosing a
directory goes into it; delete back past its `/` to go up. Type a dot to see hidden files.

To create a file, type its name and press `RET`. If the name is part of an existing one,
which is then selected, press `M-RET`. Paths must be written in full: `~` is not expanded.
