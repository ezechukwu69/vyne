# Bookmarks

A **bookmark** is a place in a file, or a file in a directory listing, kept by name from
one run of Vyne to the next.

| Keys | Do |
|---|---|
| `C-x r m` | `bookmark-set`: keep the cursor's place. The name offered is the file's or the directory's; type another if you like |
| `C-x r b` | `bookmark-jump`: choose a bookmark and go to it, opening its file |
| `C-x r l` | `bookmark-list`: show them all, to go to one or change them |
| `M-x bookmark-rename` | Give one another name |
| `M-x bookmark-delete` | Take one away |

Setting a name that exists moves that bookmark. A bookmark is written as soon as it is
set.

## Finding the place again

With the line and column, Vyne keeps the text of the line and of those before and after
it. When you go to a bookmark whose line has moved, because lines have come or gone
above it, the cursor goes to the line that agrees: the same line, or one between the same
two neighbours, the nearest to where it was if several do. Changes of indentation make no
difference. Where nothing agrees, the cursor goes to the line that was kept. In a
directory listing, the file is found by its name.

## The list

| Keys in the list | Do |
|---|---|
| `RET` or `f` | Go to the bookmark on this line |
| `o` | The same, in another window |
| `d` | Flag it to be taken away, and go to the next |
| `u` | Take its flag away |
| `x` | Take away those flagged |
| `r` | Rename it. A name in use is refused |
| `g` | Read the list again |
| `q` | Put the list away |

## With Evil

Capital marks such as `mA` and `'A` are [kept between runs](evil.md#marks-and-jumps)
too, in a list of their own, so they do not show among your bookmarks. `:marks` shows
them in the same kind of list, `:delmarks A B` takes some away, and `:bookmarks` shows
your bookmarks. `j` and `k` move in these lists, and `gr` reads one again. Renaming a
mark gives it another capital letter.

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
`project-state-directory` setting names. Only you can read them. A bookmark holds a
little of the file's text, as said above. Servers writing at once take turns, so neither
loses the other's.

## Limits

- Only the three lines about a place are known, at most 120 characters of each. A file
  rewritten there leaves the bookmark on its old line number.
- A bookmark of a buffer that has no file and is not a directory listing is not kept.
- The list shows what there was when it was last drawn: `g` reads it again after
  another server, or Scheme code, has changed the bookmarks.
- A bookmark follows a file, or the directory it is in, renamed or moved in a
  [directory listing](dired.md) or the file explorer. One renamed any other way is not
  followed.
