//! Fetching a grammar's source and compiling it, with the user's own `git` and C
//! compiler. It takes as long as those do, so it is not for the editor's thread.

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The most one command may take.
const PATIENCE: Duration = Duration::from_secs(600);

/// Told of each program a build runs, with its number and command line, and then
/// that it ended: the process monitor lists them (M30).
static WATCHER: OnceLock<Watcher> = OnceLock::new();

/// What is called when a build's program starts, and when it ends.
type Watcher = (fn(u32, &str), fn(u32));

/// Has the programs builds run told to these, for as long as the process lasts. Only
/// the first call counts.
pub fn watch_builds(started: fn(u32, &str), ended: fn(u32)) {
    let _ = WATCHER.set((started, ended));
}

/// A running program a watcher was told of, told of its end when this is dropped.
struct Watched(u32);

impl Drop for Watched {
    fn drop(&mut self) {
        if let Some((_, ended)) = WATCHER.get() {
            ended(self.0);
        }
    }
}

/// How the addresses of repositories begin; anything else is a directory.
const ADDRESSES: [&str; 5] = ["https://", "http://", "ssh://", "git://", "file://"];

/// Where a grammar's source is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Source<'a> {
    /// A directory by its whole path, or a Git repository's address.
    pub from: &'a str,
    /// The tag, branch or commit of a repository to build; its default if empty.
    pub revision: &'a str,
    /// Where in the source the grammar is, if not at its top.
    pub subdirectory: &'a str,
}

/// A grammar that has been compiled.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    pub library: PathBuf,
    /// The directory of its queries, such as `highlights.scm`.
    pub queries: PathBuf,
}

/// Whether a name can be a grammar's: it names a directory and a C function.
fn check_name(name: &str) -> Result<(), String> {
    let kept = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
    if name.is_empty() || name.starts_with('-') || !name.chars().all(kept) {
        return Err(format!(
            "a grammar's name is made of letters, digits, - and _, not {name:?}"
        ));
    }
    Ok(())
}

/// Whether a source is a repository to clone rather than a directory to read.
fn is_address(from: &str) -> bool {
    // `user@host:path`, as Git also writes addresses.
    let scp = from.split_once(':').is_some_and(|(host, _)| {
        host.contains('@') && !host.contains('/') && !host.starts_with('-')
    });
    scp || ADDRESSES.iter().any(|start| from.starts_with(start))
}

/// What is kept of a build, to know it again.
fn record(source: Source<'_>, library: &str) -> String {
    let Source {
        from,
        revision,
        subdirectory,
    } = source;
    format!("{from}\n{revision}\n{subdirectory}\n{library}\n")
}

/// The grammar of a name built under a directory from this source, if it has been.
pub fn installed(under: &Path, name: &str, source: Source<'_>) -> Option<Installed> {
    check_name(name).ok()?;
    let home = under.join(name);
    let built = fs::read_to_string(home.join("built")).ok()?;
    let library = built.lines().nth(3)?;
    let found = Installed {
        library: home.join(library),
        queries: home.join("queries"),
    };
    (built == record(source, library) && found.library.is_file()).then_some(found)
}

/// Runs a command to its end, keeping what it says of a failure.
fn run(command: &mut Command, home: &Path) -> Result<(), String> {
    let program = command.get_program().to_string_lossy().into_owned();
    let log = home.join("log");
    let said = fs::File::create(&log).map_err(|error| error.to_string())?;
    // Nothing is there to answer a question with.
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(said);
    let mut child = command
        .spawn()
        .map_err(|error| format!("cannot run {program}: {error}"))?;
    let _watched = WATCHER.get().map(|(started, _)| {
        let arguments = command.get_args().map(|word| word.to_string_lossy());
        let line = std::iter::once(program.as_str().into())
            .chain(arguments)
            .collect::<Vec<_>>()
            .join(" ");
        started(child.id(), &line);
        Watched(child.id())
    });
    let began = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if began.elapsed() > PATIENCE {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{program} took too long"));
        }
        thread::sleep(Duration::from_millis(50));
    };
    if status.success() {
        return Ok(());
    }
    let said = fs::read_to_string(&log).unwrap_or_default();
    let lines: Vec<&str> = said.lines().filter(|line| !line.is_empty()).collect();
    let last = lines[lines.len().saturating_sub(5)..].join("; ");
    Err(format!("{program} failed: {last}"))
}

