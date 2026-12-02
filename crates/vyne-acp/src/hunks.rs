//! Changes to a file as hunks, so that each can be accepted or rejected alone.
//!
//! A hunk replaces some whole lines of the old text with some of the new, and the hunks
//! of a pair of texts never touch. Applying only some of them gives a text between the two.

/// Most cells of the table the line comparison fills. Past it the middle of the two texts,
/// after what they share at each end, is one hunk.
const TABLE: usize = 4_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    /// The first line of the old text this replaces, from zero.
    pub at: usize,
    pub old: Vec<String>,
    pub new: Vec<String>,
}

/// The hunks that turn `old` into `new`, in order. Lines keep their line ends, so a text
/// is written back exactly.
pub fn between(old: &str, new: &str) -> Vec<Hunk> {
    let a: Vec<&str> = old.split_inclusive('\n').collect();
    let b: Vec<&str> = new.split_inclusive('\n').collect();
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    if a.is_empty() && b.is_empty() {
        return Vec::new();
    }
    let own = |lines: &[&str]| {
        lines
            .iter()
            .map(|line| (*line).to_owned())
            .collect::<Vec<_>>()
    };
    if a.len().saturating_mul(b.len()) > TABLE || a.is_empty() || b.is_empty() {
        return vec![Hunk {
            at: head,
            old: own(a),
            new: own(b),
        }];
    }
    // lengths[i][j]: the longest run of lines the two share from a[i..] and b[j..].
    let width = b.len() + 1;
    let mut lengths = vec![0u32; (a.len() + 1) * width];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lengths[i * width + j] = if a[i] == b[j] {
                lengths[(i + 1) * width + j + 1] + 1
            } else {
                lengths[(i + 1) * width + j].max(lengths[i * width + j + 1])
            };
        }
    }
    let mut hunks: Vec<Hunk> = Vec::new();
    let (mut i, mut j) = (0, 0);
    let mut open: Option<Hunk> = None;
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            hunks.extend(open.take());
            i += 1;
            j += 1;
        } else {
            let hunk = open.get_or_insert_with(|| Hunk {
                at: head + i,
                old: Vec::new(),
                new: Vec::new(),
            });
            if j < b.len()
                && (i == a.len() || lengths[i * width + j + 1] >= lengths[(i + 1) * width + j])
            {
                hunk.new.push(b[j].to_owned());
                j += 1;
            } else {
                hunk.old.push(a[i].to_owned());
                i += 1;
            }
        }
    }
    hunks.extend(open);
    hunks
}

/// `old` with the hunks that `accepted` says yes to applied. A missing answer is a no.
pub fn apply(old: &str, hunks: &[Hunk], accepted: &[bool]) -> String {
    let lines: Vec<&str> = old.split_inclusive('\n').collect();
    let mut out = String::with_capacity(old.len());
    let mut at = 0;
    for (n, hunk) in hunks.iter().enumerate() {
        for line in &lines[at.min(lines.len())..hunk.at.min(lines.len())] {
            out.push_str(line);
        }
        if accepted.get(n).copied().unwrap_or(false) {
            hunk.new.iter().for_each(|line| out.push_str(line));
        } else {
            hunk.old.iter().for_each(|line| out.push_str(line));
        }
        at = hunk.at + hunk.old.len();
    }
    for line in &lines[at.min(lines.len())..] {
        out.push_str(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_subset_of_hunks_is_applied_whole_and_alone() {
        let old = "a\nb\nc\nd\ne\nf\n";
        let new = "a\nB\nc\nd\nE\nf\ng\n";
        let hunks = between(old, new);
        assert_eq!(hunks.len(), 3);
        assert_eq!(apply(old, &hunks, &[true, true, true]), new);
        assert_eq!(apply(old, &hunks, &[]), old);
        assert_eq!(
            apply(old, &hunks, &[false, true, false]),
            "a\nb\nc\nd\nE\nf\n"
        );
    }

    #[test]
    fn equal_texts_have_no_hunks_and_a_missing_final_newline_is_kept() {
        assert!(between("x\n", "x\n").is_empty());
        let hunks = between("a\nb", "a\nc");
        assert_eq!(apply("a\nb", &hunks, &[true]), "a\nc");
        assert_eq!(apply("", &between("", "new\n"), &[true]), "new\n");
    }
}
