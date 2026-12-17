//! A terminal's copy mode: a cursor over the scrollback and the screen taken together,
//! moved as Vim moves one, with a selection and a search. It works on text only, so the
//! server can keep it where the emulator is and the tests need no terminal.

use super::Cell;

/// A place in the text: a row from the oldest of the scrollback, and a cell of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pos {
    pub row: usize,
    pub col: usize,
}

/// What a selection takes: the characters between its ends, or whole rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Chars,
    Lines,
}

/// Where the copy cursor goes. `bool` is for the WORD form, which only blanks end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Left,
    Right,
    Up,
    Down,
    /// `w` and `W`.
    Word(bool),
    /// `b` and `B`.
    Back(bool),
    /// `e` and `E`.
    End(bool),
    /// `0`.
    LineStart,
    /// `^`.
    FirstNonBlank,
    /// `$`.
    LineEnd,
    /// `gg`.
    Top,
    /// `G`.
    Bottom,
    /// `H`, `M` and `L`.
    ViewTop,
    ViewMiddle,
    ViewBottom,
    /// `C-u`, `C-d`, `C-b` and `C-f`: the view moves with the cursor.
    HalfUp,
    HalfDown,
    PageUp,
    PageDown,
    /// `[[` and `]]`: the row of the previous or the next shell prompt.
    PrevPrompt,
    NextPrompt,
}

/// What a client needs to draw copy mode, counted from the top of the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    pub row: usize,
    pub col: usize,
    /// The other end of the selection, which may be above or below the view.
    pub mark: Option<(isize, usize)>,
    pub kind: Kind,
}

/// The text of a row as copy mode reads it: the blanks at its end are not there to move to.
#[must_use]
pub fn chars_of(cells: &[Cell]) -> Vec<char> {
    let mut chars: Vec<char> = cells.iter().map(|cell| cell.ch).collect();
    while chars.last().is_some_and(|ch| matches!(ch, ' ' | '\0')) {
        chars.pop();
    }
    chars
}

#[derive(Clone, Debug)]
pub struct CopyMode {
    lines: Vec<Vec<char>>,
    /// How many rows are scrollback: the screen is the rows after them.
    history: usize,
    rows: usize,
    cursor: Pos,
    /// The column vertical moves aim for, as in Vim.
    want: usize,
    mark: Option<(Pos, Kind)>,
    /// The row at the top of the view.
    top: usize,
    searched: Option<(String, bool)>,
    /// The rows shell prompts began on, in order.
    prompts: Vec<usize>,
}

impl CopyMode {
    /// Copy mode over these rows, the last `rows` of which are the screen, with the
    /// cursor at `at` of it.
    #[must_use]
    pub fn new(lines: Vec<Vec<char>>, rows: usize, at: Pos) -> Self {
        let history = lines.len().saturating_sub(rows);
        let row = (history + at.row).min(lines.len().saturating_sub(1));
        let mut mode = Self {
            lines,
            history,
            rows,
            cursor: Pos { row, col: at.col },
            want: at.col,
            mark: None,
            top: history,
            searched: None,
            prompts: Vec::new(),
        };
        mode.cursor.col = mode.cursor.col.min(mode.last_col(row));
        mode
    }

    /// Tells it where the shell prompts are, for `[[` and `]]`.
    #[must_use]
    pub fn with_prompts(mut self, prompts: Vec<usize>) -> Self {
        self.prompts = prompts;
        self
    }

    fn last_col(&self, row: usize) -> usize {
        self.lines[row].len().saturating_sub(1)
    }

    /// How far back the view is from the live screen.
    #[must_use]
    pub fn offset(&self) -> usize {
        self.history - self.top
    }

    #[must_use]
    pub fn view(&self) -> View {
        View {
            row: self.cursor.row - self.top,
            col: self.cursor.col,
            mark: self
                .mark
                .map(|(at, _)| (at.row as isize - self.top as isize, at.col)),
            kind: self.mark.map_or(Kind::Chars, |(_, kind)| kind),
        }
    }

    #[must_use]
    pub fn selecting(&self) -> bool {
        self.mark.is_some()
    }

