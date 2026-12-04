//! The todo of an interactive rebase (M9, G8b): the commits to rebase as lines of an
//! editable buffer, the check of that text, and the file Git is given it in. The text is
//! the user's: every line is a verb Vyne allows and a commit of the range, or a comment,
//! and nothing else gets to Git. Git reads its own todo through `GIT_SEQUENCE_EDITOR`,
//! which `vcremote.rs` sets to `/bin/cp` of the file kept here over Git's. See
//! `docs/site/vc.md`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

use crate::repository;
use crate::vcremote::{commit_name, operation};
use crate::vcs::{full, resolve, text_of};

/// The longest todo that is taken.
const MOST: usize = 1 << 20;

/// The verbs a line may start with, as the word Git is given and the letters that stand
/// for it. A reword is given as an edit, as no editor is run inside the rebase: Vyne
/// knows which stops are rewords (`REWORDS`) and opens the message there itself.
const VERBS: [(&str, &str, &str); 6] = [
    ("pick", "p", "pick"),
    ("reword", "r", "edit"),
    ("edit", "e", "edit"),
    ("squash", "s", "squash"),
    ("fixup", "f", "fixup"),
    ("drop", "d", "drop"),
];

/// The verbs of Git's todo that run a command or stop it: refused. (`label`, `reset`,
/// `merge` and `update-ref` are the todo of `--rebase-merges` and `--update-refs`: they
/// are checked in `checked`.)
const REFUSED: [&str; 6] = ["exec", "x", "break", "b", "noop", "revert"];

/// The file of each repository's todo that is waiting, in a directory of its own that only
/// this user can enter.
static WAITING: Mutex<Vec<(String, PathBuf)>> = Mutex::new(Vec::new());

/// The full hashes of the commits each repository's saved todo rewords, by root.
static REWORDS: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

/// The full hashes of the commits each squash chain of a repository's saved todo folds in,
/// one list per `break` that Git is given after the chain, by root.
static SQUASHES: Mutex<Vec<(String, Vec<Vec<String>>)>> = Mutex::new(Vec::new());

fn keep_squashes(root: &Path, chains: Vec<Vec<String>>) {
    if let Ok(mut held) = SQUASHES.lock() {
        held.retain(|(name, _)| Path::new(name) != root);
        held.push((root.display().to_string(), chains));
    }
}

/// What Git is given for a checked todo: a `squash` is run as a `fixup`, and a `break`
/// follows the chain it ends, so that the rebase stops there and Vyne can open the joined
/// message in the commit buffer (Git would run an editor, and none is run inside a
/// rebase). Returns the text and, for each `break`, the commits folded in with a squash.
fn for_git(checked: &str) -> (String, Vec<Vec<String>>) {
    let lines: Vec<&str> = checked.lines().collect();
    let verb_of = |line: &str| line.split_whitespace().next().unwrap_or("").to_owned();
    let is_action = |line: &str| {
        let trimmed = line.trim();
        !trimmed.is_empty() && !trimmed.starts_with('#') && verb_of(line) != "drop"
    };
    let mut out: Vec<String> = Vec::new();
    let mut chains: Vec<Vec<String>> = Vec::new();
    let mut folded: Vec<String> = Vec::new();
    // Whether the chain so far has a line that opens the message: a squash or a `fixup -c`.
    let mut stops = false;
    for (at, line) in lines.iter().enumerate() {
        let words: Vec<&str> = line.split(' ').collect();
        if is_action(line) && verb_of(line) == "squash" {
            folded.push(words.get(1).copied().unwrap_or("").to_owned());
            stops = true;
            out.push(format!("fixup {}", words[1..].join(" ")));
        } else if is_action(line)
            && verb_of(line) == "fixup"
            && matches!(words.get(1), Some(&("-C" | "-c")))
        {
            // The message of this commit replaces what the chain has joined so far; with
            // -c it is opened to be changed, as the joined one is (Git has no editor).
            folded.clear();
            stops |= words[1] == "-c";
            out.push(line.replacen("fixup -c ", "fixup -C ", 1));
        } else {
            out.push((*line).to_owned());
        }
        let next = lines[at + 1..].iter().find(|later| is_action(later));
        let ends = next.is_none_or(|later| !matches!(verb_of(later).as_str(), "squash" | "fixup"));
        if is_action(line) && ends && stops {
            out.push("break".to_owned());
            chains.push(std::mem::take(&mut folded));
            stops = false;
        }
    }
    (out.join("\n"), chains)
}

