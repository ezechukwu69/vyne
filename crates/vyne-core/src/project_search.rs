//! Searching the files of a project, and working out what replacing in the matches
//! would do. Nothing here runs on the editor's thread: the editor describes the work
//! as a [`ProjectJob`], another thread runs it and hands the matches back in batches
//! as [`ProjectReport`]s. See `docs/features/project-search.md`.

use crate::editor::BufferId;
use crate::language::Finding;
use std::collections::BTreeMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use vyne_syntax::{Language, Tree};

use crate::format;
use crate::ignore::{Listing, Pattern, walk};
use crate::local::Locals;
use crate::modes::Modes;
use crate::remote::{self, At, Name};
use crate::scan::{Case, Matcher, Syntax};
use crate::syntax::PARSED_BYTES;
use crate::text::Text;

/// The most matches one search keeps, past which it stops and says so.
pub const HITS: usize = 20_000;
/// The longest file that is searched, in bytes.
const FILE_BYTES: u64 = 4 << 20;
/// How many files a project lists, as for the prompts that look in one.
const FILES: usize = 200_000;
/// How many matches wait before they are handed back, and how long the first waits.
const BATCH: usize = 100;
const WAIT: Duration = Duration::from_millis(50);
/// The most lines of context a match is given, the innermost kept.
const CONTEXT: usize = 8;
/// The longest line kept in a match, in bytes.
pub const LINE_BYTES: usize = 2000;

/// What to search a project for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectQuery {
    pub text: String,
    pub regex: bool,
    pub case: Case,
    /// Patterns, written as in a `.gitignore`, one of which a file's path must match.
    /// With none, every file is let in.
    pub include: Vec<String>,
    /// Patterns of files that are left out.
    pub exclude: Vec<String>,
    /// Whether matches are given the lines that open what holds them.
    pub context: bool,
    /// How many lines either side of a match are given with its context.
    pub around: usize,
}

impl ProjectQuery {
    pub fn matcher(&self) -> Result<Matcher, String> {
        let syntax = if self.regex {
            Syntax::Regex
        } else {
            Syntax::Literal
        };
        Matcher::new(&self.text, syntax, self.case).map_err(|error| error.to_string())
    }
}

/// One place that matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: PathBuf,
    /// The path from the project's root, with `/` between parts.
    pub relative: String,
    /// The line, counted from zero.
    pub line: usize,
    /// Where in the line, in bytes.
    pub columns: Range<usize>,
    /// The line, without its end. A long line is cut, with the match inside it.
    pub text: String,
    /// The lines that open the functions, types and blocks around the match, outermost
    /// first, each with its line counted from zero.
    pub context: Vec<(usize, String)>,
}

/// What a running search hands back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectReport {
    /// More matches, in the order of the files and of the lines in them.
    Hits(Vec<Hit>),
    /// The end: how many files were searched, and whether there were more matches than
    /// are kept. Never sent for a search that was cancelled.
    Done {
        searched: usize,
        more: bool,
        error: Option<String>,
    },
}

/// How to tell which grammar parses a file that is not open: the rules that say so for
/// the buffers that are, as they were when the search began.
#[derive(Clone, Debug, Default)]
pub struct Grammars {
    pub(crate) locals: Locals,
    pub(crate) modes: Modes,
    pub(crate) fallback: Option<String>,
}

impl Grammars {
    fn of(&self, path: &Path) -> Option<&'static Language> {
        let name = path.file_name()?.to_str()?;
        let major = self.modes.for_name(name);
        let named = self.locals.grammar_of(path, major);
        vyne_syntax::language(named.or(self.fallback.as_deref())?)
    }
}

/// A search, to be run on another thread.
#[derive(Clone, Debug)]
pub struct ProjectJob {
    /// What the script that asked for it calls it.
    pub id: u64,
    pub(crate) root: PathBuf,
    pub(crate) query: ProjectQuery,
    pub(crate) matcher: Matcher,
    /// The text of the open buffers that have changes not saved, by their files.
    pub(crate) unsaved: BTreeMap<PathBuf, Text>,
    pub(crate) grammars: Grammars,
    pub(crate) cancel: Arc<AtomicBool>,
}

/// Whether the patterns leave a path out, or a directory it is in, as a `.gitignore`
/// would.
fn named(patterns: &[Pattern], path: &str) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let mut out = false;
    for end in 1..=parts.len() {
        let directory = end < parts.len();
        for pattern in patterns {
            if pattern.matches(&parts[..end], directory) {
                out = !pattern.keep;
            }
        }
    }
    out
}

