//! Where things are defined, for help to show their source: the forms of Vyne's own
//! Scheme and of the user's code, and the Rust methods behind the helpers.

use std::path::Path;

use steel_parser::ast::ExprKind;
use steel_parser::parser::Parser;

/// Forms whose second part names what they define.
const DEFINING: [&str; 14] = [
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
    "%built-in",
    "%in-prompt",
    "%argument-command",
    "%in-search",
];

/// The code a definition is in.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Code<'a> {
    /// Evaluated while Vyne runs, and in no file that is known.
    Evaluated,
    /// A file of the user's, at this absolute path.
    User(&'a str),
    /// A file Vyne is built from, which it carries with it.
    Vyne(&'a str),
}

/// A line of a file that can be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    /// Whether the file is Vyne's own, named alone, rather than the user's, by path.
    pub vyne: bool,
    pub file: String,
    /// From one.
    pub line: usize,
}

/// The source of a definition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    /// Where it is, as help says it.
    pub place: String,
    pub text: String,
    /// Where it can be gone to, if its file is known.
    pub at: Option<Place>,
}

/// The number, from one, of the line the byte at `at` is on.
fn line_of(code: &str, at: usize) -> usize {
    code[..at].matches('\n').count() + 1
}

/// `lines` holds where each newline of `code` is.
fn visit(
    code: &str,
    lines: &[usize],
    form: &ExprKind,
    of: Code<'_>,
    found: &mut Vec<(String, Source)>,
) {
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
            visit(code, lines, inner, of, found);
        }
        return;
    }
    if !DEFINING.contains(&head) {
        return;
    }
    let Some(target) = list.args.get(1) else {
        return;
    };
    // A name in quotes, a symbol such as 'name, a name, or a list that begins with one.
    let named = match target {
        ExprKind::Quote(quoted) => Some(&quoted.expr),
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
    let line = lines.partition_point(|&newline| newline < start) + 1;
    let (said, file) = match of {
        Code::Evaluated => ("your code".to_owned(), None),
        Code::User(path) => (path.to_owned(), Some((false, path))),
        Code::Vyne(name) => (format!("Vyne's {name}"), Some((true, name))),
    };
    let source = Source {
        place: format!("{said}, line {line}"),
        text: text.to_owned(),
        at: file.map(|(vyne, file)| Place {
            vyne,
            file: file.to_owned(),
            line,
        }),
    };
    found.push((name.trim_matches('"').to_owned(), source));
}

/// What the top-level forms of `code` define, in order. Code that cannot be read
/// defines nothing.
pub(crate) fn definitions(code: &str, of: Code<'_>) -> Vec<(String, Source)> {
    let mut found = Vec::new();
    if let Ok(forms) = Parser::parse_without_lowering(code) {
        // Lines are found from these, as counting from the start for each was slow.
        let lines: Vec<usize> = code.match_indices('\n').map(|(at, _)| at).collect();
        for form in &forms {
            visit(code, &lines, form, of, &mut found);
        }
    }
    found
}

/// Where in `code` the strings of a form are, as byte ranges.
fn strings(code: &str, form: &ExprKind, found: &mut Vec<(usize, usize)>) {
    match form {
        ExprKind::List(list) => {
            for inner in list.args.iter() {
                strings(code, inner, found);
            }
        }
        ExprKind::Require(require) => {
            for module in &require.modules {
                strings(code, module, found);
            }
        }
        _ => {
            let span = form.span();
            let (start, end) = (span.start as usize, span.end as usize);
            if code
                .get(start..end)
                .is_some_and(|text| text.starts_with('"'))
            {
                found.push((start, end));
            }
        }
    }
}

/// `code` of the file at `file`, with each relative path that a top-level `require`
/// names, and that is a file beside it, written out in full.
pub(crate) fn required_beside(code: String, file: &Path) -> String {
    let Some(directory) = file.parent() else {
        return code;
    };
    let Ok(forms) = Parser::parse_without_lowering(&code) else {
        return code;
    };
    let mut found = Vec::new();
    for form in &forms {
        requires(&code, form, &mut found);
    }
    let mut written = code.clone();
    // From the end, so that the earlier places stay where they are.
    found.sort_unstable();
    for (start, end) in found.into_iter().rev() {
        let Some(text) = code.get(start + 1..end.saturating_sub(1)) else {
            continue;
        };
        // A path with an escape in it is left as it is.
        if text.contains('\\') || Path::new(text).is_absolute() {
            continue;
        }
        let beside = directory.join(text);
        match beside.to_str() {
            Some(full) if beside.is_file() && !full.contains(['"', '\\']) => {
                written.replace_range(start..end, &format!("\"{full}\""));
            }
            _ => {}
        }
    }
    written
}

/// The strings of the `require` forms among a top-level form.
fn requires(code: &str, form: &ExprKind, found: &mut Vec<(usize, usize)>) {
    match form {
        ExprKind::Require(_) => strings(code, form, found),
        ExprKind::Begin(begin) => {
            for inner in &begin.exprs {
                requires(code, inner, found);
            }
        }
        ExprKind::List(list) => {
            let head = list.args.first().and_then(|head| {
                let span = head.span();
                code.get(span.start as usize..span.end as usize)
            });
            match head {
                Some("require") => strings(code, form, found),
                Some("begin") => {
                    for inner in list.args.iter().skip(1) {
                        requires(code, inner, found);
                    }
                }
                _ => {}
            }
        }
        _ => {}
    }
}

