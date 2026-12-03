# M9 — Git and JJ: implementation plan

Status: agreed by the owner on 2026-12-03, with the five decisions of section 2 as
recommended. PLAN.md's M9 section holds the step list.

## 1. Shape

A bundled package, `vc` (`crates/vyne-script/packages/vc/`: a `vyne-package` manifest
with `api 1`, and Scheme files), wired in through `include_str!` in
`vyne-script/src/packages.rs` the way `search` and `evil` are. The package can be removed
and the editor still works. M27's built-in `git.scm` (status segment, change marks,
`C-x v` commands) stays built in and is not part of the package.

**Rust does the parts that can break things or have to be fast**, in a new
`vyne-script/src/vcs.rs` (registered like `directories.rs`), each one a Scheme function:

| Rust | Why Rust |
|---|---|
| Find a repository and its kind (`git`, `jj`, both) | shared with M27 (`repository::git_directory`) |
| Parse `git status --porcelain=v2 -z --branch` | output that is stable across versions; extends `repository::statuses`, which reads v1 today |
| Parse unified diffs into files, hunks and lines | used by staging, the diff views and the merge editor |
| Build a patch from chosen hunks or lines, run `git apply --cached --check`, then apply | **the index-corruption risk**: never apply a patch that fails `--check` |
| Parse `git log -z` with a fixed format, and lay out the graph's lanes | large logs, paged |
| Parse conflicts (Git's stages `:1:2:3`, markers, JJ's conflict form) | the merge editor's model |
| Run JJ reads with templates (`-T`, explicit separators, `--color=never`) | stable parsing |

All reads go through M27's hardened `git()` with `run_while` (time limit, size limit,
listed in the process monitor, killed when no longer wanted), on task threads
(`start-task!`), so a large repository never delays typing.

