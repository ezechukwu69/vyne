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

`M-x` does not list Vyne's internal commands, whose names begin with `%`. While
[Evil](evil.md) is off, its commands come after the others.

## Choosing

Type to narrow the list. Words separated by spaces may come in any order: `buf sw` finds
`switch-to-buffer`. A word typed without capitals matches capitals too. The count shows
which match is selected and how many there are. If nothing matches, `RET` says so.

When a file prompt's input ends in `/`, nothing is selected: `RET` opens that directory
itself, as a [listing](dired.md) or in the [explorer](explorer.md), and the count starts
with 0. Type the start of a name, or press `C-n`, to select what is in it.

| Key | Does |
|---|---|
| `C-n` or down, `C-p` or up | Select the next or previous candidate |
| `RET` | Choose the selected candidate, or take the input if none is selected |
| `TAB` | Copy the selected candidate into the input |
| `M-RET` | Use the input as typed |
| `M-p`, `M-n` | Recall earlier answers to the same command, and return |
| `C-g` | Close the prompt and do nothing |
| `C-c C-s` | [Match in another way](#ways-of-matching) |
| `C-c C-o` | [List recently used choices first](#recently-used-first), or stop |
| `C-c C-e` | Close the prompt and list the matches in the buffer `*candidates*` |

The usual editing keys work in the input.

`M-p` replaces the input with the last answer you gave the same command, and again with the
one before. `M-n` goes the other way, back to what you had typed. Up to 100 answers are
kept for each command, shared by every window, until the server stops or, if you ask for
it, [from one run to the next](#saved-history). A command that [asks for several
arguments](scheme.md#commands-that-ask-for-their-arguments) keeps them in one list.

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
(set-setting! 'matching-style 'flex)
```

A command can choose the style of the prompt it asks with `set-matching-style!`.

### A way of matching of your own

Write one in Scheme with `define-matching-style`. Its procedure takes what you typed and
the texts of the candidates, and returns those that match, the best first. Here a
candidate matches if it ends with what you typed:

```scheme
(define-matching-style 'ending
  (lambda (typed candidates)
    (filter (lambda (candidate) (ends-with? candidate typed)) candidates)))

(set-setting! 'matching-style 'ending)
```

It then works as the ways above do, in `M-x` too: the setting takes its name, as does
`set-matching-style!`, and `C-c C-s` comes to it after `flex`. Define a style before the
line that chooses it. For a file prompt, what you typed is what follows the last `/`.

It differs from them in running beside typing, as a [task](tasks.md) does, so typing
never waits for it:

- Until it has answered for what you typed, the earlier matches stay, and `RET` says that
  it is still looking. `M-RET` takes what you typed.
- It is given 2 seconds. If it takes longer, signals an error, or returns anything but
  candidates it was given, each once, the prompt says so and goes on matching by `words`.
- It shares the three threads of tasks, so three long tasks hold it up.

## Colours in a list

Each row begins with a mark for its kind: a command, a file, a folder, a buffer, a
function, a branch and so on. In a path the directory is dimmer than the name. Line and
column numbers have a colour of their own, a line of code is coloured as it is in its
file, and a note that begins with `●` or a Git state has that in its colour. The letters
that match what you typed are bold, in the accent colour.

A theme's colour that would be hard to read on a row is drawn closer to the plain text
colour.

## Narrowing to a kind

In a list with headings, type a heading's first letter and a space to keep only what is
under it. What you type next is matched among those. In `M-g i`, which narrows by the kind
of symbol whether or not it shows headings, `f ` leaves the functions and `f par` the
functions that match `par`. In `C-x b` with [workspaces](workspaces.md), `o ` leaves the
other buffers.

- Upper and lower case count as the same here.
- Kinds that begin with the same letter, such as `struct` and `static`, stay together.
- If no heading begins with the letter, it is matched as usual.
- Delete the space to see everything again.
- A list [found as you type](#candidates-found-as-you-type) is left to whatever finds it.

A command of your own gets this by giving candidates a heading, or, as the eighth part of
a candidate, a word to narrow by.

## Recently used first

A prompt can list what you chose before ahead of everything else: the commands you ran in
`M-x`, the buffers you went to in `C-x b`, the files you opened, the settings you looked up
with `C-h v`, and the choices of any command that asks you to pick one.
Press `C-c C-o` in a prompt to turn this on or off for that prompt. To have it in every
prompt, run `M-x history-order-mode`, or put this in your [init
file](configuration.md#the-init-file):

```scheme
(set-setting! 'history-order #t)
```

- The latest choice comes first, then the one before, then the rest in their usual order.
- Questions that would delete, rename, write over or throw away something always list
  `no` first, so that `RET` alone changes nothing.
- Only what matches your input is listed. A candidate that is exactly what you typed stays
  at the top.
- Each command remembers its own choices, up to 100, shared by every window.
- In a file prompt, a directory counts as used when you opened something below it.
- Choices are remembered until the server stops, which by default is when you close the
  last window, unless you [save them](#saved-history).

`M-x` lists the commands you ran lately first even with this off.

## Saved history

Vyne forgets your answers when the server stops. To have `M-p`, recently used first and
`M-x` remember them the next time you run it, put this in your [init
file](configuration.md#the-init-file):

```scheme
(set-setting! 'save-history #t)
```

The history is saved in `~/.local/state/vyne/history/answers`, apart from your
configuration, in a file only you can read. Set `VYNE_STATE_DIR` or `XDG_STATE_HOME`
before starting the server to keep it elsewhere.

- Everything you answer a prompt with is saved: file paths, buffer and command names, and
  text you type, Scheme you evaluate from a prompt included. Strings you search for are
  not.
- It is written every few seconds while something is new, and as the server stops.
- Turning the setting off stops writing but leaves the file. `M-x forget-history` forgets
  every answer and removes it.
- If the file cannot be read, you are told, and it is left as it is.

## Acting on a candidate

A command bound in the `minibuffer` keymap can do something else with the selected
candidate than answer with it. This shows the selected buffer in another window, from
`C-x b`, with `C-c o`:

```scheme
(define-command 'candidate-other-window 'prompts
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
(bind-key-in 'minibuffer "C-c o" 'candidate-other-window)
```

Leave out `close-prompt!` to keep the prompt open and go on choosing.

## Changing what the keys do

Each key above runs a command, which can be [defined again in Scheme](scheme.md). A
command run in a prompt works on the input, and can also read the candidates, select one
and answer. With this, `TAB` answers at once when only one candidate is left:

```scheme
(define-command 'minibuffer-insert-candidate 'prompts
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
| `(prompt-for-file? cx)` | Whether the prompt asks for a file |
| `(select-candidate! cx n)` | Select one of them |
| `(accept-candidate! cx)` | Do what `RET` does |
| `(accept-input! cx)` | Do what `M-RET` does |
| `(close-prompt! cx)` | Close the prompt without answering |
| `(matching-style cx)` | How the input is matched, or `#f` |
| `(set-matching-style! cx style)` | Match in another way |
| `(history-order cx)` | Whether recently used choices are first |
| `(set-history-order! cx on)` | List them first, or not |

Selecting, answering, closing, matching and ordering happen after the command ends, and after its changes to the input. If a
change to the input leaves the candidate you selected out of the list, you are told, and
`accept-candidate!` then does nothing. See the [reference](reference/prompts.md).

A key you change this way runs Scheme, so it can take longer, and it waits while anyone's
command is running. `C-g` gives up on it. Matching itself is not Scheme: you choose one of
the styles above. To match in a way of your own, give the prompt a source.

## Candidates found as you type

In place of a list, `prompt!` takes a **source**: a procedure that is given what has been
typed and returns the candidates. This command counts out as many lines as the number you
type:

```scheme
(define (numbered n)
  (if (= n 0)
      (list)
      (append (numbered (- n 1)) (list (string-append "line " (number->string n))))))

(define-command 'pick-line 'user "Choose among numbered lines." "M-x pick-line RET"
  (lambda (cx)
    (prompt! cx "How many: " "picked-line"
             (lambda (input)
               (define n (string->number input))
               (if (and n (int? n) (< 0 n 100)) (numbered n) (list))))))

(define-command 'picked-line 'user "Say which line was chosen."
  "M-x pick-line RET 3 RET"
  (lambda (cx) (message! cx (prompt-answer cx))))
```

What a source returns is shown as it is, in its order: the ways of matching do not apply.
One of its candidates must be chosen.

A source runs beside commands, as a [task](tasks.md) does, so typing never waits for it.
It is asked again once it has answered and what you typed has changed, so a slow one
misses what you typed in between and catches up. Meanwhile the earlier candidates stay,
the count reads `reading…`, and `RET` says that it is still looking.

A source has no command context: what it needs, the command that asks reads first. `C-g`
closes the prompt and stops it. Sources share the three threads that run tasks and go to
the front of the queue, so three long tasks hold them up. A source that fails is said so
in the message area, and offers nothing.

## With the pointer

In the [window](gui.md), clicking a choice chooses it, as moving to it and pressing `RET`
would. Clicking a directory goes into it.

## Files

`C-x C-f` starts in the directory of the file you are looking at; in a buffer with no
file, in the workspace's directory or else the one you started Vyne in. Choosing a
directory goes into it. Right after a `/`, `DEL` (Backspace) removes the whole directory
name before it, which goes up one; anywhere else it deletes one character, so a name you
are typing can be corrected. This is so in every prompt for a file. Type a dot to see
hidden files.
Beside each file is its size and how long ago it was changed, and beside a directory the
latter.

Type `~` to start from your home directory: it replaces everything in the prompt with
that directory's full path, wherever the cursor is. You can go on with `/` as usual, since a
`/` typed right after the home directory is not doubled. `C-/` takes it back, along with
any typing just before it.

A `/` typed right after a `/` starts again from the root, so a whole path can be typed or
pasted without clearing the prompt first. (Right after the home directory, only a pasted
path does so.)

Both work in `C-x C-w` too. Pasted text goes home only if it is `~` or begins with `~/`;
`~name`, for another user's directory, is not understood.

To type a `~` itself, as in the name `notes~`, press `M-1` and then `~`. Existing files with
such names can also be chosen from the list.

To create a file, type its name and press `RET`. If the name is part of an existing one,
which is then selected, press `M-RET`. Apart from `~`, paths must be written in full:
variables such as `$HOME` are not expanded.
