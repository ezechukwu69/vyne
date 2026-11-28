# 0007: Undo belongs to its author

Date: 2026-11-28. Status: accepted. The project owner chose per-author undo; the rules
for conflicts below are Vyne's proposal for that choice and can be revisited.

Several clients, commands and agents change the same buffer, so "undo the last change"
would let one person silently reverse another's work.

## Decision

1. **Undo and redo are per author.** An author is a person, a named agent or a named
   task. A person keeps one history across windows, clients and reconnects. A command
   a person runs is theirs to undo.
2. **Others' changes are never undone for you, and never discard what you can redo.**
   Only your own new change does that.
3. **Someone else's work is never overwritten.** Changes elsewhere in the buffer do not
   matter. If another author's later change was built on yours (it deleted your text,
   typed inside it, replaced a range around it, or deleted across a spot where you had
   removed text), your undo is refused and names that author. Once their change is
   undone, yours can be.
4. **Redo has the matching rule.** It is refused while what the change was built on is
   undone, or while another author's change made since to the same place is in effect.
5. **An agent's work is the agent's.** The agent groups the changes of one task, and
   reverting them is an explicit request to undo that agent, never a side effect of a
   person's undo.

## How

The history keeps the text that undoable changes refer to, including deleted text, in
document order, and switches changes on and off. When a change is made, it records
which other authors' changes it touches. Those links always point from a newer change
to an older one, and a group stops accepting changes once another author has built on
it. So authors should never end up all waiting for each other: as long as no related
change has been forgotten, taking turns undoes everything that is still remembered.
Randomized tests check this by sampling; it is not proved. See
[the architecture note](../features/text-model.md).

## Consequences

- Undo cannot skip a refused change to reach an older one of your own. Their author
  has to undo first, or you edit the text by hand.
- History is limited. A change that has been forgotten stays in effect, so a change of
  yours that it was built on can no longer be undone.
- A change whose basis was undone and then discarded can never be redone. A new edit
  of your own clears it.
- The core only identifies authors. The server (M1) must give each person an identity
  that survives reconnecting, and decide who may undo an agent.

## Alternatives

- One shared, linear history, as in a single-user editor: simple, but undoes other
  people's work.
- Transforming old inverse changes past later ones (operational transform), and
  refusing on overlap: the first approach considered. Once text has been deleted,
  positions alone cannot say where it belongs relative to another deletion at the same
  spot.
- Always succeeding, by removing whatever the author inserted and restoring what they
  deleted, as CRDT editors do: never refuses, but can bring text back inside another
  person's rewrite.
