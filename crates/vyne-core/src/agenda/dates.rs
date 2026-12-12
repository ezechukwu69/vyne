//! Dates as a person types them, such as `6pm monday`, `06:00 21/12` or `in 2 weeks`.

use super::{Day, MONTHS, Repeat, Stamp, WEEKDAY_NAMES, repeater};

const MONTH_NAMES: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
const COUNTS: [&str; 11] = [
    "a", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
];
/// Words that say nothing the rest does not.
const FILLERS: [&str; 10] = [
    "on", "by", "the", "of", "in", "due", "this", "from", "now", "and",
];

/// The dates an answer may be read as, the likeliest first: two if it has a day and a
/// month that could be either way round (`3/4`), none if it is empty. A time, a weekday, a
/// date and a repeater may come in any order; `base` is the date there was, whose day is
/// kept when only a time is given.
pub fn read_stamps(text: &str, today: Day, base: Option<&Stamp>) -> Result<Vec<Stamp>, String> {
    let words = words(text);
    if words.is_empty() || words == ["no", "date"] {
        return Ok(Vec::new());
    }
    let mut found = vec![read(&words, today, base, false)?];
    if let Ok(other) = read(&words, today, base, true)
        && other != found[0]
    {
        found.push(other);
    }
    Ok(found)
}

/// The first of [`read_stamps`], or `None` for an empty answer.
pub fn read_stamp(text: &str, today: Day, base: Option<&Stamp>) -> Result<Option<Stamp>, String> {
    Ok(read_stamps(text, today, base)?.into_iter().next())
}

/// The words of an answer in lower case, with the parts of a span of time together and a
/// day apart from the name of its month.
fn words(text: &str) -> Vec<String> {
    let text = text.to_lowercase().replace(['–', '—'], "-");
    let text = text.replace([',', ';', '<', '>', '[', ']', '(', ')'], " ");
    let text = text.replace("a.m.", "am").replace("p.m.", "pm");
    let mut words: Vec<String> = Vec::new();
    let mut joined = false;
    for word in text.split_whitespace() {
        if word == "to" || word == "until" || word.chars().all(|c| c == '-') {
            // Of a span: `6pm - 8pm`, `9 to 10:30`.
            if let Some(last) = words.last_mut() {
                last.push('-');
                joined = true;
            }
            continue;
        }
        // `6 pm`, and the end of `6 pm-8 pm`.
        let meridiem = ["am", "pm"].iter().any(|m| {
            word.strip_prefix(m)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
        });
        let last = words.last_mut();
        let last = last
            .filter(|last| joined || (meridiem && last.ends_with(|c: char| c.is_ascii_digit())));
        joined = false;
        if let Some(last) = last {
            last.push_str(word);
        } else if let Some(parts) = named_month(word) {
            words.extend(parts);
        } else {
            words.push(word.to_owned());
        }
    }
    words
}

/// The parts of a date in one word that names its month: `21dec`, `21-dec-2026`.
fn named_month(word: &str) -> Option<Vec<String>> {
    let letter = |c: char| c.is_ascii_alphabetic();
    let start = word.find(letter)?;
    let end = start
        + word[start..]
            .find(|c| !letter(c))
            .unwrap_or(word.len() - start);
    let (before, name, after) = (&word[..start], &word[start..end], &word[end..]);
    month_of(name)?;
    let number = |text: &str| text.trim_matches(['-', '/', '.']).to_owned();
    let parts = [number(before), name.to_owned(), number(after)];
    let whole = |part: &&String| !part.is_empty();
    parts
        .iter()
        .filter(whole)
        .all(|part| part == name || part.bytes().all(|b| b.is_ascii_digit()))
        .then(|| parts.into_iter().filter(|part| !part.is_empty()).collect())
}

/// What the words of an answer said.
#[derive(Default)]
struct Said {
    day: Option<Day>,
    weekday: Option<usize>,
    /// Weeks from this one.
    weeks: Option<i64>,
    month: Option<i64>,
    of_month: Option<i64>,
    year: Option<i64>,
    time: Option<(u16, Option<u16>)>,
    repeat: Option<Repeat>,
}

