//! The arithmetic of smooth scrolling, apart from any window: where a scroll by part of a
//! line comes to, how a wheel's steps ease, and how far a jump of the view slides.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// How long a wheel step or a jump takes to settle.
pub const DURATION: Duration = Duration::from_millis(140);

/// How many offsets sent and not yet seen are kept, more than a window ever has in flight.
const IN_FLIGHT: usize = 64;

/// Fast at the start and slowing to rest: 0 at 0, 1 at 1.
pub fn ease(t: f32) -> f32 {
    let left = 1. - t.clamp(0., 1.);
    1. - left * left * left
}

fn progress(since: Instant, now: Instant) -> f32 {
    now.saturating_duration_since(since).as_secs_f32() / DURATION.as_secs_f32()
}

/// Where the server's window stands within its first line, as this client has asked for
/// it, which is ahead of what the server has answered by the requests in flight.
#[derive(Debug, Default)]
pub struct Position {
    /// The offsets sent, in order, with the last one the server showed before them
    /// first, in 65,536ths of a line.
    sent: VecDeque<u16>,
}

impl Position {
    /// Moves the window by `by` lines, down if positive, from `shown`, the offset the
    /// server last showed. Gives the whole lines and the offset into the line it comes
    /// to for the server, or nothing if that is where it already is.
    pub fn push(&mut self, shown: u16, by: f32) -> Option<(i64, u16)> {
        if !by.is_finite() {
            return None;
        }
        let from = self.sent.back().copied().unwrap_or(shown);
        let at = f64::from(from) / 65_536. + f64::from(by);
        let whole = at.floor();
        let offset = ((at - whole) * 65_536.).min(65_535.) as u16;
        if whole == 0. && offset == from {
            return None;
        }
        if self.sent.is_empty() {
            self.sent.push_back(shown);
        }
        self.sent.push_back(offset);
        if self.sent.len() > IN_FLIGHT {
            self.sent.pop_front();
        }
        Some((whole as i64, offset))
    }

    /// Takes in the offset a view of the window showed. One this client sent, or the
    /// one before them, is the server catching up; any other is the server having moved
    /// the window itself, or dropped the offset at an end of the text.
    pub fn seen(&mut self, shown: u16) {
        match self.sent.iter().position(|&sent| sent == shown) {
            Some(index) => drop(self.sent.drain(..index)),
            None => self.sent.clear(),
        }
    }
}

/// A wheel's steps, which are lines at a time, eased into the window over [`DURATION`].
#[derive(Debug)]
pub struct Glide {
    /// The lines this ease is to cover, how many of them are handed out, and when it began.
    total: f32,
    given: f32,
    start: Instant,
}

impl Glide {
    pub fn new(now: Instant) -> Self {
        Self {
            total: 0.,
            given: 0.,
            start: now,
        }
    }

    /// Adds `lines` to what is still to come, and eases that from now.
    pub fn add(&mut self, lines: f32, now: Instant) {
        self.total = self.total - self.given + lines;
        self.given = 0.;
        self.start = now;
    }

    /// Whether there are lines left to hand out.
    pub fn active(&self) -> bool {
        self.given != self.total
    }

    /// The lines to move by at `now`, which add up to the sum added once it is past.
    pub fn step(&mut self, now: Instant) -> f32 {
        let at = self.total * ease(progress(self.start, now));
        let by = at - self.given;
        self.given = if progress(self.start, now) >= 1. {
            self.total
        } else {
            at
        };
        by
    }
}

/// A jump of the view drawn as a slide: the old text moving out as the new moves in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slide {
    /// How far, in pixels, the content moved down the window's text, down if positive.
    total: f32,
    /// How far from its place the old text stood when the slide began.
    held: f32,
    start: Instant,
}

impl Slide {
    /// A slide of `by` pixels from `now`. One begun during `before` goes on from where
    /// that had come to.
    pub fn new(by: f32, before: Option<Slide>, now: Instant) -> Self {
        let held = before.map_or(0., |before| before.new_at(now));
        Self {
            total: by + held,
            held,
            start: now,
        }
    }

