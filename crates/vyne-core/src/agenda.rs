//! Headings with Org's states and dates, in Markdown notes and Org files, and the agenda
//! that lists them by day. See `docs/decisions/0035-agenda.md`.
//!
//! Days are counted from 1970-01-01 and worked out here (the proleptic Gregorian calendar),
//! so that nothing but the standard library is needed.

use serde::{Deserialize, Serialize};

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const WEEKDAY_NAMES: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// A day, as a count from 1970-01-01.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct Day(pub i64);

impl Day {
    pub fn new(year: i64, month: i64, day: i64) -> Option<Self> {
        if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
            return None;
        }
        let year = if month <= 2 { year - 1 } else { year };
        let era = year.div_euclid(400);
        let yoe = year - era * 400;
        let shifted = (month + 9) % 12;
        let doy = (153 * shifted + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        Some(Self(era * 146_097 + doe - 719_468))
    }

    /// Year, month and day of the month, from 1.
    pub fn ymd(self) -> (i64, i64, i64) {
        let z = self.0 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let shifted = (5 * doy + 2) / 153;
        let day = doy - (153 * shifted + 2) / 5 + 1;
        let month = if shifted < 10 {
            shifted + 3
        } else {
            shifted - 9
        };
        let year = yoe + era * 400 + i64::from(month <= 2);
        (year, month, day)
    }

    /// 0 for Monday.
    pub fn weekday(self) -> usize {
        (self.0 + 3).rem_euclid(7) as usize
    }

    pub fn plus(self, days: i64) -> Self {
        Self(self.0 + days)
    }

    /// Months later, on the same day of the month or the last of a shorter one.
    pub fn plus_months(self, months: i64) -> Self {
        let (year, month, day) = self.ymd();
        let total = year * 12 + (month - 1) + months;
        let (year, month) = (total.div_euclid(12), total.rem_euclid(12) + 1);
        Self::new(year, month, day.min(days_in_month(year, month))).unwrap_or(self)
    }

    /// `2026-12-10`.
    pub fn iso(self) -> String {
        let (year, month, day) = self.ymd();
        format!("{year:04}-{month:02}-{day:02}")
    }

    pub fn from_iso(text: &str) -> Option<Self> {
        let mut parts = text.trim().splitn(3, '-');
        let year = parts.next()?.parse().ok()?;
        let month = parts.next()?.parse().ok()?;
        let day = parts.next()?.parse().ok()?;
        Self::new(year, month, day)
    }

    /// The Monday of the week this day is in.
    pub fn week_start(self) -> Self {
        self.plus(-(self.weekday() as i64))
    }

    /// The number of the week of the year, as ISO 8601 counts them.
    pub fn week(self) -> i64 {
        let thursday = self.week_start().plus(3);
        let (year, _, _) = thursday.ymd();
        let first = Self::new(year, 1, 1).unwrap_or(thursday);
        (thursday.0 - first.0) / 7 + 1
    }

    /// `Monday 30 Nov`.
    pub fn label(self) -> String {
        let (_, month, day) = self.ymd();
        format!(
            "{} {day} {}",
            WEEKDAY_NAMES[self.weekday()],
            MONTHS[(month - 1) as usize]
        )
    }

    /// `30 Nov`.
    pub fn short(self) -> String {
        let (_, month, day) = self.ymd();
        format!("{day} {}", MONTHS[(month - 1) as usize])
    }
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// `+1d`, `+2w`, `+1m`, `+1y`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repeat {
    pub every: u32,
    pub unit: char,
}

/// A date of a heading, with a time of day or a span of one and a repeater if it has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub day: Day,
    /// Minutes since midnight.
    pub start: Option<u16>,
    pub end: Option<u16>,
    pub repeat: Option<Repeat>,
}