impl Said {
    fn dated(&self) -> bool {
        self.day.is_some()
            || self.weekday.is_some()
            || self.weeks.is_some()
            || self.month.is_some()
            || self.of_month.is_some()
    }

    /// A day that a word is, if no other word was a different one.
    fn on(&mut self, day: Day) -> Result<(), String> {
        match self.day.replace(day) {
            Some(other) if other != day => {
                Err(format!("two dates: {} and {}", other.short(), day.short()))
            }
            _ => Ok(()),
        }
    }

    /// The day a date without a month or a year is: the next such day from today.
    fn the_day(&self, today: Day) -> Result<Option<Day>, String> {
        let no_day = || "there is no such day".to_owned();
        if let Some(month) = self.month {
            let day = self.of_month.unwrap_or(1);
            let found = match self.year {
                Some(year) => Day::new(year, month, day),
                None => next_on(month, day, today),
            };
            return found.ok_or_else(no_day).map(Some);
        }
        let Some(day) = self.of_month else {
            return Ok(None);
        };
        let (year, month, _) = today.ymd();
        let ahead = (0..12).find_map(|more| {
            let months = month - 1 + more;
            Day::new(year + months / 12, months % 12 + 1, day).filter(|&found| found >= today)
        });
        ahead.ok_or_else(no_day).map(Some)
    }
}

fn read(words: &[String], today: Day, base: Option<&Stamp>, swap: bool) -> Result<Stamp, String> {
    let from = base.map_or(today, |stamp| stamp.day);
    let mut said = Said::default();
    let mut left = words.iter().map(String::as_str).peekable();
    while let Some(word) = left.next() {
        let no_date = || format!("not a date: {word}");
        let at = word == "at" || word.starts_with('@');
        let word = word.strip_prefix('@').unwrap_or(word);
        if at {
            // `at 6`; a time that says it is one is read below.
            let hour = if word == "at" {
                left.peek().copied()
            } else {
                Some(word)
            };
            let hour = hour.and_then(|hour| hour.parse::<u16>().ok());
            if let Some(hour) = hour.filter(|&hour| hour < 24) {
                said.time = Some((hour * 60, None));
                if word == "at" {
                    left.next();
                }
                continue;
            }
            if word == "at" || word.is_empty() {
                continue;
            }
        }
        if FILLERS.contains(&word) {
            continue;
        }
        if let Some(time) = span(word) {
            said.time = Some(time);
            continue;
        }
        if said.dated() && word.starts_with(['+', '.']) && word != "." {
            let wrong = || format!("not a repeater: {word}");
            said.repeat = Some(repeater(word).ok_or_else(wrong)?);
            continue;
        }
        if word.contains(':') {
            return Err(format!("not a time: {word}"));
        }
        if let Some(day) = named(word, today) {
            said.on(day)?;
        } else if let Some(day) = numeric(word, today, swap) {
            said.on(day)?;
        } else if let Some(index) = weekday_of(word) {
            said.weekday = Some(index);
        } else if let Some(month) = month_of(word) {
            said.month = Some(month);
        } else if word == "next" {
            let what = left.next().ok_or_else(no_date)?;
            match (weekday_of(what), what) {
                (Some(index), _) => (said.weekday, said.weeks) = (Some(index), Some(1)),
                (_, "week") => said.weeks = Some(1),
                (_, "month") => said.on(today.plus_months(1))?,
                (_, "year") => said.on(today.plus_months(12))?,
                _ => return Err(format!("not a date: next {what}")),
            }
        } else if let Some((count, unit)) = counted(word, &mut left) {
            shift(&mut said, word, count, unit, today, from).ok_or_else(no_date)??;
        } else {
            let ordinal = ["st", "nd", "rd", "th"]
                .iter()
                .find_map(|end| word.strip_suffix(end));
            let number = ordinal.unwrap_or(word);
            let digits = !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit());
            match number.parse::<i64>().ok().filter(|_| digits) {
                Some(year) if number.len() == 4 && said.month.is_some() => said.year = Some(year),
                Some(day) if (1..=31).contains(&day) => said.of_month = Some(day),
                _ => return Err(no_date()),
            }
        }
    }
    if let Some(day) = said.the_day(today)? {
        said.on(day)?;
    }
    let day = match (said.day, said.weekday, said.weeks) {
        (Some(day), _, _) => day,
        (None, Some(index), Some(weeks)) => today.week_start().plus(7 * weeks + index as i64),
        (None, Some(index), None) => next_weekday(index, today),
        (None, None, Some(weeks)) => today.plus(7 * weeks),
        (None, None, None) => from,
    };
    Ok(Stamp {
        day,
        start: said.time.map(|(start, _)| start),
        end: said.time.and_then(|(_, end)| end),
        repeat: said.repeat,
    })
}