    fn eased(&self, now: Instant) -> f32 {
        ease(progress(self.start, now))
    }

    /// How far from its place the new text is drawn at `now`.
    pub fn new_at(&self, now: Instant) -> f32 {
        self.total * (1. - self.eased(now))
    }

    /// How far from its place the old text is drawn at `now`.
    pub fn old_at(&self, now: Instant) -> f32 {
        self.held - self.total * self.eased(now)
    }

    pub fn done(&self, now: Instant) -> bool {
        progress(self.start, now) >= 1.
    }
}

/// How far the content of a window moved when its first row went from `old` to `new`,
/// each a list of rows as their line number and height in pixels, with the top row
/// moved up by `raised` pixels: down if positive, and at most `cap`. Where the two
/// have no line in common the jump is `cap`, the height of the text.
pub fn moved(
    old: &[(u64, f32)],
    raised_old: f32,
    new: &[(u64, f32)],
    raised_new: f32,
    cap: f32,
) -> f32 {
    let (Some(&(was, _)), Some(&(is, _))) = (old.first(), new.first()) else {
        return 0.;
    };
    let before = |rows: &[(u64, f32)], line: u64| {
        let ends = rows.last().is_some_and(|&(last, _)| last >= line);
        ends.then(|| {
            let above = rows.iter().take_while(|&&(number, _)| number < line);
            above.map(|&(_, height)| height).sum::<f32>()
        })
    };
    let between = if is >= was {
        before(old, is).unwrap_or(cap)
    } else {
        -before(new, was).unwrap_or(cap)
    };
    (between + raised_new - raised_old).clamp(-cap, cap)
}

