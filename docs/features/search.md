# Incremental search

`C-s` and its relatives search a buffer as the string is typed. For how it looks to a
user, see [searching](../site/search.md). Finding and replacing across a project comes in
M8; this searches one buffer.

## Who does what

| Part | Does |
|---|---|
| Scheme (`commands.scm`) | Declares the commands and binds their keys |
| Core (`isearch.rs`, `search.rs`) | Holds each session's search, acts on its keys, describes the work and takes in what it comes to |
| Core (`scan.rs`) | Finds and counts matches in a text, a bounded piece at a time |
| Server (`server.rs`, `view.rs`) | Runs the work on the session's own threads; sends the search and the matches shown |
| Client | Draws the `search` field of the view and the window's `highlights` |

The search is a state machine in Rust, which is an exception to
[features in Scheme](../decisions/0009-features-in-scheme.md): every key typed during one
acts on it. Scheme can rebind its keys and replace its commands, but cannot yet change how
a search behaves.

## No searching on the editor's thread

Compiling some regular expressions takes a second and searching with some longer
([limits](#limits)), so the core never calls the scanner itself, not even to draw a view.

1. A change to a search emits `Effect::Search(job)`. A `SearchJob` holds a snapshot of the
   text, the query and what to do: find a match and mark those around it, mark them, or
   count them all.
2. Whoever runs the editor calls `SearchJob::run` on another thread and sends the report
   back as `Event::Searched`.
3. `Effect::CancelSearch` names a job nobody wants any more. Its report, if one comes, is
   ignored.

While a search is looking for a match, the session's input waits, as it does for a script
command, so that each key acts on what the keys before it found. Marking and counting hold
nothing up. `C-g` never waits.

A find whose text changed while it ran is thrown away and asked for again, said in terms
that still mean the same in the new text (`From::Origin`, an end of the current match, an
end of the buffer). When the text changes with no find under way, the matches are marked
and counted again.

## A session's search

`Session::search` holds:

| Kept | As |
|---|---|
| Where the search began, and its selection | A view of the buffer, so edits move it |
| The window's first line then, and how far into it | A view and a number |
| The current match | A view |
| The query, direction, whether it wrapped, failed or cannot be searched for | Plain data |
| The states before each change, for `DEL` | Up to 1,000, each with the version of its match |
| Marked matches and the count | With the version they were found in; hidden once the text moves on |

The strings searched for are kept per session, the last 100, for `M-p` and `M-n`.

## What the commands do

The commands are Rust helpers whose names begin `isearch-`. Each leaves a request
(`Then::Search`) that the editor carries out, since it needs the whole editor. The core
knows them by that prefix as the commands that leave a search under way; running any other
command ends it first. In a search, the keymap named `isearch` is looked up before the
global one, and a character bound in neither is added to the query.

| Case | What happens |
|---|---|
| Typing | Looks from the current match, which stays while it still matches; without one, from where the search began |
| The same direction again | The next match; after a failure, from the other end of the buffer |
| The other direction | At a match, moves the cursor to its other end; the next time, looks further |
| An empty query repeated | The last string searched for |
| `C-g` while looking or failing | Back to the latest state that found something |
| `C-g` otherwise | The selection and scrolling of before the search |
| Ending any other way | The cursor stays; where the search began is marked, unless a selection was under way |
| The window turns to another buffer, or the session ends | The search is dropped |

A backward search with no match at hand finds only what ends at or before where it began.

## What a client is sent

`View::search` says what the search has come to. `TextWindow::highlights` lists the
current match, in face `isearch`, and the others near it, in face `lazy-highlight`, that
reach into the lines shown. Matches are marked within as many lines of the current one as
the window is high, at most 1,000 of them and 256 KiB of text. They are counted up to
10,000.

The two faces are Vyne's additions to the design ([themes](style.md)).

## A prompt that counts

`count-prompt-matches!`, which Evil's `/` and `?` use, has a prompt count what its input
matches in the buffer it was asked from. Each change of the input or the text cancels the
job under way and asks for another (`Work::Count`, as a regular expression with capitals
counting), on the session's counting thread. `Prompt::counted` then gives the view's
`selected` and `matches`: the match a search from the cursor would go to, and how many
there are, up to the same limit. The numbers of before stay until the new ones come, and an
input that is not yet a pattern shows none.

## Listing the lines that match

`occur` (`lines.scm`) is no search of a session: `matching-lines` runs the same scanner
over a buffer's text on the script's thread, outside the editor's lock, and gives each
line with where its matches are, at most 10,000. The list is laid out as the results of a
[project search](project-search.md) are, with the same faces, but is a buffer of its own:
the buffer looked through may have no file, and its unsaved text is what counts.

## The server's threads

A session that searches gets two threads, one that finds and marks and one that counts, so
that a count of a long text does not hold up the next match, and no session's search holds
up another's. They end with the session. A find that panics is answered as a query that cannot
be searched for; a panicking mark or count is dropped, leaving no count. A stopping server
does not wait for them.

## Limits

- A regular expression can take seconds to compile or to search one long line. One call of
  the engine cannot be interrupted: a cancelled job finishes its call, and the session's
  next search waits behind it. Measured on an Apple M2: compiling a 1,022-byte pattern of
  nested classes without case took 1.04 s.
- Typing waits for the search for the character before.
- Every job compiles its pattern again, so a slow one costs that in both threads.
- Every session that has searched keeps its two threads while it lasts, whether or not a
  client is attached.
- A buffer that keeps changing, such as `*messages*` while much is said, is marked and
  counted again after each change.
- Matches lie within a line. `\p{Greek}` and other script classes are not built in.
- No prefix arguments, word or symbol search, yanking words into the query (`C-w`),
  replacing, or listing occurrences.

## Changing it

| To | Edit |
|---|---|
| Add a search command | A variant of `SearchOp`, its helper in `commands.rs` (named `isearch-…`), `Editor::search_command`, and its declaration in `commands.scm` |
| Say more to a client | `SearchStatus`, `vyne_protocol::Search` (new fields with `#[serde(default)]`), `view.rs` and the command-line client |
| Match differently | `scan.rs`; its tests are in the same file |

Tests: `vyne-core/tests/search.rs` runs the jobs when it chooses, which is how editing
during a search is covered. `vyne-server/tests/server.rs` holds that a slow search blocks
no one else.
