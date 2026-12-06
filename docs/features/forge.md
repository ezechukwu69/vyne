# Code review on the forge (M9 R1 to R4)

R1a read a pull request and R1b writes a review, R2 does the same on GitLab and R3 on Forgejo and Gitea, for users in
[vc.md](../site/vc.md#reviewing-a-pull-request). The plan is in
[m9-git-plan.md](../m9-git-plan.md).

## Where it is

| File | Holds |
|---|---|
| `vyne-script/src/forge.rs` | The `Forge` trait, GitHub's backend, the choice of forge from the remote, the token, and `forge-of`, `forge-pull-for-branch`, `forge-review`, `forge-submit`, `forge-resolve`, `forge-viewed`, `forge-anchor` |
| `vyne-script/src/gitlab.rs` | GitLab's backend of the trait (R2): reads, writes, positions, the diff walk |
| `vyne-script/src/forgejo.rs` | Forgejo's and Gitea's backend of the trait (R3): reads, the one review, the `.diff` split, comments grouped into threads, `tea`'s token |
| `vyne-script/src/pending.rs` | The pending review's file (`forge-pending`) and where a comment on a row of the diff goes |
| `vyne-script/src/vcs.rs` | `patch_lines`: a forge's patch drawn as G2 draws hunks |
| `vyne-script/src/suggest.rs` | Suggestion blocks of comments (`forge-suggestions`) and applying them to the working tree with every check (`vc-apply-suggestions`) (R4) |
| `vyne-script/packages/vc/vc.scm` | `vc-review` (`R` in the status buffer), `vc-review-number` (`@`) and the review buffer |
| `vyne-script/tests/forge.rs` | A GitHub, a GitLab and a Forgejo that are small servers on this machine, with canned answers |

## The trait

`Forge` is plain data and no JSON: the signed-in user's login; the open pull request of a
head branch; a pull request's header (title, body, author, state, draft, base and head,
checks, commits, and the head of your latest review); its files (path, previous path,
status, counts, patch); its review threads (path, line, start line, side, outdated,
resolved, comments, the number of the first one, which a reply names); the files you viewed. The writes: `submit_review(number, sha, event, body, comments, replies, sent)`, `resolve(thread, bool)` and `mark_viewed(number, path, bool)`. GitLab (R2) and Forgejo and
Gitea (R3) implement it too, and the screens only use it. A thread's id is the forge's own string (GitHub's node id; GitLab's is the merge
request's number, a colon and the discussion's hex id, as the discussion is found by both).
A thread on no line (GitLab's general discussion) has an empty path and is shown under
"Discussion". `submit_review` is given `At`, the head, base and start commits the review
began on (GitLab places a comment against all three), and tells `sent` the id of each
reply, and on GitLab of each comment too, as GitLab has no review that holds them. What a forge lacks is said, never
faked.

## Choosing the forge

The remote of the current branch's upstream, else `origin`, is read with the hardened Git
(`git remote get-url`) and parsed from `https://host/o/r(.git)`, `ssh://git@host/o/r` and
`git@host:o/r.git`; a user name or password in it is dropped. github.com is GitHub; a
setting maps a self-hosted host (`forge-hosts`, `host=kind` pairs separated by commas,
the kinds github, gitlab, forgejo and gitea). gitlab.com is GitLab; codeberg.org is a Forgejo;
any other host is "no forge for HOST". Forgejo and Gitea are `https://HOST/api/v1`.
GitHub Enterprise is `https://HOST/api/v3` and `https://HOST/api/graphql`; GitLab is
`https://HOST/api/v4`, with the project named by its percent-encoded path (`a%2Fb%2Frepo`,
so groups and subgroups work).

## The token

First `gh auth token --hostname HOST` (GitHub), `glab config get token --host HOST`
(GitLab) or, for Forgejo and Gitea, the token of the `tea` login for the host, read from
tea's own file (tea has no command that prints one; see "Forgejo and Gitea" below) (a few seconds, no input, only if the tool runs, output that is not printable
is refused), else
the system keychain (service `vyne-forge`, account the host; the `keyring` crate, as the
orchestrator's key). It stays in Rust: it is never given to Scheme, a setting, a buffer or
a log, and goes only in the `Authorization` header of a request to the forge's own API
host over https (GitLab as `Authorization: Bearer`, which serves personal and OAuth
tokens; Forgejo and Gitea as `Authorization: token`). H1's errors hold no header value, and the backend also takes the token
out of what a server says. The order is now an environment variable (`VYNE_FORGE_TOKEN_HOST`, with dots as underscores, for any host; `GH_TOKEN` and `GITHUB_TOKEN` for github.com only, `GITLAB_TOKEN` for gitlab.com only), then the tool, then the keychain. `t` on the sign-in screen asks for a token with a hidden prompt (`prompt-secret!`), tries it on the forge
(`forge-keep-token`, in a task: only if the forge says whose it is is it kept) and keeps it in the keychain; it is in no
buffer, setting or log, and an error from the forge is cleaned of it. A keychain entry made by hand (`security add-generic-password -s vyne-forge -a HOST -w` on macOS), a variable or the tool's sign-in work as before. The tests ask a
server on this machine with a token set by `%forge-test-token!`, which is used for no
other server, and never touch `gh` or the keychain; `vc-forge-base` (a variable, not a
setting) names that server and is refused unless it is on this machine.

## What is asked

Reading sends only GETs and GraphQL queries: the pull request, `check-runs` of its
head, its commits (at most 250), its reviews, its files (at most 3000, a hundred a page)
`reviewThreads` and the files' viewed state. A 403 or 429 with `x-ratelimit-remaining: 0` or `retry-after` is an
error saying when to try again; nothing retries by itself. All of it runs in a task.

## Untrusted text

Every string a forge sends is cleaned as it is read: escape sequences, control characters
and the characters that reorder or hide text are taken out. Nothing is evaluated, and no
image or link is fetched. At most 20,000 lines of patches are drawn; a file past that is
a heading.

## The buffer

`*vc-diff: #N*` (`!N` on GitLab; `*vc-diff: owner/repo*` for the moment the branch is looked up), in
`vc-review-mode` (D2a). Everything is text with a row for each line (`vc-review-layout`): the
rows say what a line stands for, so that keys act on it. The header is three lines (`#N  title  state  Forge host/owner/repo`,
`head → base  by author  K files · +a −d`, the checks counted), then `▸ details` (folded
by default; a card of reviewers, labels, checks and merge, then description and commits), then each file as `▾ path  ✓ viewed` or
`○ not viewed · N threads`. Threads are lines under the changed line they are on (the last
line of a range): `("thread" id)` rows for the comments and `("pending" id thread)` rows for
your pending replies, `("pending" id "")` for a pending comment. RIGHT is a line of the new text,
LEFT of the old. A resolved thread is folded to one line, and any thread can be folded:
`RET` flips the thread's id in the view's `toggled` list, a file's path in `folded`, and
`details`; `h` sets `hide`. Outdated threads, and those on no shown line, are listed under
their file's heading. When a row is asked for its thread (`vc-review-at`), a thread's or pending
reply's own lines answer for their thread, and on a changed line the first thread or pending
comment right under it does; `c` and `S` need changed lines (threads between the ends of a
region are skipped) and refuse on a thread. "When" is `forge-ago`. Found by the branch, the buffer opens beside the status window under the stand-in name, and is shown again under its number, as a task's command cannot take the keyboard to a buffer: `C-x o` goes to it. The mode line has the segments
`vc-review-pending`, `vc-review-viewed` and `vc-review-threads`.

## Writing (R1b)

Nothing is sent but by a key the user pressed for it, and only in a task.

| Key | Sends |
|---|---|
| `c`, `r`, `d` | nothing: they change the pending review, a local file |
| `R`, `x` | after y/n, GraphQL `resolveReviewThread` or `unresolveReviewThread` with `{id}` |
| `v` | `GET pulls/N` for the pull request's node id, then `markFileAsViewed` or `unmarkFileAsViewed` with `{pr, path}` |
| `C-c C-s`, then c, a or x | each pending reply at once, `POST pulls/N/comments/{first comment}/replies`; then `POST pulls/N/reviews` with `commit_id`, `event` (COMMENT, APPROVE, REQUEST_CHANGES), `body` and `comments` (`path`, `line`, `side`, and `start_line`, `start_side` for a range) |

GraphQL values are always variables. A review with no comments, no summary and the event
COMMENT is not sent; replies already sent when the review fails are not sent again.

**The pending review** is the file `vyne/review-OWNER-REPO-N.json` in the repository's own Git
directory (`rev-parse --absolute-git-dir`, so a linked worktree has its own), made 0600 in a
0700 directory, written whole to a new temporary file and renamed. It is JSON: `version`,
`head` (the commit the review began on, which submitting places the comments on, and which
the screen says if the pull request has since moved), `body` (the summary, stored when the
submit composer is closed, so that a refusal does not lose it), `next` (the counter of ids),
`comments` (`id`, `path`, `line`, `side` RIGHT or LEFT, `start_line`, `start_side`, `body`)
and `replies` (`id`, `thread`, `to`, `body`). It holds what the user wrote and nothing
secret. A comment's row is mapped to a line by `forge-anchor`: a row with a number in the
new text is RIGHT, else one with a number in the old text is LEFT, a heading is none; a
range may start on the other side. A pending comment whose line is no longer shown is
listed under its file.

**Composers** are the files `REVIEW_EDITMSG` of the Git directory in
`vc-review-compose-mode`, as the commit message's is: `#` lines are left out. The heading
says what it is (`New comment · file lines A–B · goes into your pending review on #N`,
`Reply to author on file line N`, `Suggestion …`). `C-c C-k` closes it and keeps the text in
`vc-review-kept`, with a key of the place; a composer opened for the same place begins with it.
A refusal by the forge is shown as a `Note:` in the review buffer with what the forge said,
cleaned and with the token taken out; the pending file stays.

**The submit screen** (`*vc-review: #N*`, `!N` on GitLab; `vc-review-submit-mode`) is made by
`vc-review-submit-layout` from the review's records and the pending review, and is drawn again
whenever the review is. `c`, `a` and `x` (`u` on GitLab, which sends the event `request-changes`
and needs a summary) close it and send what the pending file holds; its summary is the file's
`body`, written by `e` in a composer of the kind `summary`. `k` removes a pending comment (asking
first); `RET` moves the review's cursor to it; `C-g` and `q` close it and send nothing.

## GitLab (R2)

What is asked: `GET /user` (the username); `merge_requests?state=opened&source_branch=B`; the
merge request (title, description, author, state, draft, branches, `diff_refs`, the head
pipeline), that pipeline's jobs as the checks (failed is a failure, any other status is shown
as it is), its commits (newest first, reversed to the oldest first the screen counts from),
`diffs` (paged: a patch from its first `@@`; the counts come from walking it), `discussions`
(paged) and `versions`. A discussion whose first note has a `position` of type text is a
thread on a line (RIGHT where there is a new line, else LEFT; a range from `line_range`;
outdated when the position's head is not the diff's head), any other is general. System
notes are left out. "Since your last review" is the head of the latest `versions` entry no
newer than your last note or approval note, or unknown.

