//! What queries find in a text: its symbols, and parts such as functions that are
//! moved over and selected.

use std::ops::Range;

use streaming_iterator::StreamingIterator;
use tree_sitter::{Node, Query, QueryCursor};

use crate::Tree;

/// The most symbols of one text.
const SYMBOLS: usize = 5_000;

/// The most characters of a symbol's name.
const NAME: usize = 100;

/// A part of a text that has a name, such as a function or a heading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    /// What it is called, with the words that lead up to that, such as `fn main`.
    pub name: String,
    /// What it is, such as `function`.
    pub kind: String,
    /// How many other symbols it is within.
    pub depth: usize,
    pub range: Range<usize>,
    /// Where its name begins.
    pub at: usize,
}

/// What a node of a kind of a grammar's is called.
fn kind_of(node: &str) -> String {
    let plain = match node {
        "section" | "atx_heading" | "setext_heading" => "heading",
        "pair" | "block_mapping_pair" | "flow_pair" => "key",
        "rule_set" => "rule",
        "list" => "definition",
        "method_signature" => "method",
        other => other,
    };
    let endings = [
        "_item",
        "_declaration",
        "_definition",
        "_specifier",
        "_statement",
    ];
    let plain = endings
        .iter()
        .find_map(|ending| plain.strip_suffix(ending))
        .unwrap_or(plain);
    plain.replace('_', " ")
}

impl Tree {
    /// The symbols of the text, in order, as the query given finds them, or else the
    /// language's own. A query captures each as `@item`, with its name as `@name`
    /// and any words before it as `@context`. `text` gives the bytes of a range.
    pub fn symbols(
        &self,
        query: Option<&str>,
        text: impl Fn(Range<usize>) -> String,
    ) -> Result<Vec<Symbol>, String> {
        let source = query.unwrap_or(self.language.symbol_query());
        if source.is_empty() {
            let name = self.language.name();
            return Err(format!("there is no query for the symbols of {name}"));
        }
        let query =
            Query::new(self.language.grammar(), source).map_err(|error| error.to_string())?;
        let names = query.capture_names();
        if !names.contains(&"item") {
            return Err("a query for symbols captures each as @item".to_owned());
        }

        let mut cursor = QueryCursor::new();
        cursor.set_match_limit(256);
        let provider = |node: Node<'_>| std::iter::once(text(node.byte_range()).into_bytes());
        let mut matches = cursor.matches(&query, self.main.root_node(), provider);
        let mut found = Vec::new();
        while let Some(matched) = matches.next() {
            // A predicate that only another editor knows is taken not to hold.
            if !query.general_predicates(matched.pattern_index).is_empty() {
                continue;
            }
            let mut node = None;
            let mut words = Vec::new();
            let mut at = None;
            for capture in matched.captures() {
                match names[capture.index as usize] {
                    "item" => node = Some(capture.node),
                    "name" => {
                        let start = capture.node.start_byte();
                        at = Some(at.map_or(start, |at: usize| at.min(start)));
                        words.push(capture.node.byte_range());
                    }
                    "context" => words.push(capture.node.byte_range()),
                    _ => {}
                }
            }
            let Some(node) = node.filter(|_| !words.is_empty()) else {
                continue;
            };
            words.sort_by_key(|range| range.start);
            let words: Vec<String> = words.into_iter().map(&text).collect();
            let words = words.join(" ");
            let mut name = words.split_whitespace().collect::<Vec<_>>().join(" ");
            if let Some((end, _)) = name.char_indices().nth(NAME) {
                name.truncate(end);
            }
            found.push(Symbol {
                name,
                kind: kind_of(node.kind()),
                depth: 0,
                range: node.byte_range(),
                at: at.unwrap_or_else(|| node.start_byte()),
            });
            if found.len() >= SYMBOLS {
                break;
            }
        }

        // Outer ones before those within, and of two matches of one part the first.
        found.sort_by_key(|symbol| (symbol.range.start, std::cmp::Reverse(symbol.range.end)));
        found.dedup_by(|later, first| later.range == first.range);
        let mut around: Vec<usize> = Vec::new();
        for symbol in &mut found {
            around.retain(|&end| end >= symbol.range.end);
            symbol.depth = around.len();
            around.push(symbol.range.end);
        }
        Ok(found)
    }
}

/// The names a query's capture of a part may have: itself, and for one of these two
/// sides, what other editors call it.
fn sided(object: &str, inner: bool) -> [String; 2] {
    let sides = if inner {
        ["inside", "inner"]
    } else {
        ["around", "outer"]
    };
    sides.map(|side| format!("{object}.{side}"))
}