/// The row of these heights that `y`, counted from the top of the text, is in once the
/// first is moved up by `raised`: where a click lands.
pub fn row_at(heights: &[f32], raised: f32, y: f32) -> Option<usize> {
    let mut top = -raised;
    heights.iter().position(|&height| {
        let hit = y >= top && y < top + height;
        top += height;
        hit
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_of_a_line_is_an_offset_and_two_make_a_line() {
        let mut position = Position::default();
        assert_eq!(position.push(0, 0.25), Some((0, 16_384)));
        assert_eq!(position.push(0, 0.25), Some((0, 32_768)));
        assert_eq!(position.push(0, 0.75), Some((1, 16_384)));
    }

    #[test]
    fn scrolling_up_borrows_a_line() {
        let mut position = Position::default();
        assert_eq!(position.push(0, -0.25), Some((-1, 49_152)));
        // Back to where it was, a line on.
        assert_eq!(position.push(0, 0.25), Some((1, 0)));
    }

    #[test]
    fn nothing_moves_when_nothing_changes() {
        let mut position = Position::default();
        assert_eq!(position.push(0, 0.), None);
        assert_eq!(position.push(0, f32::NAN), None);
        assert_eq!(position.push(8_192, 0.), None);
    }

    #[test]
    fn requests_in_flight_count_before_the_server_answers() {
        let mut position = Position::default();
        position.push(0, 0.5);
        // The server has not answered: the next goes on from 0.5, not from 0.
        assert_eq!(position.push(0, 0.5), Some((1, 0)));
        position.seen(32_768);
        position.seen(0);
        assert_eq!(position.push(0, 0.5), Some((0, 32_768)));
    }

    #[test]
    fn the_server_dropping_an_offset_is_taken_in() {
        let mut position = Position::default();
        position.push(0, 0.5);
        // At the end of the text the server left the offset out.
        position.seen(7);
        assert_eq!(position.push(7, 0.5), Some((0, 7 + 32_768)));
    }

    #[test]
    fn a_wheel_hands_out_what_it_was_given() {
        let start = Instant::now();
        let mut glide = Glide::new(start);
        glide.add(3., start);
        assert!(glide.active());
        let mut sum = 0.;
        for tick in 1..=20 {
            sum += glide.step(start + Duration::from_millis(tick * 10));
        }
        assert!((sum - 3.).abs() < 1e-5);
        assert!(!glide.active());
    }

    #[test]
    fn a_step_during_a_glide_adds_to_what_is_left() {
        let start = Instant::now();
        let mut glide = Glide::new(start);
        glide.add(3., start);
        let half = start + DURATION / 2;
        let mut sum = glide.step(half);
        assert!(sum > 0. && sum < 3.);
        glide.add(-1., half);
        sum += glide.step(half + DURATION);
        assert!((sum - 2.).abs() < 1e-5);
    }

    #[test]
    fn easing_runs_from_nothing_to_all_and_slows() {
        assert_eq!(ease(0.), 0.);
        assert_eq!(ease(1.), 1.);
        assert_eq!(ease(2.), 1.);
        assert!(ease(0.5) > 0.5);
    }

    #[test]
    fn a_slide_starts_where_the_old_text_was_and_ends_in_place() {
        let start = Instant::now();
        let slide = Slide::new(100., None, start);
        assert_eq!(slide.old_at(start), 0.);
        assert_eq!(slide.new_at(start), 100.);
        let end = start + DURATION;
        assert_eq!(slide.new_at(end), 0.);
        assert_eq!(slide.old_at(end), -100.);
        assert!(slide.done(end) && !slide.done(start));
        // The old and new text are always 100 pixels apart.
        let at = start + DURATION / 3;
        assert!((slide.new_at(at) - slide.old_at(at) - 100.).abs() < 1e-4);
    }

    #[test]
    fn a_slide_cut_short_goes_on_from_where_it_stood() {
        let start = Instant::now();
        let first = Slide::new(100., None, start);
        let at = start + DURATION / 2;
        let second = Slide::new(40., Some(first), at);
        // The text on view does not jump when the second begins.
        assert!((second.new_at(at) - (first.new_at(at) + 40.)).abs() < 1e-4);
        assert!((second.old_at(at) - first.new_at(at)).abs() < 1e-4);
        assert_eq!(second.new_at(at + DURATION), 0.);
    }

    fn rows(from: u64, count: u64) -> Vec<(u64, f32)> {
        (from..from + count).map(|line| (line, 20.)).collect()
    }

    #[test]
    fn a_jump_is_the_height_of_the_lines_passed() {
        let (old, new) = (rows(10, 30), rows(40, 30));
        // 30 lines on is where the old window ended: nothing in common, the whole height.
        assert_eq!(moved(&old, 0., &new, 0., 600.), 600.);
        let new = rows(25, 30);
        assert_eq!(moved(&old, 0., &new, 0., 600.), 300.);
        assert_eq!(moved(&new, 0., &old, 0., 600.), -300.);
        // The new first line partly hidden: the text moved a little less.
        assert_eq!(moved(&old, 0., &new, 5., 600.), 305.);
    }

    #[test]
    fn a_far_jump_is_capped() {
        assert_eq!(moved(&rows(0, 30), 0., &rows(5_000, 30), 0., 600.), 600.);
        assert_eq!(moved(&rows(5_000, 30), 0., &rows(0, 30), 0., 600.), -600.);
        assert_eq!(moved(&[], 0., &rows(0, 30), 0., 600.), 0.);
    }

    #[test]
    fn a_click_lands_in_the_row_drawn_there() {
        let heights = [20., 20., 40.];
        // Moved up half a row: the first row has 10 pixels left in view.
        assert_eq!(row_at(&heights, 10., 5.), Some(0));
        assert_eq!(row_at(&heights, 10., 10.), Some(1));
        assert_eq!(row_at(&heights, 10., 29.9), Some(1));
        assert_eq!(row_at(&heights, 10., 30.), Some(2));
        assert_eq!(row_at(&heights, 10., 69.), Some(2));
        assert_eq!(row_at(&heights, 10., 70.), None);
        assert_eq!(row_at(&heights, 0., 0.), Some(0));
    }
}
