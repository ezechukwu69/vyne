# Bookmarks

A **bookmark** is a place in a file, kept by name from one run of Vyne to the next.

| Keys | Do |
|---|---|
| `C-x r m` | `bookmark-set`: keep the cursor's place. The name offered is the file's; type another if you like |
| `C-x r b` | `bookmark-jump`: choose a bookmark and go to it, opening its file |
| `M-x bookmark-delete` | Take one away |

Setting a name that exists moves that bookmark. A bookmark is written as soon as it is
set.

With [Evil](evil.md), capital marks such as `mA` and `'A` are kept between runs too.
They are a list of their own, so they do not show among your bookmarks.

## From Scheme

```scheme
(define-command "mark-notes" "bookmarks" "Bookmark this place as notes."
  "M-x m a r k - n o t e s RET"
  (lambda (cx) (set-bookmark! cx "notes")))
```

The [reference](reference/bookmarks.md) lists the rest.

## Where they are kept

In the file `bookmarks`, and Evil's marks in `bookmarks-evil-marks`, in the directory
that holds the [projects](projects.md) known: Vyne's state directory, or the one the
`project-state-directory` setting names. Only you can read them.

## Limits

- A bookmark keeps a line and a column. Lines added or removed above it leave it
  pointing at another place; Emacs would find it again by the text around it.
- Only places in files are kept, not directory listings.
- There is no list to edit, as Emacs has at `C-x r l`, and no renaming.
- Two servers writing at once keep what the later one wrote.
