//! The agenda for Scheme: the headings of the notes folder and of the files and folders of
//! `agenda-files`, listed by day (`vyne_core::agenda`), and the edits of a heading's state
//! and dates. What is drawn and asked is `agenda.scm`'s. See `docs/decisions/0035-agenda.md`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::agenda::{self, Day, Edit, Entry, Keywords, Kind, Mark, Stamp};
use vyne_core::notes::{self, Index};

/// The most of an Org or Markdown file read for its headings.
const FILE_BYTES: u64 = 8 << 20;
/// How long a folder of `agenda-files` is trusted before it is walked again.
const WALK: Duration = Duration::from_secs(2);

struct Walked {
    index: Index,
    at: Instant,
}

static FOLDERS: Mutex<Option<HashMap<PathBuf, Walked>>> = Mutex::new(None);

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("%agenda-today", today);
    engine.register_fn("%agenda-week", week);
    engine.register_fn("%agenda-outline", outline);
    engine.register_fn("%agenda-change", change);
    engine.register_fn("%agenda-heading-at", heading_at);
    engine.register_fn("%agenda-shift", shift);
    engine.register_fn("%agenda-dates", dates);
    engine.register_fn("%agenda-planned", planned);
}

/// Today's date as `2026-12-02`: `VYNE_TODAY` if it holds one (for checks and tests that
/// need a day that stays), else the local date.
fn today() -> String {
    if let Some(day) = std::env::var("VYNE_TODAY")
        .ok()
        .and_then(|text| Day::from_iso(&text))
    {
        return day.iso();
    }
    let local = std::process::Command::new("date")
        .arg("+%Y-%m-%d")
        .output()
        .ok()
        .and_then(|out| String::from_utf8(out.stdout).ok())
        .and_then(|text| Day::from_iso(&text));
    let utc = || {
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        Day((seconds / 86_400) as i64)
    };
    local.unwrap_or_else(utc).iso()
}

fn day_of(text: &str) -> Day {
    Day::from_iso(text).unwrap_or_else(|| Day::from_iso(&today()).unwrap_or_default())
}

fn whole(base: &Path, within: &str) -> String {
    base.join(within).to_string_lossy().into_owned()
}

fn is_org(path: &str) -> bool {
    notes::is_org(path)
}

/// The headings of every file the agenda reads, each file by its whole path.
fn sources(root: &str, files: &str) -> Vec<(String, Vec<Entry>)> {
    let mut found: Vec<(String, Vec<Entry>)> = Vec::new();
    if !root.is_empty() {
        let index = crate::notes::index_of(Path::new(root));
        for (path, entries) in index.agenda_entries() {
            found.push((whole(Path::new(root), &path), entries));
        }
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let named = files
        .split([',', '\n'])
        .map(str::trim)
        .filter(|name| !name.is_empty());
    for name in named {
        let path = match name.strip_prefix("~/") {
            Some(rest) if !home.is_empty() => format!("{}/{rest}", home.trim_end_matches('/')),
            _ => name.to_owned(),
        };
        let path = PathBuf::from(path.trim_end_matches('/'));
        if path.is_dir() {
            for (within, entries) in folder_entries(&path) {
                found.push((whole(&path, &within), entries));
            }
        } else if let Some(entries) = file_entries(&path) {
            found.push((path.to_string_lossy().into_owned(), entries));
        }
    }
    let mut seen = std::collections::HashSet::new();
    found.retain(|(path, _)| seen.insert(path.clone()));
    found
}

/// The entries of one file named outright.
fn file_entries(path: &Path) -> Option<Vec<Entry>> {
    fs::metadata(path)
        .ok()
        .filter(|data| data.is_file() && data.len() <= FILE_BYTES)?;
    let text = String::from_utf8_lossy(&fs::read(path).ok()?).into_owned();
    let org = is_org(&path.to_string_lossy());
    Some(agenda::scan(&text, org, false))
}

/// The entries of a folder of `agenda-files`, kept as an index of its own, walked again
/// when it has not been for a little while.
fn folder_entries(path: &Path) -> Vec<(String, Vec<Entry>)> {
    let mut held = FOLDERS.lock().unwrap_or_else(PoisonError::into_inner);
    let all = held.get_or_insert_with(HashMap::new);
    match all.get_mut(path) {
        Some(one) if one.at.elapsed() < WALK => {}
        Some(one) => {
            one.index.reconcile(path);
            one.at = Instant::now();
        }
        None => {
            let (index, _) = Index::refresh(path, None);
            all.insert(
                path.to_owned(),
                Walked {
                    index,
                    at: Instant::now(),
                },
            );
        }
    }
    all.get(path)
        .map(|one| one.index.agenda_entries())
        .unwrap_or_default()
}

fn clocks(item: &agenda::Item) -> String {
    match (item.mark, item.start, item.end) {
        (Mark::None, Some(start), Some(end)) => {
            format!("{}–{}", agenda::clock_text(start), agenda::clock_text(end))
        }
        (Mark::None, Some(start), None) => agenda::clock_text(start),
        _ => match item.kind {
            Kind::Scheduled => "Scheduled".to_owned(),
            Kind::Deadline => "Deadline".to_owned(),
        },
    }
}

fn tags_text(tags: &[String]) -> String {
    match tags.is_empty() {
        true => String::new(),
        false => format!(":{}:", tags.join(":")),
    }
}

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| (*part).to_owned()).collect()
}