/// The text of a file as an open buffer would hold it, if it is one to search.
fn read(path: &Path) -> Option<String> {
    let about = fs::metadata(path).ok()?;
    if !about.is_file() || about.len() > FILE_BYTES {
        return None;
    }
    text_of(fs::read(path).ok()?)
}

fn text_of(bytes: Vec<u8>) -> Option<String> {
    if bytes.len() as u64 > FILE_BYTES {
        return None;
    }
    // What holds a NUL early on is not text.
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return None;
    }
    let (text, _) = format::decode(&bytes).ok()?;
    Some(text.to_string())
}

/// A line as far as a hit keeps it, cut at characters, with the match inside it.
fn kept(line: &str, columns: &Range<usize>) -> (String, Range<usize>) {
    if line.len() <= LINE_BYTES {
        return (line.to_owned(), columns.clone());
    }
    let mut from = columns.start.saturating_sub(LINE_BYTES / 4);
    while !line.is_char_boundary(from) {
        from -= 1;
    }
    let mut to = (from + LINE_BYTES).max(columns.end).min(line.len());
    while !line.is_char_boundary(to) {
        to += 1;
    }
    (
        line[from..to].to_owned(),
        columns.start - from..columns.end - from,
    )
}

impl ProjectJob {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Searches the project, handing matches to `send` as they are found, then
    /// [`ProjectReport::Done`]. A search that is cancelled just ends.
    pub fn run(&self, mut send: impl FnMut(ProjectReport)) {
        let done = |searched, more, error| ProjectReport::Done {
            searched,
            more,
            error,
        };
        let patterns = |lines: &[String]| -> Vec<Pattern> {
            lines
                .iter()
                .filter_map(|line| Pattern::read(line))
                .collect()
        };
        let include = patterns(&self.query.include);
        let exclude = patterns(&self.query.exclude);
        let there = Name::of(&self.root);
        let listed = match &there {
            Some(root) => self.listed_there(root),
            None => walk(&self.root, FILES, || self.cancelled()).map_err(|why| why.to_string()),
        };
        let listing = match listed {
            Ok(listing) => listing,
            Err(error) => {
                let why = format!("cannot list {}: {error}", self.root.display());
                return send(done(0, false, Some(why)));
            }
        };
        let mut waiting: Vec<Hit> = Vec::new();
        let mut since = Instant::now();
        let (mut total, mut searched, mut more) = (0, 0, listing.more);
        for relative in &listing.files {
            if self.cancelled() {
                return;
            }
            // A pattern for a directory names the files in it; one for files does
            // not need the whole path.
            let wanted = include.is_empty() || {
                let parts: Vec<&str> = relative.split('/').collect();
                include.iter().any(|one| {
                    (1..=parts.len()).any(|end| one.matches(&parts[..end], end < parts.len()))
                })
            };
            if !wanted || named(&exclude, relative) {
                continue;
            }
            let path = self.root.join(relative);
            let text = match self.unsaved.get(&path) {
                Some(text) => Some(text.to_string()),
                None => match Name::of(&path) {
                    Some(name) => self.read_there(&name),
                    None => read(&path),
                },
            };
            let Some(text) = text else {
                continue;
            };
            searched += 1;
            let mut hits = self.hits_in(&path, relative, &text);
            let room = HITS - total;
            if hits.len() > room {
                hits.truncate(room);
                more = true;
            }
            total += hits.len();
            waiting.append(&mut hits);
            if waiting.len() >= BATCH || (!waiting.is_empty() && since.elapsed() >= WAIT) {
                send(ProjectReport::Hits(std::mem::take(&mut waiting)));
                since = Instant::now();
            }
            if more && total == HITS {
                break;
            }
        }
        if self.cancelled() {
            return;
        }
        if !waiting.is_empty() {
            send(ProjectReport::Hits(waiting));
        }
        send(done(searched, more, None));
    }