    /// Starts a selection of this kind at the cursor, changes the kind of one, or ends
    /// one of the same kind.
    pub fn select(&mut self, kind: Kind) {
        self.mark = match self.mark {
            Some((_, was)) if was == kind => None,
            Some((at, _)) => Some((at, kind)),
            None => Some((self.cursor, kind)),
        };
    }

    pub fn cancel(&mut self) {
        self.mark = None;
    }

    /// The selected text, or the cursor's row where nothing is selected.
    #[must_use]
    pub fn selection(&self) -> String {
        let (kind, a, b) = match self.mark {
            Some((mark, kind)) => {
                let (a, b) = if (mark.row, mark.col) <= (self.cursor.row, self.cursor.col) {
                    (mark, self.cursor)
                } else {
                    (self.cursor, mark)
                };
                (kind, a, b)
            }
            None => (Kind::Lines, self.cursor, self.cursor),
        };
        let rows: Vec<String> = (a.row..=b.row)
            .map(|row| {
                let line = &self.lines[row];
                let (from, to) = match kind {
                    Kind::Lines => (0, line.len()),
                    Kind::Chars => (
                        if row == a.row { a.col } else { 0 },
                        if row == b.row { b.col + 1 } else { line.len() },
                    ),
                };
                let to = to.min(line.len());
                let text: String = line[from.min(to)..to]
                    .iter()
                    .filter(|ch| **ch != '\0')
                    .collect();
                text.trim_end().to_owned()
            })
            .collect();
        rows.join("\n")
    }

    /// Moves `count` times (once for 0), and the view follows.
    pub fn go(&mut self, motion: Motion, count: usize) {
        let n = count.max(1);
        let last = self.lines.len() - 1;
        let half = (self.rows / 2).max(1);
        let page = self.rows.saturating_sub(1).max(1);
        let mut vertical = true;
        let mut shift = 0isize;
        let Pos { row, col } = self.cursor;
        let mut to = self.cursor;
        match motion {
            Motion::Left => (to.col, vertical) = (col.saturating_sub(n), false),
            Motion::Right => (to.col, vertical) = ((col + n).min(self.last_col(row)), false),
            Motion::Up => to.row = row.saturating_sub(n),
            Motion::Down => to.row = (row + n).min(last),
            Motion::Word(big) => {
                (to, vertical) = (self.repeat(to, n, |m, p| m.word(p, big)), false);
            }
            Motion::Back(big) => {
                (to, vertical) = (self.repeat(to, n, |m, p| m.back(p, big)), false)
            }
            Motion::End(big) => (to, vertical) = (self.repeat(to, n, |m, p| m.end(p, big)), false),
            Motion::LineStart => (to.col, vertical) = (0, false),
            Motion::FirstNonBlank => {
                let line = &self.lines[row];
                (to.col, vertical) = (line.iter().position(|ch| *ch != ' ').unwrap_or(0), false);
            }
            Motion::LineEnd => (to.col, vertical) = (usize::MAX, false),
            Motion::Top => to.row = 0,
            Motion::Bottom => to.row = last,
            Motion::ViewTop => to.row = (self.top + n - 1).min(last),
            Motion::ViewMiddle => to.row = (self.top + self.rows / 2).min(last),
            Motion::ViewBottom => {
                to.row = (self.top + self.rows)
                    .saturating_sub(n)
                    .clamp(self.top, last)
            }
            Motion::PrevPrompt => {
                let mut before = self.prompts.iter().rev().filter(|at| **at < row);
                to.row = before.nth(n - 1).copied().unwrap_or(row);
            }
            Motion::NextPrompt => {
                let after = self.prompts.iter().filter(|at| **at > row);
                to.row = after
                    .clone()
                    .nth(n - 1)
                    .or(after.last())
                    .copied()
                    .unwrap_or(row);
            }
            Motion::HalfUp => shift = -((half * n) as isize),
            Motion::HalfDown => shift = (half * n) as isize,
            Motion::PageUp => shift = -((page * n) as isize),
            Motion::PageDown => shift = (page * n) as isize,
        }
        if shift != 0 {
            to.row = row.saturating_add_signed(shift).min(last);
            self.top = self.top.saturating_add_signed(shift).min(self.history);
        }
        // As in Vim, going to a row by its place goes to its first character.
        let by_place = matches!(
            motion,
            Motion::Top
                | Motion::Bottom
                | Motion::ViewTop
                | Motion::ViewMiddle
                | Motion::ViewBottom
                | Motion::PrevPrompt
                | Motion::NextPrompt
        );
        if by_place {
            vertical = false;
            to.col = self.lines[to.row]
                .iter()
                .position(|ch| *ch != ' ')
                .unwrap_or(0);
        } else if vertical {
            to.col = self.want;
        }
        to.col = to.col.min(self.last_col(to.row));
        if !vertical {
            self.want = if matches!(motion, Motion::LineEnd) {
                usize::MAX
            } else {
                to.col
            };
        }
        self.cursor = to;
        self.follow();
    }

