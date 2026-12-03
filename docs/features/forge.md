# Code review on the forge (M9 R1)

R1a read a pull request and R1b writes a review, for users in
[vc.md](../site/vc.md#reviewing-a-pull-request). The plan is in
[m9-git-plan.md](../m9-git-plan.md).

## Where it is

| File | Holds |
|---|---|
| `vyne-script/src/forge.rs` | The `Forge` trait, GitHub's backend, the choice of forge from the remote, the token, and `forge-of`, `forge-pull-for-branch`, `forge-review`, `forge-submit`, `forge-resolve`, `forge-viewed`, `forge-anchor` |
| `vyne-script/src/pending.rs` | The pending review's file (`forge-pending`) and where a comment on a row of the diff goes |
| `vyne-script/src/vcs.rs` | `patch_lines`: a forge's patch drawn as G2 draws hunks |
| `vyne-script/packages/vc/vc.scm` | `vc-review` (`R` in the status buffer), `vc-review-number` (`@`) and the review buffer |
| `vyne-script/tests/forge.rs` | A GitHub that is a small server on this machine, with canned answers |

## The trait

`Forge` is plain data and no JSON: the signed-in user's login; the open pull request of a
head branch; a pull request's header (title, body, author, state, draft, base and head,
checks, commits, and the head of your latest review); its files (path, previous path,
status, counts, patch); its review threads (path, line, start line, side, outdated,
resolved, comments, the number of the first one, which a reply names); the files you viewed. The writes: `submit_review(number, sha, event, body, comments, replies, sent)`, `resolve(thread, bool)` and `mark_viewed(number, path, bool)`. GitLab (R2) and Forgejo and
Gitea (R3) implement it, and the screens only use it. What a forge lacks is said, never
faked.

## Choosing the forge

The remote of the current branch's upstream, else `origin`, is read with the hardened Git
(`git remote get-url`) and parsed from `https://host/o/r(.git)`, `ssh://git@host/o/r` and
`git@host:o/r.git`; a user name or password in it is dropped. github.com is GitHub; a
setting maps a self-hosted host (`forge-hosts`, `host=kind` pairs separated by commas,
the kinds github, gitlab, forgejo and gitea). gitlab.com and codeberg.org are known but
refused until R2 and R3 ("cannot review yet"); any other host is "no forge for HOST".
GitHub Enterprise is `https://HOST/api/v3` and `https://HOST/api/graphql`.

## The token

First `gh auth token --hostname HOST` (a few seconds, no input, only if `gh` runs), else
the system keychain (service `vyne-forge`, account the host; the `keyring` crate, as the
orchestrator's key). It stays in Rust: it is never given to Scheme, a setting, a buffer or
a log, and goes only in the `Authorization` header of a request to the forge's own API
host over https. H1's errors hold no header value, and the backend also takes the token
out of what a server says. There is no command to store a token yet: Vyne has no secret
prompt, so only `gh`'s sign-in, or a keychain entry made by hand, works. The tests ask a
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

`*review: owner/repo*` (by the branch) or `*review: owner/repo#N*` (by number), in
`vc-review-mode`: a header, the files with their patches drawn as G2 draws hunks, and each
thread as `above` decorations on its line (RIGHT is a line of the new text, LEFT of the
old), a resolved one folded to a line. Outdated threads, and those on no shown line, are
listed under their file's heading. The buffer opens at once, in the window the key was
pressed in, as a task's command cannot take the keyboard to a buffer.

## Writing (R1b)

Nothing is sent but by a key the user pressed for it, and only in a task.

| Key | Sends |
|---|---|
| `c`, `r`, `d` | nothing: they change the pending review, a local file |
| `x` | after y/n, GraphQL `resolveReviewThread` or `unresolveReviewThread` with `{id}` |
| `v` | `GET pulls/N` for the pull request's node id, then `markFileAsViewed` or `unmarkFileAsViewed` with `{pr, path}` |
| `s` then c, a or r | each pending reply at once, `POST pulls/N/comments/{first comment}/replies`; then `POST pulls/N/reviews` with `commit_id`, `event` (COMMENT, APPROVE, REQUEST_CHANGES), `body` and `comments` (`path`, `line`, `side`, and `start_line`, `start_side` for a range) |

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
`vc-review-compose-mode`, as the commit message's is: `#` lines are left out. A refusal
by the forge is shown as a `Note:` in the review buffer with what the forge said, cleaned
and with the token taken out; the pending file stays.
