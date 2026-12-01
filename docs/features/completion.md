# Completion

Candidates for the word at the cursor, offered as it is typed. For users, see
[completion](../site/completion.md).

| Part | Where |
|---|---|
| State, words, matching, accepting | `vyne-core/src/editor/completion.rs` |
| The helper commands | `vyne-core/src/commands.rs` |
| Names in Vyne's Scheme | `vyne-core/src/editor/names.rs` |
| Asking a language server | `vyne-server/src/lsp/completion.rs` |
| Icons and documentation in the list | `vyne-server/src/view.rs` (`completion_popup`) |
| Scripts' sources | `define-completion-source!` in `vyne-script/src/prelude.scm`, `%completion-ask!` in `tasks.scm` |
| The list at the cursor | `Popup` in `vyne-protocol`, `view::completion_popup`, `vyne-gui/src/app/text/popup.rs` |

No script runs as a key is typed. The core looks at what was typed once the key has been
dealt with (`settle_completion`), looks up words itself, and asks everything else without
waiting: `DocumentJob::Complete` for the server, `Effect::ListDirectory` for a path,
`Effect::CompleteWord` for scripts. Each answer is matched against the text as it then is.

A server is asked when a word reaches two characters, after one of its trigger characters,
and again only if its answer was incomplete or the word is no longer an extension of what
it was asked about. Otherwise its candidates are narrowed here: first those that begin
with what is typed, then those that have its characters in order. A newer question
replaces an unanswered one, which is cancelled.

In a `scheme-mode` buffer, `names.rs` reads the code before the word, from the last line
that opens a form, to find the call left open and how many of its arguments are written.
For the arguments in its table, the settings, faces, commands, modes or hooks the core
has declared are offered, before scripts' candidates and words.

While candidates are shown the session is in the input mode `completion`, whose keymap
comes before the buffer's. A command that is not one of completion's, other than typing and
`delete-backward-char`, ends it. The completion is of one word: it ends if the cursor
leaves it or the 32 bytes before it change.

## Taking one

The first candidate is chosen as the list appears, and the key bound to
`accept-completion` takes it. Where the chosen candidate is exactly what the text already
holds, with no other change to make, that key ends the completion and then does what it
always does (`completion_is_typed`), so that `RET` after a whole word breaks the line.

## What is said of a candidate

With `completion-documentation` on, rows under the candidates show what is said of the
chosen one: at most six rows of 60 columns, rendered as [Markdown](../decisions/0024-markdown.md).
A server's `documentation` is kept if it comes with the answer.

## What a server adds when asked

`documentation` and `additionalTextEdits` are announced as resolvable. A server that
resolves has each candidate's item kept with the text it was offered on
(`Client::candidates`), and the core asks about the chosen one by its key
(`DocumentJob::Explain`, `Event::ServerExplained`), once for each, if it came with no
further changes, or with no documentation where that is shown. What is answered takes the
place of what the candidate had; what is left out stays. The changes are placed in the
text the candidate was offered on, which holds because only those before the word are
made, and typing the word does not move them.

## Snippets

`vyne-core/src/snippet.rs` turns a snippet into its text and the places to stop at, in the order
of their numbers with `$0` last, or the end of the text where there is no `$0`. A
`CompletionItem` carries them as `stops`, and `completion-accept` selects the first. A place
is the ranges edited together: the one that says what it holds, then each that names it
again, selected as one cursor each. Where it is named before it says what it holds, it
starts out empty there. No variable is known, so each is what it
holds by default; a choice is its first; a transformation is dropped. Further lines get
the blanks of the line the candidate replaces on, unless the item says `asIs`. Tabs are
left as they are.

With more than one place, the window keeps a `Snippet`: its buffer, the places and the
version of the text they were last placed in. `Snippet::follow` moves them through the
changes since, the one being filled in growing with what is typed at its ends. Before
each key is looked up, a snippet whose cursor has left it is forgotten; while one is
kept, the keymap `snippet` is looked in after completion's and before the modes'. It is
not a mode, so no hooks run for it.

A script's snippet source (`define-snippet-source!`) is asked with the word and the
buffer's major mode, in the same task as the completion sources. Its snippets come back
as candidates of the kind `snippet` with the body as their preview, which
`scripts_complete` expands with the line's indentation and, for each tab, a step of
`indent-unit`.

## Limits

- Names are offered only for the calls listed in `names.rs`: not within the faces of a
  theme, nor for a function of your own. Block comments are read as code, and a form is
  not found if it begins more than 4 KiB back.
- At most 100 words and 200 candidates; words are read from 128 KiB each side of the
  cursor and 256 KiB of other buffers, on the editor's thread, once for each word.
- No item defaults. A candidate taken before its answer is here goes without
  what the answer would add. Additional edits are made only if they are before the word.
- A single candidate that is typed in full, with no changes of its own, still ends the
  completion before it is asked about.
- Words, paths and scripts' candidates have no documentation.
- Candidates of several servers come in the order the servers answer. One that answers
  more than a second after the first is left out.
- A source of a script's that fails drops the answers of all of them, silently.
- The list has no mouse support, and moves its window of rows with the chosen one at the
  bottom.

## Testing

`vyne-server/tests/language.rs` types in a whole server, with words, a path and a source,
and with a server written in the test. `lsp/completion.rs` checks how an answer is read.