/// The joined message of a rebase that is stopped at the `break` after a squash chain: the
/// message of the commit as it is, then each commit folded into it. `None` if the rebase
/// is not stopped there.
pub(crate) fn squash_message(root: &Path) -> Option<String> {
    let said = repository::query(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "rebase-merge/done",
        ],
    )
    .ok()?;
    let done = std::fs::read_to_string(String::from_utf8_lossy(&said).trim()).ok()?;
    let lines: Vec<&str> = done
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    if lines.last()?.trim() != "break" {
        return None;
    }
    let number = lines.iter().filter(|line| line.trim() == "break").count();
    let hashes = {
        let held = SQUASHES.lock().ok()?;
        let (_, chains) = held.iter().find(|(name, _)| Path::new(name) == root)?;
        chains.get(number - 1)?.clone()
    };
    let message = |name: &str| -> Option<String> {
        let said = repository::query(
            root,
            &[
                "log",
                "-1",
                "--no-show-signature",
                "--format=%B",
                "--end-of-options",
                name,
            ],
        )
        .ok()?;
        Some(String::from_utf8_lossy(&said).trim().to_owned())
    };
    let mut joined = message("HEAD")?;
    for hash in &hashes {
        joined.push_str("\n\n");
        joined.push_str(&message(hash)?);
    }
    joined.push('\n');
    Some(joined)
}

fn keep_rewords(root: &Path, hashes: Vec<String>) {
    if let Ok(mut held) = REWORDS.lock() {
        held.retain(|(name, _)| Path::new(name) != root);
        held.push((root.display().to_string(), hashes));
    }
}

/// Whether the rebase of `root` is stopped at a commit its todo said to reword: Git
/// keeps the commit it stopped at, as it was before the rebase, in `stopped-sha`.
pub(crate) fn stopped_at_reword(root: &Path) -> bool {
    let Ok(said) = repository::query(
        root,
        &[
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "rebase-merge/stopped-sha",
        ],
    ) else {
        return false;
    };
    let stopped =
        std::fs::read_to_string(String::from_utf8_lossy(&said).trim()).unwrap_or_default();
    let stopped = stopped.trim();
    let Ok(held) = REWORDS.lock() else {
        return false;
    };
    stopped.len() >= 7
        && held.iter().any(|(name, hashes)| {
            Path::new(name) == root && hashes.iter().any(|hash| hash.starts_with(stopped))
        })
}

fn waiting(root: &Path) -> Option<PathBuf> {
    let held = WAITING.lock().ok()?;
    held.iter()
        .find(|(name, _)| Path::new(name) == root)
        .map(|(_, path)| path.clone())
}

