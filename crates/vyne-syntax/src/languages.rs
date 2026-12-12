//! The languages there are: those built in and those loaded from the user's own
//! libraries, each a grammar and the queries written for it.

use std::fs;
use std::path::Path;
use std::sync::{OnceLock, PoisonError, RwLock};

use tree_sitter::Query;

/// The face a capture of a highlight query is drawn in, by the start of its name; the
/// first that fits counts, so `function.method.call` falls back to `function`.
/// Captures with other names have no face and are plain text: `variable` and the
/// `embedded`, `nested` and `none` of some queries, by design.
const FACES: &[(&str, &str)] = &[
    // Tags within comments, which the comment grammar finds.
    ("comment.todo", "info"),
    ("comment.note", "success"),
    ("comment.warning", "warning"),
    ("comment.error", "error"),
    ("comment", "comment"),
    // Lines a diff adds and takes away, which also have the name of a string or a
    // keyword.
    ("diff.plus", "diff-added"),
    ("diff.minus", "diff-removed"),
    ("string", "string"),
    ("character", "string"),
    ("text.literal", "string"),
    ("number", "number"),
    ("boolean", "number"),
    ("float", "number"),
    ("constant.builtin", "number"),
    // The design draws constants as numbers.
    ("constant", "number"),
    ("escape", "string"),
    ("keyword", "keyword"),
    ("preproc", "keyword"),
    ("include", "keyword"),
    ("conditional", "keyword"),
    ("repeat", "keyword"),
    ("tag", "keyword"),
    ("title", "keyword"),
    ("text.title", "keyword"),
    ("markup.heading", "keyword"),
    ("attribute", "keyword"),
    ("label", "keyword"),
    ("lifetime", "keyword"),
    // `self` and `this`.
    ("variable.special", "keyword"),
    ("variable.builtin", "keyword"),
    ("function", "function"),
    ("method", "function"),
    ("type", "type"),
    ("constructor", "type"),
    ("module", "type"),
    ("namespace", "type"),
    ("concept", "type"),
    ("selector", "type"),
    // The design has no colours of their own for these: they borrow two of its
    // colours, for the owner to confirm (docs/design/design-scheme.md).
    ("variable.parameter", "warning"),
    ("property", "error"),
    // The design draws operators muted; punctuation goes with them.
    ("operator", "muted"),
    ("punctuation", "muted"),
    ("link_uri", "link"),
    ("link_text", "link"),
    ("text.uri", "link"),
    ("text.reference", "link"),
    ("markup.link.url", "link"),
];

fn face(capture: &str) -> Option<&'static str> {
    let fits = |name: &str| {
        let rest = capture.strip_prefix(name);
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    FACES
        .iter()
        .find(|(name, _)| fits(name))
        .map(|&(_, face)| face)
}

/// A highlight query, and the face of each of its captures.
pub(crate) struct Highlights {
    pub(crate) query: Query,
    /// The face of each capture, if its name has one of its own.
    pub(crate) faces: Vec<Option<&'static str>>,
}

pub struct Language {
    name: &'static str,
    grammar: tree_sitter::Language,
    highlights: Result<Highlights, String>,
    highlight_source: &'static str,
    symbols: &'static str,
    textobjects: &'static str,
    indents: &'static str,
    /// That query, once a line has been indented by it.
    indenting: OnceLock<Result<Query, String>>,
    injections: &'static str,
    /// That query, once a text has been parsed with it.
    injecting: OnceLock<Result<Query, String>>,
    /// The language of the text within lines of this one.
    within: Option<&'static str>,
    /// Whether, of two highlight patterns for one part, the earlier counts, as in
    /// Helix's queries, and not the later.
    first_wins: bool,
}

impl std::fmt::Debug for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Language({})", self.name)
    }
}

/// The languages loaded while running, which are never forgotten, as trees and jobs
/// may still use them.
static LOADED: RwLock<Vec<&'static Language>> = RwLock::new(Vec::new());

impl Language {
    pub(crate) fn first_wins(&self) -> bool {
        self.first_wins
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    /// What is wrong with the queries, if anything is.
    pub fn problem(&self) -> Option<&str> {
        self.highlights.as_ref().err().map(String::as_str)
    }

    /// The query for the symbols of a text, or nothing if there is none.
    pub fn symbol_query(&self) -> &'static str {
        self.symbols
    }

