# The explorer

The explorer shows a folder as a tree in a panel at the left. Folders open and close in
place, and files open in the window beside it. Press `C-x C-j`.

```
  project/  /home/you/
▾ src/
    main.rs
▸ target/
  Cargo.toml
```

`C-x C-j` shows the folder you are in, with the cursor on the file you are looking at.
If the explorer's folder already holds that file, it keeps that folder. To have it open
whenever you open a directory, in place of a [listing](dired.md), put this in your [init
file](configuration.md):

```scheme
(set-setting! 'directory-view 'explorer)
```

The directory editor's commands, such as `C-x d`, still show listings.

## Moving and opening

These keys work in the explorer.

| Press | To |
|---|---|
| `n` or `j`, `p` or `k` | Move down or up |
| `RET` or `l` | Open the file in the window beside, in a [preview tab](tabs.md#preview-tabs), or open or close the folder |
| `SPC` or `C-f`, `C-b` | Open or close the folder at the cursor, as the tree of any panel does |
| `h` | Close the folder, or the one the file is in |
| `^` or `DEL` | Show the folder above |
| `.` | Put the folder at the cursor at the top |
| `Z` | Close every folder |
| `H` | Show names that begin with a dot, or hide them again |
| `I` | Show ignored files, or hide them again |
| `/` | Filter |
| `g` | Read the open folders again |
| `q` | Put the explorer away |

The explorer is a tree of the [interface framework](plugin-ui.md), so a click on a row puts the
cursor there, and a second opens it. A letter after a name says what Git thinks of it, and
the name is also drawn in the colour of that state.

## Ignored files

In a Git repository, the explorer leaves out what your `.gitignore` files name, from the
top of the repository down to each folder. `I` shows those files, and `I` again hides
them. Names that begin with a dot are separate: `H` shows them. After you edit a
`.gitignore`, press `g`.

Git's own settings, its global excludes and `.git/info/exclude` are not read. A file that
Git tracks is hidden all the same if a pattern names it. Inside a folder that is itself
ignored, only what a pattern names is hidden.

## Filtering

Press `/` and type. Only the names that hold what you typed stay, with the folders that
lead to them. Capitals do not matter. `DEL` takes a character back, and `RET` keeps the
filter. Any other key keeps it too, and does what it always does. To remove the filter,
press `/`, delete what is there, and press `RET`.

Only folders that are open are searched.

## Changing files

| Press | To |
|---|---|
| `a` | Make an empty file in the folder at the cursor; end the name with `/` for a folder |
| `r` | Rename |
| `c` | Copy |
| `m` | Move |
| `d` | Delete |
| `y` | Copy the full path, to yank as text or to paste |
| `P` | Copy the file or folder last copied with `y` into the folder at the cursor |

On the first line, `a` and `P` work in the folder at the top. A command that asks for a
file name, such as `C-x C-f`, starts in the folder at the cursor. What you open with `C-x C-f` or `C-x d` from here shows
in the window beside, and the explorer stays.

**Deleting is for good**, and a folder goes with everything in it. Vyne asks first, and
`RET` alone answers no. Nothing is written over. For `c` and `m`, give the new path; end
it with `/` to put the file into that folder under its own name. A file cannot be moved
to another disk with `m`.

A buffer of a file you rename or move goes with it, and [language servers that ask
to](language-servers.md#making-renaming-and-deleting-files) may first change what imports
it.

## Staying up to date

A file or folder that you make, rename or delete from the explorer or a
[listing](dired.md) shows at once in every explorer and listing of its folder. Where you
made or renamed it, the cursor goes to it; the explorer opens the folders that lead there.

While the explorer is on screen, files added to an open folder, removed from it or
renamed appear within a second or so. When you come to another file under the folder at
the top, the explorer opens the way to it and moves there. To turn that off:

```scheme
(set-setting! 'explorer-follow #f)
```

## Changing how it works

The explorer is a [major mode](modes.md), `explorer-mode`, written in Scheme:

```scheme
(bind-key-in "explorer-mode" "o" "explorer-open")
```

It is shown by the [display rule](display-rules.md) named `explorer`. This puts it at
the right, a third of the room wide:

```scheme
(display-rule! 'explorer (list 'name "*explorer*") (list 'panel-right) 33 #t)
```

## Not there yet

The excludes Git keeps outside `.gitignore` files, marking several files at once, searching
folders that are not open, and opening folders that are links. All sessions share one
explorer.
