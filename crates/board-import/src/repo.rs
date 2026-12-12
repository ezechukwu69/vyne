//! A project's files and Git history, read here or on a remote host.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use board_exec::{Executor, quote};

use crate::{Error, Result};

/// Directories no scanner reads outside a Git repository, which has `.gitignore` for it.
const SKIPPED_DIRS: &[&str] = &["target", "node_modules", "vendor", "dist", "build"];

/// A project root, reached through an [`Executor`]: the local shell, or `ssh`.
pub struct Repo {
    executor: Executor,
    root: String,
    files: OnceLock<std::result::Result<Vec<String>, String>>,
}

impl Repo {
    pub fn new(executor: Executor, root: impl Into<String>) -> Self {
        Self {
            executor,
            root: root.into(),
            files: OnceLock::new(),
        }
    }

    pub fn local(root: &Path) -> Self {
        Self::new(Executor::Local, root.to_string_lossy().into_owned())
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    pub fn is_local(&self) -> bool {
        matches!(self.executor, Executor::Local)
    }

    fn run(&self, script: &str) -> board_exec::Result<Vec<u8>> {
        self.executor
            .run(&format!("cd {} && {script}", quote(&self.root)), b"")
    }

    /// Runs `git` with `args` (already quoted) in the project; its output as text.
    pub fn git(&self, args: &str) -> Result<String> {
        // Nothing the repository names runs: no file system monitor, hook or signature
        // check, as in the editor's own Git.
        const SAFE: &str = "--no-pager -c core.fsmonitor=false -c core.hooksPath=/dev/null -c log.showSignature=false";
        match self.run(&format!("git {SAFE} {args}")) {
            Ok(out) => Ok(String::from_utf8_lossy(&out).into_owned()),
            Err(board_exec::Error::Failed { stderr, .. }) => Err(Error::Git(stderr)),
            Err(other) => Err(other.into()),
        }
    }

    pub fn is_git(&self) -> bool {
        self.git("rev-parse --git-dir").is_ok()
    }

    /// Every file the scanners may read, relative to the root: tracked, and untracked but
    /// not ignored.
    pub fn files(&self, max: usize) -> Result<&[String]> {
        let found = self
            .files
            .get_or_init(|| self.list(max).map_err(|e| e.to_string()));
        found.as_deref().map_err(|why| Error::Refused(why.clone()))
    }

    fn list(&self, max: usize) -> Result<Vec<String>> {
        let mut names: Vec<String> = if self.is_git() {
            self.git("ls-files -z --cached --others --exclude-standard")?
                .split('\0')
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect()
        } else if self.is_local() {
            let mut names = Vec::new();
            walk(Path::new(&self.root), Path::new(""), &mut names, max)?;
            names
        } else {
            return Err(Error::Refused(
                "the remote project is not a Git repository, so there is no .gitignore to respect"
                    .to_owned(),
            ));
        };
        names.sort();
        names.dedup();
        names.truncate(max);
        Ok(names)
    }

    /// A file as text, or `None` when it is missing, not text or over `max_bytes`.
    pub fn read(&self, relative: &str, max_bytes: u64) -> Result<Option<String>> {
        let bytes = if self.is_local() {
            let path = PathBuf::from(&self.root).join(relative);
            match std::fs::metadata(&path) {
                Ok(meta) if meta.is_file() && meta.len() <= max_bytes => std::fs::read(&path)?,
                _ => return Ok(None),
            }
        } else {
            let script = format!("head -c {} {}", max_bytes + 1, quote(relative));
            match self.run(&script) {
                Ok(bytes) if bytes.len() as u64 <= max_bytes => bytes,
                _ => return Ok(None),
            }
        };
        Ok(String::from_utf8(bytes).ok())
    }
}

fn walk(root: &Path, below: &Path, out: &mut Vec<String>, max: usize) -> std::io::Result<()> {
    for entry in std::fs::read_dir(root.join(below))? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = below.join(&name);
        let kind = entry.file_type()?;
        if kind.is_dir() {
            if !name.starts_with('.') && !SKIPPED_DIRS.contains(&name.as_str()) {
                walk(root, &path, out, max)?;
            }
        } else if kind.is_file() && out.len() < max {
            out.push(path.to_string_lossy().replace('\\', "/"));
        }
    }
    Ok(())
}
