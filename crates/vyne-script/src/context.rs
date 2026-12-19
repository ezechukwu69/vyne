//! What a running command is given: the value Scheme calls helpers with.
//!
//! It holds the core's [`ScriptCall`] and gathers what the command does into a
//! [`ScriptOutcome`]. Once the command has returned it is closed, so a script that
//! keeps one cannot read or act through it later.

use std::ops::Range;
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use steel::rvals::{Custom, SteelVal};
use vyne_core::diff;
use vyne_core::markdown::{self, Rendered};
use vyne_core::ui::UiAction;
use vyne_core::{
    Action, Argument, BufferId, BufferState, Candidate, Candidates, ChangeSet, Divide, Edge, Edit,
    FillLayout, Filling, Join, Key, Keymap, Leave, MatchStyle, Matching, Menu, MenuEntry, Offered,
    PopupPlace, Previous, Program, PromptRequest, PromptSnapshot, SIGNALS, ScriptCall,
    ScriptOutcome, Selection, SelectionRange, Setting, TabAction, Text, WRAPPED_BYTES,
    WindowAction, WindowId, WordMotion, WorkspaceAction, as_stored, breaks_indented,
    enclosing_pair, enclosing_tag, find_in, fold_lines, indent_folds, joined_pieces, line_found,
    matching_lines, occurrences, prefix, reindented, text_around, word_around, word_motion,
};
use vyne_core::{Breakpoint, DebugAction, Reach};
use vyne_core::{Comparison, GitFile, change_mark, line_changes, lines_bytes};
use vyne_core::{ProjectAction, ProjectQuery, Query, Severity, UndoTarget};
use vyne_syntax::Tree;

use crate::split::Joined;

const ENDED: &str = "this command has ended";

/// What a script's text and options ask a project search for.
pub(crate) fn project_query(text: String, options: Vec<String>) -> Result<ProjectQuery, String> {
    let mut query = ProjectQuery {
        text,
        regex: false,
        case: vyne_core::Case::Smart,
        include: Vec::new(),
        exclude: Vec::new(),
        context: false,
        around: 0,
    };
    for option in options {
        match option.as_str() {
            "regex" => query.regex = true,
            "literal" => query.regex = false,
            "ignore-case" => query.case = vyne_core::Case::Ignore,
            "match-case" => query.case = vyne_core::Case::Exact,
            "smart-case" => query.case = vyne_core::Case::Smart,
            "context" => query.context = true,
            other => match other.split_once('=') {
                Some(("include", pattern)) => query.include.push(pattern.to_owned()),
                Some(("exclude", pattern)) => query.exclude.push(pattern.to_owned()),
                Some(("around", lines)) => {
                    query.around = lines
                        .parse()
                        .ok()
                        .filter(|&lines| lines <= 20)
                        .ok_or("around= is a number of lines, up to 20".to_owned())?;
                }
                _ => return Err(format!("unknown search option {other}")),
            },
        }
    }
    Ok(query)
}

/// The number a script gave a project search.
fn project_number(number: isize) -> Result<u64, String> {
    u64::try_from(number).map_err(|_| "a search's number is not negative".to_owned())
}

/// The undo group of an agent's turn: past the numbers searches use, so that the groups of
/// the two never meet.
fn agent_group(number: isize) -> Result<u64, String> {
    Ok((1 << 62) | project_number(number)?)
}

/// Candidates as Scheme gives them: each a list of a text and then perhaps a note,
/// a kind, a key, a preview, where in the buffer that begins and a heading.
pub(crate) fn candidates(listed: Vec<Vec<String>>) -> Result<Vec<Candidate>, String> {
    listed
        .into_iter()
        .map(|parts| {
            if parts.is_empty() || parts.len() > 8 {
                return Err("a candidate is a text, or a list of a text and perhaps a \
                            note, a kind, a key, a preview, its position, a heading and \
                            a word to narrow by"
                    .to_owned());
            }
            let mut parts = parts.into_iter();
            let mut next = || parts.next().unwrap_or_default();
            Ok(Candidate {
                text: next(),
                note: next(),
                kind: next(),
                key: next(),
                preview: next(),
                preview_at: next().parse().ok(),
                group: next(),
                narrow: next(),
            })
        })
        .collect()
}

struct Run {
    call: Arc<ScriptCall>,
    /// The selection the command acts at, and its marks: the window's, or of one cursor
    /// of several.
    chosen: Selection,
    marked: Option<Selection>,
    /// Which cursor of how many that is, for one of several.
    nth: Option<(usize, usize)>,
    edits: Vec<Edit>,
    selection: Option<Selection>,
    mark: Option<Selection>,
    mark_active: Option<bool>,
    messages: Vec<String>,
    actions: Vec<Action>,
    /// Whether the marks being replaced are kept.
    push_mark: bool,
    /// Whether the edits are made in a buffer the user cannot type in.
    edit_read_only: bool,
}

#[derive(Clone)]
pub(crate) struct Context(Arc<Mutex<Option<Run>>>);

impl Custom for Context {
    fn fmt(&self) -> Option<Result<String, std::fmt::Error>> {
        Some(Ok("#<command-context>".to_owned()))
    }
}

impl Context {
    pub(crate) fn new(call: ScriptCall) -> Self {
        let (chosen, marked) = (call.selection.clone(), call.mark.clone());
        Self::running(Arc::new(call), chosen, marked, None)
    }

    fn running(
        call: Arc<ScriptCall>,
        chosen: Selection,
        marked: Option<Selection>,
        nth: Option<(usize, usize)>,
    ) -> Self {
        Self(Arc::new(Mutex::new(Some(Run {
            call,
            chosen,
            marked,
            nth,
            edits: Vec::new(),
            selection: None,
            mark: None,
            mark_active: None,
            push_mark: false,
            messages: Vec::new(),
            actions: Vec::new(),
            edit_read_only: false,
        }))))
    }

    fn with<T>(&self, read: impl FnOnce(&mut Run) -> Result<T, String>) -> Result<T, String> {
        // A panic while it was held leaves nothing half changed that matters.
        let mut run = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        read(run.as_mut().ok_or(ENDED)?)
    }

    /// Ends the command and gives what it did.
    pub(crate) fn close(&self) -> Result<ScriptOutcome, String> {
        let run = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        let mut run = run.ok_or(ENDED)?;
        // Stable, so insertions at one place stay in the order they were made.
        run.edits.sort_by_key(|edit| (edit.start, edit.end));
        let changes = ChangeSet::new(run.edits).map_err(|_| "two of its edits overlap")?;
        Ok(ScriptOutcome {
            changes,
            selection: run.selection,
            mark: run.mark,
            mark_active: run.mark_active,
            push_mark: run.push_mark,
            messages: run.messages,
            actions: run.actions,
            edit_read_only: run.edit_read_only,
        })
    }

    /// The command's context once for each cursor, each as if its were the only one.
    pub(crate) fn split_cursors(self) -> Result<Vec<Context>, String> {
        self.with(|run| {
            let ranges = run.chosen.ranges();
            let marks = run.marked.as_ref().map(Selection::ranges);
            let marks = marks.filter(|marks| marks.len() == ranges.len());
            let each = ranges.iter().enumerate().map(|(nth, &range)| {
                let one = |range| Selection::new(vec![range], 0).expect("one range");
                let marked = marks.map(|marks| one(marks[nth]));
                Self::running(
                    Arc::clone(&run.call),
                    one(range),
                    marked,
                    Some((nth, ranges.len())),
                )
            });
            Ok(each.collect())
        })
    }

    /// Does what the command did in each of the contexts it was split into: the edits
    /// and selections of all of them, with what they killed or copied kept as pieces of
    /// one kill, and whatever else the main cursor's one did.
    pub(crate) fn join_cursors(self, parts: Vec<Context>) -> Result<(), String> {
        let ended = parts.iter().map(|part| {
            let run = part.0.lock().unwrap_or_else(PoisonError::into_inner).take();
            run.ok_or_else(|| ENDED.to_owned())
        });
        let mut parts = ended.collect::<Result<Vec<Run>, String>>()?;
        self.with(|run| {
            let main = run.chosen.primary_index();
            if parts.len() != run.chosen.ranges().len() {
                return Err("these are not the contexts of this command's cursors".to_owned());
            }
            let edits = parts.iter_mut().map(|part| std::mem::take(&mut part.edits));
            let joined = Joined::new(edits.collect());
            let mut ranges = Vec::new();
            for (nth, part) in parts.iter().enumerate() {
                let moved = |range: &SelectionRange, of: &dyn Fn(usize) -> usize| {
                    SelectionRange::new(of(range.anchor), of(range.head))
                };
                ranges.push(match &part.selection {
                    Some(chosen) => moved(&chosen.primary(), &|at| joined.place(nth, at)),
                    None => moved(&part.chosen.primary(), &|at| joined.after(nth, at)),
                });
            }
            run.selection = Selection::new(ranges, main);
            let marks = parts.iter().enumerate().map(|(nth, part)| {
                let mark = part.mark.as_ref()?.primary();
                Some(SelectionRange::cursor(joined.place(nth, mark.head)))
            });
            let marks: Option<Vec<SelectionRange>> = marks.collect();
            run.mark = marks.and_then(|marks| Selection::new(marks, main));
            let mut killed: Vec<Option<Action>> = parts.iter_mut().map(take_killed).collect();
            let like = killed[main]
                .clone()
                .or_else(|| killed.iter().flatten().next().cloned());
            // What each folds by hand is folded too. shortcut: their lines are of the
            // text before the others' edits; move them as places are if a command
            // that edits is seen to fold.
            for (_, part) in parts.iter_mut().enumerate().filter(|&(nth, _)| nth != main) {
                let folds = part.actions.extract_if(.., |action| {
                    matches!(action, Action::MakeFolds(_) | Action::ForgetFolds(_))
                });
                run.actions.extend(folds);
            }
            let part = &mut parts[main];
            run.mark_active = part.mark_active;
            run.push_mark = part.push_mark;
            run.edit_read_only |= part.edit_read_only;
            run.messages.append(&mut part.messages);
            if let Some(mut action) = like {
                let pieces = killed.iter_mut().map(|one| match one {
                    Some(Action::Kill { pieces, .. } | Action::Copy(pieces)) => {
                        joined_pieces(pieces)
                    }
                    _ => String::new(),
                });
                let all = pieces.collect();
                if let Action::Kill { pieces, .. } | Action::Copy(pieces) = &mut action {
                    *pieces = all;
                }
                run.actions.push(action);
            }
            for mut action in std::mem::take(&mut part.actions) {
                if let Action::SetMarker { position, .. } = &mut action {
                    *position = joined.place(main, *position);
                }
                run.actions.push(action);
            }
            run.edits.extend(joined.edits);
            Ok(())
        })
    }

    pub(crate) fn command_name(self) -> Result<String, String> {
        self.with(|run| Ok(run.call.command.clone()))
    }

    pub(crate) fn typed_text(self) -> Result<Option<String>, String> {
        self.with(|run| Ok(run.call.input.clone()))
    }

    pub(crate) fn buffer_name(self) -> Result<String, String> {
        self.with(|run| Ok(run.call.name.clone()))
    }

    pub(crate) fn buffer_names(self) -> Result<Vec<String>, String> {
        self.with(|run| Ok(run.call.buffers.clone()))
    }

    pub(crate) fn show_buffer(self, name: String) -> Result<(), String> {
        self.with(|run| {
            // Made by this command too, by the time it is shown.
            let made = run.actions.iter().any(|action| match action {
                Action::SetText { name: made, .. } => *made == name,
                Action::StartProcess(program) => program.buffer == name,
                _ => false,
            });
            if !made && !run.call.buffers.contains(&name) {
                return Err(format!("there is no buffer named {name}"));
            }
            run.actions.push(Action::Show(name));
            Ok(())
        })
    }

    pub(crate) fn buffer_id(self, name: String) -> Result<Option<usize>, String> {
        self.with(|run| {
            let mut names = run.call.buffers.iter().zip(&run.call.states);
            let found = names.find(|(other, _)| **other == name);
            Ok(found.and_then(|(_, state)| usize::try_from(state.id.0).ok()))
        })
    }

    pub(crate) fn process_running(self, name: String) -> Result<bool, String> {
        self.with(|run| {
            let mut names = run.call.buffers.iter().zip(&run.call.states);
            Ok(names.any(|(other, state)| *other == name && state.running))
        })
    }

    pub(crate) fn buffer_name_of(self, id: isize) -> Result<Option<String>, String> {
        let id = unsigned(id)?;
        self.with(|run| Ok(listed(run, id).map(|(name, _)| name.clone())))
    }

    pub(crate) fn buffer_file(self, id: isize) -> Result<Option<String>, String> {
        let id = unsigned(id)?;
        self.with(|run| {
            let path = listed(run, id).and_then(|(_, state)| state.path.as_ref());
            Ok(path.map(|path| path.to_string_lossy().into_owned()))
        })
    }

    pub(crate) fn buffer_modified(self, id: isize) -> Result<bool, String> {
        let id = unsigned(id)?;
        self.with(|run| Ok(listed(run, id).is_some_and(|(_, state)| state.modified)))
    }

    pub(crate) fn buffer_read_only(self, id: isize) -> Result<bool, String> {
        let id = unsigned(id)?;
        self.with(|run| Ok(listed(run, id).is_some_and(|(_, state)| state.read_only)))
    }

    pub(crate) fn buffer_version(self, id: isize) -> Result<Option<usize>, String> {
        let id = unsigned(id)?;
        self.with(|run| {
            let version = listed(run, id).map(|(_, state)| state.version);
            Ok(version.and_then(|version| usize::try_from(version).ok()))
        })
    }

    pub(crate) fn kill_buffer(self, id: isize) -> Result<(), String> {
        self.act_on(id, |buffer| Action::KillBuffer {
            buffer,
            discard: None,
        })
    }

