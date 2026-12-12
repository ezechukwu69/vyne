//! What is there for each language, and whether its programs are installed: what
//! `vyne health` and `M-x language-health` show. The facts are rows of strings made by
//! `%health-facts` (health.scm); programs and grammars are looked for here, and nothing
//! is loaded, fetched or started.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

/// The columns a line fits in.
const WIDTH: usize = 80;
/// Where the grammar column and the column of programs start.
const GRAMMAR: usize = 20;
const PROGRAMS: usize = 35;

/// Where Xcode keeps `lldb-dap`, asked once.
pub fn xcrun_lldb_dap() -> Option<String> {
    static FOUND: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FOUND
        .get_or_init(|| {
            let run = Command::new("xcrun")
                .args(["-f", "lldb-dap"])
                .output()
                .ok()?;
            let found = String::from_utf8(run.stdout).ok()?;
            (run.status.success() && !found.trim().is_empty()).then(|| found.trim().to_owned())
        })
        .clone()
}

/// The file a program's name runs: a path as it is, else the first on `PATH`, and on
/// macOS `lldb-dap` where Xcode keeps it.
fn program_path(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        return Some(PathBuf::from(program)).filter(|path| path.is_file());
    }
    let paths = std::env::var_os("PATH").unwrap_or_default();
    let mut there = std::env::split_paths(&paths).map(|directory| directory.join(program));
    there.find(|path| path.is_file()).or_else(|| {
        let xcode = cfg!(target_os = "macos") && program == "lldb-dap";
        xcode.then(xcrun_lldb_dap)?.map(PathBuf::from)
    })
}

/// Whether Python can find a module, without running it. `/` is the directory, so
/// that nothing where this is asked from is taken for it.
fn has_module(python: &Path, module: &str) -> bool {
    let find = "import importlib.util,sys;\
                sys.exit(importlib.util.find_spec(sys.argv[1]) is None)";
    let child = Command::new(python)
        .args(["-c", find, module])
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return false };
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

struct Mode<'a> {
    name: &'a str,
    title: &'a str,
    origin: &'a str,
    grammar: &'a str,
    files: &'a str,
    language: bool,
}

struct Server<'a> {
    name: &'a str,
    origin: &'a str,
    program: &'a str,
    /// Its group runs another.
    alternative: bool,
    modes: &'a [String],
}

struct Debugger<'a> {
    name: &'a str,
    origin: &'a str,
    modes: &'a str,
    command: &'a [String],
}

#[derive(Default)]
struct Facts<'a> {
    modes: Vec<Mode<'a>>,
    servers: Vec<Server<'a>>,
    debuggers: Vec<Debugger<'a>>,
    /// Each grammar's origin and, if known, its source.
    grammars: BTreeMap<&'a str, (&'a str, &'a [String])>,
    groups: Vec<&'a str>,
    directory: &'a str,
    fetching: bool,
}

/// What a program or an adapter is found to be.
struct Found {
    /// Where it is.
    path: Option<PathBuf>,
    /// Why it cannot be used, or nothing.
    missing: Option<String>,
}

fn found(program: &str) -> Found {
    let path = program_path(program);
    let missing = path.is_none().then(|| program.to_owned());
    Found { path, missing }
}

impl Debugger<'_> {
    /// Its program, and for one Python runs as a module, that module.
    fn found(&self) -> Found {
        let Some(program) = self.command.first() else {
            return found("");
        };
        let mut there = found(program);
        let python = Path::new(program)
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with("python"));
        if python
            && let Some(path) = &there.path
            && let [_, flag, module, ..] = self.command
            && flag == "-m"
        {
            let module = module.split('.').next().unwrap_or(module);
            if !has_module(path, module) {
                there.missing = Some(format!("the Python module {module}"));
            }
        }
        there
    }

    /// An adapter already listening, which there is nothing to look for.
    fn address(&self) -> Option<String> {
        match self.command {
            [tcp, host, port] if tcp == "tcp" => Some(format!("{host}:{port}")),
            _ => None,
        }
    }
}