| Key | Sends |
|---|---|
| `c`, `r`, `d` | nothing |
| `R`, `x` | after y/n, `PUT merge_requests/N/discussions/ID` with `{"resolved": bool}` |
| `v` | nothing: the file is kept in the pending file's `viewed` list |
| `C-c C-s`, then c, a or u | each reply `POST .../discussions/ID/notes`; each comment `POST .../discussions` with `body` and `position` (`position_type`, `base_sha`, `start_sha`, `head_sha`, `old_path`, `new_path`, `new_line` and/or `old_line`, and for a range `line_range` with `type`, `line_code` (`sha1(path)_old_new`), `old_line`, `new_line` of the start and end); then comment: the summary `POST .../notes` if any; approve: the summary note, then `POST .../approve` with `{"sha": head}`; request changes: the summary note (required), then `POST .../unapprove`, a 404 or 401 of which is ignored (not approved) |

An unchanged line needs both its numbers, and a renamed file its old path, so a submit reads
the diff again and finds them from it. Each reply and comment is removed from the pending file
as it goes, so submitting again after a failure does not repeat them; the error says how many
had gone. The pending file keeps `base` and `start` beside `head` (written by the `begin` of
`forge-pending` when the review is begun; files without them are read as before), and `viewed`,
which a submit keeps when it removes the rest.

