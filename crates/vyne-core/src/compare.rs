//! Which lines of one text differ from those of another: Myers' algorithm, searching
//! from both ends at once so that it needs room for little beyond the lines.

use std::collections::HashMap;
use std::ops::Range;

/// How far apart two stretches may be before they are taken as one change: past this
/// finding the fewest lines that differ takes longer than it is worth.
const FURTHEST: usize = 4096;

/// Lines of the old text that others, or none, have taken the place of. Lines are
/// counted from zero, each with the break that ends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// The changes that make `old` into `new`, in order, none touching the next, keeping
/// the most lines. Nothing if `stop` said to give up.
pub fn changes(old: &str, new: &str, stop: &dyn Fn() -> bool) -> Option<Vec<Change>> {
    // Each line that differs from every other has a number of its own, so that two
    // are compared at a stroke.
    let mut numbers = HashMap::new();
    let mut number = |line| {
        let next = numbers.len();
        *numbers.entry(line).or_insert(next)
    };
    let a: Vec<usize> = old.split_inclusive('\n').map(&mut number).collect();
    let b: Vec<usize> = new.split_inclusive('\n').map(&mut number).collect();
    let mut found = Vec::new();
    compare(&a, &b, (0, 0), stop, &mut found)?;
    Some(found)
}

fn compare(
    mut a: &[usize],
    mut b: &[usize],
    mut at: (usize, usize),
    stop: &dyn Fn() -> bool,
    found: &mut Vec<Change>,
) -> Option<()> {
    let head = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    (a, b, at) = (&a[head..], &b[head..], (at.0 + head, at.1 + head));
    let ends = a.iter().rev().zip(b.iter().rev());
    let tail = ends.take_while(|(a, b)| a == b).count();
    (a, b) = (&a[..a.len() - tail], &b[..b.len() - tail]);
    if a.is_empty() && b.is_empty() {
        return Some(());
    }
    let split = match a.is_empty() || b.is_empty() {
        true => None,
        false => middle(a, b, stop)?,
    };
    match split {
        Some((x, y)) => {
            compare(&a[..x], &b[..y], at, stop, found)?;
            compare(&a[x..], &b[y..], (at.0 + x, at.1 + y), stop, found)
        }
        None => {
            let (old, new) = (at.0..at.0 + a.len(), at.1..at.1 + b.len());
            match found.last_mut() {
                Some(last) if last.old.end == old.start && last.new.end == new.start => {
                    (last.old.end, last.new.end) = (old.end, new.end);
                }
                _ => found.push(Change { old, new }),
            }
            Some(())
        }
    }
}