**Scheme does what is shown and asked**: the buffers, sections, keys, transient menus
(M2's `menus.scm`), the commit message buffer, and the choice between Git and JJ.

**What is already there and gets reused, not rebuilt:** `diff.rs` (`between`, `render`:
syntax colours and word-level faces), `set-diff-text!`, `%diff-parts`, `%to-diff`,
`%diff-folds` (moving between and folding diff parts), the `diff-*` and `merge-*` faces of
the design scheme, M20's canvas (for the commit graph), M22's terminal (for anything
that needs a password), `vyne-server/tests/git.rs` (tests against throwaway repositories).

## 2. Decisions for the owner (my recommendation first; reverse any)

1. **Status, log and diff are text buffers, not M20 surfaces.** M20 has your item that
   feature packages use the UI framework. But M20 decision (9) and the M28 inventory say
   text that is read with its syntax colours, searched and copied stays text with
   decorations (as project search results did). A status buffer is mostly diff hunks with
   syntax and word colours, which `diff.rs` already draws as text and surfaces cannot
   colour per word. So: text buffers with foldable sections (`▾`/`▸`, as the design scheme
   says), and M20 used where it fits: the commit graph in the log on a canvas, the merge
   editor's toolbar, and a branch/worktree list as a `ui-table`. I record this in the M28
   inventory.
2. **Commands that change things run real Git, not the hardened one.** The hardened one
   turns off hooks, remote protocols and password prompts, so push, fetch and pull would
   fail and commit would skip `pre-commit`. Commit, push, pull, fetch, rebase, merge and
   checkout run plain `git` as a visible process (its output in a `*vc-process*` buffer,
   shown on failure). That runs the repository's hooks, which is the untrusted-code risk
   M15 names but has not built. Proposal: ask once per repository ("Run this
   repository's hooks? yes / no hooks / never"), remembered in the data directory; "no
   hooks" keeps `core.hooksPath=/dev/null`. Passwords and SSH passphrases go through a
   small askpass that asks in the minibuffer prompt, so no terminal is needed.
3. **Keys:** Magit's (`C-x g` opens status; in it `s` `u` `k` `c` `b` `l` `d` `f` `F` `P`
   `r` `m` `z` `Z`, `TAB` folds, `g` refreshes, `q` leaves, `?` shows the menu). With Evil
   the vc modes join `%evil-motion-modes`, as dired's do, so `j`/`k` move and the mode's
   own letters stay.
4. **JJ:** colocated repositories (both `.jj` and `.git`) open as JJ. Background reads use
   `--ignore-working-copy` (JJ otherwise snapshots and records an operation on every
   read); `g` snapshots. `split` and `squash -i` first by files (`jj split <paths>`); Vyne
   as JJ's diff editor (choosing lines) later, in J3. JJ repositories get M27's change
   marks too, in J1 (this settles M27's open question).
5. **The design's M9 screens:** the design scheme lists screens for status, staging, log,
   diff, commit, branches, worktrees, menus, the merge editor and Jujutsu, kept privately
   by you. Please send screenshots of them before G4 (G1–G3 follow the scheme's faces and
   sizes, which I'll show you).

## 3. Steps in build order

One commit each, narrow tests while building, the full suite in CI at the end.
Order follows M9's suggested order: Git status, diff, stage, commit; the rest of Git
and the merge editor; then JJ.

- **G1 Status, read only (first slice).** `vcs.rs`: repository kind, porcelain v2 parser
  (branch, upstream, ahead/behind; staged, unstaged, untracked, unmerged, renames), the
  unified diff parser. Package skeleton bundled. `vc-status` (`C-x g`) opens
  `*vc: <repo>*` in `vc-status-mode`: a head line (branch, upstream, ahead/behind), then
  Untracked, Unstaged, Staged, Unmerged sections with files. `TAB` folds a section or
  opens a file's hunks inline (drawn by `diff.rs`), `n`/`p` move between sections, files
  and hunks, `RET` visits the file at the hunk's line, `g` refreshes (off the typing
  path), `q` leaves. Tests: parser units (renames, spaces and newlines in names,
  detached head, no upstream); one test against a throwaway repository that checks the
  buffer's text.
- **G2 Stage and unstage by file and hunk; discard.** `s` `u` `S` `U` on a file, a
  section or a hunk; `k` discards after asking (untracked files go to the system bin
  if there is one, else ask again). Rust builds the patch, checks, applies. Tests: hunk
  staging with renames, a missing final newline, CRLF files, binary files refused.
- **G3 Stage by line.** A region inside a hunk stages or unstages just those lines (Rust
  recounts the hunk). Tests as G2 plus first/last lines, adjacent hunks.
- **G4 Commit.** `c` opens a transient menu (commit, amend, extend, reword, fixup;
  switches `--all`, `--signoff`, `--no-verify`, `--allow-empty`). The message is a buffer
  (`vc-commit-mode`, with the staged diff beside it); `C-c C-c` commits with
  `git commit -F`, `C-c C-k` cancels and keeps the text. Decision 2 applies from here.
- **G5 Diff views.** `d` menu: unstaged, staged, a commit, a range, a file's history
  (the canvas's `FileHistory` and `VcDiffMenu`, where file history is `f`).
  Word-level and syntax colours from `diff.rs`; a large diff is parsed on a task and shown
  file by file, folded past a size.
- **D1 Design pass** (added 2026-12-03, after the owner chose the canvas's screens). The
  status and commit screens matched to the canvas, checked by `--capture` on a scratch
  clone of this repository with staged, unstaged and untracked changes and a fresh server
  per shot: the head line with the commit's subject and an `Upstream:` line; no line
  numbers; `+N −M` and `▾`/`▸` on file rows; hunks in G5's diff colours; one key bar for
  every vc buffer, an M20 bottom panel ("Here" actions for what is at point, "Menus"),
  shared by the later screens; a vc status line item and the mode named "Git status";
  the summary's count out of 72; the hooks question checked against its panel. From D1
  on, each step ends with a capture checked against its canvas screen, and its PLAN.md
  item lists what still differs.
- **H1 HTTP client for Scheme** (asked for by the owner on 2026-12-03, "instead of curl"). A
  general helper, not part of `vc`: Rust's `ureq` with `rustls` (pure Rust, no OpenSSL),
  added to the workspace for this. `(http-request cx method url headers body then)` runs on
  a task and runs the command `then` with the status, headers and body; a time limit,
  limits on the body's size and on redirects (never from HTTPS to HTTP), cancellation
  when the asker goes, an entry in the process monitor. It keeps no cookies or
  credentials of its own, and an `Authorization` header is never logged. Plain `http://`
  only to the local machine. R1 reaches the forges' APIs through it; Board's orchestrator,
  which runs `curl` today (`board-orchestrator/src/direct.rs`), can move to it later.
- **F1 Variable font sizes** (M14's item, asked for by the owner on 2026-12-03, "right
  after H1"). A face may carry `scale` (1.0 to 3.0). Design:
  - *The server owns line heights, in base rows.* A line's weight is the largest scale
    among the `font_lock` and `highlights` faces on it, never below 1 (one function in
    vyne-core). The server uses it to fit lines into `rows`, in `follow`, and to wrap a
    line at `columns / weight` cells; the GUI draws a row `line_height * weight` high,
    by the same formula, so the two cannot drift. `rows`, `Resize`, splits, tab lines and
    floating windows stay in base lines; `offset` is in base-line units.
  - *Only a client that says so is weighted.* A session has one client; `Capabilities`
    gains `scaled_faces`, which the GUI sets and the terminal client does not, so a
    terminal still gets every line that fits.
  - *Signs, notes, stretches and popup rows ignore scale* in this step.
  - Order: F1a, steps 1 and 2 with scaled wrapping (a scale alone shows nothing); F1b,
    the spots still on the cell grid (end-of-line cursor, line breaks, indent guides,
    whitespace marks); F1c, a family per face, which proportional advances make
    incompatible with server-side wrapping, so it either has the client report widths
    or stays "Not yet"; F1d, typing timed in a long file of mixed sizes. The vc status
    headings (font-lock faces) are the first users, checked by capture.
    F1b is built; `Editor::line_weight` counts the same faces as the view (font lock and
    what procedures said, syntax, semantic tokens, decorations). `gj`/`gk` (script's
    `wrapped-rows`) and paging still wrap by base columns: they have no line weights.
- **R1 Code review on the forge** (M21's review, brought forward by the owner on
  2026-12-03). The forge interface, GitHub first, in Rust: sign-in through the `gh` tool
  if it is signed in, else a token kept in the system keychain (never in settings,
  buffers or logs); a pull request's header (title, branches, checks, its commits, and
  the changes since your last review: the canvas's `PrHeader`, `PrChecks`, `PrCommits`,
  `PrSinceLast`), files, diff and review threads read over GitHub's
  API on a worker, rate limits respected. The diff is shown in G5's view, and threads as
  `above` decorations (M20) on their lines, outdated ones marked. Comment on a line or a
  range, reply, resolve, mark a file viewed; a pending review is kept locally (in the
  repository's Git directory) so it survives restarts, and a failed submission keeps the
  text; submit as comment, approval or request for changes from a transient menu. Nothing
  goes to the forge unless asked; forge text is untrusted and cannot run commands or
  fetch remote content. M21 keeps the rest: issues, lists, notifications, suggestions and
  merging.

  Other forges (asked for by the owner on 2026-12-03). R1 defines one Rust trait, `Forge`,
  with what review needs: who is signed in, a pull request's files and diff base, its
  threads, adding, replying to and resolving comments, a pending review and submitting
  it. Each forge implements it, and the review screens only use the trait. The forge is
  chosen from the remote's host (github.com, gitlab.com, codeberg.org), and a setting
  maps a self-hosted host to its kind. What a forge lacks is said plainly in the screen
  rather than faked.
- **R2 GitLab.** Merge requests through the same screens: discussions on lines and
  ranges, resolving, approving. Sign-in with `glab` if it is signed in, else a token in
  the keychain. GitLab has no "request changes" state: that choice posts the summary and
  removes an approval. GitLab's API keeps no viewed files, so Vyne keeps them with the
  pending review.
- **R3 Forgejo and Gitea.** One backend for both (Codeberg and self-hosted); their review
  API is close to GitHub's, with approve, comment and request changes. Sign-in with `tea`
  or a token. Bitbucket and others are left to packages, through the trait exposed to
  Scheme.
- **R4 Suggestions** (from M21; the canvas's `PrSuggest`). Write a suggestion by editing
  the proposed code in the composer; apply others' as commits, one or several at once,
  through G4's commit path.
- **D2 Design pass on the code review screens.** The review screens are drawn on the canvas
  first, then R1 to R3 are matched to them and checked by capture, with what a forge
  lacks shown as the screens say.
- **G6 Log.** `l` menu (current, all, a file, a range; switches). Rust parses and pages;
  the graph drawn on an M20 canvas beside the rows, or as box characters in the terminal
  client. `RET` shows the commit; from a commit: checkout, cherry-pick, revert, reset.
- **G7 Branches, checkout, worktrees** (`VcBranches`, `VcWorktrees`). `b` and `Z` menus; branch list as a `ui-table`.
- **G8 Remotes** (`VcProcess`, `VcProcessFail`: progress, a rejected push, a pull stopped
  on a conflict, the passphrase prompt). `f` fetch, `F` pull, `P` push, `r` rebase (onto, continue, skip, abort,
  and the interactive todo as an editable buffer, the canvas's `RebaseTodo`), `m` merge,
  `z` stash with a stash list (show, apply, pop, drop; `Stashes`). Ahead/behind in the
  status buffer.
- **R5 Pull requests** (from M21; `PrCreate`, `PrCheckout`, `PrMerge`). Create from the
  current branch after G8's push, check out through G7, update, request reviewers, merge
  and close, each behind a transient menu and sent only when asked.
- **R6 Lists, issues, notifications** (from M21; `PrList`, `Issue`, `Notifications`). Pull
  requests, issues, comments and notifications read into a local store on a worker,
  incrementally and within rate limits, readable offline; lists with filters; issues
  created, edited, commented, labelled, assigned, closed and reopened; topics reached from
  the status buffer.
- **R7 Agent review** (`AgentReview`). An agent through M41's ACP add-on reviews a pull
  request and drafts comments into the pending review; the user edits and sends them. The
  agent never reaches the forge itself.
- **D3 Design pass** on the pull request, issue, notification, agent review, rebase and
  stash screens, checked by capture against the canvas.
- **G9 Merge editor, text conflicts.** Rust conflict model from Git's stages. Base, ours,
  theirs and the editable result together, in the `merge-*` faces, word-level
  differences; take ours, theirs, both or neither per conflict or the whole file; move
  between conflicts; undo; nothing written as resolved unless asked; markers left in the
  result reported first; mark resolved (`git add`) and continue the merge or rebase.
  Checked against your merge editor screen first.
- **G10 Merge editor, the rest** (`VcMergeOther`). Renamed, deleted and binary conflicts; started as Git's
  merge tool (`vyne mergetool`, documented with the `git config` lines).
- **G11 Blame** (`Blame`). Each line's commit, author and age beside the text, from
  `git blame --porcelain` parsed in Rust on a task; moving to the blame before a line's
  commit.
- **G12 Bisect** (`Bisect`). Start, mark good or bad, skip, the remaining range shown,
  reset; real Git as a process, as for G4.
- **J1 JJ reads.** The shared interface: `vc` procedures dispatch on the repository's kind
  and keep what differs (Git's index; JJ's working-copy change, change ids, operations).
  Status and log for JJ, M27's change marks in JJ repositories.
- **J2 JJ changes.** describe, new, squash, split by files, edit, abandon, bookmarks,
  workspaces, `jj git fetch`/`push`, undo by operation log.
- **J3 JJ conflicts and line choices** (`VcJjSplit`: lines, hunks, files, or whole
  Tree-sitter syntax items such as a function, chosen for the first change). JJ conflicts in the merge editor; Vyne as JJ's diff
  editor for `split -i` and `squash -i`.

M9's PLAN.md items map onto these: shared interface (J1, with G1–G8's Rust laid out to
allow it), status/log/diff (G1, G5, G6), stage by file/hunk/line (G2, G3), JJ verbs
(J2, J3), commit/branch/checkout/worktrees (G4, G7, J2), push/pull/fetch/rebase (G8,
J2), transient menus (G4 on), merge editor (G9, G10, J3), the M26 package items (G1,
documented API version in the manifest and docs).

## 4. Risks and how each is met

- Output changes between versions: porcelain v2, `-z`, fixed `--format`/`-T` templates,
  never the human output; the parser tests hold samples from Git 2.54 and JJ 0.44.
- The index corrupted by a bad patch: patches built in Rust from the parsed diff, checked
  with `git apply --cached --check` before every apply, refused if the file changed since
  the diff was read.
- Large repositories and diffs: everything on task threads with M27's limits and
  cancellation; diffs paged by file.
- Running a repository's code: decision 2.

## 5. Not in M9

Submodule management, Git LFS beyond what M27 does, signing set-up. Forges, blame and
bisect were here until 2026-12-03, when the owner moved M21 in and the canvas drew them.