    /// Keeps the cursor in the view.
    fn follow(&mut self) {
        if self.cursor.row < self.top {
            self.top = self.cursor.row;
        } else if self.cursor.row >= self.top + self.rows {
            self.top = self.cursor.row + 1 - self.rows;
        }
        self.top = self.top.min(self.history);
    }

    fn repeat(&self, from: Pos, n: usize, step: impl Fn(&Self, Pos) -> Pos) -> Pos {
        (0..n).fold(from, |at, _| step(self, at))
    }

    /// What the cells of a row hold, with the end of the row counted as a blank cell.
    fn class(&self, at: Pos, big: bool) -> u8 {
        match self.lines[at.row].get(at.col) {
            None | Some(' ' | '\0' | '\t') => 0,
            Some(_) if big => 1,
            Some(ch) if ch.is_alphanumeric() || *ch == '_' => 1,
            Some(_) => 2,
        }
    }

    /// Cells go from 0 to the length of the row, whose end is the one blank after it.
    fn next(&self, at: Pos) -> Option<Pos> {
        if at.col < self.lines[at.row].len() {
            Some(Pos {
                col: at.col + 1,
                ..at
            })
        } else {
            (at.row + 1 < self.lines.len()).then_some(Pos {
                row: at.row + 1,
                col: 0,
            })
        }
    }

    fn previous(&self, at: Pos) -> Option<Pos> {
        if at.col > 0 {
            Some(Pos {
                col: at.col - 1,
                ..at
            })
        } else {
            let row = at.row.checked_sub(1)?;
            Some(Pos {
                row,
                col: self.lines[row].len(),
            })
        }
    }

    fn empty(&self, at: Pos) -> bool {
        self.lines[at.row].is_empty()
    }

    fn word(&self, from: Pos, big: bool) -> Pos {
        let mut at = from;
        let class = self.class(at, big);
        let step = |at: Pos| self.next(at);
        if class == 0 {
            let Some(next) = step(at) else { return from };
            at = next;
        } else {
            while self.class(at, big) == class {
                match step(at) {
                    Some(next) => at = next,
                    None => return self.settle(at),
                }
            }
        }
        while self.class(at, big) == 0 && !self.empty(at) {
            match step(at) {
                Some(next) => at = next,
                None => return self.settle(at),
            }
        }
        at
    }

    fn back(&self, from: Pos, big: bool) -> Pos {
        let Some(mut at) = self.previous(from) else {
            return from;
        };
        while self.class(at, big) == 0 && !self.empty(at) {
            match self.previous(at) {
                Some(before) => at = before,
                None => return at,
            }
        }
        let class = self.class(at, big);
        while let Some(before) = self.previous(at) {
            if self.class(before, big) != class || class == 0 {
                break;
            }
            at = before;
        }
        at
    }

    fn end(&self, from: Pos, big: bool) -> Pos {
        let Some(mut at) = self.next(from) else {
            return from;
        };
        while self.class(at, big) == 0 {
            match self.next(at) {
                Some(after) => at = after,
                None => return self.settle(at),
            }
        }
        let class = self.class(at, big);
        while let Some(after) = self.next(at) {
            if self.class(after, big) != class {
                break;
            }
            at = after;
        }
        at
    }