    /// The files on another machine that may match: those `grep` there finds, whatever
    /// the case of their letters, and the unsaved ones under the root. The matches are
    /// then found here, as for local files.
    // shortcut: `.gitignore` is not read there, and a regular expression is narrowed by
    // that machine's `grep` (Perl's if it has it), whose dialect differs a little.
    fn listed_there(&self, root: &Name) -> Result<Listing, String> {
        let kind = match self.query.regex {
            true => r#"g=-E; echo | grep -qP '$' 2>/dev/null && g=-P"#,
            false => "g=-F",
        };
        let script = format!(
            r#"cd {} || exit 1
{kind}
grep -rIil --null $g --exclude-dir=.git --exclude-dir=.jj -e {} . "#,
            root.shell_path(),
            remote::quote(&self.query.text),
        );
        let cancelled = || self.cancelled();
        let out = remote::run(root, &script, Vec::new(), &cancelled, remote::PATIENCE)?;
        // 1 is no match; 2 also when only some file could not be read.
        if out.code > 1 && out.stdout.is_empty() {
            return Err(out.problem());
        }
        let mut files: Vec<String> = out
            .stdout
            .split(|&byte| byte == 0)
            .filter_map(|name| std::str::from_utf8(name).ok())
            .filter_map(|name| name.strip_prefix("./"))
            .filter(|name| !name.chars().any(char::is_control))
            .map(str::to_owned)
            .collect();
        let unsaved = self.unsaved.keys().filter_map(|path| {
            let relative = path.strip_prefix(&self.root).ok()?;
            relative.to_str().map(str::to_owned)
        });
        files.extend(unsaved);
        files.sort();
        files.dedup();
        let more = files.len() > FILES;
        files.truncate(FILES);
        let directories = Vec::new();
        Ok(Listing {
            files,
            directories,
            more,
        })
    }

    fn read_there(&self, name: &Name) -> Option<String> {
        match remote::read(name, &|| self.cancelled()) {
            Ok((_, At::File(bytes))) => text_of(bytes),
            _ => None,
        }
    }

    /// The matches in a file's text.
    fn hits_in(&self, path: &Path, relative: &str, text: &str) -> Vec<Hit> {
        let lines: Vec<&str> = text.split('\n').collect();
        let mut found = Vec::new();
        let mut starts = Vec::new();
        let mut at = 0;
        for (number, line) in lines.iter().enumerate() {
            starts.push(at);
            at += line.len() + 1;
            for columns in self.matcher.find_all(line) {
                let (shown, shown_columns) = kept(line, &columns);
                let hit = Hit {
                    path: path.to_owned(),
                    relative: relative.to_owned(),
                    line: number,
                    columns: shown_columns,
                    text: shown,
                    context: Vec::new(),
                };
                found.push((columns.start, hit));
            }
        }
        let tree = (self.query.context && !found.is_empty() && text.len() <= PARSED_BYTES)
            .then(|| self.grammars.of(path))
            .flatten()
            .and_then(|language| {
                let bytes = text.as_bytes();
                let read = |from: usize| &bytes[from.min(bytes.len())..];
                Tree::parse(language, read, None, || self.cancelled())
            });
        let mut hits = Vec::with_capacity(found.len());
        for (column, mut hit) in found {
            if let Some(tree) = &tree {
                let rows = tree.opening_rows(starts[hit.line] + column, hit.line);
                let skip = rows.len().saturating_sub(CONTEXT);
                let shown = rows[skip..].iter();
                hit.context = shown
                    .filter_map(|&row| Some((row, kept(lines.get(row)?, &(0..0)).0)))
                    .collect();
            }
            if self.query.around > 0 {
                let first = hit.line.saturating_sub(self.query.around);
                // The empty piece after a last line break is not a line.
                let end = lines.len() - usize::from(text.ends_with('\n') && lines.len() > 1);
                let last = (hit.line + self.query.around).min(end - 1);
                for row in (first..=last).filter(|&row| row != hit.line) {
                    hit.context.push((row, kept(lines[row], &(0..0)).0));
                }
                hit.context.sort_by_key(|(row, _)| *row);
                hit.context.dedup_by_key(|(row, _)| *row);
            }
            hits.push(hit);
        }
        hits
    }
}

