# Prompts

Prompts can be tried in the [window](gui.md) or through the
[command-line client](running.md), which prints them below the text.

Some commands ask for something at the bottom of the window, most with a list to choose from:

| Press | To |
|---|---|
| `M-x` | Run any command by name, each shown with its key, category and description, those you ran lately first |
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
| `M-p`, `M-n` | Recall earlier answers to the same command, and return |
| `C-g` | Close the prompt and do nothing |
| `C-c C-s` | [Match in another way](#ways-of-matching) |
| `C-c C-e` | Close the prompt and list the matches in the buffer `*candidates*` |

The usual editing keys work in the input.

`M-p` replaces the input with the last answer you gave the same command, and again with the
one before. `M-n` goes the other way, back to what you had typed. Answers are kept until
the server stops, up to 100 for each command, and are shared by every window. A command
that [asks for several arguments](scheme.md#commands-that-ask-for-their-arguments) keeps
them in one list.

## Ways of matching

`C-c C-s` goes through them for the prompt that is open:

| Style | `sb` or the like finds candidates that |
|---|---|
| `words` | hold every word you typed, in any order |
| `prefix` | begin with what you typed |
| `substring` | hold what you typed, spaces and all |
| `regexp` | have a match of the regular expression you typed; one half typed finds nothing |
| `flex` | have your characters in order, with any between: `sb` finds `save-buffer`; the closest come first |

In every style, typing without capitals matches capitals too, and a candidate that is
exactly what you typed comes first. A regular expression too large to compile quickly
finds nothing.

To use another style everywhere, put this in your [init
file](configuration.md#the-init-file):

```scheme
(set-setting! "matching-style" "flex")
```

A command can choose the style of the prompt it asks with `set-matching-style!`.

## Acting on a candidate

A command bound in the `minibuffer` keymap can do something else with the selected
candidate than answer with it. This shows the selected buffer in another window, from
`C-x b`, with `C-c o`:

```scheme
(define-command "candidate-other-window" "prompts"
  "Show the selected buffer in another window."
  "C-x b C-c o"
  (lambda (cx)
    (define selected (prompt-selected cx))
    (cond
      [(and selected (equal? (prompt-command cx) "switch-to-buffer"))
       (define name (list-ref (prompt-candidates cx) selected))
       (close-prompt! cx)
       (use-other-window! cx)
       (display-buffer cx name)]
      [else (message! cx "No buffer selected")])))
(bind-key-in "minibuffer" "C-c o" "candidate-other-window")
```

Leave out `close-prompt!` to keep the prompt open and go on choosing.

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
| `(close-prompt! cx)` | Close the prompt without answering |
| `(matching-style cx)` | How the input is matched, or `#f` |
| `(set-matching-style! cx style)` | Match in another way |

Selecting, answering, closing and matching happen after the command ends, and after its changes to the input. If a
change to the input leaves the candidate you selected out of the list, you are told, and
`accept-candidate!` then does nothing. See the [reference](reference/prompts.md).

A key you change this way runs Scheme, so it can take longer, and it waits while anyone's
command is running. `C-g` gives up on it. Matching itself is not Scheme: you choose one of
the styles above, and cannot write another. Nor can the candidates change as you type,
other than the files of a file prompt.

## With the pointer

In the [window](gui.md), clicking a choice chooses it, as moving to it and pressing `RET`
would. Clicking a directory goes into it.

## Files

`C-x C-f` starts in the directory of the file you are looking at, or in `/`. Choosing a
directory goes into it; delete back past its `/` to go up. Type a dot to see hidden files.
Beside each file is its size and how long ago it was changed, and beside a directory the
latter.

Type `~` to start from your home directory: it replaces everything in the prompt with
that directory's full path, wherever the cursor is. You can go on with `/` as usual, since a
`/` typed right after the home directory is not doubled. `C-/` takes it back, along with
any typing just before it.
This works in `C-x C-w` too. Pasted text goes home only if it is `~` or begins with `~/`;
`~name`, for another user's directory, is not understood.

To type a `~` itself, as in the name `notes~`, press `M-1` and then `~`. Existing files with
such names can also be chosen from the list.

To create a file, type its name and press `RET`. If the name is part of an existing one,
which is then selected, press `M-RET`. Apart from `~`, paths must be written in full:
variables such as `$HOME` are not expanded.