impl Tree {
    /// The stretches a query's captures of these names cover, a match at a time, in
    /// order.
    fn matched(
        &self,
        source: &str,
        wanted: &[&str],
        text: &impl Fn(Range<usize>) -> String,
    ) -> Result<Vec<Range<usize>>, String> {
        if source.is_empty() {
            return Ok(Vec::new());
        }
        let query =
            Query::new(self.language.grammar(), source).map_err(|error| error.to_string())?;
        let names = query.capture_names();
        if !names.iter().any(|name| wanted.contains(name)) {
            return Ok(Vec::new());
        }
        let mut cursor = QueryCursor::new();
        cursor.set_match_limit(256);
        let provider = |node: Node<'_>| std::iter::once(text(node.byte_range()).into_bytes());
        let mut matches = cursor.matches(&query, self.main.root_node(), provider);
        let mut found: Vec<Range<usize>> = Vec::new();
        while let Some(matched) = matches.next() {
            if !query.general_predicates(matched.pattern_index).is_empty() {
                continue;
            }
            // One part may be several nodes, such as the lines of a comment.
            let nodes = matched
                .captures()
                .iter()
                .filter(|capture| wanted.contains(&names[capture.index as usize]));
            let covered = nodes
                .map(|capture| capture.node.byte_range())
                .reduce(|a, b| a.start.min(b.start)..a.end.max(b.end));
            found.extend(covered.filter(|range| !range.is_empty()));
            if found.len() >= SYMBOLS {
                break;
            }
        }
        found.sort_by_key(|range| (range.start, range.end));
        found.dedup();
        Ok(found)
    }

    /// The stretches of a name, in order: of a part such as `function`, or else of
    /// any capture of the queries for parts or for highlights.
    pub fn captures(
        &self,
        name: &str,
        text: impl Fn(Range<usize>) -> String,
    ) -> Result<Vec<Range<usize>>, String> {
        let [around, outer] = sided(name, false);
        let wanted = [name, around.as_str(), outer.as_str()];
        let objects = self.language.object_query();
        let found = self.matched(objects, &wanted, &text)?;
        if !found.is_empty() {
            return Ok(found);
        }
        self.matched(self.language.highlight_query(), &[name], &text)
    }

    /// The part of a name to select next, given what is selected: the smallest one
    /// holding the selection that is not it, or else the first after it. `inner` asks
    /// for what is within the part, such as a function's body.
    pub fn object(
        &self,
        name: &str,
        inner: bool,
        selection: Range<usize>,
        text: impl Fn(Range<usize>) -> String,
    ) -> Result<Option<Range<usize>>, String> {
        let source = self.language.object_query();
        let named = |inner| {
            let [one, other] = sided(name, inner);
            self.matched(source, &[&one, &other], &text)
        };
        let around = named(false)?;
        let within = if inner { named(true)? } else { Vec::new() };
        let holds = |outer: &Range<usize>, held: &Range<usize>| {
            outer.start <= held.start && outer.end >= held.end
        };
        let mut holding: Vec<&Range<usize>> = around
            .iter()
            .filter(|range| holds(range, &selection))
            .collect();
        holding.sort_by_key(|range| range.len());
        if !inner {
            let next = holding.into_iter().find(|&range| *range != selection);
            let after = around.iter().find(|range| range.start >= selection.end);
            return Ok(next.or(after).cloned());
        }
        for outer in holding {
            // The largest within it, which is its own rather than a part's of it.
            let own = within.iter().filter(|range| holds(outer, range));
            let own = own.max_by_key(|range| range.len());
            if let Some(own) = own.filter(|&own| *own != selection) {
                return Ok(Some(own.clone()));
            }
        }
        let after = within.iter().find(|range| range.start >= selection.end);
        Ok(after.cloned())
    }

    /// The parts that may be folded away, in order: those the query for parts names
    /// as a whole, such as functions and comments, and those between brackets. Each
    /// ends after the last byte that is of its last line.
    pub fn folds(
        &self,
        text: impl Fn(Range<usize>) -> String,
    ) -> Result<Vec<Range<usize>>, String> {
        let source = self.language.object_query();
        let sided: Vec<String> = self
            .object_names()
            .iter()
            .flat_map(|name| sided(name, false))
            .collect();
        let wanted: Vec<&str> = sided.iter().map(String::as_str).collect();
        let mut found = self.matched(source, &wanted, &text)?;
        found.extend(self.closed_parts(&text)?);
        found.sort_by_key(|range| (range.start, range.end));
        found.dedup();
        Ok(found)
    }

    /// The names that [`Tree::object`] takes, in order.
    pub fn object_names(&self) -> Vec<String> {
        let source = self.language.object_query();
        let query = Query::new(self.language.grammar(), source);
        let Ok(query) = query else {
            return Vec::new();
        };
        let around = query.capture_names().iter().filter_map(|name| {
            let side = [".around", ".outer"].iter();
            side.into_iter().find_map(|side| name.strip_suffix(side))
        });
        let mut names: Vec<String> = around.map(str::to_owned).collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    /// The names that [`Tree::captures`] takes, in order.
    pub fn capture_names(&self) -> Vec<String> {
        let sources = [
            self.language.object_query(),
            self.language.highlight_query(),
        ];
        let queries = sources
            .iter()
            .filter(|source| !source.is_empty())
            .filter_map(|source| Query::new(self.language.grammar(), source).ok());
        let mut names: Vec<String> = Vec::new();
        for query in queries {
            let plain = query.capture_names().iter().map(|name| {
                let sides = [".around", ".inside", ".outer", ".inner"];
                let side = sides.iter().find_map(|side| name.strip_suffix(side));
                side.unwrap_or(name).to_owned()
            });
            names.extend(plain.filter(|name| !name.starts_with('_')));
        }
        names.sort_unstable();
        names.dedup();
        names
    }
}
