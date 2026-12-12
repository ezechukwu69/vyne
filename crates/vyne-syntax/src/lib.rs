//! Syntax trees: the grammars built into Vyne, parsing that can be done beside
//! typing, and what the trees say of the text. Nothing of Tree-sitter's shows
//! outside. See `docs/features/syntax.md`.

mod catalogue;
mod indent;
mod languages;
mod symbols;

use std::ops::{ControlFlow, Range};

use streaming_iterator::StreamingIterator;
use tree_sitter::{InputEdit, Node, ParseOptions, Parser, Point, QueryCursor};

pub use catalogue::{catalogue, catalogued};
pub use indent::{Indent, Line};
pub use languages::{Kind, Language, add_query, built_in, language, load, names};
pub use symbols::Symbol;
/// Fetching and compiling grammars to [`load`].
pub use vyne_grammar_loader::{Installed, Source, install, installed, watch_builds};

/// The grammar of what is within comments.
const COMMENTS: &str = "comment";

/// The most captures looked at for the highlights of one stretch of text, so that
/// text made to match everywhere cannot hold up a view.
const CAPTURES: usize = 20_000;

/// A place in a text: its line counted from zero, and the bytes into it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub line: usize,
    pub column: usize,
}

impl From<Place> for Point {
    fn from(place: Place) -> Self {
        Point::new(place.line, place.column)
    }
}

/// A change to a text: the bytes from `start` to `old_end` of it are now those from
/// `start` to `new_end`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub old_end: usize,
    pub new_end: usize,
    pub start_place: Place,
    pub old_end_place: Place,
    pub new_end_place: Place,
}

/// A stretch of a text and what syntax says it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Highlight {
    pub range: Range<usize>,
    /// The name the query gives it, such as `function.method`.
    pub capture: &'static str,
    /// The face of Vyne's own that names beginning so are drawn in, if there is one.
    pub face: Option<&'static str>,
}

/// A node of a tree, for what draws a text by its structure.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub kind: String,
    pub range: Range<usize>,
    /// Whether it is of the tree of the text within lines of Markdown.
    pub inline: bool,
}

/// The syntax of a text, as it was parsed and then edited.
#[derive(Clone)]
pub struct Tree {
    language: &'static Language,
    main: tree_sitter::Tree,
    /// The text within lines of Markdown, which a grammar of its own parses.
    within: Option<tree_sitter::Tree>,
    /// The text of the comments, which are parsed for the tags within them.
    comments: Option<tree_sitter::Tree>,
    /// The parts in other languages that the language's injection query finds, each
    /// language's parts parsed as one.
    injected: Vec<(&'static Language, tree_sitter::Tree)>,
}

impl std::fmt::Debug for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let root = self.main.root_node();
        write!(
            f,
            "Tree({}, {} bytes)",
            self.language.name(),
            root.end_byte()
        )
    }
}

/// Parses with one grammar. `read` gives the text from a byte on, as much of it as
/// is to hand, and nothing past its end.
fn parse_with<'a>(
    grammar: &tree_sitter::Language,
    read: &impl Fn(usize) -> &'a [u8],
    old: Option<&tree_sitter::Tree>,
    ranges: &[tree_sitter::Range],
    cancelled: &impl Fn() -> bool,
) -> Option<tree_sitter::Tree> {
    let mut parser = Parser::new();
    parser.set_language(grammar).ok()?;
    parser.set_included_ranges(ranges).ok()?;
    let mut stop = |_: &tree_sitter::ParseState| match cancelled() {
        true => ControlFlow::Break(()),
        false => ControlFlow::Continue(()),
    };
    let options = ParseOptions::new().progress_callback(&mut stop);
    parser.parse_with_options(&mut |byte, _| read(byte), old, Some(options))
}

/// The bytes of a stretch of a text that `read` gives in pieces.
fn bytes_of<'a>(read: &impl Fn(usize) -> &'a [u8], range: Range<usize>) -> Vec<u8> {
    let mut found = Vec::with_capacity(range.len());
    while found.len() < range.len() {
        let piece = read(range.start + found.len());
        if piece.is_empty() {
            break;
        }
        let wanted = (range.len() - found.len()).min(piece.len());
        found.extend_from_slice(&piece[..wanted]);
    }
    found
}

