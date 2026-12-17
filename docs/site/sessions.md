# Sessions

A **session** is what Vyne had open when it last stopped: its workspaces, how each one's
windows were split, the file each window showed with its cursor and how far it was
scrolled, its tabs, and which window had the focus. Like Emacs' `desktop-save-mode`,
Vyne can put them back the next time it starts.

| Keys | Do |
|---|---|
| `C-x t R` | `session-restore`: bring back the session of the last run |
| `C-x t S` | `session-save`: keep the session as it is now, at once |
| `C-x t F` | `session-forget`: forget the session of the last run |

These sit with the [workspace](workspaces.md) keys, under `C-x t`.

## When it is kept

The server keeps the session in `workspaces/workspaces.json` in Vyne's state directory,
the same file as the [workspaces](workspaces.md#between-runs), so that only you can read
it. It is written

- as the server stops, whether you quit Vyne or run `vyne stop`;
- after you pause in your typing, if anything changed since it was last written, so that
  a crash loses little;
- when you run `session-save`.

The file is written beside itself and then renamed over the old one, so that a crash while
writing leaves the old session whole. Only the server on the usual socket keeps it.

## What is kept, and what is not

Kept: the files that buffers visit (by their path), with the cursor and the scroll
position of each window, the windows' layout with the sizes of its splits, the tabs, each
workspace's name and directory, and the workspace and window that had the focus.

Not kept: text not yet saved (that is [recovery](buffers.md)'s), buffers that have no
file such as `*scratch*` or a terminal or an agent, and files on other machines. A file
that is no longer there is left out without a word.

## Bringing it back

The setting `session-restore` says when:

| Value | What happens as Vyne starts |
|---|---|
| `'ask` | The default. The [start screen](start-screen.md) offers **Restore last session** as its first action, with its key, and `RET` takes it. Nothing is restored without that. |
| `'always` | The session is back before the first window opens. |
| `'never` | Nothing is offered. `M-x session-restore` still brings the last session back. |

```scheme
(set-setting! 'session-restore 'always)
```

`session-restore` puts the session in the workspaces there are: a workspace of the same
name gets the windows and files of the session's, the others are made, and you are taken
to the one that was current. Run it once: it has nothing to restore a second time.

If you start Vyne with a file (`vyne notes.txt`), the start screen does not show, and
restoring never takes that file from you: with `'always` it is shown in front, in the
window with the focus, with the rest of the session behind it. With `'ask` or `'never`,
`session-restore` later does the same for whatever the window shows.

## What is not lost before you decide

While an earlier session waits to be restored, pauses and quitting do not write over it
with a session that has no file in it, so starting Vyne and stopping it again loses
nothing. Once you open a file, the next save does replace it, as does `session-save`.
`session-forget` throws it away.

`save-workspaces` set to `#f` keeps no session at all.

## Limits

- One session is kept, not several: there are no named sessions.
- The session is the whole server's, not one project's.
- Terminals, agents and unsaved text come back as nothing.
