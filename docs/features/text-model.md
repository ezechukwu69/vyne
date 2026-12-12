# Text, changes, buffers and undo

`crates/vyne-core`, added in M1. The [server](server.md) runs the editor built on it.
It does no IO, starts no threads and knows nothing about rendering, so it can be tested
alone. The thread that owns a `Buffer` is meant to be the single writer
([plan](../../PLAN.md), section 1.3).

## Modules

| File | Holds |
|---|---|
| `text.rs` | `Text`: a rope addressed by byte offset; lines, UTF-16 offsets, grapheme boundaries |
| `format.rs` | `decode` and `encode`, and the `FileFormat` needed to write a file back as it was |
| `change.rs` | `ChangeSet`: edits against one text, applying, inverting, mapping positions, `transform` |
| `selection.rs` | `Selection`: one or more ranges that follow edits |
| `buffer.rs` | `Buffer`: versions, transactions, per-view selections, undo and redo |
| `history.rs` | Private. Who changed what, and switching one author's changes off and on |

## Text and files

`Text` wraps `ropey` ([decision 0003](../decisions/0003-text-rope.md)); no other module
sees the rope. Cloning it is cheap, which is how snapshots reach other threads. All
offsets are bytes. Only LF separates lines.

`decode` rejects invalid UTF-8, remembers a byte order mark, and converts CRLF to LF
only when **every** line break is CRLF. A file with both is kept byte for byte. A file
read and written without edits is unchanged.

## Changes and concurrency

A `ChangeSet` is canonical: its edits are in order, apart from each other and each does
something. A `Transaction` names the version it was computed against. `Buffer::apply`
checks it against that version's text, then moves it past every later change with
`transform`. Changes that replace the same bytes conflict, and the request is refused
without effect. At one insertion point, the change already applied comes first. A base
older than `Limits::versions` (1000) is `Expired`, and the caller recomputes.

Selections are held per `ViewId` and mapped through each change. The cursor of the view
that made a change follows inserted text; other cursors stay before it.

A transaction can also place the selection of a second view, `Transaction::mark`, given in
the text after its changes. It is checked and moved like the first, stays before text
inserted at it, and undo does not restore it. [Marks](killing.md) use this.

## Several cursors

A command acts at every range of the selection and makes one `ChangeSet`, so it is one
undo step and the history needs to know nothing of cursors. Undo restores the selection
from before the change, all of it.

- The core's own commands (`commands.rs`: typing, deleting, moving, new lines) work on all
  ranges at once. `add-cursor-below` and the like are there too.
- Scheme commands get lists: `selections`, `kill-ring-ref`, `mark`. The commands that find
  matches are `cursors.scm`, over `text-matches` and `word-at` (`search.rs`).