/// The week of `first` as rows of strings, for the agenda to draw:
///
/// - `title`, the week's heading, the dates it spans, how many items and the Monday;
/// - `day`, the label, `1` for today, then its `item`s: the day, the time or kind, the
///   whole path of the file, the line, the keyword, its tier (0 first open, 1 other open,
///   2 done, 3 none), the title, the tags, the note, how it is marked (`late`, `soon`,
///   `due`, `behind` or empty) and `1` if done;
/// - `empty`, the labels of days with nothing, joined, and `nothing` under it, and under today if it has.
fn week(
    root: String,
    files: String,
    keywords: String,
    first: String,
    today: String,
    warn: i64,
) -> Vec<Vec<String>> {
    let (today, keywords) = (day_of(&today), Keywords::parse(&keywords));
    let first = if first.is_empty() {
        today
    } else {
        day_of(&first)
    }
    .week_start();
    let last = first.plus(6);
    let found = agenda::items(&sources(&root, &files), &keywords, first, 7, today, warn);
    let year = last.ymd().0;
    let mut rows = vec![vec![
        "title".to_owned(),
        format!("Week {}", first.plus(3).week()),
        format!("{} – {} {year}", first.short(), last.short()),
        found.len().to_string(),
        first.iso(),
    ]];
    let mut quiet: Vec<String> = Vec::new();
    let flush = |quiet: &mut Vec<String>, rows: &mut Vec<Vec<String>>| {
        if !quiet.is_empty() {
            rows.push(vec!["empty".to_owned(), quiet.join(" · ")]);
            rows.push(strings(&["nothing"]));
            quiet.clear();
        }
    };
    for number in 0..7 {
        let day = first.plus(number);
        let items: Vec<_> = found.iter().filter(|item| item.day == day).collect();
        if items.is_empty() && day != today {
            quiet.push(day.label());
            continue;
        }
        flush(&mut quiet, &mut rows);
        rows.push(vec![
            "day".to_owned(),
            day.label(),
            if day == today { "1" } else { "0" }.to_owned(),
        ]);
        if items.is_empty() {
            rows.push(strings(&["nothing"]));
        }
        for item in items {
            let how = match item.mark {
                Mark::None => "",
                Mark::DueToday => "due",
                Mark::In(_) => "soon",
                Mark::Late(_) => "late",
                Mark::Behind(_) => "behind",
            };
            rows.push(vec![
                "item".to_owned(),
                day.iso(),
                clocks(item),
                item.file.clone(),
                item.line.to_string(),
                item.keyword.clone(),
                item.tier.to_string(),
                item.title.clone(),
                tags_text(&item.tags),
                item.mark.text(),
                how.to_owned(),
                if item.done { "1" } else { "0" }.to_owned(),
            ]);
        }
    }
    flush(&mut quiet, &mut rows);
    rows
}

