# End-to-end test of Vyne, and how it compares with other editors (2026-12-12)

Vyne was tested as a user would meet it, at commit `ff179f5`, through its real programs. The last 59 rows of the
checklist were run later the same day at `c587399`, which differs only in the `smooth-scrolling` setting. The same 15 everyday
tasks were then done in Emacs, Neovim and Helix, and as many of them as a mouse alone allows in Zed. Nothing in the product was changed.

## Verdict

Vyne's everyday work is solid. Editing, files, search and replace, language servers, Git, Jujutsu, the terminal, the
debugger, notes and live Scheme mostly did what their pages say. Two things stand out against the terminal
editors tested: staging one hunk into Git's real index, and a project replace that lists every change for you to accept or leave out.

It is not yet safe to recommend to a newcomer, for two reasons:

1. **It can look as if work was lost.** You can leave with unsaved changes without being asked, and the next start does not
   say that a recovery copy exists. Emacs, Neovim and Helix warn you before quitting. Zed puts the text back by itself.
2. **The first minute goes wrong.** `vyne tui` in a project folder starts at `/`, so opening a file, finding in
   the project and Git status all fail. `vyne tui .` avoids it, but nothing says so.

Both look like small repairs. One safety promise also fails: `C-x g` can run a program that a repository names (problem 11). The largest missing feature is editing with several cursors.

| Checklist result | Rows | |
|---|---|---|
| Pass | 411 | |
| Partly | 76 | works, with a fault or a part not seen |
| Fail | 20 | |
| Not tested | 84 | 41 of them are lists of limits or promises with nothing to run, 8 are the Board, which is off |
| **All** | **591** | every heading of `docs/site` and every page of `docs/features` |

"Pass" means that what the section mainly describes worked when used. It does not mean that every key, setting and option in it
was tried: the key tables in particular were sampled.

## The problems that hurt most

The first ten are ranked by harm to a user. Four more were found when the checklist was finished; they come after, so that the first ten
keep their numbers, and each says where it would rank. "2 of 2" is how often it happened when repeated.

### 1. After a crash or a quit, unsaved work seems gone

- **Steps:** open a file, type, wait 6 seconds, kill the server (or press `C-x C-c`). Start Vyne again.
- **Expected:** "README.md has unsaved changes from an earlier run: recover-this-file (C-x M-r) puts them back".
- **Actual:** the file comes back with its old text and no message, not even in `*messages*`. The copy is there and `C-x M-r`
  restores it, but nothing tells you, and nothing stops you from editing and saving the old text.
- **Repeated:** 2 of 2 after a kill, 2 of 2 after a quit. With the saved workspace removed, the message appeared 2 of 2.
- **Suspect:** `restore_workspaces` in `crates/vyne-core/src/editor/workspaces.rs:848` reads the files with
  `waiting: Vec::new()`, so the note made in `crates/vyne-core/src/editor.rs:6411` has nobody to go to.

### 2. `C-x C-c` with unsaved changes asks nothing

- **Steps:** change a file, press `C-x C-c`.
- **Expected:** a question that names the file.
- **Actual:** Vyne leaves at once and names no file. The terminal then shows "the server is stopping" above "session 1; attach again with
  `--session 1`", which contradict each other. The server does stop, and problem 1 follows.
- **Repeated:** every time, also with default settings and none of the test variables that affect the server. With `keep-server-running` on (it is
  off by default) the server stays, and the text with it.
- Next to it, `vyne stop` gets this right: it refuses, and names the unsaved file.
- **Suspect:** `leave` in `crates/vyne-core/src/commands.rs:1324` only disconnects. The second line is printed at the start
  (`crates/vyne-tui/src/app.rs:81`) and shows again when Vyne gives the screen back.

### 3. Errors in a file that is not open are lost

- **Steps:** a crate with an error in `main.rs` and one in `price.rs`. Open `main.rs`, wait for rust-analyzer, then open `price.rs`.
- **Expected:** the error is marked in `price.rs`. Emacs, Helix and Zed also list it before the file is opened.
- **Actual:** no mark, and "No diagnostics in this buffer" for the 30 seconds watched. It shows only after an edit and a save (2 of 2).
- `*diagnostics*` also covers open files only (as documented), and while left open it still listed fixed errors
  41 seconds after the repair (2 of 2). Opening it again refreshes it.
- **Suspect:** `diagnosed` in `crates/vyne-server/src/lsp.rs:856` drops what a server says about a file with no buffer.

### 4. `vyne tui` in a project folder ignores the folder

- **Steps:** `cd` to a project, `vyne tui`, then `C-x C-f`, `C-x p f` or `C-x g`.
- **Expected:** the prompt starts in that folder; project and Git commands work.
- **Actual:** the prompt starts at `/`, then "/ is in no project", then "Not in a repository" (2 of 2). `vyne tui .` works.
- **Suspect:** the client does not send its folder (`crates/vyne-cli/src/attach.rs:407`); `find-file` uses the buffer's
  folder, `/` for the start page and `*scratch*` (`crates/vyne-script/src/commands.scm:869`).

### 5. Breakpoint dots disappear

- **Steps:** in a file whose last diagnostic is on line 19, set breakpoints on lines 5 and 20.
- **Expected:** two dots. **Actual:** only line 20 has one. The debugger does know both.
- **Suspect:** `signs()` in `crates/vyne-server/src/view.rs:776` adds marks without sorting them by line, and
  `crates/vyne-client/src/frame.rs:184` looks them up with a binary search. Any other margin mark should be hit too (not tried).

![Breakpoints on lines 5 and 20: only line 20 shows its dot](2026-12-e2e-breakpoints.png)

### 6. A fourth status segment of your own stops the rest of your init file

- **Steps:** four `define-status-segment!` forms in `init.scm`.
- **Actual:** "there are 32 segments, which is the most", and everything after that line is skipped (2 of 2). Vyne's own packages use 29.
- Errors in the init file also give no line number, for example `Parse: Unexpected EOF (init.scm)`.
- **Suspect:** `SEGMENTS = 32` in `crates/vyne-core/src/status.rs:9`.

### 7. Three dead ends in the Git screens

- **Interactive rebase from the status buffer takes no commit.** Type `HEAD~2` or a hash, press `RET`: nothing happens and nothing
  is said (3 of 3). From the log it works. Suspect: `vc-rebase-ask!` in `crates/vyne-script/packages/vc/vc.scm:3600`.
- **`q` goes round in circles** between the log and a commit's diff, and never back to your file (2 of 2).
  Suspect: `quit_window` in `crates/vyne-core/src/editor/windows.rs:1327`.
- **`C-x g` in the log says "Not in a repository"** (2 of 2). Suspect: the same `vc.scm`, line 421.

**Since then** (2026-12-12): fixed. A rebase from the status buffer takes a branch or any commit typed, and says when it is none.
`q` no longer goes back to what was just quit, so it leads out. `C-x g` works in Vyne's Git buffers, the log and a diff among them.

### 8. No editing in several places at once, and no way back to a lost undo branch

- The core can hold several cursors, but no command adds one. There are also no rectangles, keyboard macros or registers outside Evil,
  and no fill, occur or sort-lines.
- Undo works past a save, but after undoing and typing something new, the text you undid is unreachable. Emacs, Neovim
  and Helix could all get it back.

**Since then** (2026-12-12): all of this is there, described under "Editing" and "Killing" in the guide. Task 9 done again with real
cursors takes **13 (4)**: `C-s count RET M-n M-n size`, or 6 (2) with the cursor already on the word. Task 10 takes **1, 1, 1**: `M-_` brings
back text that was undone and typed over, and `C-x U` lists every state. The tables below are as they were measured.