/// Clones a repository into a directory made for it.
fn fetch(source: Source<'_>, home: &Path) -> Result<PathBuf, String> {
    let into = home.join("source");
    if into.exists() {
        fs::remove_dir_all(&into).map_err(|error| error.to_string())?;
    }
    let git = || {
        let mut git = Command::new("git");
        git.env("GIT_TERMINAL_PROMPT", "0");
        git
    };
    // One that begins with `-` would be read as an option.
    if source.revision.starts_with('-') {
        return Err(format!("{} is not a revision", source.revision));
    }
    // Only the revision wanted, where the host lets a commit be fetched by itself.
    if !source.revision.is_empty() {
        let mut init = git();
        run(init.args(["init", "--quiet"]).arg(&into), home)?;
        let mut fetch = git();
        fetch.arg("-C").arg(&into);
        fetch.args(["fetch", "--quiet", "--depth", "1", "--"]);
        if run(fetch.arg(source.from).arg(source.revision), home).is_ok() {
            let mut checkout = git();
            checkout.arg("-C").arg(&into);
            run(
                checkout.args(["checkout", "--quiet", "--detach", "FETCH_HEAD"]),
                home,
            )?;
            return Ok(into);
        }
        fs::remove_dir_all(&into).map_err(|error| error.to_string())?;
    }
    let mut clone = git();
    clone.args(["clone", "--quiet"]);
    if source.revision.is_empty() {
        clone.args(["--depth", "1"]);
    }
    run(clone.arg("--").arg(source.from).arg(&into), home)?;
    if !source.revision.is_empty() {
        let mut checkout = git();
        checkout.arg("-C").arg(&into);
        checkout.args(["checkout", "--quiet", "--detach", source.revision]);
        run(&mut checkout, home)?;
    }
    Ok(into)
}

/// Compiles the parser in a directory, with its scanner if it has one.
fn compile(sources: &Path, library: &Path, home: &Path) -> Result<(), String> {
    let parser = sources.join("parser.c");
    if !parser.is_file() {
        return Err(format!(
            "there is no {}: a grammar's source holds its generated parser",
            parser.display()
        ));
    }
    let c_scanner = Some(sources.join("scanner.c")).filter(|path| path.is_file());
    let others = ["scanner.cc", "scanner.cpp"].map(|name| sources.join(name));
    let other = others.into_iter().find(|path| path.is_file());
    let (variable, default) = match other {
        Some(_) => ("CXX", "c++"),
        None => ("CC", "cc"),
    };
    let compiler = env::var_os(variable).unwrap_or_else(|| OsStr::new(default).to_owned());
    let mut command = Command::new(compiler);
    command.args(["-O2", "-fPIC", "-shared", "-I"]).arg(sources);
    command.arg("-o").arg(library);
    command.args(["-x", "c"]).arg(parser).args(c_scanner);
    if let Some(other) = other {
        command.args(["-x", "c++"]).arg(other);
    }
    run(&mut command, home)
}

/// Copies the query files of a source, in place of those kept before.
fn copy_queries(from: &Path, to: &Path) -> Result<(), String> {
    let failed = |error: std::io::Error| error.to_string();
    if to.exists() {
        fs::remove_dir_all(to).map_err(failed)?;
    }
    fs::create_dir_all(to).map_err(failed)?;
    for entry in fs::read_dir(from).map_err(failed)? {
        let path = entry.map_err(failed)?.path();
        let query = path.extension() == Some(OsStr::new("scm")) && path.is_file();
        if let Some(name) = path.file_name().filter(|_| query) {
            fs::copy(&path, to.join(name)).map_err(failed)?;
        }
    }
    Ok(())
}