    pub(crate) fn discard_buffer(self, id: isize, version: isize) -> Result<(), String> {
        let version = unsigned(version)? as u64;
        self.act_on(id, |buffer| Action::KillBuffer {
            buffer,
            discard: Some(version),
        })
    }

    pub(crate) fn save_buffer_by_id(self, id: isize) -> Result<(), String> {
        self.act_on(id, Action::SaveBuffer)
    }

    /// Asks for something to be done to a buffer that was open when the command began.
    fn act_on(&self, id: isize, action: impl FnOnce(BufferId) -> Action) -> Result<(), String> {
        let id = unsigned(id)?;
        self.with(|run| {
            let Some((_, state)) = listed(run, id) else {
                return Err(format!("there is no buffer numbered {id}"));
            };
            let action = action(state.id);
            run.actions.push(action);
            Ok(())
        })
    }

    pub(crate) fn major_mode(self) -> Result<Option<String>, String> {
        self.with(|run| Ok(run.call.modes.major.clone()))
    }

    pub(crate) fn minor_modes(self) -> Result<Vec<String>, String> {
        self.with(|run| Ok(run.call.modes.minor.clone()))
    }

    pub(crate) fn set_major_mode(self, name: String) -> Result<(), String> {
        self.act(Action::SetMajorMode(name))
    }

    pub(crate) fn set_minor_mode(self, name: String, on: bool) -> Result<(), String> {
        self.act(Action::SetMinorMode { name, on: Some(on) })
    }

    pub(crate) fn toggle_minor_mode(self, name: String) -> Result<(), String> {
        self.act(Action::SetMinorMode { name, on: None })
    }

    pub(crate) fn command_data(self) -> Result<Vec<String>, String> {
        self.with(|run| Ok(run.call.data.clone()))
    }

    /// What a hook run beside typing is about, or nothing for any other run. A task
    /// thread cannot take it from the table the other hooks share.
    pub(crate) fn beside_data(self) -> Result<Option<Vec<String>>, String> {
        self.with(|run| {
            let hook = run.call.hooks.first();
            let hook = hook.filter(|hook| hook.name == run.call.command);
            Ok(hook.map(|hook| hook.data.clone()))
        })
    }

    pub(crate) fn search_with_prompt(self) -> Result<(), String> {
        self.act(Action::PromptSearch)
    }

    pub(crate) fn mark_prompt_paths(self, directory: String) -> Result<(), String> {
        if !directory.starts_with('/') {
            return Err(format!("{directory} is not a full path"));
        }
        self.act(Action::PromptMarks(directory))
    }

    pub(crate) fn keep_with_prompt(self, data: Vec<String>) -> Result<(), String> {
        self.act(Action::PromptData(data))
    }

    pub(crate) fn buffer_path(self) -> Result<Option<String>, String> {
        self.with(|run| {
            let path = run.call.path.as_ref();
            Ok(path.map(|path| path.to_string_lossy().into_owned()))
        })
    }

    pub(crate) fn buffer_size(self) -> Result<usize, String> {
        self.with(|run| Ok(run.call.snapshot.text.len()))
    }

    pub(crate) fn buffer_substring(self, start: isize, end: isize) -> Result<String, String> {
        self.with(|run| {
            let range = range(run, start, end)?;
            let text = &run.call.snapshot.text;
            Ok(text.slice(range).expect("the range was checked"))
        })
    }

    /// What there is of the buffer of a number, if it was open.
    fn other(self, id: u64) -> Result<Option<vyne_core::Text>, String> {
        self.with(|run| {
            let mut states = run.call.states.iter();
            let found = states.find(|state| state.id.0 == id);
            Ok(found.map(|state| state.text.clone()))
        })
    }

    pub(crate) fn buffer_size_of(self, id: u64) -> Result<Option<usize>, String> {
        Ok(self.other(id)?.map(|text| text.len()))
    }

    /// Where a line of the buffer of a number starts and ends in bytes, before its break.
    pub(crate) fn buffer_line_range_of(
        self,
        id: u64,
        line: usize,
    ) -> Result<Option<Vec<usize>>, String> {
        Ok(self.other(id)?.and_then(|text| {
            (line < text.line_count()).then(|| {
                let range = text.line_range(line);
                vec![range.start, range.end]
            })
        }))
    }

    pub(crate) fn buffer_substring_of(
        self,
        id: u64,
        start: usize,
        end: usize,
    ) -> Result<Option<String>, String> {
        let Some(text) = self.other(id)? else {
            return Ok(None);
        };
        let slice = text.slice(start..end);
        slice
            .map(Some)
            .ok_or_else(|| format!("{start} to {end} is not a stretch of that text"))
    }

    pub(crate) fn search_text(
        self,
        id: u64,
        pattern: String,
        from: usize,
    ) -> Result<Option<Vec<usize>>, String> {
        self.search(id, &pattern, from, false, true)
    }

    pub(crate) fn search_regexp(
        self,
        id: u64,
        pattern: String,
        from: usize,
    ) -> Result<Option<Vec<usize>>, String> {
        self.search(id, &pattern, from, true, true)
    }

    pub(crate) fn search_regexp_backward(
        self,
        id: u64,
        pattern: String,
        before: usize,
    ) -> Result<Option<Vec<usize>>, String> {
        self.search(id, &pattern, before, true, false)
    }

    fn search(
        self,
        id: u64,
        pattern: &str,
        from: usize,
        regex: bool,
        forward: bool,
    ) -> Result<Option<Vec<usize>>, String> {
        let Some(text) = self.other(id)? else {
            return Ok(None);
        };
        // Outside the lock, which a long search is not to hold.
        let found = find_in(&text, pattern, from, regex, forward)?;
        Ok(found.map(|found| vec![found.start, found.end]))
    }

    pub(crate) fn text_matches(
        self,
        text: String,
        start: isize,
        end: isize,
        words: bool,
        limit: isize,
    ) -> Result<Vec<Vec<usize>>, String> {
        let (held, range) = self.with(|run| {
            let range = range(run, start, end)?;
            Ok((run.call.snapshot.text.clone(), range))
        })?;
        let (last, limit) = (limit < 0, limit.unsigned_abs());
        // Outside the lock, which a long search is not to hold.
        let found = occurrences(&held, &text, range, words, last, limit);
        Ok(found
            .into_iter()
            .map(|found| vec![found.start, found.end])
            .collect())
    }

    /// The lines of a buffer a regular expression matches, as [number, text, where the matches are].
    pub(crate) fn matching_lines(
        self,
        id: u64,
        pattern: String,
        limit: usize,
    ) -> Result<Vec<Vec<String>>, String> {
        let Some(held) = self.other(id)? else {
            return Ok(Vec::new());
        };
        // Outside the lock, which a long search is not to hold.
        let found = matching_lines(&held, &pattern, limit)?;
        let row = |(line, matches): (usize, Vec<Range<usize>>)| {
            let range = held.line_range(line);
            let matches: Vec<String> = matches
                .iter()
                .map(|one| format!("{} {}", one.start - range.start, one.end - range.start))
                .collect();
            let text = held.slice(range).unwrap_or_default();
            vec![line.to_string(), text, matches.join(" ")]
        };
        Ok(found.into_iter().map(row).collect())
    }

    pub(crate) fn paragraph_lines(
        self,
        line: usize,
        comment: String,
    ) -> Result<Option<Vec<usize>>, String> {
        self.with(|run| {
            let filling = Filling {
                layout: FillLayout::Width,
                comment: &comment,
                width: 0,
                tab: 1,
            };
            let found = filling.paragraph(&run.call.snapshot.text, line);
            Ok(found.map(|(first, last)| vec![first, last]))
        })
    }

    /// Fills lines, and returns what they then hold.
    pub(crate) fn fill_lines(
        self,
        first: usize,
        last: usize,
        width: usize,
        tab: usize,
        comment: String,
    ) -> Result<String, String> {
        self.reflow(FillLayout::Width, first, last, width, tab, comment)
    }

    /// Lays lines out by sentences or as one line, and returns what they then hold.
    pub(crate) fn fill_lines_as(
        self,
        first: usize,
        last: usize,
        layout: String,
        tab: usize,
        comment: String,
    ) -> Result<String, String> {
        let layout = match layout.as_str() {
            "sentences" => FillLayout::Sentences,
            "joined" => FillLayout::Joined,
            _ => return Err(format!("{layout:?} is not sentences or joined")),
        };
        self.reflow(layout, first, last, 0, tab, comment)
    }

    fn reflow(
        self,
        layout: FillLayout,
        first: usize,
        last: usize,
        width: usize,
        tab: usize,
        comment: String,
    ) -> Result<String, String> {
        self.with(|run| {
            let text = &run.call.snapshot.text;
            if first > last || last >= text.line_count() {
                return Err(format!("there are no lines {first} to {last}"));
            }
            let filling = Filling {
                layout,
                comment: &comment,
                width,
                tab,
            };
            let range = text.line_range(first).start..text.line_range(last).end;
            let held = text.slice(range.clone()).unwrap_or_default();
            let (mut made, mut at) = (String::new(), 0);
            for edit in filling.edits(text, first..last + 1) {
                made.push_str(&held[at..edit.start - range.start]);
                made.push_str(&edit.text);
                at = edit.end - range.start;
                run.edits.push(edit);
            }
            made.push_str(&held[at..]);
            Ok(made)
        })
    }

    pub(crate) fn word_at(self, position: isize) -> Result<Option<Vec<usize>>, String> {
        self.with(|run| {
            let at = position_in(run, position)?;
            let found = word_around(&run.call.snapshot.text, at);
            Ok(found.map(|word| vec![word.start, word.end]))
        })
    }

    pub(crate) fn syntax_grammar(self) -> Result<Option<String>, String> {
        self.with(|run| {
            let tree = run.call.tree.as_ref();
            Ok(tree.map(|tree| tree.language().name().to_owned()))
        })
    }

    /// Asks something of the syntax of the buffer's text, if a grammar has parsed
    /// it, outside the lock, which a long query is not to hold.
    fn syntax<T>(
        self,
        ask: impl FnOnce(&Tree, &Text, &dyn Fn(Range<usize>) -> String) -> Result<T, String>,
    ) -> Result<Option<T>, String> {
        let found = self.with(|run| {
            let tree = run.call.tree.clone();
            Ok(tree.map(|tree| (tree, run.call.snapshot.text.clone())))
        })?;
        let Some((tree, text)) = found else {
            return Ok(None);
        };
        // A tree not yet parsed again may part a character.
        let read = |range: Range<usize>| {
            let range = text.floor_char_boundary(range.start)..text.floor_char_boundary(range.end);
            text.slice(range).unwrap_or_default()
        };
        ask(&tree, &text, &read).map(Some)
    }

    pub(crate) fn syntax_symbols(self) -> Result<Option<Vec<Vec<SteelVal>>>, String> {
        self.syntax(|tree, text, read| {
            let symbols = tree.symbols(None, read)?;
            let number = |at: usize| SteelVal::IntV(isize::try_from(at).unwrap_or(isize::MAX));
            let place = |at| number(text.floor_char_boundary(at));
            let words = |word: String| SteelVal::StringV(word.into());
            Ok(symbols
                .into_iter()
                .map(|symbol| {
                    vec![
                        words(symbol.name),
                        words(symbol.kind),
                        number(symbol.depth),
                        place(symbol.range.start),
                        place(symbol.range.end),
                        place(symbol.at),
                    ]
                })
                .collect())
        })
    }

    pub(crate) fn syntax_folds(self) -> Result<Option<Vec<Vec<usize>>>, String> {
        self.syntax(|tree, text, read| {
            let folds = fold_lines(text, &tree.folds(read)?);
            Ok(folds
                .into_iter()
                .map(|(under, last)| vec![under, last])
                .collect())
        })
    }

    pub(crate) fn indent_folds(self) -> Result<Vec<Vec<usize>>, String> {
        self.with(|run| {
            let folds = indent_folds(&run.call.snapshot.text);
            Ok(folds
                .into_iter()
                .map(|(under, last)| vec![under, last])
                .collect())
        })
    }

    pub(crate) fn folds(self) -> Result<Vec<Vec<usize>>, String> {
        self.with(|run| {
            let folds = run.call.folds.iter();
            Ok(folds.map(|&(under, last)| vec![under, last]).collect())
        })
    }

    pub(crate) fn made_folds(self) -> Result<Vec<Vec<usize>>, String> {
        self.with(|run| {
            let folds = run.call.made_folds.iter();
            Ok(folds.map(|&(under, last)| vec![under, last]).collect())
        })
    }

    pub(crate) fn set_folds(self, folds: Vec<Vec<isize>>) -> Result<(), String> {
        self.act(Action::Fold(folds_in(&folds)?))
    }

    pub(crate) fn make_folds(self, folds: Vec<Vec<isize>>) -> Result<(), String> {
        self.act(Action::MakeFolds(folds_in(&folds)?))
    }

    pub(crate) fn forget_folds(self, folds: Vec<Vec<isize>>) -> Result<(), String> {
        self.act(Action::ForgetFolds(folds_in(&folds)?))
    }

    pub(crate) fn syntax_captures(self, name: String) -> Result<Option<Vec<Vec<usize>>>, String> {
        self.syntax(|tree, text, read| {
            let found = tree.captures(&name, read)?;
            Ok(found.into_iter().map(|range| ends(text, range)).collect())
        })
    }

    pub(crate) fn syntax_object(
        self,
        name: String,
        inner: bool,
        start: isize,
        end: isize,
    ) -> Result<Option<Vec<usize>>, String> {
        let selection = self.with(|run| Ok(position_in(run, start)?..position_in(run, end)?))?;
        let found = self.syntax(|tree, text, read| {
            let found = tree.object(&name, inner, selection, read)?;
            Ok(found.map(|range| ends(text, range)))
        })?;
        Ok(found.flatten())
    }

