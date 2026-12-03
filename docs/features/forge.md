# Code review on the forge (M9 R1a)

The reading half of R1, for users in [vc.md](../site/vc.md#reviewing-a-pull-request). The plan
is in [m9-git-plan.md](../m9-git-plan.md). R1b adds the writes: comments, replies,
resolving, viewed files, the pending review and submitting it.

## Where it is

| File | Holds |
|---|---|
| `vyne-script/src/forge.rs` | The `Forge` trait, GitHub's backend, the choice of forge from the remote, the token, and `forge-of`, `forge-pull-for-branch` and `forge-review` |
| `vyne-script/src/vcs.rs` | `patch_lines`: a forge's patch drawn as G2 draws hunks |
| `vyne-script/packages/vc/vc.scm` | `vc-review` (`R` in the status buffer), `vc-review-number` (`@`) and the review buffer |
| `vyne-script/tests/forge.rs` | A GitHub that is a small server on this machine, with canned answers |

## The trait

`Forge` is plain data and no JSON: the signed-in user's login; the open pull request of a
head branch; a pull request's header (title, body, author, state, draft, base and head,
checks, commits, and the head of your latest review); its files (path, previous path,
status, counts, patch); its review threads (path, line, start line, side, outdated,
resolved, comments). R1b adds the writes to the same trait. GitLab (R2) and Forgejo and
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

Only GETs and GitHub's one GraphQL query (a read): the pull request, `check-runs` of its
head, its commits (at most 250), its reviews, its files (at most 3000, a hundred a page)
and `reviewThreads`. A 403 or 429 with `x-ratelimit-remaining: 0` or `retry-after` is an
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