/// Fetches a grammar's source if it is a repository, compiles it under a directory,
/// and keeps its queries beside it.
pub fn install(under: &Path, name: &str, source: Source<'_>) -> Result<Installed, String> {
    check_name(name)?;
    let directory = Path::new(source.from);
    let address = is_address(source.from);
    if !address && !directory.is_absolute() {
        return Err(format!(
            "a grammar comes from a directory by its whole path or a repository's address, not {:?}",
            source.from
        ));
    }
    let inside = Path::new(source.subdirectory);
    let plain = inside
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)));
    if !plain {
        return Err(format!(
            "{} is not a directory within the source",
            source.subdirectory
        ));
    }
    let home = under.join(name);
    fs::create_dir_all(&home).map_err(|error| error.to_string())?;
    let top = match address {
        true => fetch(source, &home)?,
        false => directory.to_owned(),
    };
    let root = top.join(inside);

    // A name of its own each time: a library once opened is not read again.
    let built = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let ending = std::env::consts::DLL_EXTENSION;
    let file = format!("parser-{}.{ending}", built.as_nanos());
    let library = home.join(&file);
    compile(&root.join("src"), &library, &home)?;

    // Some keep one set of queries at the top for the grammars within.
    let queries = [root.join("queries"), top.join("queries")];
    let queries = queries.into_iter().find(|path| path.is_dir());
    // A grammar Vyne has queries of its own for may come without.
    match queries {
        Some(queries) => copy_queries(&queries, &home.join("queries"))?,
        None => fs::create_dir_all(home.join("queries")).map_err(|error| error.to_string())?,
    }

    for entry in fs::read_dir(&home).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
        let old = path.extension() == Some(OsStr::new(ending)) && path != library;
        if old {
            let _ = fs::remove_file(path);
        }
    }
    fs::write(home.join("built"), record(source, &file)).map_err(|error| error.to_string())?;
    Ok(Installed {
        library,
        queries: home.join("queries"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grammar_is_cloned_compiled_and_known_again() {
        let top = env::temp_dir().join(format!("vyne-grammar-{}", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        let repository = top.join("repository");
        fs::create_dir_all(repository.join("inner/src")).unwrap();
        fs::create_dir_all(repository.join("queries")).unwrap();
        let parser = "const void *tree_sitter_made(void) { return 0; }\n";
        fs::write(repository.join("inner/src/parser.c"), parser).unwrap();
        fs::write(repository.join("queries/highlights.scm"), "(a) @b\n").unwrap();
        let git = |arguments: &[&str]| {
            let mut git = Command::new("git");
            git.arg("-C").arg(&repository).args(arguments);
            assert!(git.status().unwrap().success(), "{arguments:?}");
        };
        git(&["init", "--quiet"]);
        git(&["add", "."]);
        git(&[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--quiet",
            "-m",
            "one",
        ]);

        let address = format!("file://{}", repository.display());
        let source = Source {
            from: &address,
            subdirectory: "inner",
            ..Source::default()
        };
        let under = top.join("grammars");
        assert_eq!(installed(&under, "made", source), None);
        let made = install(&under, "made", source).unwrap();
        assert_eq!(installed(&under, "made", source), Some(made.clone()));
        assert!(made.queries.join("highlights.scm").is_file());
        assert!(crate::open(&made.library, "tree_sitter_made").is_ok());

        for (name, from, subdirectory) in [
            ("../out", address.as_str(), ""),
            ("made", "--upload-pack=x", ""),
            ("made", "relative", ""),
            ("made", address.as_str(), "../.."),
            ("made", address.as_str(), "none"),
        ] {
            let source = Source {
                from,
                subdirectory,
                ..Source::default()
            };
            assert!(install(&under, name, source).is_err(), "{name} {from}");
        }
        fs::remove_dir_all(top).unwrap();
    }
}