Errors: 401 says to sign in again (`glab auth login --hostname HOST`); 403 or 404 that there
is no such merge request or the token cannot see it; 429, or 403 with `ratelimit-remaining: 0`
or `retry-after`, when to try again (`retry-after`, else `ratelimit-reset`); other statuses
GitLab's `message` or `error`, cleaned and cut.

## Forgejo and Gitea (R3)

One struct, `Forgejo`, serves both (they share API v1), with the kind's name (Forgejo or
Gitea, from `forge-hosts`; codeberg.org is Forgejo) kept for what it says. Owner and
repository are two path segments, each percent-encoded; a remote with more than one owner
(a GitLab subgroup) is refused.

**Sign-in.** The token of the `tea` login whose URL has the host (read from
`$XDG_CONFIG_HOME/tea/config.yml`, `~/.config/tea/config.yml`, and on macOS
`~/Library/Application Support/tea/config.yml`; only a regular file that is the current
user's and that no one else may write, at most 1 MiB, read by a few lines' parser of
`logins:` entries with `url:` and `token:`, not YAML in general), else the keychain
(service `vyne-forge`, account the host). The tests never reach either: a base on this
machine is asked with the test token. A tea login that keeps its token elsewhere (not in
the file) is not found.

**What is asked.** `GET /user` (`login`); `pulls?state=open` (paged; the one whose `head.ref`
is the branch and whose head repository is this one: a pull request from a fork is found
by `@`, not by branch); `pulls/N` (`merge_base` is the start sha, `merged` makes the state
merged, a `WIP:` title is a draft); `commits/SHA/status` (each status's `context` and
`status` are a check, `error` shown as failure); `pulls/N/commits` (the API's order is not
documented: the list is reversed if it starts with the head commit); `pulls/N/files` (paged;
names, status, counts) and `pulls/N.diff` (raw text, split on `diff --git` and matched by
path to give each file's patch from its first `@@`; a file git quotes in the diff, or
one with no hunk, has no text to show); `pulls/N/reviews` (paged: your latest submitted
review's `commit_id` is "since your last review", and a review's own text is a general
discussion, shown under "Discussion") and `pulls/N/reviews/ID/comments` for each review
that may have comments. Lists are read with `limit=50&page=N` until an empty page or
until `x-total-count` or the `Link` header say it is the last, as a server's page size is its
own.