fn clock(text: &str) -> Option<u16> {
    let (hours, minutes) = text.split_once(':')?;
    let (hours, minutes): (u16, u16) = (hours.parse().ok()?, minutes.parse().ok()?);
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

pub fn clock_text(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

fn repeater(text: &str) -> Option<Repeat> {
    let text = text.trim_start_matches(['.', '+']);
    let unit = text.chars().last().filter(|c| "dwmy".contains(*c))?;
    let every: u32 = text[..text.len() - 1].parse().ok()?;
    (every > 0).then_some(Repeat { every, unit })
}

impl Stamp {
    /// Reads `<2026-12-10 Thu 09:00-10:00 +1w>`; the weekday and brackets are optional.
    pub fn parse(text: &str) -> Option<Self> {
        let inner = text.trim().trim_start_matches(['<', '[']);
        let inner = inner.trim_end_matches(['>', ']']);
        let mut parts = inner.split_whitespace();
        let mut stamp = Self {
            day: Day::from_iso(parts.next()?)?,
            start: None,
            end: None,
            repeat: None,
        };
        for part in parts {
            if let Some((from, to)) = part.split_once('-').filter(|(from, _)| from.contains(':')) {
                (stamp.start, stamp.end) = (clock(from), clock(to));
            } else if part.contains(':') {
                stamp.start = clock(part);
            } else if part.starts_with(['+', '.']) {
                stamp.repeat = repeater(part);
            }
        }
        Some(stamp)
    }

    /// As written in a file: `<2026-12-10 Thu 09:00-10:00 +1w>`.
    pub fn write(&self) -> String {
        let mut text = format!("<{} {}", self.day.iso(), WEEKDAYS[self.day.weekday()]);
        match (self.start, self.end) {
            (Some(start), Some(end)) => {
                text += &format!(" {}-{}", clock_text(start), clock_text(end));
            }
            (Some(start), None) => text += &format!(" {}", clock_text(start)),
            _ => {}
        }
        if let Some(repeat) = self.repeat {
            text += &format!(" +{}{}", repeat.every, repeat.unit);
        }
        text + ">"
    }

    /// Whether the date falls on a day, by its repeater if it has one.
    pub fn falls_on(&self, day: Day) -> bool {
        let Some(repeat) = self.repeat else {
            return day == self.day;
        };
        if day < self.day {
            return false;
        }
        let every = i64::from(repeat.every);
        match repeat.unit {
            'd' => (day.0 - self.day.0) % every == 0,
            'w' => (day.0 - self.day.0) % (7 * every) == 0,
            unit => {
                let (a, b) = (self.day.ymd(), day.ymd());
                let months = (b.0 - a.0) * 12 + (b.1 - a.1);
                let step = if unit == 'y' { 12 * every } else { every };
                a.2 == b.2 && months % step == 0
            }
        }
    }
}

/// A heading of a file as the index keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// From 0.
    pub line: usize,
    pub level: u8,
    /// The words of the heading, a keyword among them if it has one, without its tags.
    pub head: String,
    pub tags: Vec<String>,
    pub scheduled: Option<Stamp>,
    pub deadline: Option<Stamp>,
    /// The line of the dates, from 0, if the heading has them.
    pub plan: Option<usize>,
}

/// `:a:b:` at the end of a heading.
fn split_tags(text: &str) -> (&str, Vec<String>) {
    let Some((head, last)) = text.rsplit_once(char::is_whitespace) else {
        return (text, Vec::new());
    };
    let body = last
        .strip_prefix(':')
        .and_then(|rest| rest.strip_suffix(':'));
    let fit = |tag: &str| {
        !tag.is_empty()
            && tag
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '@' | '#' | '%' | '-'))
    };
    match body {
        Some(body) if body.split(':').all(fit) => (
            head.trim_end(),
            body.split(':').map(str::to_owned).collect(),
        ),
        _ => (text, Vec::new()),
    }
}

/// The level and the words of a heading line, or none.
pub fn heading_line(line: &str, org: bool) -> Option<(u8, String, Vec<String>)> {
    let mark = if org { '*' } else { '#' };
    let marks = line.chars().take_while(|&c| c == mark).count();
    let rest = line.get(marks..)?;
    let limit = if org { usize::MAX } else { 6 };
    if marks == 0 || marks > limit || !(rest.starts_with(' ') || rest.starts_with('\t')) {
        return None;
    }
    let mut text = rest.trim();
    if !org {
        let bare = text.trim_end_matches('#');
        if bare.len() != text.len() && bare.ends_with(char::is_whitespace) {
            text = bare.trim_end();
        }
    }
    let (head, tags) = split_tags(text);
    (!head.is_empty() || !tags.is_empty()).then(|| (marks.min(255) as u8, head.to_owned(), tags))
}

/// The dates in a line that holds only them, or none if it is another line.
pub fn plan_of(line: &str) -> Option<(Option<Stamp>, Option<Stamp>)> {
    let trimmed = line.trim_start();
    if !(trimmed.starts_with("SCHEDULED:") || trimmed.starts_with("DEADLINE:")) {
        return None;
    }
    let find = |key: &str| {
        let at = trimmed.find(key)? + key.len();
        let rest = trimmed[at..].trim_start();
        let end = rest.find(['>', ']'])?;
        Stamp::parse(&rest[..=end])
    };
    Some((find("SCHEDULED:"), find("DEADLINE:")))
}