### 9. Finding a command is harder than it should be

- `M-x` opens on internals: 1,540 commands, the first of them `%agenda-dated`. `evil-comment` ranks above `toggle-comment` with Evil off.
- The key hints say "more keys…" for every group, so `C-x` does not tell you what `C-x p` is for. Helix labels every key.
  Suspect: `crates/vyne-client/src/menu.rs:115`.
- In the terminal, `RET` on something with no match does nothing you can see; the words go only to `*messages*`.

**Since then** (2026-12-12): fixed. `M-x` offers no `%` command and lists those of an off Evil last, every shipped prefix has a
name in the key hints, which show letters first, and the terminal says `[No match]` beside the prompt.

### 10. A new file does not show up where you made it

- **Steps:** have a folder open in dired and in the explorer; press `a` in the explorer and name a file.
- **Actual:** "1 file created", but it is in neither list until you press `g` (2 of 2). Once the message was a raw error:
  `dired-revert: Error: Generic: "the listing is out of date…"`.
- **Suspect:** `crates/vyne-script/src/explorer.scm` and `dired.scm`.

**Since then** (2026-12-12): fixed. What is made, renamed or deleted shows at once in every explorer and listing of its folder,
and two views of a folder no longer put each other's listing out of date.

### 11. `C-x g` runs a program the repository names

Would rank between 3 and 4: rare, but it runs somebody else's program, against a written promise.

- **Steps:** in a repository whose `.git/config` has `filter.x.clean = /some/program` and whose `.gitattributes` uses it, change that file and press `C-x g`.
- **Expected:** `git.md` says that Git runs with a repository's own filters switched off.
- **Actual:** the program runs, without a question (3 of 3). Opening the file runs nothing, and the repository's file system monitor, external diff and
  text conversion, also set as traps, did not run. Hooks were set too, but status and diff would seldom fire one.
- A plain `git clone` does not bring such a configuration along. A folder copied or unpacked with its `.git` does.
- **Suspect:** the change marks blank the filters (`crates/vyne-script/src/repository.rs:624`), but `git_status` in `crates/vyne-script/src/vcs.rs:315` does not.

**Since then** (2026-12-12): fixed, and in more places than this: blame, the status buffer's diffs and recent commits also
ran programs the repository named (filters, text conversion, hooks set in the settings, the signature checker), as did the
Board's Git. What runs and when is in `docs/site/git.md`.

### 12. Renaming in Go is refused unless every file it changes is open

Would rank next to it, before 4: an everyday command fails for a whole language.

- **Steps:** a Go module with `total` defined in `cart.go` and used in `main.go`. Open only `main.go`, put the cursor on `total`, `C-c c r`, give another name.
- **Expected:** both files change, as they do for Rust.
- **Actual:** "Nothing was changed: it was worked out from an earlier text" (4 of 4). Nothing had been edited. With `cart.go` open too, it works.
- **Suspect:** `gopls` says version `0` for a file that is not open (seen by asking it directly). `numbered` in
  `crates/vyne-server/src/lsp/edit.rs:938` takes that for an old version. Other servers were not checked for this, only that rust-analyzer's rename works.

**Since then** (2026-12-12): fixed. A file that is not open is changed where the server numbers it 0; the number of an
open file is checked as before. Seen with `gopls` 0.23.0 on the steps above, refused before and "3 changes in 2 buffers" after.

### 13. The process monitor cannot stop anything

Would rank after 7.

- **Steps:** `M-x process-monitor`, choose a row, `RET`, "Yes, ask it to end".
- **Actual:** nothing happens and nothing is said (5 answers in 3 runs, for `gopls` and for a script). So the button to force a process never appears either.
  `process-stop!` from Scheme works, both asking and forcing.
- **Suspect:** `process-monitor-stopped` in `crates/vyne-script/src/monitor.scm:190` reads the answer from `command-data`, which is empty after `prompt!`;
  the answer is in `prompt-answer`. Line 218 does the same for forcing.

**Since then** (2026-12-12): fixed. Both answers are read with `prompt-answer`. Seen on a script of the test's own that
ignores being asked: asked, then forced.

### 14. `C-c d c` cannot attach to a debug adapter

Would rank after 13.

- **Steps:** `C-c d c`, `lldb`, then `127.0.0.1:4711`, `RET`.
- **Actual:** the prompt stays; "No match" goes to `*messages*` (4 of 4, and 2 of 2 with `M-RET`). The waiting adapter hears nothing.
  Declaring the adapter with `(list "tcp" host port)` works.
- **Suspect:** `crates/vyne-script/src/debug.scm:747` asks with `prompt-with-data!` and an empty list of choices. Such a prompt takes only one of its
  choices unless the command calls `accept-any-input!`, which this one does not; `prompt-text!` is made for free text.

**Since then** (2026-12-12): fixed, with `prompt-text!`; a host and port where nothing listens is named in the message.
The two Git questions that invite a commit to be typed (resetting a branch, rebasing interactively) had the same fault and
take what is typed now.

**Found while fixing these, and fixed** (2026-12-12):

- What the server said on its own, such as a language server's messages and questions, reached no window's message area. It is
  shown there now and kept in `*messages*`; the same words again within a minute are only logged.
- A push from Vyne ran with hooks off, so `git-lfs`'s `pre-push` uploaded nothing and the remote got pointers to files it did not
  have, and any other `pre-push` check was skipped. A push asks about hooks as a commit does; with hooks off, one that would send
  such pointers is stopped. `jj git push` runs no hook (Jujutsu 0.44), which the version control page says.

## Smaller problems

**Wrong or confusing**

- In a menu in the window, a switch that is on looks the same as one that is off, unless its group is called "Arguments"
  (`crates/vyne-gui/src/app/panels.rs:1222`).
- Spelling marks every Chinese, Greek, Hebrew or Arabic word (`skipped()` in `crates/vyne-script/src/spell.rs`). For "Teh" it offers "Eh" first; "The" is ninth.
- In the window's rebase list, the commit shown beside it is not the one the cursor is on, so you may drop the wrong one (seen in one picture).
- The selected row of the completion list is painted over the list's outline, so the outline is broken there (5 of 5 pictures;
  `crates/vyne-gui/src/app/text/popup.rs:166`). `popup-radius` is also cut to a quarter of a line there, so the default of 10 and 24 look alike.
- `set-window-width` gives one column too many at some widths: 75, 80 and 90 become 76, 81 and 91; 50, 60 and 70 are right.
- With Evil, `:reg` runs `regex-mode` and changes the buffer's mode (2 of 2). `:sort`, `:m`, `:t` and `:Explore` are missing.
- Workspaces are numbered from 0, and from 1 after a restart (2 of 2).
- `vyne integrations install --editor`, the documented way to connect an agent, refuses: "the Board is off in this build".
- A mistyped subcommand, such as `vyne nonsense`, opens a window on a new file of that name. `vyne tui a b` prints the usage text; the others open both files.
- Some prompts come filled in and add what you type: a bookmark became `Home.mdbm1`, a bisect asked for `HEADmain`.
- The debugger shows the inline value `self = 0x…` on lines of other functions, and no band marks the line where the program stopped.

**Rough edges**

- A project search lands at column 1 of the line, not on the match.
- `C-x p c` offers `make -k` in a Cargo project. `C-x b` offers `*scratch*` first, not the last buffer.
- Good error texts are wrapped in noise: `Error: Generic: "…"`.
- Menu and key-bar labels are cut, the destructive ones included: "delete, even if commits are lo", "start rebas".
- When a language server stops at once, `*language-server-log*` says only that it stopped. The reason, such as `env: node: No such file`, is not there (2 of 2).
- No sign that a buffer is read-only. The status line names a language server even when none runs.
- `text-scale-increase` says "Text scale +1" in the terminal, where it can change nothing.
- The Markdown preview shows tables, check boxes and `[[links]]` as raw text, though the live view in the file does better.
- A right click on code offers only "Open link".
- Forge pages in the window are plain text where the design has cards.
- Enlarged text leaves the branch label 4 pixels too high. Wide characters take less than two columns in the window.