    /// The query for the parts of a text such as functions and comments, or nothing
    /// if there is none.
    pub fn object_query(&self) -> &'static str {
        self.textobjects
    }

    /// The query for indentation, or nothing if there is none.
    pub fn indent_query(&self) -> &'static str {
        self.indents
    }

    /// The query for the parts of a text in another language, or nothing if there is
    /// none.
    pub fn injection_query(&self) -> &'static str {
        self.injections
    }

    /// That query compiled, if there is one.
    pub(crate) fn injecting(&self) -> Option<&Query> {
        if self.injections.is_empty() {
            return None;
        }
        let compile =
            || Query::new(&self.grammar, self.injections).map_err(|error| error.to_string());
        self.injecting.get_or_init(compile).as_ref().ok()
    }

    pub(crate) fn indenting(&self) -> Result<&Query, String> {
        let compile = || Query::new(&self.grammar, self.indents).map_err(|error| error.to_string());
        self.indenting
            .get_or_init(compile)
            .as_ref()
            .map_err(Clone::clone)
    }

    /// The query for faces.
    pub(crate) fn highlight_query(&self) -> &'static str {
        self.highlight_source
    }

    pub(crate) fn grammar(&self) -> &tree_sitter::Language {
        &self.grammar
    }

    pub(crate) fn highlights(&self) -> Option<&Highlights> {
        self.highlights.as_ref().ok()
    }

    pub(crate) fn within(&self) -> Option<&'static Language> {
        language(self.within?)
    }
}

struct Built {
    name: &'static str,
    grammar: fn() -> tree_sitter::Language,
    highlights: &'static str,
    within: Option<&'static str>,
    symbols: &'static str,
    textobjects: &'static str,
    indents: &'static str,
    injections: &'static str,
    made: OnceLock<Language>,
}

macro_rules! built {
    ($name:literal, $grammar:expr, $highlights:expr) => {
        built!($name, $grammar, $highlights, None)
    };
    ($name:literal, $grammar:expr, $highlights:expr, $within:expr) => {
        Built {
            name: $name,
            grammar: || $grammar.into(),
            highlights: $highlights,
            within: $within,
            symbols: "",
            textobjects: "",
            indents: "",
            injections: "",
            made: OnceLock::new(),
        }
    };
}

macro_rules! highlights {
    ($directory:literal) => {
        include_str!(concat!("../queries/", $directory, "/highlights.scm"))
    };
}

impl Built {
    const fn symbols(mut self, query: &'static str) -> Self {
        self.symbols = query;
        self
    }

    const fn indents(mut self, query: &'static str) -> Self {
        self.indents = query;
        self
    }

    const fn injections(mut self, query: &'static str) -> Self {
        self.injections = query;
        self
    }

    const fn objects(mut self, query: &'static str) -> Self {
        self.textobjects = query;
        self
    }
}

macro_rules! objects {
    ($directory:literal) => {
        include_str!(concat!("../queries/", $directory, "/textobjects.scm"))
    };
}

macro_rules! indents {
    ($directory:literal) => {
        include_str!(concat!("../queries/", $directory, "/indents.scm"))
    };
}

macro_rules! injections {
    ($directory:literal) => {
        include_str!(concat!("../queries/", $directory, "/injections.scm"))
    };
}

macro_rules! symbols {
    ($directory:literal) => {
        include_str!(concat!("../queries/", $directory, "/outline.scm"))
    };
}