/// The headings of a file as an outline around the one at `focus` (a line from 0): each
/// as its line, level, tier, keyword, title, tags, line of dates, first line of its text
/// (empty when folded), `1` if open, how many headings are hidden under it, and `1` if it
/// is the focus. The focus and what it is under are open, as those of `opened` are, and
/// those of `closed` are not.
fn outline(
    path: String,
    focus: i64,
    keywords: String,
    opened: Vec<i64>,
    closed: Vec<i64>,
) -> Vec<Vec<String>> {
    let Some(text) = text_of(&path) else {
        return Vec::new();
    };
    let keywords = Keywords::parse(&keywords);
    let entries = agenda::scan(&text, is_org(&path), true);
    let lines: Vec<&str> = text.lines().collect();
    let focus = focus.max(0) as usize;
    // The index of the parent of each heading.
    let parents: Vec<Option<usize>> = (0..entries.len())
        .map(|at| {
            (0..at)
                .rev()
                .find(|&before| entries[before].level < entries[at].level)
        })
        .collect();
    let under = |mut at: usize, of: usize| {
        while let Some(parent) = parents[at] {
            if parent == of {
                return true;
            }
            at = parent;
        }
        false
    };
    let own = entries.iter().position(|entry| entry.line == focus);
    let open: Vec<bool> = (0..entries.len())
        .map(|at| {
            let line = entries[at].line as i64;
            let auto = own.is_some_and(|own| own == at || under(own, at));
            (auto && !closed.contains(&line)) || opened.contains(&line)
        })
        .collect();
    let mut rows = Vec::new();
    for (at, entry) in entries.iter().enumerate() {
        let mut up = parents[at];
        let mut shown = true;
        while let Some(parent) = up {
            shown &= open[parent];
            up = parents[parent];
        }
        if !shown {
            continue;
        }
        let (keyword, title) = keywords.split(&entry.head);
        let next = entries.get(at + 1).map_or(lines.len(), |next| next.line);
        let hidden = (at + 1..entries.len())
            .take_while(|&n| under(n, at))
            .count();
        let plan = entry
            .plan
            .and_then(|line| lines.get(line))
            .map(|line| line.trim().to_owned())
            .unwrap_or_default();
        let body = lines[entry.line + 1..next.max(entry.line + 1)]
            .iter()
            .enumerate()
            .filter(|(n, _)| entry.plan != Some(entry.line + 1 + n))
            .map(|(_, line)| line.trim())
            .find(|line| !line.is_empty())
            .unwrap_or("");
        rows.push(vec![
            entry.line.to_string(),
            entry.level.to_string(),
            keywords.tier(keyword).to_string(),
            keyword.to_owned(),
            title.to_owned(),
            tags_text(&entry.tags),
            plan,
            if open[at] {
                body.to_owned()
            } else {
                String::new()
            },
            if open[at] { "1" } else { "0" }.to_owned(),
            if open[at] { 0 } else { hidden }.to_string(),
            if entry.line == focus { "1" } else { "0" }.to_owned(),
        ]);
    }
    rows
}

fn shift(date: String, days: i64) -> String {
    day_of(&date).plus(days).iso()
}

