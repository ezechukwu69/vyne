//! Where things are defined, for help to show their source: the forms of Vyne's own
//! Scheme and of the user's code, and the Rust methods behind the helpers.

use steel_parser::ast::ExprKind;
use steel_parser::parser::Parser;

/// Forms whose second part names what they define.
const DEFINING: [&str; 11] = [
    "define",
    "define-documented",
    "define-command",
    "define-interactive",
    "define-helper-command",
    "define-major-mode",
    "define-minor-mode",
    "define-menu",
    "define-theme",
    "define-setting",
    "%in-prompt",
];

/// The source of a definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    /// Where it is, as help says it.
    pub place: String,
    pub text: String,
}

/// The number, from one, of the line the byte at `at` is on.
fn line_of(code: &str, at: usize) -> usize {
    code[..at].matches('\n').count() + 1
}

fn visit(code: &str, form: &ExprKind, file: &str, found: &mut Vec<(String, Source)>) {
    let ExprKind::List(list) = form else { return };
    let text_of = |form: &ExprKind| {
        let span = form.span();
        code.get(span.start as usize..span.end as usize)
    };
    let Some(head) = list.args.first().and_then(text_of) else {
        return;
    };
    if head == "begin" {
        for inner in list.args.iter().skip(1) {
            visit(code, inner, file, found);
        }
        return;
    }
    if !DEFINING.contains(&head) {
        return;
    }
    let Some(target) = list.args.get(1) else {
        return;
    };
    // A name in quotes, a name, or a list that begins with one.
    let named = match target {
        ExprKind::List(signature) => signature.args.first(),
        other => Some(other),
    };
    let Some(name) = named.and_then(text_of) else {
        return;
    };
    let (start, end) = (list.location.start as usize, list.location.end as usize);
    let Some(text) = code.get(start..end) else {
        return;
    };
    let source = Source {
        place: format!("{file}, line {}", line_of(code, start)),
        text: text.to_owned(),
    };
    found.push((name.trim_matches('"').to_owned(), source));
}

/// What the top-level forms of `code` define, in order. `file` says where the code
/// is. Code that cannot be read defines nothing.
pub(crate) fn definitions(code: &str, file: &str) -> Vec<(String, Source)> {
    let mut found = Vec::new();
    if let Ok(forms) = Parser::parse_without_lowering(code) {
        for form in &forms {
            visit(code, form, file, &mut found);
        }
    }
    found
}

/// The Rust method behind the helper of a name.
pub(crate) fn helper(name: &str) -> Option<Source> {
    let table = include_str!("helpers.rs");
    let at = table.find(&format!("=> \"{name}\","))?;
    let line = &table[table[..at].rfind('\n').map_or(0, |end| end + 1)..at];
    let method = line.trim().strip_prefix("Context::")?.trim();
    let code = include_str!("context.rs");
    let signature = [format!("fn {method}("), format!("fn {method}<")]
        .iter()
        .find_map(|start| code.find(start.as_str()))?;
    let start = code[..signature].rfind('\n').map_or(0, |end| end + 1);
    // A method ends at the first closing brace indented as it is.
    let end = signature + code[signature..].find("\n    }\n")? + "\n    }".len();
    Some(Source {
        place: format!("vyne-script/src/context.rs, line {}", line_of(code, start)),
        text: code[start..end].to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_are_found_with_their_lines() {
        let code =
            "; é\n(define x 1)\n(begin (define (f a) a))\n(define-command \"go\" \"c\")\n(f x)";
        let found = definitions(code, "here");
        let names: Vec<_> = found
            .iter()
            .map(|(name, source)| (name.as_str(), source.place.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("x", "here, line 2"),
                ("f", "here, line 3"),
                ("go", "here, line 4")
            ]
        );
        assert_eq!(found[1].1.text, "(define (f a) a)");
    }

    #[test]
    fn a_helper_s_method_is_found() {
        let source = helper("set-buffer-text!").unwrap();
        assert!(source.text.contains("fn set_text("), "{}", source.text);
        assert!(source.text.ends_with('}'));
    }
}
