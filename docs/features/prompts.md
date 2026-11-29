# Prompts (the minibuffer)

A prompt asks one session for text, usually with candidates to choose among. `M-x`,
`C-x b` and `C-x C-f` are prompts, and so are [`goto-line`](goto-line.md)'s question and
those of [`write-file`](write-file.md). For how they look to a user, see
[prompts](../site/prompts.md). The plan's full completion interface (section 1.4) comes in
M2; this is the part M1 needs.

## Who does what

| Part | Does |
|---|---|
| Scheme (`commands.scm`) | The commands that ask, what they offer, what they do with the answer, and the keys |
| Core (`prompt.rs`, `editor.rs`) | Holds the prompt, edits its input, matches and selects candidates, asks for directory listings |
| Server (`files.rs`) | Lists directories, on the threads that read files |
| Client | Draws the `prompt` field of the view |

State is in the core by [decision 0010](../decisions/0010-state-between-keys.md). Matching
and selecting are in Rust because they follow every key
([decision 0009](../decisions/0009-features-in-scheme.md)).

## Asking

A command asks by running twice. Without an answer it opens a prompt that names a command,
usually itself; accepting runs that command with the answer in the call.

```scheme
(define-command "switch-to-buffer" "buffers" "Show a buffer chosen by name." "C-x b RET"
  (lambda (cx)
    (define chosen (prompt-answer cx))
    (if chosen
        (display-buffer cx chosen)
        (prompt! cx "Switch to buffer: " "switch-to-buffer" (buffer-names cx)))))
```

`prompt!`, `prompt-file!` and `prompt-text!` are actions, applied after the command returns.
The core keeps the command's name, never a Scheme value. `prompt-text!` offers no
candidates and takes any input, including none. `prompt-with-data!` also keeps a list of
strings in the prompt, which `command-data` gives the command run with the answer: what the
question was about, as in [killing a buffer](buffers.md) and
[writing to another file](write-file.md).

## The prompt

`Session::prompt` holds a label, the command to run and its argument, an input and
candidates. The input is
an `OpenBuffer` with a window of its own, kept outside `Editor::buffers`:

- While it is open the session's commands run on it, so typing, movement, deletion and undo
  are the ordinary ones. Scripts run in it too; `buffer-name` is then ` *minibuffer*`.
- Its changes are not reported as effects, it is not listed, saved or copied for recovery,
  and other sessions cannot see it.
- Entered text has its line breaks made spaces. A script may still insert one, and the
  directory a file prompt begins in may have one in its name.
- A second prompt is refused.

`Event::Open` still shows a file in the window while a prompt is open.

## Keys

The keymap named `minibuffer` is looked up first while a prompt is open, then the global one
(`bind-key-in`). `C-g` is handled by the core before any keymap: it stops a running command
first, and otherwise closes the prompt without running anything.

The `minibuffer-*` commands are Rust helpers. They leave a request (`Then`) that the editor
carries out after the command, since it needs the whole editor. Accepting:

| Selected | Result |
|---|---|
| A candidate | It is the answer. In a file prompt, the directory it names is put before it, and a directory becomes the input instead of the answer |
| None, in a file prompt or a prompt for text | The input is the answer |
| None, otherwise | The input if it is a candidate, else `No match` |

`minibuffer-accept-input` skips the selected candidate. The answer's command runs after the
prompt is gone, on the buffer the window shows, and may ask again.

## From Scheme

A command run in a prompt, such as a `minibuffer-*` command that `define-command` has
replaced, can read the candidates and answer. The built-in commands stay Rust helpers, so
their keys wait for no script. A replaced one is a script like any other: its session
waits for it, behind whatever script is running, and `C-g` gives up on it.

| Function | Gives or asks for |
|---|---|
| `prompt-candidates` | The matching candidates, best first, each as the string accepting it would answer with; an empty list if none match; `#f` outside a prompt |
| `prompt-selected` | The selected one's index in that list, or `#f` |
| `select-candidate!` | `Action::SelectCandidate` |
| `accept-candidate!`, `accept-input!` | `Action::Accept`, which the core carries out as `Then::Accept`, the code the helpers use |

`ScriptCall::prompt` holds a `PromptSnapshot`, only for a command run in a prompt. It
shares the candidates with the prompt and copies the places of those matching; the strings
are made when Scheme asks for them. Candidates are matched again before it is taken, since
an earlier input of the same event may have changed the input.

The core carries out what the command asked once the command has returned, in this order:

1. Its edits, selections and marks, then its messages and other requests, such as `undo!`,
   `save!`, those about buffers, `open-file!`, `prompt!` and `write-file!`.
2. `select-candidate!`, among the candidates matching the input as it now is.
3. `accept-candidate!` or `accept-input!`, which also runs the command given the answer.
4. `run-command!`. If the command given the answer is a script, this waits for it, ahead of
   anything typed meanwhile. It keeps the first command's argument.

| Case | What happens |
|---|---|
| Not run in a prompt | The readers give `#f`. The other three are Scheme errors, so the command does nothing |
| An index that is negative or past the list | A Scheme error, so the command does nothing |
| The candidate chosen is no longer among those matching | A message names it. `accept-candidate!` is dropped, so that nothing else is answered with; `accept-input!` goes ahead |
| The candidate chosen has moved | It is selected where it is. It is known by what it answers, so a file of the same name in another directory is another. Candidates that answer alike are told apart by their place among all of them |
| Accepting without choosing | The input as the command left it is matched. If the command changed it, the first match is selected; otherwise the selection is the user's |
| The command saw no candidates, because the directory was still being listed, and the listing arrived before it ended | `accept-candidate!` takes the first, as `RET` pressed then would. The owner decided on 2026-11-28 that it should |
| `prompt!` and an accept | `There is already a prompt`, as without the accept, which goes ahead |
| `save!` | The input has no file, which is said; the accept goes ahead |
| An accept refused, or one that goes into a directory | The prompt stays, and `run-command!` runs in it |
| Asked more than once | The last choice counts, and the last of the two ways to accept |
| `C-g` while the command runs | Nothing it asked for happens. The prompt stays, as it was; a second `C-g` closes it |
| The prompt is gone when the command ends | Only quitting or ending the session can do this, and both give up on the command first, so its outcome is ignored. It cannot reach a later prompt |
| An error, or edits that overlap | Nothing it asked for happens |

A session sees and answers only its own prompt. A command's edits to the input and the
directory it then goes into are one undo step.

### Cost

Measured once, not in CI, in a release build on an Apple M2 laptop with 16 GB running macOS
26.6, at a load average between 4 and 13: medians of 500 runs of a command, with the runtime
and the core in one test process, from invoking it to its outcome being applied.

| A command that | No prompt or 3 candidates | 10,000 candidates | 99th percentile at 10,000 |
|---|---|---|---|
| Does nothing | 10-12 µs | 13 µs | 19 µs |
| Calls `prompt-selected` | 10-11 µs | 13 µs | 20 µs |
| Calls `prompt-candidates` | 10 µs | 0.65 ms | 0.75 ms |
| Selects the next, using `prompt-candidates` | 10-11 µs | 0.65 ms | 0.76 ms |

- The core's part, making the call with its snapshot, took 5-6 µs at 10,000 candidates and
  3-4 µs at 3 or with no prompt.
- Of the 0.65 ms, making the list of strings from the snapshot in Rust took 0.28 ms when
  timed alone. The rest, not timed on its own, includes handing it to Scheme.
- Keys that run helpers are told nothing. Against the commit before these functions, built
  and run in turn six times, typing a character among 10,000 candidates, which matches them
  again, took 0.31-0.32 ms at the median on both, and `C-n` 0.3 µs on both. Holding the
  candidates as a shared `Vec` rather than a shared slice made that typing about 2% slower.
- Delays from collecting the lists in Scheme were not measured.

## Earlier answers

Scheme keeps them (`%remember-answer!` in `prelude.scm`, as each command is given an
answer) and `M-p` and `M-n` (`commands.scm`) replace the input, using `prompt-command` to
know whose to offer. Where the input stands in the list is found from the input itself, so
no state follows the prompt, other than what was typed before the first `M-p`.

## Matching