/// What a script asks of project search. Each names the search by the number the script
/// gave it, and those that tell something name the command that is told, with the
/// words they come to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectAction {
    /// Search the project at `root`. The command is told `hits`, the search's number,
    /// how many came before and six words for each, as they are found, then `done`,
    /// the number, how many files were searched, whether there were more matches
    /// than are kept, and why it failed if it did.
    Search {
        id: u64,
        root: PathBuf,
        query: ProjectQuery,
        then: String,
    },
    /// Work out what replacing in some matches, by their numbers, or all, would do,
    /// and tell `plan`, the number, how many lines, and for each its file, line,
    /// text and new text.
    Plan {
        id: u64,
        which: Option<Vec<usize>>,
        template: String,
        then: String,
    },
    /// Keep a number for lines a script lists itself, so that `Lines` and `Undo` work on
    /// it as they do on a search, which a replacement cannot be planned from.
    Reserve { id: u64 },
    /// Make the plan, and tell `applied`, the number, how many lines were changed and
    /// in how many buffers, and for each line left, its file, line and why.
    Apply { id: u64, then: String },
    /// Drop the plan.
    Discard { id: u64 },
    /// Undo what the search's replacements did, as one, and tell `undone` or
    /// `not-undone` with the number and why.
    Undo { id: u64, then: String },
    /// Stop the search, if it is running, and forget it.
    End { id: u64 },
    /// Make these changes to lines as a plan, and then as `Apply` does: lines of a
    /// results buffer that were edited by hand.
    Lines {
        id: u64,
        edits: Vec<LineEdit>,
        then: String,
    },
    /// Make the open buffer of the file at `path` hold `text`, as the named agent's change
    /// (an ACP agent's accepted edit). The changes of one `group` are undone together, by
    /// undoing that agent. Tells `agent-wrote`, the path, `done`, `not-open` or `refused`,
    /// and why.
    AgentWrite {
        agent: String,
        group: u64,
        path: PathBuf,
        text: String,
        then: String,
    },
    /// Make the buffer hold `text`, made by a formatter of the text of `version`, as one
    /// change, and with `save` then write it without the hooks of saving. Tells `formatted` and `done`, `unchanged`, `stale` or `refused`.
    Reformat {
        buffer: BufferId,
        version: u64,
        text: String,
        save: bool,
        then: String,
    },
    /// Keep what a linter of the name `source` found in the text of `version`.
    Linted {
        buffer: BufferId,
        version: u64,
        source: String,
        found: Vec<Finding>,
    },
    /// Tell `diagnostics` and everything said to be wrong in the open buffers.
    Diagnostics { then: String },
    /// Tell `undo-states`, the buffer's number, then for each of the newest states the user's
    /// changes have brought its text through, the newest first: its number, when it was made
    /// (seconds of Unix time, or nothing), how undo reaches it (`now`, `undo 2`, `redo 1` or
    /// nothing), `1` if it is as saved, and the beginnings of what the change put in and took
    /// out.
    UndoStates { buffer: BufferId, then: String },
    /// Tell `undo-text`, the number of a state, the line the lines told begin at, from one,
    /// and the lines about what brought the text to that state, each led by ` `, `+` or `-`.
    /// Where someone's later change is in the way, only their name, as `blocked`.
    UndoText {
        buffer: BufferId,
        state: u64,
        then: String,
    },
    /// Undo what the named agent's changes of one `group` did, in every buffer, or in none
    /// if one cannot be. Tells `agent-undone`, then `done` and how many buffers changed,
    /// or `blocked` and the name of the buffer in the way.
    AgentUndo {
        agent: String,
        group: u64,
        then: String,
    },
}

/// Matches found at once for a prompt that shows them as the text changes: at most
/// `limit`, and what is found in `within`. Open buffers' unsaved text is not searched,
/// and no context is given. `Err` is a pattern that cannot be read.
pub fn grep(
    root: &Path,
    query: ProjectQuery,
    limit: usize,
    within: Duration,
) -> Result<Vec<Hit>, String> {
    let matcher = query.matcher()?;
    let cancel = Arc::new(AtomicBool::new(false));
    let job = ProjectJob {
        id: 0,
        root: root.to_owned(),
        query,
        matcher,
        unsaved: BTreeMap::new(),
        grammars: Grammars::default(),
        cancel: cancel.clone(),
    };
    let (start, mut found) = (Instant::now(), Vec::new());
    let mut failed = None;
    job.run(|report| match report {
        ProjectReport::Hits(more) => {
            found.extend(more);
            if found.len() >= limit || start.elapsed() >= within {
                cancel.store(true, Ordering::Relaxed);
            }
        }
        ProjectReport::Done { error, .. } => failed = error,
    });
    match failed {
        Some(why) => Err(why),
        None => {
            found.truncate(limit);
            Ok(found)
        }
    }
}