/// In the order of their names.
static BUILT: [Built; 27] = [
    built!("bash", tree_sitter_bash::LANGUAGE, highlights!("bash"))
        .injections(injections!("bash"))
        .indents(indents!("bash"))
        .objects(objects!("bash")),
    built!("c", tree_sitter_c::LANGUAGE, highlights!("c"))
        .injections(injections!("c"))
        .indents(indents!("c"))
        .objects(objects!("c"))
        .symbols(symbols!("c")),
    built!(
        "comment",
        tree_sitter_comment::LANGUAGE,
        highlights!("comment")
    ),
    built!("cpp", tree_sitter_cpp::LANGUAGE, highlights!("cpp"))
        .injections(injections!("cpp"))
        .indents(indents!("cpp"))
        .objects(objects!("cpp"))
        .symbols(symbols!("cpp")),
    built!("css", tree_sitter_css::LANGUAGE, highlights!("css"))
        .injections(injections!("css"))
        .indents(indents!("css"))
        .objects(objects!("css"))
        .symbols(symbols!("css")),
    built!(
        "dart",
        tree_sitter_dart::LANGUAGE,
        tree_sitter_dart::HIGHLIGHTS_QUERY
    )
    .indents(indents!("dart"))
    .objects(objects!("dart"))
    .symbols(symbols!("dart")),
    built!("diff", tree_sitter_diff::LANGUAGE, highlights!("diff")).injections(injections!("diff")),
    built!("env", tree_sitter_bash::LANGUAGE, highlights!("env")).injections(injections!("env")),
    built!(
        "gitcommit",
        tree_sitter_gitcommit::LANGUAGE,
        highlights!("gitcommit")
    )
    .injections(injections!("gitcommit")),
    built!("go", tree_sitter_go::LANGUAGE, highlights!("go"))
        .injections(injections!("go"))
        .indents(indents!("go"))
        .objects(objects!("go"))
        .symbols(symbols!("go")),
    built!("gomod", tree_sitter_go_mod::LANGUAGE, highlights!("gomod"))
        .injections(injections!("gomod")),
    built!(
        "gowork",
        tree_sitter_gowork::LANGUAGE,
        highlights!("gowork")
    )
    .injections(injections!("gowork")),
    built!(
        "javascript",
        tree_sitter_typescript::LANGUAGE_TSX,
        highlights!("javascript")
    )
    .injections(injections!("javascript"))
    .indents(indents!("javascript"))
    .objects(objects!("javascript"))
    .symbols(symbols!("javascript")),
    built!("jsdoc", tree_sitter_jsdoc::LANGUAGE, highlights!("jsdoc")),
    built!("json", tree_sitter_json::LANGUAGE, highlights!("json"))
        .indents(indents!("json"))
        .objects(objects!("json"))
        .symbols(symbols!("json")),
    built!("jsonc", tree_sitter_json::LANGUAGE, highlights!("jsonc"))
        .injections(injections!("jsonc"))
        .indents(indents!("jsonc"))
        .objects(objects!("jsonc"))
        .symbols(symbols!("jsonc")),
    built!(
        "markdown",
        tree_sitter_md::LANGUAGE,
        highlights!("markdown"),
        Some("markdown-inline")
    )
    .injections(injections!("markdown"))
    .objects(objects!("markdown"))
    .symbols(symbols!("markdown")),
    built!(
        "markdown-inline",
        tree_sitter_md::INLINE_LANGUAGE,
        highlights!("markdown-inline")
    )
    .injections(injections!("markdown-inline")),
    built!(
        "python",
        tree_sitter_python::LANGUAGE,
        highlights!("python")
    )
    .injections(injections!("python"))
    .indents(indents!("python"))
    .objects(objects!("python"))
    .symbols(symbols!("python")),
    built!("regex", tree_sitter_regex::LANGUAGE, highlights!("regex")),
    built!("rust", tree_sitter_rust::LANGUAGE, highlights!("rust"))
        .injections(injections!("rust"))
        .indents(indents!("rust"))
        .objects(objects!("rust"))
        .symbols(symbols!("rust")),
    built!(
        "scheme",
        tree_sitter_scheme::LANGUAGE,
        tree_sitter_scheme::HIGHLIGHTS_QUERY
    )
    .objects(objects!("scheme"))
    .symbols(symbols!("scheme")),
    built!("toml", tree_sitter_toml_ng::LANGUAGE, highlights!("toml")).symbols(symbols!("toml")),
    built!(
        "tsx",
        tree_sitter_typescript::LANGUAGE_TSX,
        highlights!("tsx")
    )
    .injections(injections!("tsx"))
    .indents(indents!("tsx"))
    .objects(objects!("tsx"))
    .symbols(symbols!("tsx")),
    built!(
        "typescript",
        tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
        highlights!("typescript")
    )
    .injections(injections!("typescript"))
    .indents(indents!("typescript"))
    .objects(objects!("typescript"))
    .symbols(symbols!("typescript")),
    built!("vue", tree_sitter_vue::LANGUAGE, highlights!("vue")).injections(injections!("vue")),
    built!("yaml", tree_sitter_yaml::LANGUAGE, highlights!("yaml"))
        .injections(injections!("yaml"))
        .objects(objects!("yaml"))
        .symbols(symbols!("yaml")),
];