fn read(rows: &[Vec<String>]) -> Facts<'_> {
    let mut facts = Facts::default();
    for row in rows {
        let field = |at: usize| row.get(at).map_or("", String::as_str);
        let rest = |from: usize| row.get(from..).unwrap_or_default();
        match field(0) {
            "mode" => facts.modes.push(Mode {
                name: field(1),
                title: field(2),
                origin: field(3),
                grammar: field(4),
                files: field(5),
                language: field(6) == "language",
            }),
            "server" => facts.servers.push(Server {
                name: field(1),
                origin: field(2),
                program: field(3),
                alternative: field(4) == "alternative",
                modes: rest(5),
            }),
            "group" => facts.groups.push(field(1)),
            "debugger" => facts.debuggers.push(Debugger {
                name: field(1),
                origin: field(2),
                modes: field(3),
                command: rest(4),
            }),
            "grammar" => {
                facts.grammars.insert(field(1), (field(2), rest(3)));
            }
            "grammars" => {
                facts.directory = field(1);
                facts.fetching = field(2) == "fetch";
            }
            _ => {}
        }
    }
    facts
}

fn yours(origin: &str) -> bool {
    origin == "yours"
}

/// A mode's name as `vyne health` takes it.
fn short(mode: &str) -> &str {
    mode.strip_suffix("-mode").unwrap_or(mode)
}

impl<'a> Facts<'a> {
    fn servers_of(&self, mode: &str) -> impl Iterator<Item = &Server<'a>> {
        self.servers
            .iter()
            .filter(move |server| server.modes.iter().any(|one| one == mode))
    }

    fn debuggers_of(&self, mode: &str) -> impl Iterator<Item = &Debugger<'a>> {
        self.debuggers
            .iter()
            .filter(move |debugger| debugger.modes.split(' ').any(|one| one == mode))
    }

    /// Whether a mode is one of a language: not one of Vyne's own buffers.
    fn is_language(&self, mode: &Mode) -> bool {
        // A buffer's name, as *help*, is not a file's.
        let of_files = |files: &str| {
            let buffer =
                |name: &str| name.starts_with('*') && name.ends_with('*') && name.len() > 1;
            files
                .split(' ')
                .any(|file| !file.is_empty() && !buffer(file))
        };
        mode.name != "server-changes-mode"
            && (mode.language
                || !mode.grammar.is_empty()
                || self.servers_of(mode.name).next().is_some()
                || self.debuggers_of(mode.name).next().is_some()
                || (yours(mode.origin) && of_files(mode.files)))
    }

    fn grammar_is_yours(&self, name: &str) -> bool {
        self.grammars
            .get(name)
            .is_some_and(|(origin, _)| yours(origin))
    }

    /// Where a grammar stands.
    fn grammar_state(&self, name: &str) -> &'static str {
        if name.is_empty() {
            return "none";
        }
        if vyne_syntax::built_in(name) {
            return "built in";
        }
        if vyne_syntax::names().contains(&name) {
            return "built";
        }
        let Some((_, [from, revision, subdirectory, ..])) = self.grammars.get(name) else {
            return "no source";
        };
        let from = crate::syntax::path(from);
        let source = vyne_syntax::Source {
            from: from.to_str().unwrap_or_default(),
            revision,
            subdirectory,
        };
        let directory = crate::syntax::path(self.directory);
        if vyne_syntax::installed(&directory, name, source).is_some() {
            "built"
        } else if self.fetching {
            "on first open"
        } else {
            "not built"
        }
    }

    /// Whether anything of a language is the user's.
    fn mode_is_yours(&self, mode: &Mode) -> bool {
        yours(mode.origin)
            || self.grammar_is_yours(mode.grammar)
            || self
                .servers_of(mode.name)
                .any(|server| yours(server.origin))
            || self
                .debuggers_of(mode.name)
                .any(|debugger| yours(debugger.origin))
    }
}

