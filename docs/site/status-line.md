# The status line

Each window has a line under its text. It is made of **segments**, some at the left end
and the rest at the right:

| Segment | End | Priority | Reads |
|---|---|---|---|
| `buffer` | left | 1 | The buffer's name, and `●` if it has unsaved changes |
| `project` | left | 4 | The [project](projects.md) you are in |
| `position` | right | 2 | The cursor's line and column, and how many selections there are if more than one |
| `modes` | right | 6 | The [modes](modes.md) that are on |
| `tasks` | right | 7 | The task running, or how many are, while any is |
| `progress` | right | 9 | What a [language server](language-servers.md) is busy with, while it says it is |
| `encoding` | right | 8 | How the file is written, such as `UTF-8 LF` |

Where a window is too narrow for all of them, the segment with the **highest** priority
number is shortened with `…`, or left out once there would be little of it, and then the
next.

## Your own segments

A segment has a name, an end (`'left` or `'right`), a priority from 1 to 255 and usually
a procedure that says what it reads:

```scheme
(define-status-segment! "lines" 'right 5
  (lambda (cx) (string-append (number->string (line-count cx)) " lines")))
```

The procedure is given a command's context for the buffer, and returns text, or `#f` to
show nothing. Declaring a name that exists replaces that segment where it stands, so you
can change one of Vyne's:

```scheme
(define-status-segment! "project" 'left 4
  (lambda (cx)
    (define root (current-project cx))
    (and root (string-append "in " (project-name root)))))
```

To take one off:

```scheme
(remove-status-segment! "encoding")
```

## When a segment is worked out

Never while the window is drawn. The procedures run [beside your
typing](modes.md#hooks-that-follow-your-typing), as the hook `status-hook`, when your
window turns to another buffer, once you pause and when a task of yours ends. A window
shows what they last said, for each buffer, so a slow one leaves an old value on the
line and delays nothing.

- A procedure that fails shows its name followed by `: failed`.
- One that takes longer than two seconds, three times running, turns `status-hook` off
  for **all** segments with procedures, and the message area says so. Fix or remove it,
  then declare a segment again to turn the hook back on.

To show something the moment it happens rather than at the next pause, declare a segment
without a procedure and set it from a command or a hook:

```scheme
(define-status-segment! "seen" 'left 5)

(add-hook! 'file-saved-hook 'seen
  (lambda (cx) (set-segment! cx "seen" "saved")))
```

What `set-segment!` gives stays on that buffer's line until it is set again; an empty
string takes it off.

## Limits

- The editing state, diagnostics, version control and language server segments are not
  there yet.
- There can be 32 segments, and 200 characters of each are kept.
- Segments are text in the line's own colours: no icons, faces or clicks yet.
- Two windows on one buffer read the same.
- Widths are counted in characters, so wide characters may be cut off at the line's end.