- A command written for one cursor, as [Evil's](evil.md) are, is run once for each.
  `%split-cursors` gives a context for each cursor, all reading the text as it was;
  `%join-cursors!` makes one change of their edits and moves each cursor by what the
  others did before it (`vyne-script/src/split.rs`). Edits two of them share are made
  once; where two would change the same text differently the first does. What was killed
  becomes a piece for each cursor, and any other effect is the main cursor's.

The clients draw the primary range's cursor as the cursor and the others apart from it.
`TextWindow::selected` counts all of them, those out of sight too, for the status line.

## Undo

The rules are in [decision 0007](../decisions/0007-per-author-undo.md), and those for
branches in [0036](../decisions/0036-undo-branches.md).

`history.rs` holds the buffer as a list of **fragments** in document order. A fragment
records the edit that inserted it and the edits that deleted it, and keeps its text
while hidden; visible text lives only in the rope. A fragment is visible when its
insertion is in effect and none of its deletions is. Undo and redo switch changes off
or on and read the resulting `ChangeSet` off the fragments, so positions are never
recomputed from old offsets. The result is committed like any other change, so clients
and rebasing treat it the same way.

Within one edit, new text goes **after** any hidden text at the position where it is
inserted; a replacement places the new text before what it removes.

**Relations between authors** are recorded by `History::connect` when a change is made.
Two changes by different authors are related if the new one touches text the other
inserted, lies inside text the other inserted or deleted, or deletes across text the
other changed. If the other is in effect, the new change *needs* it, and the other
cannot be undone first. If it is not, the two *clash* and cannot be in effect
together through redo. `blocker` is the only place these are enforced.

Invariants to keep:

- A change only ever *needs* older changes.
- A group takes no further changes once another author's change in effect needs one of
  its changes. Together with the first rule, this is why authors cannot all be waiting
  for each other, as long as no related change has been forgotten. A forgotten change
  can block another for good.
- Changes are never renumbered, and a forgotten change keeps its current state. Before
  its record is dropped, `compact` notes on the remaining changes what it now rules out
  (`kept_by`, `lost_to`).

**Branches.** An author's groups are in three lists: `undo` (in effect), `redo`, and
`abandoned`, which a new change fills from `redo`. Each group is numbered by its first
change and names its parent, the state it was made in, so the three make one tree from
`base`, the state before the oldest group kept. `travel` goes to any state: the groups
from the common ancestor to the present one are switched off and those to the target on,
in one `switch`, whose blockers are looked for first. Afterwards `undo` is the way to the
target, and `redo` what undoing so often would leave, or else the newest child, its newest
child and so on. `states` tells what each group put in and took out from the fragments,
when it is asked; nothing is stored for it. `trim` drops what no kept group leads to and
then the oldest abandoned groups, with what was made after them, that do not lead to the
newest one.

**Modified state.** Each set of changes in effect has an identifier (an exclusive or of
hashed change numbers). A buffer is unmodified when that matches the saved snapshot's,
so undoing back to what was saved counts, even after others' changes were made and
undone. Typing the same text again by hand does not. The same identifier decides
whether undo may restore the earlier selection.

**Limits.** Each author can undo `Limits::undo` changes (10,000); the newest group is
always kept. As many abandoned changes are kept beside them. `compact` runs every few hundred changes and drops what no history needs.

## Cost

One keystroke through `Buffer::apply`, release build, Apple M2, 112 kB of text, while
another author has that many changes on record:

| Other author's changes | Median | 99th percentile |
|---|---|---|
| 0 | 26–39 µs | under 0.1 ms |
| 1,000 | about 0.18 ms | under 0.4 ms |
| 10,000 | about 0.9 ms | about 1.1 ms |

Each change walks the whole fragment list, so cost grows with the history kept, not
with the size of the file. The slowest single keystroke seen was 3.5 ms. Measured once
with a temporary test; there is no benchmark in the repository, and CI does not check
this yet. If it matters later, keep fragments in a tree.

## Known gaps

- **Memory for deleted text is not measured.** Hidden text is kept as its own `String`,
  not shared with the rope, so deleting all of a large file copies it, and undoing or
  redoing copies it again. History limits count changes, not bytes. Check this against
  the plan's 100 MB file goal before relying on it.
- In a CRLF buffer, text inserted with CRLF in it would be written as CR CR LF.
  Typed and pasted text is converted by the [editor](state-machine.md); a transaction
  sent from elsewhere is not.
- Latency is not measured in CI.

## Testing

`./scripts/check.sh` runs everything. All random tests are seeded and print the seed.

| Test | Checks |
|---|---|
| `tests/buffer.rs` | Named behaviours, one rule per test |
| `text_matches_a_string` and neighbours | `Text`, files and changes against plain strings |
| `concurrent_changes_converge_or_conflict` | `transform`, against a separate model |
| `clients_stay_consistent_under_concurrent_edits` | Three clients with stale requests; copies stay equal; undoing everything returns the original, redoing in reverse returns the end state |
| `authors_working_apart_have_independent_histories` | Authors in separate regions behave as if alone, including limits |
| `undo_touches_only_the_authors_text_and_keeps_its_order` | Overlapping edits: undo removes only the author's text, text never changes order, nobody gets stuck |
| `every_state_keeps_its_text` | Random typing, undoing and going between states: each state listed holds the text it held when made, and the buffer is modified or not as it was |
| `history.rs` unit tests | The history stays small over long sessions, with branches too, and every state listed can be gone to |

CI samples the guarantee that nobody gets stuck: 600 seeds, checked every 25 steps, in
histories where nothing is forgotten. After changing `history.rs`, also run the random
tests in a release build with far more seeds and more frequent checks (raise the loop
bounds): two ways of getting stuck only appeared after several thousand seeds. The
current code passed one such local run on 2026-11-28: 40,000 seeds each for the client
and zone tests, and 120,000 for the ordering test, which checked for stuck authors
every 5 steps. That run is not part of CI.
Since 2026-12-12 the ordering test also goes to random states on any branch; the long run
has not been repeated with that.