    pub(crate) fn syntax_enclosing(
        self,
        start: isize,
        end: isize,
    ) -> Result<Option<Vec<usize>>, String> {
        let selection = self.with(|run| Ok(position_in(run, start)?..position_in(run, end)?))?;
        let found = self
            .syntax(|tree, text, _| Ok(tree.enclosing(selection).map(|range| ends(text, range))))?;
        Ok(found.flatten())
    }

    pub(crate) fn syntax_indentation(
        self,
        first: isize,
        last: isize,
        unit: String,
    ) -> Result<Option<Vec<Vec<SteelVal>>>, String> {
        let (first, last) = (unsigned(first)?, unsigned(last)?);
        let found = self.syntax(|tree, text, _| reindented(tree, text, first, last, &unit))?;
        let place = |at: usize| SteelVal::IntV(isize::try_from(at).unwrap_or(isize::MAX));
        Ok(found.flatten().map(|changes| {
            let each = changes.into_iter().map(|(range, new)| {
                vec![
                    place(range.start),
                    place(range.end),
                    SteelVal::StringV(new.into()),
                ]
            });
            each.collect()
        }))
    }

    pub(crate) fn syntax_capture_names(self) -> Result<Option<Vec<String>>, String> {
        self.syntax(|tree, _, _| Ok(tree.capture_names()))
    }

    pub(crate) fn syntax_object_names(self) -> Result<Option<Vec<String>>, String> {
        self.syntax(|tree, _, _| Ok(tree.object_names()))
    }

    pub(crate) fn selections(self) -> Result<Vec<Vec<usize>>, String> {
        self.with(|run| {
            let ranges = run.chosen.ranges().iter();
            Ok(ranges.map(|r| vec![r.anchor, r.head]).collect())
        })
    }

    pub(crate) fn primary_selection(self) -> Result<usize, String> {
        self.with(|run| Ok(run.chosen.primary_index()))
    }

    pub(crate) fn next_grapheme(self, position: isize) -> Result<usize, String> {
        self.with(|run| {
            let at = position_in(run, position)?;
            Ok(run.call.snapshot.text.next_grapheme_boundary(at))
        })
    }

    pub(crate) fn previous_grapheme(self, position: isize) -> Result<usize, String> {
        self.with(|run| {
            let at = position_in(run, position)?;
            Ok(run.call.snapshot.text.prev_grapheme_boundary(at))
        })
    }

    pub(crate) fn line_count(self) -> Result<usize, String> {
        self.with(|run| Ok(run.call.snapshot.text.line_count()))
    }

    pub(crate) fn line_at(self, position: isize) -> Result<usize, String> {
        self.with(|run| {
            let at = position_in(run, position)?;
            Ok(run.call.snapshot.text.line_of(at))
        })
    }

    pub(crate) fn line_start(self, line: isize) -> Result<usize, String> {
        self.with(|run| Ok(line_range(run, line)?.start))
    }

    pub(crate) fn line_end(self, line: isize) -> Result<usize, String> {
        self.with(|run| Ok(line_range(run, line)?.end))
    }

    pub(crate) fn replace(self, start: isize, end: isize, text: String) -> Result<(), String> {
        self.with(|run| {
            let range = range(run, start, end)?;
            run.edits.push(Edit::new(range, text));
            Ok(())
        })
    }

    pub(crate) fn select(self, ranges: Vec<Vec<isize>>, primary: isize) -> Result<(), String> {
        self.with(|run| {
            let ranges = ranges
                .iter()
                .map(|ends| match ends[..] {
                    [anchor, head] => Ok(SelectionRange::new(unsigned(anchor)?, unsigned(head)?)),
                    _ => Err("a selection is a list of an anchor and a head".to_owned()),
                })
                .collect::<Result<Vec<_>, String>>()?;
            // Whether the positions fit is known only once the edits are all made.
            let selection = Selection::new(ranges, unsigned(primary)?)
                .ok_or("the primary selection must be one of those given")?;
            run.selection = Some(selection);
            Ok(())
        })
    }

    pub(crate) fn mark(self) -> Result<Option<Vec<usize>>, String> {
        self.with(|run| {
            let mark = run.marked.as_ref();
            Ok(mark.map(|mark| mark.ranges().iter().map(|range| range.head).collect()))
        })
    }

    pub(crate) fn set_mark(self, positions: Vec<isize>) -> Result<(), String> {
        self.with(|run| {
            run.mark = Some(cursors_at(positions)?);
            Ok(())
        })
    }

    /// Like `set_mark`, keeping the marks replaced to go back to.
    pub(crate) fn push_mark(self, positions: Vec<isize>) -> Result<(), String> {
        self.with(|run| {
            run.mark = Some(cursors_at(positions)?);
            run.push_mark = true;
            Ok(())
        })
    }

    pub(crate) fn pop_mark(self) -> Result<(), String> {
        self.act(Action::PopMark)
    }

    pub(crate) fn prefix_argument(self) -> Result<Option<isize>, String> {
        self.with(|run| {
            let value = run.call.argument.map(Argument::value);
            Ok(value.map(|value| isize::try_from(value).expect("an argument is small")))
        })
    }

    pub(crate) fn plain_prefix_argument(self) -> Result<bool, String> {
        self.with(|run| Ok(run.call.argument.is_some_and(Argument::is_bare)))
    }

    pub(crate) fn window_lines(self) -> Result<usize, String> {
        self.with(|run| Ok(run.call.rows))
    }

    pub(crate) fn show_cursor_at(self, row: isize) -> Result<(), String> {
        let row = unsigned(row)?;
        self.act(Action::ShowCursorAt(row))
    }

    pub(crate) fn last_recenter(self) -> Result<Option<usize>, String> {
        self.with(|run| {
            Ok(match run.call.previous {
                Some(Previous::Recenter(step)) => Some(usize::from(step)),
                _ => None,
            })
        })
    }

    pub(crate) fn recentered(self, step: isize) -> Result<(), String> {
        let step = unsigned(step)?;
        let step = u8::try_from(step).map_err(|_| "there are not that many steps")?;
        self.act(Action::Recentered(step))
    }

    pub(crate) fn mark_active(self) -> Result<bool, String> {
        self.with(|run| Ok(run.call.mark_active))
    }

    pub(crate) fn set_mark_active(self, active: bool) -> Result<(), String> {
        self.with(|run| {
            run.mark_active = Some(active);
            Ok(())
        })
    }

    pub(crate) fn kill(self, pieces: Vec<String>, join: String) -> Result<(), String> {
        let join = match join.as_str() {
            "new" => Join::New,
            "after" => Join::After,
            "before" => Join::Before,
            _ => return Err(format!("text joins as new, after or before, not {join}")),
        };
        self.act(Action::Kill { pieces, join })
    }

    pub(crate) fn copy(self, pieces: Vec<String>) -> Result<(), String> {
        self.act(Action::Copy(pieces))
    }

    pub(crate) fn kill_ring_length(self) -> Result<usize, String> {
        self.with(|run| Ok(run.call.kills.len()))
    }

    pub(crate) fn kill_ring_ref(self, back: isize) -> Result<Option<Vec<String>>, String> {
        self.with(|run| {
            let Some(kill) = run.call.kills.get(unsigned(back)?) else {
                return Ok(None);
            };
            let cursors = run.chosen.ranges().len();
            let stored = |piece: &str| {
                // A prompt's input is one line, however the text gets there.
                if run.call.prompt.is_some() {
                    piece.replace("\r\n", " ").replace(['\r', '\n'], " ")
                } else {
                    as_stored(piece, run.call.format)
                }
            };
            Ok(Some(match run.nth {
                Some((nth, of)) if kill.len() == of => vec![stored(&kill[nth])],
                None if kill.len() == cursors => kill.iter().map(|piece| stored(piece)).collect(),
                _ => vec![stored(&joined_pieces(kill)); cursors],
            }))
        })
    }

    pub(crate) fn last_kill(self) -> Result<bool, String> {
        self.with(|run| Ok(run.call.previous == Some(Previous::Kill)))
    }

    pub(crate) fn last_yank(self) -> Result<Option<usize>, String> {
        self.with(|run| {
            Ok(match run.call.previous {
                Some(Previous::Yank(back)) => Some(back),
                _ => None,
            })
        })
    }

    pub(crate) fn yanked(self, back: isize) -> Result<(), String> {
        let back = unsigned(back)?;
        self.act(Action::Yanked(back))
    }

    pub(crate) fn next_word(self, position: isize) -> Result<usize, String> {
        self.with(|run| {
            let at = position_in(run, position)?;
            Ok(run.call.snapshot.text.next_word_end(at))
        })
    }

    pub(crate) fn previous_word(self, position: isize) -> Result<usize, String> {
        self.with(|run| {
            let at = position_in(run, position)?;
            Ok(run.call.snapshot.text.prev_word_start(at))
        })
    }

    pub(crate) fn word_boundary(
        self,
        position: isize,
        motion: String,
        big: bool,
    ) -> Result<usize, String> {
        let motion = match motion.as_str() {
            "next" => WordMotion::Next,
            "previous" => WordMotion::Previous,
            "end" => WordMotion::End,
            "previous-end" => WordMotion::PreviousEnd,
            _ => {
                return Err(format!(
                    "{motion} is not next, previous, end or previous-end"
                ));
            }
        };
        self.with(|run| {
            let at = position_in(run, position)?;
            Ok(word_motion(&run.call.snapshot.text, at, motion, big))
        })
    }

    pub(crate) fn enclosing_pair(
        self,
        position: isize,
        open: String,
        close: String,
    ) -> Result<Option<Vec<usize>>, String> {
        let bracket = |one: &str| match one.as_bytes() {
            &[byte] if byte.is_ascii_punctuation() => Ok(byte),
            _ => Err(format!("{one} is not one bracket")),
        };
        let (open, close) = (bracket(&open)?, bracket(&close)?);
        self.with(|run| {
            let at = position_in(run, position)?;
            let found = enclosing_pair(&run.call.snapshot.text, at, open, close);
            Ok(found.map(|pair| vec![pair.start, pair.end]))
        })
    }

    pub(crate) fn enclosing_tag(
        self,
        position: isize,
        inner: bool,
    ) -> Result<Option<Vec<usize>>, String> {
        self.with(|run| {
            let at = position_in(run, position)?;
            let found = enclosing_tag(&run.call.snapshot.text, at, inner);
            Ok(found.map(|inside| vec![inside.start, inside.end]))
        })
    }

    pub(crate) fn wrapped_rows(
        self,
        line: isize,
        columns: isize,
        tab: isize,
    ) -> Result<Vec<usize>, String> {
        let (line, columns, tab) = (unsigned(line)?, unsigned(columns)?, unsigned(tab)?);
        self.with(|run| {
            let text = &run.call.snapshot.text;
            if line > text.line_of(text.len()) {
                return Err(format!("there is no line {line}"));
            }
            let range = text.line_range(line);
            let mut rows = vec![range.start];
            // As in a window, a very long line is not wrapped.
            if range.len() <= WRAPPED_BYTES {
                let held = text.slice(range.clone()).unwrap_or_default();
                let spans = run.call.spans.get(&line).map_or(&[][..], Vec::as_slice);
                let tab = tab.clamp(1, 16);
                let lead = run
                    .call
                    .keep
                    .as_deref()
                    .map_or(0, |comment| prefix(&held, tab, comment, columns));
                let after = breaks_indented(&held, columns, tab, spans, lead);
                rows.extend(after.into_iter().map(|byte| range.start + byte));
            }
            Ok(rows)
        })
    }

    pub(crate) fn wrapped_lead(
        self,
        line: isize,
        columns: isize,
        tab: isize,
    ) -> Result<usize, String> {
        let (line, columns, tab) = (unsigned(line)?, unsigned(columns)?, unsigned(tab)?);
        self.with(|run| {
            let text = &run.call.snapshot.text;
            if line > text.line_of(text.len()) {
                return Err(format!("there is no line {line}"));
            }
            let range = text.line_range(line);
            let held = text.slice(range.clone()).unwrap_or_default();
            let kept = run
                .call
                .keep
                .as_deref()
                .filter(|_| range.len() <= WRAPPED_BYTES);
            Ok(kept.map_or(0, |comment| {
                prefix(&held, tab.clamp(1, 16), comment, columns)
            }))
        })
    }

    pub(crate) fn key_count(self) -> Result<usize, String> {
        self.with(|run| Ok(usize::try_from(run.call.keys.count).unwrap_or(usize::MAX)))
    }

    /// The keys typed after so many, if as many are still kept.
    pub(crate) fn keys_since(self, count: isize) -> Result<Option<String>, String> {
        let count = unsigned(count)? as u64;
        self.with(|run| {
            let log = &run.call.keys;
            let wanted = log.count.saturating_sub(count);
            let wanted = usize::try_from(wanted).unwrap_or(usize::MAX);
            Ok(log.recent.len().checked_sub(wanted).map(|from| {
                let keys = log.recent.iter().skip(from).map(Key::to_string);
                keys.collect::<Vec<_>>().join(" ")
            }))
        })
    }

    /// The keys of the latest commands and what they ran, a line each, the latest last.
    pub(crate) fn recent_keys(self) -> Result<String, String> {
        self.with(|run| {
            let lines = run.call.keys.lossage.iter();
            Ok(lines
                .map(|line| vyne_core::KeyLog::line(line) + "\n")
                .collect())
        })
    }

    pub(crate) fn replaying_keys(self) -> Result<bool, String> {
        self.with(|run| Ok(run.call.keys.replaying))
    }

    pub(crate) fn feed_keys(self, keys: String) -> Result<(), String> {
        if keys.trim().is_empty() {
            return Ok(());
        }
        let keys = Key::sequence(&keys).map_err(|error| error.to_string())?;
        self.act(Action::FeedKeys(keys))
    }

    pub(crate) fn run_after_keys(self, command: String) -> Result<(), String> {
        self.act(Action::AfterKeys(command))
    }

