# Version control

`C-x g` shows what has changed in the repository of the buffer you are in, in a buffer
named `*vc: <repository>*`. `s`, `u` and `k` change it, by hunk, by file or by section.
It works in Vyne's own Git buffers too, such as the log and a commit's diff.

It begins with the head: `Head:` the branch and the subject of the last commit, then, if the branch has
an upstream, `Upstream:` with how far ahead (`↑`) and behind (`↓`) it is. There are no line numbers. Then come the sections that are not empty: untracked files, unstaged
changes, staged changes and unmerged files. `▾` marks a section that is open, `▸` one that
is folded.

| Key | Does |
|---|---|
| `TAB` | Fold or unfold a section; on a file, show or hide its changes beneath it |
| `n`, `p` | Go to the next or previous section, file or hunk |
| `RET` | Open the file, at the hunk's line if you are in one |
| `s` | Stage the hunk, file or section at point (a new or deleted file too, by hunk or by lines as well) |
| `u` | Unstage the staged hunk, file or section at point; the files are left as they are |
| `S`, `U` | Stage every unstaged and untracked change; unstage everything |
| `k` | Discard the hunk, file or section at point, after asking (a staged section too). A file Git does not know goes to the Trash after one question; where there is no Trash to use, it is asked about twice, as it cannot be got back |
| `g` | Ask Git again, keeping the folds and your place |
| `?` | List every key of the buffer |
| `.` | Draw the key bar again for what is at point now |
| `c` | Open the Commit menu |
| `d` | Open the Diff menu |
| `l` | Open the Log menu |
| `b` | Open the Branch menu |
| `Z` | Open the Worktree menu |
| `B` | Open the Bisect menu |
| `q` | Close the window |

## What a file row shows

A file row reads `▸ modified   path  +3 −1`: `▾` or `▸` when its changes are shown or folded, the kind of change in a muted face (`new` for a file Git does not know, `new file`
once it is staged), the path, and the lines added and removed. TAB shows its hunks: each line led by its sign, with the
syntax colours of the file's language, the line's colour and the words that differ marked. With the mark set, `s`,
`u` and `k` act on the changed lines of the region, as before.

Files Git has no diff for are shown too. An untracked file has one hunk with every line added; an unmerged file has
a hunk for each conflict, with our side as removed lines and theirs as added ones (`RET` on the file opens the merge editor);
a staged rename shows the edits made along with the move, and none for a plain move. The hunks of a renamed file are shown,
not staged apart: stage or unstage the file's row. The status, the recent commits, the counts and the changes of every open
file are read together on a task: `C-x g` and `g` show the buffer at once, and the rows appear when the task ends, so a slow
repository never holds up typing.

## The key bar

While a vc buffer is in front, a panel at the bottom shows the keys as key caps, six to a line. The first line is what the
keys do at point (`s stage 2 lines` with a region in a hunk, `s stage`, `u unstage`, `k discard…`, `TAB fold`, `RET visit
line 43`, `g refresh`); the next, in a status buffer, is `c commit`, `l log`, `d diff`, `b branch`, `P push` and `? all actions` (the rest are in `?`). In the commit message it shows
`C-c C-c`, `C-c C-k` and `M-p`. It opens with the first vc buffer, closes when the buffer in front is not one, and is
drawn again once a second (or at once with `.`) while it is shown. A terminal shows a key cap as a key in the key's colour on a raised background.
The status line of a vc buffer also shows the repository, the branch, `↑N` when ahead, and `N lines chosen` while a region
lies in a hunk; in a commit message, the length of the summary line out of 72.

## Diffs