fn compile(grammar: &tree_sitter::Language, source: &str) -> Result<Highlights, String> {
    let query = Query::new(grammar, source).map_err(|error| error.to_string())?;
    let faces = query.capture_names().iter().map(|name| face(name));
    Ok(Highlights {
        faces: faces.collect(),
        query,
    })
}

/// Whether the grammar of this name is compiled into Vyne, rather than loaded.
pub fn built_in(name: &str) -> bool {
    BUILT.iter().any(|built| built.name == name)
}

/// The names of the languages there are.
pub fn names() -> Vec<&'static str> {
    let loaded = LOADED.read().unwrap_or_else(PoisonError::into_inner);
    let built = BUILT.iter().map(|built| built.name);
    let mut names: Vec<_> = built.chain(loaded.iter().map(|one| one.name)).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// Loads a grammar from a compiled library, with the queries in a directory:
/// `highlights.scm`, and `outline.scm`, `textobjects.scm` and `indents.scm` if there
/// are those. It
/// takes the place of any language of its name, for as long as the program runs. The
/// library's function is `tree_sitter_` and the name, unless another is given.
pub fn load(
    name: &str,
    library: &Path,
    symbol: Option<&str>,
    queries: &Path,
) -> Result<(), String> {
    let own = format!("tree_sitter_{}", name.replace('-', "_"));
    let function = vyne_grammar_loader::open(library, symbol.unwrap_or(&own))?;
    let grammar = tree_sitter::Language::from(function);
    let versions = tree_sitter::MIN_COMPATIBLE_LANGUAGE_VERSION..=tree_sitter::LANGUAGE_VERSION;
    let version = grammar.abi_version();
    if !versions.contains(&version) {
        return Err(format!(
            "the grammar was made for version {version} of Tree-sitter's parsers; Vyne reads {} to {}",
            versions.start(),
            versions.end()
        ));
    }
    // A catalogued grammar has Helix's queries, not those of its source, if Helix
    // has highlights for it.
    let catalogued = crate::catalogue::find(name);
    let catalogued = catalogued.filter(|entry| entry.query("highlights.scm").is_some());
    let first_wins = catalogued.is_some();
    let read = |file: &str| match catalogued {
        Some(entry) => Ok(entry.query(file).map(str::to_owned)),
        None => match fs::read_to_string(queries.join(file)) {
            Ok(found) => Ok(Some(found)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!("{file}: {error}")),
        },
    };
    let source = read("highlights.scm")?;
    let source = source.ok_or_else(|| format!("no highlights.scm in {}", queries.display()))?;
    let highlights =
        compile(&grammar, &source).map_err(|error| format!("highlights.scm: {error}"))?;
    let kept =
        |found: Option<String>| -> &'static str { found.map_or("", |text| String::leak(text)) };
    let language = Language {
        name: String::leak(name.to_owned()),
        symbols: kept(read("outline.scm")?),
        textobjects: kept(read("textobjects.scm")?),
        indents: kept(read("indents.scm")?),
        indenting: OnceLock::new(),
        injections: kept(read("injections.scm")?),
        injecting: OnceLock::new(),
        grammar,
        highlights: Ok(highlights),
        highlight_source: String::leak(source),
        within: None,
        first_wins,
    };
    let mut loaded = LOADED.write().unwrap_or_else(PoisonError::into_inner);
    loaded.push(Box::leak(Box::new(language)));
    Ok(())
}

/// The language of a name, whose queries are read the first time it is asked for.
pub fn language(name: &str) -> Option<&'static Language> {
    let loaded = LOADED.read().unwrap_or_else(PoisonError::into_inner);
    // The latest loaded counts, before the one built in.
    if let Some(found) = loaded.iter().rev().find(|one| one.name == name) {
        return Some(found);
    }
    let built = BUILT.iter().find(|built| built.name == name)?;
    Some(built.made.get_or_init(|| {
        let grammar = (built.grammar)();
        let highlights = compile(&grammar, built.highlights);
        Language {
            name: built.name,
            grammar,
            highlights,
            highlight_source: built.highlights,
            symbols: built.symbols,
            textobjects: built.textobjects,
            indents: built.indents,
            indenting: OnceLock::new(),
            injections: built.injections,
            injecting: OnceLock::new(),
            within: built.within,
            first_wins: false,
        }
    }))
}