    pub(crate) fn offer_key(self, key: String, command: String) -> Result<(), String> {
        let keys = Key::sequence(&key).map_err(|error| error.to_string())?;
        let [key] = keys[..] else {
            return Err(format!("{key} is not one key"));
        };
        self.act(Action::OfferKey(key, command))
    }

    pub(crate) fn join_undo(self, on: bool) -> Result<(), String> {
        self.act(Action::JoinUndo(on))
    }

    pub(crate) fn buffer_major_mode(self, id: isize) -> Result<Option<String>, String> {
        let id = unsigned(id)?;
        self.with(|run| Ok(listed(run, id).and_then(|(_, state)| state.major.clone())))
    }

    pub(crate) fn set_minor_mode_of(self, id: isize, name: String, on: bool) -> Result<(), String> {
        let buffer = BufferId(unsigned(id)? as u64);
        self.act(Action::SetMinorModeOf { buffer, name, on })
    }

    pub(crate) fn set_state_of(
        self,
        id: isize,
        read_only: bool,
        major: String,
    ) -> Result<(), String> {
        let buffer = BufferId(unsigned(id)? as u64);
        self.act(Action::SetStateOf {
            buffer,
            read_only: Some(read_only),
            major: Some(major),
        })
    }

    pub(crate) fn text_size(self, text: String) -> Result<usize, String> {
        self.with(|_| Ok(text.len()))
    }

    pub(crate) fn capitalized(self, text: String) -> Result<String, String> {
        self.with(|_| Ok(capitalize(&text)))
    }

    pub(crate) fn message(self, text: String) -> Result<(), String> {
        self.with(|run| {
            run.messages.push(text);
            Ok(())
        })
    }

    fn act(&self, action: Action) -> Result<(), String> {
        self.with(|run| {
            run.actions.push(action);
            Ok(())
        })
    }

    pub(crate) fn save(self) -> Result<(), String> {
        self.act(Action::Save)
    }

    pub(crate) fn save_anyway(self) -> Result<(), String> {
        self.act(Action::Overwrite)
    }

    pub(crate) fn undo(self) -> Result<(), String> {
        self.act(Action::Undo)
    }

    pub(crate) fn redo(self) -> Result<(), String> {
        self.act(Action::Redo)
    }

    /// Goes to a state of the text: a state's number, so many states on or back, or so many
    /// seconds.
    pub(crate) fn undo_to(self, how: String, amount: isize) -> Result<(), String> {
        let target = match how.as_str() {
            "state" => UndoTarget::State(unsigned(amount)? as u64),
            "steps" => UndoTarget::Steps(amount as i64),
            "seconds" => UndoTarget::Seconds(amount as i64),
            _ => return Err(format!("{how} is not \"state\", \"steps\" or \"seconds\"")),
        };
        self.act(Action::UndoTo(target))
    }

    pub(crate) fn undo_states(self, id: isize, then: String) -> Result<(), String> {
        self.act_on(id, |buffer| {
            Action::Project(ProjectAction::UndoStates { buffer, then })
        })
    }

    pub(crate) fn undo_text(self, id: isize, state: isize, then: String) -> Result<(), String> {
        let state = unsigned(state)? as u64;
        self.act_on(id, |buffer| {
            Action::Project(ProjectAction::UndoText {
                buffer,
                state,
                then,
            })
        })
    }

    pub(crate) fn recover(self) -> Result<(), String> {
        self.act(Action::Recover)
    }

    pub(crate) fn revert(self) -> Result<(), String> {
        self.act(Action::Revert)
    }

    pub(crate) fn revert_buffer_by_id(self, id: isize) -> Result<(), String> {
        self.act_on(id, Action::RevertBuffer)
    }

    pub(crate) fn discard_recovery(self) -> Result<(), String> {
        self.act(Action::DiscardRecovery)
    }

    pub(crate) fn prompt_answer(self) -> Result<Option<String>, String> {
        self.with(|run| Ok(run.call.answer.clone()))
    }

    pub(crate) fn prompt_command(self) -> Result<Option<String>, String> {
        self.with(|run| {
            let prompt = run.call.prompt.as_ref();
            Ok(prompt.map(|prompt| prompt.command().to_owned()))
        })
    }

    pub(crate) fn prompt_for_file(self) -> Result<bool, String> {
        self.with(|run| Ok(run.call.prompt.as_ref().is_some_and(PromptSnapshot::files)))
    }

    pub(crate) fn prompt_candidates(self) -> Result<Option<Vec<String>>, String> {
        self.with(|run| {
            let prompt = run.call.prompt.as_ref();
            Ok(prompt.map(|prompt| prompt.answers().collect()))
        })
    }

    pub(crate) fn prompt_selected(self) -> Result<Option<usize>, String> {
        self.with(|run| Ok(run.call.prompt.as_ref().and_then(PromptSnapshot::selected)))
    }

    pub(crate) fn select_candidate(self, place: isize) -> Result<(), String> {
        let place = unsigned(place)?;
        self.with(|run| {
            let prompt = open_prompt(run)?;
            let Some(choice) = prompt.choice(place) else {
                let matches = prompt.matches();
                return Err(format!("there is no candidate {place} among {matches}"));
            };
            run.actions.push(Action::SelectCandidate(choice));
            Ok(())
        })
    }

    pub(crate) fn accept_candidate(self) -> Result<(), String> {
        self.accept(false)
    }

    pub(crate) fn accept_input(self) -> Result<(), String> {
        self.accept(true)
    }

    pub(crate) fn session(self) -> Result<isize, String> {
        self.with(|run| {
            let session = isize::try_from(run.call.session.0);
            session.map_err(|error| error.to_string())
        })
    }

    pub(crate) fn close_prompt(self) -> Result<(), String> {
        self.with(|run| {
            open_prompt(run)?;
            run.actions.push(Action::ClosePrompt);
            Ok(())
        })
    }

    pub(crate) fn matching_style(self) -> Result<Option<String>, String> {
        self.with(|run| {
            let prompt = run.call.prompt.as_ref();
            Ok(prompt.map(|prompt| prompt.style().to_owned()))
        })
    }

    pub(crate) fn history_order(self) -> Result<bool, String> {
        self.with(|run| {
            let prompt = run.call.prompt.as_ref();
            Ok(prompt.is_some_and(PromptSnapshot::recent))
        })
    }

    pub(crate) fn remember(self, name: String, answer: String) -> Result<(), String> {
        self.act(Action::Remember { name, answer })
    }

    pub(crate) fn save_defaults(self, menu: String, values: Vec<String>) -> Result<(), String> {
        self.act(Action::SaveDefaults { menu, values })
    }

    pub(crate) fn forget_history(self) -> Result<(), String> {
        self.act(Action::ForgetHistory)
    }

    pub(crate) fn preview_themes(self) -> Result<(), String> {
        self.act(Action::PreviewThemes)
    }

    pub(crate) fn count_prompt_matches(self, forward: bool) -> Result<(), String> {
        self.act(Action::CountMatches(forward))
    }

    pub(crate) fn accept_any_input(self) -> Result<(), String> {
        self.act(Action::AcceptAnyInput)
    }

    pub(crate) fn suggest_only(self) -> Result<(), String> {
        self.act(Action::SuggestOnly)
    }

    pub(crate) fn set_history_order(self, recent: bool) -> Result<(), String> {
        self.act(Action::SetHistoryOrder(recent))
    }

    /// `own` says that a script has defined a style of the name.
    pub(crate) fn set_matching_style(self, name: String, own: bool) -> Result<(), String> {
        if Matching::named(&name).is_none() && !own {
            let names = Matching::ALL.map(Matching::name).join(", ");
            return Err(format!(
                "input is matched by {names} or a style you define, not {name}"
            ));
        }
        self.act(Action::SetMatching(MatchStyle::named(&name)))
    }

    fn accept(&self, input: bool) -> Result<(), String> {
        self.with(|run| {
            open_prompt(run)?;
            run.actions.push(Action::Accept { input });
            Ok(())
        })
    }

    pub(crate) fn prompt(
        self,
        label: String,
        command: String,
        listed: Vec<Vec<String>>,
    ) -> Result<(), String> {
        let candidates = Candidates::Listed(candidates(listed)?);
        self.act(Action::Prompt(Box::new(PromptRequest {
            label,
            command,
            initial: String::new(),
            candidates,
        })))
    }

    pub(crate) fn prompt_source(
        self,
        label: String,
        command: String,
        source: isize,
    ) -> Result<(), String> {
        let source = u64::try_from(source).map_err(|_| "no such source")?;
        self.act(Action::Prompt(Box::new(PromptRequest {
            label,
            command,
            initial: String::new(),
            candidates: Candidates::Source(source),
        })))
    }

    pub(crate) fn prompt_file(
        self,
        label: String,
        command: String,
        initial: String,
    ) -> Result<(), String> {
        self.act(Action::Prompt(Box::new(PromptRequest {
            label,
            command,
            initial,
            candidates: Candidates::Files,
        })))
    }

    pub(crate) fn prompt_text(
        self,
        label: String,
        command: String,
        initial: String,
    ) -> Result<(), String> {
        self.act(Action::Prompt(Box::new(PromptRequest {
            label,
            command,
            initial,
            candidates: Candidates::Text,
        })))
    }

    pub(crate) fn prompt_secret(self, label: String, command: String) -> Result<(), String> {
        self.act(Action::Prompt(Box::new(PromptRequest {
            label,
            command,
            initial: String::new(),
            candidates: Candidates::Secret,
        })))
    }

    pub(crate) fn write_file(self, path: String, ask: String) -> Result<(), String> {
        self.write_to(path, Some(ask))
    }

    pub(crate) fn write_file_anyway(self, path: String) -> Result<(), String> {
        self.write_to(path, None)
    }

    fn write_to(&self, path: String, ask: Option<String>) -> Result<(), String> {
        absolute(&path)?;
        self.act(Action::WriteTo { path, ask })
    }

    pub(crate) fn open_file(self, path: String) -> Result<(), String> {
        absolute(&path)?;
        self.act(Action::Open(path))
    }

    pub(crate) fn open_file_beside(self, path: String) -> Result<(), String> {
        absolute(&path)?;
        self.act(Action::OpenBeside(path))
    }

    pub(crate) fn show_at_line(self, line: usize) -> Result<(), String> {
        self.act(Action::ShowAtLine(line))
    }

    pub(crate) fn show_at_place(self, line: usize, column: usize) -> Result<(), String> {
        self.show_bookmark(line, column, String::new())
    }

    pub(crate) fn show_bookmark(
        self,
        line: usize,
        column: usize,
        around: String,
    ) -> Result<(), String> {
        self.act(Action::ShowAtPlace {
            line,
            column,
            around,
        })
    }

    /// What is kept of the text about the line of a position, to know it by again.
    pub(crate) fn bookmark_context(self, position: isize) -> Result<String, String> {
        self.with(|run| {
            let at = position_in(run, position)?;
            let text = &run.call.snapshot.text;
            let around = text_around(text, text.line_of(at));
            // A NUL would part the file it is kept in.
            Ok(if around.contains('\0') {
                String::new()
            } else {
                around
            })
        })
    }

    /// The line, from one, that a place kept on a line, from one, is on now.
    pub(crate) fn bookmark_line(self, line: usize, around: String) -> Result<usize, String> {
        self.with(|run| {
            let text = &run.call.snapshot.text;
            let line = line.saturating_sub(1).min(text.line_count() - 1);
            Ok(line_found(text, line, &around) + 1)
        })
    }

    pub(crate) fn run_command(self, name: String) -> Result<(), String> {
        self.act(Action::Run(name))
    }

    pub(crate) fn evaluate(self, code: String) -> Result<(), String> {
        self.act(Action::Evaluate(code))
    }

    pub(crate) fn command_keys(self, name: String) -> Result<Vec<String>, String> {
        self.with(|run| {
            let found = run.call.commands.iter().find(|c| c.name == name);
            Ok(found.map(|c| c.keys.clone()).unwrap_or_default())
        })
    }

    pub(crate) fn command_category(self, name: String) -> Result<Option<String>, String> {
        self.with(|run| {
            let found = run.call.commands.iter().find(|c| c.name == name);
            Ok(found.map(|c| c.category.clone()))
        })
    }

    pub(crate) fn commands(self) -> Result<Vec<Vec<String>>, String> {
        self.with(|run| {
            let commands = run.call.commands.iter();
            Ok(commands
                .map(|command| vec![command.name.clone(), command.description.clone()])
                .collect())
        })
    }

    /// What is told of any command: its description, category, example, whether
    /// users are offered it, and its keys, joined.
    pub(crate) fn command_documentation(self, name: String) -> Result<Option<Vec<String>>, String> {
        self.with(|run| {
            let among = |commands: &[Offered], offered: &str| {
                let command = commands.iter().find(|c| c.name == name)?;
                Some(vec![
                    command.description.clone(),
                    command.category.clone(),
                    command.example.clone(),
                    offered.to_owned(),
                    command.keys.join(", "),
                ])
            };
            let found = among(&run.call.commands, "yes");
            Ok(found.or_else(|| among(&run.call.others, "no")))
        })
    }

    pub(crate) fn command_names(self) -> Result<Vec<String>, String> {
        self.with(|run| {
            let all = run.call.commands.iter().chain(&run.call.others);
            Ok(all.map(|command| command.name.clone()).collect())
        })
    }

    pub(crate) fn key_bindings(self) -> Result<Vec<Vec<String>>, String> {
        self.with(|run| {
            let all = run.call.commands.iter().chain(&run.call.others);
            Ok(all
                .flat_map(|command| {
                    let keys = command.keys.iter();
                    keys.map(|keys| vec![keys.clone(), command.name.clone()])
                })
                .collect())
        })
    }

