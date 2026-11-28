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

## The view

`View::prompt` has the label, input, cursor, a page of `PAGE` candidates around the
selected one, its number, the number of matches and whether a listing is pending. Long
strings are cut to `LINE_BYTES`; of a long input, a part ending near the cursor is sent.

## Limits

- Candidates, if any, are a fixed list or the files of a directory. A command cannot compute them as
  the input changes, filter or order them itself, preview them or export them.
- No history, no recent-first order, no queue of prompts, and no way to see where the match
  is in a candidate.
- A listed prompt always requires one of its candidates. There is no way to suggest
  candidates and also take other text, except for file paths.
- The command-line client prints `[0/0]` after a prompt for text, as it does when nothing
  matches: the view does not say which it is.
- Paths are absolute: `~`, variables and relative paths are not expanded.
- At most `CANDIDATES` (10,000) candidates. Of a larger directory, which entries are kept
  is unspecified.
- The `minibuffer` keymap is the only named one that applies.
- Only the command-line client draws prompts.

## Testing

| Test | Checks |
|---|---|
| `vyne-core/tests/prompt.rs` | Input, matching, selection, accepting, quitting, file listings and their cancellation |
| `vyne-core/tests/editor.rs`, `random_events_keep_the_state_sound` | Prompts mixed with everything else: the selection is among the matches, and the listings outstanding are those prompts wait for |
| `vyne-script/tests/commands.rs` | The three commands, a command asking for itself, keys for prompts |
| `vyne-server/tests/` | Listing real directories; stalled and failing listings; paging; a prompt kept across connections |
| `vyne-cli/tests/cli.rs` | What the client prints |