/// The line of the dates a heading has, from the keywords and stamps given: none for none.
pub fn plan_line(scheduled: Option<&Stamp>, deadline: Option<&Stamp>) -> Option<String> {
    let parts: Vec<String> = [("SCHEDULED", scheduled), ("DEADLINE", deadline)]
        .into_iter()
        .filter_map(|(name, stamp)| Some(format!("{name}: {}", stamp?.write())))
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn shouted(word: &str) -> bool {
    word.len() >= 2 && word.chars().all(|c| c.is_ascii_uppercase())
}

/// The headings of a text, Markdown's or Org's, outside code. With `all` unset, only those
/// the index keeps: with a date, tags, or a first word in capitals that may be a keyword.
pub fn scan(text: &str, org: bool, all: bool) -> Vec<Entry> {
    let lines: Vec<&str> = text.lines().collect();
    let mut found: Vec<Entry> = Vec::new();
    let mut fence: Option<(char, usize)> = None;
    let mut block = false;
    let mut at = 0;
    if !org && lines.first().is_some_and(|l| l.trim_end() == "---") {
        at = 1 + lines[1..]
            .iter()
            .position(|l| matches!(l.trim_end(), "---" | "..."))
            .map_or(lines.len(), |end| end + 1);
    }
    while at < lines.len() {
        let line = lines[at];
        at += 1;
        let trimmed = line.trim_start();
        if org {
            let lower = trimmed.to_lowercase();
            if lower.starts_with("#+begin_") {
                block = true;
            } else if lower.starts_with("#+end_") {
                block = false;
            }
            if block || lower.starts_with("#+") {
                continue;
            }
        } else {
            let marks = |mark: char| trimmed.chars().take_while(|&c| c == mark).count();
            let opens = ['`', '~'].into_iter().find(|&mark| marks(mark) >= 3);
            match (fence, opens) {
                (None, Some(mark)) => {
                    fence = Some((mark, marks(mark)));
                    continue;
                }
                (Some((mark, count)), Some(found))
                    if found == mark
                        && marks(mark) >= count
                        && trimmed.trim_matches(mark).is_empty() =>
                {
                    fence = None;
                    continue;
                }
                (Some(_), _) => continue,
                _ => {}
            }
        }
        let Some((level, head, tags)) = heading_line(line, org) else {
            continue;
        };
        let mut entry = Entry {
            line: at - 1,
            level,
            head,
            tags,
            ..Entry::default()
        };
        if let Some((scheduled, deadline)) = lines.get(at).and_then(|next| plan_of(next)) {
            (entry.scheduled, entry.deadline, entry.plan) = (scheduled, deadline, Some(at));
        }
        let word = entry.head.split_whitespace().next().unwrap_or("");
        let kept = entry.plan.is_some() || !entry.tags.is_empty() || shouted(word);
        if all || kept {
            found.push(entry);
        }
    }
    found
}

/// The keywords of a setting: `TODO NEXT | DONE`. Without the bar, the last is a done one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keywords {
    pub open: Vec<String>,
    pub done: Vec<String>,
}

impl Default for Keywords {
    fn default() -> Self {
        Self::parse("TODO NEXT | DONE")
    }
}

impl Keywords {
    pub fn parse(text: &str) -> Self {
        let words: Vec<String> = text
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect();
        let found = match words.iter().position(|word| word == "|") {
            Some(bar) => (words[..bar].to_vec(), words[bar + 1..].to_vec()),
            None => match words.split_last() {
                Some((last, rest)) => (rest.to_vec(), vec![last.clone()]),
                None => (Vec::new(), Vec::new()),
            },
        };
        let clean = |list: Vec<String>| list.into_iter().filter(|w| w != "|").collect();
        Self {
            open: clean(found.0),
            done: clean(found.1),
        }
    }

    /// The keyword a heading starts with, and the rest.
    pub fn split<'a>(&self, head: &'a str) -> (&'a str, &'a str) {
        let word = head.split_whitespace().next().unwrap_or("");
        let known = self.open.iter().chain(&self.done).any(|one| one == word);
        match known {
            true => (word, head[word.len()..].trim_start()),
            false => ("", head),
        }
    }

    pub fn is_done(&self, keyword: &str) -> bool {
        self.done.iter().any(|one| one == keyword)
    }

    /// 0 for the first keyword, 1 for the other open ones, 2 for done ones, 3 for none.
    pub fn tier(&self, keyword: &str) -> usize {
        match (keyword, self.is_done(keyword)) {
            ("", _) => 3,
            (_, true) => 2,
            _ if self.open.first().is_some_and(|first| first == keyword) => 0,
            _ => 1,
        }
    }

    /// The place in the order of the keywords, for sorting.
    fn rank(&self, keyword: &str) -> usize {
        let all = self.open.iter().chain(&self.done);
        all.clone()
            .position(|one| one == keyword)
            .unwrap_or(all.count())
    }

    /// The keyword after one in the cycle: none, each in order, none again.
    pub fn next(&self, keyword: &str) -> String {
        let all: Vec<&String> = self.open.iter().chain(&self.done).collect();
        match all.iter().position(|one| one.as_str() == keyword) {
            Some(at) => all
                .get(at + 1)
                .map(|one| (*one).clone())
                .unwrap_or_default(),
            None => all.first().map(|one| (*one).clone()).unwrap_or_default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Deadline,
    Scheduled,
}

/// What an item says besides what it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    None,
    DueToday,
    /// A deadline this many days off.
    In(i64),
    /// A deadline this many days past.
    Late(i64),
    /// Scheduled this many days ago and not done.
    Behind(i64),
}