A candidate matches if it holds every word of the query. A word without capitals ignores
case. A candidate that is the query exactly (a directory's `/` aside) comes first, then
those beginning with the first word; otherwise the given order is kept. A query longer
than 1,024 bytes matches nothing, since matching holds up every session. A change of input selects the first match. In a file prompt the query is what follows
the last `/`, and names beginning with a dot are offered only to a query beginning with one.

## Files

After each event the core compares each prompt's input with what it has matched. When the
part up to the last `/` changes, it cancels the listing under way and asks with
`Effect::ListDirectory`; `Event::DirectoryListed` answers. Only absolute directories are
listed. Entries are sorted by name, with `/` after directories. While a listing is pending
there are no candidates, so accepting takes the input as it is.

### Home

In a file prompt, typing `~` makes the whole input the home directory, ending in `/`. This
is `self-insert-command` (`commands.rs`), so undo takes it back as it does other typing,
nothing expands the input again later, and a command that replaces the helper in Scheme
replaces this too. The listing follows from the new input, as for any other.

| Entered in a file prompt | Input becomes |
|---|---|
| `~`, typed or pasted | The home directory |
| `~/rest`, pasted | The home directory, then `rest` |
| `/`, when the input is the home directory and the cursor is at its end | Unchanged, so that typing `~/` does not give `//` |
| `~` with an argument (`M-1 ~`) | As any typing: the way to type one in a name |
| Anything else holding `~`, such as `a~` or `~name` pasted | As any typing |

The core reads no environment. The server gives it `Options::home` through
`Editor::set_home`; `serve` takes that from `HOME` when it is absolute. A path that is not
absolute or not UTF-8 is ignored, and `~` is then only itself.

## The view

`View::prompt` has the label, input, cursor, a page of `PAGE` candidates around the
selected one, its number, the number of matches and whether a listing is pending. Long
strings are cut to `LINE_BYTES`; of a long input, a part ending near the cursor is sent.

A candidate is a text, and optionally a note shown beside it, a **kind** (`command`,
`directory`, `file` or `buffer`, which clients mark with an icon) and a **key** that does
what choosing it would. The last two may be absent. Scheme gives them as a list in that
order. File prompts set the kind, and as the note what the server's `FileStore` found: a
file's size and how long ago it was changed, or the latter alone for a directory. The
core keeps no clock, so the age is worked out when the directory is listed. `M-x` gives
each command's first key, and its category and description, and
offers those chosen lately first (the last 20, forgotten when the server stops);
`switch-to-buffer` gives each buffer's file, marked `●` if it has unsaved changes.

## Limits

- Candidates, if any, are a fixed list or the files of a directory. A command cannot
  compute them as the input changes, or filter or order them itself.
- Scheme is given a candidate as its answer alone: not its note, and not the label of the
  prompt. `prompt-candidates` makes the whole list, even to count it.
- No history kept between runs of the server, no queue of prompts, and recent-first order
  only in `M-x`. The view
  does not say where a candidate matches: the window works it out for itself.
- A listed prompt always requires one of its candidates. There is no way to suggest
  candidates and also take other text, except for file paths.
- The command-line client prints `[0/0]` after a prompt for text, as it does when nothing
  matches: the view does not say which it is.
- Paths are absolute: variables, relative paths and `~name` are not expanded, and `~` only
  [as it is entered in a file prompt](#home). A path given to a script or to
  `Request::Open` is taken as it is.
- At most `CANDIDATES` (10,000) candidates. Of a larger directory, which entries are kept
  is unspecified.
- The [graphical client](gui.md) lays a prompt out itself; Scheme does not yet.

## Testing

| Test | Checks |
|---|---|
| `vyne-core/tests/prompt.rs` | Input, matching, selection, accepting, quitting, file listings and their cancellation; `~`; what a script is told of a prompt, and its choosing and accepting |
| `vyne-core/tests/editor.rs`, `random_events_keep_the_state_sound` | Prompts mixed with everything else: the selection is among the matches, and the listings outstanding are those prompts wait for |
| `vyne-script/tests/commands.rs` | The three commands, a command asking for itself, keys for prompts |
| `vyne-script/tests/prompts.rs` | The functions in Scheme; the five keys rewritten in Scheme against the helpers; the user page's example; keys while a script never ends |
| `vyne-server/tests/` | Listing real directories; stalled and failing listings; paging; a prompt kept across connections |
| `vyne-cli/tests/cli.rs` | What the client prints |

## Matching, actions and export

The five styles are the Rust `Matching` enum in `prompt.rs`, because matching runs on
every key and must not wait for Scheme (decision 0009). The `matching-style` setting,
which the core reads, gives the usual one; `set-matching-style!` overrides it for one
prompt. A regular expression is compiled on each key, so it is held to 64 KiB compiled,
far under what searching allows. `QUERY_BYTES` and the limit on candidates apply to
every style.

An action is an ordinary command bound in the `minibuffer` keymap, which reads the
candidates and may end the prompt with `close-prompt!`. `minibuffer-export` is written
so, in Scheme: it exports the answers, without their notes, to `*candidates*`.

Not built: candidate sources that compute candidates as the input changes. They need
Scheme running beside commands, with cancellation.