**Threads.** The API has none: comments with one path, side and line make a thread, oldest
first. A comment with `position` (the line in the new text) is RIGHT, else one with
`original_position` (the old) is LEFT, which is assumed from Gitea's `PullReviewComment`
and not checked against a running server. A comment with neither has no place in the
diff as it is: it is outdated, grouped by path and commit and listed under its file.
Resolved is any comment having a `resolver`. A comment's line number is the one of its own
commit, so a comment made before a later push may sit on a line that has since moved: the
API does not say.

| Key | Sends |
|---|---|
| `c`, `r`, `d` | nothing |
| `x` | nothing: the screen says the API has no way to resolve a conversation (there may be one on the web page) |
| `v` | nothing: the file is kept in the pending file's `viewed` list, as on GitLab |
| `s` then c, a or r | a reply to a review's own text `POST issues/N/comments`; then one `POST pulls/N/reviews` with `commit_id` (the stored head), `event` (COMMENT, APPROVED, REQUEST_CHANGES), `body` if any and `comments`: the replies, then the comments, each `path`, `body` and `new_position` (RIGHT) or `old_position` (LEFT), the line in that file |

The API has no reply to a comment, so a reply is a comment on the same path and line (and
side) in the same review, which Forgejo and Gitea show in the same conversation; a reply to
an outdated comment, which has no line, is refused before anything is sent. It has no range
either: a range comment goes on its last line with `(lines A to B)` as its first line, and
the submit composer says so. Errors: 401 says to sign in again; 403 or 404 that there is no
such pull request or the token cannot see it; 429, or 403 with `x-ratelimit-remaining: 0` or
`retry-after`, when to try again; others the API's `message` (and `errors`), cleaned and
cut. A failed review keeps the pending file as it was.