/// The file the todo of `root` is kept in: made, in a new directory, the first time.
fn todo_file(root: &Path, make: bool) -> Result<PathBuf, String> {
    if let Some(path) = waiting(root) {
        return Ok(path);
    }
    if !make {
        return Err("No rebase todo is waiting: r i in the status buffer starts one".to_owned());
    }
    use std::os::unix::fs::DirBuilderExt;
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let directory = std::env::temp_dir().join(format!(
        "vyne-rebase-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&directory)
        .map_err(|error| format!("cannot make a place for the todo: {error}"))?;
    let path = directory.join("git-rebase-todo");
    WAITING
        .lock()
        .map_err(|_| "the todo is locked".to_owned())?
        .push((root.display().to_string(), path.clone()));
    Ok(path)
}

/// The file Git copies as its todo, beside the checked one (see `for_git`).
fn run_file(todo: &Path) -> PathBuf {
    todo.with_file_name("git-rebase-run")
}

/// Forgets the todo of `root`, and its file.
fn forget(root: &Path) {
    let Ok(mut held) = WAITING.lock() else { return };
    held.retain(|(name, path)| {
        let this = Path::new(name) == root;
        if this && let Some(directory) = path.parent() {
            let _ = std::fs::remove_dir_all(directory);
        }
        !this
    });
}

/// The path that `GIT_SEQUENCE_EDITOR` may name: the file of the todo that was checked, as
/// a shell word. Refused if it holds anything a quote would not hold.
pub(crate) fn editor_for(root: &Path) -> Result<String, String> {
    let path = run_file(&todo_file(root, false)?);
    if !path.exists() {
        return Err("The todo was not checked: C-c C-c in it does".to_owned());
    }
    let text = path.to_str().ok_or("the todo's path is not text")?;
    if text.contains(['\'', '\n', '\0']) {
        return Err(
            "the place for the todo has a character in its name that cannot be quoted".to_owned(),
        );
    }
    Ok(format!("/bin/cp -- '{text}'"))
}

/// What a rebase onto a base replays and what its todo may name: the commits (oldest
/// first: the full hash, short hash and subject of each), the merges among them, which
/// only a todo of `--rebase-merges` names, and the local branches, other than the one
/// checked out, whose tip is one of those commits, which `update-ref` may move.
#[derive(Default)]
struct Range {
    commits: Vec<[String; 3]>,
    merges: Vec<[String; 3]>,
    refs: Vec<String>,
}

/// The commits of `base..HEAD` that `flag` selects (`--no-merges` or `--merges`), oldest
/// first.
fn commits_of(root: &Path, base: &str, flag: &str) -> Result<Vec<[String; 3]>, String> {
    let range = format!("{base}..HEAD");
    let said = repository::query(
        root,
        &[
            "log",
            "--reverse",
            "--topo-order",
            flag,
            "--no-show-signature",
            "--format=%H%x00%h%x00%s%x00",
            "--end-of-options",
            &range,
        ],
    )?;
    let text = String::from_utf8_lossy(&said);
    let fields: Vec<&str> = text.split('\0').collect();
    Ok(fields
        .as_chunks::<3>()
        .0
        .iter()
        .map(|f| {
            [
                f[0].trim_start_matches('\n').to_owned(),
                f[1].to_owned(),
                f[2].to_owned(),
            ]
        })
        .filter(|commit| !commit[0].is_empty())
        .collect())
}

fn range(root: &Path, base: &str) -> Result<Range, String> {
    let commits = commits_of(root, base, "--no-merges")?;
    let merges = commits_of(root, base, "--merges")?;
    let said = repository::query(
        root,
        &[
            "for-each-ref",
            "--format=%(refname)%00%(objectname)%00%(HEAD)",
            "refs/heads",
        ],
    )?;
    let refs = String::from_utf8_lossy(&said)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\0');
            let (name, hash, head) = (parts.next()?, parts.next()?, parts.next()?);
            let inside = commits
                .iter()
                .chain(&merges)
                .any(|commit| commit[0] == hash);
            (inside && head != "*").then(|| name.to_owned())
        })
        .collect();
    Ok(Range {
        commits,
        merges,
        refs,
    })
}

/// Whether `name` is fit to be a label: it becomes part of a ref name (`refs/rewritten/`),
/// so it starts with a letter or a digit and has only letters, digits and `-_.`.
fn label_ok(name: &str) -> bool {
    name.chars().count() <= 100
        && name.chars().next().is_some_and(char::is_alphanumeric)
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !name.contains("..")
        && !name.ends_with('.')
        && !name.ends_with(".lock")
}

/// Checks a todo against the commits of its range, and returns it as Git is to be given
/// it: comments and blank lines as they were, and the others as `verb full-hash subject`.
/// Anything else is refused, with the line and what is wrong.
fn check(text: &str, range: &Range) -> Result<String, String> {
    checked(text, range).map(|(text, _)| text)
}