/// How something stands, said by a mark as much as by a colour.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Installed,
    Missing,
    NotChosen,
}

impl State {
    fn mark(self) -> &'static str {
        match self {
            Self::Installed => "✓",
            Self::Missing => "✗",
            Self::NotChosen => "–",
        }
    }

    fn colour(self) -> &'static str {
        match self {
            Self::Installed => "32",
            Self::Missing => "31",
            Self::NotChosen => "33",
        }
    }
}

#[derive(Clone, Copy)]
struct Look {
    colour: bool,
}

impl Look {
    fn paint(self, code: &str, text: &str) -> String {
        match self.colour {
            true => format!("\x1b[{code}m{text}\x1b[0m"),
            false => text.to_owned(),
        }
    }

    fn head(self, text: &str) -> String {
        self.paint("1", text)
    }

    fn marked(self, state: State, text: &str) -> String {
        self.paint(state.colour(), &format!("{} {text}", state.mark()))
    }
}

fn pad(text: &str, width: usize) -> String {
    let length = text.chars().count();
    match length < width {
        true => format!("{text}{}", " ".repeat(width - length)),
        false => format!("{text} "),
    }
}

/// Pieces laid out after a start already written, `indent` wide, going on below where
/// the line is full. Each piece is its width and itself.
fn flow(start: &str, indent: usize, gap: usize, pieces: &[(usize, String)], out: &mut String) {
    out.push_str(start);
    let mut at = indent;
    for (place, (width, piece)) in pieces.iter().enumerate() {
        if place > 0 && at + gap + width > WIDTH {
            out.push('\n');
            out.push_str(&" ".repeat(indent));
            at = indent;
        } else if place > 0 {
            out.push_str(&" ".repeat(gap));
            at += gap;
        }
        out.push_str(piece);
        at += width;
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push('\n');
}

fn words(text: &str) -> Vec<(usize, String)> {
    let each = text.split(' ').filter(|word| !word.is_empty());
    each.map(|word| (word.chars().count(), word.to_owned()))
        .collect()
}

/// A sentence in lines that fit, the later ones further in. A word too long for a
/// line, as a path can be, has one of its own.
#[must_use]
pub fn wrap(text: &str) -> String {
    let mut out = String::new();
    flow("", 0, 1, &words(text), &mut out);
    out.pop();
    out.replace('\n', "\n  ")
}

fn server_state(server: &Server) -> State {
    match program_path(server.program) {
        None => State::Missing,
        Some(_) if server.alternative => State::NotChosen,
        Some(_) => State::Installed,
    }
}

fn star(origin: &str) -> &'static str {
    if yours(origin) { "*" } else { "" }
}

