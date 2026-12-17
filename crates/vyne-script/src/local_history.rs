//! Local history as Scheme sees it: the snapshots of saved files that
//! `vyne_core::local_history` keeps in the state directory. The list, the diff and the
//! restore are `local-history.scm`'s. See `docs/site/local-history.md`.

use std::time::{SystemTime, UNIX_EPOCH};

use vyne_core::local_history::{self, Snapshot};
use vyne_core::remote::Name;

fn root() -> Result<std::path::PathBuf, String> {
    vyne_core::state_directory().ok_or_else(|| "there is no state directory".to_owned())
}

fn row(snapshot: Snapshot) -> Vec<String> {
    vec![
        snapshot.stamp.to_string(),
        snapshot.size.to_string(),
        local_history::time_text(snapshot.stamp),
    ]
}

/// Keeps a text as the newest snapshot of a file. A file on another machine is left out,
/// as is a text that is the newest's or longer than the cap. Whether one was kept.
pub fn local_history_record(
    path: String,
    text: String,
    limit: i64,
    max_size: i64,
    at: i64,
) -> Result<bool, String> {
    if Name::parse(&path).is_some() {
        return Ok(false);
    }
    let at = u64::try_from(at)
        .ok()
        .filter(|at| *at > 0)
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(1, |d| u64::try_from(d.as_millis()).unwrap_or(1))
        });
    local_history::record(
        &root()?,
        &path,
        text.as_bytes(),
        usize::try_from(limit).unwrap_or(0),
        u64::try_from(max_size).unwrap_or(0),
        at,
    )
    .map_err(|e| e.to_string())
}

/// The snapshots of a file, newest first, each as its stamp, size and time.
pub fn local_history_list(path: String) -> Vec<Vec<String>> {
    root().map_or_else(
        |_| Vec::new(),
        |root| {
            local_history::list(&root, &path)
                .into_iter()
                .map(row)
                .collect()
        },
    )
}

/// The text of a snapshot, by its stamp.
pub fn local_history_read(path: String, stamp: String) -> Result<String, String> {
    let stamp = stamp
        .parse()
        .map_err(|_| format!("{stamp:?} is not a snapshot"))?;
    let bytes = local_history::read(&root()?, &path, stamp).map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The files with snapshots, newest first, each as its path, the newest snapshot's stamp
/// and size and time, and how many there are.
pub fn local_history_recent() -> Vec<Vec<String>> {
    let Ok(root) = root() else {
        return Vec::new();
    };
    local_history::recent(&root)
        .into_iter()
        .map(|(path, newest)| {
            let count = local_history::list(&root, &path).len();
            let mut one = vec![path];
            one.extend(row(newest));
            one.push(count.to_string());
            one
        })
        .collect()
}
