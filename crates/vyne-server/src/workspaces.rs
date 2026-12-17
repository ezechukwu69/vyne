//! The file that keeps workspaces between runs, in the state directory and the user's
//! alone to read. It is JSON, with a number that says how it is written.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use vyne_core::{
    Divide, Layout, Pane, Shown, StoredWorkspace, WHOLE, WindowId, Windows, percent_of,
    state_directory,
};

use crate::history::{held, keep};

const VERSION: u32 = 1;

/// Where workspaces are kept when the user names no state directory.
pub fn default_workspaces_file() -> Option<PathBuf> {
    Some(
        state_directory()?
            .join("workspaces")
            .join("workspaces.json"),
    )
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    workspaces: Vec<Space>,
}

#[derive(Serialize, Deserialize)]
struct Space {
    name: String,
    directory: Option<PathBuf>,
    files: Vec<PathBuf>,
    windows: Option<Arrangement>,
    current: bool,
}

#[derive(Serialize, Deserialize)]
struct Arrangement {
    layout: Part,
    panes: Vec<Shows>,
    focused: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Part {
    Window(u64),
    Split {
        right: bool,
        share: u8,
        /// A file written before this was kept has halves, as splitting makes them.
        #[serde(default = "half")]
        spawned: u8,
        /// Those two in ten-thousandths. A file written before this was kept has
        /// whole percents.
        #[serde(default)]
        fine: Option<[u16; 2]>,
        first: Box<Part>,
        second: Box<Part>,
    },
}

fn half() -> u8 {
    50
}

#[derive(Serialize, Deserialize)]
struct Shows {
    /// None for a buffer that had no file.
    file: Option<PathBuf>,
    line: usize,
    column: usize,
    top: usize,
    tabs: Vec<PathBuf>,
}

/// What the file holds, without the files that are no longer there. None kept is no
/// error.
pub(crate) fn read(file: &Path) -> io::Result<Vec<StoredWorkspace>> {
    let Some(text) = held(file)? else {
        return Ok(Vec::new());
    };
    let read: File = serde_json::from_str(&text).map_err(io::Error::other)?;
    if read.version != VERSION {
        return Err(io::Error::other(format!(
            "it is written in version {}, not {VERSION}",
            read.version
        )));
    }
    // Opening a file that is gone would make an empty buffer in its place.
    let there = |path: &PathBuf| path.is_file();
    let shown = |path: Option<PathBuf>| Shown::File(path.filter(there).unwrap_or_default());
    let spaces = read.workspaces.into_iter().map(|space| StoredWorkspace {
        name: space.name,
        directory: space.directory,
        files: space.files.into_iter().filter(there).collect(),
        windows: space.windows.map(|windows| Windows {
            layout: laid(windows.layout),
            panes: windows
                .panes
                .into_iter()
                .map(|pane| Pane {
                    buffer: shown(pane.file),
                    line: pane.line,
                    column: pane.column,
                    top: pane.top,
                    tabs: pane
                        .tabs
                        .into_iter()
                        .filter(there)
                        .map(Shown::File)
                        .collect(),
                })
                .collect(),
            focused: windows.focused,
        }),
        current: space.current,
    });
    Ok(spaces.collect())
}

/// Makes the file hold these workspaces, whole or not at all.
pub(crate) fn write(file: &Path, workspaces: &[StoredWorkspace]) -> io::Result<()> {
    let path = |shown: &Shown| match shown {
        Shown::File(path) if !path.as_os_str().is_empty() => Some(path.clone()),
        _ => None,
    };
    let spaces = workspaces.iter().map(|space| Space {
        name: space.name.clone(),
        directory: space.directory.clone(),
        files: space.files.clone(),
        windows: space.windows.as_ref().map(|windows| Arrangement {
            layout: part(&windows.layout),
            panes: windows
                .panes
                .iter()
                .map(|pane| Shows {
                    file: path(&pane.buffer),
                    line: pane.line,
                    column: pane.column,
                    top: pane.top,
                    tabs: pane.tabs.iter().filter_map(path).collect(),
                })
                .collect(),
            focused: windows.focused,
        }),
        current: space.current,
    });
    let written = File {
        version: VERSION,
        workspaces: spaces.collect(),
    };
    // A path that is not text cannot be written, and the file stays as it was.
    let text = serde_json::to_string(&written).map_err(io::Error::other)?;
    keep(file, &text)
}

fn part(layout: &Layout) -> Part {
    match layout {
        Layout::Window(id) => Part::Window(id.0),
        Layout::Split {
            divide,
            share,
            spawned,
            first,
            second,
        } => Part::Split {
            right: *divide == Divide::Right,
            share: percent_of(*share),
            spawned: percent_of(*spawned),
            fine: Some([*share, *spawned]),
            first: Box::new(part(first)),
            second: Box::new(part(second)),
        },
    }
}

// How deep it goes is bounded by what serde_json reads.
fn laid(part: Part) -> Layout {
    match part {
        Part::Window(id) => Layout::Window(WindowId(id)),
        Part::Split {
            right,
            share,
            spawned,
            fine,
            first,
            second,
        } => {
            let whole = |percent: u8| u16::from(percent.min(100)) * (WHOLE / 100);
            let [share, spawned] = fine.unwrap_or([whole(share), whole(spawned)]);
            let kept = |share: u16| share.clamp(WHOLE / 100, WHOLE - WHOLE / 100);
            Layout::Split {
                divide: if right { Divide::Right } else { Divide::Below },
                share: kept(share),
                spawned: kept(spawned),
                first: Box::new(laid(*first)),
                second: Box::new(laid(*second)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{env, fs, process};

    use super::*;

    #[test]
    fn a_split_saved_without_the_share_it_was_made_with_was_a_half() {
        let old =
            r#"{"split":{"right":true,"share":70,"first":{"window":0},"second":{"window":1}}}"#;
        let read = laid(serde_json::from_str(old).unwrap());
        assert!(
            matches!(
                read,
                Layout::Split {
                    share: 7_000,
                    spawned: 5_000,
                    ..
                }
            ),
            "{read:?}"
        );
    }

    #[test]
    fn workspaces_come_back_as_they_were_but_for_files_that_are_gone() {
        let directory = env::temp_dir().join(format!("vyne-w-{}", process::id()));
        let _ = fs::remove_dir_all(&directory);
        let file = directory.join("kept").join("workspaces.json");
        assert!(read(&file).unwrap().is_empty());
        let there = directory.join("there");
        let gone = directory.join("gone");
        let pane = |buffer: &Path| Pane {
            buffer: Shown::File(buffer.to_owned()),
            line: 3,
            column: 2,
            top: 1,
            tabs: vec![Shown::File(there.clone()), Shown::File(gone.clone())],
        };
        let space = StoredWorkspace {
            name: "notes".to_owned(),
            directory: Some(directory.clone()),
            files: vec![there.clone(), gone.clone()],
            windows: Some(Windows {
                layout: Layout::Split {
                    divide: Divide::Right,
                    // Not whole percents.
                    share: 4_013,
                    spawned: 2_500,
                    first: Box::new(Layout::Window(WindowId(0))),
                    second: Box::new(Layout::Window(WindowId(1))),
                },
                panes: vec![pane(&there), pane(&gone)],
                focused: 1,
            }),
            current: true,
        };
        write(&file, std::slice::from_ref(&space)).unwrap();
        fs::write(&there, "").unwrap();
        let mut kept = space;
        kept.files = vec![there.clone()];
        let panes = &mut kept.windows.as_mut().unwrap().panes;
        panes[1].buffer = Shown::File(PathBuf::new());
        for pane in panes {
            pane.tabs = vec![Shown::File(there.clone())];
        }
        assert_eq!(read(&file).unwrap(), [kept]);
        fs::write(&file, "not it").unwrap();
        assert!(read(&file).is_err());
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_write_that_fails_leaves_the_file_whole_and_nothing_beside_it() {
        let directory = env::temp_dir().join(format!("vyne-wa-{}", process::id()));
        let _ = fs::remove_dir_all(&directory);
        let file = directory.join("workspaces.json");
        let space = |name: &str| StoredWorkspace {
            name: name.to_owned(),
            directory: None,
            files: Vec::new(),
            windows: None,
            current: true,
        };
        write(&file, &[space("first")]).unwrap();
        let first = fs::read_to_string(&file).unwrap();
        // Written over, it is whole at once: the new text or the old, never part.
        write(&file, &[space("second")]).unwrap();
        assert!(fs::read_to_string(&file).unwrap().contains("second"));
        // A place that cannot be renamed over fails, and what was written first goes.
        let blocked = directory.join("blocked");
        fs::create_dir_all(blocked.join("inside")).unwrap();
        assert!(write(&blocked, &[space("third")]).is_err());
        let mut names: Vec<_> = fs::read_dir(&directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["blocked", "workspaces.json"]);
        assert_ne!(fs::read_to_string(&file).unwrap(), first);
        assert!(read(&file).unwrap()[0].name == "second");
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_session_with_no_file_in_it_has_nothing_to_bring_back() {
        let empty = StoredWorkspace {
            name: "main".to_owned(),
            directory: None,
            files: Vec::new(),
            windows: Some(Windows {
                layout: Layout::Window(WindowId(0)),
                panes: vec![Pane {
                    buffer: Shown::File(PathBuf::new()),
                    line: 0,
                    column: 0,
                    top: 0,
                    tabs: Vec::new(),
                }],
                focused: 0,
            }),
            current: true,
        };
        assert!(!empty.has_files());
        let mut shown = empty.clone();
        shown.windows.as_mut().unwrap().panes[0].tabs = vec![Shown::File("/a".into())];
        assert!(shown.has_files());
        let mut named = empty;
        named.files = vec!["/a".into()];
        assert!(named.has_files());
    }
}