/// Every language, with those that have something of the user's first, then Vyne's,
/// then Helix's, and what there is in all.
pub fn report(rows: &[Vec<String>], colour: bool) -> String {
    let facts = read(rows);
    let look = Look { colour };
    let mut modes: Vec<&Mode> = facts
        .modes
        .iter()
        .filter(|mode| facts.is_language(mode))
        .collect();
    modes.sort_by_key(|mode| short(mode.name));
    let mut out = String::from(
        "✓ installed  ✗ not installed  – installed, not chosen  * yours\n\
         Grammars not built yet are fetched when a file is first opened.\n\n",
    );
    let header = format!(
        "{}{}{}",
        pad("Language", GRAMMAR),
        pad("Grammar", PROGRAMS - GRAMMAR),
        "Language servers and debuggers"
    );
    out.push_str(&look.head(&header));
    out.push('\n');
    // None for an adapter that is connected to, which there is no looking for.
    let debuggers: Vec<Option<State>> = facts
        .debuggers
        .iter()
        .map(|debugger| {
            let looked = debugger.address().is_none();
            looked.then(|| match debugger.found().missing {
                Some(_) => State::Missing,
                None => State::Installed,
            })
        })
        .collect();
    let section = |mode: &Mode| match mode.origin {
        _ if facts.mode_is_yours(mode) => 0,
        "helix" => 2,
        _ => 1,
    };
    for (number, title) in ["Yours", "Vyne's", "From Helix"].into_iter().enumerate() {
        let theirs: Vec<&&Mode> = modes
            .iter()
            .filter(|mode| section(mode) == number)
            .collect();
        if theirs.is_empty() {
            continue;
        }
        out.push_str(&format!("\n{}\n", look.head(title)));
        for mode in theirs {
            let name = format!("{}{}", short(mode.name), star(mode.origin));
            let mine = if facts.grammar_is_yours(mode.grammar) {
                "*"
            } else {
                ""
            };
            let grammar = format!("{}{mine}", facts.grammar_state(mode.grammar));
            let start = format!(
                "{}{}",
                pad(&name, GRAMMAR),
                pad(&grammar, PROGRAMS - GRAMMAR)
            );
            let indent = start.chars().count();
            let mut pieces = Vec::new();
            for server in facts.servers_of(mode.name) {
                let text = format!("{}{}", server.name, star(server.origin));
                let width = text.chars().count() + 2;
                pieces.push((width, look.marked(server_state(server), &text)));
            }
            for (debugger, &state) in facts.debuggers.iter().zip(&debuggers) {
                if debugger.modes.split(' ').any(|one| one == mode.name) {
                    let text = format!("{}{}", debugger.name, star(debugger.origin));
                    let (width, said) = match state {
                        Some(state) => (text.chars().count() + 9, look.marked(state, &text)),
                        None => (text.chars().count() + 13, format!("{text} (tcp)")),
                    };
                    pieces.push((width, format!("debug: {said}")));
                }
            }
            if pieces.is_empty() {
                pieces.push((1, "-".to_owned()));
            }
            flow(&start, indent, 2, &pieces, &mut out);
        }
    }

    // What is the user's and belongs to no language listed.
    let listed = |name: &str| modes.iter().any(|mode| mode.name == name);
    let mut alone = Vec::new();
    for server in facts.servers.iter().filter(|server| yours(server.origin)) {
        if !server.modes.iter().any(|mode| listed(mode)) {
            alone.push(format!("server {}", server.name));
        }
    }
    for debugger in facts.debuggers.iter().filter(|one| yours(one.origin)) {
        if !debugger.modes.split(' ').any(listed) {
            alone.push(format!("debugger {}", debugger.name));
        }
    }
    for (&name, _) in facts
        .grammars
        .iter()
        .filter(|(_, (origin, _))| yours(origin))
    {
        if !modes.iter().any(|mode| mode.grammar == name) {
            alone.push(format!("grammar {name}, {}", facts.grammar_state(name)));
        }
    }
    if !alone.is_empty() {
        out.push_str(&format!("\n{}\n", look.head("Also yours, for no language")));
        for one in alone {
            out.push_str(&format!("  {one}\n"));
        }
    }

    let installed = facts
        .servers
        .iter()
        .filter(|server| program_path(server.program).is_some())
        .count();
    let working = debuggers
        .iter()
        .filter(|&&state| state == Some(State::Installed))
        .count();
    let mine = modes
        .iter()
        .filter(|mode| facts.mode_is_yours(mode))
        .count();
    out.push_str(&format!(
        "\n{} languages, {mine} with something of yours. Installed: {installed} of {} \
         servers,\n{working} of {} debuggers.\n",
        modes.len(),
        facts.servers.len(),
        debuggers.iter().flatten().count(),
    ));
    out
}