/// The language an injection names, by its name or one that people write for it, as
/// after the backticks that open code in Markdown.
fn named(name: &str) -> Option<&'static Language> {
    let name = name.trim().to_ascii_lowercase();
    let name = match name.as_str() {
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "ts" | "mts" | "cts" => "typescript",
        "c++" | "cc" | "cxx" | "hpp" => "cpp",
        "sh" | "shell" | "zsh" => "bash",
        "py" | "python3" => "python",
        "rs" => "rust",
        "yml" => "yaml",
        "golang" => "go",
        "scm" => "scheme",
        "md" => "markdown",
        "patch" => "diff",
        other => other,
    };
    languages::language(name)
}

/// Where the injection query of a tree's language finds text in other languages,
/// by language, in order and apart.
fn injections<'a>(
    language: &'static Language,
    main: &tree_sitter::Tree,
    read: &impl Fn(usize) -> &'a [u8],
) -> Vec<(&'static Language, Vec<tree_sitter::Range>)> {
    let Some(query) = language.injecting() else {
        return Vec::new();
    };
    let names = query.capture_names();
    let mut cursor = QueryCursor::new();
    cursor.set_match_limit(256);
    let provider = |node: Node<'_>| std::iter::once(bytes_of(read, node.byte_range()));
    let mut matches = cursor.matches(query, main.root_node(), provider);
    let mut found: Vec<(&'static Language, Vec<tree_sitter::Range>)> = Vec::new();
    // shortcut: at most this many parts, so that text made to match everywhere cannot
    // hold up parsing; raise it if long files lose the faces of their later parts.
    let mut left = 2_000;
    while let Some(matched) = matches.next() {
        // A predicate that only another editor knows is taken not to hold.
        if !query.general_predicates(matched.pattern_index).is_empty() {
            continue;
        }
        let set = query.property_settings(matched.pattern_index).iter();
        let said = set
            .filter(|setting| matches!(&*setting.key, "injection.language" | "language"))
            .find_map(|setting| setting.value.as_deref().map(str::to_owned));
        let mut inner = said;
        let mut parts = Vec::new();
        for capture in matched.captures() {
            match names[capture.index as usize] {
                "injection.language" | "language" => {
                    let text = bytes_of(read, capture.node.byte_range());
                    inner = Some(String::from_utf8_lossy(&text).into_owned());
                }
                "injection.content" | "content" => parts.push(capture.node.range()),
                _ => {}
            }
        }
        let Some(inner) = inner.as_deref().and_then(named) else {
            continue;
        };
        // Comments and the text within lines have passes of their own, and a language
        // within itself is left as the main tree reads it.
        let own = [
            Some(language),
            language.within(),
            languages::language(COMMENTS),
        ];
        if own.iter().flatten().any(|one| std::ptr::eq(*one, inner)) {
            continue;
        }
        let at = match found.iter().position(|(one, _)| std::ptr::eq(*one, inner)) {
            Some(at) => at,
            None => {
                found.push((inner, Vec::new()));
                found.len() - 1
            }
        };
        found[at].1.extend(
            parts
                .into_iter()
                .filter(|part| part.start_byte < part.end_byte),
        );
        left -= 1;
        if left == 0 {
            break;
        }
    }
    // A parser takes its parts in order, none over another.
    for (_, parts) in &mut found {
        parts.sort_by_key(|part| (part.start_byte, std::cmp::Reverse(part.end_byte)));
        let mut end = 0;
        parts.retain(|part| {
            let apart = part.start_byte >= end;
            end = end.max(part.end_byte);
            apart
        });
    }
    found.retain(|(_, parts)| !parts.is_empty());
    found
}

/// The places of the outermost nodes of the kinds wanted.
fn places(root: Node<'_>, wanted: impl Fn(&str) -> bool) -> Vec<tree_sitter::Range> {
    let mut found: Vec<tree_sitter::Range> = Vec::new();
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        let holds = node.is_named() && wanted(node.kind()) && node.start_byte() < node.end_byte();
        if holds {
            found.push(node.range());
        }
        if !holds && cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return found;
            }
        }
    }
}

