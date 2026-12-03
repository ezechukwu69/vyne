# Version control

`C-x g` shows what has changed in the repository of the buffer you are in, in a buffer
named `*vc: <repository>*`. `s`, `u` and `k` change it, by hunk, by file or by section.

It begins with the head: the branch, and its upstream with how far ahead (`↑`) and behind
(`↓`) it is. Then come the sections that are not empty: untracked files, unstaged
changes, staged changes and unmerged files. `▾` marks a section that is open, `▸` one that
is folded.

| Key | Does |
|---|---|
| `TAB` | Fold or unfold a section; on a file, show or hide its changes beneath it |
| `n`, `p` | Go to the next or previous section, file or hunk |
| `RET` | Open the file, at the hunk's line if you are in one |
| `s` | Stage the hunk, file or section at point (a new or deleted file too) |
| `u` | Unstage the staged hunk, file or section at point; the files are left as they are |
| `S`, `U` | Stage every unstaged and untracked change; unstage everything |
| `k` | Discard the hunk, file or section at point, after asking. A file Git does not know is asked about twice, as it cannot be got back |
| `g` | Ask Git again, keeping the folds and your place |
| `q` | Close the window |

A hunk is staged as a patch that Git checks before it applies it. If the file has changed since the buffer was read, or is binary, it says so and does nothing: press `g`, or act on the whole file.

To act on only some lines of a hunk, set the mark (`C-SPC`) and move so that the region touches those lines, then press `s`, `u` or `k`: only the changed lines the region touches are staged, unstaged or discarded (`k` asks first, saying how many). The region must lie in one hunk. A line that ends the file without a line break cannot be staged apart from the lines after it.

The package is `vc`; remove it from your [packages](packages.md) and the rest of Vyne is
unchanged. The [keys](keys.md#version-control) lists the commands.