/// The Rust behind the helpers.
const CONTEXT: &str = include_str!("context.rs");

/// The text of a file of Vyne's that a [`Place`] names, other than its Scheme.
pub(crate) fn rust_file(name: &str) -> Option<&'static str> {
    match name {
        "context.rs" => Some(CONTEXT),
        "commands.rs" => Some(vyne_core::COMMANDS_SOURCE),
        // Helpers that are free functions rather than methods of the context.
        "monitor.rs" => Some(include_str!("monitor.rs")),
        "acp.rs" => Some(include_str!("acp.rs")),
        "terminals.rs" => Some(include_str!("terminals.rs")),
        "local_history.rs" => Some(include_str!("local_history.rs")),
        "remote_hosts.rs" => Some(include_str!("remote_hosts.rs")),
        _ => None,
    }
}

/// The Rust function that begins with one of `signatures`, which ends at the first
/// closing brace indented as it is.
fn rust(file: &str, signatures: [String; 2], indent: &str) -> Option<Source> {
    let code = rust_file(file)?;
    let signature = signatures
        .iter()
        .find_map(|start| code.find(start.as_str()))?;
    let start = code[..signature].rfind('\n').map_or(0, |end| end + 1);
    let closing = format!("\n{indent}}}");
    let end = signature + code[signature..].find(&(closing.clone() + "\n"))? + closing.len();
    let line = line_of(code, start);
    let folder = if file == "commands.rs" {
        "vyne-core"
    } else {
        "vyne-script"
    };
    Some(Source {
        place: format!("{folder}/src/{file}, line {line}"),
        text: code[start..end].to_owned(),
        at: Some(Place {
            vyne: true,
            file: file.to_owned(),
            line,
        }),
    })
}

/// The Rust function behind the command of a name that the core runs itself.
pub(crate) fn core_command(name: &str) -> Option<Source> {
    let code = vyne_core::COMMANDS_SOURCE;
    // The table of them, where each name stands beside its function.
    let table = &code[code.find("const HELPERS")?..];
    let table = &table[..table.find("];")?];
    let quoted = format!("(\"{name}\", ");
    // One is named by a constant rather than in quotes.
    let entry = if name == "self-insert-command" {
        "(SELF_INSERT, ".to_owned()
    } else {
        quoted
    };
    let after = &table[table.find(&entry)? + entry.len()..];
    let function = &after[..after.find(')')?];
    let signatures = [format!("fn {function}("), format!("fn {function}<")];
    rust("commands.rs", signatures, "")
}

/// Where the command or function of a name is, given what Scheme defines of it: that,
/// or the Rust of a helper. With it comes the Rust function of a command that Vyne's
/// Scheme only declares and the core runs itself.
pub(crate) fn of(name: &str, defined: Option<Source>) -> Option<(Source, Option<Source>)> {
    let source = defined.or_else(|| helper(name))?;
    let ours = source.at.as_ref().is_some_and(|at| at.vyne);
    // A command that Vyne writes in Scheme is not the core's of the same name.
    let declared = ours && source.text.starts_with('(') && !source.text.starts_with("(define");
    let helper_form = source.text.starts_with("(define-helper-command");
    let run = (declared || (ours && helper_form))
        .then(|| core_command(name))
        .flatten();
    Some((source, run))
}

/// The Rust method behind the helper of a name.
pub(crate) fn helper(name: &str) -> Option<Source> {
    let table = include_str!("helpers.rs");
    let at = table.find(&format!("=> \"{name}\","))?;
    let line = &table[table[..at].rfind('\n').map_or(0, |end| end + 1)..at];
    let line = line.trim();
    if let Some(path) = line.strip_prefix("crate::") {
        let (module, function) = path.trim().rsplit_once("::")?;
        let signatures = [format!("fn {function}("), format!("fn {function}<")];
        return rust(&format!("{module}.rs"), signatures, "");
    }
    let method = line.strip_prefix("Context::")?.trim();
    let signatures = [format!("fn {method}("), format!("fn {method}<")];
    rust("context.rs", signatures, "    ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions_are_found_with_their_lines() {
        let code = "; é\n(define x 1)\n(begin (define (f a) a))\n(define-command \"go\" \"c\")\n\
             (define-command 'went 'c)\n(f x)";
        let found = definitions(code, Code::User("here"));
        let names: Vec<_> = found
            .iter()
            .map(|(name, source)| (name.as_str(), source.place.as_str()))
            .collect();
        assert_eq!(
            names,
            [
                ("x", "here, line 2"),
                ("f", "here, line 3"),
                ("go", "here, line 4"),
                ("went", "here, line 5")
            ]
        );
        assert_eq!(found[1].1.text, "(define (f a) a)");
    }

    #[test]
    fn a_core_command_s_function_is_found() {
        for name in ["self-insert-command", "forward-char", "isearch-exit"] {
            let source = core_command(name).unwrap();
            assert!(source.text.starts_with("fn "), "{}", source.text);
            assert!(source.text.ends_with("\n}"), "{}", source.text);
        }
        assert_eq!(core_command("no-such"), None);
    }

    #[test]
    fn a_helper_s_method_is_found() {
        let source = helper("set-buffer-text!").unwrap();
        assert!(source.text.contains("fn set_text("), "{}", source.text);
        assert!(source.text.ends_with('}'));
    }
}