/// A count and what is counted: `3d`, `+3d`, `-1w`, `+2fri`, `3 days`, `two weeks`.
fn counted<'a>(
    word: &'a str,
    left: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>,
) -> Option<(i64, &'a str)> {
    let bare = word.trim_start_matches(['+', '-']);
    let digits = bare.len() - bare.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (number, unit) = bare.split_at(digits);
    let sign = if word.starts_with('-') { -1 } else { 1 };
    let signed = bare.len() < word.len();
    let count = match number {
        "" if signed => 1,
        "" if word == "an" => 1,
        "" => COUNTS.iter().position(|name| *name == word)?.max(1) as i64,
        number => number
            .parse::<i64>()
            .ok()
            .filter(|&count| count < 100_000)?,
    };
    // Letters straight after the number, or the next word.
    if !unit.is_empty() && (signed || !number.is_empty()) {
        return unit_of(unit)
            .or_else(|| weekday_of(unit).filter(|_| signed).map(|_| unit))
            .map(|unit| (sign * count, unit));
    }
    if let Some(unit) = left.peek().and_then(|next| unit_of(next)) {
        left.next();
        return Some((sign * count, unit));
    }
    (signed && !number.is_empty()).then_some((sign * count, "d"))
}

fn unit_of(word: &str) -> Option<&'static str> {
    Some(match word {
        "d" | "day" | "days" => "d",
        "w" | "week" | "weeks" => "w",
        "m" | "month" | "months" => "m",
        "y" | "year" | "years" => "y",
        _ => return None,
    })
}

/// Moves the day by what was counted: from today, or with two signs (`++2d`) from the
/// date there was. `None` if it is not a unit.
fn shift(
    said: &mut Said,
    word: &str,
    count: i64,
    unit: &str,
    today: Day,
    from: Day,
) -> Option<Result<(), String>> {
    let twice = word.starts_with("++") || word.starts_with("--");
    let start = if twice { from } else { today };
    Some(match unit {
        "d" => said.on(start.plus(count)),
        "w" if twice => said.on(start.plus(7 * count)),
        "w" => {
            said.weeks = Some(count);
            Ok(())
        }
        "m" => said.on(start.plus_months(count)),
        "y" => said.on(start.plus_months(12 * count)),
        // `+2fri`: the second Friday ahead; `-fri`: the last one.
        name => {
            let next = next_weekday(weekday_of(name)?, start);
            let weeks = if count > 0 { count - 1 } else { count };
            // The weekday of today itself is a week away both ways.
            let same = count < 0 && next == start.plus(7);
            said.on(next.plus(7 * (weeks - i64::from(same))))
        }
    })
}

/// A day that has a name of its own.
fn named(word: &str, today: Day) -> Option<Day> {
    let short = |name: &str| word.len() >= 3 && name.starts_with(word);
    match word {
        "." | "tonight" => Some(today),
        "tmr" | "tmrw" => Some(today.plus(1)),
        _ if short("today") => Some(today),
        _ if short("tomorrow") => Some(today.plus(1)),
        _ if short("yesterday") => Some(today.plus(-1)),
        _ => None,
    }
}