/// As `check`, and the full hashes of the commits that are reworded.
fn checked(text: &str, range: &Range) -> Result<(String, Vec<String>), String> {
    if text.len() > MOST {
        return Err("The todo is too long".to_owned());
    }
    let commits = &range.commits;
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    let mut labels: Vec<&str> = Vec::new();
    let mut picked = false;
    let mut actions = 0;
    let mut rewords: Vec<String> = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let at = n + 1;
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out.push(line.to_owned());
            continue;
        }
        let mut words = trimmed.split_whitespace().peekable();
        let verb = words.next().unwrap_or("");
        if REFUSED.contains(&verb) {
            return Err(format!(
                "Line {at}: {verb} is not allowed here, as it would run something or stop the rebase: use pick, reword, edit, squash, fixup or drop"
            ));
        }
        // The lines of a rebase of merges: only the words that name a label, a commit or
        // a branch of the range, and nothing Git would run.
        match verb {
            "label" | "l" | "reset" | "t" => {
                let name = words.next().unwrap_or("");
                let adding = matches!(verb, "label" | "l");
                if words.next().is_some_and(|word| !word.starts_with('#')) {
                    return Err(format!("Line {at}: {verb} takes one label"));
                }
                if adding {
                    if !label_ok(name) {
                        return Err(format!(
                            "Line {at}: {name:?} is not a label: use letters, digits and - _ ."
                        ));
                    }
                    if labels.contains(&name) {
                        return Err(format!("Line {at}: the label {name} is made above as well"));
                    }
                    labels.push(name);
                    out.push(format!("label {name}"));
                } else {
                    if !labels.contains(&name) {
                        return Err(format!(
                            "Line {at}: {name:?} is not a label made above (reset goes to one)"
                        ));
                    }
                    // What follows is a new line of commits, so nothing is above it.
                    picked = false;
                    out.push(format!("reset {name}"));
                }
                continue;
            }
            "update-ref" | "u" => {
                let name = words.next().unwrap_or("");
                if !range.refs.iter().any(|known| known == name) {
                    return Err(format!(
                        "Line {at}: {name:?} is not a local branch, other than this one, that is at a commit being rebased"
                    ));
                }
                out.push(format!("update-ref {name}"));
                continue;
            }
            "merge" | "m" => {
                let mut flag = None;
                if let Some(&word) = words.peek()
                    && word.starts_with('-')
                {
                    flag = Some(word);
                    words.next();
                }
                let mut hash = "";
                match flag {
                    None => {}
                    Some("-C") => hash = words.next().unwrap_or(""),
                    Some(other) => {
                        return Err(format!(
                            "Line {at}: merge {other} is not allowed here, as it would open an editor: use merge -C <commit> <label>"
                        ));
                    }
                }
                let mut names: Vec<&str> = Vec::new();
                while let Some(word) = words.next_if(|word| !word.starts_with('#')) {
                    if !labels.contains(&word) {
                        return Err(format!(
                            "Line {at}: {word:?} is not a label made above (merge takes labels)"
                        ));
                    }
                    names.push(word);
                }
                if names.is_empty() {
                    return Err(format!(
                        "Line {at}: merge needs the label of a branch to merge"
                    ));
                }
                let mut line = String::from("merge");
                if flag.is_some() {
                    let wanted =
                        hash.len() >= 4 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
                    let matches: Vec<&[String; 3]> = range
                        .merges
                        .iter()
                        .filter(|commit| {
                            wanted && commit[0].starts_with(&hash.to_ascii_lowercase())
                        })
                        .collect();
                    let [commit] = matches.as_slice() else {
                        return Err(format!(
                            "Line {at}: {hash:?} is not one merge of the commits being rebased"
                        ));
                    };
                    if seen.contains(&commit[0].as_str()) {
                        return Err(format!(
                            "Line {at}: {} is on a line above as well",
                            commit[1]
                        ));
                    }
                    seen.push(&commit[0]);
                    line = format!("merge -C {}", commit[0]);
                    for name in &names {
                        line.push_str(&format!(" {name}"));
                    }
                    line.push_str(&format!(" # {}", commit[2]));
                } else {
                    for name in &names {
                        line.push_str(&format!(" {name}"));
                    }
                }
                picked = true;
                actions += 1;
                out.push(line);
                continue;
            }
            _ => {}
        }
        // `fixup -C` and `fixup -c` take the message of the commit they fold in.
        let mut message = "";
        if matches!(verb, "fixup" | "f")
            && let Some(&flag) = words.peek().filter(|word| matches!(**word, "-C" | "-c"))
        {
            message = flag;
            words.next();
        }
        let hash = words.next().unwrap_or("");
        let Some((_, _, given)) = VERBS
            .iter()
            .find(|(word, letter, _)| verb == *word || verb == *letter)
        else {
            return Err(format!(
                "Line {at}: {verb:?} is not a command: use pick, reword, edit, squash, fixup or drop"
            ));
        };
        let wanted = !hash.is_empty()
            && hash.len() >= 4
            && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
        let matches: Vec<&[String; 3]> = commits
            .iter()
            .filter(|commit| wanted && commit[0].starts_with(&hash.to_ascii_lowercase()))
            .collect();
        let commit = match matches.as_slice() {
            [one] => *one,
            [] => {
                return Err(format!(
                    "Line {at}: {hash:?} is not one of the commits being rebased"
                ));
            }
            _ => {
                return Err(format!(
                    "Line {at}: {hash} is the start of more than one commit"
                ));
            }
        };
        if seen.contains(&commit[0].as_str()) {
            return Err(format!(
                "Line {at}: {} is on a line above as well",
                commit[1]
            ));
        }
        seen.push(&commit[0]);
        if matches!(*given, "squash" | "fixup") && !picked {
            return Err(format!(
                "Line {at}: {verb} folds a commit into the one above it, and there is none above"
            ));
        }
        if *given != "drop" {
            picked = true;
        }
        actions += 1;
        if verb == "reword" || verb == "r" {
            rewords.push(commit[0].clone());
        }
        let flag = if message.is_empty() {
            String::new()
        } else {
            format!(" {message}")
        };
        out.push(format!("{given}{flag} {} {}", commit[0], commit[2]));
    }
    if actions == 0 {
        return Err("Nothing to rebase: no line picks a commit".to_owned());
    }
    out.push(String::new());
    Ok((out.join("\n"), rewords))
}

