//! What a user's code is rewritten as before it is evaluated: so that a function
//! defined again takes effect where it is already used, and so that
//! `define-documented` defines a function and documents it.
//!
//! In Steel, a second `define` of a name makes a new variable, and code compiled before
//! it goes on using the old one (docs/decisions/0001-scheme-runtime.md). `set!` changes
//! the one there is, so a user's `define` of a name that Vyne's Scheme or the user has
//! defined is evaluated as `set!`. Names of Steel's own are left alone: assigning one
//! would change what Vyne's own code does. Steel refuses to assign some of them at all,
//! even once the user has defined them, so those stay plain definitions.
//!
//! Steel also writes the body of a small function into code compiled with it that
//! calls it, unless that code assigns the function's name. So each first definition is
//! followed by an assignment of the name to itself, without which a later definition
//! would not reach those callers.

use std::collections::HashSet;
use std::ops::Range;

use steel_parser::ast::ExprKind;
use steel_parser::parser::Parser;
use steel_parser::span::Span;

/// Code ready to be evaluated.
#[derive(Debug)]
pub(crate) struct Prepared {
    pub code: String,
    /// The names the code defines at its top level.
    pub names: Vec<String>,
    /// Whether the code now ends in an assignment it did not ask for, whose value is
    /// not to be shown.
    pub assigns_last: bool,
}

/// What is known of names before code is evaluated.
#[derive(Clone, Copy)]
pub(crate) struct Names<'a> {
    /// Those Vyne's Scheme or the user has defined.
    pub defined: &'a HashSet<String>,
    /// Those Steel will not assign.
    pub fixed: &'a HashSet<String>,
}

/// One change to the text: `with` in place of the bytes from `from` to `to`.
struct Edit {
    from: usize,
    to: usize,
    with: String,
}

fn name_of(form: &ExprKind) -> Option<&str> {
    form.atom_identifier().map(|name| name.resolve())
}

/// The bytes of the code a span covers.
fn bytes(span: Span) -> Range<usize> {
    span.start as usize..span.end as usize
}

/// Looks at a top-level form, noting what it defines and how to change it.
fn visit(
    code: &str,
    form: &ExprKind,
    names: &Names<'_>,
    prepared: &mut Prepared,
    edits: &mut Vec<Edit>,
) {
    prepared.assigns_last = false;
    let ExprKind::List(list) = form else { return };
    let Some(head) = list.args.first() else {
        return;
    };
    // Keywords are not read as names, so they are told by their text.
    match code.get(bytes(head.span())) {
        // Definitions inside a `begin` at the top level are top-level ones too.
        Some("begin") => {
            for inner in list.args.iter().skip(1) {
                visit(code, inner, names, prepared, edits);
            }
        }
        Some("define") => {
            let Some(target) = list.args.get(1) else {
                return;
            };
            let signature = match target {
                ExprKind::List(signature) => Some(signature),
                _ => None,
            };
            let named = signature.map_or(Some(target), |signature| signature.args.first());
            let Some((named, name)) = named.and_then(|form| Some((form, name_of(form)?))) else {
                return;
            };
            if names.fixed.contains(name) {
                return;
            }
            let again =
                names.defined.contains(name) || prepared.names.iter().any(|seen| seen == name);
            prepared.names.push(name.to_owned());
            if !again {
                let end = bytes(list.location).end;
                edits.push(Edit {
                    from: end,
                    to: end,
                    with: format!(" (set! {name} {name})"),
                });
                prepared.assigns_last = true;
                return;
            }
            let keyword = bytes(head.span());
            let Some(signature) = signature else {
                edits.push(Edit {
                    from: keyword.start,
                    to: keyword.end,
                    with: "set!".to_owned(),
                });
                prepared.assigns_last = true;
                return;
            };
            // `(define (name a b) body)` becomes `(set! name (lambda (a b) body))`.
            let signature = bytes(signature.location);
            let after = bytes(named.span()).end;
            let Some(parameters) = code.get(after..signature.end.saturating_sub(1)) else {
                return;
            };
            let parameters = parameters.trim();
            // All the arguments as one list: `(name . rest)`.
            let parameters = match parameters.strip_prefix('.') {
                Some(rest) => rest.trim().to_owned(),
                None => format!("({parameters})"),
            };
            edits.push(Edit {
                from: keyword.start,
                to: signature.end,
                with: format!("set! {name} (lambda {parameters}"),
            });
            let close = bytes(list.location).end.saturating_sub(1);
            edits.push(Edit {
                from: close,
                to: close,
                with: ")".to_owned(),
            });
            prepared.assigns_last = true;
        }
        _ => {}
    }
}

const DOCUMENTED: &str = "define-documented needs a name with its arguments in brackets, \
    then a category, a description and an example, each in quotes, then the body";