**Documentation that is out of date**

- `search.md` says there is no query replace; `M-%` is there. `menus.md` places the menu at the bottom; it is at the top right.
- The `show-note` example in `help.md` (line 142) gives an empty example text, which Vyne refuses: `"show-note" needs a example`. Put in `init.scm`
  as printed, it stops the rest of the file (2 of 2).
- Eight examples in `plugin-ui.md` and one in `debugging.md` show a key, such as `C-c 8`, that the example does not bind. Two were tried: "is undefined".
- `process-monitor.md` says clients are not listed yet; they are.
- `vc.md` is full of planning codes (G6, R5, M20) that mean nothing to a user.

**Test suite**

- 9 of 127 window pictures fail. All nine are old baselines, not faults: `editing-mx` (two), `help-prefix`, `review-signin` (two),
  `tui-editing`, `tui-agent`, `tui-agent-sessions`, `tui-agent-approval`. They were **not** replaced here; somebody should look and approve.
- `lens-click` passes but clicks beside the lens, so it tests nothing. `scripts/gui-check/run.py` is not executable.
- 8 new scenarios (10 pictures) were added for things that had none: tabs, workspaces, other themes, long lines, folding, query replace, a narrow window.

**Seen on this machine:** the owner's installed `Vyne.app` `engine --background` process used about 63% of a processor core. The cause was found
in another session by sampling that process: `crates/board-tray/src/mac.rs:102` calls `tray.set_title` on every pass of the event loop, and setting
the title wakes the loop again, so it never sleeps while a Board session is counted. It only affects builds with the Board.

## Against each editor

| | Vyne is better at | Level | Vyne is worse at |
|---|---|---|---|
| **Emacs** 32.0.50 | A live list when searching or opening; a preview before replacing; staging one hunk with a real index; a three-pane merge; completion that appears by itself; Rust with no setup | Project commands, windows, jumping to build errors, help by topic | Asking before quitting; telling you about recovery; errors across the project; reaching old undo states; rectangles and macros; right-to-left text |
| **Neovim** 0.13-dev | Showing which keys and commands there are; replacing in a project (23 keys against 50); hunks (14 against 44); conflicts (10 against 36) | Definition and rename once set up; a real terminal inside | Refusing to quit; telling you about the swap file; undo history; repeating an edit with `.` outside Evil |
| **Helix** 25.07 | Project replace, staging, conflicts, a terminal and jumping to build errors, all missing or by hand there; recovery after a crash, which Helix lacks; typing in a 50,000-line file | Opening, completion, rename | Several cursors; key hints with names; a command list without internals; errors of the whole project; refusing to quit |
| **Zed** 1.31 (mouse only, see below) | A merge view that also shows the base; working in a terminal | Staging one hunk; trust question for a new project | Bringing unsaved text back by itself (seen once); errors of the whole project, editable in one list; conflict buttons in the text; run button beside `main` |
| **VS Code** (its documentation only) | Not judged: nothing was run | | By its docs it has several cursors, restores unsaved files, and has a Problems panel |

Two faults in others, seen while testing: Helix replaced whole files with one word when a selection found no match (undo brings it back),
and its format on save damaged a file in 2 of 15 quick runs. Nothing like that happened in Vyne.

## The 15 tasks

Numbers are **key presses, and in brackets the presses without the typed words** (names, search text, commands). They count the shortest way
found, not the searching for it. Fewer is not always better: Vyne's project replace includes a full preview.

