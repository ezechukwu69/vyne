//! Where a project's root is: the one place that says so. The project API of Scheme
//! (`docs/features/projects.md`) and the language servers both ask here. Only
//! directories are looked at; nothing is run.

use std::fs;
use std::path::{Path, PathBuf};

/// The directories of version control.
const CONTROL: [&str; 4] = [".git", ".hg", ".jj", ".svn"];

/// The file that makes its directory a root.
pub const CHOSEN: &str = ".vyne-project";

/// The root of the project a path is in: the nearest directory, from the path up,
/// that version control or a `.vyne-project` file is in, or if none is, the nearest
/// with one of the markers. The root has no `/` at its end; a relative path is in no
/// project.
pub fn project_root(path: &Path, markers: &[String]) -> Option<PathBuf> {
    project_root_among(path, markers, &[])
}

/// As [`project_root`], with directories added by hand counting as roots as a
/// `.vyne-project` file does: so the nearest wins, even within a repository.
pub fn project_root_among(path: &Path, markers: &[String], added: &[String]) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    // Not through a link: that something is there is all that is asked.
    let holds = |directory: &Path, name: &str| fs::symlink_metadata(directory.join(name)).is_ok();
    let found = path.ancestors().find(|directory| {
        added.iter().any(|root| Path::new(root) == *directory)
            || holds(directory, CHOSEN)
            || CONTROL.iter().any(|name| holds(directory, name))
    });
    let marked = || {
        path.ancestors()
            .find(|directory| markers.iter().any(|name| holds(directory, name)))
    };
    // Without the / a path may end in, so that a root is always written the same.
    found
        .or_else(marked)
        .map(|found| found.components().collect())
}

/// The directory a language server is to take as its project's: the nearest above the
/// file that holds the first marker found anywhere above it, or else the file's own.
pub fn server_root(path: &Path, markers: &[String]) -> PathBuf {
    let marked = markers.iter().find_map(|marker| {
        let mut above = path.ancestors().skip(1);
        above.find(|directory| directory.join(marker).exists())
    });
    marked.or(path.parent()).unwrap_or(path).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_added_by_hand_is_a_root_even_within_a_repository() {
        let top = std::env::temp_dir().join(format!("vyne-added-root-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join("repo/.git")).unwrap();
        fs::create_dir_all(top.join("repo/sub/src")).unwrap();
        fs::create_dir_all(top.join("plain/src")).unwrap();
        let written = |path: PathBuf| path.into_os_string().into_string().unwrap();
        let added = [written(top.join("repo/sub")), written(top.join("plain"))];
        let within = top.join("repo/sub/src/x.rs");
        assert_eq!(project_root(&within, &[]), Some(top.join("repo")));
        assert_eq!(
            project_root_among(&within, &[], &added),
            Some(top.join("repo/sub"))
        );
        let plain = top.join("plain/src/y.rs");
        assert_eq!(project_root(&plain, &[]), None);
        assert_eq!(
            project_root_among(&plain, &[], &added),
            Some(top.join("plain"))
        );
        fs::remove_dir_all(&top).unwrap();
    }

    #[test]
    fn a_server_takes_the_first_marker_found_anywhere_above() {
        let top = std::env::temp_dir().join(format!("vyne-server-root-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir_all(top.join("a/b/src")).unwrap();
        fs::write(top.join("a/Cargo.toml"), "").unwrap();
        fs::write(top.join("a/b/package.json"), "").unwrap();
        let file = top.join("a/b/src/x.rs");
        let both = ["Cargo.toml".to_owned(), "package.json".to_owned()];
        assert_eq!(server_root(&file, &both), top.join("a"));
        assert_eq!(server_root(&file, &both[1..]), top.join("a/b"));
        assert_eq!(
            server_root(&file, &["none".to_owned()]),
            top.join("a/b/src")
        );
        fs::remove_dir_all(&top).unwrap();
    }
}
