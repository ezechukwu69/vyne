# Editing

**Vyne cannot be used to edit files yet.** This page describes how editing will behave,
as already built and tested in the editor's core. Keybindings, commands and
configuration will be added with the parts that provide them. No Scheme functions exist
yet.

## Files

- Files must be UTF-8. Vyne refuses to open anything else instead of damaging it.
- Line endings and a byte order mark are kept. A file that mixes LF and CRLF is left
  exactly as it is.

## Several cursors

A window can have several selections at once. Selections that overlap are merged, and
all of them move correctly when text changes elsewhere, including changes made by other
people.

## Undo and redo

Undo is yours. It reverses your own changes, including those made by commands you ran,
and leaves alone what other people and agents did. Their work never discards what you
can redo. Your history follows you, not the window you typed in.

Sometimes undo is refused, naming who is in the way: they have since changed the same
text, for example by deleting it or typing inside it. After they undo that change, you
can undo yours. Changes in other places never get in the way.

Redo works the same way: it is refused if someone has since changed the same place.

Limits:

- Undo does not skip a refused change to reach your older ones.
- Each author's history holds 10,000 changes.
- An agent's changes are undone only on request, separately from yours.