## Suggestions (R4)

**Writing.** `S` (`vc-review-suggest`) is `c` with the lines of the new text in a fence as the
composer's first lines, so the pending comment is an ordinary one (`forge-anchor`, RIGHT side
only, anchored on the last line of a range). The rows must all be `diff` rows of one file
with a number in the new text, so a removed line, a heading or a note is refused plainly. The
fence is `suggestion` for GitHub, Forgejo and Gitea (Forgejo shows it as code; the composer's
heading says it cannot be applied there) and `suggestion:-N+0` for GitLab, N being
last line minus first line. The composer's text drops lines that start with `#`, except
between fence lines (`vc-review-compose-text`), as code has them.

**Reading.** `forge-suggestions kind line start body` gives `(first last text)` for each block
of a comment. Fences of ``` or ~~~ (closed by the same mark, at least as long), CRLF read as
LF, indentation tolerated; the info string must be exactly `suggestion` or `suggestion:-A+B`;
any other fence is skipped whole with what it holds, and a block never closed is not one.
The lines a block replaces: GitLab, from the line minus A to the line plus B; the others, the
thread's `start_line` to `line`. A thread has a suggestion (`vc-review-suggestion`) if it is on
the RIGHT side, has a line and is not outdated; it takes the first block of the latest comment
that has one. The review's layout draws "suggestion · lines" after the thread's rows (or on the
folded line of a resolved one).

**Applying.** `a` (one thread, resolved or not) and `A` (the open ones, or those whose lines
are in the region) call `vc-apply-suggestions root head ((path first last text expected) ...)`,
where `expected` is what the review's own diff shows on those new lines. `suggest.rs` `plan`
makes every check before `apply` writes: `rev-parse HEAD` equals the pull request's head;
`vcs::inside` (no empty, absolute, `..` or `.git` part); the path is a plain file by
`symlink_metadata` whose parent resolves inside the repository; `ls-files` keeps it;
`status --porcelain=v2` of it is empty (nothing staged, unstaged or untracked); sorted by
start, no two edits of a file overlap; the lines read equal `expected` and exist. Each file
is edited in memory from the bottom up, keeping CRLF if it has any and the lack of a final
line break, then written to a temporary file beside it with the file's mode and renamed
over it. Vyne has no buffer write path for a package that updates open buffers, so Scheme
then reads again, with `revert-buffer-by-id!`, the buffers visiting a changed file that hold
nothing unsaved and names those that do. Scheme stages the files (`vc-git-stage-files`: G4
commits what is staged) and opens `COMMIT_EDITMSG` through the same files and keys as a
commit from the status buffer, with "Apply suggestions from code review" and
`- author: path, line N`; a composer that holds unsaved text is not replaced, and applying
is refused first. Nothing is pushed and no request is made.

Tests: `suggest.rs` (fences, ranges, each refusal and the bottom-up edit on temporary
repositories) and `tests/forge.rs` (a GitHub whose head is the repository's HEAD: marks, `a`,
`A`, refusals, `S`, GitLab's fence for a range, Forgejo's heading).

## The review screens of D2b

All are reads, GET only; nothing is sent but by submitting. The token stays in Rust.

- **Header.** `Pull` carries reviewers (`approved`, `changes`, `requested`), labels and a
  merge verdict (`ready`, `blocked`, `unknown`, with the forge's words): GitHub's
  `requested_reviewers`, reviews and `mergeable_state`; GitLab's `reviewers`, `/approvals` and
  `detailed_merge_status`; Forgejo's `requested_reviewers`, reviews and `mergeable`. They are in the
  folded `▸ details` and the verdict is on the third header line.
- **Checks** (`K`, `*vc-checks: #N*`). `Forge::check_log` is GitHub's job log
  (`/actions/jobs/ID/logs`, whose redirect to another host drops the token, since `http.rs` keeps only
  carried headers there), or for a check that is no job the check run's output and annotations;
  GitLab's `/jobs/ID/trace`; Forgejo says it keeps no log of a status. `digest` reads a log: strips the
  CI timestamps, finds errors and warnings and the `-->` place under them, errors first, at most 40
  problems and the last 5000 lines. RET on a place shows it in the diff. `R` asks, then
  `Forge::rerun` runs the failed ones again (GitHub: the failed jobs of each Actions run; GitLab: each
  job; Forgejo cannot).