/// A place that a shortest way from the start of both to their ends goes through,
/// other than either, found where the ways from each meet. `Some(None)` if they are
/// too far apart to look, and `None` if `stop` said to give up. Neither may be empty,
/// and they may neither begin nor end alike.
fn middle(a: &[usize], b: &[usize], stop: &dyn Fn() -> bool) -> Option<Option<(usize, usize)>> {
    let (n, m) = (a.len().cast_signed(), b.len().cast_signed());
    let most = ((a.len() + b.len()).div_ceil(2))
        .min(FURTHEST)
        .cast_signed();
    let delta = n - m;
    let offset = most + 1;
    // How far along `a` the best way on each diagonal has come, from either end.
    let mut forward = vec![0_isize; (2 * most + 3).cast_unsigned()];
    let mut backward = forward.clone();
    let place = |k: isize| (offset + k).cast_unsigned();
    for d in 0..=most {
        if stop() {
            return None;
        }
        for reversed in [false, true] {
            let (own, theirs) = match reversed {
                false => (&mut forward, &backward),
                true => (&mut backward, &forward),
            };
            for k in (-d..=d).step_by(2) {
                let down = k == -d || (k != d && own[place(k - 1)] < own[place(k + 1)]);
                let mut x = match down {
                    true => own[place(k + 1)],
                    false => own[place(k - 1)] + 1,
                };
                let mut y = x - k;
                while x < n && y < m && {
                    let (i, j) = match reversed {
                        true => (n - 1 - x, m - 1 - y),
                        false => (x, y),
                    };
                    a[i.cast_unsigned()] == b[j.cast_unsigned()]
                } {
                    (x, y) = (x + 1, y + 1);
                }
                own[place(k)] = x;
                // The other way's diagonal that is this one, and how far it has come.
                let other = delta - k;
                let reach = if reversed { d } else { d - 1 };
                let odd = delta % 2 != 0;
                if odd == reversed || other.abs() > reach || x > n || y > m || y < 0 {
                    continue;
                }
                if x + theirs[place(other)] >= n {
                    let (x, y) = match reversed {
                        true => (n - x, m - y),
                        false => (x, y),
                    };
                    return Some(Some((x.cast_unsigned(), y.cast_unsigned())));
                }
            }
        }
    }
    Some(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(old: &str, new: &str) -> Vec<(Range<usize>, Range<usize>)> {
        let found = changes(old, new, &|| false).unwrap();
        found.into_iter().map(|c| (c.old, c.new)).collect()
    }

    #[test]
    fn lines_that_differ_are_found() {
        assert_eq!(found("a\nb\nc\n", "a\nb\nc\n"), []);
        assert_eq!(found("a\nb\nc\n", "a\nx\nc\n"), [(1..2, 1..2)]);
        assert_eq!(found("a\nc\n", "a\nb\nc\n"), [(1..1, 1..2)]);
        assert_eq!(found("a\nb\nc\n", "a\nc\n"), [(1..2, 1..1)]);
        // A last line without its break is not the line with it, as for Git.
        assert_eq!(found("a\n", "a"), [(0..1, 0..1)]);
        assert_eq!(found("", "a\n"), [(0..0, 0..1)]);
        // Changes at both ends of a long text are two, not the whole of it.
        let lines: Vec<String> = (0..60_000).map(|n| format!("line {n}\n")).collect();
        let mut new = lines.clone();
        new[1] = "one\n".to_owned();
        new.remove(59_000);
        let (old, new) = (lines.concat(), new.concat());
        let far = [(1..2, 1..2), (59_000..59_001, 59_000..59_000)];
        assert_eq!(found(&old, &new), far);
        assert_eq!(changes(&old, &new, &|| true), None);
    }

    /// Against every pair of lines compared, over many short texts.
    #[test]
    fn the_most_lines_are_kept() {
        let mut seed = 1_u64;
        let mut random = |below: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % below
        };
        for _ in 0..20_000 {
            let mut text = || -> Vec<String> {
                let lines = random(12);
                (0..lines).map(|_| format!("{}\n", random(4))).collect()
            };
            let (a, b) = (text(), text());
            // How many lines the two have in common.
            let mut common = vec![vec![0; b.len() + 1]; a.len() + 1];
            for i in (0..a.len()).rev() {
                for j in (0..b.len()).rev() {
                    common[i][j] = match a[i] == b[j] {
                        true => common[i + 1][j + 1] + 1,
                        false => common[i + 1][j].max(common[i][j + 1]),
                    };
                }
            }
            let found = changes(&a.concat(), &b.concat(), &|| false).unwrap();
            let mut made = Vec::new();
            let mut at = 0;
            for change in &found {
                made.extend_from_slice(&a[at..change.old.start]);
                assert_eq!(made.len(), change.new.start, "{a:?} {b:?}");
                made.extend_from_slice(&b[change.new.clone()]);
                at = change.old.end;
            }
            made.extend_from_slice(&a[at..]);
            assert_eq!(made, b, "{a:?} {b:?} {found:?}");
            let gone: usize = found.iter().map(|change| change.old.len()).sum();
            assert_eq!(a.len() - gone, common[0][0], "{a:?} {b:?} {found:?}");
        }
    }
}
