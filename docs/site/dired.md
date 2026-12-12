# Directories

Open a directory as you open a file, with `C-x C-f` and its name, or press `C-x d`. Vyne
shows its files as lines of text. `C-x 4 d` shows it in another window.

```
  /home/you/notes/:
  drwxr-xr-x         -  3 days ago      archive
  -rw-r--r--    1.2 kB  5 minutes ago   today.md
```

Each line has a mark, what kind of file it is and who may use it, its size, how long ago
it changed, and its name. Hidden files are shown. The text is read-only: the keys below
act on it. In a [Git](git.md#which-files-have-changed) repository a letter before the
kind says which files have changed since the last commit.

## Moving and opening

| Press | To |
|---|---|
| `n` or `SPC`, `p` | Move to the next or previous name |
| `RET`, `f` or `e` | Open the file or directory on the line |
| `o` | Open it in another window |
| `^` | Show the directory above |
| `g` | Read the directory again |
| `q` | Put the listing away |

A listing you are looking at is read again within a second or so of a file being added
to the directory, removed from it or renamed, and marks stay on the files still there.
Writing to a file does not count, so its size and age may be old: press `g`. The cursor
stays on its line, which may then be another file. Nothing is read again while you edit
names. While the directory is being read, `D`, `x`, `C`, `R` and `C-x C-q` ask you to try
once more.

What you make, rename or delete from a listing or the [explorer](explorer.md) shows at
once in every listing of that folder, and the cursor goes to a file you made or renamed
in this one.

## Marking

| Press | To |
|---|---|
| `m` | Mark the file and move down |
| `d` | Flag it to be deleted, and move down |
| `u` | Remove the line's mark, and move down |
| `DEL` | Move up and remove that line's mark |
| `U` | Remove every mark and flag |
| `t` | Swap which files are marked |

## Deleting, copying and renaming

| Press | To |
|---|---|
| `D` | Delete the marked files, or the one on the line |
| `x` | Delete the files flagged with `d` |
| `C` | Copy the marked files, or the one on the line |
| `R` | Rename or move them |

**Deleting is for good.** There is no trash, and a directory goes with everything in it.
Vyne first lists what would go and asks; `RET` alone answers no.

For `C` and `R`, give the new path. With several files, give a directory and end it with
`/`. Nothing is written over: if a file is already there, it is left as it is. A file
cannot be moved to another disk with `R`; copy it, then delete it.

Before changing anything, Vyne checks the whole set, and does none of it if the listing
is out of date or it can already see that a change cannot be made. A file that has been
replaced since it was listed, or that is to be deleted and has changed, is left alone. If
a change fails, the others still happen, and `*file changes*` lists what failed. `C-g`
puts that popup away.

## Editing names as text

Press `C-x C-q`. The listing becomes ordinary text: edit the names with any editing
command, search and several cursors included. Only names can change, and no lines may be
added or removed.

| Press | To |
|---|---|
| `C-c C-c` or `C-x C-s` | Rename the files, after Vyne lists the changes and asks |
| `C-c C-k` | Give up and keep the names as they were |

Names can be swapped or passed round in a circle. To move a file to another directory,
use `R`.

A buffer of a file you rename or move goes with it, with whatever it holds, and so do
those of the files in a directory you rename. [Language servers that ask
to](language-servers.md#making-renaming-and-deleting-files) may first change what imports
the file.

## As a tree

[The explorer](explorer.md) shows a folder as a tree in a panel instead, and the setting
`directory-view` says which of the two opening a directory shows.

## Changing how it works

The listing is a [major mode](modes.md), `dired-mode`, and its commands are written in
Scheme: [bind keys of your own](live.md) with `bind-key-in`.

```scheme
(bind-key-in "dired-mode" "h" "dired-up-directory")
```

Vyne runs the command `find-directory` whenever a directory is opened. Define a command
of that name to show directories your own way; `(command-data cx)` gives it the path.
The functions underneath, such as `list-directory` and `apply-file-changes`, are in the
[files reference](reference/files.md).

## Not there yet

Sorting other than by name, hiding hidden files and changing permissions.
