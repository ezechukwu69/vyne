# 0010: State between keys lives in the core

Date: 2026-11-28. Status: proposed. Partly proven by the
[minibuffer](../features/prompts.md); incremental search in M1 is to prove the rest.

## Question

A script command is one call: a snapshot goes in and one outcome comes back
([0009](0009-features-in-scheme.md)). A prompt or a search spans many keys. Where is
what it remembers?

Not in Scheme's global variables: they are shared by every session, are not in the log
of events that reproduces the editor's state, and are lost when a panicked engine is
replaced.

## Decision

The core holds it, per session, as plain data. A call carries it and an outcome changes
it.

| State | Holds |
|---|---|
| A prompt | Its label; the text being entered, in a buffer of the session's own, so that typing and moving there run the same helpers; candidates with their annotations and the selected one; the command to run when it is accepted, and one to run after the text changes |
| Keymaps | The names of the keymaps in effect above the global one, newest first |
| Values | Named strings, numbers, booleans and lists, for anything else a feature must remember |

- Scheme's globals hold only what loading its code rebuilds.
- A view shows an active prompt as an element below the windows, which clients draw
  and never lay out themselves.
- Closing a session drops its state.

## So far

- A prompt works as above, with candidates from a fixed list or a directory. It has no
  command to run after its text changes.
- There is one named keymap, `minibuffer`, in effect while a prompt is open. There is no
  stack of them.
- There are no named values. The mark, whether it is selecting, the kill ring and what
  the last command did are typed fields of the session
  ([killing](../features/killing.md)), which differs from the table above: they are used by
  the core as well as by Scheme.

## Open

- Whether the command run after the text changes holds back the next key. Filtering a
  list may arrive late; a step that edits the text may not.
- Candidates produced by workers over time.
- Prompts raised by tasks and agents, which must not take focus (plan, section 1.4).