impl Mark {
    pub fn text(self) -> String {
        match self {
            Self::None => String::new(),
            Self::DueToday => "▲ due today".to_owned(),
            Self::In(days) => format!("in {days} d"),
            Self::Late(days) => format!("▲ {days} d late"),
            Self::Behind(days) => format!("Sched. {days}×"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub day: Day,
    pub kind: Kind,
    pub file: String,
    pub line: usize,
    pub keyword: String,
    pub tier: usize,
    pub done: bool,
    pub title: String,
    pub tags: Vec<String>,
    pub start: Option<u16>,
    pub end: Option<u16>,
    pub mark: Mark,
}

/// The items of `days` days from `first`, for the headings of files: each file by its name.
/// `today` is where late and coming ones are shown, within `warn` days.
pub fn items(
    sources: &[(String, Vec<Entry>)],
    keywords: &Keywords,
    first: Day,
    days: i64,
    today: Day,
    warn: i64,
) -> Vec<Item> {
    let mut found: Vec<(Item, (u16, Kind, usize))> = Vec::new();
    for (file, entries) in sources {
        for entry in entries {
            let (keyword, title) = keywords.split(&entry.head);
            let done = keywords.is_done(keyword);
            let stamps = [
                (Kind::Scheduled, entry.scheduled),
                (Kind::Deadline, entry.deadline),
            ];
            for (kind, stamp) in stamps.into_iter().filter_map(|(k, s)| Some((k, s?))) {
                for day in (0..days).map(|n| first.plus(n)) {
                    let mark = match (stamp.falls_on(day), day == today, done) {
                        (true, true, false) if kind == Kind::Deadline => Mark::DueToday,
                        (true, ..) => Mark::None,
                        (false, true, false) if stamp.repeat.is_none() => {
                            let apart = stamp.day.0 - today.0;
                            match (kind, apart) {
                                (Kind::Deadline, 1..) if apart <= warn => Mark::In(apart),
                                (Kind::Deadline, ..=-1) => Mark::Late(-apart),
                                (Kind::Scheduled, ..=-1) => Mark::Behind(-apart),
                                _ => continue,
                            }
                        }
                        _ => continue,
                    };
                    let item = Item {
                        day,
                        kind,
                        file: file.clone(),
                        line: entry.line,
                        keyword: keyword.to_owned(),
                        tier: keywords.tier(keyword),
                        done,
                        title: title.to_owned(),
                        tags: entry.tags.clone(),
                        start: stamp.start,
                        end: stamp.end,
                        mark,
                    };
                    let timed = if mark == Mark::None {
                        stamp.start
                    } else {
                        None
                    };
                    let order = (timed.unwrap_or(u16::MAX), kind, keywords.rank(keyword));
                    found.push((item, order));
                }
            }
        }
    }
    found.sort_by(|(a, x), (b, y)| (a.day, x, &a.file, a.line).cmp(&(b.day, y, &b.file, b.line)));
    found.into_iter().map(|(item, _)| item).collect()
}

/// A date as typed: `2026-12-10`, `12-10`, `today`, `tomorrow`, `+3d`, `-1w`, `+2m`, `fri`
/// for the next Friday, `+2fri` for the second; then, as they may be, a time (`9:30` or
/// `09:00-10:00`) and a repeater (`+1w`) in any order. `base` is the date it is read from.
pub fn read_stamp(text: &str, today: Day, base: Option<&Stamp>) -> Result<Option<Stamp>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let mut stamp = Stamp {
        day: base.map_or(today, |stamp| stamp.day),
        start: None,
        end: None,
        repeat: None,
    };
    let mut dated = false;
    for part in text.split_whitespace() {
        let lower = part.to_lowercase();
        if let Some(day) = read_day(&lower, today, dated) {
            (stamp.day, dated) = (day, true);
        } else if let Some((from, to)) = lower.split_once('-').filter(|(f, _)| f.contains(':')) {
            let (start, end) = (clock(from), clock(to));
            if start.is_none() || end.is_none() {
                return Err(format!("not a time: {part}"));
            }
            (stamp.start, stamp.end) = (start, end);
        } else if lower.contains(':') {
            stamp.start = Some(clock(&lower).ok_or(format!("not a time: {part}"))?);
        } else if lower.starts_with('.') || (lower.starts_with('+') && dated) {
            stamp.repeat = Some(repeater(&lower).ok_or(format!("not a repeater: {part}"))?);
        } else {
            return Err(format!("not a date: {part}"));
        }
    }
    Ok(Some(stamp))
}

/// One word of a date. `dated` is set once a date was read, when `+1w` is a repeater.
fn read_day(word: &str, today: Day, dated: bool) -> Option<Day> {
    match word {
        "today" | "." => return Some(today),
        "tomorrow" => return Some(today.plus(1)),
        "yesterday" => return Some(today.plus(-1)),
        _ => {}
    }
    if let Some(day) = Day::from_iso(word) {
        return Some(day);
    }
    // `12-10`: the next such day from today.
    if let Some((month, day)) = word.split_once('-')
        && let (Ok(month), Ok(day)) = (month.parse::<i64>(), day.parse::<i64>())
    {
        let (year, _, _) = today.ymd();
        let this = Day::new(year, month, day)?;
        return Some(if this < today {
            Day::new(year + 1, month, day).unwrap_or(this)
        } else {
            this
        });
    }
    if let Some(index) = weekday_of(word) {
        let ahead = (index as i64 - today.weekday() as i64 - 1).rem_euclid(7) + 1;
        return Some(today.plus(ahead));
    }
    let (sign, rest) = match word.as_bytes().first()? {
        b'+' => (1, &word[1..]),
        b'-' => (-1, &word[1..]),
        _ => return None,
    };
    if dated && sign == 1 {
        return None;
    }
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let unit = &rest[digits.len()..];
    let count: i64 = digits.parse().unwrap_or(1);
    let from = today;
    match unit {
        "d" if !digits.is_empty() => Some(from.plus(sign * count)),
        "w" if !digits.is_empty() => Some(from.plus(sign * 7 * count)),
        "m" if !digits.is_empty() => Some(from.plus_months(sign * count)),
        "y" if !digits.is_empty() => Some(from.plus_months(sign * 12 * count)),
        // `+2fri`: the second Friday ahead.
        _ => {
            let index = weekday_of(unit)?;
            let ahead = (index as i64 - today.weekday() as i64 - 1).rem_euclid(7) + 1;
            Some(today.plus(sign * (ahead + 7 * (count - 1))))
        }
    }
}

fn weekday_of(word: &str) -> Option<usize> {
    WEEKDAY_NAMES.iter().position(|name| {
        let name = name.to_lowercase();
        word.len() >= 3 && name.starts_with(word)
    })
}

/// A heading line with its keyword put in the place of the one it has, or none.
pub fn with_keyword(line: &str, org: bool, keywords: &Keywords, to: &str) -> Option<String> {
    let mark = if org { '*' } else { '#' };
    let marks = line.chars().take_while(|&c| c == mark).count();
    let rest = &line[marks..];
    let body = rest.trim_start();
    let gap = &rest[..rest.len() - body.len()];
    let (_, tail) = keywords.split(body);
    let tail = match to.is_empty() {
        true => tail.to_owned(),
        false if tail.is_empty() => to.to_owned(),
        false => format!("{to} {tail}"),
    };
    Some(format!("{}{gap}{tail}", &line[..marks]))
}

/// One change of a text: the bytes from `start` to `end` become `with`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub start: usize,
    pub end: usize,
    pub with: String,
}

/// The start and end of each line, in bytes, the end before the line break.
fn spans(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    let mut start = 0;
    for piece in text.split_inclusive('\n') {
        let end = start + piece.trim_end_matches(['\n', '\r']).len();
        found.push((start, end));
        start += piece.len();
    }
    found
}

/// The heading a line is in or is: its line, from 0.
pub fn heading_at(text: &str, org: bool, line: usize) -> Option<usize> {
    let all = scan(text, org, true);
    all.iter()
        .rev()
        .find(|entry| entry.line <= line)
        .map(|e| e.line)
}

/// What to do to the heading of a line.
pub enum Edit<'a> {
    /// The keyword after the one it has, in the cycle.
    Cycle,
    /// This keyword, or none for ""; the one it has again takes it off.
    State(&'a str),
    /// The date, as typed; none for an empty answer.
    Date(Kind, &'a str),
}

/// The changes of a text that do an edit to the heading at a line.
pub fn change(
    text: &str,
    org: bool,
    line: usize,
    edit: &Edit,
    keywords: &Keywords,
    today: Day,
) -> Result<Vec<Change>, String> {
    let at = heading_at(text, org, line).ok_or("no heading here")?;
    let entry = scan(text, org, true)
        .into_iter()
        .find(|entry| entry.line == at)
        .ok_or("no heading here")?;
    let places = spans(text);
    let (start, end) = places[at];
    let mut changes = Vec::new();
    match edit {
        Edit::Cycle | Edit::State(_) => {
            let (current, _) = keywords.split(&entry.head);
            let to = match edit {
                Edit::State(to) if *to == current => String::new(),
                Edit::State(to) => (*to).to_owned(),
                _ => keywords.next(current),
            };
            let new = with_keyword(&text[start..end], org, keywords, &to).unwrap_or_default();
            if new != text[start..end] {
                changes.push(Change {
                    start,
                    end,
                    with: new,
                });
            }
        }
        Edit::Date(kind, typed) => {
            let old = match kind {
                Kind::Scheduled => entry.scheduled,
                Kind::Deadline => entry.deadline,
            };
            let new = read_stamp(typed, today, old.as_ref())?;
            let (mut scheduled, mut deadline) = (entry.scheduled, entry.deadline);
            match kind {
                Kind::Scheduled => scheduled = new,
                Kind::Deadline => deadline = new,
            }
            let line_text = plan_line(scheduled.as_ref(), deadline.as_ref());
            match (entry.plan, line_text) {
                (Some(plan), Some(with)) => {
                    let (from, to) = places[plan];
                    changes.push(Change {
                        start: from,
                        end: to,
                        with,
                    });
                }
                (Some(plan), None) => {
                    // The line and the break before it.
                    let to = places[plan].1;
                    changes.push(Change {
                        start: places[plan - 1].1,
                        end: to,
                        with: String::new(),
                    });
                }
                (None, Some(with)) => changes.push(Change {
                    start: end,
                    end,
                    with: format!("\n{with}"),
                }),
                (None, None) => {}
            }
        }
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(text: &str) -> Day {
        Day::from_iso(text).unwrap()
    }

    #[test]
    fn days_are_counted_named_and_numbered_by_week() {
        assert_eq!(day("1970-01-01").0, 0);
        assert_eq!(day("2026-12-02").weekday(), 2);
        assert_eq!(day("2026-12-02").week(), 49);
        assert_eq!(day("2026-12-02").week_start(), day("2026-11-30"));
        assert_eq!(day("2026-12-02").iso(), "2026-12-02");
        assert_eq!(day("2026-12-02").label(), "Wednesday 2 Dec");
        assert_eq!(day("2024-02-29").plus(1).iso(), "2024-03-01");
        assert_eq!(day("2026-01-31").plus_months(1).iso(), "2026-02-28");
        assert_eq!(Day::from_iso("2026-02-30"), None);
        assert_eq!(day("2026-01-01").week(), 1);
        assert_eq!(day("2021-01-03").week(), 53);
    }

    #[test]
    fn stamps_are_read_and_written_with_time_span_and_repeater() {
        let plain = Stamp::parse("<2026-12-10 Thu>").unwrap();
        assert_eq!(
            (plain.day, plain.start, plain.repeat),
            (day("2026-12-10"), None, None)
        );
        assert_eq!(plain.write(), "<2026-12-10 Thu>");
        let timed = Stamp::parse("<2026-12-10 09:00>").unwrap();
        assert_eq!(timed.start, Some(540));
        assert_eq!(timed.write(), "<2026-12-10 Thu 09:00>");
        let span = Stamp::parse("<2026-12-10 Thu 09:00-10:30 +2w>").unwrap();
        assert_eq!((span.start, span.end), (Some(540), Some(630)));
        assert_eq!(
            span.repeat,
            Some(Repeat {
                every: 2,
                unit: 'w'
            })
        );
        assert_eq!(span.write(), "<2026-12-10 Thu 09:00-10:30 +2w>");
        assert!(Stamp::parse("<nonsense>").is_none());
    }

    #[test]
    fn repeaters_fall_on_the_days_they_say() {
        let every = |text: &str| Stamp::parse(text).unwrap();
        let days = every("<2026-12-01 +1d>");
        assert!(days.falls_on(day("2026-12-05")) && !days.falls_on(day("2026-11-30")));
        let weeks = every("<2026-12-01 +2w>");
        assert!(weeks.falls_on(day("2026-12-15")) && !weeks.falls_on(day("2026-12-08")));
        let months = every("<2026-01-15 +1m>");
        assert!(months.falls_on(day("2026-12-15")) && !months.falls_on(day("2026-12-14")));
        let years = every("<2024-12-02 +1y>");
        assert!(years.falls_on(day("2026-12-02")) && !years.falls_on(day("2026-06-02")));
        assert!(!every("<2026-12-01>").falls_on(day("2026-12-02")));
    }

    #[test]
    fn headings_of_both_syntaxes_carry_keywords_tags_and_dates() {
        let md = "# Plan\n\n## TODO Write it :work:vyne:\nSCHEDULED: <2026-12-10 Thu> DEADLINE: <2026-12-12 Sat 09:00>\ntext\n\n```\n## TODO not a heading\n```\n### Plain\n#### DONE Done\nDEADLINE: <2026-12-01 Tue>\n";
        let found = scan(md, false, false);
        let lines: Vec<_> = found
            .iter()
            .map(|e| (e.line, e.level, &e.head[..]))
            .collect();
        assert_eq!(lines, [(2, 2, "TODO Write it"), (10, 4, "DONE Done")]);
        assert_eq!(found[0].tags, ["work", "vyne"]);
        assert_eq!(found[0].scheduled.unwrap().day, day("2026-12-10"));
        assert_eq!(found[0].deadline.unwrap().start, Some(540));
        assert_eq!(found[0].plan, Some(3));
        assert_eq!(scan(md, false, true).len(), 4);
        let org = "#+TITLE: x\n* NEXT Release :vyne:\nDEADLINE: <2026-12-04 Fri>\n** TODO Notes\n#+BEGIN_SRC\n* TODO inside\n#+END_SRC\nSCHEDULED: <2026-12-03>\n";
        let found = scan(org, true, false);
        let lines: Vec<_> = found
            .iter()
            .map(|e| (e.line, e.level, &e.head[..]))
            .collect();
        assert_eq!(lines, [(1, 1, "NEXT Release"), (3, 2, "TODO Notes")]);
        assert!(found[0].deadline.is_some() && found[1].scheduled.is_none());
        // A `#` heading is not Org's, and a front matter's comment is not a heading.
        assert!(scan("---\n# c\n---\n# TODO a\n", false, false).len() == 1);
        assert!(scan("# TODO x\n", true, false).is_empty());
    }

    #[test]
    fn keywords_are_split_by_the_bar_and_cycled() {
        let keywords = Keywords::default();
        assert_eq!(keywords.split("TODO Write it"), ("TODO", "Write it"));
        assert_eq!(keywords.split("Write TODO"), ("", "Write TODO"));
        assert!(keywords.is_done("DONE") && !keywords.is_done("NEXT"));
        assert_eq!(keywords.next(""), "TODO");
        assert_eq!(keywords.next("TODO"), "NEXT");
        assert_eq!(keywords.next("NEXT"), "DONE");
        assert_eq!(keywords.next("DONE"), "");
        assert_eq!(Keywords::parse("A B C").done, ["C"]);
        assert_eq!(keywords.tier("TODO"), 0);
        assert_eq!(keywords.tier("NEXT"), 1);
        assert_eq!(keywords.tier("DONE"), 2);
    }

    #[test]
    fn a_date_is_read_in_every_form() {
        let today = day("2026-12-02"); // a Wednesday
        let read = |text: &str| read_stamp(text, today, None).unwrap().map(|s| s.day.iso());
        assert_eq!(read("2026-12-10").as_deref(), Some("2026-12-10"));
        assert_eq!(read("12-10").as_deref(), Some("2026-12-10"));
        assert_eq!(read("01-05").as_deref(), Some("2027-01-05"));
        assert_eq!(read("today").as_deref(), Some("2026-12-02"));
        assert_eq!(read("tomorrow").as_deref(), Some("2026-12-03"));
        assert_eq!(read("+3d").as_deref(), Some("2026-12-05"));
        assert_eq!(read("-1w").as_deref(), Some("2026-11-25"));
        assert_eq!(read("+1m").as_deref(), Some("2027-01-02"));
        assert_eq!(read("fri").as_deref(), Some("2026-12-04"));
        assert_eq!(read("wed").as_deref(), Some("2026-12-09"));
        assert_eq!(read("+2fri").as_deref(), Some("2026-12-11"));
        assert_eq!(read(""), None);
        assert!(read_stamp("banana", today, None).is_err());
        let full = read_stamp("fri 9:30-10:00 +1w", today, None)
            .unwrap()
            .unwrap();
        assert_eq!((full.start, full.end), (Some(570), Some(600)));
        assert_eq!(
            full.repeat,
            Some(Repeat {
                every: 1,
                unit: 'w'
            })
        );
    }

    fn week_of(text: &str, org: bool) -> Vec<Item> {
        let sources = vec![("plan".to_owned(), scan(text, org, false))];
        items(
            &sources,
            &Keywords::default(),
            day("2026-11-30"),
            7,
            day("2026-12-02"),
            14,
        )
    }

    #[test]
    fn the_week_lists_scheduled_deadlines_repeaters_late_and_coming_ones_in_order() {
        let text = "\
# TODO Plain scheduled
SCHEDULED: <2026-12-03 Thu>
# NEXT Timed
SCHEDULED: <2026-12-03 Thu 08:00>
# TODO Deadline same day
DEADLINE: <2026-12-03 Thu>
# DONE Finished
SCHEDULED: <2026-12-01 Tue>
# TODO Today's deadline
DEADLINE: <2026-12-02 Wed>
# TODO Soon
DEADLINE: <2026-12-05 Sat>
# TODO Far
DEADLINE: <2027-03-01 Mon>
# TODO Late
DEADLINE: <2026-11-28 Sat>
# TODO Behind
SCHEDULED: <2026-11-30 Mon>
# DONE Late but done
DEADLINE: <2026-11-20 Fri>
# TODO Weekly
SCHEDULED: <2026-11-25 Wed +1w>
";
        let all = week_of(text, false);
        let on = |iso: &str| -> Vec<(String, Mark)> {
            all.iter()
                .filter(|item| item.day == day(iso))
                .map(|item| (item.title.clone(), item.mark))
                .collect()
        };
        assert_eq!(on("2026-12-01"), [("Finished".into(), Mark::None)]);
        let titled = |name: &str, mark| (name.to_owned(), mark);
        // Today: due today, then the late and coming ones, by kind and keyword.
        assert_eq!(
            on("2026-12-02"),
            [
                titled("Deadline same day", Mark::In(1)),
                titled("Today's deadline", Mark::DueToday),
                titled("Soon", Mark::In(3)),
                titled("Late", Mark::Late(4)),
                titled("Behind", Mark::Behind(2)),
                titled("Weekly", Mark::None),
            ]
        );
        // The 3rd: the timed one first, then deadlines before scheduled.
        assert_eq!(
            on("2026-12-03"),
            [
                titled("Timed", Mark::None),
                titled("Deadline same day", Mark::None),
                titled("Plain scheduled", Mark::None),
            ]
        );
        assert_eq!(on("2026-12-05"), [titled("Soon", Mark::None)]);
        assert_eq!(Mark::In(2).text(), "in 2 d");
        assert_eq!(Mark::Behind(2).text(), "Sched. 2×");
        assert_eq!(Mark::DueToday.text(), "▲ due today");
        assert_eq!(Mark::Late(4).text(), "▲ 4 d late");
        assert!(all.iter().all(|item| item.title != "Far"));
        assert!(all.iter().all(|item| item.title != "Late but done"));
    }

    fn changed(text: &str, line: usize, edit: &Edit) -> String {
        let mut out = text.to_owned();
        let today = day("2026-12-02");
        let mut all = change(text, false, line, edit, &Keywords::default(), today).unwrap();
        all.sort_by_key(|c| std::cmp::Reverse(c.start));
        for one in all {
            out.replace_range(one.start..one.end, &one.with);
        }
        out
    }

    #[test]
    fn editing_a_heading_changes_its_keyword_and_its_date_line() {
        let text = "# Title\n## Task :a:\nbody\n## Other\nSCHEDULED: <2026-12-10 Thu>\n";
        assert_eq!(
            changed(text, 2, &Edit::Cycle),
            "# Title\n## TODO Task :a:\nbody\n## Other\nSCHEDULED: <2026-12-10 Thu>\n"
        );
        assert_eq!(
            changed(text, 1, &Edit::Date(Kind::Deadline, "fri")),
            "# Title\n## Task :a:\nDEADLINE: <2026-12-04 Fri>\nbody\n## Other\nSCHEDULED: <2026-12-10 Thu>\n"
        );
        assert_eq!(
            changed(text, 3, &Edit::Date(Kind::Deadline, "12-12")),
            "# Title\n## Task :a:\nbody\n## Other\nSCHEDULED: <2026-12-10 Thu> DEADLINE: <2026-12-12 Sat>\n"
        );
        assert_eq!(
            changed(text, 3, &Edit::Date(Kind::Scheduled, "")),
            "# Title\n## Task :a:\nbody\n## Other\n"
        );
        assert_eq!(changed("## DONE x\n", 0, &Edit::State("DONE")), "## x\n");
        assert_eq!(
            changed("## NEXT x\n", 0, &Edit::State("DONE")),
            "## DONE x\n"
        );
        assert_eq!(changed("## DONE x\n", 0, &Edit::Cycle), "## x\n");
        assert!(
            change(
                "no heading",
                false,
                0,
                &Edit::Cycle,
                &Keywords::default(),
                day("2026-12-02")
            )
            .is_err()
        );
    }
}
