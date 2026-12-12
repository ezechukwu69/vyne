//! One session's kill ring: the text it has killed, Emacs style, newest first.
//!
//! It is plain data: it does not know which command killed the text.

use std::collections::VecDeque;
use std::sync::Arc;

/// The most entries kept.
pub const KILLS: usize = 120;
/// The most bytes of text kept over all entries. The newest is kept whole even if
/// it alone is larger.
pub const KILL_BYTES: usize = 16 * 1024 * 1024;

/// One kill: a piece for each cursor that killed, in buffer order.
pub type Kill = Arc<[String]>;

/// The pieces as one text, each beginning a line.
pub fn joined_pieces(pieces: &[String]) -> String {
    let mut text = String::new();
    for (at, piece) in pieces.iter().enumerate() {
        if at > 0 && !pieces[at - 1].ends_with('\n') {
            text.push('\n');
        }
        text.push_str(piece);
    }
    text
}

/// How killed text joins the newest entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// It is an entry of its own.
    New,
    /// Each piece goes after the same piece of the newest entry.
    After,
    /// Each piece goes before the same piece of the newest entry.
    Before,
}

/// The kills of one session.
#[derive(Clone, Debug, Default)]
pub struct KillRing {
    /// Oldest first.
    entries: VecDeque<Kill>,
    /// The length of all pieces of all entries.
    bytes: usize,
}

impl KillRing {
    /// Adds killed text, dropping the oldest entries beyond the limits. Does
    /// nothing if there is no text. Text that cannot join the newest entry,
    /// because there is none or its number of pieces differs, starts a new one.
    pub fn push(&mut self, pieces: Vec<String>, join: Join) {
        if pieces.iter().all(String::is_empty) {
            return;
        }
        self.bytes += pieces.iter().map(String::len).sum::<usize>();
        let newest = self
            .entries
            .back_mut()
            .filter(|newest| join != Join::New && newest.len() == pieces.len());
        if let Some(newest) = newest {
            *newest = newest
                .iter()
                .zip(&pieces)
                .map(|(old, new)| match join {
                    Join::Before => [new.as_str(), old].concat(),
                    _ => [old.as_str(), new].concat(),
                })
                .collect();
        } else {
            self.entries.push_back(pieces.into());
        }
        self.trim();
    }

    /// How many entries there are.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether nothing has been killed.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The entry `back` places before the newest, which is 0.
    pub fn get(&self, back: usize) -> Option<&Kill> {
        self.entries.iter().nth_back(back)
    }

    /// All entries, newest first. The text is shared, not copied.
    pub fn entries(&self) -> Vec<Kill> {
        self.entries.iter().rev().cloned().collect()
    }