    /// The last cell that holds something, for a move that ran out of text.
    fn settle(&self, at: Pos) -> Pos {
        Pos {
            col: at.col.min(self.last_col(at.row)),
            ..at
        }
    }

    /// Searches from the cursor, forward or back, around the ends. Where the text is
    /// all lower case, case does not count. Returns whether it was found.
    pub fn search(&mut self, text: &str, forward: bool) -> bool {
        self.searched = Some((text.to_owned(), forward));
        self.find(text, forward)
    }

    /// Searches again for what was last searched, the other way if `reverse`.
    pub fn again(&mut self, reverse: bool) -> bool {
        let Some((text, forward)) = self.searched.clone() else {
            return false;
        };
        self.find(&text, forward != reverse)
    }

    fn find(&mut self, text: &str, forward: bool) -> bool {
        let fold = !text.chars().any(char::is_uppercase);
        let lower = |ch: char| ch.to_lowercase().next().unwrap_or(ch);
        let needle: Vec<char> = text
            .chars()
            .map(|ch| if fold { lower(ch) } else { ch })
            .collect();
        if needle.is_empty() {
            return false;
        }
        let total = self.lines.len();
        let from = self.cursor;
        for step in 0..=total {
            let row = if forward {
                (from.row + step) % total
            } else {
                (from.row + total - step % total) % total
            };
            let line: Vec<char> = self.lines[row]
                .iter()
                .map(|ch| if fold { lower(*ch) } else { *ch })
                .collect();
            let mut hits = line
                .windows(needle.len())
                .enumerate()
                .filter(|(_, part)| *part == needle.as_slice())
                .map(|(col, _)| col)
                .filter(|col| match (step, forward) {
                    (0, true) => *col > from.col,
                    (0, false) => *col < from.col,
                    // Back at the first row after the whole round.
                    _ if step == total && forward => *col <= from.col,
                    _ if step == total => *col >= from.col,
                    _ => true,
                });
            let hit = if forward {
                hits.next()
            } else {
                hits.next_back()
            };
            if let Some(col) = hit {
                self.cursor = Pos { row, col };
                self.want = col;
                self.follow();
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(rows: &[&str], screen: usize) -> CopyMode {
        let lines = rows.iter().map(|row| row.chars().collect()).collect();
        CopyMode::new(lines, screen, Pos::default())
    }

    fn at(mode: &CopyMode) -> (usize, usize) {
        (mode.cursor.row, mode.cursor.col)
    }

    #[test]
    fn hjkl_and_the_column_vertical_moves_aim_for() {
        let mut m = mode(&["abcdef", "ab", "abcdef"], 3);
        m.go(Motion::LineEnd, 0);
        assert_eq!(at(&m), (0, 5));
        m.go(Motion::Down, 0);
        assert_eq!(at(&m), (1, 1));
        m.go(Motion::Down, 0);
        // `$` keeps to the end of rows.
        assert_eq!(at(&m), (2, 5));
        m.go(Motion::Left, 2);
        m.go(Motion::Up, 2);
        assert_eq!(at(&m), (0, 3));
        m.go(Motion::Right, 99);
        assert_eq!(at(&m), (0, 5));
    }

    #[test]
    fn words_words_and_the_ends_of_lines() {
        let mut m = mode(&["foo.bar baz", "", "qux"], 3);
        m.go(Motion::Word(false), 0);
        assert_eq!(at(&m), (0, 3));
        m.go(Motion::Word(false), 2);
        assert_eq!(at(&m), (0, 8));
        // An empty row is a word.
        m.go(Motion::Word(false), 0);
        assert_eq!(at(&m), (1, 0));
        m.go(Motion::Word(false), 0);
        assert_eq!(at(&m), (2, 0));
        m.go(Motion::Back(false), 2);
        assert_eq!(at(&m), (0, 8));
        m.go(Motion::Back(true), 1);
        assert_eq!(at(&m), (0, 0));
        m.go(Motion::End(false), 0);
        assert_eq!(at(&m), (0, 2));
        m.go(Motion::End(true), 0);
        assert_eq!(at(&m), (0, 6));
        m.go(Motion::FirstNonBlank, 0);
        assert_eq!(at(&m), (0, 0));
    }

    #[test]
    fn prompt_motions_go_to_the_rows_prompts_began_on() {
        let rows: Vec<Vec<char>> = (0..20)
            .map(|n| format!("row{n}").chars().collect())
            .collect();
        let mut m = CopyMode::new(rows, 5, Pos { row: 4, col: 0 }).with_prompts(vec![3, 9, 14]);
        m.go(Motion::PrevPrompt, 0);
        assert_eq!(at(&m).0, 14);
        m.go(Motion::PrevPrompt, 2);
        assert_eq!(at(&m).0, 3);
        m.go(Motion::PrevPrompt, 0);
        assert_eq!(at(&m).0, 3);
        m.go(Motion::NextPrompt, 0);
        assert_eq!(at(&m).0, 9);
        m.go(Motion::NextPrompt, 5);
        assert_eq!(at(&m).0, 14);
    }

    #[test]
    fn the_view_follows_and_goes_into_the_scrollback() {
        let rows: Vec<String> = (0..20).map(|n| format!("row{n}")).collect();
        let refs: Vec<&str> = rows.iter().map(String::as_str).collect();
        let mut m = CopyMode::new(
            refs.iter().map(|row| row.chars().collect()).collect(),
            5,
            Pos { row: 4, col: 0 },
        );
        assert_eq!((m.offset(), at(&m)), (0, (19, 0)));
        m.go(Motion::Up, 4);
        assert_eq!((m.offset(), at(&m)), (0, (15, 0)));
        m.go(Motion::Up, 1);
        assert_eq!((m.offset(), at(&m)), (1, (14, 0)));
        m.go(Motion::Top, 0);
        assert_eq!((m.offset(), at(&m)), (15, (0, 0)));
        m.go(Motion::HalfDown, 0);
        assert_eq!((m.offset(), at(&m)), (13, (2, 0)));
        m.go(Motion::ViewBottom, 0);
        assert_eq!(at(&m).0, m.top + 4);
        m.go(Motion::ViewMiddle, 0);
        assert_eq!(at(&m).0, m.top + 2);
        m.go(Motion::Bottom, 0);
        assert_eq!((m.offset(), at(&m)), (0, (19, 0)));
        m.go(Motion::PageUp, 0);
        assert_eq!((m.offset(), at(&m)), (4, (15, 0)));
    }

    #[test]
    fn selections_copy_characters_or_rows() {
        let mut m = mode(&["one two", "three", "four five"], 3);
        m.go(Motion::Word(false), 0);
        m.select(Kind::Chars);
        m.go(Motion::Down, 2);
        m.go(Motion::Right, 1);
        assert_eq!(m.selection(), "two\nthree\nfour f");
        m.select(Kind::Lines);
        assert_eq!(m.selection(), "one two\nthree\nfour five");
        m.cancel();
        assert_eq!(m.selection(), "four five");
    }

    #[test]
    fn search_goes_both_ways_around_and_folds_case() {
        let mut m = mode(&["Foo bar", "baz foo", "bar"], 3);
        assert!(m.search("foo", true));
        assert_eq!(at(&m), (1, 4));
        assert!(m.again(false));
        assert_eq!(at(&m), (0, 0));
        assert!(m.again(true));
        assert_eq!(at(&m), (1, 4));
        assert!(m.search("bar", false));
        assert_eq!(at(&m), (0, 4));
        let mut m = mode(&["a", "sh$ echo second line", "second line", "sh$"], 2);
        m.go(Motion::Bottom, 0);
        assert!(m.search("second", true));
        assert_eq!(at(&m), (1, 9));
        assert!(m.again(false));
        assert_eq!(at(&m), (2, 0));
        let mut m = mode(&["Foo bar", "baz foo", "bar"], 3);
        assert!(m.search("bar", false));
        assert!(!m.search("Zed", true));
        assert!(m.search("Foo", true));
        assert_eq!(at(&m), (0, 0));
    }
}