/// Every named node of a tree before its children, and the `|` of tables.
fn collect(root: Node<'_>, inline: bool, found: &mut Vec<Part>) {
    let mut cursor = root.walk();
    loop {
        let node = cursor.node();
        if node.is_named() || node.kind() == "|" {
            let range = node.byte_range();
            found.push(Part {
                kind: node.kind().to_owned(),
                range,
                inline,
            });
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return;
            }
        }
    }
}

impl Tree {
    /// The nodes of the tree of a text, and of the tree within its lines if it has
    /// one, each tree's before its children: for drawing Markdown by its structure.
    pub fn parts(&self) -> Vec<Part> {
        let mut found = Vec::new();
        collect(self.main.root_node(), false, &mut found);
        if let Some(inner) = &self.within {
            collect(inner.root_node(), true, &mut found);
        }
        found
    }

    /// Parses a text, or parses it again where it differs from an earlier tree that
    /// has been told of the changes. Nothing if it was cancelled.
    pub fn parse<'a>(
        language: &'static Language,
        read: impl Fn(usize) -> &'a [u8],
        old: Option<&Tree>,
        cancelled: impl Fn() -> bool,
    ) -> Option<Self> {
        let old = old.filter(|old| std::ptr::eq(old.language, language));
        let main = old.map(|old| &old.main);
        let main = parse_with(language.grammar(), &read, main, &[], &cancelled)?;
        // The texts within lines of Markdown and within comments are found here, each
        // kind as one; the rest that is in other languages, by the language's injection
        // query. All are looked for through the whole tree after every parse.
        let inside = |inner: &'static Language,
                      ranges: Vec<tree_sitter::Range>,
                      earlier: Option<&tree_sitter::Tree>| {
            if ranges.is_empty() {
                return Some(None);
            }
            let tree = parse_with(inner.grammar(), &read, earlier, &ranges, &cancelled)?;
            Some(Some(tree))
        };
        let within = match language.within() {
            Some(inner) => {
                let holds = |kind: &str| matches!(kind, "inline" | "pipe_table_cell");
                let ranges = places(main.root_node(), holds);
                inside(inner, ranges, old.and_then(|old| old.within.as_ref()))?
            }
            None => None,
        };
        let tags = languages::language(COMMENTS).filter(|tags| tags.name() != language.name());
        let comments = match tags {
            Some(tags) => {
                let mut ranges = places(main.root_node(), |kind| kind.contains("comment"));
                // Each with the end of its line, or the last word of one and the
                // start of the next are read as one.
                for range in &mut ranges {
                    let mut at = range.end_byte;
                    at += usize::from(read(at).first() == Some(&b'\r'));
                    if read(at).first() == Some(&b'\n') {
                        range.end_byte = at + 1;
                        range.end_point = tree_sitter::Point::new(range.end_point.row + 1, 0);
                    }
                }
                inside(tags, ranges, old.and_then(|old| old.comments.as_ref()))?
            }
            None => None,
        };
        // shortcut: one level only, and each language's parts are parsed as one text,
        // so two blocks of code in one language read as one; parse each apart if that
        // gives wrong faces.
        let mut injected = Vec::new();
        for (inner, parts) in injections(language, &main, &read) {
            let earlier = old.and_then(|old| {
                let same = old
                    .injected
                    .iter()
                    .find(|(one, _)| std::ptr::eq(*one, inner));
                same.map(|(_, tree)| tree)
            });
            let tree = parse_with(inner.grammar(), &read, earlier, &parts, &cancelled);
            match tree {
                Some(tree) => injected.push((inner, tree)),
                // An injection that cannot be parsed leaves the rest as it is.
                None if cancelled() => return None,
                None => {}
            }
        }
        Some(Self {
            language,
            main,
            within,
            comments,
            injected,
        })
    }

    /// This tree brought up to its text, if it has only been moved along to it and
    /// parsing it again is not cancelled first. What is within it is left as it was.
    pub fn caught_up<'a>(
        &self,
        read: impl Fn(usize) -> &'a [u8],
        cancelled: impl Fn() -> bool,
    ) -> Option<Self> {
        if !self.main.root_node().has_changes() {
            return None;
        }
        let grammar = self.language.grammar();
        let main = parse_with(grammar, &read, Some(&self.main), &[], &cancelled)?;
        Some(Self {
            main,
            ..self.clone()
        })
    }

    pub fn language(&self) -> &'static Language {
        self.language
    }

    /// Moves what the tree says along with a change to its text, until it is parsed
    /// again.
    pub fn edit(&mut self, edit: &Edit) {
        let edit = InputEdit {
            start_byte: edit.start,
            old_end_byte: edit.old_end,
            new_end_byte: edit.new_end,
            start_position: edit.start_place.into(),
            old_end_position: edit.old_end_place.into(),
            new_end_position: edit.new_end_place.into(),
        };
        self.main.edit(&edit);
        for inner in [&mut self.within, &mut self.comments].into_iter().flatten() {
            inner.edit(&edit);
        }
        for (_, inner) in &mut self.injected {
            inner.edit(&edit);
        }
    }

    /// The faces of a stretch of the text, in the order they are drawn, so that a
    /// later one is over an earlier one. `text` gives the bytes of a range.
    pub fn highlights(
        &self,
        range: Range<usize>,
        text: impl Fn(Range<usize>) -> String,
    ) -> Vec<Highlight> {
        let mut found = Vec::new();
        captured(self.language, &self.main, range.clone(), &text, &mut found);
        if let (Some(inner), Some(tree)) = (self.language.within(), &self.within) {
            captured(inner, tree, range.clone(), &text, &mut found);
        }
        for (inner, tree) in &self.injected {
            captured(inner, tree, range.clone(), &text, &mut found);
        }
        // Over the comment's own face.
        if let (Some(tags), Some(tree)) = (languages::language(COMMENTS), &self.comments) {
            captured(tags, tree, range, &text, &mut found);
        }
        found
    }

    /// The rows, counted from zero and outermost first, of the lines that open the
    /// functions, types and blocks that hold `offset`, where those start on a row
    /// before `row`, the offset's own. Parts that are only an expression, or a list of
    /// arguments or parameters, are not counted.
    pub fn opening_rows(&self, offset: usize, row: usize) -> Vec<usize> {
        let root = self.main.root_node();
        let mut rows: Vec<usize> = Vec::new();
        let mut node = root.named_descendant_for_byte_range(offset, offset);
        while let Some(here) = node {
            let kind = here.kind();
            let minor = [
                "expression",
                "argument",
                "arguments",
                "parameters",
                "literal",
            ];
            let start = here.start_position().row;
            let counts = here.parent().is_some() && start < row;
            if counts && !minor.iter().any(|ending| kind.ends_with(ending)) {
                rows.push(start);
            }
            node = here.parent();
        }
        // Inner parts came first; one row may open several parts.
        rows.reverse();
        rows.dedup();
        rows
    }

    /// The range of the smallest part of the syntax that holds a range and more,
    /// if there is one.
    pub fn enclosing(&self, range: Range<usize>) -> Option<Range<usize>> {
        let root = self.main.root_node();
        let mut node = root.named_descendant_for_byte_range(range.start, range.end)?;
        loop {
            let here = node.byte_range();
            let holds = here.start <= range.start && here.end >= range.end;
            if holds && here.len() > range.len() {
                return Some(here);
            }
            node = node.parent()?;
        }
    }
}

