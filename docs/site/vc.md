# Version control

`C-x g` shows what has changed in the repository of the buffer you are in, in a buffer
named `*vc: <repository>*`. Nothing in it changes the repository yet.

It begins with the head: the branch, and its upstream with how far ahead (`↑`) and behind
(`↓`) it is. Then come the sections that are not empty: untracked files, unstaged
changes, staged changes and unmerged files. `▾` marks a section that is open, `▸` one that
is folded.

| Key | Does |
|---|---|
| `TAB` | Fold or unfold a section; on a file, show or hide its changes beneath it |
| `n`, `p` | Go to the next or previous section, file or hunk |
| `RET` | Open the file, at the hunk's line if you are in one |
| `g` | Ask Git again, keeping the folds and your place |
| `q` | Close the window |

The package is `vc`; remove it from your [packages](packages.md) and the rest of Vyne is
unchanged. The [keys](keys.md#version-control) lists the commands.
