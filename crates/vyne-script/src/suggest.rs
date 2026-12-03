//! Suggestions in a code review (R4): reading the suggestion blocks of a thread's comments,
//! and applying some to the working tree. Applying is local: it edits files and sends
//! nothing. Every check is made before any file is touched. See `docs/features/forge.md`.

use std::collections::BTreeMap;
use std::path::Path;

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::{repository, vcs};

/// A suggestion block of a comment: the lines it asks to replace as GitLab says them (that
/// many above the comment's line and below it), and the new text, a line break after each
/// of its lines (so a block with no lines, which deletes, is empty).
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Fence {
    pub above: u64,
    pub below: u64,
    pub text: String,
}

/// A fence's mark, its length and what follows it, if the line opens or closes one.
fn fence_of(line: &str) -> Option<(char, usize, &str)> {
    let line = line.trim_start_matches([' ', '\t']);
    let mark = line
        .chars()
        .next()
        .filter(|mark| matches!(mark, '`' | '~'))?;
    let length = line.chars().take_while(|&one| one == mark).count();
    let info = line[length..].trim();
    // Backticks after backticks are inline code, as Markdown has it.
    (length >= 3 && !(mark == '`' && info.contains('`'))).then_some((mark, length, info))
}

/// "suggestion" is one line, "suggestion:-A+B" (GitLab) the lines from A above to B below.
fn offsets(info: &str) -> Option<(u64, u64)> {
    if info == "suggestion" {
        return Some((0, 0));
    }
    let (above, below) = info.strip_prefix("suggestion:-")?.split_once('+')?;
    let number = |text: &str| {
        text.chars()
            .all(|digit| digit.is_ascii_digit())
            .then(|| text.parse().ok())
            .flatten()
    };
    Some((number(above)?, number(below)?))
}

/// The suggestion blocks of a comment, in order. Fences of other kinds are skipped whole,
/// so a suggestion shown inside one is not taken; a block never closed is not one.
pub(crate) fn fences(body: &str) -> Vec<Fence> {
    let body = body.replace("\r\n", "\n");
    let lines: Vec<&str> = body.split('\n').collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let Some((mark, length, info)) = fence_of(lines[at]) else {
            at += 1;
            continue;
        };
        let closes = |line: &str| {
            fence_of(line).is_some_and(|(other, long, rest)| {
                other == mark && long >= length && rest.is_empty()
            })
        };
        let Some(end) = (at + 1..lines.len()).find(|&n| closes(lines[n])) else {
            break;
        };
        if let Some((above, below)) = offsets(info) {
            let text = lines[at + 1..end]
                .iter()
                .map(|line| format!("{line}\n"))
                .collect();
            found.push(Fence { above, below, text });
        }
        at = end + 1;
    }
    found
}

/// The lines a block replaces, first and last (from 1), given the line the thread is on and
/// its first line if it spans several. GitLab says them in the block; the others by the span.
pub(crate) fn lines_of(
    fence: &Fence,
    gitlab: bool,
    line: u64,
    start: Option<u64>,
) -> Option<(u64, u64)> {
    let (first, last) = if gitlab {
        (
            line.checked_sub(fence.above)?,
            line.checked_add(fence.below)?,
        )
    } else {
        (start.filter(|&start| start <= line).unwrap_or(line), line)
    };
    (first >= 1).then_some((first, last))
}

/// One replacement: lines `start` to `end` of a file, which must read `expected` now (a
/// line break after each), become `text`.
#[derive(Debug, Clone)]
pub(crate) struct Edit {
    pub path: String,
    pub start: usize,
    pub end: usize,
    pub text: String,
    pub expected: String,
}

fn lines_without_breaks(text: &str) -> Vec<&str> {
    text.split_inclusive('\n')
        .map(|line| line.trim_end_matches('\n').trim_end_matches('\r'))
        .collect()
}