/// Which of a language's queries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Which parts of a text have which face.
    Highlights,
    /// Which parts are listed as symbols.
    Symbols,
    /// Which parts are moved over and selected, such as functions.
    Objects,
    /// Which parts have their later lines further in.
    Indents,
}

/// Adds patterns to one of a language's queries, for as long as the program runs.
/// Later patterns of a highlight query count before earlier ones. Adding what the
/// query already holds changes nothing.
pub fn add_query(name: &str, kind: Kind, added: &str) -> Result<(), String> {
    let old = language(name).ok_or_else(|| format!("there is no grammar named {name}"))?;
    let held = match kind {
        Kind::Highlights => old.highlight_source,
        Kind::Symbols => old.symbols,
        Kind::Objects => old.textobjects,
        Kind::Indents => old.indents,
    };
    if held.contains(added) {
        return Ok(());
    }
    // Alone first, so that what is wrong is said of the lines given.
    Query::new(&old.grammar, added).map_err(|error| error.to_string())?;
    // What is added counts before what is there.
    let both = match kind == Kind::Highlights && old.first_wins {
        true => format!("{added}\n{held}\n"),
        false => format!("{held}\n{added}\n"),
    };
    let both: &'static str = String::leak(both);
    let mut new = Language {
        name: old.name,
        grammar: old.grammar.clone(),
        highlights: compile(&old.grammar, old.highlight_source),
        highlight_source: old.highlight_source,
        symbols: old.symbols,
        textobjects: old.textobjects,
        indents: old.indents,
        indenting: OnceLock::new(),
        injections: old.injections,
        injecting: OnceLock::new(),
        within: old.within,
        first_wins: old.first_wins,
    };
    match kind {
        Kind::Highlights => {
            new.highlights = Ok(compile(&old.grammar, both)?);
            new.highlight_source = both;
        }
        Kind::Symbols => new.symbols = both,
        Kind::Objects => new.textobjects = both,
        Kind::Indents => new.indents = both,
    }
    let mut loaded = LOADED.write().unwrap_or_else(PoisonError::into_inner);
    loaded.push(Box::leak(Box::new(new)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_capture_has_the_face_of_the_longest_start_of_its_name_there_is() {
        let cases = [
            ("function", Some("function")),
            ("function.call", Some("function")),
            ("function.method.call", Some("function")),
            ("function.builtin", Some("function")),
            ("method", Some("function")),
            ("type.builtin", Some("type")),
            ("constructor", Some("type")),
            ("module", Some("type")),
            ("constant", Some("number")),
            ("constant.builtin", Some("number")),
            ("comment.todo", Some("info")),
            ("comment.doc", Some("comment")),
            ("attribute", Some("keyword")),
            ("label", Some("keyword")),
            ("variable.special", Some("keyword")),
            ("variable.parameter", Some("warning")),
            ("property", Some("error")),
            ("operator", Some("muted")),
            ("punctuation.bracket", Some("muted")),
            // Only a whole part of the name counts.
            ("types", None),
            ("functional", None),
            // Plain text, by design.
            ("variable", None),
            ("variable.member", None),
        ];
        for (capture, wanted) in cases {
            assert_eq!(face(capture), wanted, "{capture}");
        }
    }

    #[test]
    fn every_capture_of_the_built_in_queries_has_a_face_or_is_plain_on_purpose() {
        // What is left as text: variables, text within text, and what only marks.
        let plain = [
            "variable",
            "variable.other.member",
            "variable.jsdoc",
            "embedded",
            "nested",
            "none",
            "text",
            "text.jsx",
            "emphasis",
            "strikethrough",
            "diff.delta",
        ];
        let is_plain = |capture: &str| {
            plain.iter().any(|name| {
                let rest = capture.strip_prefix(name);
                rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
            })
        };
        for built in &BUILT {
            let name = built.name;
            // As shipped: other tests add queries of their own.
            let query = Query::new(&(built.grammar)(), built.highlights).unwrap();
            for capture in query.capture_names() {
                let marker = capture.starts_with('_') || matches!(*capture, "spell" | "nospell");
                assert!(
                    marker || face(capture).is_some() || is_plain(capture),
                    "{name}: @{capture} has no face"
                );
            }
        }
    }
}