/// `2026-12-21`, `21/12`, `21.12.2026`, `12-21`. Without a year it is the next such day.
/// Of two numbers the month is first with `-`, as in the whole date, and the day with `/`
/// and `.`; the other way round if `swap`, or if only that is a date.
fn numeric(word: &str, today: Day, swap: bool) -> Option<Day> {
    let separator = word.chars().find(|c| "-/.".contains(*c))?;
    let word = word.strip_suffix('.').unwrap_or(word);
    let parts: Vec<&str> = word.split(separator).collect();
    let digits =
        |part: &&str| (1..=4).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit());
    if !parts.iter().all(digits) {
        return None;
    }
    let number: Vec<i64> = parts.iter().filter_map(|part| part.parse().ok()).collect();
    let year = |at: usize| number[at] + if parts[at].len() <= 2 { 2000 } else { 0 };
    let make = |year: Option<i64>, month: i64, day: i64| match year {
        Some(year) => Day::new(year, month, day),
        None => next_on(month, day, today),
    };
    let (year, month, day) = match number[..] {
        [_, month, day] if parts[0].len() == 4 => return Day::new(number[0], month, day),
        [_, month, day] if separator == '-' && parts[2].len() <= 2 => (Some(year(0)), month, day),
        [day, month, _] => (Some(year(2)), month, day),
        [month, day] if separator == '-' => (None, month, day),
        [day, month] => (None, month, day),
        _ => return None,
    };
    let (usual, other) = (make(year, month, day), make(year, day, month));
    if swap {
        other.or(usual)
    } else {
        usual.or(other)
    }
}

/// The next day of this month and day of the month, today included. The 29th of February
/// may be eight years off.
fn next_on(month: i64, day: i64, today: Day) -> Option<Day> {
    let (year, _, _) = today.ymd();
    (year..=year + 8).find_map(|year| Day::new(year, month, day).filter(|&found| found >= today))
}

/// The next such weekday, a week away if today is one.
fn next_weekday(index: usize, today: Day) -> Day {
    today.plus((index as i64 - today.weekday() as i64 - 1).rem_euclid(7) + 1)
}

fn weekday_of(word: &str) -> Option<usize> {
    WEEKDAY_NAMES
        .iter()
        .position(|name| word.len() >= 3 && name.to_lowercase().starts_with(word))
}

fn month_of(word: &str) -> Option<i64> {
    let at = MONTH_NAMES
        .iter()
        .position(|name| word.len() >= MONTHS[0].len() && name.starts_with(word))?;
    Some(at as i64 + 1)
}

/// A time of day and perhaps when it ends: `18:00`, `6pm`, `6.30pm`, `18h`, `noon`,
/// `9:00-10:30`, `6-8pm`, `11am+2:15`.
fn span(word: &str) -> Option<(u16, Option<u16>)> {
    if let Some(start) = time(word, None) {
        return Some((start, None));
    }
    if let Some((from, length)) = word.split_once('+') {
        let start = time(from, None)?;
        let (hours, minutes) = length.split_once([':', 'h']).unwrap_or((length, ""));
        let minutes = if minutes.is_empty() { "0" } else { minutes };
        let (hours, minutes): (u16, u16) = (hours.parse().ok()?, minutes.parse().ok()?);
        let length = (hours < 24 && minutes < 60).then(|| hours * 60 + minutes)?;
        return Some((start, Some((start + length) % (24 * 60))));
    }
    let (from, to) = word.split_once('-')?;
    let to = to.trim_start_matches('-');
    let (start, end) = (time(from, None), time(to, None));
    // One of them must say that it is a time; the other may be a bare hour.
    let bare = |text: &str| text.parse::<u16>().ok().filter(|&hour| hour < 24);
    match (start, end) {
        (Some(start), Some(end)) => Some((start, Some(end))),
        (Some(start), None) => {
            let hour = bare(to)? * 60;
            // `6pm-8` ends in the evening.
            let late = hour <= start && hour < 12 * 60 && hour + 12 * 60 > start;
            Some((start, Some(if late { hour + 12 * 60 } else { hour })))
        }
        (None, Some(end)) => {
            // `6-8pm` begins in the evening, `11-1pm` in the morning.
            let half = to
                .ends_with("pm")
                .then_some("pm")
                .or(to.ends_with("am").then_some("am"));
            let start = match half {
                Some(half) => time(from, Some(half)).filter(|&start| start < end),
                None => None,
            };
            Some((start.or_else(|| Some(bare(from)? * 60))?, Some(end)))
        }
        (None, None) => None,
    }
}