/// What each file would hold after the edits, or why they cannot be made. Nothing is
/// written here, and nothing is read but through the hardened Git and the files named.
fn plan(root: &Path, head: &str, edits: &[Edit]) -> Result<BTreeMap<String, String>, String> {
    if edits.is_empty() {
        return Err("There is nothing to apply".to_owned());
    }
    let now = repository::query(root, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
        .map_err(|_| "This repository has no commits".to_owned())?;
    let now = String::from_utf8_lossy(&now).trim().to_owned();
    if head.is_empty() || !now.eq_ignore_ascii_case(head) {
        return Err(format!(
            "The repository is at {}, not at the pull request's head {}: check out its branch and pull first",
            now.get(..7).unwrap_or(&now),
            head.get(..7).unwrap_or(head)
        ));
    }
    let top = std::fs::canonicalize(root)
        .map_err(|error| format!("cannot read the repository: {error}"))?;
    let mut by_path: BTreeMap<&str, Vec<&Edit>> = BTreeMap::new();
    for edit in edits {
        by_path.entry(edit.path.as_str()).or_default().push(edit);
    }
    let mut planned = BTreeMap::new();
    for (path, mut mine) in by_path {
        vcs::inside(path)?;
        let file = root.join(path);
        let kind = std::fs::symlink_metadata(&file)
            .map_err(|error| format!("cannot read {path}: {error}"))?;
        if !kind.file_type().is_file() {
            return Err(format!("{path} is not a plain file"));
        }
        let parent = file
            .parent()
            .and_then(|parent| std::fs::canonicalize(parent).ok());
        if !parent.is_some_and(|parent| parent.starts_with(&top)) {
            return Err(format!("{path} is not inside the repository"));
        }
        let listed = repository::query(root, &["ls-files", "-z", "--", path])?;
        if listed.split(|&byte| byte == 0).next() != Some(path.as_bytes()) {
            return Err(format!("{path} is not a file Git keeps"));
        }
        let changed = repository::query(
            root,
            &[
                "status",
                "--porcelain=v2",
                "-z",
                "--untracked-files=all",
                "--",
                path,
            ],
        )?;
        if !changed.is_empty() {
            return Err(format!(
                "{path} has changes of your own, staged or not: commit or put them aside first"
            ));
        }
        let text = String::from_utf8(
            std::fs::read(&file).map_err(|error| format!("cannot read {path}: {error}"))?,
        )
        .map_err(|_| format!("{path} is not UTF-8 text"))?;
        let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_owned).collect();
        // Bottom-up, so that each edit leaves the numbers of those above it as they were.
        mine.sort_by_key(|edit| edit.start);
        for pair in mine.windows(2) {
            if pair[1].start <= pair[0].end {
                return Err(format!(
                    "Two suggestions on {path} overlap, at lines {} and {}",
                    pair[0].start, pair[1].start
                ));
            }
        }
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        for edit in mine.into_iter().rev() {
            if edit.start < 1 || edit.end < edit.start || edit.end > lines.len() {
                return Err(format!(
                    "{path} has no lines {} to {}: it is {} lines long",
                    edit.start,
                    edit.end,
                    lines.len()
                ));
            }
            let there = &lines[edit.start - 1..edit.end];
            if lines_without_breaks(&there.concat()) != lines_without_breaks(&edit.expected) {
                return Err(format!(
                    "Lines {} to {} of {path} are not what the review shows there: the suggestion no longer fits",
                    edit.start, edit.end
                ));
            }
            let unended = there.last().is_some_and(|line| !line.ends_with('\n'));
            let mut new: Vec<String> = lines_without_breaks(&edit.text)
                .iter()
                .map(|line| format!("{line}{eol}"))
                .collect();
            if unended && let Some(last) = new.last_mut() {
                last.truncate(last.len() - eol.len());
            }
            lines.splice(edit.start - 1..edit.end, new);
        }
        planned.insert(path.to_owned(), lines.concat());
    }
    Ok(planned)
}

/// A file's new text written beside it and renamed over it, so that it is whole or not
/// changed, with the mode it had.
fn replace(file: &Path, text: &str) -> Result<(), String> {
    let name = file
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("file");
    let temporary = file.with_file_name(format!(".{name}.vyne-suggest-{}", std::process::id()));
    let done = (|| {
        let mode = std::fs::metadata(file)?.permissions();
        // A new file, never one already there (a symlink would be written through).
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        std::io::Write::write_all(&mut out, text.as_bytes())?;
        drop(out);
        std::fs::set_permissions(&temporary, mode)?;
        std::fs::rename(&temporary, file)
    })();
    done.map_err(|error| {
        let _ = std::fs::remove_file(&temporary);
        format!("cannot write {}: {error}", file.display())
    })
}