/// A line to be given other text, if it still has what it had when it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineEdit {
    pub path: PathBuf,
    /// The line, counted from zero.
    pub line: usize,
    /// The line, without its end, as it was when the search found it.
    pub expected: String,
    pub new: String,
}

/// What replacing in some of a search's matches does: one edit for each line they are
/// on, which has all of that line's chosen matches replaced. A line that was cut short
/// when it was kept is left out, as is one the replacement does not change.
pub fn plan_replacement(hits: &[&Hit], matcher: &Matcher, template: &str) -> Vec<LineEdit> {
    let mut lines: BTreeMap<(&Path, usize), Vec<&Hit>> = BTreeMap::new();
    for &hit in hits {
        lines.entry((&hit.path, hit.line)).or_default().push(hit);
    }
    let mut edits = Vec::new();
    for ((path, line), mut here) in lines {
        here.sort_by_key(|hit| hit.columns.start);
        let text = &here[0].text;
        if text.len() >= LINE_BYTES {
            continue;
        }
        let mut new = String::new();
        let mut from = 0;
        for hit in here {
            if hit.columns.start < from || hit.columns.end > text.len() {
                continue;
            }
            new.push_str(&text[from..hit.columns.start]);
            new.push_str(&matcher.replacement(text, &hit.columns, template));
            from = hit.columns.end;
        }
        new.push_str(&text[from..]);
        if new != *text {
            edits.push(LineEdit {
                path: path.to_owned(),
                line,
                expected: text.clone(),
                new,
            });
        }
    }
    edits
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(root: &Path, query: ProjectQuery) -> ProjectJob {
        ProjectJob {
            id: 1,
            root: root.to_owned(),
            matcher: query.matcher().unwrap(),
            query,
            unsaved: BTreeMap::new(),
            grammars: Grammars {
                fallback: Some("rust".to_owned()),
                ..Grammars::default()
            },
            cancel: Arc::default(),
        }
    }

    fn query(text: &str) -> ProjectQuery {
        ProjectQuery {
            text: text.to_owned(),
            regex: false,
            case: Case::Exact,
            include: Vec::new(),
            exclude: Vec::new(),
            context: false,
            around: 0,
        }
    }

    fn reports(job: &ProjectJob) -> Vec<ProjectReport> {
        let mut all = Vec::new();
        job.run(|report| all.push(report));
        all
    }

    fn collect(job: &ProjectJob) -> (Vec<Hit>, ProjectReport) {
        let mut hits = Vec::new();
        let mut last = None;
        for report in reports(job) {
            match report {
                ProjectReport::Hits(more) => hits.extend(more),
                done => last = Some(done),
            }
        }
        (hits, last.unwrap())
    }

    fn project(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("vyne-project-search-{name}"));
        let _ = fs::remove_dir_all(&root);
        for directory in ["src", "target", ".git"] {
            fs::create_dir_all(root.join(directory)).unwrap();
        }
        fs::write(root.join(".gitignore"), "target/\n").unwrap();
        let a =
            "struct A;\nimpl A {\n    fn one() {\n        needle(1);\n    }\n}\nNeedle needle\n";
        fs::write(root.join("src/a.rs"), a).unwrap();
        fs::write(root.join("src/b.txt"), "no match\nneedle here\n").unwrap();
        fs::write(root.join("target/c.rs"), "needle ignored\n").unwrap();
        fs::write(root.join("binary.bin"), b"needle\0binary").unwrap();
        root
    }

    #[test]
    fn matches_come_in_order_and_ignored_and_binary_files_are_skipped() {
        let root = project("order");
        let (hits, done) = collect(&job(&root, query("needle")));
        let seen: Vec<_> = hits
            .iter()
            .map(|hit| (hit.relative.as_str(), hit.line, hit.columns.clone()))
            .collect();
        let wanted = [
            ("src/a.rs", 3, 8..14),
            ("src/a.rs", 6, 7..13),
            ("src/b.txt", 1, 0..6),
        ];
        assert_eq!(seen, wanted);
        let ProjectReport::Done {
            searched,
            more,
            error,
        } = done
        else {
            panic!("no end")
        };
        // Text files only: `.gitignore` is one, the binary file is not.
        assert_eq!((searched, more, error), (3, false, None));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn case_regular_expressions_and_file_filters_narrow_the_search() {
        let root = project("filters");
        let mut smart = query("needle");
        smart.case = Case::Smart;
        // `Needle` too, though not the ignored file's.
        assert_eq!(collect(&job(&root, smart)).0.len(), 4);
        let mut regex = query(r"n\w+e\b");
        regex.regex = true;
        assert_eq!(collect(&job(&root, regex)).0.len(), 3);
        let mut only = query("needle");
        only.include = vec!["*.txt".to_owned()];
        assert_eq!(collect(&job(&root, only)).0.len(), 1);
        let mut inside = query("needle");
        inside.include = vec!["src/".to_owned()];
        inside.exclude = vec!["*.txt".to_owned()];
        assert_eq!(collect(&job(&root, inside)).0.len(), 2);
        let mut left = query("needle");
        left.exclude = vec!["src/".to_owned()];
        assert!(collect(&job(&root, left)).0.is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unsaved_text_is_searched_in_place_of_the_file() {
        let root = project("unsaved");
        let mut job = job(&root, query("needle"));
        let text = Text::from("only the buffer says needle\n");
        job.unsaved.insert(root.join("src/b.txt"), text);
        let (hits, _) = collect(&job);
        let shown: Vec<_> = hits.iter().map(|hit| hit.text.as_str()).collect();
        assert!(shown.contains(&"only the buffer says needle"));
        assert!(!shown.contains(&"needle here"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn matches_know_the_lines_that_open_what_holds_them() {
        let root = project("context");
        let mut with = query("needle(");
        with.context = true;
        let (hits, _) = collect(&job(&root, with));
        let context = hits[0].context.iter();
        let context: Vec<_> = context.map(|(row, text)| (*row, text.as_str())).collect();
        assert_eq!(context, [(1, "impl A {"), (2, "    fn one() {")]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_cancelled_search_ends_without_saying_so() {
        let root = project("cancel");
        let job = job(&root, query("needle"));
        job.cancel.store(true, Ordering::Relaxed);
        assert!(reports(&job).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn replacing_changes_each_line_once_with_groups_expanded() {
        let root = project("replace");
        let mut regex = query(r"(\w+)\((\d)\)");
        regex.regex = true;
        let by_groups = job(&root, regex);
        let (hits, _) = collect(&by_groups);
        let all: Vec<&Hit> = hits.iter().collect();
        let edits = plan_replacement(&all, &by_groups.matcher, "$1[$2]");
        assert_eq!(edits.len(), 1);
        assert_eq!(edits[0].expected, "        needle(1);");
        assert_eq!(edits[0].new, "        needle[1];");
        // Literal text takes the template as it is, `$` included.
        let literal = job(&root, query("needle"));
        let (hits, _) = collect(&literal);
        let on_b: Vec<&Hit> = hits
            .iter()
            .filter(|hit| hit.relative == "src/b.txt")
            .collect();
        let edits = plan_replacement(&on_b, &literal.matcher, "$1");
        assert_eq!(edits[0].new, "$1 here");
        // Every match on a line is replaced, in a line as it was.
        let twice = self::job(&root, query("e"));
        let (hits, _) = collect(&twice);
        let first: Vec<&Hit> = hits
            .iter()
            .filter(|hit| hit.text == "needle here")
            .collect();
        let edits = plan_replacement(&first, &twice.matcher, "E");
        assert_eq!(edits[0].new, "nEEdlE hErE");
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod there {
    use super::*;

    #[test]
    fn a_project_of_another_machine_is_searched() {
        remote::add_test_method();
        let top = std::env::temp_dir().join(format!("vyne-remote-search-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join(".git")).unwrap();
        fs::write(top.join(".git/x"), "needle").unwrap();
        fs::write(top.join("a $(b).txt"), "one\ntwo Needle\n").unwrap();
        fs::write(top.join("other"), "nothing").unwrap();
        let query = ProjectQuery {
            text: "needle".to_owned(),
            regex: false,
            case: Case::Smart,
            include: Vec::new(),
            exclude: Vec::new(),
            context: false,
            around: 0,
        };
        let root = PathBuf::from(format!("/fake:h:{}", top.display()));
        let found = grep(&root, query, 10, Duration::from_secs(10)).unwrap();
        let found: Vec<_> = found.iter().map(|h| (&*h.relative, h.line)).collect();
        assert_eq!(found, [("a $(b).txt", 1)]);
        fs::remove_dir_all(&top).unwrap();
    }
}
