//! Local history: a copy of each file as it was saved, kept in the state directory apart
//! from Git, so that files no repository has are covered too. One folder per file, named
//! by a hash of its whole path, holding the path and one file per snapshot, named by the
//! time it was taken. See `docs/site/local-history.md`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// One snapshot of a file: when it was taken (milliseconds since 1970) and its size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub stamp: u64,
    pub size: u64,
}

const FOLDER: &str = "local-history";
const PATH_FILE: &str = "path";

fn hash_name(path: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// The folder that keeps the snapshots of `path`, under `root` (the state directory): the
/// hash of the path (FNV-1a, the same on every run), and `-1`, `-2` and so on after it
/// while another path owns the name. A folder is free or this path's, never another's.
#[must_use]
pub fn folder(root: &Path, path: &str) -> PathBuf {
    folder_named(root, path, &hash_name(path))
}

fn folder_named(root: &Path, path: &str, name: &str) -> PathBuf {
    let base = root.join(FOLDER);
    let mut tried = base.join(name);
    for n in 1.. {
        match kept_path(&tried) {
            Some(kept) if kept != path => tried = base.join(format!("{name}-{n}")),
            _ => break,
        }
    }
    tried
}

fn snapshots_in(folder: &Path) -> Vec<Snapshot> {
    let mut found: Vec<Snapshot> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let stamp = name.to_str()?.strip_suffix(".snap")?.parse().ok()?;
            Some(Snapshot {
                stamp,
                size: entry.metadata().ok()?.len(),
            })
        })
        .collect();
    found.sort_by_key(|s| std::cmp::Reverse(s.stamp));
    found
}

/// The snapshots of `path`, newest first.
#[must_use]
pub fn list(root: &Path, path: &str) -> Vec<Snapshot> {
    snapshots_in(&folder(root, path))
}

fn kept_path(folder: &Path) -> Option<String> {
    fs::read_to_string(folder.join(PATH_FILE)).ok()
}

fn snapshot_file(folder: &Path, stamp: u64) -> PathBuf {
    folder.join(format!("{stamp}.snap"))
}

/// Keeps `text` as the newest snapshot of `path`, taken at `at` (milliseconds since
/// 1970), unless it is the text of the newest already or longer than `max_size`; the
/// oldest beyond `limit` are dropped. Whether a snapshot was kept.
///
/// # Errors
/// If the folder or a file cannot be written.
pub fn record(
    root: &Path,
    path: &str,
    text: &[u8],
    limit: usize,
    max_size: u64,
    at: u64,
) -> io::Result<bool> {
    if limit == 0 || text.len() as u64 > max_size {
        return Ok(false);
    }
    let folder = folder(root, path);
    if kept_path(&folder).is_none() {
        fs::create_dir_all(&folder)?;
        fs::write(folder.join(PATH_FILE), path)?;
    }
    let kept = snapshots_in(&folder);
    if let Some(newest) = kept.first()
        && newest.size == text.len() as u64
        && fs::read(snapshot_file(&folder, newest.stamp)).is_ok_and(|old| old == text)
    {
        return Ok(false);
    }
    let stamp = kept.first().map_or(at, |newest| at.max(newest.stamp + 1));
    let target = snapshot_file(&folder, stamp);
    let partial = folder.join(format!("{stamp}.part"));
    fs::write(&partial, text)?;
    fs::rename(&partial, &target)?;
    for old in kept.iter().skip(limit.saturating_sub(1)) {
        let _ = fs::remove_file(snapshot_file(&folder, old.stamp));
    }
    Ok(true)
}

/// The bytes of the snapshot of `path` taken at `stamp`.
///
/// # Errors
/// If there is no such snapshot.
pub fn read(root: &Path, path: &str, stamp: u64) -> io::Result<Vec<u8>> {
    fs::read(snapshot_file(&folder(root, path), stamp))
}

/// The newest snapshot of each file kept, with the file's path, newest first.
#[must_use]
pub fn recent(root: &Path) -> Vec<(String, Snapshot)> {
    let mut found: Vec<(String, Snapshot)> = fs::read_dir(root.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = kept_path(&entry.path())?;
            let newest = *snapshots_in(&entry.path()).first()?;
            Some((path, newest))
        })
        .collect();
    found.sort_by_key(|(_, s)| std::cmp::Reverse(s.stamp));
    found
}

/// A time as `2026-11-20 12:00`, in UTC: the same wherever Vyne runs.
#[must_use]
pub fn time_text(ms: u64) -> String {
    let seconds = ms / 1000;
    let day = crate::agenda::Day(i64::try_from(seconds / 86_400).unwrap_or(0));
    let (year, month, date) = day.ymd();
    let of_day = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{date:02} {:02}:{:02}",
        of_day / 3600,
        of_day / 60 % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vyne-lh-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn snapshots_are_kept_newest_first_and_identical_ones_skipped() {
        let root = temp("keep");
        let path = "/work/odd name ü/a b.txt";
        assert!(record(&root, path, b"one", 50, 1 << 20, 1000).unwrap());
        assert!(!record(&root, path, b"one", 50, 1 << 20, 2000).unwrap());
        // The same millisecond still orders after the one before.
        assert!(record(&root, path, b"three", 50, 1 << 20, 500).unwrap());
        let kept = list(&root, path);
        assert_eq!(
            kept,
            [
                Snapshot {
                    stamp: 1001,
                    size: 5
                },
                Snapshot {
                    stamp: 1000,
                    size: 3
                }
            ]
        );
        assert_eq!(read(&root, path, 1000).unwrap(), b"one");
        assert_eq!(recent(&root)[0].0, path);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_limit_drops_the_oldest_and_the_size_cap_keeps_nothing() {
        let root = temp("limit");
        for n in 1..=5u64 {
            record(&root, "/f", n.to_string().as_bytes(), 3, 10, n * 10).unwrap();
        }
        let stamps: Vec<u64> = list(&root, "/f").iter().map(|s| s.stamp).collect();
        assert_eq!(stamps, [50, 40, 30]);
        assert!(!record(&root, "/f", b"12345678901", 3, 10, 99).unwrap());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn two_paths_with_one_hash_keep_their_own_folders() {
        let root = temp("collide");
        let (a, b) = ("/a", "/b");
        // Force both into one name, as a collision would.
        for (path, text) in [(a, "one"), (b, "two")] {
            let folder = folder_named(&root, path, "same");
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(PATH_FILE), path).unwrap();
            fs::write(snapshot_file(&folder, 1), text).unwrap();
        }
        assert_ne!(
            folder_named(&root, a, "same"),
            folder_named(&root, b, "same")
        );
        assert_eq!(
            fs::read(snapshot_file(&folder_named(&root, a, "same"), 1)).unwrap(),
            b"one"
        );
        assert_eq!(
            fs::read(snapshot_file(&folder_named(&root, b, "same"), 1)).unwrap(),
            b"two"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn times_are_utc_text() {
        assert_eq!(time_text(1_795_176_000_000), "2026-11-20 12:00");
    }
}