/// `(define-documented (name . arguments) category description example body ...)` as
/// the definition and the documentation it stands for, or as an error that says what
/// it needs.
fn documented(code: &str, parts: &[ExprKind], location: Span) -> String {
    let rewritten = || {
        let [_, signature, category, description, example_part, _, ..] = parts else {
            return None;
        };
        let ExprKind::List(list) = signature else {
            return None;
        };
        let named = list.args.first()?;
        let name = name_of(named)?;
        let quoted = |part: &ExprKind| {
            let text = code.get(bytes(part.span()))?;
            text.starts_with('"').then_some(text)
        };
        let (category, description) = (quoted(category)?, quoted(description)?);
        let example = quoted(example_part)?;
        let signature = bytes(list.location);
        let after = bytes(named.span()).end;
        let arguments = code.get(after..signature.end.checked_sub(1)?)?;
        let arguments: Vec<&str> = arguments.split_whitespace().collect();
        let arguments = arguments.join(" ");
        // The body is all from its first expression to the form's closing bracket.
        let start = bytes(example_part.span()).end;
        let body = code.get(start..bytes(location).end.checked_sub(1)?)?;
        Some(format!(
            "(define {}{body}) (%document! \"{name}\" {category} \"{arguments}\" \
             {description} {example})",
            code.get(signature)?
        ))
    };
    rewritten().unwrap_or_else(|| format!("(error \"{DOCUMENTED}\")"))
}

/// Notes the changes that spell out each `define-documented` at the top level.
fn expand(code: &str, form: &ExprKind, edits: &mut Vec<Edit>) {
    let ExprKind::List(list) = form else { return };
    let head = list.args.first();
    match head.and_then(|head| code.get(bytes(head.span()))) {
        Some("begin") => {
            for inner in list.args.iter().skip(1) {
                expand(code, inner, edits);
            }
        }
        Some("define-documented") => {
            let at = bytes(list.location);
            let parts: Vec<ExprKind> = list.args.iter().cloned().collect();
            edits.push(Edit {
                from: at.start,
                to: at.end,
                with: documented(code, &parts, list.location),
            });
        }
        _ => {}
    }
}

fn changed(mut code: String, mut edits: Vec<Edit>) -> String {
    // From the end, so that the places of those before stay as they were.
    edits.sort_by_key(|edit| edit.from);
    for edit in edits.into_iter().rev() {
        if code.get(edit.from..edit.to).is_some() {
            code.replace_range(edit.from..edit.to, &edit.with);
        }
    }
    code
}

/// Prepares code in which `names` says what already has a value. Code that cannot be
/// read is left as it is, for the engine to report.
pub(crate) fn prepare(code: String, names: &Names<'_>) -> Prepared {
    let mut expansions = Vec::new();
    if let Ok(forms) = Parser::parse_without_lowering(&code) {
        for form in &forms {
            expand(&code, form, &mut expansions);
        }
    }
    let code = changed(code, expansions);
    let mut prepared = Prepared {
        code: String::new(),
        names: Vec::new(),
        assigns_last: false,
    };
    let mut edits = Vec::new();
    if let Ok(forms) = Parser::parse_without_lowering(&code) {
        for form in &forms {
            visit(&code, form, names, &mut prepared, &mut edits);
        }
    }
    prepared.code = changed(code, edits);
    prepared
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewritten(code: &str) -> String {
        let defined = ["f", "x"].map(str::to_owned).into();
        let fixed = ["round"].map(str::to_owned).into();
        let names = Names {
            defined: &defined,
            fixed: &fixed,
        };
        prepare(code.to_owned(), &names).code
    }

    #[test]
    fn a_definition_of_a_name_there_is_becomes_an_assignment() {
        assert_eq!(rewritten("(define x 1)"), "(set! x 1)");
        // A name first defined is also assigned to.
        assert_eq!(rewritten("(define y 1)"), "(define y 1) (set! y y)");
        assert_eq!(
            rewritten("(define y 1) (define y 2)"),
            "(define y 1) (set! y y) (set! y 2)"
        );
        assert_eq!(
            rewritten("; é\n(define (f a b)\n  (list a b))"),
            "; é\n(set! f (lambda (a b)\n  (list a b)))"
        );
        assert_eq!(rewritten("(define (f) 1)"), "(set! f (lambda () 1))");
        assert_eq!(
            rewritten("(define (f . all) all)"),
            "(set! f (lambda all all))"
        );
        assert_eq!(
            rewritten("(define (f a . more) a)"),
            "(set! f (lambda (a . more) a))"
        );
        assert_eq!(
            rewritten("(begin (define x 1) (define (z) 2))"),
            "(begin (set! x 1) (define (z) 2) (set! z z))"
        );
        // A name Steel will not assign is never assigned.
        let twice = "(define (round) 1) (define round 2)";
        assert_eq!(rewritten(twice), twice);
        // Not at the top level, quoted, or unreadable: left alone.
        assert_eq!(
            rewritten("(lambda () (define x 1) x)"),
            "(lambda () (define x 1) x)"
        );
        assert_eq!(rewritten("'(define x 1)"), "'(define x 1)");
        assert_eq!(rewritten("(define x"), "(define x");
    }

    #[test]
    fn a_documented_definition_is_spelt_out() {
        assert_eq!(
            rewritten(
                "(define-documented (twice  n)\n \"c\" \"Double it.\" \"(twice 2)\"\n (* 2 n))"
            ),
            "(define (twice  n)\n (* 2 n)) (set! twice twice) \
             (%document! \"twice\" \"c\" \"n\" \"Double it.\" \"(twice 2)\")"
        );
        // Without an example the body takes its place, which is not in quotes.
        let refused = rewritten("(define-documented (f) \"c\" \"D.\" (list))");
        assert!(refused.starts_with("(error "), "{refused}");
    }
}