    pub(crate) fn keymap_bindings(self, name: String) -> Result<Vec<Vec<String>>, String> {
        self.with(|run| {
            let keymap = run.call.keymaps.get(&name);
            let bindings = keymap.into_iter().flat_map(Keymap::bindings);
            Ok(bindings
                .map(|(keys, command)| {
                    let keys: Vec<String> = keys.iter().map(Key::to_string).collect();
                    vec![keys.join(" "), command.to_owned()]
                })
                .collect())
        })
    }

    pub(crate) fn set_text(self, name: String, text: String) -> Result<(), String> {
        self.act(Action::SetText {
            name,
            text,
            links: Vec::new(),
            follows: Vec::new(),
            faces: Vec::new(),
            keep_lines: false,
            line: None,
        })
    }

    pub(crate) fn refresh_text(self, name: String, text: String) -> Result<(), String> {
        self.act(Action::SetText {
            name,
            text,
            links: Vec::new(),
            follows: Vec::new(),
            faces: Vec::new(),
            keep_lines: true,
            line: None,
        })
    }

    pub(crate) fn refresh_text_at(
        self,
        name: String,
        text: String,
        line: usize,
    ) -> Result<(), String> {
        self.act(Action::SetText {
            name,
            text,
            links: Vec::new(),
            follows: Vec::new(),
            faces: Vec::new(),
            keep_lines: true,
            line: Some(line),
        })
    }

    /// As `refresh_text_at`, with faces: `specs` is a line number and its faces in turn.
    pub(crate) fn refresh_text_faced_at(
        self,
        name: String,
        text: String,
        line: usize,
        specs: Vec<String>,
    ) -> Result<(), String> {
        let faces = crate::vcs::faces_of_specs(&text, &specs)?;
        self.act(Action::SetText {
            name,
            text,
            links: Vec::new(),
            follows: Vec::new(),
            faces,
            keep_lines: true,
            line: Some(line),
        })
    }

    pub(crate) fn inhibit_read_only(self) -> Result<(), String> {
        self.with(|run| {
            run.edit_read_only = true;
            Ok(())
        })
    }

    pub(crate) fn watch(self, name: String, paths: Vec<String>) -> Result<(), String> {
        if paths.iter().any(|path| !path.starts_with('/')) {
            return Err("watched directories are given by their full paths".to_owned());
        }
        self.act(Action::Watch { name, paths })
    }

    pub(crate) fn select_tab(self, by: isize) -> Result<(), String> {
        self.act(Action::Tab(TabAction::Step(by)))
    }

    pub(crate) fn move_tab(self, by: isize) -> Result<(), String> {
        self.act(Action::Tab(TabAction::Move(by)))
    }

    pub(crate) fn close_tab(self) -> Result<(), String> {
        self.act(Action::Tab(TabAction::Close))
    }

    pub(crate) fn tab_to_other_window(self) -> Result<(), String> {
        self.act(Action::Tab(TabAction::ToOtherWindow))
    }

    pub(crate) fn keep_tab(self) -> Result<(), String> {
        self.act(Action::Tab(TabAction::Keep))
    }

    pub(crate) fn preview_tab(self) -> Result<(), String> {
        self.act(Action::Preview)
    }

    pub(crate) fn diagnostics(self) -> Result<Vec<Vec<SteelVal>>, String> {
        self.with(|run| {
            let all = run.call.diagnostics.iter().map(|one| {
                let severity = match one.severity {
                    Severity::Error => "error",
                    Severity::Warning => "warning",
                    Severity::Information => "information",
                    Severity::Hint => "hint",
                };
                let place = |at: usize| SteelVal::IntV(isize::try_from(at).unwrap_or(isize::MAX));
                let text = |text: &str| SteelVal::StringV(text.into());
                vec![
                    place(one.range.start),
                    place(one.range.end),
                    text(severity),
                    text(&one.message),
                    text(&one.source),
                    text(&one.code),
                ]
            });
            Ok(all.collect())
        })
    }

    pub(crate) fn code_lenses(self) -> Result<Vec<Vec<SteelVal>>, String> {
        self.with(|run| {
            let text = &run.call.snapshot.text;
            let all = run.call.lenses.iter().map(|one| {
                let line = text.line_of(text.floor_char_boundary(one.offset));
                let number = |number| SteelVal::IntV(isize::try_from(number).unwrap_or(isize::MAX));
                vec![
                    number(line as u64),
                    SteelVal::StringV(one.title.as_str().into()),
                    number(one.key),
                ]
            });
            Ok(all.collect())
        })
    }

    pub(crate) fn ask_waiting_question(self) -> Result<(), String> {
        self.act(Action::AskWaiting)
    }

    pub(crate) fn answer_language_server(self, token: usize, title: String) -> Result<(), String> {
        let token = token as u64;
        self.act(Action::AnswerServer { token, title })
    }

    pub(crate) fn run_code_lens(self, key: usize) -> Result<(), String> {
        let key = key as u64;
        self.act(Action::RunLens { key })
    }

    pub(crate) fn rename_symbol(self, name: String) -> Result<(), String> {
        if name.is_empty() {
            return Err("a name cannot be empty".to_owned());
        }
        self.act(Action::Rename { name })
    }

    pub(crate) fn format_with_server(self) -> Result<(), String> {
        self.act(Action::Format { save: false })
    }

    pub(crate) fn format_with_server_and_save(self) -> Result<(), String> {
        self.act(Action::Format { save: true })
    }

    pub(crate) fn run_code_action(self, key: usize) -> Result<(), String> {
        let key = key as u64;
        self.act(Action::RunAction { key })
    }

    pub(crate) fn follow_link(self) -> Result<(), String> {
        self.act(Action::FollowLink)
    }

    pub(crate) fn show_signature(self) -> Result<(), String> {
        self.act(Action::ShowSignature)
    }

    pub(crate) fn show_markdown_at_cursor(self, markdown: String) -> Result<(), String> {
        self.act(Action::ShowAtCursor(markdown))
    }

    pub(crate) fn start_process(
        self,
        buffer: String,
        command: Vec<String>,
        directory: String,
        then: String,
        follow: bool,
    ) -> Result<(), String> {
        self.run_program(Program {
            buffer,
            command,
            directory: PathBuf::from(directory),
            then,
            follow,
            input: false,
            terminal: false,
        })
    }

    pub(crate) fn start_process_with_input(
        self,
        buffer: String,
        command: Vec<String>,
        directory: String,
        then: String,
        follow: bool,
    ) -> Result<(), String> {
        self.run_program(Program {
            buffer,
            command,
            directory: PathBuf::from(directory),
            then,
            follow,
            input: true,
            terminal: false,
        })
    }

    pub(crate) fn start_terminal(
        self,
        buffer: String,
        command: Vec<String>,
        directory: String,
        then: String,
    ) -> Result<(), String> {
        self.run_program(Program {
            buffer,
            command,
            directory: PathBuf::from(directory),
            then,
            follow: false,
            input: true,
            terminal: true,
        })
    }

    pub(crate) fn send_to_process(
        self,
        buffer: String,
        text: String,
        echo: bool,
    ) -> Result<(), String> {
        let text = Some(text);
        self.act(Action::WriteProcess { buffer, text, echo })
    }

    pub(crate) fn end_process_input(self, buffer: String) -> Result<(), String> {
        let (text, echo) = (None, false);
        self.act(Action::WriteProcess { buffer, text, echo })
    }

    fn run_program(self, program: Program) -> Result<(), String> {
        let Program {
            buffer,
            command,
            directory,
            ..
        } = &program;
        if buffer.is_empty() {
            return Err("a process needs a buffer to write into".to_owned());
        }
        if command.is_empty() {
            return Err("a process needs a program to run".to_owned());
        }
        if !directory.is_absolute() {
            let given = directory.display();
            return Err(format!("{given} is not a full path"));
        }
        self.act(Action::StartProcess(program))
    }

    pub(crate) fn signal_process(self, buffer: String, signal: String) -> Result<(), String> {
        if !SIGNALS.contains(&signal.as_str()) {
            let known = SIGNALS.join(", ");
            return Err(format!("{signal} is not one of the signals {known}"));
        }
        let signal = Some(signal);
        self.act(Action::SignalProcess { buffer, signal })
    }

    pub(crate) fn terminal_prompt(self, buffer: String, forward: bool) -> Result<(), String> {
        self.act(Action::TerminalPrompt { buffer, forward })
    }

    pub(crate) fn kill_process(self, buffer: String) -> Result<(), String> {
        let signal = None;
        self.act(Action::SignalProcess { buffer, signal })
    }

    pub(crate) fn tell_servers_of_files(self, changes: Vec<Vec<String>>) -> Result<(), String> {
        let changes = Self::file_changes(changes)?;
        match changes.is_empty() {
            true => Ok(()),
            false => self.act(Action::FilesChanged(changes)),
        }
    }

    pub(crate) fn ask_servers_before_files(
        self,
        changes: Vec<Vec<String>>,
        command: String,
        data: Vec<String>,
    ) -> Result<(), String> {
        let changes = Self::file_changes(changes)?;
        self.act(Action::FilesChanging {
            changes,
            command,
            data,
        })
    }

    fn file_changes(changes: Vec<Vec<String>>) -> Result<Vec<vyne_core::FileChange>, String> {
        let path = |said: &String| (!said.is_empty()).then(|| PathBuf::from(said));
        let changes = changes.iter().map(|change| match change.as_slice() {
            [was, is] => Ok((path(was), path(is))),
            _ => Err("a change is a list of the path that was and the path that is".to_owned()),
        });
        changes.collect()
    }

    pub(crate) fn project_search(
        self,
        id: isize,
        root: String,
        text: String,
        options: Vec<String>,
        then: String,
    ) -> Result<(), String> {
        let root = PathBuf::from(root);
        if !root.is_absolute() {
            return Err("a project's root is a whole path".to_owned());
        }
        let query = project_query(text, options)?;
        let id = project_number(id)?;
        self.act(Action::Project(ProjectAction::Search {
            id,
            root,
            query,
            then,
        }))
    }

    pub(crate) fn project_replace_plan(
        self,
        id: isize,
        which: Vec<isize>,
        template: String,
        then: String,
    ) -> Result<(), String> {
        let id = project_number(id)?;
        let which = which
            .into_iter()
            .map(|at| usize::try_from(at).map_err(|_| "a match's number is not negative"))
            .collect::<Result<Vec<_>, _>>()?;
        let which = Some(which).filter(|which| !which.is_empty());
        self.act(Action::Project(ProjectAction::Plan {
            id,
            which,
            template,
            then,
        }))
    }

    pub(crate) fn project_replace_apply(self, id: isize, then: String) -> Result<(), String> {
        let id = project_number(id)?;
        self.act(Action::Project(ProjectAction::Apply { id, then }))
    }

    pub(crate) fn project_replace_discard(self, id: isize) -> Result<(), String> {
        let id = project_number(id)?;
        self.act(Action::Project(ProjectAction::Discard { id }))
    }

    pub(crate) fn project_replace_undo(self, id: isize, then: String) -> Result<(), String> {
        let id = project_number(id)?;
        self.act(Action::Project(ProjectAction::Undo { id, then }))
    }