- **Commits** (`m`, or RET on a commit in the details; n and p step, A is the whole pull request).
  `Forge::commit_files` reads one commit's files, oldest first.
- **Since my last review** (`w`). `Forge::compare_files` from the commit of your last submitted review to the
  head. GitHub's three-dot compare is refused when the pull request was force-pushed (the merge base is
  not that commit); GitLab compares straight; Forgejo cannot compare and says so. In a commit or since
  view there are no threads or pending comments, and `c`, `S`, `a` and `v` refuse.
- **Batch** (`B` on a suggestion, `C-c C-a` applies). The same checks as `a` (`suggest.rs`, unchanged) apply to the batch as one.
- **Sign-in** (`*vc-signin: HOST*`, when no token is found): says what holds a token (the tool, the
  variable names, the keychain entry) without ever reading one out; `r` reads again, `q` leaves.

## Issues, pull requests and notifications (M26: R5, R6)

For users: [vc.md](../site/vc.md#issues-pull-requests-and-notifications). GitHub only; GitLab, Forgejo and Gitea
have their review (R2, R3) but no lists, issues or notifications yet, and say so.

| File | Holds |
|---|---|
| `vyne-script/src/topics.rs` | The local store, the GitHub calls of R5 and R6, and the functions Scheme calls (`forge-cached`, `forge-refresh`, `forge-topic`, `forge-act`, `forge-draft`, `forge-pull-draft`, `forge-merge-facts`, `forge-checkout`) |
| `vyne-script/src/review_agent.rs` | R7: `forge-agent-review` |
| `vyne-script/packages/vc/vc.scm` | The section "Issues, pull requests and notifications (M26)": the list `*forge: OWNER/REPO*`, a topic `*forge: #N*`, `*forge: notifications*`, the composer `FORGE_EDITMSG` |

**The store** is `<git-common-dir>/vyne/forge/OWNER-REPO.json` (a worktree shares it) and `drafts.json`
beside it, written with mode 600 by `pending::write_private`, never holding a token. A read is incremental: issues and pull
requests by REST `since` (updated first, the first read only what is open), checks, review state, head and base of the open pull
requests by one GraphQL query. Opening the list reads only the store, so it works offline and never waits for the network; `g`
reads what changed, in a task. A forge's text is cleaned (`clean`) on its way into the store, so a control sequence in a title
cannot reach a buffer.

**Writes** (`forge-act`) are only ever the result of a key: an issue, a comment, an edit, close or reopen, labels, assignees,
reviewers, a pull request, a merge, the deletion of its branch, and a notification's done, read or mute. A merge sends the head
that was shown (`sha`), so GitHub refuses it if the branch moved; Vyne asks, in words, "Vyne can't undo a merge". A text being
written is a draft on disk (`C-c C-k` keeps it; a failed send keeps it; so do the review comments' composers, key `review ...`).
A pull request is not pushed by Vyne: with the branch not on the remote as it is here, `C-c C-c` says push first.

**Checking out** (`o`, `b`) fetches `refs/pull/N/head` into `pr-N` (never forced) with the hardened remote command
(`pr-fetch`, as `fetch` is) and switches to it.

**Agent review** (R7, `i` in a review): the agent is run headless (`vyne_acp::board::VyneAcp::run`: nobody can be asked, so
each request of its own is refused, no file or terminal API is offered) with the changes as text and no tool; asking is a
yes/no question first, as the changes leave the machine. Its answer is untrusted: it is read as JSON, each comment is cleaned,
cut to 2000 characters and kept only if it is on a line the patch shows (`places`), at most 30; they go into the pending review
with `by` set to the agent, which the review shows as "A AGENT drafted". The agent has no way to submit: `forge-submit` is only
a key of the user's. `vc-review-agent-name` names the agent (else the first installed).