| Task | Vyne | Emacs | Neovim | Helix | Zed | VS Code (docs) |
|---|---|---|---|---|---|---|
| 1 Open a file by part of its name | 8 (4) | 9 (5) | 12 (3) | **5 (1)** | one click; docs: ⌘P | ⌘P |
| 2 Search the project, go to a hit | 16 (5) | 18 (7) | 23 (7) | 15 (4) | docs: ⇧⌘F | ⇧⌘F |
| 3 Replace across the project | 23 (13) | 22 (12) | 50 (9) | 74 (39), by hand | not in the docs read | ⇧⌘H, with preview |
| 4a Go to definition | 14 (3) | 14 (3) * | 14 (3) * | 15 (4) | docs: F12 | F12 † |
| 4b Rename and save | 19 (10) | 27 (6) * | 18 (9) * | 17 (8) | no key in the docs read | F2 † |
| 5 See and fix two errors | ~39 (21) | 113 (22) * | 74 (24) * | **35 (18)** | list 1 click, quick fix 2 | ⇧⌘M, ⌘. † |
| 6 Complete a method | 8 (3) | 9 (4) * | 10 (5) * | 8 (3) | docs: appears by itself | appears by itself † |
| 7 Commit one of two hunks | 14 (11) | 13 (10) | 44 (11) | 50 (12), by a trick | staged in 4 clicks; commit not run | stage selected lines |
| 8 Resolve a conflict | 10 (10) | **5 (5)** | 36 (17), by hand | 44 (15), by hand | **1 click**, then save | buttons, or three panes |
| 9 Change three places at once | 13 (4), replace only | 14 (5), replace only | 19 (9) | **15 (6), real cursors** | docs: ⌘D | ⌘D |
| 10 Undo, redo, lost branch | 1, 1, **not possible** | 1, 1, 2 | 1, 1, 2 | 1, 1, 2 | not in the docs read | local history per save |
| 11 Two windows, close one | 16 (12) | 14 (12) | 17 (7) | 15 (11) | button seen, not run | ⌘\ |
| 12 Build, jump to the error | 29 (8) | 29 (8) | **23 (3)** | 26 (2), no jump | run menu opened, not run | ⇧⌘B after setup, F8 |
| 13 Terminal, and back | 8 (6) | 16 (10) | 14 (8) | none inside | one click opens it | ⌃` |
| 14 Find a command by topic | 10 (3) | 10 (3) | 14 (1) | 9 (2) | docs: ⇧⌘P | ⇧⌘P |
| 15 Quit with unsaved changes | 2, **no question** | 2, asks | 3, refuses | 3, refuses | killed instead: text restored | docs: restored |

\* needs setup first: 3 lines for Emacs, 2 for Neovim. † needs the rust-analyzer extension. Vyne and Helix needed nothing. Zed was pointed at the installed rust-analyzer so that it would not download its own.

### What stood out, task by task

| Task | Finding your way, feedback, recovering from a mistake |
|---|---|
| 1–2 | Vyne shows a live list with the match marked, as Helix does; Emacs shows none by default, and Neovim's `:e cart` Tab finds nothing and says nothing. Vyne must be started with `.` or a file. |
| 3 | Vyne is the clearest: every change is listed and can be left out, one undo takes all back. It leaves the files unsaved, and says so. |
| 4 | Vyne says "Made 3 changes in 2 buffers, not yet saved". Helix and Neovim give no count. While its server starts, Vyne and Emacs show progress. Neovim shows none. In Helix a rename then does nothing, so the new name you type runs as commands. |
| 5 | Vyne puts the message beside the line and the fix under `C-c c a`, but hides the second file's error (problem 3). Zed's list is the best: both files, editable in place. |
| 6 | Vyne and Helix open the list by themselves, with signature and documentation. |
| 7 | Vyne and Zed have a real view for it. Emacs can commit one hunk, but nothing hints how. Neovim and Helix need a plugin or a trick. |
| 8 | Vyne has three panes and a counter, then offers to continue the merge. Emacs and Zed are quicker. |
| 9 | Only Helix did this with stock keys. With Evil on, Vyne's block insert works for columns. |
| 10 | Vyne is the only one of the four run that could not get a lost branch back. |
| 12 | All but Helix jump to the place. Vyne and Emacs suggest `make -k` in a Cargo project. |
| 13 | Vyne's key bar shows how to leave the terminal (`C-]`); Emacs and Neovim give no hint. |
| 14 | `C-h a` and `M-x` show keys beside names. Internal names crowd Vyne's list. |
| 15 | Emacs offers to save each file. Killed 1 second after typing, Emacs and Helix lose the text; after 35 seconds Emacs recovers it. Vyne has its copy within about 5 seconds, then does not mention it. |

## Measurements

**Read this first: Vyne is a debug build and the others are release builds. These numbers do not show which is faster.** They only give Vyne
something to compare itself with later. A release build was not allowed for this test.

Apple M2, 8 cores, 16 GB, macOS 26.6.2; other work running (load average 4 to 6). Each in tmux at 120×40, with a clean
configuration and no language server, 7 runs, warm disk cache, medians. Time runs from launch until the text was on screen.
Memory is resident size; for Vyne it is client and server together.

| | Empty start | 50,000 lines of Rust (3.9 MB) | 100 MB log |
|---|---|---|---|
| Emacs | 0.30 s, 54 MB | 0.36 s, 61 MB (no Rust colours) | 0.52 s, 155 MB |
| Neovim | 0.09 s, 23 MB | 0.10 s, 32 MB | 0.19 s, 135 MB |
| Helix | 0.08 s, 23 MB | 0.97 s, 259 MB | 0.64 s, 391 MB |
| Vyne, **debug** | 2.00 s, 156 MB | 2.39 s, 315 MB | 3.88 s, 398 MB |

- With its server already running, Vyne (debug) was on screen in **0.10 s**. That is the usual case if the server is kept running.
- Emacs's question before opening a large file was turned off for the 100 MB log.
- Drawing a frame in the window (debug, off screen, medians): 2.5 ms for a trackpad scroll, 1.7 ms for a page, 3.2 ms for typing. A 120 Hz screen allows 8.3 ms.
  This is only the window's part, not the time from key to screen.
- Typing delay is not given: through tmux it would mostly measure tmux. Zed's times were not measured.

## How it was tested

- **Vyne:** a debug build. `vyne tui` was driven in a private tmux server; the window through `scripts/gui-check/run.py`, off screen. Every run had its own
  home, configuration, state, data and socket folders (`HOME`, `TMPDIR`, `XDG_CONFIG_HOME`, `XDG_RUNTIME_DIR`, `VYNE_SOCKET`, `VYNE_CONFIG_DIR`,
  `VYNE_STATE_DIR`, `VYNE_DATA_DIR`, `GIT_CONFIG_GLOBAL`, `GIT_CONFIG_NOSYSTEM=1`), and `VYNE_NO_TRAY=1` and `VYNE_NO_KEEP=1`, which matter only
  to Board builds. Failures were repeated at least twice unless the text says otherwise.
- **Projects:** small Rust, Go, Python and TypeScript projects and throwaway Git and Jujutsu repositories with local remotes. The only agent was the fake one; the only forge was a fake.
- **Emacs, Neovim, Helix:** installed versions, stock settings, run for real in the terminal.
- **Zed:** run for real with its own data folder, but the tool that drove it **may only click, not type**. Seen: opening, the error list and quick fix, staging, the conflict
  buttons, the terminal, restoring after a kill. Everything marked "docs" comes from zed.dev/docs, read the same day.
- **VS Code:** not installed. Everything about it comes from code.visualstudio.com/docs, read the same day.

Not everything stayed apart from the owner's computer:

- A mistyped `vyne` command opened one test window on the screen for up to 30 seconds; it was closed.
- Zed's two test windows were on the screen for a few minutes. Zed picked up the owner's existing sign-in and shell setup, and one test project became
  trusted in the test data folder. Nothing was done with the account.

## Not tested, and why

| What | Why |
|---|---|
| The Board and everything on it | Off in this build, on purpose |
| Real agents, GitHub, GitLab, Forgejo, Gitea | No paid agents and no outside contact allowed; fakes used |
| A real `ssh` or Tailscale machine | None to use. A local stand-in and a refused connection were tried |
| Fetching and building a new grammar; Helix's languages | Needs the network |
| Python, CodeLLDB and Flutter debugging; Vue | Programs not installed. Debugging used Xcode's `lldb-dap` |
| System clipboard | Left alone so as not to overwrite the owner's |
| Mouse in the terminal; dragging dividers | Not driven by the test tools |
| A real display: smoothness, flicker, input methods, full screen, several monitors | Off-screen pictures cannot show it. **For the owner to try by hand** |
| Linux | No machine |
| Release-build speed | Building one was not allowed |

## Full checklist

Every heading of every page in `docs/site`, then every page in `docs/features`. "(intro)" is the text above a page's first heading.
`docs/features/ui-inventory.md` lists views, not features; its views are covered by the rows here and by the window pictures.

### running

3 pass, 2 partly

| Section | Result | Note |
|---|---|---|
| Running Vyne (intro) | pass |  |
| Building | pass | debug only; no release build |
| Attaching | pass | takes one file only: `vyne tui a b` prints the usage text |
| Coming back | partly | session kept with the setting; without it the goodbye text contradicts itself |
| The server | partly | stop, --force, mergetool run; askpass not; diffedit not |

### gui

5 pass, 1 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| The window (intro) | pass | window pictures; no real screen |
| Building and opening | pass | debug build with capture; the window was not opened on a real screen on purpose |
| What it shows | pass | window pictures; no real screen |
| Keys | pass |  |
| How the window looks | pass | window pictures; no real screen |
| Scrollbars, dividers and prompts | partly | pictures fine; a drag was not tried |
| Limits | not tested | a list of limits, nothing to run |

### terminal

3 pass, 1 partly, 3 not tested

| Section | Result | Note |
|---|---|---|
| The terminal (intro) | pass |  |
| Keys | pass |  |
| Mouse and paste | not tested | no mouse in the test |
| The clipboard | not tested | left alone on purpose |
| Settings | partly | "Text scale +1" is said though the setting is ignored here |
| Programs in a Vyne terminal | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### images

1 pass, 1 partly

| Section | Result | Note |
|---|---|---|
| Pictures (intro) | pass | window pictures; the terminal shows a labelled placeholder in tmux |
| Web pages (intro) | partly | asks where to open; the page itself was not seen (terminal shows a placeholder) |

### editing

3 pass, 2 partly, 3 fail

| Section | Result | Note |
|---|---|---|
| Editing (intro) | pass |  |
| Files | **fail** | `vyne tui` in a project folder: prompt starts at /, project and Git commands find nothing (2/2); fine with `vyne tui .` |
| Reverting | pass |  |
| Recovery | **fail** | no offer when the workspace is restored, which is the default (2/2 kill, 2/2 quit) |
| Several cursors | **fail** | no command adds a cursor outside Evil blocks |
| Brackets and quotes in pairs | pass |  |
| Reading Markdown | partly | live view good; preview leaves tables, check boxes and [[links]] as text |
| Undo and redo | partly | works, also past a save; after a new edit the old branch cannot be reached |

### evil

17 pass, 4 partly, 2 not tested

| Section | Result | Note |
|---|---|---|
| Vim's keys: Evil (intro) | pass |  |
| Turning it on and off | pass | setting |
| States | pass |  |
| Motions | pass |  |
| Marks and jumps | pass |  |
| Scrolling | pass |  |
| Operators | pass |  |
| Other changes | pass |  |
| Text objects | pass |  |
| Visual state | pass |  |
| Blocks | partly | `$A` missing, documented |
| Insert and replace state | pass |  |
| The command line | partly | common ones work; :sort :m :t :Explore missing and `:reg` runs regex-mode (2/2) |
| Lines through commands | pass |  |
| The command-line window | not tested | my try landed in another prompt |
| Registers | partly | "b and "0 work; no way to list them |
| Macros | pass |  |
| Windows, the language server and lists | pass |  |
| Location lists | pass |  |
| Tags | pass |  |
| The leader keys | partly | work; hints say "more keys…" for every group |
| Listings and help | pass | dired and help; the rest sampled |
| What is not there, or differs | not tested | a list of limits, nothing to run |

### syntax

15 pass, 1 partly, 2 not tested

| Section | Result | Note |
|---|---|---|
| Syntax (intro) | pass |  |
| Grammars there are | pass |  |
| Helix's languages | not tested | grammars need the network |
| Choosing a buffer's grammar | pass |  |
| Colours | pass |  |
| Tags in comments | pass |  |
| Comments | pass |  |
| Indentation | pass |  |
| Tabs and spaces | pass |  |
| EditorConfig | pass |  |
| Folding | pass |  |
| Symbols | pass |  |
| In the whole project | pass | with a language server |
| Moving over and selecting parts | pass |  |
| Grammars of your own | partly | failing source named in a message |
| Markdown as it reads | pass |  |
| Text in other languages | pass | fenced code in Markdown |
| Limits | not tested | a list of limits, nothing to run |

### diffs

4 pass, 1 not tested

| Section | Result | Note |
|---|---|---|
| Diffs (intro) | pass |  |
| Moving between changes | pass |  |
| Folding a diff | pass | and applied while folded |
| From Scheme | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### git

7 pass, 1 fail

| Section | Result | Note |
|---|---|---|
| Git (intro) | pass |  |
| Change marks | pass |  |
| The status line | pass |  |
| Going between changes | pass |  |
| Which files have changed | pass |  |
| What has no marks | pass | a 4.4 MB file, LFS and bytes have none; a 3.4 MB one has |
| Repositories you do not trust | **fail** | opening a file runs nothing, but `C-x g` runs the repository's own `clean` filter (3/3) |
| Turning it off | pass |  |

### vc

13 pass, 6 partly, 2 fail, 3 not tested

| Section | Result | Note |
|---|---|---|
| Version control (intro) | partly | good features; the page itself is full of plan codes |
| What a file row shows | pass |  |
| The key bar | partly | labels cut: "start rebas", "restore this versi" |
| Diffs | pass |  |
| The log | **fail** | q bounces between log and diff; C-x g there says "Not in a repository" (2/2 each) |
| Branches | partly | works; menu text runs out of its box |
| Worktrees | pass |  |
| Fetch, pull, push, merge and rebase | pass | rejected push offers pull and rebase; password prompts not tried |
| Interactive rebase | **fail** | from the log fine; the prompt in the status buffer takes no commit (3/3) |
| Stashes | pass |  |
| Merge conflicts | pass |  |
| The conflicts buffer | pass | picture |
| Git mergetool | pass | exit code and staging right |
| Blame | pass |  |
| Bisect | pass | run found the right commit |
| Jujutsu | pass |  |
| Jujutsu conflicts and the diff editor | not tested | jj diff editor not run |
| Committing | pass |  |
| Reviewing a pull request | pass | fake forge |
| Writing a review | partly | fake forge; code under comment out of sight |
| On GitLab | not tested | fake GitHub only |
| On Forgejo and Gitea | not tested | fake GitHub only |
| Issues, pull requests and notifications | partly | fake forge; plain text where the design has cards |
| Suggestions | partly | shown as a raw fence, not as before and after |

### prompts

10 pass, 1 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Prompts (intro) | pass |  |
| Choosing | partly | a prompt that comes filled in adds what you type ("HEADmain"); RET on no match is silent in the terminal |
| Ways of matching | pass | orderless, flex |
| A way of matching of your own | pass | a style that never ends is stopped after 2 s |
| Narrowing to a kind | pass |  |
| Recently used first | pass |  |
| Saved history | pass |  |
| Acting on a candidate | pass |  |
| Changing what the keys do | pass |  |
| Candidates found as you type | pass |  |
| With the pointer | not tested | no mouse in the test |
| Files | pass |  |

### windows

3 pass, 1 partly, 2 not tested

| Section | Result | Note |
|---|---|---|
| Windows (intro) | pass |  |
| A width in columns | partly | works, but some widths come out one column too wide: 80 gives 81 (3/3) |
| Resizing with the mouse | not tested | no mouse in the test |
| Each window's own | pass |  |
| From Scheme | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### tabs

6 pass, 1 not tested

| Section | Result | Note |
|---|---|---|
| Tabs (intro) | pass |  |
| What a tab says | pass |  |
| Preview tabs | pass | window pictures |
| What tabs read | pass |  |
| Colours | pass | window pictures |
| Without tabs | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### workspaces

7 pass, 1 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Workspaces (intro) | pass |  |
| What a workspace keeps | pass |  |
| A workspace for each project | pass |  |
| Sending buffers to a workspace | pass |  |
| Two windows on one server | pass | splits and workspaces apart, text shared |
| Between runs | partly | windows and files come back; numbers change from 0… to 1… (2/2) and the recovery offer is lost |
| How the bar looks | pass | picture |
| From Scheme | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### status-line

6 pass, 1 fail, 1 not tested

| Section | Result | Note |
|---|---|---|
| The status line (intro) | pass |  |
| Your own segments | **fail** | Vyne uses 29 of 32 places: the 4th of your own fails and stops the rest of the init file (2/2) |
| On the tab line and the workspace bar | pass |  |
| When a segment is worked out | pass | a failing one reads `bad: failed` |
| Colours and hiding | pass | window pictures |
| Writing your lines in Scheme | pass |  |
| In the terminal | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### buffers

5 pass

| Section | Result | Note |
|---|---|---|
| Killing and saving buffers (intro) | pass |  |
| Killing a buffer | pass |  |
| `*scratch*` and `*messages*` | pass |  |
| Saving several files | pass |  |
| Differences from Emacs | pass | as written |

### search

4 pass, 1 fail

| Section | Result | Note |
|---|---|---|
| Searching (intro) | pass |  |
| Failing and wrapping | pass |  |
| Capitals | pass |  |
| Selections | pass |  |
| What is not there yet | **fail** | page says there is no query replace; there is (M-%) |

### project-search

5 pass, 1 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Searching a project (intro) | pass |  |
| The prompt | pass |  |
| The results buffer | partly | works; a hit goes to column 1, not to the match |
| Editing | pass |  |
| Replacing | pass | 11 lines in 3 files, reviewed, compiled |
| Undoing | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### killing

6 pass, 2 not tested

| Section | Result | Note |
|---|---|---|
| Killing and yanking (intro) | pass |  |
| Selecting | pass |  |
| Killing | pass |  |
| Yanking | pass |  |
| Choosing a kill | pass |  |
| The system's clipboard | not tested | left alone on purpose, not to overwrite the owner's |
| Words and pages | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### projects

8 pass, 1 partly, 2 not tested

| Section | Result | Note |
|---|---|---|
| Projects (intro) | pass |  |
| Which project a file is in | partly | right for files; "/ is in no project" from search results and the start page |
| Finding files | pass |  |
| Known projects | pass |  |
| Settings of a project | pass | asks first, `RET` is no; asks again when the file changes |
| Running what a project configures | pass | launch file asks for trust |
| Where it is kept | pass |  |
| In Scheme | pass |  |
| Limits | not tested | a list of limits, nothing to run |
| What waits | not tested | a list of limits, nothing to run |
| For scripts | pass | kept over a restart |

### bookmarks

5 pass, 1 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Bookmarks (intro) | pass |  |
| Finding the place again | pass |  |
| The list | pass |  |
| With Evil | partly | `m` works within Evil; C-x r keys run outside it |
| From Scheme | pass |  |
| Where they are kept | pass | there after a restart |
| Limits | not tested | a list of limits, nothing to run |

### language-servers

20 pass, 2 partly, 1 fail, 7 not tested

| Section | Result | Note |
|---|---|---|
| Language servers (intro) | pass |  |
| What you need | pass |  |
| Keys | pass |  |
| Diagnostics | **fail** | an error reported for a file that is not open is never shown when you open it; only after an edit and save (2/2) |
| Colours | not tested | semantic tokens not told apart from grammar colours |
| Completion | pass |  |
| Signatures | pass |  |
| What is at the cursor | pass |  |
| Other uses of a name | not tested | the highlight was not looked at; M-? lists uses |
| Code lenses | pass |  |
| Inlay hints | pass |  |
| Going about your code | pass | definition, back, references, symbols |
| Libraries | pass | Go's own `fmt` |
| Changing your code | partly | a Go rename that reaches a file that is not open is refused (4/4); Rust is fine |
| As you type | pass | clangd, on and off |
| Making, renaming and deleting files | pass | imports follow with rust-analyzer and TypeScript |
| When you save | pass | format on save |
| Seeing changes first | pass | rename says counts; file list shown |
| While a server is busy | pass |  |
| Files that change on disk | not tested | only for plain files |
| If a server stops | pass | rust-analyzer killed: new one within 5 s |
| Parts a server goes without | not tested | needs a misbehaving server |
| Your own servers | partly | fake server in window pictures |
| Which languages are ready | pass |  |
| Several servers for one language | pass | Python: reason for each shown |
| A server's settings | pass | gopls staticcheck, on and off |
| Several servers of one file | pass | two Python servers |
| Vue | not tested | no Vue server |
| Servers that work together | not tested | no Vue server |
| Safety | not tested | text, nothing to run |

### formatting

4 pass, 1 fail, 1 not tested

| Section | Result | Note |
|---|---|---|
| Formatting and linting (intro) | pass | ruff and rust-analyzer |
| Trusting a project | pass | ruff and rust-analyzer |
| Formatting | pass | ruff and rust-analyzer |
| Linting | pass | ruff and rust-analyzer |
| Everything wrong | **fail** | list left open keeps fixed errors 41 s later (2/2); errors of files not open are left out |
| Limits | not tested | a list of limits, nothing to run |

### spelling

2 pass, 2 partly, 1 fail, 1 not tested

| Section | Result | Note |
|---|---|---|
| Spelling (intro) | pass |  |
| What is checked | **fail** | every Chinese, Greek, Hebrew, Arabic … word in plain text is marked |
| Going between and mending | partly | works; "Teh" offers "Eh" first, "The" ninth |
| Your dictionary | partly | adding a word is offered; the file was not checked |
| Languages | pass | a dictionary of our own; a Latin-1 one is refused with a message |
| What is not there | not tested | a list of limits, nothing to run |

### notes

8 pass, 2 not tested

| Section | Result | Note |
|---|---|---|
| Notes (intro) | pass |  |
| The folder | pass |  |
| On a new machine | pass | a clone, a pull and an outside edit |
| Links | pass |  |
| Commands | pass |  |
| Backlinks | pass |  |
| Deadlines and the agenda | pass |  |
| Searching | pass |  |
| With Obsidian | not tested | no Obsidian |
| Limits | not tested | a list of limits, nothing to run |

### agenda

4 pass, 2 not tested

| Section | Result | Note |
|---|---|---|
| Agenda and deadlines (intro) | pass |  |
| What a heading holds | pass |  |
| Settings | not tested | defaults only |
| In a note or an Org file | pass | TODO cycling, schedule "fri 9:30" |
| The agenda | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### outside

6 pass, 1 fail, 1 not tested

| Section | Result | Note |
|---|---|---|
| Other programs (intro) | pass |  |
| Granting access | pass |  |
| What stays yours | pass |  |
| From a shell | pass |  |
| As an MCP server | pass |  |
| Setting up agents | **fail** | `vyne integrations install --editor` refuses: "the Board is off in this build" |
| The protocol | pass | through `vyne call` and `vyne mcp --editor` |
| Limits | not tested | a list of limits, nothing to run |

### completion

8 pass, 2 not tested

| Section | Result | Note |
|---|---|---|
| Completion (intro) | pass |  |
| Documentation | pass | shown beside the list |
| Symbols | pass | signs shown in the list |
| What a word is | pass |  |
| Names in Vyne's Scheme | pass |  |
| Your own sources | pass |  |
| Your own snippets | pass |  |
| Imports | not tested | no import completion in the test crate |
| Snippets | pass | own snippet, places with TAB |
| What does not work yet | not tested | a list of limits, nothing to run |

### processes

4 pass, 1 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Compiling (intro) | pass |  |
| Running a command | partly | works; offers `make -k` in a Cargo project |
| While it runs | pass |  |
| Places in the output | pass |  |
| Programs of your own | pass |  |
| What is not there | not tested | a list of limits, nothing to run |

### debugging

5 pass, 2 partly, 2 fail, 3 not tested

| Section | Result | Note |
|---|---|---|
| Debugging (intro) | pass | Xcode's lldb-dap |
| Starting | pass |  |
| Trusting a project | pass | asks, says what runs |
| From a code lens | partly | lens menu opens; the picture test clicks beside it |
| Several at once | not tested | one session only |
| Attaching to a running adapter | **fail** | `C-c d c` never accepts the host and port (4/4); an adapter declared with `tcp` works |
| Stepping and breakpoints | **fail** | stepping works, but breakpoint dots vanish above a file's last diagnostic (2 fixtures) |
| Inline values | partly | right values, also `self = 0x…` on lines of other functions |
| Flutter: hot reload on save | not tested | no Flutter |
| Your own adapters | pass | lldb-dap declared by hand |
| Hooks and requests | pass | the key shown, `C-c z t`, is not bound by the example |
| What is not done yet | not tested | a list of limits, nothing to run |

### goto-line

1 pass

| Section | Result | Note |
|---|---|---|
| Going to a line (intro) | pass |  |

### write-file

5 pass

| Section | Result | Note |
|---|---|---|
| Writing to another file (intro) | pass |  |
| Naming the file | pass |  |
| Replacing a file | pass |  |
| When nothing is written | pass |  |
| Differences from Emacs | pass |  |

### dired

5 pass, 1 partly, 2 not tested

| Section | Result | Note |
|---|---|---|
| Directories (intro) | pass |  |
| Moving and opening | pass |  |
| Marking | pass |  |
| Deleting, copying and renaming | partly | works; with the explorer open on the same folder the raw error "the listing is out of date" was seen once |
| Editing names as text | pass |  |
| As a tree | pass |  |
| Changing how it works | not tested | settings only |
| Not there yet | not tested | a list of limits, nothing to run |

### explorer

4 pass, 1 partly, 1 fail, 2 not tested

| Section | Result | Note |
|---|---|---|
| The explorer (intro) | pass |  |
| Moving and opening | pass |  |
| Ignored files | pass |  |
| Filtering | pass |  |
| Changing files | **fail** | a new file shows in neither list while dired shows the folder (2/2); a raw error once |
| Staying up to date | partly | works without dired on the folder |
| Changing how it works | not tested | settings only |
| Not there yet | not tested | a list of limits, nothing to run |

### remote

4 pass, 2 partly, 2 not tested

| Section | Result | Note |
|---|---|---|
| Files on other machines (intro) | partly | same code path with a local shell; no ssh host |
| Completing names | pass | made-up ssh hosts, tailnet and account |
| Connecting | partly | refused ssh connection: clear message; a real login not tried |
| Saving | pass | through a method that runs a local shell |
| What runs over there | pass | dired, Git status, compile |
| GitHub and GitLab, without cloning | not tested | would call a forge |
| Other ways to reach files | pass | add-remote-method! |
| What is not done there | not tested | a list of limits, nothing to run |

### which-key

1 pass, 1 partly

| Section | Result | Note |
|---|---|---|
| What can follow a key (intro) | partly | names cut; every prefix reads "more keys…" |
| Settings | pass | delay and off, in the window and the terminal |

### help

7 pass, 1 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Help (intro) | pass |  |
| Beside the cursor | pass |  |
| A mode's keys | pass | C-h m |
| The help buffer | pass |  |
| Where something is defined | pass |  |
| At the cursor | pass |  |
| Your own commands and functions | pass |  |
| Showing text from your code | partly | the functions work; the example as printed stops the init file (2/2) |
| Limits | not tested | a list of limits, nothing to run |

### menus

3 pass, 1 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Menus (intro) | pass |  |
| Using a menu | partly | works; a set switch looks unset outside "Arguments" (window), and long entries are cut |
| Defaults and earlier arguments | pass |  |
| Making a menu | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### configuration

5 pass, 2 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Configuring Vyne (intro) | pass |  |
| The init file | pass |  |
| When it goes wrong | partly | error named with the file, but no line number; the rest of the file is dropped |
| Trying code while Vyne runs | pass |  |
| Fonts | pass | mixed-sizes picture |
| Making text larger or smaller | partly | window works, branch chip 4 px too high; the terminal says "Text scale +1" and nothing changes |
| The window | pass | window pictures |
| Limits | not tested | a list of limits, nothing to run |

### packages

7 pass, 3 not tested

| Section | Result | Note |
|---|---|---|
| Packages (intro) | pass | local file:// packages |
| Commands | pass | local file:// packages |
| What takes effect at once | pass | local file:// packages |
| The lockfile | pass | local file:// packages |
| Another machine | not tested | package-sync not run |
| When a package is broken | pass | named with how to turn it off; VYNE_SAFE not run |
| Evil | pass |  |
| Writing a package | pass | local file:// packages |
| What Vyne's packages use | not tested | for Vyne's own tests |
| Limits | not tested | a list of limits, nothing to run |

### themes

22 pass, 1 partly

| Section | Result | Note |
|---|---|---|
| Themes and settings (intro) | pass |  |
| Your own theme | pass |  |
| Built-in themes | pass |  |
| Building on another theme | pass |  |
| Trying themes | pass |  |
| Adding more themes | pass |  |
| Sharing themes as a package | pass | installed from a local repository |
| Importing a theme from Zed | pass | a made-up theme |
| The status, tab and workspace lines | pass |  |
| One face of your own | pass |  |
| Markdown | pass |  |
| The outline of popups | partly | colour and width work; the selected row is painted over the outline |
| The cursor's line | pass | window pictures |
| Weights | pass | Menlo: regular or bold, as documented |
| Families | pass | window pictures |
| Sizes | pass | window pictures |
| Line numbers | pass |  |
| The margin | pass | 0, 2, 4 and 16 |
| Scrolling | pass | `smooth-scrolling` on and off compared; easing of a wheel step not caught in a picture |
| Long lines | pass | not wrapped over 100,000 bytes, as documented |
| Blanks and indentation | pass |  |
| Settings for some buffers | pass |  |
| Settings | pass |  |

### font-lock

4 pass, 1 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Colouring text (intro) | partly | TODO words coloured; own rules not written |
| A rule | pass |  |
| A procedure | pass | one that fails is taken away, with a message |
| Faces | pass | set-face! at once |
| What is drawn over what | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### scheme

12 pass, 1 not tested

| Section | Result | Note |
|---|---|---|
| Scheme (intro) | pass |  |
| Names and symbols | pass |  |
| A command | pass |  |
| Keys | pass |  |
| Asking | pass |  |
| Commands that ask for their arguments | pass |  |
| Killing | pass |  |
| Other buffers | pass |  |
| Showing buffers | pass |  |
| Changing a function | pass |  |
| Themes | pass |  |
| Key presses | not tested | a promise, nothing to run |
| Functions | pass | C-h f |

### live

12 pass

| Section | Result | Note |
|---|---|---|
| Changing Vyne while it runs (intro) | pass |  |
| Running code | pass |  |
| Working on the buffer: `cx` | pass |  |
| Changing settings | pass |  |
| Binding keys | pass |  |
| Writing a command | pass |  |
| Changing what Vyne already does | pass |  |
| Reacting to events | pass |  |
| Colours | pass |  |
| Keeping a change | pass | init file |
| When code goes wrong | pass |  |
| Finding what you can call | pass |  |

### plugin-ui

4 pass, 6 partly

| Section | Result | Note |
|---|---|---|
| Panels and charts from Scheme (intro) | pass |  |
| A component | pass | drawn, state change redraws |
| Elements | partly | text, column, framed, row, spacer |
| A chart | partly | process monitor's only |
| Lists, trees and tables | partly | seen in Vyne's own panels |
| A list with an input line | pass |  |
| Controls | partly | seen in Vyne's own panels |
| Links within text | pass | the key shown, `C-c 8`, is not bound by the example |
| A box beside the cursor | partly | picture: square corners, half the box empty |
| Marks on text, status items and the context menu | partly | decoration picture passes; right click on code offers only "Open link" |

### process-monitor

3 pass, 1 partly, 1 fail

| Section | Result | Note |
|---|---|---|
| The process monitor (intro) | pass |  |
| What is listed | partly | lists clients, which the page says it does not |
| Figures | pass |  |
| Stopping a process | **fail** | answering yes does nothing (5 answers in 3 runs); the server and clients are refused as documented |
| From Scheme | pass | asking, then forcing, works |

### start-screen

2 pass, 1 partly

| Section | Result | Note |
|---|---|---|
| The start screen (intro) | partly | shows and opens files; ignores the folder Vyne was started in |
| Recent projects | pass |  |
| Whether it shows | pass |  |

### agent-panel

3 pass, 3 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Coding agents (intro) | pass | fake agent only |
| Agents | pass | fake agent only |
| Approving edits | pass | fake agent only |
| Mentions, plans, folding and resuming | partly | mention and plan pictures pass; no caret in the field, no chosen row; pause and resume not run |
| Agents in terminals | partly | fake CLI in window pictures; text mentions the Board, which is off |
| Agents on another machine | partly | picker lists the machines; no connection made (no host to use) |
| What is left out | not tested | a list of limits, nothing to run |

### board

8 not tested

| Section | Result | Note |
|---|---|---|
| The Board window (intro) | not tested | off in this build; C-c v and `vyne board` say so |
| Lanes, columns and drafts | not tested | off in this build; C-c v and `vyne board` say so |
| Moving cards | not tested | off in this build; C-c v and `vyne board` say so |
| The mouse | not tested | off in this build; C-c v and `vyne board` say so |
| Agents on another machine | not tested | off in this build; C-c v and `vyne board` say so |
| Attachments | not tested | off in this build; C-c v and `vyne board` say so |
| Its look | not tested | off in this build; C-c v and `vyne board` say so |
| Projects stay apart | not tested | off in this build; C-c v and `vyne board` say so |

### modes

11 pass, 1 not tested

| Section | Result | Note |
|---|---|---|
| Modes and hooks (intro) | pass |  |
| The modes there are | pass | about ten opened |
| Keys of a mode | pass |  |
| A mode of your own | pass |  |
| Hooks | pass |  |
| Before saving | pass |  |
| After saving | pass |  |
| Hooks that follow your typing | pass | one that fails is turned off, with a message |
| Hooks that set one another off | pass | stopped, with a message |
| Hooks of your own | pass |  |
| Prompts, searches and arguments | pass |  |
| Limits | not tested | a list of limits, nothing to run |

### adding-a-language

2 pass, 3 partly, 5 not tested

| Section | Result | Note |
|---|---|---|
| Adding a language (intro) | not tested | needs a grammar from the network |
| Its mode | pass | own INI mode, file pattern, status title |
| Its grammar | not tested | building one needs a download |
| Say where it comes from | partly | only the failing source: named clearly in a message |
| Link it to the mode | not tested | needs a grammar from the network |
| Add to its highlights | not tested | needs a grammar from the network |
| Its language server | partly | defining servers read; the built-in ones were run |
| Its debugger | pass | own adapter entry used for lldb-dap |
| The whole of it | not tested | needs a grammar from the network |
| Checking it works | partly | status line, C-h m and M-: forms work; no grammar built |

### display-rules

12 pass, 1 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Where buffers open (intro) | pass |  |
| Where Vyne's buffers go | pass |  |
| How many windows | pass | the default, 3 and none to take |
| A rule | pass |  |
| Panels | pass |  |
| Sizes | pass | percent only |
| Popups | pass |  |
| Popping out and docking | pass |  |
| Which rule counts | pass |  |
| When a place cannot be had | pass |  |
| Closing | partly | q works in help and popups, but loops between Git log and diff (2/2) |
| From a task | pass | message only |
| Other windows | pass | C-x 4 b |
| Limits | not tested | a list of limits, nothing to run |

### tasks

6 pass, 1 not tested

| Section | Result | Note |
|---|---|---|
| Tasks: work beside the editor (intro) | pass |  |
| Starting a task | pass |  |
| When the result arrives | pass |  |
| Listing and cancelling | pass |  |
| When a task fails | pass |  |
| Limits | not tested | a list of limits, nothing to run |
| Asking a web server | pass |  |

### stability

4 not tested

| Section | Result | Note |
|---|---|---|
| What stays the same (intro) | not tested | a promise, nothing to run |
| What version 1 keeps | not tested | a promise, nothing to run |
| What may change at any time | not tested | a promise, nothing to run |
| Changes | not tested | a promise, nothing to run |

### agents

7 pass, 1 not tested

| Section | Result | Note |
|---|---|---|
| For AI agents: configuring and extending Vyne (intro) | pass | forms used in test configurations |
| Where configuration goes | pass | forms used in test configurations |
| Settings, faces and themes | pass | forms used in test configurations |
| Commands and keys | pass | forms used in test configurations |
| Modes and hooks | pass | forms used in test configurations |
| Packages | pass | local file:// package |
| What there is to build interfaces with | pass | component, state change |
| Rules to follow | not tested | advice, nothing to run |

### keys

37 pass, 5 partly, 1 not tested

| Section | Result | Note |
|---|---|---|
| Commands and keys (intro) | pass | a sample of the keys of this section |
| Editing | pass | a sample of the keys of this section |
| Reordering and changing case | pass | a sample of the keys of this section |
| Selecting, killing and yanking | pass | a sample of the keys of this section |
| Comments | pass | a sample of the keys of this section |
| Movement | pass | a sample of the keys of this section |
| Syntax | pass | a sample of the keys of this section |
| Arguments | pass | a sample of the keys of this section |
| Files | pass | a sample of the keys of this section |
| Directories | pass | a sample of the keys of this section |
| Start screen | pass |  |
| Bookmarks | pass | a sample of the keys of this section |
| Projects | pass | a sample of the keys of this section |
| Version control | partly | most keys; rebase prompt takes no commit (3/3) |
| Buffers | pass | a sample of the keys of this section |
| Windows | pass | a sample of the keys of this section |
| Tabs | pass | a sample of the keys of this section |
| Workspaces | pass | a sample of the keys of this section |
| Language servers | pass | a sample of the keys of this section |
| Completion | pass |  |
| Prompts | partly | RET with no match says nothing on screen in the terminal |
| Scheme | pass | a sample of the keys of this section |
| Modes | pass | a sample of the keys of this section |
| Helix's languages | not tested | grammars need the network |
| Help | pass |  |
| Text size | partly | no effect in the terminal, though it says "+1" |
| Themes | pass | a sample of the keys of this section |
| Searching | pass | a sample of the keys of this section |
| Spelling | pass | a sample of the keys of this section |
| Notes | pass | a sample of the keys of this section |
| Git | pass | a sample of the keys of this section |
| Compiling | pass | a sample of the keys of this section |
| Debugging | pass | a sample of the keys of this section |
| Packages | pass |  |
| Evil | pass | a sample of the keys of this section |
| Panels from plugins | partly | one component; not all controls |
| Session | partly | C-x C-c leaves with unsaved changes and asks nothing |
| Links and the browser | pass | a sample of the keys of this section |
| Terminals and processes | pass |  |
| How keys behave | pass | a sample of the keys of this section |
| Messages | pass | a sample of the keys of this section |
| Files | pass | a sample of the keys of this section |
| Other programs | pass | a sample of the keys of this section |

### Pages of docs/features

| Page | Result | Note |
|---|---|---|
| agent | pass | fake agent |
| arguments | pass |  |
| buffers | pass |  |
| case-and-order | pass |  |
| client | pass | through both clients |
| clipboard | not tested | left alone on purpose |
| completion | pass |  |
| configuration | partly | no line numbers in init errors |
| diffs | pass |  |
| dired | pass |  |
| display-rules | pass |  |
| documentation | not tested | the site was not built |
| evil | partly | see evil rows |
| font-lock | pass |  |
| forge | partly | fake forge; plain pages |
| formatting | **fail** | stale list |
| git | partly | see "Repositories you do not trust" |
| goto-line | pass |  |
| gui | partly | 127 pictures: 118 pass, 9 stale baselines; see window problems |
| help | pass |  |
| http | pass | local server answered; plain http elsewhere refused |
| images | pass |  |
| killing | pass |  |
| language-servers | **fail** | errors of unopened files lost; Go rename refused |
| menus | partly | switch state not shown |
| modes | pass |  |
| outside | partly | grants work; agent setup refuses |
| packages | pass |  |
| process-monitor | partly | answering yes to stop does nothing |
| processes | pass |  |
| project-search | pass |  |
| projects | pass |  |
| prompts | partly | silent RET in the terminal |
| protocol | pass | through three clients |
| recovery | **fail** | offer lost with restored workspaces |
| scheme-runtime | pass |  |
| search | pass |  |
| server | pass | idle, several clients, stop, kill |
| spelling | partly | other scripts marked |
| start-screen | pass | terminal; its picture is skipped with the Board |
| state-machine | pass |  |
| status-line | **fail** | places run out |
| style | pass |  |
| syntax | pass |  |
| tabs | pass |  |
| tasks | pass |  |
| terminal | pass |  |
| text-model | pass |  |
| tracking | not tested | how the project tracks work, no feature |
| ui-inventory | pass | its views are in the rows above and the window pictures |
| ui | partly | see plugin-ui rows |
| vc | partly | see vc rows |
| which-key | partly | see which-key row |
| windows | pass |  |
| workspaces | partly | numbering, recovery offer |
| write-file | pass |  |
