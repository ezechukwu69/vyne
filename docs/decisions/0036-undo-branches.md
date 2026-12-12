# 0036: Text typed over after an undo stays on a branch of its author's history

Date: 2026-12-12. Status: accepted. The owner asked for the problems the end-to-end test
found to be fixed, this one among them; the model is Vyne's proposal.

Typing after an undo used to discard what could have been redone, as in most editors. Text
lost that way could not be had back at all, which Emacs and Vim both allow.

## Decision

1. **An author's states make a tree, and undo and redo walk one branch of it**, exactly as
   before. A new change after an undo moves what could be redone onto an abandoned branch.
2. **Two commands and a list reach the rest.** `undo-earlier` and `undo-later` go through
   all states in the order they were made, as Vim's `g-` and `g+` do; `undo-history` lists
   them with what each did.
3. **Going to a state is one change of the text.** It switches off what does not lead there
   and on what does. It is refused whole if another author's change is in the way of any of
   it ([0007](0007-per-author-undo.md)), and takes back nobody else's work.
4. **Abandoned changes have a limit of their own**, as large as undo's (10,000), so that
   keeping them never shortens what undo reaches. The oldest branch goes first, with all
   that was made from it. The branch left last is kept whatever its size.

## How

The history already switches changes off and on, and tells what is saved by which changes
are in effect. So a branch needs no copies of the text: its changes stay on record,
switched off. Each group of changes also keeps the group it was made after and the time.
See [the architecture note](../features/text-model.md#undo).

## Consequences

- A long history costs up to twice the time for each change that it did, while there is as
  much on abandoned branches as undo reaches.
- The core reads the clock for each change made.
- The states are one author's. A line typed by someone else is in all of them.
- The history still ends with the buffer. Keeping it between runs was not asked for.

## Alternatives

- Emacs's way, where an undo is itself a change that can be undone: nothing is lost, but
  undo and redo would not work as they do now, and people find it hard to follow.
- Vim's tree with its numbers for `:undo 7`. The list does the same job by eye.
- Copies of the text for each abandoned branch: simple, but others' later changes would be
  missing from them.