/// The text of a file, unless it cannot be read or is too long for one of notes.
fn text_of(path: &str) -> Option<String> {
    let data = fs::metadata(path).ok()?;
    let bytes = (data.len() <= FILE_BYTES).then(|| fs::read(path).ok())??;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The date that the heading at a line has, as it is written, or "" for none. The text is
/// that of the file at `path` if that is not empty.
fn planned(path: String, text: String, org: bool, line: i64, what: String) -> String {
    let (text, org) = if path.is_empty() {
        (text, org)
    } else {
        (text_of(&path).unwrap_or_default(), is_org(&path))
    };
    let entry = agenda::heading_at(&text, org, line.max(0) as usize).and_then(|at| {
        let mut entries = agenda::scan(&text, org, true).into_iter();
        entries.find(|entry| entry.line == at)
    });
    let stamp = entry.and_then(|entry| match what.as_str() {
        "scheduled" => entry.scheduled,
        _ => entry.deadline,
    });
    stamp.map(|stamp| stamp.write()).unwrap_or_default()
}

/// What a prompt for a date offers for what has been typed, each with a note: the dates it
/// may be read as, or before anything is typed, the days near today, after the way to take
/// the date `old` away if there is one. An answer that is no date is offered as it is, with
/// why, so that the prompt says so.
fn dates(typed: String, today: String, old: String) -> Vec<Vec<String>> {
    let today = day_of(&today);
    let old = Stamp::parse(&old);
    let row = |stamp: &Stamp| vec![stamp.write(), away(stamp.day.0 - today.0)];
    let none = || vec![NO_DATE.to_owned(), "takes the date away".to_owned()];
    if typed.trim().is_empty() {
        let near = (0..=7).chain([14]).map(|days| today.plus(days));
        let near = near.chain([today.plus_months(1)]).map(|day| {
            row(&Stamp {
                day,
                start: None,
                end: None,
                repeat: None,
            })
        });
        return old.map(|_| none()).into_iter().chain(near).collect();
    }
    match agenda::read_stamps(&typed, today, old.as_ref()) {
        Ok(found) if found.is_empty() => vec![none()],
        Ok(found) => found.iter().map(row).collect(),
        Err(why) => vec![vec![typed, why]],
    }
}

/// The answer that takes a date away, which `agenda::read_stamps` reads as no date.
const NO_DATE: &str = "No date";

fn away(days: i64) -> String {
    match days {
        0 => "today".to_owned(),
        1 => "tomorrow".to_owned(),
        -1 => "yesterday".to_owned(),
        2.. => format!("in {days} days"),
        _ => format!("{} days ago", -days),
    }
}

/// The heading a line is in, from 0; -1 for none.
fn heading_at(text: String, org: bool, line: i64) -> i64 {
    agenda::heading_at(&text, org, line.max(0) as usize).map_or(-1, |at| at as i64)
}

/// The changes of a text that edit the heading at a line: `cycle`, `state` to a keyword
/// ("" for none), `scheduled` or `deadline` to a date as typed. Each change is the byte
/// where it starts, where it ends, and what takes the place. A date that cannot be read is
/// an error.
fn change(
    text: String,
    org: bool,
    line: i64,
    what: String,
    value: String,
    today: String,
    keywords: String,
) -> Result<Vec<Vec<String>>, String> {
    let edit = match what.as_str() {
        "cycle" => Edit::Cycle,
        "state" => Edit::State(&value),
        "scheduled" => Edit::Date(Kind::Scheduled, &value),
        "deadline" => Edit::Date(Kind::Deadline, &value),
        other => return Err(format!("no such edit: {other}")),
    };
    let keywords = Keywords::parse(&keywords);
    let found = agenda::change(
        &text,
        org,
        line.max(0) as usize,
        &edit,
        &keywords,
        day_of(&today),
    )?;
    Ok(found
        .into_iter()
        .map(|one| vec![one.start.to_string(), one.end.to_string(), one.with])
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_week_of_a_file_is_rows_of_days_items_and_quiet_days() {
        let path = std::env::temp_dir().join(format!("vyne-agenda-{}.org", std::process::id()));
        fs::write(
            &path,
            "* NEXT Release :vyne:\nDEADLINE: <2026-12-04 Fri>\n** TODO Notes\nSCHEDULED: <2026-12-02 Wed 09:00-10:00>\n",
        )
        .unwrap();
        let files = path.to_string_lossy().into_owned();
        let rows = week(
            String::new(),
            files,
            "TODO NEXT | DONE".into(),
            "2026-12-02".into(),
            "2026-12-02".into(),
            14,
        );
        let _ = fs::remove_file(&path);
        assert_eq!(rows[0][1..3], ["Week 49", "30 Nov – 6 Dec 2026"]);
        let kinds: Vec<_> = rows.iter().map(|row| row[0].as_str()).collect();
        assert_eq!(
            kinds,
            [
                "title", "empty", "nothing", "day", "item", "item", "empty", "nothing", "day",
                "item", "empty", "nothing"
            ]
        );
        assert_eq!(rows[1][1], "Monday 30 Nov · Tuesday 1 Dec");
        assert_eq!(rows[4][2], "09:00–10:00");
        assert_eq!(rows[5][9], "in 2 d");
    }

    #[test]
    fn an_outline_opens_the_focus_and_what_it_is_under() {
        let path = std::env::temp_dir().join(format!("vyne-outline-{}.org", std::process::id()));
        fs::write(&path, "* A\n** B\nbody\n*** C\n* D\n** E\n").unwrap();
        let name = path.to_string_lossy().into_owned();
        let rows = outline(name.clone(), 1, "TODO | DONE".into(), vec![], vec![]);
        let titles: Vec<_> = rows
            .iter()
            .map(|row| (&row[4][..], &row[8][..], &row[9][..]))
            .collect();
        assert_eq!(
            titles,
            [
                ("A", "1", "0"),
                ("B", "1", "0"),
                ("C", "0", "0"),
                ("D", "0", "1")
            ]
        );
        assert_eq!(rows[1][7], "body");
        let closed = outline(name, 1, "TODO | DONE".into(), vec![4], vec![1]);
        let _ = fs::remove_file(&path);
        assert_eq!(closed.len(), 4);
        assert_eq!(closed[1][8], "0");
    }
}