/// One time of day, which must show that it is one unless `half` (`am` or `pm`) is given.
fn time(word: &str, half: Option<&str>) -> Option<u16> {
    match word {
        "noon" | "midday" => return Some(12 * 60),
        "midnight" => return Some(0),
        _ => {}
    }
    let own = ["am", "pm"].into_iter().find(|half| word.ends_with(half));
    let clock = own.map_or(word, |_| &word[..word.len() - 2]);
    let half = own.or(half);
    let marks: &[char] = if half.is_some() {
        &[':', '.']
    } else {
        &[':', 'h']
    };
    let (hours, minutes) = match clock.split_once(marks) {
        Some((hours, "")) if clock.ends_with('h') => (hours, "0"),
        Some((hours, minutes)) => (hours, minutes),
        None if half.is_some() => (clock, "0"),
        None => return None,
    };
    let digits = |text: &str| {
        !text.is_empty() && text.len() <= 2 && text.bytes().all(|b| b.is_ascii_digit())
    };
    if !digits(hours) || !digits(minutes) {
        return None;
    }
    let (hours, minutes): (u16, u16) = (hours.parse().ok()?, minutes.parse().ok()?);
    let hours = match half {
        Some(_) if !(1..=12).contains(&hours) => return None,
        Some("pm") => hours % 12 + 12,
        Some(_) => hours % 12,
        None => hours,
    };
    (hours < 24 && minutes < 60).then(|| hours * 60 + minutes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What an answer reads as on Saturday 12 December 2026.
    fn read(text: &str) -> String {
        let today = Day::from_iso("2026-12-12").unwrap();
        match read_stamps(text, today, None) {
            Ok(found) => {
                let found: Vec<String> = found.iter().map(Stamp::write).collect();
                found.join(" ").replace(['<', '>'], "")
            }
            Err(why) => why,
        }
    }

    #[test]
    fn a_date_is_read_however_it_is_typed() {
        for (typed, wanted) in [
            // A time and a day, in either order.
            ("6pm Monday", "2026-12-14 Mon 18:00"),
            ("monday 6pm", "2026-12-14 Mon 18:00"),
            ("Mon at 6 PM", "2026-12-14 Mon 18:00"),
            ("monday, 6:30 p.m.", "2026-12-14 Mon 18:30"),
            ("6.30pm mon", "2026-12-14 Mon 18:30"),
            ("at 18 on monday", "2026-12-14 Mon 18:00"),
            ("@9 tue", "2026-12-15 Tue 09:00"),
            ("@6pm tue", "2026-12-15 Tue 18:00"),
            ("06:00 21/12", "2026-12-21 Mon 06:00"),
            ("21/12 06:00", "2026-12-21 Mon 06:00"),
            ("21/12 18h30", "2026-12-21 Mon 18:30"),
            ("noon tomorrow", "2026-12-13 Sun 12:00"),
            ("12am sun", "2026-12-13 Sun 00:00"),
            ("12pm sun", "2026-12-13 Sun 12:00"),
            ("6pm", "2026-12-12 Sat 18:00"),
            // Spans.
            ("mon 6-8pm", "2026-12-14 Mon 18:00-20:00"),
            ("mon 11-1pm", "2026-12-14 Mon 11:00-13:00"),
            ("mon 6pm-8", "2026-12-14 Mon 18:00-20:00"),
            ("mon 6 pm - 8 pm", "2026-12-14 Mon 18:00-20:00"),
            ("from 9 to 10:30 mon", "2026-12-14 Mon 09:00-10:30"),
            ("11am+2:15 mon", "2026-12-14 Mon 11:00-13:15"),
            ("11am--1:15pm mon", "2026-12-14 Mon 11:00-13:15"),
            // Dates in numbers.
            ("12/12", "2026-12-12 Sat"),
            ("21/12", "2026-12-21 Mon"),
            ("12/21", "2026-12-21 Mon"),
            ("21-12", "2026-12-21 Mon"),
            ("21.12.", "2026-12-21 Mon"),
            ("21/12/2026", "2026-12-21 Mon"),
            ("21/12/27", "2027-12-21 Tue"),
            ("21-12-2026", "2026-12-21 Mon"),
            ("2026/12/21", "2026-12-21 Mon"),
            ("26-12-21", "2026-12-21 Mon"),
            ("11/12", "2027-12-11 Sat 2027-11-12 Fri"),
            ("3/4", "2027-04-03 Sat 2027-03-04 Thu"),
            ("3-4", "2027-03-04 Thu 2027-04-03 Sat"),
            ("29/2", "2028-02-29 Tue"),
            // With the month's name.
            ("21 Dec", "2026-12-21 Mon"),
            ("Dec 21st, 2027", "2027-12-21 Tue"),
            ("the 21st of december", "2026-12-21 Mon"),
            ("21dec 9:00", "2026-12-21 Mon 09:00"),
            ("21-Dec-2026", "2026-12-21 Mon"),
            ("mon 4 jan", "2027-01-04 Mon"),
            ("may 2027", "2027-05-01 Sat"),
            ("the 5th", "2027-01-05 Tue"),
            ("14", "2026-12-14 Mon"),
            ("31", "2026-12-31 Thu"),
            // In words.
            ("Tomorrow", "2026-12-13 Sun"),
            ("tom 8am", "2026-12-13 Sun 08:00"),
            ("tonight 8pm", "2026-12-12 Sat 20:00"),
            ("next week", "2026-12-19 Sat"),
            ("next monday", "2026-12-14 Mon"),
            ("next friday", "2026-12-18 Fri"),
            ("monday next week", "2026-12-14 Mon"),
            ("next month", "2027-01-12 Tue"),
            ("in 3 days", "2026-12-15 Tue"),
            ("in two weeks", "2026-12-26 Sat"),
            ("a month from now", "2027-01-12 Tue"),
            ("friday in 2 weeks", "2026-12-25 Fri"),
            // As Org and Vyne have them.
            ("+3d", "2026-12-15 Tue"),
            ("+4", "2026-12-16 Wed"),
            ("-1w", "2026-12-05 Sat"),
            ("+2tue", "2026-12-22 Tue"),
            ("-fri", "2026-12-11 Fri"),
            ("-sat", "2026-12-05 Sat"),
            (".", "2026-12-12 Sat"),
            ("mon 9:00-10:00 +1w", "2026-12-14 Mon 09:00-10:00 +1w"),
            ("<2026-12-14 Mon 18:00 +1w>", "2026-12-14 Mon 18:00 +1w"),
            ("", ""),
            ("No date", ""),
            // The same day said twice is one, two days are not.
            ("12/12 today", "2026-12-12 Sat"),
            ("12/12 tomorrow", "two dates: 12 Dec and 13 Dec"),
            ("banana", "not a date: banana"),
            ("25:00", "not a time: 25:00"),
            ("13pm mon", "not a date: 13pm"),
            ("31/2", "not a date: 31/2"),
            ("feb 30", "there is no such day"),
            ("mon +1x", "not a repeater: +1x"),
            ("next", "not a date: next"),
            ("-", "-"),
            (
                "+99999999999999999999d",
                "not a date: +99999999999999999999d",
            ),
            ("é 🦀", "not a date: é"),
        ] {
            if typed == "-" {
                read(typed);
                continue;
            }
            assert_eq!(read(typed), wanted, "{typed}");
        }
    }

    #[test]
    fn what_is_not_said_is_kept_from_the_date_there_was() {
        let day = |text| Day::from_iso(text).unwrap();
        let old = Stamp::parse("<2026-12-21 Mon 09:00>").unwrap();
        let read = |text| {
            let found = read_stamp(text, day("2026-12-12"), Some(&old));
            found.unwrap().unwrap().write()
        };
        assert_eq!(read("6pm"), "<2026-12-21 Mon 18:00>");
        assert_eq!(read("++2d"), "<2026-12-23 Wed>");
        assert_eq!(read("--1w"), "<2026-12-14 Mon>");
        assert_eq!(read("+2d"), "<2026-12-14 Mon>");
    }
}