/// Adds what a language's highlight query finds in a stretch of a tree.
fn captured(
    language: &'static Language,
    tree: &tree_sitter::Tree,
    range: Range<usize>,
    text: &impl Fn(Range<usize>) -> String,
    found: &mut Vec<Highlight>,
) {
    let Some(query) = language.highlights() else {
        return;
    };
    let names = query.query.capture_names();
    let mut cursor = QueryCursor::new();
    cursor.set_byte_range(range);
    cursor.set_match_limit(256);
    let provider = |node: Node<'_>| std::iter::once(text(node.byte_range()).into_bytes());
    let mut captures = cursor.captures(&query.query, tree.root_node(), provider);
    // Each capture's range, which pattern it is of, and which capture.
    let mut seen = Vec::new();
    while let Some((matched, index)) = captures.next() {
        // A predicate that only another editor knows is taken not to hold.
        if !query
            .query
            .general_predicates(matched.pattern_index)
            .is_empty()
        {
            continue;
        }
        let capture = matched.captures()[*index];
        let at = capture.index as usize;
        // Some are only for the query itself, or to say where spelling is checked.
        if names[at].starts_with('_') || matches!(names[at], "spell" | "nospell") {
            continue;
        }
        seen.push((capture.node.byte_range(), matched.pattern_index, at));
        if seen.len() >= CAPTURES {
            break;
        }
    }
    // A grammar parsing parts of a text reads them as one, so what it finds is cut
    // off where the part it starts in ends.
    let parts = tree.included_ranges();
    for (range, ..) in &mut seen {
        let part = parts.partition_point(|part| part.end_byte <= range.start);
        if let Some(part) = parts.get(part) {
            range.end = range.end.min(part.end_byte);
        }
    }
    // Outer parts under inner ones, and of two patterns for one part the later (the
    // earlier in Helix's queries), even if it gives it no face.
    let first_wins = language.first_wins();
    seen.sort_by_key(|(range, pattern, _)| {
        let rank = if first_wins {
            usize::MAX - *pattern
        } else {
            *pattern
        };
        (range.start, std::cmp::Reverse(range.end), rank)
    });
    let mut seen = seen.into_iter().peekable();
    while let Some((range, _, at)) = seen.next() {
        if seen.peek().is_some_and(|(next, ..)| *next == range) {
            continue;
        }
        if !range.is_empty() {
            found.push(Highlight {
                range,
                capture: names[at],
                face: query.faces[at],
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(name: &str, text: &str) -> Tree {
        let language = language(name).unwrap();
        let read = |byte: usize| text.as_bytes().get(byte..).unwrap_or_default();
        Tree::parse(language, read, None, || false).unwrap()
    }

    fn faces<'a>(tree: &Tree, text: &'a str) -> Vec<(&'a str, &'static str)> {
        let all = tree.highlights(0..text.len(), |range| text[range].to_owned());
        all.into_iter()
            .filter_map(|found| Some((&text[found.range], found.face?)))
            .collect()
    }

    #[test]
    fn markdown_parts_come_from_both_trees_each_before_its_children() {
        let text = "# H\n\na **b**\n";
        let parts = parse("markdown", text).parts();
        let found: Vec<(bool, &str, &str)> = parts
            .iter()
            .map(|part| (part.inline, part.kind.as_str(), &text[part.range.clone()]))
            .collect();
        assert!(found.contains(&(false, "atx_h1_marker", "#")));
        assert!(found.contains(&(true, "strong_emphasis", "**b**")));
        let delimiters = found.iter().filter(|part| part.1 == "emphasis_delimiter");
        assert_eq!(delimiters.count(), 4);
        let outer = found.iter().position(|part| part.1 == "strong_emphasis");
        let inner = found.iter().position(|part| part.1 == "emphasis_delimiter");
        assert!(outer < inner);
    }

    #[test]
    fn every_language_loads_with_the_queries_written_for_it() {
        for name in names() {
            let language = language(name).unwrap();
            assert_eq!(language.problem(), None, "{name}");
            let indents = language.indent_query();
            if let Err(error) = tree_sitter::Query::new(language.grammar(), indents) {
                panic!("{name}: indents: {error}");
            }
            let injections = language.injection_query();
            if let Err(error) = tree_sitter::Query::new(language.grammar(), injections) {
                panic!("{name}: injections: {error}");
            }
        }
        assert!(language("cobol").is_none());
    }

    #[test]
    fn text_is_given_faces_by_its_syntax() {
        let text = "// note\nfn main() { let x = \"a\"; 7; }\n";
        let found = faces(&parse("rust", text), text);
        for expected in [
            ("// note", "comment"),
            ("fn", "keyword"),
            ("main", "function"),
            ("\"a\"", "string"),
            ("7", "number"),
        ] {
            assert!(found.contains(&expected), "{expected:?} in {found:?}");
        }
        let text = "(define (f x) \"y\") ; z\n";
        let found = faces(&parse("scheme", text), text);
        assert!(found.contains(&("\"y\"", "string")), "{found:?}");
        assert!(found.contains(&("; z", "comment")), "{found:?}");
        let text = "# Title\n\nSee [here](a.md).\n";
        let found = faces(&parse("markdown", text), text);
        assert!(
            found
                .iter()
                .any(|&(part, face)| part == "a.md" && face == "link"),
            "{found:?}"
        );
    }

    #[test]
    fn text_in_another_language_has_that_language_s_faces() {
        let text = "# A\n\n```rust\nfn main() {}\n```\n\n```ts\nlet x = 1;\n```\n";
        let found = faces(&parse("markdown", text), text);
        for expected in [("fn", "keyword"), ("main", "function"), ("let", "keyword")] {
            assert!(found.contains(&expected), "{expected:?} in {found:?}");
        }
        let text = "<template>\n  <p v-if=\"ok\" :class=\"c\">{{ count + 1 }}</p>\n</template>\n\n<script setup lang=\"ts\">\nconst count: number = 1\n</script>\n\n<style scoped>\np { color: red; }\n</style>\n";
        let found = faces(&parse("vue", text), text);
        for expected in [
            ("template", "keyword"),
            ("v-if", "keyword"),
            ("const", "keyword"),
            ("number", "type"),
            ("1", "number"),
            ("color", "error"),
            ("red", "number"),
        ] {
            assert!(found.contains(&expected), "{expected:?} in {found:?}");
        }
        let text = "<script>\nexport default { data() { return 1 } }\n</script>\n";
        let found = faces(&parse("vue", text), text);
        for expected in [
            ("export", "keyword"),
            ("return", "keyword"),
            ("data", "function"),
        ] {
            assert!(found.contains(&expected), "{expected:?} in {found:?}");
        }
    }

    #[test]
    fn text_in_another_language_keeps_its_faces_through_an_edit() {
        let text = "<script>\nreturn 1\n</script>\n";
        let mut tree = parse("vue", text);
        // A line is put before it.
        tree.edit(&Edit {
            start: 0,
            old_end: 0,
            new_end: 5,
            start_place: Place::default(),
            old_end_place: Place::default(),
            new_end_place: Place { line: 1, column: 0 },
        });
        let changed = "<a/>\n<script>\nreturn 1\n</script>\n";
        let found = faces(&tree, changed);
        assert!(found.contains(&("return", "keyword")), "{found:?}");
        let read = |byte: usize| changed.as_bytes().get(byte..).unwrap_or_default();
        let again = Tree::parse(tree.language(), read, Some(&tree), || false).unwrap();
        let found = faces(&again, changed);
        assert!(found.contains(&("return", "keyword")), "{found:?}");
        assert!(found.contains(&("a", "keyword")), "{found:?}");
    }

    #[test]
    fn calls_within_a_macro_are_functions_and_the_rest_of_its_names_are_not() {
        let text = "fn t(p: P) { assert_eq!(fit(a, (b, c)), Some(x.len())); f!(d != e, g!(h)); }\n";
        let found = faces(&parse("rust", text), text);
        for expected in [
            ("t", "function"),
            ("p", "warning"),
            ("P", "type"),
            ("fit", "function"),
            ("len", "function"),
            ("Some", "type"),
            ("g", "function"),
            ("!=", "muted"),
        ] {
            assert!(found.contains(&expected), "{expected:?} in {found:?}");
        }
        for plain in ["a", "b", "c", "x", "d", "e", "h"] {
            assert!(
                !found.iter().any(|&(part, _)| part == plain),
                "{plain} in {found:?}"
            );
        }
    }

    #[test]
    fn a_tree_told_of_a_change_moves_its_faces_before_it_is_parsed_again() {
        let text = "fn a() {}\n";
        let mut tree = parse("rust", text);
        // A line is put before it.
        tree.edit(&Edit {
            start: 0,
            old_end: 0,
            new_end: 6,
            start_place: Place::default(),
            old_end_place: Place::default(),
            new_end_place: Place { line: 1, column: 0 },
        });
        let changed = "//new\nfn a() {}\n";
        let found = faces(&tree, changed);
        assert!(found.contains(&("fn", "keyword")), "{found:?}");
        let read = |byte: usize| changed.as_bytes().get(byte..).unwrap_or_default();
        let again = Tree::parse(tree.language(), read, Some(&tree), || false).unwrap();
        assert!(faces(&again, changed).contains(&("//new", "comment")));
    }

    #[test]
    fn tags_within_comments_are_marked_in_every_language() {
        for (name, text) in [
            (
                "rust",
                "// TODO(me): x\n/* FIXME: y https://a.example/b */\n",
            ),
            ("scheme", "; TODO(me): x\n; FIXME: y https://a.example/b\n"),
        ] {
            let found = faces(&parse(name, text), text);
            for expected in [
                ("TODO", "info"),
                ("FIXME", "error"),
                ("https://a.example/b", "link"),
            ] {
                assert!(
                    found.contains(&expected),
                    "{name}: {expected:?} in {found:?}"
                );
            }
            // Over the comment's own face, which comes first.
            let at = |face| found.iter().position(|&(_, found)| found == face);
            assert!(at("comment") < at("info"), "{found:?}");
        }
        // What ends one comment goes no further, into the next.
        for (name, text) in [
            ("rust", "// https://a.example/b\n// NOTE: x\n"),
            ("rust", "/* https://a.example/b*//* NOTE: x */\n"),
            ("rust", "// https://a.example/b\r\n// NOTE: x\r\n"),
        ] {
            let found = faces(&parse(name, text), text);
            assert!(found.contains(&("NOTE", "success")), "{found:?}");
            let links = found.iter().filter(|(_, face)| *face == "link");
            for (link, _) in links {
                assert!(
                    link.starts_with("https://") && !link.contains('\n'),
                    "{found:?}"
                );
                assert!(!link.contains("/* "), "{found:?}");
            }
        }
        // The same words outside a comment are not tags.
        let text = "fn TODO() {}\n";
        let found = faces(&parse("rust", text), text);
        assert!(!found.contains(&("TODO", "info")), "{found:?}");
    }

    #[test]
    fn a_parse_can_be_stopped() {
        let text = "fn a() { b(1, 2) }\n".repeat(20_000);
        let read = |byte: usize| text.as_bytes().get(byte..).unwrap_or_default();
        let rust = language("rust").unwrap();
        assert!(Tree::parse(rust, read, None, || true).is_none());
    }

    #[test]
    fn parts_are_found_by_name_and_chosen_around_the_selection() {
        let text = "// c\nfn a() { one(); }\nfn b() { two(); }\n";
        let tree = parse("rust", text);
        let read = |range: Range<usize>| text[range].to_owned();
        let functions = tree.captures("function", read).unwrap();
        let starts: Vec<&str> = functions
            .iter()
            .map(|r| &text[r.start..r.start + 4])
            .collect();
        assert_eq!(starts, ["fn a", "fn b"]);
        let at = text.find("one").unwrap();
        let object = |inner, selection: Range<usize>| {
            let found = tree.object("function", inner, selection, read).unwrap();
            found.map(|range| &text[range])
        };
        assert_eq!(object(false, at..at), Some("fn a() { one(); }"));
        assert_eq!(object(true, at..at), Some("one();"));
        // From before any, the next one.
        assert_eq!(object(false, 0..0), Some("fn a() { one(); }"));
        assert_eq!(object(true, 0..0), Some("one();"));
        assert!(tree.captures("nothing", read).unwrap().is_empty());
        assert!(tree.capture_names().iter().any(|name| name == "comment"));
        for name in names() {
            let found = parse(name, "").captures("function", |_| String::new());
            assert!(found.is_ok(), "{name}: {found:?}");
        }
    }

    #[test]
    fn a_query_can_be_added_to() {
        let added = "(identifier) @mine.name";
        add_query("go", Kind::Highlights, "((identifier) @mine.go)").unwrap();
        let text = "package main\nvar x = y\n";
        let all = parse("go", text).highlights(0..text.len(), |range| text[range].to_owned());
        assert!(all.iter().any(|found| found.capture == "mine.go"));
        assert!(add_query("go", Kind::Highlights, added).is_ok());
        assert!(add_query("go", Kind::Highlights, "(nonsense) @a").is_err());
        assert!(add_query("cobol", Kind::Symbols, added).is_err());
    }

    #[test]
    fn the_lines_that_open_what_holds_a_place_are_found() {
        let text = "struct A;\nimpl A {\n    pub fn b() {\n        if true {\n            call(1);\n        }\n    }\n}\n";
        let tree = parse("rust", text);
        let at = text.find("call").unwrap();
        // The impl, the function and the `if`, but not the `struct` before them.
        assert_eq!(tree.opening_rows(at, 4), [1, 2, 3]);
        assert_eq!(tree.opening_rows(0, 0), Vec::<usize>::new());
    }

    #[test]
    fn symbols_are_listed_by_name_kind_and_depth() {
        let listed = |name: &str, text: &str| -> Vec<(String, String, usize)> {
            let tree = parse(name, text);
            let found = tree.symbols(None, |range| text[range].to_owned()).unwrap();
            found
                .into_iter()
                .map(|symbol| (symbol.name, symbol.kind, symbol.depth))
                .collect()
        };
        let symbol = |name: &str, kind: &str, depth| (name.to_owned(), kind.to_owned(), depth);
        assert_eq!(
            listed("rust", "struct A;\nimpl A {\n    pub fn b() {}\n}\n"),
            [
                symbol("struct A", "struct", 0),
                symbol("impl A", "impl", 0),
                symbol("pub fn b", "function", 1),
            ]
        );
        assert_eq!(
            listed("scheme", "(define (f x) x)\n(define y 1)\n(f y)\n"),
            [
                symbol("define f", "definition", 0),
                symbol("define y", "definition", 0),
            ]
        );
        assert_eq!(
            listed("markdown", "# A\n\n## B\n"),
            [symbol("# A", "heading", 0), symbol("## B", "heading", 1)]
        );
        for name in names() {
            let tree = parse(name, "");
            let found = tree.symbols(None, |_| String::new());
            let none = language(name).unwrap().symbol_query().is_empty();
            assert!(found.is_ok() != none, "{name}: {found:?}");
        }
    }

    #[test]
    fn the_part_around_a_range_is_found() {
        let text = "fn a() { b(1, 2) }";
        let tree = parse("rust", text);
        let mut range = 11..12;
        let mut parts = Vec::new();
        while let Some(next) = tree.enclosing(range.clone()) {
            parts.push(&text[next.clone()]);
            range = next;
        }
        assert_eq!(
            parts,
            ["(1, 2)", "b(1, 2)", "{ b(1, 2) }", "fn a() { b(1, 2) }"]
        );
    }

    #[test]
    fn parts_to_fold_are_found_by_brackets_and_by_name() {
        for (name, text, expected) in [
            (
                "rust",
                "fn f() {\n    g(\n        1,\n    );\n}\n",
                vec![(0, 4), (1, 3)],
            ),
            ("python", "def f():\n    return 1\n", vec![(0, 1)]),
            ("scheme", "(define (f)\n  1)\n", vec![(0, 1)]),
            ("json", "{\n  \"a\": 1\n}\n", vec![(0, 2)]),
        ] {
            let tree = parse(name, text);
            let found = tree.folds(|range| text[range].to_owned()).unwrap();
            let line = |at: usize| text[..at].matches('\n').count();
            let mut rows: Vec<(usize, usize)> = found
                .into_iter()
                .map(|range| (line(range.start), line(range.end - 1)))
                .filter(|(first, last)| last > first)
                .collect();
            rows.dedup();
            assert_eq!(rows, expected, "{name}");
        }
    }
}