`d` opens the Diff menu: `d` the change at point (the file's, unstaged or staged as its section says),
`u` unstaged, `s` staged, `w` the worktree against HEAD, `c` a commit (pick one of the recent ones or type
any revision) and `r` a range written `A..B` (`A...B` starts from the merge base). `i` shows what this
branch has that its upstream lacks ([below](#what-this-branch-alone-has)). `f` shows the last 20
commits that changed the file at point, each as its own diff, going back across renames (`git log --follow`).
The switch `- w` leaves out changes of spacing alone (`git diff -w`); `g` keeps it. `d d` on a hunk of the status
buffer opens its file's diff with the cursor on that hunk.

The diff is in `*vc-diff: <what>*`, each file under a heading with the lines that come and go, its hunks in
the syntax colours of its language with the words that differ marked. A commit or history has the hash,
author, date and message above its files. A renamed file reads `old → new`, a binary file or one over 4 MB
says so under its heading. The changes are read in the background, so typing never waits; the buffer says
"Reading the changes..." until they are in.

Past 50 files, or 2 MB of text, the rest are only headings beginning with `▸`, and a line at the top says how many.
They are not read until you press `RET` on one: its diff is read and drawn in its place.

| Key | Does |
|---|---|
| `n`, `p` | Next or previous hunk |
| `N`, `P`, `M-n`, `M-p` | Next or previous file |
| `TAB` | Fold or unfold the hunk or file at point |
| `RET` | Open the file at the line of its new text; on a left-out heading, read that file here |
| `g` | Read the changes again |
| `u` | Put the old lines of the hunk at the cursor back in the file, after asking |
| `K` | Show only the hunk at the cursor |
| `q` | Close the window |

### One hunk of a diff

`u` (`vc-diff-revert-hunk`, Emacs's `diff-revert-and-kill-hunk`) asks `Revert this hunk of <file>?`;
`yes` opens the file and puts the hunk's old lines back, in one change, and the hunk leaves the diff. The file
is changed in its buffer and not saved, so one undo there brings the hunk back, and saving is yours to do. It
works in the diffs of the files as they are (`d u`, `d w`, `d d` on an unstaged change); in a staged diff or a
commit it says so, and `k` in the status buffer discards those. It is refused, changing nothing, where the file
has unsaved changes or is no longer as the diff read it (`g` reads it again), and for a deleted file.

`K` (`vc-diff-keep-hunk`, Emacs's `diff-delete-other-hunks`) leaves only the hunk at the cursor in its file's
part of the diff. Nothing in any file changes; `g` shows every hunk again.

### What this branch alone has

`d i` (`vc-diff-unintegrated`) compares the branch with its upstream, or with `origin/HEAD`, else `main` or
`master` when it has no upstream. It shows the changes since the two parted (a diff from the merge base, as
`A...B`, so what the other branch did meanwhile is left out) in `*vc-diff: not in <name>*`, and the commits that
are only the branch's in a log of the same name. On the branch it is compared with, it says so and shows
nothing. Run it from a status, diff or log buffer, or from a file of the repository.

## The log

`l` opens the Log menu. Its arguments are `- f` first parent only, `- m` leave out merges, `- a` author contains
`- g` message contains (the last two match the text you type as it is, in any case), `- s` changes that add or
remove the text you type (`git log -S`, the pickaxe) and `- r` changes with a line that matches the regexp you type
(`git log -G`), `- n` at most that many commits, `- G` no graph and `- d` no branch names. `- s` and `- r` are
taken as they are and may not be empty; with them the first line has no total, as Git cannot count them first. Then: `l` the current branch, `h` HEAD, `o` another branch or ref (typed), `a` all branches (the stash is left out), `L` the local branches,
`f` a file (the file at point in the status buffer, or one typed, a path in the repository; it follows the file across
renames) and `r` a range written
`A..B` or `A...B`. A name or range that starts with `-` is refused, as is any other switch. `M-x vc-log-this-file` logs the file a buffer
visits.

The log is in `*vc-log: <repository>*`: a line of box characters for the graph, then the short hash, the refs in
brackets (the branch HEAD is on first, remote branches, tags), the subject, the author and the age (`5m`, `3h`, `2d`,
`3w`, `4mo`, `2y`). The graph has a lane for each line of history and a colour for each lane: `●` a commit, `○` a merge,
`│` a lane, `─╮` and `─╭` a branch that begins, `╯` and `╰` lanes that meet, `┤` and `├` a merge into a lane that is there,
`┼` a link that crosses a lane. It is drawn as text, so the window and the terminal client show it alike; it is not on
an M20 canvas. Git is read 200 commits at a time on a task, so a large history opens at once; the next 200 are read
when the cursor comes within 12 lines of the end, with `n`, `p`, the arrows or on the last line with RET, and when the
mouse wheel brings the bottom of the window within 12 lines of the end: `cursor-moved-hook` runs when the window's top
moves as well, and the log asks for its page there (the cursor stays on its commit if it is in the window, or goes to
the first line shown, so that the window stays where the wheel left it).
Commits are read in topological order, so a commit dated before its parent leaves no stray lane. The first line
says how many commits there are in all (`200 of 1412 commits, more below`; not for a file's log, which Git cannot
count first). Each commit takes one line: links are drawn on its own line, so there are no extra connector rows.

| Key | Does |
|---|---|
| `RET` | Show the commit in a diff buffer (`*vc-diff: <hash>*`) |
| `n`, `p` | Next or previous commit; near the end more are read |
| `o` | Check the commit out, detached |
| `A` | Cherry-pick the commit onto the branch |
| `V` | Revert the commit with a new commit |
| `X` | Reset the branch to the commit: soft, mixed or hard |
| `l` | Open the Log menu |
| `g` | Read the log again from the top, keeping the commit you are on |
| `q` | Close the window |
| `C-s`, `C-r` | Search the text of the log, as in any buffer (with Evil on, `/` and `?`, and `n` is the next match, not the next commit); filter it by what a commit changed with the menu's `- s` and `- r`, or by its message with `- g` |

`o`, `A`, `V` and `X` work in a commit's own diff buffer too, and RET on a line of the status buffer's recent
commits shows that commit. Each asks first, with no first so that RET alone keeps things as they are. A cherry-pick or a revert of a **merge** first asks which parent is the mainline, the side that stays (Git's `-m`): the
parents are listed, first parent first, each as its short hash and subject, RET alone takes 1, and a number that is not a
parent's is not taken. The question that follows names the parent. Rust refuses a merge with no mainline, a number outside 1 to
its parents and a mainline for a commit that is not a merge. A hard reset
asks which kind (soft keeps every change staged, mixed unstages, hard discards), then says plainly that it **discards
every uncommitted change in your files and the index, and cannot be undone**. When Git refuses (a conflicting
cherry-pick, a checkout over changes) its reason is the message, and the repository is as Git left it, so a
conflict is resolved from the status buffer. Hooks are not run, nothing is signed, and no editor is started; a
repository whose own settings name a filter or a merge driver is refused for checkout, hard reset, cherry-pick and revert, as Git would
run that program: do it in a terminal. The status buffer and the log are read again afterwards.

## Branches

`b` opens the Branch menu. `- t` makes a new branch follow the branch it starts from; `- f` makes `b` a forced check out
(see below). Then, under Check out: `b` a local
branch (typed, with the local branches offered), `l` a local branch made from a remote one (it follows it), and `c` a new
branch, checked out; under Create `n` a new branch that you stay off and `s` a spin-off (the commits the branch checked out
has beyond its upstream move to a new branch, which is checked out, and the old branch goes back to its upstream; it must
have one); under Do `m` rename, `x` reset to (another branch is moved to a commit, `git branch -f`, after a question; the
branch checked out is reset as the log's `X` does it, asking soft, mixed or hard), `u` set the upstream (the
remote branches are offered, and `none` stops following one), `k` delete and `D` delete even if commits are lost; and `B`
the branch list. `k` on the row of a remote branch asks and then removes it on the remote, with a push run as a
process in `*vc-process*`; nothing is removed there without that question. A new branch asks its name and then what it starts from (empty is HEAD). The name is checked
by Git (`git check-ref-format --branch`) in Rust, and one that starts with a dash, is `HEAD` or is a shorthand such as `@{-1}`
is refused.

The list is `*vc-branches: <repository>*`, a table read from one `git for-each-ref` on a task: the local branches and then
the remote ones, each newest first, with the branch (`●` for the one checked out here, `◆` and the worktree's directory
for one another worktree has), its upstream (`none` when it has none), how far ahead and behind it is
(`↑2 0`, `0 ↓3`, `gone` for an upstream that is gone), its last commit and when. `s` sorts by the next column, `/` filters,
and the cursor begins on the branch checked out. As the canvas draws it, the table has a heading row for Local and one for
each remote (`▾ Local (4)`, `▾ origin (3)`); sorting and filtering keep each group together and a filter hides the heading
of a group it leaves empty. A heading row is no branch: `k` and the others ask for one there.

| Key | Does |
|---|---|
| `RET`, `o` | Check out the branch; for a remote branch, make a local one of the same name that follows it, and check that out |
| `c` | Make a branch and check it out |
| `m` | Rename the branch |
| `x` | Reset the branch to a commit (moves another branch, or resets the one checked out, asking how) |
| `u` | Set the upstream of the branch |
| `k` | Delete the branch, after asking; Git refuses one with commits no other branch has; on a remote branch, remove it on the remote |
| `D` | Delete the branch whatever its commits, after asking in plain words that they may be lost |
| `l` | Show the log of the branch (G6) |
| `/` | Filter the branches |
| `g` | Read the branches again |
| `b` | Open the Branch menu |
| `q` | Close the window |

Checking out forces only with `- f` in the menu, which asks first, saying every uncommitted change is thrown away
(`git switch --force`). Otherwise a change of branch over files you have changed is refused by Git and its reason is the message;
the repository is left as it is. `k` runs `git branch -d`: when Git says the branch is not fully merged, the message says so
and that `D` deletes it anyway; `D` is the only way to `-D`, and asks first, saying the commits may be lost for good. A
command of a task cannot ask, which is why the second question is a key of its own. A branch another worktree has checked
out is refused by Git. A repository whose own settings name a filter or a merge driver is refused for checking out, as for
the log. Hooks are not run, nothing is signed, and Git is told where options end before any name.

## Worktrees

`Z` opens the Worktree menu: under Create, `b` a worktree for a local branch, `c` one with a new branch (from HEAD) and `d`
one with a detached HEAD at a commit, each asking the path, which begins as a sibling of the repository named for it and the branch;
under This one, `g` visit (open its status buffer), `m` move (asks the new path; `git worktree move`), `L` lock (asks a reason;
`git worktree lock`, which keeps Git from removing or pruning it), `U` unlock, `k` remove, `K` remove even with changes and `P`
prune the stale; and `l` the list. The main worktree and the one this window is in are not moved, locked or removed from here.
A path is a full path or one from the directory the repository is in; it may not have `..` or `.git`, or lie in the
repository's git directory. The list is `*vc-worktrees: <repository>*`, a table of the path, the branch (`detached` and
the commit for none) and the state: how many files have changed or are untracked, `clean`, `main checkout`, `this window`,
`locked: why` and `stale: why`. RET on a row opens that worktree's status; `k` asks, `K` asks again and says that the changes
are lost. `k` runs `git worktree remove`: Git refuses a worktree with changes or files it does not know, a locked one and the
main one, and its reason is the message (with `K` pointed to for changes). `P` asks and then forgets the worktrees whose
directories are gone. The canvas also shows a worktree for a pull request; it is not built: it needs the pull request's commits
fetched, which nothing does yet (R1 to R4 only read a forge, and fetching a pull request's head is R5's check out, which the owner put on hold).

## Fetch, pull, push, merge and rebase

From the status buffer, `f` fetches, `F` pulls, `P` pushes, `m` merges and `r` rebases, each a menu with its arguments, and `$`
opens the process buffer. The head of the status buffer says how far the branch is from its upstream (`Upstream: origin/main  ↑1 ↓2`),
and while a rebase, a merge, a cherry-pick or a revert is going on, a line says which, the step (`step 2/5`) and its keys
(`r c` continue, `r s` skip, `r a` abort; `m c` and `m a` for a merge). The files in conflict are the Unmerged section.

| Menu | Arguments | Keys |
|---|---|---|
| `f` Fetch | `- p` `--prune` | `u` the upstream's remote, `e` another remote, `a` all remotes |
| `F` Pull | `- r` `--rebase`, `- f` `--ff-only`, `- a` `--autostash` | `u` the upstream, `e` a remote and branch |
| `P` Push | `- u` `--set-upstream`, `- h` run the pre-push hook | `u` the upstream (a branch with none asks for a remote and sets it: the first push), `e` a remote and branch, `f` force with lease |
| `m` Merge | `- n` `--no-ff`, `- f` `--ff-only`, `- a` `--autostash` | `m` a branch, `c` continue, `a` abort |
| `r` Rebase | `- a` `--autostash`, `- m` `--rebase-merges`, `- u` `--update-refs` | `r` onto a branch, `u` onto the upstream, `i` interactively, `c` continue, `s` skip, `a` abort |

Git runs on a task, never on the editor's thread, and writes into a buffer of its own so that its progress is seen as it comes
(`--progress`, read from stderr). `*vc-process: <repository>*` has an entry for each run: `▸`/`▾` to fold it, `✓` done, `●` going on or `✗`
failed, the command, how long it took and one line of what came of it (`3 new commits on main`, `rejected: the remote has commits you do not
have`, `stopped at 2/5 on a conflict`, or Git's reason). A run that went well is folded; one going on or failed shows its output.
The status buffer is read again when a run ends, and a run that failed or stopped shows the process buffer. It is shown in the other window and the keyboard stays where it was, as a run that ends never takes it; `$` goes to it, in that window if one shows it.

| Key | Does |
|---|---|
| `TAB`, `RET` | Fold or unfold the run at point; RET on a file in conflict opens it in the merge editor |
| `n`, `p` | The next and previous run |
| `C-c C-c` | On a run going on, stop it, after asking; on one stopped at a conflict, continue it, once its files are staged |
| `S`, `A` | Skip the commit a rebase stopped at, or abort the rebase or merge, each after asking |
| `r`, `l`, `f` | After a rejected push: pull with rebase from the same place and then push; fetch and show the commits they have; force with lease |
| `k` | Forget the runs that ended |
| `g`, `q` | The status buffer, leave |

A rejected push says what is wrong and offers those three. Forcing is `--force-with-lease` and never `--force`, and asks first, saying it
replaces the commits on the remote and that Git refuses if the remote moved since your last fetch (no is the first choice, so RET alone
keeps things as they are); when the branch on the remote has commits that are not here, it asks a second time and says they are deleted.
A push sends `HEAD` to the branch named, so a branch pushed under another name does not push the local branch of that name, and a branch
name with a leading `+` (which would force) is refused.

### Hooks of a push

A repository with a `pre-push` hook (the file, or a `hook.NAME` setting with `event = pre-push`) asks before its first push whether its
hooks run, with the question and the answers of a [commit](#committing): `y`, `n`, or `v` to read them first. One answer is kept
for commits and pushes. An answer given to a commit counts for a push only if the `pre-push` hook was among the hooks that question
named; otherwise a push asks again, and its answer holds for commits too. With `y` the push is as Git would make it and the hook's
output is in `*vc-process*`; a hook that fails stops the push, and the run says what the hook said last. This holds for a push to the
upstream, to another remote, forced with lease, after a pull, to a repository on another machine, and for deleting a branch of a remote,
which runs `pre-push` as `git push --delete` does. `- h` runs the hook for one push, whatever was answered. If the hooks of a repository on another machine cannot be listed, as
when there is no connection to it, nothing is pushed and the message says why. Vyne pushes no tags, and
creating a pull request pushes nothing.

With `n`, or whenever the hooks are off, a push of a repository that has a `pre-push` hook is stopped, with nothing sent, if the commits
going out add files of Git LFS: only that hook sends their contents. Push with `P - h`, or `git push` in a terminal. The files are known
by the pointer lines that the commits of `HEAD` add beyond the branches last fetched from the remote, so it cannot tell that an earlier
push left contents behind (`git lfs push --all <remote>` sends them), a branch the remote has that you have not fetched is counted as new,
and a pointer quoted in a file of your own looks like one. Nothing runs `git-lfs` for you. If the hook is Git LFS's and `git-lfs` is not
installed, `y` stops the push with the hook's own words.

How Git is run: the remote commands (fetch, pull, push) get `-c protocol.allow=never` and then `https`, `ssh`, `git` and `file` allowed one by
one (`ext::` stays off), no terminal prompt (`GIT_TERMINAL_PROMPT=0`; the askpass below stands for it), no editor
(`GIT_EDITOR=true`), no signing, no hook (except those of a push you have said to run, which also keeps your signing settings) and no submodule or upkeep run, and `--end-of-options` before a remote or branch name; a name that
starts with a dash, has a line break, NUL or `..`, or a remote that `git remote` does not list, is refused. A remote command is refused,
saying why, when the repository's own settings name `core.sshCommand`, `core.gitProxy`, a `credential.helper`, a remote's `uploadpack`,
`receivepack` or `vcs`, or a `url.….insteadOf` that leads to `ext::`, whether set in the repository's config or in a file it includes; your own
Git settings run as usual. Pull, merge, rebase, continue, skip and abort are refused when the repository's settings name a filter or a merge driver.
Passwords and passphrases are asked for in the editor. For its own remote commands only, Vyne sets `GIT_ASKPASS` and `SSH_ASKPASS` to
`vyne` (with `VYNE_ASKPASS=1`, so that the one argument is the question) and `SSH_ASKPASS_REQUIRE=force`; Git and ssh run `vyne askpass`,
which asks the running editor, and the editor opens a prompt that shows dots, with the question Git or ssh gave (cleaned of control
characters). Your ssh-agent and credential helper are still tried first. The secret is typed only there: it is never kept in the prompt
history, a buffer, a message, `*vc-process*`, a log, a file or any command line, goes back only on `vyne askpass`'s standard output, and
is overwritten in Rust once handed over (a Scheme string and the protocol's frame while it travels cannot be). `C-g` cancels, and the
run fails with Git's own words. The editor and `vyne askpass` talk over the server's socket, which must be in a directory only you can
enter; if it is not, or if the path of `vyne` has a space or a character a shell would read, the old behaviour stays (no prompt, the run
fails saying it needed one). No URL's user or password is shown. A file in conflict opens in the merge editor (see Merge conflicts).

## Interactive rebase

`r i` rebases interactively. In a log (or a commit's diff) the commit at point is the base, the commits after it being the ones rebased; elsewhere it asks
for a branch or a commit: choose a branch, or type any commit, such as `HEAD~2`. A buffer `git-rebase-todo` opens with a line for each commit, oldest first (merges are left out, as Git does, unless `- m` is on, below):

```
# Rebase 5 commits of m9-git-jj onto main · oldest first
pick a41c2e9 feat: the vc status buffer
fixup 3e91a0c wip: does not build
reword 5c19e02 fix: run status on a task
pick 7be0d11 test: status does not wait for Git
drop c1e0b7d debug prints
```

The todo takes the window, and the keys with it, and its mode line names the repository and the commits it was opened with. The verb of each line has its face (a stop, `reword` and `edit`, is warm; `squash` and `fixup` are blue; `drop` is red; `pick` is plain) and the commit's id has the face of ids. The comment lines under the todo are Git's text, so they do not follow the line the cursor is on; keep them short for a window of 100 columns.

| Key | Does |
|---|---|
| `p`, `r`, `e`, `s`, `f`, `d` | Put pick, reword, edit, squash, fixup or drop on the line at point |
| `F`, `c` | Put `fixup -C` or `fixup -c` on it: folded into the commit above, with this commit's message instead of the upper one; with `-c` the message opens in the commit buffer to be changed |
| `M-p`, `M-n` | Move the commit up or down |
| `RET` | Show the commit in a diff buffer beside |
| `u` | Undo the last change |
| `t`, `C-c C-t` | Type in the todo as text, and back to the keys |
| `C-c C-c` | Check the todo and start the rebase |
| `C-c C-k` | Leave, with nothing run |

Typed text is read, not trusted. When the rebase is started, Rust checks every line: a blank line or a `#` comment, or one of the six verbs (or its letter)
and the hash of a commit of the range, by four or more letters, on one line only; a `fixup` may have `-C` or `-c` before the hash, and nothing else may. Everything
else is refused with its line and why: `exec`, `break` and any other verb, a hash that is not one of the commits, and a `squash` or `fixup` with no commit above it.
The lines of a rebase of merges are checked as well, and are not run as they are typed: `label name` (letters, digits and `- _ .`, once each), `reset name` (a label made above),
`merge -C commit name...` (a merge of the range, the labels made above; `merge -c`, which would open an editor, is refused) and `update-ref refs/heads/branch` (a local branch
other than this one whose tip is a commit of the range). What you
typed after the hash is not kept: Git is given the commit's own subject. A line you delete drops that commit. The checked todo is written to a file in a
directory only you can enter, and Git is started with `GIT_SEQUENCE_EDITOR` set to `/bin/cp -- <that file>`, which copies it over Git's own todo; no shell
text is built from what you typed. The file is checked again as the command is built, and a repository whose settings name a filter or a merge driver is refused, as for any rebase.
The run is an entry in the process buffer, like the others.

A reword stops the rebase at that commit (Git is given it as an edit, as no editor can run inside the rebase) and Vyne opens the commit's message by itself, in the
commit buffer that `c w` uses, with the entry saying so. `C-c C-c` there amends the commit's message (and only that: the commit's changes are not touched) and
goes on with the rebase, as `r c` does, and `C-c C-k` leaves the message as it is and goes on. Vyne knows which stops are rewords from the todo it checked:
a stop at a commit the todo marked `edit` is an ordinary stop, for `c a`, `c w` and `r c` as before. A conflict at a reworded commit stops first as any conflict does;
once it is staged and `r c` goes on, the message opens. A squash stops the same way once its chain is folded (Git is given the squash as a `fixup`
and a `break` after the chain, as no editor can run inside the rebase) and opens the joined message, the commit's own and then each commit folded
into it, in the commit buffer: `C-c C-c` amends it and goes on, `C-c C-k` goes on with the commit's own message.
A `fixup -C` needs no stop: Git replaces the message itself. A `fixup -c` stops as a squash does, with the folded commit's message in the commit buffer; a squash that
follows a `fixup -C` or `-c` joins its message to that one, not to those before it.

With `- m` (`--rebase-merges`) or `- u` (`--update-refs`) in the menu, the todo is Git's own for them, as Git would write it, so that the shape is kept: `label onto`, `reset`
and `label` lines that bring each branch back to where it began, `merge -C <merge> <label>` for each merge it remakes, and `update-ref refs/heads/<branch>` after the commit
each other branch pointed at, which the rebase moves along with the commits. The lines are coloured like the verbs, and the mode line counts a merge among the commits.
Vyne makes it by running Git with an editor that copies the todo out and fails, which ends the rebase before anything is changed, so Git needs a clean working tree for it and
says so if there are changes; the help Git adds under the todo (which names `exec` and the others) is left out. Keep the lines in order: a `reset` or a `merge` names a label made above it.
A conflict stops the rebase as it does for `r r`: fix the files, stage them and `r c`; `r s` skips and `r a` aborts. The status buffer says `(interactive)` on its Rebasing line.

## Stashes

`z` is the stash menu. `- u` (`--include-untracked`) and `- k` (`--keep-index`) are its arguments; `z` stashes the changes now (asking for a message, which may be
empty), `l` opens the stash list, and `a`, `p`, `k` and `b` apply, pop, drop and branch from a stash: the one at point in the list, or one asked for.

`*vc-stashes: <repository>*` lists the stashes (`stash@{0}`, its message and its age: `2 min ago`, `3 h ago`, `yesterday`, `5 days ago`, then the date; the mode line says the repository and how many) with what the one shown holds below: its branch, how many files, the lines
added and removed, the untracked files it keeps, whether it kept what was staged apart, and each file with its changes. Only the changes to tracked files are drawn, up to 400 lines.

| Key | Does |
|---|---|
| `a` | Apply the stash, keeping it |
| `p` | Pop it: apply it and drop it |
| `k` | Drop it, after a question that says it cannot be undone and has no as its first answer; the entry says which commit it was |
| `b` | Make a branch from it (asks for the name): Git applies the stash there and drops it |
| `z` | The stash menu |
| `RET`, `M-n`, `M-p` | Show the stash at point; the next and the previous stash (the arrow keys and `C-n`, `C-p` do the same) |
| any motion | The preview follows the cursor: a click, a page, `M-<`, a search or any other move that brings it to another stash's row shows that stash (`cursor-moved-hook` starts a task that does it) |
| `g`, `q` | Read the list again, leave |

Each is a run of the process buffer. An apply or a pop that conflicts with the files says so, leaves the conflicted files in the working tree and lists them
under the entry, and a pop keeps the stash. A stash is only given to Git as `stash@{N}`, with N a position of the list as it is when the command is built;
nothing typed reaches Git as a ref. Stashing, applying, popping and making a branch are refused when the repository's settings name a filter or a merge driver.
The status buffer has a Stashes section, folded like Recent commits (`▸ Stashes (2)`): TAB opens it to `stash@{0}`, its message and its age, and RET on one
opens the stash list at that stash. The rows are no change, so `s`, `u` and `k` leave them alone.

## Merge conflicts

RET on a file under Unmerged in the status buffer, or on a conflicted file in `*vc-process*`, opens the merge editor. Vyne builds the conflicts from Git's stages 1, 2
and 3 (the common ancestor, ours and theirs), not from the markers in the file, so the three sides are always the ones Git has. The file read is the work tree's:
what you edited before opening is the Result you start from.

The top window holds three read-only panes for the conflict at point: ours (`HEAD` and its commit), the common ancestor and theirs (its commit and branch), each with
the conflict's lines in its colour, three lines of context either side in no colour, and the words that differ underlined (against the ancestor). The panes follow the
cursor into any conflict. During a rebase ours is the side it is onto, named by its branch if Git says so, else by its hash. The header reads `Rebasing X onto Y · 2/5 commits ‹ conflict 2 of 3 ›`. Below it is
the Result, which you can edit by hand: the lines a choice took are tagged `ours` or `theirs` in the margin in plain quiet text (drawn over the text, never written), a conflict you have not chosen keeps its markers with a note beside them, and the mode line says `2 conflicts left · 2 files unmerged`.

| Key | Does |
|---|---|
| `M-n`, `M-p` | The next and the previous conflict left in the Result |
| `C-c m` | The conflict menu: `o` ours, `t` theirs, `b` both (ours first), `n` neither for the conflict at point; `O`, `T`, `B`, `N` for every conflict left; `C-c C-c` marks resolved |
| `C-/` | Undo the last choice or edit (it is the buffer's own undo) |
| `C-c C-c` | Mark resolved: write the Result and stage it with `git add`; when no file is left unmerged, offer to continue the rebase or merge |
| `C-c C-k` | Leave: the file stays unmerged and as it is on disk; asks first if the Result has unsaved choices or edits |
| `C-c C-r` | Draw the panes and the margin again |

Nothing is written or staged until you mark resolved. If conflict markers are still in the Result, the question says how many conflicts are still between
markers and on which lines, and the answer is no unless you type yes. The Result is written to a temporary file in the file's directory and renamed over it, keeping the file's
mode and its line endings, and only for a path Git lists as unmerged and that lies inside the work tree; the repository's settings naming a filter or a merge
driver refuse the write and the staging. A conflict that is not a text conflict (a file deleted on one side, a file added on both, a rename, a binary file, a file over 4 MiB) is not opened in
the merge editor: RET on it opens the conflicts buffer instead, which says what each side did and has a key for each way out. Reading the stages and staging run on a task, so a big file does not stop the editor.

## The conflicts buffer

`C` in the status buffer (or `C-x g C`) opens `*vc-conflicts: <repo>*` with every file Git lists as unmerged, as one row each with its kind, and a card under each one that is not a
conflict of text. The header reads `Rebasing X onto Y · N conflicts` (or `Merging …`), the mode line `N conflicts · M resolved`, and the key bar says what is possible at point.
Vyne classifies each path from its stages, not from the markers: `modified by both` (opens in the merge editor), `added by both`, `deleted by them`, `deleted by us`, `renamed`
(found with Git's own rename detection, with the file it was renamed from) and `binary` (by Git's attributes, a NUL in the first 8000 bytes, or a file over 4 MiB). A card says what
each side did: its size and, for an image, its dimensions (PNG, GIF, BMP and JPEG are read from the header), how many lines a side changed, and the commit that deleted or renamed it.

| Key | Does |
|---|---|
| `RET` | Open the conflict: the merge editor for a conflict of text, else the file |
| `o` | Take ours: keep our file, or delete the path if we have none |
| `t` | Take theirs: take their file, or delete the path if they have none |
| `e` | Keep the side that has the file, stage it and open it to edit |
| `d` | Show what the side that has the file changed from the common ancestor |
| `n`, `p` | The next and the previous conflict |
| `g` | Read the conflicts again |
| `C-c C-c` | Continue the rebase or merge, once no file is left (offered by itself after the last one) |
| `A` | Abort the rebase or merge, after asking |

Taking a side checks the file out of that stage (`git checkout --ours` or `--theirs`) and stages it; a delete is `git rm`. Every path goes through the checks of the merge editor: it must be a path
Git lists as unmerged and lie inside the work tree, a repository whose settings name a filter or a merge driver is refused, and nothing is forced. **A delete or a take that loses our changes asks
first, in words that say which side's version goes and how many lines it changed, and the answer is no unless you type yes.** RET on a file that is not text in the Unmerged section or in
`*vc-process*` opens this buffer, with the cursor on that file.

## Git mergetool

The conflicts buffer shows the lines that make Vyne Git's merge tool, and they are these (Vyne never changes your Git configuration; you run them once):

```
git config merge.tool vyne
git config mergetool.vyne.cmd 'vyne mergetool "$BASE" "$LOCAL" "$REMOTE" "$MERGED"'
git config mergetool.vyne.trustExitCode true
```

`git mergetool` then opens each conflicted file in the merge editor of the running Vyne window, and `vyne mergetool` (see [running](running.md#the-server)) waits. The three versions are read from
the files Git made, and Result starts from MERGED as Git left it. `C-c C-c` writes MERGED (whole or not at all, no `git add`: Git stages it when `vyne mergetool` exits 0) and `C-c C-k` leaves it,
so the command exits 1 and Git says the file is unresolved. The editor says `git mergetool` in its mode line. The four paths must be plain files, not links, and MERGED must lie inside a work tree outside `.git`;
the answer goes through a private directory made for the one call. If no window is open, one is asked for; if none can be, the command says so and exits 1.

## Blame

`C-x v g` (or `M-x vc-blame`) blames the file in the buffer you are in. Each line gets, in a margin before its text, the commit, author and age of the change that last
touched it: `7be0d11 ada 40 min ago #219`, each part in its own face (the hash as ids are, the age and the line number quiet, the pull request as a link), and the line's number after it:
Vyne's own line numbers are off while blame is on, so that the number stands right of the margin, as in the design. Only the first line of a run of lines from one commit says it; the lines after it have a blank margin of the same width. The age is
`just now`, `40 min ago`, `3 h ago`, `yesterday`, or the date (`2 Dec`, with the year if it is not this one); days are those of UTC. The pull request shows when the commit's subject names
one: `(#219)` at its end or `Merge pull request #219`. Vyne never asks a forge for it per line. Under the line the cursor is on, three rows say what the commit was: its hash, author, age and pull request, its subject, and the keys that apply. The keys shrink to the width of the
window: `RET shows the commit · p opens #219 · b blames the line before it`, then `RET commit · p #219 · b before`, then `RET commit · b before`, then `RET commit`.

`git blame --porcelain` is read on a task (no `-M` or `-C`; Git follows the file through renames as it does), and the text of the buffer is what is blamed, so the lines you changed and
have not committed, saved or not, say `not committed`. A file that is not in a commit yet has no blame, which the message line says. While blame is on the buffer is read-only; `q` gives
it back as it was. The margin and line numbers are drawn for the 800 lines about the cursor and follow it. A window that wraps its lines does not show the margin.

| Key | Does |
|---|---|
| `RET` | Show the commit of the line, as the log does |
| `p` | Open the pull request its subject names, as a review; if the subject names none, it says so |
| `b` | Blame the file as it was before that commit (the commit Git says the line came from), in a buffer named `<hash>:<path>`; `b` there goes further back. The cursor lands on the line you came from where that version still has it (the nearest line of the same text, else the same line number) |
| `B` | Back to the file as it is, closing the older versions |
| `n`, `N` | Move to the next or previous run of lines by another author |
| `c` | Copy the full hash of the commit |
| `q` | Leave blame |

The mode line says `blame`, and, in an older version, `as of <hash>`. A line that is not committed has no commit to show or to go before.

## Bisect

`B` in the status buffer or the log (and `C-x v B` in any file of a repository) is the bisect menu, and `C-x v b` shows the bisect going on. Git does all of it, as a process whose output is
in the process buffer (`$`): `git bisect start`, `bad`, `good`, `skip`, `run` and `reset`. In the log, `B b` and `B g` mark the commit at point bad or good; the first mark starts the
bisect, and the second, of the other kind, makes Git check out a commit in the middle. From the status buffer the menu asks which commit. Marks are told in the terms the bisect was
started with if it was started in a terminal with `--term-old` and `--term-new`. Only one operation goes on at a time: a bisect is refused while a rebase or merge is going on, and
it is refused when the repository's settings name a filter or a merge driver.

`*vc-bisect: <repository>*` shows it: `Bisecting:` the good and bad commits and the branch it started on, `Left:` how many commits are in the range and about how many steps, `Run:` the command run
at each step, and the range, newest first, with each commit tagged `bad`, `skip`, `testing` (the one checked out) or `good`, or untagged (`bad` red, `good` green, `testing` warm, `skip` quiet; the commits' ids have the face of ids, the three names are quiet and the count left is warm). The status buffer says `Bisecting: N left, about S steps` as it says
`Rebasing:`, and the mode line `bisecting ~S steps`. When Git has found it, the buffer says `Bisected: <hash> is the first bad commit` and its subject, and `RET` shows it.

| Key | Does |
|---|---|
| `g`, `b`, `s` | Mark the commit that is checked out good, bad or skipped (before a good and a bad commit are marked, asks which commit) |
| `r` | Ask for a command and run it at each step with `git bisect run`; its exit status is 0 for good, 125 to skip and 1 to 127 for bad. The command is yours, run by the shell as typed |
| `x` | Reset: end the bisect and go back to the branch it started on, after a question (yes is the first answer) when that moves off the commit checked out |
| `l` | Show the log |
| `RET`, `n`, `p` | Show the commit at point; move between commits |
| `G`, `q` | Read it again, leave |
| `?` | The bisect menu |

## Jujutsu

A repository with a `.jj` (colocated with Git or not) is read and changed with Jujutsu, and Git is never run in
it: `C-x g` opens `*vc: <repository>*` in the mode "Jujutsu status". The stage, discard, commit, branch, stash,
worktree, merge, rebase and bisect keys are Git's, and say so plainly (`That is a Git action and this is a Jujutsu
repository...`) instead of running anything. Reading never takes a snapshot of the working copy (`jj
--ignore-working-copy`, with no configuration of its own but your `user.email`, so that `mine()` works), so the status
is the working copy as it was last snapshotted; `g` takes a snapshot and reads again, and is the only read that does.
`G` reads again without one.

It begins with `Working:` (the change id with its shortest prefix set apart, the commit id, any bookmarks, and
`(no description set)` when there is none), `Parent:`, and a note that says it is colocated and not snapshotted. Then
come `▾ Changes in @ (N)`, whose files fold as Git's do (TAB, with the hunks drawn the same way; a merge change is shown
against the automatic merge of its parents and a renamed file as a new one), `▾ Conflicts (N)` (`2-sided c.txt`; `RET`
resolves a 2-sided one in the [merge editor](#jujutsu-conflicts-and-the-diff-editor)), and `▾ Log mine() | trunk()` with the graph drawn as
`jj log` draws it: `@` the working copy, `○` a change, `×` a conflict, `◆` an immutable one. The log is read a page at a
time: `~ (older changes are read as you scroll)` ends it, and going down with `C-n` or the arrow, or `M-n`, reads the
next page. `RET` on a change shows it (its author, description and diff) in a buffer of its own. The mode line says
`xk @ on m9-git-jj` (the working change's prefix and the bookmark it, or its parent, has) and `1 conflict`.
The change marks of a file (M27) are read, in a repository of Jujutsu, from the difference between `@` and its parent; a
file made since the last snapshot is untracked until a snapshot (`g`) takes it in.

| Key | Does |
|---|---|
| `d` | Describe the change at point (the working copy if the cursor is on a file): opens the message buffer, and `C-c C-c` runs `jj describe --message`; lines that start with `#` are left out, `C-c C-k` leaves it |
| `n` | New change on the change at point, or on the working copy |
| `s`, `t` | Squash the change at point into its parent; into a change chosen from the log |
| `m`, `S` | Mark the file at point for a split; split the marked files (or the file at point) off the working copy into a change of their own, with a message written as for `d` |
| `i` | Split the change at point (the working copy if the cursor is not on one) in the [diff editor](#jujutsu-conflicts-and-the-diff-editor): choose by line, hunk, syntax item or file what is the first change. `?` then `I` does the same for `jj squash -i` |
| `RET` on a conflict | Resolve it in the merge editor (`jj resolve --tool vyne`), if it has two sides |
| `e` | Edit the change at point: it becomes the working copy |
| `a` | Abandon the change at point, after asking |
| `r` | Rebase (`jj rebase`): a menu whose switches choose what moves (`- s` the change and its descendants, `- b` its whole branch; the change alone by default, `-r`) and where (`- A` after, `- B` before; onto the destination, `-d`, by default); `r` then asks for the destination, chosen from the log, and asks once more before it runs as a visible process (`u` undoes it) |
| `b` | Bookmarks: `c` create at the change at point, `m` move one to it (backwards too: `u` undoes), `d` delete (asks), `t` follow a remote one, `u` stop following |
| `f` | `jj git fetch`: the one remote, or the one chosen, or all |
| `P` | `jj git push`: choose the remote and the bookmarks (what jj pushes by itself, all, or one); the question lists every bookmark that moves and how (add, forward, backward, sideways, delete) and a push that replaces commits on the remote is asked about again. A repository whose own settings name a program to reach a remote is refused, as for Git. Jujutsu runs no Git hook, so nothing here asks about `pre-push` and no file of Git LFS is uploaded |
| `u`, `o` | Undo the last operation, after asking what it was; show the operation log (one line each, a commit id in a description cut to 12 digits): there `u` undoes the last and `r` restores the repository to the state after the operation at point, each after a question, and `g`, `n`, `p`, `s` and `q` read again, move, go to the status and leave |
| `w` | The workspaces: `a` adds one in a folder, `k` forgets the one at point (asks); the folder is left as it is |
| `?` | A menu of all of these |
| `$` | The runs of Jujutsu, as for Git |

Each of these is a run you can read in `*vc-process: <repository>*` (`Jujutsu in ...`), with the command and the output it
printed, and a message goes to jj as one argument, never through a shell. Writes use your own jj configuration, so your
name, email and signing are used; they are run with no pager, colour, editor or terminal prompt, and `jj git` commands that reach a
remote ask for a password or passphrase in the same prompt of dots as Git's, through `vyne askpass`.

### Jujutsu conflicts and the diff editor

**Conflicts.** `RET` on a line of `Conflicts` that is 2-sided runs `jj resolve --tool vyne <path>` as a visible process, and the
[merge editor](#git-mergetool) opens in the window on it: Ours is jj's left side, Theirs its right side and Base the common
ancestor, each named as jj names it in the conflict markers (the change's short id and the first line of its description, such as
`wkptsyol "left"`). `C-c C-c` writes the result into the file jj made for the tool and `vyne mergetool` exits 0, so jj takes it as
the resolution; `C-c C-k` leaves it, the tool exits 1 and jj stops with the conflict as it was. The mode line says `jj resolve`. A
conflict with three or more sides is not opened: `RET` says plainly that only 2-sided conflicts open in the merge editor, and
that it is left for `jj resolve` in a terminal. Binary files and links are left for the terminal too.

**Diff editor.** `i` (and `I` in the `?` menu, for `jj squash -i`) runs `jj split --interactive --tool=vyne` on the change at
point; `vyne diffedit LEFT RIGHT` (see [running](running.md#the-server)) asks the running window for the buffer `*jj split: xk*`
(`xk` is the shortest prefix of the change's id) on the two directories jj made, and waits. The buffer shows, as a tree with
check states, the files, the items Tree-sitter names in them (a function, a type, an `impl`, a Markdown section) and the changed
lines: `[x]` chosen, `[ ]` not, `[~]` partly. What is chosen is the **first change** of a split, or what a squash moves into its
parent. `TAB` switches between choosing **by syntax items** (the default: lines are grouped by the smallest named item that
holds them) and **by lines** (grouped by hunk, with the hunk's `@@` line).

| Key | Does |
|---|---|
| `SPC` | Choose or unchoose the line at point; on a file, item or hunk line, all its lines |
| `o` | The item at point: all the lines it changes. `O` widens to the item around it, and again, up to the file |
| `h`, `f` | The hunk at point; the whole file |
| `a` | Everything, or nothing if everything is chosen |
| `TAB` | Lines / syntax items |
| `RET` | Fold the file, item or hunk; on a line, choose it |
| `n`, `p` | Next and previous item (hunk, in the lines view) |
| `C-c C-c` | Write the choice into the change and let jj go on. Refused with nothing chosen, and for a split with everything chosen (nothing would be left for the second change) |
| `C-c C-k` | Cancel (asks if something is chosen): `vyne diffedit` exits 1 and jj stops, changing nothing |

Below the tree a summary says what each change will get, with the files, the lines and the names of the items: for a split,
`First change` (it keeps the original change id and `will need a description`) and `Second change` (it keeps the description).
A split is run with an empty message for the first change, so that no editor is asked for; `d` describes it afterwards.

How a file is chosen: a file with a grammar by item, hunk or line; one with **no grammar** by hunk or line (it is shown with
`no grammar`); an **added** or **deleted** file by line, or whole with `f` (nothing chosen of an added file leaves it out of
the first change; everything chosen of a deleted file deletes it); a **binary** file, a **link**, a file **over 4 MiB** or
with too many changed lines, and a **mode change** only whole (one line, `~`). A file with a mode change and other changes
takes the new mode only if all its changes are chosen. The patch that chooses lines is exact about the end of a file with no
final newline, and about `CRLF` line ends. What jj leaves as `JJ-INSTRUCTIONS` is not a file of the change.

The tool is given on jj's command line, never in your configuration, and your jj and Git settings are never changed:
`--config=merge-tools.vyne.program="<the running vyne>"` and `merge-args` (`["mergetool", "$base", "$left", "$right",
"$output"]`) or `edit-args` (`["diffedit", "$left", "$right"]`). jj itself does not read the two trees' root, the change or the
sides' names to the tool, so Vyne's own run passes them in `VYNE_JJ_*` variables and its own socket in `VYNE_SOCKET`. To use the
diff editor from a terminal, `jj split -i --tool vyne` needs the same two settings (or your own `[merge-tools.vyne]` table); the
buffer then has no change in its title. `vyne diffedit` takes absolute directories only, refuses a link that points out of
them, and writes only inside RIGHT, never through a link, a file at a time (a temporary file beside it, renamed over it).

## Committing

`c` opens the Commit menu. Its switches are `- a` (stage all modified files), `- s` (add
Signed-off-by), `- n` (skip hooks) and `- e` (allow an empty commit). `c` makes a commit and
`e` extends the last one with what is staged, keeping its message. `a` amends it and `w` rewords it, both
starting from its message. `f` and `s` make a fixup or squash commit for one of the recent commits you
choose.

The message opens as `COMMIT_EDITMSG` with the staged changes beside it. Lines that start with
`#` are left out. `C-c C-c` commits, `C-c C-k` leaves it and keeps the text for the next `c c`,
and `M-p` puts in the message of an earlier commit. Git runs as a process whose output is in `*vc-process*`;
if the commit fails, that is shown and the message is kept.

The first time you commit in a repository that has hooks (files, or `hook.NAME.command` settings), Vyne asks whether to run them: `y` runs
them as Git would, `n` commits without hooks and keeps them off for that repository, and `v` shows them
first. A push [asks the same](#hooks-of-a-push) and shares the answer. The answer is kept for the repository in Vyne's data directory (the setting `project-state-directory`, as bookmarks are),
whatever `save-history` says, so it is asked once and remembered between runs. `- n` skips them for one commit. In the message
the status line counts the summary line out of 72, and the key bar names `C-c C-c`, `C-c C-k` and `M-p`.

The status ends with the ten most recent commits, folded until you press `TAB` on them.

A hunk is staged as a patch that Git checks before it applies it. If the file has changed since the buffer was read, or is binary, it says so and does nothing: press `g`, or act on the whole file.

New and deleted files are staged by hunk and by lines too. A file Git does not know is first made known with no content (`git add -N`, intent to add), so its lines are staged as any file's are; it then shows under Unstaged changes as `new file` with what is left. Unstaging all of a new file's lines takes it out of the index and it is untracked again. A deleted file's lines can be staged, some at a time: the last of them stages the deletion. Once a deletion is staged, its hunk cannot be unstaged, and the hunk of a deleted file cannot be discarded, as neither the index nor the working tree has the lines: use the file's row (`u` or `k`).

The Trash is the user's `~/.Trash` on macOS and the freedesktop trash (`~/.local/share/Trash`, with its `.trashinfo` note of where a file came from) elsewhere. A file is renamed into it, never copied, so it must be on the same disk as the repository and the program must be allowed to read the Trash (macOS can refuse this in its privacy settings); if any of that fails, `k` asks twice and deletes for good, as it did before. The setting `vc-trash` chooses: empty for the system's, `none` for no Trash, or a directory to use as one. `k` on a staged section, or a staged new file, takes the new files to the Trash too, after one question.

To act on only some lines of a hunk, set the mark (`C-SPC`) and move so that the region touches those lines, then press `s`, `u` or `k`: only the changed lines the region touches are staged, unstaged or discarded (`k` asks first, saying how many). The region must lie in one hunk. A line that ends the file without a line break cannot be staged apart from the lines after it: choosing a line after it stages the change that gives it a break as well.

The package is `vc`; remove it from your [packages](packages.md) and the rest of Vyne is
unchanged. The [keys](keys.md#version-control) lists the commands.

## Reviewing a pull request

`R` in the status buffer opens the pull request of the current branch from its forge: GitHub
GitLab (a merge request there), or Forgejo and Gitea (Codeberg and others), at github.com,
gitlab.com or codeberg.org, or at a host named in the `forge-hosts` setting, as
`host=github`, `host=gitlab`, `host=forgejo` or `host=gitea` pairs separated by commas; `@` asks
for a number instead. The buffer, `*vc-diff: #214*` (`!87` on GitLab), begins with three lines: the number,
title, state and forge (`#214  M9 G1: the vc package's status buffer  open  GitHub github.com/owner/vyne`;
`!87` on GitLab), the branches, the author and the size of the change, and the checks in one
line (`✓ 7  ✗ 1 clippy  ● 1 running`). Under them `▸ details` holds a card (reviewers, labels,
the checks counted and whether it can merge), the description and the commits (and how many came
after your last review); `RET` opens it. Then comes
each file, `▾ path  ✓ viewed` or `▾ path  ○ not viewed · 2 threads`, with its changes, and the
review threads as lines of the buffer right under the line they are on (the last of a range):
the author and when (`A ada  on lines 41–42 · 2 hours ago`), the text, and the replies under
it. Your pending comments and replies are in the same place, marked `pending`. A resolved thread
is one line, `▸ ✓ Resolved · ada on line 43 · 2 comments  RET opens`; an outdated one is listed
under its file's heading as `on line 12 of an earlier push · outdated`. The mode line says how
many comments are pending, how many files you have viewed, and how many threads are open,
resolved and outdated.

| Key | What it does |
|---|---|
| `n`, `p` | The next and previous thread |
| `]`, `[` | The next and previous file |
| `RET`, `TAB` | Open or shut the thread, the file's changes or the details at point |
| `h` | Hide the resolved threads, or show them again |
| `o` | Open the pull request on its page (in Vyne's browser or the system's, asked) |
| `g` | Read it again |
| `B` | Add the suggestion at point to the batch, or take it out; `C-c C-a` applies the batch |
| `m` | Step through the commits, one at a time (`n`, `p`; `A` goes back to the whole pull request) |
| `w` | Show only what changed since your last review, or the whole pull request again |
| `K` | The checks, with logs: RET reads one, `n` and `p` go between errors, RET on a place shows it in the diff, `R` re-runs the failed ones once you say yes (GitHub and GitLab) |
| `?` | Everything a review does, as a menu |

The card names the reviewers (`A ada ✓ approved`, `B ben ● requested`), the labels and whether
the pull request can be merged, in the forge's words. A pull request that cannot be read shows what
went wrong on a card, with `r` to try again, `l` to sign in again and `q` to leave. When no token is found, a sign-in screen takes the
review's place: the four forges (the one of `origin` marked, with what its tool says), then the ways, `g` (what the tool
runs, said in the message line to run in a terminal), `t` (a token kept in the keychain), `r` to read again and `n` or `C-g`
for not now: the tool's own sign-in (`gh auth login`, `glab auth login`, `tea login add`), a variable
(`VYNE_FORGE_TOKEN_GITHUB_COM`, or `GH_TOKEN` for github.com) or the system keychain. Vyne takes no
token typed or pasted into it.
| `q` | Leave |

Vyne signs in with the token of the `gh` tool (GitHub) or the `glab` tool (GitLab,
`glab auth login --hostname HOST`) if it is signed in, else one kept in the system keychain
(service `vyne-forge`, account the host). The token is
only sent, with its requests, to the forge's own address, and is never shown or saved by
Vyne. The text of a pull request cannot run anything or fetch anything.

### Writing a review

Nothing is sent to the forge unless you press the key for it.

| Key | What it does | Sent |
|---|---|---|
| `c` | Comment on the line at point (or the lines of the region): a buffer opens, headed `New comment · file lines A–B · goes into your pending review on #N`; `C-c C-c` adds the comment to your pending review, `C-c C-k` cancels and keeps the text, which is there again when you comment at the same place | nothing |
| `r` | Reply to the thread at point (any line of it), the same way | nothing |
| `d` | Remove the pending comment or reply at point, after asking | nothing |
| `R`, `x` | Resolve the thread at point (any line of it), or reopen it, after asking | at once |
| `v` | Mark the file at point viewed, or not viewed | at once |
| `C-c C-s` | Open the submit screen | nothing |

`c` and `S` need a line of changes: on a thread's own lines they say so, and `r` replies there.

**The submit screen**, `*vc-review: #214*` (`!87` on GitLab), says what is going: the forge,
the pull request, the branch with its head and checks, how many comments and replies are
pending ("not yet seen by others"), how many files you have viewed, and the threads. Under
it are the pending comments (`RET` goes to one in the review, `k` drops it after asking), the
files, and the summary message, which `e` (or `RET` on it) writes in a buffer.

| Key | What it does | Sent |
|---|---|---|
| `c` | Submit as a comment | the replies, then the review |
| `a` | Approve | the same, as an approval |
| `x` | Request changes (on GitLab `u` unapproves and needs a summary: GitLab has no such state) | the same |
| `e` | Write the summary | nothing |
| `C-g`, `q` | Close, keeping everything pending | nothing |

Nothing is sent until you choose `c`, `a` or `x`; if sending fails, the pending review is
kept.

A comment is on a line of the new text (an added or an unchanged line) or of the old (a
removed one); on a heading there is none. Your pending comments are drawn under their
lines, marked "pending", and the submit screen says how many will go. They are
kept in a file in the repository's Git directory, `vyne/review-OWNER-REPO-N.json`, only
you can read it, and it holds no token: a restart finds them again. Submitting sends each
reply at once and then your comments as one review of the commit you began on, so GitHub
places them there even if the pull request has moved, which Vyne says. If GitHub refuses it
(a line that is not in the diff, a request for changes without a summary), the pending
review is kept as it was and the reason GitHub gave is shown in the buffer; when it goes,
the file is removed and the pull request is read again. Forgejo and Gitea work the same way, with differences below.

### On GitLab

The same keys work, with these differences, which the screens say where they matter:

- GitLab has no review that holds comments until it is submitted. Submitting sends each
  reply at once to its discussion, then each comment as a new discussion on its line (or
  lines, for a range) of the diff you began the review on, then the summary as a note.
  If one is refused, those already sent are not sent again when you submit again.
- *Approve* posts the summary as a note, if there is one, and approves the commit you
  reviewed. GitLab refuses it if the merge request has moved on since.
- GitLab has no "request changes" state. That choice posts the summary, which it needs,
  as a note and removes your approval, if you gave one.
- Notes on the whole merge request, not on a line, are shown under "Discussion", and can
  be replied to. A thread that is not resolvable (a plain comment) cannot be resolved.
- GitLab keeps no record of which files you viewed. `v` still marks a file viewed, but
  Vyne keeps the mark with your pending review (in the same file, nothing is sent), so it
  is only on this repository, and it stays after you submit.
- "Since your last review" counts the commits after the version of the merge request
  that was current when you last approved or wrote a note; if that cannot be told, it
  says unknown.

### On Forgejo and Gitea

Codeberg (`codeberg.org`) and a self-hosted Forgejo or Gitea named in `forge-hosts`
(`host=forgejo` or `host=gitea`) are reviewed with the same keys. Vyne signs in with the token
of your `tea` login for the host (`tea login add`; Vyne reads tea's own configuration file, and
only if it is yours and nobody else can write it), else a token kept in the keychain (service
`vyne-forge`, account the host). What their API lacks is said where it matters:

- `x` cannot resolve or reopen a thread: it says so, and sends nothing. Do it on the web page.
- `v` is kept by Vyne, as on GitLab: nothing is sent.
- There are no threads in the API: comments on one line of one file are shown as a thread.
- There is no reply to a comment: your reply is sent as a new comment on the same line, in the
  review, and the forge shows it in the same conversation. A reply to an outdated comment (one
  whose line has gone) cannot be sent.
- A comment is on one line: a comment on a range goes on its last line, and its text starts
  with `(lines A to B)`.
- Your comments, replies and summary go as one review, as comment, approval or request for
  changes; a reply to a review's own text is a comment on the pull request.

### Issues, pull requests and notifications

On GitHub, `N` in the status buffer opens `*forge: OWNER/REPO*`: the pull requests and issues of
the repository, read from a store in `.git/vyne/forge`, so that it opens at once and works with no
network (the screen says how old it is). Nothing is read from the forge until you press `g`, and
that happens in a task, so typing is never held. GitLab, Forgejo and Gitea have the review above but
no lists yet.

| Key | Does |
|---|---|
| `RET` | Open the issue or pull request: its text, labels, assignees and comments |
| `t` | Switch between pull requests and issues |
| `f` | Open ones, closed ones, all |
| `m` | Only yours: written by, assigned to or asked of you |
| `/`, `S` | Filter the rows by text (in the store, not on the forge), and sort |
| `c`, `i` | Write a pull request from the current branch, or an issue |
| `o` | Check out a pull request into `pr-N` (fetched, never forced) |
| `R`, `M` | Review the pull request, or merge it |
| `N` | Your notifications: what needs you above the updates; `d` done, `r` read, `m` mute, `u` unread only |
| `g` | Read what changed from the forge |

In an issue or pull request: `c` comment, `l` labels, `a` assignees, `v` reviewers, `e` edit, `x`
close or reopen (asks), `o` its page, `R` review, `b` check out, `M` merge. A text is written in a
buffer where `C-c C-c` sends and `C-c C-k` keeps it as a draft, which comes back, also after a
restart, when you write at the same place. Nothing is sent without a key of yours; a pull request,
a merge (which also asks, and cannot be undone, and is sent for the commit you saw) and closing ask
a question first. Vyne does not push: a pull request needs its branch on the remote. A comment, a
title or a name from the forge has its control sequences removed before it is shown.

The notifications need a classic token or `gh`'s sign-in: a fine-grained token cannot read them.
They are read when you open the screen and with `g`; they are not polled.

An agent can draft a review: `i` in a review asks first, as the changes are sent to it, then runs
your ACP agent (the first installed one, or the one `vc-review-agent-name` names) with no tool and no
way to the forge. Its comments go into your pending review marked "A agent drafted", only on lines
the diff shows; you send or drop them like your own (`d` drops).

### Suggestions

`S` suggests a change. On an added or an unchanged line (or a region of them, in one file)
it opens the comment buffer with those lines already in the forge's suggestion fence;
edit the code in the fence into what you propose and keep the fence, then `C-c C-c` adds it
to your pending review as an ordinary comment, which sends nothing until you submit. On
a removed line, a heading or a region that holds one it says so and opens nothing. The
buffer's first lines say what the forge makes of it. Lines that start with `#` are kept
inside a fence, where code has them; outside one they are left out, as in any comment.

| Forge | Fence | Applied from the page |
|---|---|---|
| GitHub | `suggestion` | yes, by its Apply button |
| GitLab | `suggestion:-N+0`, N the lines above the last one (a single line is `-0+0`) | yes |
| Forgejo, Gitea | `suggestion`, which they show as a block of code | no: they cannot apply suggestions |

`a` on a thread with someone's suggestion applies it, and `A` applies every suggestion of
the open threads that are not outdated (or those on the lines of the region). A thread
that has one says so under its comments. Applying is done in your own working tree only:
Vyne edits the files, stages them and opens the commit message with "Apply suggestions
from code review" and a list of who suggested what; `C-c C-c` commits it like any commit,
`C-c C-k` leaves it. Nothing is pushed and nothing is sent to the forge. It works on
every forge, as it is local. Before any file is touched, all of these are checked, and
the first that fails is said and nothing is applied:

- the repository's HEAD is the pull request's head commit: you have its branch checked out
  and up to date;
- each file has no changes of yours, staged or not, so the edit is only the suggestion;
- the file still has, in the lines a suggestion replaces, the lines the review shows
  there, and those lines are among the changes shown;
- the path is a plain file inside the repository that Git keeps: not under `.git`, not a
  link, not reached through a link out of the tree;
- suggestions on one file do not overlap (they are applied from the bottom up).

A file's line breaks and mode are kept. An open buffer of an applied file is read again if
it holds nothing unsaved. If a thread has several comments with suggestions, the latest
one is used, and the first block of it.