    /// Drops the oldest entries until the limits hold or only the newest is left.
    fn trim(&mut self) {
        while self.entries.len() > 1 && (self.entries.len() > KILLS || self.bytes > KILL_BYTES) {
            if let Some(oldest) = self.entries.pop_front() {
                self.bytes -= oldest.iter().map(String::len).sum::<usize>();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push(ring: &mut KillRing, pieces: &[&str], join: Join) {
        ring.push(pieces.iter().map(|&piece| piece.to_owned()).collect(), join);
    }

    /// The pieces of every entry, newest first.
    fn all(ring: &KillRing) -> Vec<Vec<String>> {
        ring.entries().iter().map(|kill| kill.to_vec()).collect()
    }

    /// Pushes one new entry of `len` bytes.
    fn big(ring: &mut KillRing, len: usize) {
        ring.push(vec!["x".repeat(len)], Join::New);
    }

    /// The length of each entry's first piece, newest first.
    fn lengths(ring: &KillRing) -> Vec<usize> {
        ring.entries().iter().map(|kill| kill[0].len()).collect()
    }

    #[test]
    fn a_new_ring_holds_nothing() {
        let ring = KillRing::default();
        assert_eq!(ring.len(), 0);
        assert!(ring.is_empty());
        assert!(ring.get(0).is_none());
        assert!(ring.entries().is_empty());
    }

    #[test]
    fn entries_are_counted_back_from_the_newest() {
        let mut ring = KillRing::default();
        push(&mut ring, &["one"], Join::New);
        push(&mut ring, &["two"], Join::New);
        assert_eq!(ring.len(), 2);
        assert!(!ring.is_empty());
        assert_eq!(ring.get(0).unwrap()[..], ["two"]);
        assert_eq!(ring.get(1).unwrap()[..], ["one"]);
        assert!(ring.get(2).is_none());
        assert!(ring.get(usize::MAX).is_none());
        assert_eq!(all(&ring), [["two"], ["one"]]);
    }

    #[test]
    fn a_push_without_text_does_nothing() {
        for join in [Join::New, Join::After, Join::Before] {
            let mut ring = KillRing::default();
            push(&mut ring, &[], join);
            push(&mut ring, &["", ""], join);
            assert!(ring.is_empty());

            push(&mut ring, &["a", "b"], Join::New);
            let before = ring.entries();
            push(&mut ring, &[], join);
            push(&mut ring, &[""], join);
            push(&mut ring, &["", ""], join);
            assert_eq!(ring.len(), 1);
            assert_eq!(ring.bytes, 2);
            assert!(Arc::ptr_eq(&before[0], ring.get(0).unwrap()));
        }
    }

    #[test]
    fn empty_pieces_are_kept_beside_others() {
        let mut ring = KillRing::default();
        push(&mut ring, &["", "b", ""], Join::New);
        assert_eq!(all(&ring), [["", "b", ""]]);
        push(&mut ring, &["a", "", ""], Join::After);
        assert_eq!(all(&ring), [["a", "b", ""]]);
    }

    #[test]
    fn after_appends_each_piece_to_the_same_piece_of_the_newest() {
        let mut ring = KillRing::default();
        push(&mut ring, &["old"], Join::New);
        push(&mut ring, &["one", "dŵ"], Join::New);
        push(&mut ring, &[" more", "r"], Join::After);
        assert_eq!(all(&ring), [vec!["one more", "dŵr"], vec!["old"]]);
        assert_eq!(ring.bytes, 15);
    }

    #[test]
    fn before_prepends_each_piece_to_the_same_piece_of_the_newest() {
        let mut ring = KillRing::default();
        push(&mut ring, &["old"], Join::New);
        push(&mut ring, &["one", "r"], Join::New);
        push(&mut ring, &["more ", "dŵ"], Join::Before);
        assert_eq!(all(&ring), [vec!["more one", "dŵr"], vec!["old"]]);
        assert_eq!(ring.bytes, 15);
    }

    #[test]
    fn joining_an_empty_ring_starts_an_entry() {
        for join in [Join::After, Join::Before] {
            let mut ring = KillRing::default();
            push(&mut ring, &["a"], join);
            assert_eq!(all(&ring), [["a"]]);
        }
    }

    #[test]
    fn joining_a_different_number_of_pieces_starts_an_entry() {
        for join in [Join::After, Join::Before] {
            let mut ring = KillRing::default();
            push(&mut ring, &["a", "b"], Join::New);
            push(&mut ring, &["c"], join);
            assert_eq!(all(&ring), [vec!["c"], vec!["a", "b"]]);
            push(&mut ring, &["d", "e", "f"], join);
            assert_eq!(all(&ring), [vec!["d", "e", "f"], vec!["c"], vec!["a", "b"]]);
        }
    }

    #[test]
    fn a_kill_already_taken_does_not_change_when_joined() {
        for join in [Join::After, Join::Before] {
            let mut ring = KillRing::default();
            push(&mut ring, &["a"], Join::New);
            let taken = ring.entries();
            push(&mut ring, &["b"], join);
            assert_eq!(taken[0][..], ["a"]);
        }
    }

    #[test]
    fn older_entries_are_shared_and_never_copied() {
        let mut ring = KillRing::default();
        push(&mut ring, &["a"], Join::New);
        push(&mut ring, &["b"], Join::New);
        let taken = ring.entries();
        push(&mut ring, &["c"], Join::New);
        push(&mut ring, &["d"], Join::After);
        push(&mut ring, &["e"], Join::Before);
        assert!(Arc::ptr_eq(&taken[0], ring.get(1).unwrap()));
        assert!(Arc::ptr_eq(&taken[1], ring.get(2).unwrap()));
        assert!(Arc::ptr_eq(&ring.entries()[0], ring.get(0).unwrap()));
    }

    #[test]
    fn the_oldest_entry_is_dropped_beyond_the_most_entries() {
        let mut ring = KillRing::default();
        for number in 0..KILLS {
            ring.push(vec![number.to_string()], Join::New);
        }
        assert_eq!(ring.len(), KILLS);
        assert_eq!(ring.get(KILLS - 1).unwrap()[..], ["0"]);
        ring.push(vec![KILLS.to_string()], Join::New);
        assert_eq!(ring.len(), KILLS);
        assert_eq!(ring.get(0).unwrap()[..], [KILLS.to_string()]);
        assert_eq!(ring.get(KILLS - 1).unwrap()[..], ["1"]);
    }

    #[test]
    fn the_oldest_entries_are_dropped_beyond_the_most_bytes() {
        let mut ring = KillRing::default();
        big(&mut ring, 1);
        big(&mut ring, 2);
        big(&mut ring, KILL_BYTES - 3);
        assert_eq!(lengths(&ring), [KILL_BYTES - 3, 2, 1]);
        big(&mut ring, 1);
        assert_eq!(lengths(&ring), [1, KILL_BYTES - 3, 2]);
        // What was dropped no longer counts.
        big(&mut ring, 1);
        assert_eq!(lengths(&ring), [1, 1, KILL_BYTES - 3]);
        big(&mut ring, 2);
        assert_eq!(lengths(&ring), [2, 1, 1]);
    }

    #[test]
    fn bytes_are_counted_over_all_pieces() {
        let mut ring = KillRing::default();
        push(&mut ring, &["a"], Join::New);
        let half = "x".repeat(KILL_BYTES / 2);
        ring.push(vec![half.clone(), half], Join::New);
        assert_eq!(ring.len(), 1);
        assert_eq!(ring.bytes, KILL_BYTES);
    }

    #[test]
    fn a_join_beyond_the_most_bytes_drops_older_entries() {
        for join in [Join::After, Join::Before] {
            let mut ring = KillRing::default();
            big(&mut ring, 1);
            big(&mut ring, KILL_BYTES - 1);
            assert_eq!(ring.len(), 2);
            push(&mut ring, &["y"], join);
            assert_eq!(lengths(&ring), [KILL_BYTES]);
            assert_eq!(ring.bytes, KILL_BYTES);
            // The newest stays whole when joining makes it too large by itself.
            push(&mut ring, &["z"], join);
            assert_eq!(lengths(&ring), [KILL_BYTES + 1]);
        }
    }

    #[test]
    fn the_newest_entry_is_kept_whole_however_large() {
        let mut ring = KillRing::default();
        push(&mut ring, &["a"], Join::New);
        big(&mut ring, KILL_BYTES + 1);
        assert_eq!(lengths(&ring), [KILL_BYTES + 1]);
        push(&mut ring, &["b"], Join::New);
        assert_eq!(all(&ring), [["b"]]);
        assert_eq!(ring.bytes, 1);
    }
}