/// What is going on that a rebase must wait for.
fn ready(root: &Path) -> Result<(), String> {
    let now = operation(root)?;
    if now[0].is_empty() {
        Ok(())
    } else {
        Err(format!(
            "A {} is going on: go on with it or abort it first",
            now[0]
        ))
    }
}

/// Git's own todo for a rebase onto `onto` with `flags` (`--rebase-merges`,
/// `--update-refs`), which Vyne cannot write itself: it knows the shape of the merges.
/// Git is run with an editor that copies the todo out and fails, so that the rebase ends
/// before it changes anything; the todo is what was copied, less the help Git adds, which
/// names verbs that are not allowed here.
fn git_todo(root: &Path, onto: &str, flags: &[String], file: &Path) -> Result<String, String> {
    if crate::vclog::names_programs(root)? {
        return Err(
            "This repository's settings name a filter or a merge driver, which Git would run: do it in a terminal"
                .to_owned(),
        );
    }
    let probe = file.with_file_name("git-rebase-probe");
    let path = probe.to_str().ok_or("the todo's path is not text")?;
    if !path
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '+'))
    {
        return Err(
            "the place for the todo has a character in its name that cannot be quoted".to_owned(),
        );
    }
    let _ = std::fs::remove_file(&probe);
    let mut git = repository::git(root);
    git.args([
        "-c",
        "commit.gpgsign=false",
        "-c",
        "rebase.autoStash=false",
        "-c",
        "rebase.updateRefs=false",
        "-c",
        "rebase.rebaseMerges=false",
    ]);
    git.args(["rebase", "--interactive", "--no-autostash"]);
    git.args(flags);
    git.args(["--end-of-options", onto]);
    git.env("GIT_EDITOR", "true");
    git.env(
        "GIT_SEQUENCE_EDITOR",
        format!("/bin/sh -c 'cp \"$1\" \"{path}\"; exit 1' sh"),
    );
    // It is meant to fail, at the editor: if the file is there, Git got that far.
    let said = repository::run(git, 1 << 20, std::time::Duration::from_secs(30));
    let Ok(todo) = std::fs::read_to_string(&probe) else {
        return Err(match said {
            Err(error) => format!(
                "Git cannot make the todo for {} now: {error}",
                flags.join(" ")
            ),
            Ok(_) => "Git made no todo".to_owned(),
        });
    };
    let _ = std::fs::remove_file(&probe);
    let mut kept: Vec<&str> = todo
        .lines()
        .take_while(|line| !line.starts_with("# Rebase "))
        .collect();
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    Ok(kept.join("\n") + "\n")
}

