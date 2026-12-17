# Workspaces

A **workspace** keeps a set of windows and buffers for one task, so that you can put them
away and take up another. You begin with one, called `main`. Once there are two or more,
a bar above the windows lists them.

| Keys | Do |
|---|---|
| `C-x t 2` | `workspace-new`: make a workspace and go to it |
| `C-x t RET` | `workspace-switch`: go to one chosen by name |
| `C-x t o`, `C-x t O` | `workspace-next`, `workspace-previous` |
| `C-x t r` | `workspace-rename` |
| `C-x t m` | `workspace-move`: move it right in the bar, or left with a negative number |
| `C-x t 0` | `workspace-close`: do away with it |
| `C-x t M` | `workspace-move-buffer`: move the buffer shown to another workspace |
| `C-x t P` | `workspace-for-project`: the workspace of the current [project](projects.md) |

These are the keys Emacs gives its tab bar. With the mouse, click a name in the bar.

## What a workspace keeps

- How its windows are split, what each shows, where its cursor is, how far it is
  scrolled, and its [tabs](tabs.md).
- Its buffers: those a window has shown there. `C-x b` lists them first, under the
  workspace's name, and the rest under *Other buffers*. Showing one of those adds it.
- A directory, if it was made for one. File names are asked in it from a buffer that is
  of no file.

A new workspace begins with what your window shows. Closing a workspace closes no
buffer, and the last one stays.

[Panels](display-rules.md#panels), such as the explorer, stay where they are as you
switch. [Popups](display-rules.md#popups) are put away. Folded lines and marked places
are forgotten when you leave a workspace.

## A workspace for each project

`C-x t P` goes to the workspace of the project you are in, making one the first time,
named after the project, and asks for a file of it. Choosing a project with `C-x p p` does
the same: what you then do in it (open a file, list it, start a shell) happens in its
workspace. The workspace you started in stays beside it.

Connecting to another machine (`ssh:user@host` or `remote:NAME`, see
[remote files](remote.md)) goes to that machine's workspace in the same way, named after
the host kept, else `user@host`. Connecting again goes back to it.

## Sending buffers to a workspace

A [display rule](display-rules.md) can name the workspace a buffer is shown in:

```scheme
(display-rule! 'logs (list 'pattern "\\.log$") (list "workspace:logs") #f #t)
```

Showing such a buffer takes you to that workspace, which is made if there is none.
Output that appears without your asking is only added to it.

## Two windows on one server

Each window of Vyne chooses its workspace. Two on the same workspace each have their own
windows, so splitting one changes nothing in the other. A workspace is as the last one
to leave it had it.

## Between runs

Workspaces, with their windows and files, are kept for the next time Vyne runs, and
`session-restore` (or the start screen) brings them back: see [sessions](sessions.md). A
file that has gone is left out. Buffers with no file, such as `*scratch*`, and unsaved
changes are not part of this: [recovery](buffers.md) looks after unsaved text.

The paths are written to `workspaces/workspaces.json` in Vyne's state directory, which
only you can read. Only the server on the usual socket keeps them, so that a second one
does not write over them. To start afresh every time:

```scheme
(set-setting! 'save-workspaces #f)
```

## How the bar looks

The `workspace-label` setting says what each workspace reads, with `{number}` for its
place and `{name}` for its name:

```scheme
(set-setting! 'workspace-label "{name}")
```

| Face | Colours |
|---|---|
| `workspace-line` | The background of the bar |
| `workspace` | Workspaces: their background and text |
| `workspace-current` | The one you are in |

```scheme
(set-face! 'workspace-line 'background "#2b2038")
(set-face! 'workspace-current 'foreground "#ffd166")
```

To do without the bar, which leaves the keys working:

```scheme
(set-setting! 'workspace-line #f)
```

`M-x toggle-workspace-line` hides it or shows it again until Vyne's server stops.

[Writing your lines in Scheme](status-line.md#writing-your-lines-in-scheme) has all
three lines together, and the bar takes [segments of your
own](status-line.md#on-the-tab-line-and-the-workspace-bar).

## From Scheme

```scheme
(define-command "notes" "workspaces" "Go to the notes."
  "M-x n o t e s RET"
  (lambda (cx)
    (if (member "notes" (workspace-names cx))
        (switch-workspace! cx "notes")
        (new-workspace! cx "notes" ""))))
```

The [reference](reference/workspaces.md) lists the rest.

## Limits

- Both the window and the [terminal client](terminal.md) draw the bar.
- There is room for 64 workspaces. Names the bar has no room for are cut off.
- A workspace cannot be dragged along the bar.