/// Applies the edits to the working tree and returns the paths changed. Every check is
/// made before the first file is written.
pub(crate) fn apply(root: &Path, head: &str, edits: &[Edit]) -> Result<Vec<String>, String> {
    let planned = plan(root, head, edits)?;
    for (path, text) in &planned {
        replace(&root.join(path), text)?;
    }
    Ok(planned.into_keys().collect())
}

fn number(text: &str) -> Result<usize, String> {
    text.parse()
        .map_err(|_| format!("{text:?} is not a line number"))
}

pub(crate) fn register(engine: &mut Engine) {
    // Records of start, end and text for each suggestion block of a comment.
    engine.register_fn(
        "forge-suggestions",
        |kind: String, line: String, start: String, body: String| {
            let Ok(line) = line.parse::<u64>() else {
                return Vec::<Vec<String>>::new();
            };
            let fences = fences(&body);
            let start = start.parse().ok();
            fences
                .iter()
                .filter_map(|fence| {
                    let (first, last) = lines_of(fence, kind == "gitlab", line, start)?;
                    Some(vec![
                        first.to_string(),
                        last.to_string(),
                        fence.text.clone(),
                    ])
                })
                .collect()
        },
    );
    engine.register_fn("vc-apply-suggestions", |root: String, head: String, items: Vec<Vec<String>>| {
        let edits = items
            .into_iter()
            .map(|item| match <[String; 5]>::try_from(item) {
                Ok([path, start, end, text, expected]) => Ok(Edit { path, start: number(&start)?, end: number(&end)?, text, expected }),
                Err(_) => Err("a suggestion is a path, first line, last line, new text and the text it replaces".to_owned()),
            })
            .collect::<Result<Vec<_>, String>>()?;
        let root = Path::new(&root);
        if !root.is_absolute() {
            return Err("a root is a full path".to_owned());
        }
        apply(root, &head, &edits)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn fence(above: u64, below: u64, text: &str) -> Fence {
        Fence {
            above,
            below,
            text: text.to_owned(),
        }
    }

    #[test]
    fn a_github_block_is_one_line_unless_the_thread_spans_more() {
        let found = fences("Try this:\n```suggestion\nlet x = 1;\n```\nthanks");
        assert_eq!(found, [fence(0, 0, "let x = 1;\n")]);
        assert_eq!(lines_of(&found[0], false, 7, None), Some((7, 7)));
        assert_eq!(lines_of(&found[0], false, 7, Some(5)), Some((5, 7)));
        // A first line after the last is no span.
        assert_eq!(lines_of(&found[0], false, 7, Some(9)), Some((7, 7)));
    }

    #[test]
    fn a_gitlab_block_says_its_lines_and_they_are_counted_from_the_comment_line() {
        let found = fences("```suggestion:-2+1\na\nb\nc\nd\n```");
        assert_eq!(found, [fence(2, 1, "a\nb\nc\nd\n")]);
        assert_eq!(lines_of(&found[0], true, 10, Some(8)), Some((8, 11)));
        assert_eq!(
            lines_of(&found[0], true, 2, None),
            None,
            "it would start above line 1"
        );
        assert_eq!(lines_of(&fence(0, 0, ""), true, 4, Some(2)), Some((4, 4)));
    }

    #[test]
    fn tilde_fences_crlf_and_longer_fences_are_read() {
        assert_eq!(
            fences("~~~suggestion\r\nx\r\n~~~\r\n"),
            [fence(0, 0, "x\n")]
        );
        // A longer fence holds a shorter one as text; the block may be empty (a deletion).
        assert_eq!(fences("````suggestion\n```\n````"), [fence(0, 0, "```\n")]);
        assert_eq!(fences("```suggestion\n```"), [fence(0, 0, "")]);
        assert_eq!(
            fences("  ```suggestion  \n  y\n  ```"),
            [fence(0, 0, "  y\n")]
        );
    }

    #[test]
    fn several_blocks_are_all_found_and_other_fences_hide_what_they_hold() {
        let body = "```suggestion\na\n```\ntext\n```suggestion:-1+0\nb\n```\n";
        assert_eq!(fences(body), [fence(0, 0, "a\n"), fence(1, 0, "b\n")]);
        let quoted = "````md\n```suggestion\nx\n```\n````\n```suggestion\nz\n```";
        assert_eq!(fences(quoted), [fence(0, 0, "z\n")]);
    }

    #[test]
    fn what_is_not_a_block_is_not_taken() {
        for body in [
            "```suggestion\nnever closed",
            "``` suggestion:-x+1\nq\n```",
            "```suggestions\nq\n```",
            "`suggestion`",
            "```suggestion:-1\nq\n```",
            "```suggestion:+1-1\nq\n```",
            "```suggestion:-99999999999999999999+0\nq\n```",
            "```rust\nlet a = 1;\n```",
            "``` suggestion ``` more\n```",
            "",
        ] {
            assert_eq!(fences(body), [], "{body:?}");
        }
    }

    // The apply checks, on repositories of their own.

    fn git(directory: &Path, arguments: &[&str]) -> String {
        let done = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(arguments)
            .current_dir(directory)
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
        String::from_utf8_lossy(&done.stdout).trim().to_owned()
    }

    /// A repository with `src/a.rs` of five lines and `b.txt`, committed.
    fn repository(name: &str) -> (std::path::PathBuf, String) {
        let root = std::env::temp_dir().join(format!("vyne-suggest-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("src/a.rs"), "one\ntwo\nthree\nfour\nfive\n").unwrap();
        std::fs::write(root.join("b.txt"), "x\r\ny\r\nz").unwrap();
        git(&root, &["add", "."]);
        git(&root, &["commit", "-q", "-m", "first"]);
        let head = git(&root, &["rev-parse", "HEAD"]);
        (root.canonicalize().unwrap(), head)
    }

    fn edit(path: &str, start: usize, end: usize, text: &str, expected: &str) -> Edit {
        Edit {
            path: path.to_owned(),
            start,
            end,
            text: text.to_owned(),
            expected: expected.to_owned(),
        }
    }

    fn read(root: &Path, path: &str) -> String {
        std::fs::read_to_string(root.join(path)).unwrap()
    }

    #[test]
    fn several_suggestions_on_one_file_are_applied_bottom_up() {
        let (root, head) = repository("bottom-up");
        // Given top first: the lower one adds a line, and the upper one is not moved by it.
        let edits = [
            edit("src/a.rs", 2, 2, "TWO\ntwo and a half\n", "two\n"),
            edit("src/a.rs", 4, 5, "4-5\n", "four\nfive\n"),
            edit("b.txt", 3, 3, "Z\n", "z\n"),
        ];
        assert_eq!(apply(&root, &head, &edits).unwrap(), ["b.txt", "src/a.rs"]);
        assert_eq!(
            read(&root, "src/a.rs"),
            "one\nTWO\ntwo and a half\nthree\n4-5\n"
        );
        // CRLF is kept, and the last line stays without a break as it was.
        assert_eq!(read(&root, "b.txt"), "x\r\ny\r\nZ");
        // Nothing is left beside the files, and the mode is kept.
        assert_eq!(std::fs::read_dir(root.join("src")).unwrap().count(), 1);
    }

    #[test]
    fn a_block_with_no_lines_deletes_and_the_mode_is_kept() {
        let (root, head) = repository("delete");
        let file = root.join("src/a.rs");
        let mut mode = std::fs::metadata(&file).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut mode, 0o755);
        std::fs::set_permissions(&file, mode).unwrap();
        git(&root, &["update-index", "--chmod=+x", "src/a.rs"]);
        git(&root, &["commit", "-q", "-m", "mode"]);
        let head2 = git(&root, &["rev-parse", "HEAD"]);
        assert_ne!(head, head2);
        apply(&root, &head2, &[edit("src/a.rs", 3, 3, "", "three\n")]).unwrap();
        assert_eq!(read(&root, "src/a.rs"), "one\ntwo\nfour\nfive\n");
        let mode = std::os::unix::fs::PermissionsExt::mode(
            &std::fs::metadata(&file).unwrap().permissions(),
        );
        assert_eq!(mode & 0o777, 0o755);
    }

    #[test]
    fn nothing_is_touched_when_any_check_fails() {
        let (root, head) = repository("refusals");
        let good = edit("src/a.rs", 1, 1, "ONE\n", "one\n");
        let refused = |edits: &[Edit], head: &str| apply(&root, head, edits).unwrap_err();

        // The head is another commit.
        let said = refused(
            std::slice::from_ref(&good),
            "0123456789abcdef0123456789abcdef01234567",
        );
        assert!(said.contains("not at the pull request's head"), "{said}");
        assert!(refused(std::slice::from_ref(&good), "").contains("head"));

        // The lines are not what the review shows.
        let said = refused(
            &[good.clone(), edit("b.txt", 1, 1, "q\n", "other\n")],
            &head,
        );
        assert!(said.contains("no longer fits"), "{said}");
        let said = refused(&[edit("src/a.rs", 5, 9, "x\n", "five\n")], &head);
        assert!(said.contains("5 lines long"), "{said}");

        // Overlap, also when only the end of the upper one touches the lower.
        let said = refused(
            &[
                edit("src/a.rs", 2, 3, "x\n", "two\nthree\n"),
                edit("src/a.rs", 3, 4, "y\n", "three\nfour\n"),
            ],
            &head,
        );
        assert!(said.contains("overlap"), "{said}");

        // Paths that leave the tree, or are not files Git keeps.
        for bad in ["../x", "/etc/passwd", ".git/config", "src/../../x", ""] {
            assert!(
                refused(&[edit(bad, 1, 1, "x\n", "x\n")], &head)
                    .contains("not a path in the repository"),
                "{bad}"
            );
        }
        assert!(refused(&[edit("src", 1, 1, "x\n", "x\n")], &head).contains("not a plain file"));
        assert!(refused(&[edit("nothing.rs", 1, 1, "x\n", "x\n")], &head).contains("cannot read"));
        std::fs::write(root.join("loose.txt"), "a\n").unwrap();
        assert!(
            refused(&[edit("loose.txt", 1, 1, "x\n", "a\n")], &head)
                .contains("not a file Git keeps")
        );

        // A symlink, even to a file inside, is not written through.
        std::os::unix::fs::symlink("src/a.rs", root.join("link.rs")).unwrap();
        git(&root, &["add", "link.rs"]);
        git(&root, &["commit", "-q", "-m", "link"]);
        let head2 = git(&root, &["rev-parse", "HEAD"]);
        assert!(
            apply(&root, &head2, &[edit("link.rs", 1, 1, "x\n", "one\n")])
                .unwrap_err()
                .contains("not a plain file")
        );

        // A directory that is a link out of the tree.
        let outside =
            std::env::temp_dir().join(format!("vyne-suggest-outside-{}", std::process::id()));
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("t.txt"), "o\n").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("escape")).unwrap();
        git(&root, &["add", "escape"]);
        git(&root, &["commit", "-q", "-m", "escape"]);
        let head3 = git(&root, &["rev-parse", "HEAD"]);
        let said = apply(&root, &head3, &[edit("escape/t.txt", 1, 1, "x\n", "o\n")]).unwrap_err();
        assert!(
            said.contains("not inside the repository") || said.contains("not a file Git keeps"),
            "{said}"
        );
        assert_eq!(
            std::fs::read_to_string(outside.join("t.txt")).unwrap(),
            "o\n"
        );
        let _ = std::fs::remove_dir_all(&outside);

        assert_eq!(
            read(&root, "src/a.rs"),
            "one\ntwo\nthree\nfour\nfive\n",
            "nothing was written"
        );
        assert_eq!(read(&root, "b.txt"), "x\r\ny\r\nz");
    }

    #[test]
    fn a_file_with_changes_of_your_own_is_refused_staged_or_not() {
        let (root, head) = repository("dirty");
        let good = edit("src/a.rs", 1, 1, "ONE\n", "one\n");
        std::fs::write(root.join("src/a.rs"), "one\ntwo\nthree\nfour\nfive\nsix\n").unwrap();
        let said = apply(&root, &head, std::slice::from_ref(&good)).unwrap_err();
        assert!(said.contains("changes of your own"), "{said}");
        git(&root, &["add", "src/a.rs"]);
        assert!(
            apply(&root, &head, std::slice::from_ref(&good))
                .unwrap_err()
                .contains("changes of your own")
        );
        // A clean file is not held back by a dirty one elsewhere.
        let done = apply(&root, &head, &[edit("b.txt", 1, 1, "q\n", "x\n")]);
        assert_eq!(done.unwrap(), ["b.txt"]);
        git(&root, &["reset", "-q", "--hard"]);
        assert_eq!(apply(&root, &head, &[good]).unwrap(), ["src/a.rs"]);
        assert_eq!(read(&root, "src/a.rs"), "ONE\ntwo\nthree\nfour\nfive\n");
    }
}
