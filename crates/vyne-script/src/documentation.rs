//! What Vyne says about each function it gives Scheme, for help and the reference.

use std::collections::BTreeMap;

/// One function, written in Rust or Scheme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Documentation {
    pub name: String,
    /// The group it is listed under.
    pub category: String,
    /// The names of its arguments, separated by spaces.
    pub arguments: String,
    /// What it does and returns, and how it fails.
    pub description: String,
    /// Scheme that uses it. Within a command, `cx` is the command's context.
    pub example: String,
}

impl Documentation {
    /// The part that is missing, if any. Only the arguments may be empty.
    pub(crate) fn missing(&self) -> Option<&'static str> {
        [
            ("name", &self.name),
            ("category", &self.category),
            ("description", &self.description),
            ("example", &self.example),
        ]
        .into_iter()
        .find_map(|(part, text)| text.trim().is_empty().then_some(part))
    }
}

/// Plain text as Markdown shows it unchanged: descriptions name buffers such as
/// `*help*` and hooks such as `<mode>-hook`.
fn literal(text: &str) -> String {
    let mut markdown = String::with_capacity(text.len());
    for character in text.chars() {
        if matches!(character, '\\' | '`' | '*' | '_' | '<' | '[') {
            markdown.push('\\');
        }
        markdown.push(character);
    }
    markdown
}

/// The reference pages, as file names and their contents: one page per category and
/// an index of them.
pub fn reference(functions: &[Documentation]) -> BTreeMap<String, String> {
    let mut categories: BTreeMap<&str, BTreeMap<&str, &Documentation>> = BTreeMap::new();
    for function in functions {
        categories
            .entry(&function.category)
            .or_default()
            .insert(&function.name, function);
    }
    let notice = "<!-- Generated from the functions' documentation; do not edit. -->\n\n";
    let mut index = format!("{notice}# Scheme function reference\n\n");
    let mut pages = BTreeMap::new();
    for (category, functions) in categories {
        index += &format!("- [{category}]({category}.md)\n");
        let mut page = format!("{notice}# Scheme functions: {category}\n");
        for function in functions.values() {
            let call = format!("{} {}", function.name, function.arguments);
            page += &format!(
                "\n## `{}`\n\n```scheme\n({})\n```\n\n{}\n\nExample:\n\n```scheme\n{}\n```\n",
                function.name,
                call.trim_end(),
                literal(&function.description),
                function.example,
            );
        }
        pages.insert(format!("{category}.md"), page);
    }
    pages.insert("index.md".to_owned(), index);
    pages
}