/// The todo of a rebase onto `base`, written to its file and given as the text of the
/// buffer: the file, the branch ("" if HEAD is detached), the short hash of the base, the
/// number of commits, and the text. With `--rebase-merges` or `--update-refs` among
/// `flags` the lines are Git's own (see `git_todo`); otherwise they are the commits of
/// the range, without merges.
fn begin(root: &Path, base: &str, flags: &[String]) -> Result<Vec<String>, String> {
    ready(root)?;
    for flag in flags {
        if !matches!(
            flag.as_str(),
            "--rebase-merges" | "--update-refs" | "--autostash"
        ) {
            return Err(format!("{flag} is not an argument of the rebase todo"));
        }
    }
    let target = commit_name(root, base)?;
    let onto = resolve(root, target)?;
    let known = range(root, &onto)?;
    if known.commits.is_empty() && known.merges.is_empty() {
        return Err(format!(
            "Nothing to rebase: there are no commits after {target}"
        ));
    }
    let branch = repository::query(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .map(text_of)
        .unwrap_or_default();
    let short: String = onto.chars().take(7).collect();
    let file = todo_file(root, true)?;
    let ours: Vec<String> = flags
        .iter()
        .filter(|flag| flag.as_str() != "--autostash")
        .cloned()
        .collect();
    let count = known.commits.len() + known.merges.len();
    let mut text = format!(
        "# Rebase {count} commit{} of {} onto {} · oldest first · edit the words or use the keys\n",
        if count == 1 { "" } else { "s" },
        if branch.is_empty() { "HEAD" } else { &branch },
        if target == onto { &short } else { target },
    );
    if ours.is_empty() {
        for [_, short, subject] in &known.commits {
            text.push_str(&format!("pick {short} {subject}\n"));
        }
    } else {
        text.push_str(&git_todo(root, &onto, &ours, &file)?);
    }
    // Short lines: a comment is read in a window of 100 columns or so.
    text.push_str("#\n# fixup folds a commit into the one above it, keeping its message · squash joins the messages\n");
    text.push_str("# fixup -C keeps the message of the commit folded in · fixup -c does too, and opens it to edit\n");
    text.push_str("# reword stops to edit the message: C-c C-c amends it and goes on, C-c C-k goes on as it is\n");
    text.push_str("# edit stops at the commit so that it is changed · drop leaves it out\n");
    if !ours.is_empty() {
        text.push_str("# label, reset, merge and update-ref give the rebase the shape of the merges: move them with care\n");
    }
    // What a todo of these lines comes to must pass the check, or the buffer is wrong.
    check(&text, &known)?;
    keep_rewords(root, Vec::new());
    std::fs::write(&file, &text).map_err(|error| format!("cannot write the todo: {error}"))?;
    Ok(vec![
        file.display().to_string(),
        branch,
        short,
        count.to_string(),
        text,
    ])
}

/// Checks the text of the buffer against the commits of `base..HEAD` as they are now, and
/// keeps it, as Git is to be given it, in the file. Returns that text.
fn save(root: &Path, base: &str, text: &str) -> Result<String, String> {
    ready(root)?;
    let file = todo_file(root, false)?;
    let onto = resolve(root, commit_name(root, base)?)?;
    let (checked, rewords) = checked(text, &range(root, &onto)?)?;
    std::fs::write(&file, &checked).map_err(|error| format!("cannot write the todo: {error}"))?;
    let (for_git, chains) = for_git(&checked);
    std::fs::write(run_file(&file), for_git)
        .map_err(|error| format!("cannot write the todo: {error}"))?;
    keep_rewords(root, rewords);
    keep_squashes(root, chains);
    Ok(checked)
}

/// What the file holds, checked again against the range, for the command that runs Git:
/// whatever is in the file gets no further than this.
pub(crate) fn kept(root: &Path, base: &str) -> Result<(), String> {
    let file = todo_file(root, false)?;
    let text =
        std::fs::read_to_string(&file).map_err(|error| format!("cannot read the todo: {error}"))?;
    let onto = resolve(root, base)?;
    if check(&text, &range(root, &onto)?)? == text {
        Ok(())
    } else {
        Err("The todo changed since it was checked".to_owned())
    }
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("vc-git-rebase-todo", |root: String, base: String| {
        begin(full(&root)?, &base, &[])
    });
    engine.register_fn(
        "vc-git-rebase-todo-for",
        |root: String, base: String, options: Vec<String>| begin(full(&root)?, &base, &options),
    );
    engine.register_fn(
        "vc-git-rebase-save",
        |root: String, base: String, text: String| save(full(&root)?, &base, &text),
    );
    engine.register_fn(
        "vc-git-squash-message",
        |root: String| -> Result<String, String> {
            Ok(squash_message(full(&root)?).unwrap_or_default())
        },
    );
    engine.register_fn(
        "vc-git-rebase-forget",
        |root: String| -> Result<bool, String> {
            forget(full(&root)?);
            Ok(true)
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_squash_is_given_to_git_as_a_fixup_and_a_break_after_its_chain() {
        let (text, chains) = for_git(
            "pick aaa a\nsquash bbb b\nfixup ccc c\n#\npick ddd d\nsquash eee e\ndrop fff f\n",
        );
        assert_eq!(
            text,
            "pick aaa a\nfixup bbb b\nfixup ccc c\nbreak\n#\npick ddd d\nfixup eee e\nbreak\ndrop fff f"
        );
        assert_eq!(chains, [vec!["bbb"], vec!["eee"]]);
        let (plain, none) = for_git("pick aaa a\nfixup bbb b\n");
        assert_eq!((plain.as_str(), none.len()), ("pick aaa a\nfixup bbb b", 0));
    }

    fn commits() -> Vec<[String; 3]> {
        ["aaaa111", "bbbb222", "cccc333"]
            .iter()
            .map(|short| {
                [
                    format!("{short}{}", "0".repeat(33)),
                    (*short).to_owned(),
                    format!("subject {short}"),
                ]
            })
            .collect()
    }

    fn plain() -> Range {
        Range {
            commits: commits(),
            ..Range::default()
        }
    }

    /// A range with a merge, two branches and the labels a rebase of merges has.
    fn shaped() -> Range {
        let mut range = plain();
        range.merges = vec![[
            format!("dddd444{}", "0".repeat(33)),
            "dddd444".to_owned(),
            "merge topic".to_owned(),
        ]];
        range.refs = vec!["refs/heads/topic".to_owned()];
        range
    }

    #[test]
    fn a_todo_that_is_checked_is_written_with_full_hashes() {
        let text = "# note\npick aaaa111 one\nf bbbb222 two\nreword cccc333 three\n";
        let out = check(text, &plain()).unwrap();
        assert!(out.starts_with("# note\npick aaaa1110000"), "{out}");
        assert!(out.contains("\nfixup bbbb2220000"), "{out}");
        // A reword stops, as an edit does.
        assert!(out.contains("\nedit cccc3330000"), "{out}");
        // And it is known as a reword, which an edit is not.
        let (_, rewords) =
            checked("pick aaaa111 a\nedit bbbb222 b\nr cccc333 c\n", &plain()).unwrap();
        assert_eq!(rewords, vec![format!("cccc333{}", "0".repeat(33))]);
    }

    #[test]
    fn what_would_run_something_or_is_not_a_commit_is_refused() {
        let commits = plain();
        for (text, why) in [
            ("pick aaaa111 a\nexec rm -rf x\n", "exec"),
            ("pick aaaa111 a\nx touch y\n", "x"),
            ("pick aaaa111 a\nbreak\n", "break"),
            ("pick aaaa111 a\nbogus bbbb222\n", "not a command"),
            ("pick ffff999 a\n", "not one of the commits"),
            (
                "pick aaaa111 a\nfixup -C ffff999\n",
                "not one of the commits",
            ),
            (
                "pick aaaa111 a\nsquash -C bbbb222\n",
                "not one of the commits",
            ),
            (
                "pick aaaa111 a\nfixup -x bbbb222\n",
                "not one of the commits",
            ),
            ("pick aaaa111 a\npick aaaa111 b\n", "above as well"),
            ("fixup aaaa111 a\n", "none above"),
            ("drop aaaa111 a\nsquash bbbb222 b\n", "none above"),
            ("# only a comment\n", "Nothing to rebase"),
            ("pick -x\n", "not one of the commits"),
        ] {
            let said = check(text, &commits).unwrap_err();
            assert!(said.contains(why), "{text:?}: {said}");
        }
    }

    #[test]
    fn dropped_and_missing_lines_are_allowed() {
        let out = check("drop aaaa111 a\npick bbbb222 b\n", &plain()).unwrap();
        assert!(out.starts_with("drop aaaa111"), "{out}");
    }

    #[test]
    fn a_fixup_may_take_the_message_of_the_commit_it_folds_in() {
        let out = check(
            "pick aaaa111 a\nfixup -C bbbb222 b\nf -c cccc333 c\n",
            &plain(),
        )
        .unwrap();
        assert!(out.contains("\nfixup -C bbbb2220000"), "{out}");
        assert!(out.contains("\nfixup -c cccc3330000"), "{out}");
        assert!(
            check("fixup -C aaaa111 a\n", &plain())
                .unwrap_err()
                .contains("none above")
        );
    }

    #[test]
    fn a_fixup_with_a_message_is_given_to_git_as_fixup_c_and_a_squash_chain_goes_on_from_it() {
        // -C needs no stop; it only forgets what the chain had joined.
        let (text, chains) = for_git("pick aaa a\nsquash bbb b\nfixup -C ccc c\nsquash ddd d\n");
        assert_eq!(
            text,
            "pick aaa a\nfixup bbb b\nfixup -C ccc c\nfixup ddd d\nbreak"
        );
        assert_eq!(chains, [vec!["ddd"]]);
        let (text, chains) = for_git("pick aaa a\nfixup -C ccc c\npick eee e\n");
        assert_eq!(
            (text.as_str(), chains.len()),
            ("pick aaa a\nfixup -C ccc c\npick eee e", 0)
        );
        // -c stops, as a squash does, to open the message; nothing was joined to it.
        let (text, chains) = for_git("pick aaa a\nfixup -c ccc c\npick eee e\n");
        assert_eq!(text, "pick aaa a\nfixup -C ccc c\nbreak\npick eee e");
        assert_eq!(chains, [Vec::<String>::new()]);
    }

    #[test]
    fn the_lines_of_a_rebase_of_merges_are_checked_against_the_labels_and_the_range() {
        let range = shaped();
        let good = "label onto\n\n# Branch topic\nreset onto\npick aaaa111 a\nupdate-ref refs/heads/topic\nlabel topic\n\nreset onto\npick bbbb222 b\nmerge -C dddd444 topic # merge topic\npick cccc333 c\n";
        let out = check(good, &range).unwrap();
        assert!(out.contains("\nupdate-ref refs/heads/topic\n"), "{out}");
        assert!(out.contains("\nmerge -C dddd4440000"), "{out}");
        assert!(out.contains("topic # merge topic\n"), "{out}");
        // The letters stand for the verbs.
        assert!(check("l onto\nt onto\np aaaa111 a\nl x\nm -C dddd444 x\n", &range).is_ok());
        for (text, why) in [
            ("label bad name\npick aaaa111 a\n", "takes one label"),
            ("label -x\npick aaaa111 a\n", "not a label"),
            ("label ../x\npick aaaa111 a\n", "not a label"),
            ("label x\nlabel x\npick aaaa111 a\n", "made above as well"),
            ("reset nowhere\npick aaaa111 a\n", "not a label made above"),
            ("reset aaaa111\npick aaaa111 a\n", "not a label made above"),
            (
                "label x\npick aaaa111 a\nmerge -c dddd444 x\n",
                "open an editor",
            ),
            (
                "label x\npick aaaa111 a\nmerge -C bbbb222 x\n",
                "not one merge",
            ),
            (
                "label x\npick aaaa111 a\nmerge -C dddd444 y\n",
                "not a label made above",
            ),
            (
                "label x\npick aaaa111 a\nmerge -C dddd444\n",
                "needs the label",
            ),
            (
                "label x\npick aaaa111 a\nmerge -C dddd444 x\nmerge -C dddd444 x\n",
                "above as well",
            ),
            (
                "pick aaaa111 a\nupdate-ref refs/heads/main\n",
                "not a local branch",
            ),
            (
                "pick aaaa111 a\nupdate-ref refs/tags/x\n",
                "not a local branch",
            ),
            (
                "pick aaaa111 a\nlabel x\nreset x\nfixup bbbb222 b\n",
                "none above",
            ),
            ("pick dddd444 merge topic\n", "not one of the commits"),
        ] {
            let said = check(text, &range).unwrap_err();
            assert!(said.contains(why), "{text:?}: {said}");
        }
        // Without the merge and the branch in the range, those lines name nothing.
        assert!(check("pick aaaa111 a\nupdate-ref refs/heads/topic\n", &plain()).is_err());
    }
}