    pub(crate) fn project_lines_apply(
        self,
        id: isize,
        edits: Vec<String>,
        then: String,
    ) -> Result<(), String> {
        let id = project_number(id)?;
        if !edits.len().is_multiple_of(4) {
            return Err("a line's change is its path, line, old text and new text".to_owned());
        }
        let edits = edits
            .chunks(4)
            .map(|one| {
                let line: usize = one[1].parse().map_err(|_| "a line is a number from 1")?;
                Ok(vyne_core::LineEdit {
                    path: PathBuf::from(&one[0]),
                    line: line.checked_sub(1).ok_or("a line is a number from 1")?,
                    expected: one[2].clone(),
                    new: one[3].clone(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        self.act(Action::Project(ProjectAction::Lines { id, edits, then }))
    }

    /// An agent's accepted edit, put in the open buffer of its file as the agent's change.
    pub(crate) fn agent_write(
        self,
        agent: String,
        group: isize,
        path: String,
        text: String,
        then: String,
    ) -> Result<(), String> {
        let path = PathBuf::from(path);
        if !path.is_absolute() {
            return Err("a file's path is a whole path".to_owned());
        }
        let group = agent_group(group)?;
        self.act(Action::Project(ProjectAction::AgentWrite {
            agent,
            group,
            path,
            text,
            then,
        }))
    }

    /// Takes back one turn's writes of an agent, in every buffer.
    pub(crate) fn agent_undo(
        self,
        agent: String,
        group: isize,
        then: String,
    ) -> Result<(), String> {
        let group = agent_group(group)?;
        self.act(Action::Project(ProjectAction::AgentUndo {
            agent,
            group,
            then,
        }))
    }

    /// A formatter's result for the buffer of a number as it was at a version.
    pub(crate) fn apply_formatted(
        self,
        id: isize,
        version: isize,
        text: String,
        save: bool,
        then: String,
    ) -> Result<(), String> {
        self.act(Action::Project(ProjectAction::Reformat {
            buffer: BufferId(unsigned(id)? as u64),
            version: unsigned(version)? as u64,
            text,
            save,
            then,
        }))
    }

    pub(crate) fn linted(
        self,
        id: isize,
        version: isize,
        source: String,
        found: Vec<Vec<String>>,
    ) -> Result<(), String> {
        let found = found
            .into_iter()
            .map(|one| {
                let Ok([line, column, severity, message, code]) = <[String; 5]>::try_from(one)
                else {
                    return Err("a finding is a line, column, severity, message and code");
                };
                Ok(vyne_core::Finding {
                    line: line.parse().map_err(|_| "a line is a number from 1")?,
                    column: column.parse().unwrap_or(1),
                    severity,
                    message,
                    code,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        self.act(Action::Project(ProjectAction::Linted {
            buffer: BufferId(unsigned(id)? as u64),
            version: unsigned(version)? as u64,
            source,
            found,
        }))
    }

    pub(crate) fn all_diagnostics(self, then: String) -> Result<(), String> {
        self.act(Action::Project(ProjectAction::Diagnostics { then }))
    }

    pub(crate) fn project_search_end(self, id: isize) -> Result<(), String> {
        let id = project_number(id)?;
        self.act(Action::Project(ProjectAction::End { id }))
    }

    pub(crate) fn project_reserve(self, id: isize) -> Result<(), String> {
        let id = project_number(id)?;
        self.act(Action::Project(ProjectAction::Reserve { id }))
    }

    pub(crate) fn ask_project_diagnostics(self) -> Result<(), String> {
        self.act(Action::ProjectDiagnostics)
    }

    pub(crate) fn restart_language_servers(self) -> Result<(), String> {
        self.act(Action::RestartServers)
    }

    pub(crate) fn language_server_buffer(self) -> Result<bool, String> {
        self.with(|run| Ok(run.call.served))
    }

    pub(crate) fn buffer_language_servers(self) -> Result<Vec<String>, String> {
        self.with(|run| Ok(run.call.servers.clone()))
    }

    pub(crate) fn language_server_choices(self) -> Result<Vec<String>, String> {
        self.with(|run| Ok(run.call.server_choices.to_vec()))
    }

    pub(crate) fn language_server_table(self) -> Result<Vec<Vec<String>>, String> {
        self.with(|run| Ok(run.call.server_table.to_vec()))
    }

    pub(crate) fn ask_language_server(self, question: String, then: String) -> Result<(), String> {
        let unknown = || format!("no question for a language server is named {question}");
        let query = Query::named(&question).ok_or_else(unknown)?;
        self.act(Action::AskServer { query, then })
    }

    pub(crate) fn workspace_names(self) -> Result<Vec<String>, String> {
        self.with(|run| {
            let spaces = run.call.workspaces.iter();
            Ok(spaces.map(|space| space.name.clone()).collect())
        })
    }

    pub(crate) fn workspace_name(self) -> Result<String, String> {
        self.with(|run| {
            let mut spaces = run.call.workspaces.iter();
            let current = spaces.find(|space| space.current);
            Ok(current.map_or_else(String::new, |space| space.name.clone()))
        })
    }

    pub(crate) fn workspace_directory(self, name: String) -> Result<Option<String>, String> {
        self.with(|run| {
            let mut spaces = run.call.workspaces.iter();
            let found = spaces.find(|space| space.name == name);
            let directory = found.and_then(|space| space.directory.as_ref());
            Ok(directory.map(|directory| directory.to_string_lossy().into_owned()))
        })
    }

    pub(crate) fn workspace_buffers(self, name: String) -> Result<Vec<String>, String> {
        self.with(|run| {
            let mut spaces = run.call.workspaces.iter();
            let found = spaces.find(|space| space.name == name);
            Ok(found.map_or_else(Vec::new, |space| space.buffers.clone()))
        })
    }

    pub(crate) fn new_workspace(self, name: String, directory: String) -> Result<(), String> {
        let given = |text: String| (!text.is_empty()).then_some(text);
        self.act(Action::Workspace(WorkspaceAction::New {
            name: given(name),
            directory: given(directory),
        }))
    }

    pub(crate) fn restore_session(self) -> Result<(), String> {
        self.act(Action::Workspace(WorkspaceAction::RestoreSession))
    }

    pub(crate) fn forget_session(self) -> Result<(), String> {
        self.act(Action::Workspace(WorkspaceAction::ForgetSession))
    }

    pub(crate) fn save_session(self) -> Result<(), String> {
        self.act(Action::Workspace(WorkspaceAction::SaveSession))
    }

    pub(crate) fn session_kept(self) -> Result<bool, String> {
        self.with(|run| Ok(run.call.session_kept))
    }

    pub(crate) fn switch_workspace(self, name: String) -> Result<(), String> {
        self.act(Action::Workspace(WorkspaceAction::Switch(name)))
    }

    pub(crate) fn step_workspace(self, by: isize) -> Result<(), String> {
        self.act(Action::Workspace(WorkspaceAction::Step(by)))
    }

    pub(crate) fn close_workspace(self) -> Result<(), String> {
        self.act(Action::Workspace(WorkspaceAction::Close))
    }

    pub(crate) fn rename_workspace(self, name: String) -> Result<(), String> {
        self.act(Action::Workspace(WorkspaceAction::Rename(name)))
    }

    pub(crate) fn move_workspace(self, by: isize) -> Result<(), String> {
        self.act(Action::Workspace(WorkspaceAction::Move(by)))
    }

    pub(crate) fn move_buffer_to_workspace(self, name: String) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("a workspace needs a name".to_owned());
        }
        self.act(Action::Workspace(WorkspaceAction::Send(name)))
    }

    pub(crate) fn set_segment(self, name: String, said: SteelVal) -> Result<(), String> {
        let spans = crate::ui::spans(&said)?;
        self.act(Action::SetSegment { name, spans })
    }

    /// Each of `keys` is a key and what it does.
    pub(crate) fn set_key_row(self, keys: Vec<Vec<String>>) -> Result<(), String> {
        let pairs = keys
            .into_iter()
            .map(|pair| match <[String; 2]>::try_from(pair) {
                Ok([key, label]) => Ok((key, label)),
                Err(_) => Err("each of the keys is a list of a key and what it does".to_owned()),
            });
        self.act(Action::SetKeyRow(pairs.collect::<Result<_, _>>()?))
    }

    pub(crate) fn ui_failed(self, name: String, why: String) -> Result<(), String> {
        self.act(Action::Ui(UiAction::Failed { name, why }))
    }

    pub(crate) fn ui_open(
        self,
        name: String,
        owner: String,
        component: String,
        state: SteelVal,
        tree: SteelVal,
    ) -> Result<(), String> {
        let (state, tree) = (crate::ui::data(&state)?, crate::ui::tree(&tree)?);
        self.act(Action::Ui(UiAction::Open {
            name,
            owner,
            component,
            state,
            tree,
        }))
    }

    pub(crate) fn ui_update(
        self,
        name: String,
        state: SteelVal,
        tree: SteelVal,
    ) -> Result<(), String> {
        let (state, tree) = (crate::ui::data(&state)?, crate::ui::tree(&tree)?);
        self.act(Action::Ui(UiAction::Update { name, state, tree }))
    }

    /// The key of the row the cursor is on in a model of a surface, or an empty string.
    pub(crate) fn ui_cursor(self, name: String, model: String) -> Result<String, String> {
        self.with(|run| {
            let found = run
                .call
                .cursors
                .iter()
                .find(|(s, m, _)| *s == name && *m == model);
            Ok(found.map(|(_, _, key)| key.clone()).unwrap_or_default())
        })
    }

    pub(crate) fn ui_rows(
        self,
        name: String,
        model: String,
        rows: SteelVal,
        add: bool,
    ) -> Result<(), String> {
        let rows = crate::ui::rows(&rows)?;
        self.act(Action::Ui(UiAction::Rows {
            name,
            model,
            rows,
            add,
        }))
    }

    pub(crate) fn ui_remove_rows(
        self,
        name: String,
        model: String,
        keys: SteelVal,
    ) -> Result<(), String> {
        let keys = crate::ui::keys(&keys)?;
        self.act(Action::Ui(UiAction::RemoveRows { name, model, keys }))
    }

    pub(crate) fn ui_filter(self, name: String, model: String, text: String) -> Result<(), String> {
        self.act(Action::Ui(UiAction::Filter { name, model, text }))
    }

    pub(crate) fn ui_popup(self, name: String, above: bool, back: isize) -> Result<(), String> {
        let back = u32::try_from(back).unwrap_or(0);
        self.act(Action::Ui(UiAction::Popup { name, above, back }))
    }

    pub(crate) fn toggle_follow(self, name: String) -> Result<(), String> {
        self.act(Action::ToggleFollow(name))
    }

    pub(crate) fn toggle_bottom_panel(self, names: Vec<String>) -> Result<(), String> {
        self.act(Action::ToggleBottomPanel(names))
    }

    pub(crate) fn ui_focus(self, name: String, model: String) -> Result<(), String> {
        self.act(Action::Ui(UiAction::Focus { name, model }))
    }

    pub(crate) fn ui_focused_kind(self) -> Result<String, String> {
        self.with(|run| Ok(run.call.focused.clone().unwrap_or_default()))
    }

    pub(crate) fn ui_view(
        self,
        name: String,
        model: String,
        cursor: String,
        open: SteelVal,
    ) -> Result<(), String> {
        let open = crate::ui::keys(&open)?;
        self.act(Action::Ui(UiAction::View {
            name,
            model,
            cursor,
            open,
        }))
    }

    pub(crate) fn ui_sort(
        self,
        name: String,
        model: String,
        column: usize,
        descending: bool,
    ) -> Result<(), String> {
        self.act(Action::Ui(UiAction::Sort {
            name,
            model,
            column,
            descending,
        }))
    }

    /// `seconds` of zero or less ends the timer.
    pub(crate) fn ui_every(
        self,
        name: String,
        seconds: isize,
        event: String,
    ) -> Result<(), String> {
        self.every(name, seconds, event, false)
    }

    /// As [`Self::ui_every`], but firing while no window shows the surface too.
    pub(crate) fn ui_every_hidden(
        self,
        name: String,
        seconds: isize,
        event: String,
    ) -> Result<(), String> {
        self.every(name, seconds, event, true)
    }

    fn every(
        self,
        name: String,
        seconds: isize,
        event: String,
        hidden: bool,
    ) -> Result<(), String> {
        let seconds = u64::try_from(seconds).ok().filter(|&seconds| seconds > 0);
        self.act(Action::Ui(UiAction::Every {
            name,
            seconds,
            event,
            hidden,
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ui_decorate(
        self,
        buffer: String,
        owner: String,
        key: String,
        kind: String,
        line: usize,
        start: usize,
        end: usize,
        text: String,
        face: String,
        command: String,
    ) -> Result<(), String> {
        use vyne_core::decorate::{Decoration, Kind};
        // It is laid out again for every view while a cursor is on it.
        const MAX_HOVER: usize = 4096;
        let kind = match kind.as_str() {
            "gutter" => Kind::Gutter,
            "end" => Kind::End,
            "above" => Kind::Above,
            "margin" => Kind::Margin,
            "below" => Kind::Below,
            "range" if start <= end => Kind::Range { start, end },
            "hover" if text.len() > MAX_HOVER => {
                return Err(format!("hover content is at most {MAX_HOVER} bytes"));
            }
            "hover" if start <= end => Kind::Hover { start, end },
            "range" | "hover" => return Err("a range ends after it starts".to_owned()),
            other => return Err(format!("there is no kind of decoration {other}")),
        };
        let decoration = Decoration {
            owner,
            key,
            line,
            kind,
            text,
            face,
            command,
            anchor: 0,
        };
        self.act(Action::Ui(UiAction::Decorate { buffer, decoration }))
    }

    pub(crate) fn ui_undecorate(
        self,
        buffer: String,
        owner: String,
        key: String,
    ) -> Result<(), String> {
        let key = (!key.is_empty()).then_some(key);
        self.act(Action::Ui(UiAction::Undecorate { buffer, owner, key }))
    }

    pub(crate) fn ui_segment_action(
        self,
        name: String,
        owner: String,
        label: String,
    ) -> Result<(), String> {
        self.act(Action::Ui(UiAction::SegmentAction { name, owner, label }))
    }

    pub(crate) fn ui_forget_owner(self, owner: String) -> Result<(), String> {
        self.act(Action::Ui(UiAction::ForgetOwner { owner }))
    }

    pub(crate) fn ui_close(self, name: String) -> Result<(), String> {
        self.act(Action::Ui(UiAction::Close { name }))
    }

    pub(crate) fn set_read_only(self, on: bool) -> Result<(), String> {
        self.act(Action::SetReadOnly(on))
    }

    /// `links` are lists of a start and an end, in bytes, in order and apart.
    pub(crate) fn set_linked_text(
        self,
        name: String,
        text: String,
        links: Vec<Vec<usize>>,
        follows: Vec<Vec<String>>,
    ) -> Result<(), String> {
        if links.len() != follows.len() {
            return Err("each link needs a target and a command".to_owned());
        }
        let follows = follows
            .into_iter()
            .map(|follow| match <[String; 2]>::try_from(follow) {
                Ok([target, command]) => Ok((target, command)),
                Err(_) => Err("each link needs a target and a command".to_owned()),
            })
            .collect::<Result<_, _>>()?;
        let mut after = 0;
        let links = links
            .into_iter()
            .map(|link| match link[..] {
                [start, end]
                    if after <= start
                        && start < end
                        && text.is_char_boundary(start)
                        && text.is_char_boundary(end) =>
                {
                    after = end;
                    Ok(start..end)
                }
                _ => Err("links are pairs of positions in the text, in order and apart"),
            })
            .collect::<Result<_, _>>()?;
        self.act(Action::SetText {
            name,
            text,
            links,
            follows,
            faces: Vec::new(),
            keep_lines: false,
            line: None,
        })
    }

    pub(crate) fn set_markdown_text(self, name: String, markdown: String) -> Result<(), String> {
        self.markdown_text(name, &markdown, false)
    }

    pub(crate) fn refresh_markdown_text(
        self,
        name: String,
        markdown: String,
    ) -> Result<(), String> {
        self.markdown_text(name, &markdown, true)
    }

    fn markdown_text(self, name: String, markdown: &str, keep_lines: bool) -> Result<(), String> {
        let Rendered { text, faces } = markdown::render(markdown);
        self.act(Action::SetText {
            name,
            text,
            links: Vec::new(),
            follows: Vec::new(),
            faces,
            keep_lines,
            line: None,
        })
    }

    pub(crate) fn set_diff_text(
        self,
        name: String,
        file: String,
        old: String,
        new: String,
        grammar: String,
        context: usize,
    ) -> Result<(), String> {
        let unknown = || format!("no grammar is named {grammar}");
        let language = match grammar.as_str() {
            "" => None,
            named => Some(vyne_syntax::language(named).ok_or_else(unknown)?),
        };
        let Rendered { text, faces } = diff::between(&file, &old, &new, context, language);
        self.act(Action::SetText {
            name,
            text,
            links: Vec::new(),
            follows: Vec::new(),
            faces,
            keep_lines: false,
            line: None,
        })
    }

    /// Fills a buffer with the diffs of the rows `vc-git-diff` gives, one file after another.
    pub(crate) fn set_diff_files(self, name: String, rows: Vec<String>) -> Result<(), String> {
        if !rows.len().is_multiple_of(6) {
            return Err("the rows are six strings each".to_owned());
        }
        let Rendered { text, faces } = crate::vcs::render_rows(&rows);
        self.act(Action::SetText {
            name,
            text,
            links: Vec::new(),
            follows: Vec::new(),
            faces,
            keep_lines: false,
            line: None,
        })
    }

    pub(crate) fn set_diff_files_at(
        self,
        name: String,
        rows: Vec<String>,
        file: usize,
        new_line: usize,
    ) -> Result<(), String> {
        if !rows.len().is_multiple_of(6) {
            return Err("the rows are six strings each".to_owned());
        }
        let (Rendered { text, faces }, starts) = crate::vcs::render_rows_marked(&rows);
        let line = crate::vcs::focus_line(&text, &starts, file, new_line);
        self.act(Action::SetText {
            name,
            text,
            links: Vec::new(),
            follows: Vec::new(),
            faces,
            keep_lines: false,
            line: Some(line),
        })
    }

    pub(crate) fn markdown_line(self, markdown: String) -> Result<Option<String>, String> {
        Ok(markdown::summary(&markdown))
    }

    pub(crate) fn called_name(self) -> Result<Option<String>, String> {
        self.with(|run| Ok(run.call.called.clone()))
    }

    pub(crate) fn show_previous(self) -> Result<(), String> {
        self.act(Action::ShowPrevious)
    }

    pub(crate) fn split_window(self, side: String) -> Result<(), String> {
        let divide = divide(&side)?;
        self.act(Action::Window(WindowAction::Split(divide)))
    }

    pub(crate) fn delete_window(self) -> Result<(), String> {
        self.act(Action::Window(WindowAction::Delete))
    }

    pub(crate) fn delete_other_windows(self) -> Result<(), String> {
        self.act(Action::Window(WindowAction::DeleteOthers))
    }

    pub(crate) fn other_window(self, steps: isize) -> Result<(), String> {
        let steps = i64::try_from(steps).map_err(|error| error.to_string())?;
        self.act(Action::Window(WindowAction::Other(steps)))
    }

    pub(crate) fn use_other_window(self) -> Result<(), String> {
        self.act(Action::Window(WindowAction::UseOther))
    }

    pub(crate) fn quit_window(self) -> Result<(), String> {
        self.act(Action::Window(WindowAction::Quit))
    }

    pub(crate) fn popup_window(self) -> Result<(), String> {
        self.act(Action::Window(WindowAction::PopOut))
    }

    pub(crate) fn dock_popup(self) -> Result<(), String> {
        self.act(Action::Window(WindowAction::Dock))
    }

    pub(crate) fn move_popup(self, place: String) -> Result<(), String> {
        let place = match place.as_str() {
            "left" => PopupPlace::Edge(Edge::Left),
            "right" => PopupPlace::Edge(Edge::Right),
            "top" => PopupPlace::Edge(Edge::Top),
            "bottom" => PopupPlace::Edge(Edge::Bottom),
            "float" => PopupPlace::Float,
            _ => return Err(format!("{place} is not left, right, top, bottom or float")),
        };
        self.act(Action::Window(WindowAction::MovePopup(place)))
    }

    pub(crate) fn toggle_popup(self) -> Result<(), String> {
        self.act(Action::Window(WindowAction::TogglePopup))
    }

    pub(crate) fn next_popup(self) -> Result<(), String> {
        self.act(Action::Window(WindowAction::CyclePopup))
    }

    /// The value a setting has in the command's buffer, if it differs there.
    pub(crate) fn local_setting(self, name: &str) -> Result<Option<Setting>, String> {
        self.with(|run| {
            let mut locals = run.call.locals.iter();
            let found = locals.find(|local| local.0 == name);
            Ok(found.map(|local| local.1.clone()))
        })
    }

    pub(crate) fn window_ids(self) -> Result<Vec<isize>, String> {
        self.with(|run| {
            let windows = run.call.windows.iter();
            Ok(windows.map(|window| number(window.id)).collect())
        })
    }

    pub(crate) fn current_window(self) -> Result<isize, String> {
        self.with(|run| {
            let mut windows = run.call.windows.iter();
            let window = windows.find(|window| window.focused);
            window.map_or(Err("there is no window".to_owned()), |w| Ok(number(w.id)))
        })
    }

    pub(crate) fn window_buffer(self, window: isize) -> Result<Option<String>, String> {
        self.with(|run| {
            let mut windows = run.call.windows.iter();
            let found = windows.find(|w| number(w.id) == window);
            Ok(found.and_then(|window| {
                let mut states = run.call.states.iter().zip(&run.call.buffers);
                let state = states.find(|(state, _)| state.id == window.buffer);
                state.map(|(_, name)| name.clone())
            }))
        })
    }

    pub(crate) fn window_height(self, window: isize) -> Result<Option<usize>, String> {
        self.with(|run| {
            let mut windows = run.call.windows.iter();
            let found = windows.find(|w| number(w.id) == window);
            Ok(found.map(|window| window.rows))
        })
    }

    pub(crate) fn window_width(self, window: isize) -> Result<Option<usize>, String> {
        self.with(|run| {
            let mut windows = run.call.windows.iter();
            let found = windows.find(|w| number(w.id) == window);
            let columns = found.map(|window| window.columns);
            Ok(columns.filter(|&columns| columns > 0))
        })
    }

    pub(crate) fn window_first_line(self, window: isize) -> Result<Option<usize>, String> {
        self.with(|run| {
            let mut windows = run.call.windows.iter();
            let found = windows.find(|w| number(w.id) == window);
            Ok(found.map(|window| window.first))
        })
    }

    pub(crate) fn select_window_beside(self, side: String) -> Result<(), String> {
        let side = match side.as_str() {
            "left" => Edge::Left,
            "right" => Edge::Right,
            "above" => Edge::Top,
            "below" => Edge::Bottom,
            _ => return Err(format!("{side} is not left, right, above or below")),
        };
        self.act(Action::Window(WindowAction::Toward(side)))
    }

    pub(crate) fn set_marker(self, name: String, position: isize) -> Result<(), String> {
        let position = unsigned(position)?;
        self.act(Action::SetMarker { name, position })
    }

    pub(crate) fn git_branch(self) -> Result<Option<String>, String> {
        self.with(|run| Ok(run.call.git.as_ref().map(|git| git.branch.clone())))
    }

    pub(crate) fn git_file_state(self) -> Result<Option<String>, String> {
        let state = |git: &Arc<GitFile>| git.state.name().to_owned();
        self.with(|run| Ok(run.call.git.as_ref().map(state)))
    }

    /// How the buffer's text differs from the commit's: as the editor has found it,
    /// where it hands that over, and else compared here, outside the lock, which a long
    /// comparison is not to hold.
    fn compared(self) -> Result<Option<Arc<Comparison>>, String> {
        let (found, git, text) = self.with(|run| {
            let call = &run.call;
            let text = call.snapshot.text.clone();
            Ok((call.comparison.clone(), call.git.clone(), text))
        })?;
        Ok(found.or_else(|| {
            git.map(|file| {
                let changes = line_changes(&file, &text, &|| false).unwrap_or_default();
                Arc::new(Comparison {
                    file,
                    text,
                    changes,
                })
            })
        }))
    }

    pub(crate) fn git_changes(self) -> Result<Vec<Vec<SteelVal>>, String> {
        let Some(found) = self.compared()? else {
            return Ok(Vec::new());
        };
        let text = &found.text;
        let Some(base) = &found.file.base else {
            return Ok(Vec::new());
        };
        let number = |at: usize| SteelVal::IntV(isize::try_from(at).unwrap_or(isize::MAX));
        let word = |text: &str| SteelVal::StringV(text.into());
        let all = found.changes.iter().map(|change| {
            let (kind, line) = change_mark(change, text);
            let now = lines_bytes(text, &change.new);
            let then = base.slice(lines_bytes(base, &change.old));
            vec![
                word(kind),
                number(line),
                number(change.new.len()),
                number(change.old.len()),
                number(now.start),
                number(now.end),
                word(&then.unwrap_or_default()),
            ]
        });
        Ok(all.collect())
    }

    pub(crate) fn git_change_texts(self, change: isize) -> Result<Vec<String>, String> {
        let which = unsigned(change)?;
        let none = || format!("there is no change {which} since the last commit");
        let found = self.compared()?.ok_or_else(none)?;
        let text = &found.text;
        let base = found.file.base.as_ref().ok_or_else(none)?;
        let change = found.changes.get(which).ok_or_else(none)?;
        let whole = |text: &Text| text.chunks().collect::<String>();
        let old = whole(base);
        let then = lines_bytes(base, &change.old);
        let now = text.slice(lines_bytes(text, &change.new));
        let mut with = old.clone();
        with.replace_range(then, &now.unwrap_or_default());
        Ok(vec![old, with])
    }

    pub(crate) fn marker_position(self, name: String) -> Result<Option<usize>, String> {
        self.with(|run| {
            let mut markers = run.call.markers.iter();
            Ok(markers.find(|(held, _)| *held == name).map(|&(_, at)| at))
        })
    }

    pub(crate) fn select_window(self, window: isize) -> Result<(), String> {
        let id = u64::try_from(window).map_err(|_| "there is no such window")?;
        self.act(Action::Window(WindowAction::Select(WindowId(id))))
    }

    pub(crate) fn resize_window(self, side: String, by: isize) -> Result<(), String> {
        let divide = divide(&side)?;
        let by = i64::try_from(by).map_err(|error| error.to_string())?;
        self.act(Action::Window(WindowAction::Resize(divide, by)))
    }

    pub(crate) fn set_window_width(self, columns: isize) -> Result<(), String> {
        let columns = usize::try_from(columns).ok().filter(|&columns| columns > 0);
        let columns = columns.ok_or("a window's width is a number of columns above zero")?;
        self.act(Action::Window(WindowAction::Width(columns)))
    }

    pub(crate) fn maximize_window(self, side: String) -> Result<(), String> {
        self.act(Action::Window(WindowAction::Maximize(way(&side)?)))
    }

    pub(crate) fn minimize_window(self, side: String) -> Result<(), String> {
        self.act(Action::Window(WindowAction::Minimize(way(&side)?)))
    }

    pub(crate) fn balance_windows(self) -> Result<(), String> {
        self.act(Action::Window(WindowAction::Balance))
    }

    pub(crate) fn matched_rules(self, rules: Vec<String>) -> Result<(), String> {
        self.act(Action::Matched(rules))
    }

    /// Each entry is a list of its group, keys, description, value, "off" if it cannot act
    /// now or anything else if it is set, and what it says of a destructive entry (empty for the others).
    pub(crate) fn open_menu(
        self,
        command: String,
        title: String,
        entries: Vec<Vec<String>>,
        data: Vec<String>,
    ) -> Result<(), String> {
        let entries = entries
            .into_iter()
            .map(|parts| {
                let [group, keys, description, value, active, danger]: [String; 6] =
                    parts.try_into().map_err(|_| "a menu entry has six parts")?;
                let keys = Key::sequence(&keys).map_err(|error| error.to_string())?;
                Ok(MenuEntry {
                    group,
                    keys,
                    description,
                    value,
                    active: !matches!(active.as_str(), "" | "off"),
                    danger,
                    off: active == "off",
                })
            })
            .collect::<Result<_, String>>()?;
        self.act(Action::Menu(Box::new(Menu {
            title,
            command,
            entries,
            data,
            selected: 0,
        })))
    }

    pub(crate) fn read_key(self, command: String) -> Result<(), String> {
        self.act(Action::ReadKey(command, false))
    }

    pub(crate) fn read_one_key(self, command: String) -> Result<(), String> {
        self.act(Action::ReadKey(command, true))
    }

    pub(crate) fn buffer_directory(self) -> Result<String, String> {
        self.with(|run| {
            let directory = run.call.path.as_deref().and_then(Path::parent);
            // A buffer of no file is in the workspace's directory, if it has one,
            // and otherwise where the session's client was started.
            let directory = directory.or_else(|| {
                let mut spaces = run.call.workspaces.iter();
                spaces.find(|space| space.current)?.directory.as_deref()
            });
            let directory = directory.or(run.call.folder.as_deref());
            let mut directory = directory.map_or_else(String::new, |directory| {
                directory.to_string_lossy().into_owned()
            });
            if !directory.ends_with('/') {
                directory.push('/');
            }
            Ok(directory)
        })
    }

    pub(crate) fn open_board(self, project: String) -> Result<(), String> {
        let project = (!project.is_empty()).then_some(project);
        self.act(Action::OpenBoard(project))
    }

    /// The Board's docked panels were removed with the old Board (2026-12-17): the name stays,
    /// as version 1 of the interface keeps it, and says so.
    pub(crate) fn dock_board(self, panel: String) -> Result<(), String> {
        if ![
            "board",
            "needs-you",
            "knowledge",
            "deliverables",
            "settings",
        ]
        .contains(&panel.as_str())
        {
            return Err(format!(
                "{panel} is not a Board panel: board, needs-you, knowledge, deliverables or settings"
            ));
        }
        Err(format!(
            "the Board's {panel} panel has been removed: the board comes back as buffers in the editor (M56)"
        ))
    }

    pub(crate) fn disconnect(self) -> Result<(), String> {
        self.act(Action::Disconnect(Leave::Asking))
    }

    pub(crate) fn disconnect_saved(self) -> Result<(), String> {
        self.act(Action::Disconnect(Leave::Saved))
    }

    pub(crate) fn disconnect_anyway(self) -> Result<(), String> {
        self.act(Action::Disconnect(Leave::Anyway))
    }
}

fn capitalize(text: &str) -> String {
    let Some(first) = text.chars().next() else {
        return String::new();
    };
    // The whole is lowered, as whether a sigma ends a word depends on what is
    // before it. Then the first character's part of that is replaced.
    let lower = text.to_lowercase();
    let skip: usize = first.to_lowercase().map(char::len_utf8).sum();
    let mut capitalized = String::with_capacity(lower.len());
    push_titlecase(&mut capitalized, first);
    capitalized.push_str(&lower[skip..]);
    capitalized
}

/// Appends a character in title case, which the standard library cannot yet give
/// (rust-lang/rust#153892). It is the upper case except for the characters here.
fn push_titlecase(to: &mut String, c: char) {
    const IOTA: char = '\u{399}';
    const IOTA_BELOW: char = '\u{345}';
    let one = match c {
        // The letters written as two, such as the one for "dz".
        '\u{1c4}'..='\u{1c6}' => Some('\u{1c5}'),
        '\u{1c7}'..='\u{1c9}' => Some('\u{1c8}'),
        '\u{1ca}'..='\u{1cc}' => Some('\u{1cb}'),
        '\u{1f1}'..='\u{1f3}' => Some('\u{1f2}'),
        // Georgian has upper case letters, but words are not begun with them.
        '\u{10d0}'..='\u{10fa}' | '\u{10fd}'..='\u{10ff}' => Some(c),
        // Greek letters with an iota below, which have title case forms.
        '\u{1f80}'..='\u{1faf}' => char::from_u32(u32::from(c) | 8),
        '\u{1fb3}' | '\u{1fbc}' => Some('\u{1fbc}'),
        '\u{1fc3}' | '\u{1fcc}' => Some('\u{1fcc}'),
        '\u{1ff3}' | '\u{1ffc}' => Some('\u{1ffc}'),
        _ => None,
    };
    if let Some(title) = one {
        to.push(title);
        return;
    }
    // Where the upper case is several characters, as "SS" is of a sharp s, only
    // the first stays upper case.
    let mut upper = c.to_uppercase();
    let Some(first) = upper.next() else {
        return;
    };
    to.push(first);
    for next in upper {
        if next == IOTA && ('\u{1f00}'..='\u{1fff}').contains(&c) {
            to.push(IOTA_BELOW);
        } else if first.is_uppercase() {
            to.extend(next.to_lowercase());
        } else {
            // What begins it has no case, as in the n after an apostrophe.
            to.push(next);
        }
    }
}

/// The prompt the command was run in.
fn open_prompt(run: &Run) -> Result<&PromptSnapshot, String> {
    let prompt = run.call.prompt.as_ref();
    prompt.ok_or_else(|| "there is no prompt".to_owned())
}

/// The open buffer of this number, with its name.
fn listed(run: &Run, id: usize) -> Option<(&String, &BufferState)> {
    let mut buffers = run.call.buffers.iter().zip(&run.call.states);
    buffers.find(|(_, state)| state.id.0 == id as u64)
}

fn absolute(path: &str) -> Result<(), String> {
    if !Path::new(path).is_absolute() {
        return Err(format!("{path} is not an absolute path"));
    }
    Ok(())
}

/// Folds as Scheme gives them: lists of a line and the last one under it.
fn folds_in(folds: &[Vec<isize>]) -> Result<Vec<(usize, usize)>, String> {
    let folds = folds.iter().map(|lines| match lines[..] {
        [under, last] => Ok((unsigned(under)?, unsigned(last)?)),
        _ => Err("a fold is a list of a line and the last one under it".to_owned()),
    });
    folds.collect()
}

fn unsigned(number: isize) -> Result<usize, String> {
    usize::try_from(number).map_err(|_| format!("{number} is negative"))
}

/// A cursor at each position.
fn cursors_at(positions: Vec<isize>) -> Result<Selection, String> {
    let cursors = positions
        .into_iter()
        .map(|at| unsigned(at).map(SelectionRange::cursor))
        .collect::<Result<Vec<_>, String>>()?;
    Selection::new(cursors, 0).ok_or_else(|| "there is no position to mark".to_owned())
}

/// A position in the text the command was given, between two characters.
/// What a command killed or copied, taken from what it is to do.
fn take_killed(run: &mut Run) -> Option<Action> {
    let killed = |action: &Action| matches!(action, Action::Kill { .. } | Action::Copy(_));
    let at = run.actions.iter().rposition(killed)?;
    Some(run.actions.remove(at))
}

fn position_in(run: &Run, position: isize) -> Result<usize, String> {
    let at = unsigned(position)?;
    let text = &run.call.snapshot.text;
    if at > text.len() {
        return Err(format!(
            "position {at} is past the end of {} bytes",
            text.len()
        ));
    }
    if !text.is_char_boundary(at) {
        return Err(format!("position {at} is inside a character"));
    }
    Ok(at)
}

fn range(run: &Run, start: isize, end: isize) -> Result<Range<usize>, String> {
    let (start, end) = (position_in(run, start)?, position_in(run, end)?);
    if start > end {
        return Err(format!("the range from {start} to {end} is reversed"));
    }
    Ok(start..end)
}

fn line_range(run: &Run, line: isize) -> Result<Range<usize>, String> {
    let line = unsigned(line)?;
    let text = &run.call.snapshot.text;
    if line >= text.line_count() {
        return Err(format!(
            "there is no line {line} among {}",
            text.line_count()
        ));
    }
    Ok(text.line_range(line))
}

/// As [`divide`], or `both` for either way.
fn way(side: &str) -> Result<Option<Divide>, String> {
    match side {
        "both" => Ok(None),
        side => divide(side).map(Some),
    }
}

/// The way windows are divided that a side names.
fn divide(side: &str) -> Result<Divide, String> {
    match side {
        "below" => Ok(Divide::Below),
        "right" => Ok(Divide::Right),
        _ => Err(format!("a window is divided below or right, not {side}")),
    }
}

fn number(window: WindowId) -> isize {
    isize::try_from(window.0).expect("there are few windows")
}

/// The ends of a stretch of syntax, which a tree not yet parsed again may have put
/// within characters.
fn ends(text: &Text, range: Range<usize>) -> Vec<usize> {
    vec![
        text.floor_char_boundary(range.start),
        text.floor_char_boundary(range.end),
    ]
}

// Debugging: see docs/m16-debugging-plan.md.

/// The last number given to a debug session or a request, unique while the server runs.
static LAST: AtomicU64 = AtomicU64::new(0);

fn debug_next() -> u64 {
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

fn debug_number(id: isize) -> Result<u64, String> {
    u64::try_from(id).map_err(|_| format!("{id} is not a debug session"))
}

fn full_path(path: &str, what: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    match path.is_absolute() {
        true => Ok(path),
        false => Err(format!("{what} {} is not a full path", path.display())),
    }
}

fn steel_text(value: impl Into<String>) -> SteelVal {
    SteelVal::StringV(value.into().into())
}

fn steel_int(value: impl TryInto<isize>) -> SteelVal {
    SteelVal::IntV(value.try_into().unwrap_or_default())
}

impl Context {
    fn debug(&self, action: DebugAction) -> Result<(), String> {
        self.act(Action::Debug(action))
    }

    fn debug_begin(
        &self,
        name: String,
        adapter: String,
        reach: Reach,
        project: String,
        request: String,
        arguments: String,
    ) -> Result<isize, String> {
        if name.is_empty() {
            return Err("a debug session needs a name".to_owned());
        }
        if request != "launch" && request != "attach" {
            return Err(format!("{request} is neither launch nor attach"));
        }
        let project = full_path(&project, "the project")?;
        let debug = debug_next();
        self.debug(DebugAction::Start {
            debug,
            name,
            adapter,
            reach,
            project,
            request,
            arguments,
        })?;
        isize::try_from(debug).map_err(|_| "too many debug sessions".to_owned())
    }

    pub(crate) fn debug_launch(
        self,
        name: String,
        adapter: String,
        command: Vec<String>,
        project: String,
        request: String,
        arguments: String,
    ) -> Result<isize, String> {
        if command.is_empty() {
            return Err("an adapter needs a program to run".to_owned());
        }
        let directory = full_path(&project, "the project")?;
        let reach = Reach::Launch { command, directory };
        self.debug_begin(name, adapter, reach, project, request, arguments)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn debug_connect(
        self,
        name: String,
        adapter: String,
        host: String,
        port: isize,
        project: String,
        request: String,
        arguments: String,
    ) -> Result<isize, String> {
        let port = u16::try_from(port).map_err(|_| format!("{port} is not a port"))?;
        if host.is_empty() {
            return Err("an adapter to connect to needs a host".to_owned());
        }
        let reach = Reach::Connect { host, port };
        self.debug_begin(name, adapter, reach, project, request, arguments)
    }

    pub(crate) fn debug_request(
        self,
        id: isize,
        command: String,
        arguments: String,
        then: String,
    ) -> Result<isize, String> {
        if command.is_empty() {
            return Err("a request needs a command".to_owned());
        }
        let token = debug_next();
        self.debug(DebugAction::Request {
            debug: debug_number(id)?,
            token,
            command,
            arguments,
            then,
        })?;
        isize::try_from(token).map_err(|_| "too many requests".to_owned())
    }

    pub(crate) fn debug_stop(self, id: isize) -> Result<(), String> {
        self.debug(DebugAction::Stop {
            debug: debug_number(id)?,
        })
    }

    pub(crate) fn debug_focus(self, id: isize) -> Result<(), String> {
        self.debug(DebugAction::Focus {
            debug: debug_number(id)?,
        })
    }

    pub(crate) fn debug_sessions(self) -> Result<Vec<SteelVal>, String> {
        self.with(|run| {
            let all = run.call.debug.sessions.iter();
            let listed = all.map(|one| {
                let thread = one.thread.map_or(SteelVal::BoolV(false), steel_int);
                let parts = vec![
                    steel_int(one.id),
                    steel_text(one.name.clone()),
                    steel_text(one.adapter.clone()),
                    steel_text(one.project.display().to_string()),
                    steel_text(one.state),
                    thread,
                    steel_text(one.reason.clone()),
                    steel_text(one.output.clone()),
                ];
                SteelVal::ListV(parts.into())
            });
            Ok(listed.collect())
        })
    }

    pub(crate) fn debug_focused(self, project: String) -> Result<Option<isize>, String> {
        self.with(|run| {
            let focused = run.call.debug.focused.get(&PathBuf::from(project));
            Ok(focused.and_then(|&id| isize::try_from(id).ok()))
        })
    }

    pub(crate) fn debug_breakpoints(self) -> Result<Vec<SteelVal>, String> {
        self.with(|run| {
            let mut all = Vec::new();
            for (path, points) in &run.call.debug.breakpoints {
                for point in points {
                    let parts = vec![
                        steel_text(path.display().to_string()),
                        steel_int(point.line + 1),
                        steel_text(point.condition.clone()),
                        steel_text(point.hits.clone()),
                        steel_text(point.log.clone()),
                    ];
                    all.push(SteelVal::ListV(parts.into()));
                }
            }
            Ok(all)
        })
    }

    pub(crate) fn debug_set_breakpoints(
        self,
        path: String,
        points: Vec<Vec<SteelVal>>,
    ) -> Result<(), String> {
        let path = full_path(&path, "the file")?;
        let words = |value: Option<&SteelVal>| match value {
            Some(SteelVal::StringV(text)) => Ok(text.to_string()),
            None => Ok(String::new()),
            Some(other) => Err(format!("{other} is not text")),
        };
        let mut breakpoints = Vec::new();
        for point in points {
            let line = match point.first() {
                Some(SteelVal::IntV(line)) if *line >= 1 => line.unsigned_abs() - 1,
                _ => return Err("a breakpoint begins with its line, from one".to_owned()),
            };
            breakpoints.push(Breakpoint {
                line,
                condition: words(point.get(1))?,
                hits: words(point.get(2))?,
                log: words(point.get(3))?,
            });
        }
        self.debug(DebugAction::Breakpoints { path, breakpoints })
    }

    pub(crate) fn debug_set_exceptions(
        self,
        project: String,
        filters: Vec<String>,
    ) -> Result<(), String> {
        let project = full_path(&project, "the project")?;
        self.debug(DebugAction::Exceptions { project, filters })
    }

    pub(crate) fn debug_exceptions(self, project: String) -> Result<Vec<String>, String> {
        self.with(|run| {
            let found = run.call.debug.exceptions.get(&PathBuf::from(project));
            Ok(found.cloned().unwrap_or_default())
        })
    }
}

/// The text of a JSON file with what JSON does not allow and VS Code's `launch.json`
/// does taken out: comments, and commas before a closing bracket. False if it cannot
/// be read.
pub(crate) fn loose_json(path: String) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(strip(&text))
}

fn strip(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_string = true;
                out.push(c);
            }
            ('/', Some('/')) => while chars.next_if(|&next| next != '\n').is_some() {},
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for next in chars.by_ref() {
                    if last == '*' && next == '/' {
                        break;
                    }
                    last = next;
                }
            }
            (']' | '}', _) => {
                let kept = out.trim_end().len();
                if out[..kept].ends_with(',') {
                    out.truncate(kept - 1);
                }
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod debug_tests {
    use super::strip;

    #[test]
    fn comments_and_last_commas_go_and_strings_stay() {
        let text = "{\n // a note\n \"a\": \"//not\", /* gone */ \"b\": [1, 2,],\n}";
        assert_eq!(strip(text), "{\n \n \"a\": \"//not\",  \"b\": [1, 2]}");
    }
}