/// How many letters are to be put right between two names.
fn distance(one: &str, other: &str) -> usize {
    let other: Vec<char> = other.chars().collect();
    let mut last: Vec<usize> = (0..=other.len()).collect();
    for (row, a) in one.chars().enumerate() {
        let mut next = vec![row + 1];
        for (column, &b) in other.iter().enumerate() {
            let changed = last[column] + usize::from(a != b);
            next.push(changed.min(last[column + 1] + 1).min(next[column] + 1));
        }
        last = next;
    }
    last[other.len()]
}

/// One language in full, or why there is none of that name.
pub fn detail(rows: &[Vec<String>], asked: &str, colour: bool) -> Result<String, String> {
    let facts = read(rows);
    let look = Look { colour };
    let wanted = asked.to_lowercase();
    let modes: Vec<&Mode> = facts
        .modes
        .iter()
        .filter(|mode| facts.is_language(mode))
        .collect();
    let by = |same: &dyn Fn(&Mode) -> bool| modes.iter().copied().find(|mode| same(mode));
    let mode = by(&|mode| mode.name.to_lowercase() == wanted)
        .or_else(|| by(&|mode| short(mode.name).to_lowercase() == wanted))
        .or_else(|| by(&|mode| mode.title.to_lowercase() == wanted))
        .or_else(|| by(&|mode| mode.grammar == wanted));
    let Some(mode) = mode else {
        let mut close: Vec<(usize, &str)> = modes
            .iter()
            .filter_map(|mode| {
                let name = short(mode.name);
                let far =
                    distance(&wanted, name).min(distance(&wanted, &mode.title.to_lowercase()));
                let within = wanted.len() > 2 && name.contains(&wanted);
                let allowed = (wanted.len() / 3).max(1) + 1;
                (far <= allowed || within).then_some((far, name))
            })
            .collect();
        close.sort_unstable();
        let close: Vec<&str> = close.iter().take(5).map(|(_, name)| *name).collect();
        let hint = match close.is_empty() {
            true => "`vyne health` lists them all".to_owned(),
            false => format!("close: {}", close.join(", ")),
        };
        return Err(format!("no language is called {asked}; {hint}"));
    };

    let from = match mode.origin {
        "yours" => "yours",
        "helix" => "from Helix",
        _ => "Vyne's",
    };
    let title = format!(
        "{} — {} ({}), {from}",
        short(mode.name),
        mode.title,
        mode.name
    );
    let mut out = format!("{}\n", look.head(&title));
    let files = if mode.files.is_empty() {
        "none"
    } else {
        mode.files
    };
    flow("Files     ", 10, 2, &words(files), &mut out);
    let mine = if facts.grammar_is_yours(mode.grammar) {
        ", yours"
    } else {
        ""
    };
    let grammar = match (mode.grammar, facts.grammar_state(mode.grammar)) {
        ("", _) => "none".to_owned(),
        (name, "on first open") => format!("{name}, fetched when first opened{mine}"),
        (name, state) => format!("{name}, {state}{mine}"),
    };
    out.push_str(&format!("Grammar   {grammar}\n"));

    let mut missing = Vec::new();
    let mark_of = |origin: &str| if yours(origin) { " (yours)" } else { "" };
    out.push_str(&format!("\n{}\n", look.head("Language servers")));
    let servers: Vec<&Server> = facts.servers_of(mode.name).collect();
    if servers.is_empty() {
        out.push_str("  none declared\n");
    }
    for server in &servers {
        let state = server_state(server);
        let said = match state {
            State::Installed => "runs",
            State::NotChosen => "installed, not chosen",
            State::Missing => "not installed",
        };
        let name = format!("{}{}", server.name, mark_of(server.origin));
        out.push_str(&format!("  {}  {said}\n", look.marked(state, &name)));
        match program_path(server.program) {
            Some(path) => out.push_str(&format!("      {}\n", path.display())),
            None => {
                out.push_str(&format!("      {} is not on the PATH\n", server.program));
                missing.push(server.program.to_owned());
            }
        }
    }
    // Which of a group runs, and why.
    let names: Vec<&str> = servers.iter().map(|server| server.name).collect();
    for line in facts.groups.iter().filter(|line| !line.starts_with(' ')) {
        let Some((group, why)) = line.split_once(": ") else {
            continue;
        };
        let start = facts.groups.iter().position(|one| one == line).unwrap_or(0);
        let member = |one: &&str| {
            let name = one.trim_start().split(':').next().unwrap_or_default();
            names.contains(&name)
        };
        let after = facts.groups.iter().skip(start + 1);
        if after.take_while(|one| one.starts_with(' ')).any(member) {
            let said = format!("Of the group {group}: {why}");
            out.push_str(&format!("  {}\n", wrap(&said)));
        }
    }

    out.push_str(&format!("\n{}\n", look.head("Debuggers")));
    let debuggers: Vec<&Debugger> = facts.debuggers_of(mode.name).collect();
    if debuggers.is_empty() {
        out.push_str("  none declared\n");
    }
    for debugger in debuggers {
        let name = format!("{}{}", debugger.name, mark_of(debugger.origin));
        if let Some(address) = debugger.address() {
            out.push_str(&format!(
                "  {name}  connects to {address}, which is not checked\n"
            ));
            continue;
        }
        let there = debugger.found();
        let state = match there.missing {
            Some(_) => State::Missing,
            None => State::Installed,
        };
        let said = match state {
            State::Missing => "not installed",
            _ => "installed",
        };
        out.push_str(&format!("  {}  {said}\n", look.marked(state, &name)));
        if let Some(path) = &there.path {
            out.push_str(&format!("      {}\n", path.display()));
        }
        if let Some(what) = there.missing {
            out.push_str(&format!("      {what} is missing\n"));
            missing.push(what);
        }
    }

    if !missing.is_empty() {
        missing.dedup();
        let pieces: Vec<(usize, String)> = missing
            .iter()
            .enumerate()
            .map(|(at, what)| {
                let comma = if at + 1 < missing.len() { "," } else { "" };
                (what.chars().count() + comma.len(), format!("{what}{comma}"))
            })
            .collect();
        out.push('\n');
        flow("Missing:  ", 10, 1, &pieces, &mut out);
    }
    Ok(out)
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("%health-report", |rows: Vec<Vec<String>>| {
        report(&rows, false)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(written: &[&[&str]]) -> Vec<Vec<String>> {
        let row = |row: &&[&str]| row.iter().map(|one| (*one).to_owned()).collect();
        written.iter().map(row).collect()
    }

    #[test]
    fn colour_is_only_added_and_lines_fit() {
        let many: Vec<String> = (0..12).map(|n| format!("server-number-{n}")).collect();
        let mut facts = rows(&[&["mode", "x-mode", "X", "vyne", "", "*.x", "language"]]);
        for name in &many {
            facts.extend(rows(&[&["server", name, "vyne", "/no/such", "", "x-mode"]]));
        }
        let plain = report(&facts, false);
        assert!(!plain.contains('\x1b'), "{plain}");
        assert!(
            plain.lines().all(|line| line.chars().count() <= WIDTH),
            "{plain}"
        );
        let painted = report(&facts, true);
        let mut left = String::new();
        let mut escape = false;
        for one in painted.chars() {
            escape = escape || one == '\x1b';
            if !escape {
                left.push(one);
            }
            escape = escape && one != 'm';
        }
        assert_eq!(left, plain);
    }

    #[test]
    fn a_name_that_is_not_there_suggests_close_ones() {
        let facts = rows(&[&[
            "mode",
            "rust-mode",
            "Rust",
            "vyne",
            "rust",
            "*.rs",
            "language",
        ]]);
        let said = detail(&facts, "rsut", false).unwrap_err();
        assert!(said.contains("close: rust"), "{said}");
    }
}
