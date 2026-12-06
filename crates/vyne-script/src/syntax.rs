//! Grammars as Scheme asks for them: loading one the user has compiled, building one
//! from its source, and adding to a grammar's queries. What there is lasts as long
//! as the program, and every buffer sees it. See `docs/features/syntax.md`.

use std::env;
use std::path::{Path, PathBuf};

use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::state_directory;
use vyne_syntax::{Kind, Source};

/// A path as written, with `~/` for the home directory.
pub(crate) fn path(written: &str) -> PathBuf {
    let home = written.strip_prefix("~/").zip(env::var_os("HOME"));
    match home {
        Some((rest, home)) => Path::new(&home).join(rest),
        None => PathBuf::from(written),
    }
}

/// Builds under a directory, or asks what was built there, then loads it.
fn built(
    directory: &str,
    name: &str,
    [from, revision, subdirectory]: [&str; 3],
    build: bool,
) -> Result<bool, String> {
    let directory = path(directory);
    if !directory.is_absolute() {
        return Err("there is no directory to build grammars in: set grammar-directory".to_owned());
    }
    // An address is left as it is.
    let from = path(from);
    let from = from.to_str().ok_or("the source is not a path or address")?;
    let source = Source {
        from,
        revision,
        subdirectory,
    };
    let found = match build {
        true => {
            vyne_syntax::watch_builds(crate::monitor::grammar_build, crate::monitor::forget);
            Some(vyne_syntax::install(&directory, name, source)?)
        }
        false => vyne_syntax::installed(&directory, name, source),
    };
    let Some(found) = found else {
        return Ok(false);
    };
    vyne_syntax::load(name, &found.library, None, &found.queries)?;
    Ok(true)
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn(
        "%load-grammar!",
        |name: String, library: String, queries: String, symbol: String| {
            let symbol = Some(symbol.as_str()).filter(|symbol| !symbol.is_empty());
            vyne_syntax::load(&name, &path(&library), symbol, &path(&queries))
        },
    );
    engine.register_fn(
        "%load-built-grammar!",
        |directory: String, name: String, from: String, revision: String, inside: String| {
            built(&directory, &name, [&from, &revision, &inside], false)
        },
    );
    engine.register_fn(
        "%install-grammar!",
        |directory: String, name: String, from: String, revision: String, inside: String| {
            built(&directory, &name, [&from, &revision, &inside], true).map(|_| ())
        },
    );
    engine.register_fn(
        "%add-syntax-query!",
        |name: String, kind: String, query: String| {
            let kind = match kind.as_str() {
                "highlights" => Kind::Highlights,
                "symbols" => Kind::Symbols,
                "objects" => Kind::Objects,
                "indents" => Kind::Indents,
                _ => {
                    return Err(format!(
                        "a query is for highlights, symbols, objects or indents, not {kind}"
                    ));
                }
            };
            vyne_syntax::add_query(&name, kind, &query)
        },
    );
    engine.register_fn("%catalogued-grammar", |name: String| {
        let found = vyne_syntax::catalogued(&name).map(|source| source.map(str::to_owned));
        found.map_or_else(Vec::new, Vec::from)
    });
    engine.register_fn("grammar-names", || {
        let names = vyne_syntax::names();
        names.into_iter().map(str::to_owned).collect::<Vec<_>>()
    });
    engine.register_fn("%default-grammar-directory", || {
        let directory = state_directory().map(|state| state.join("grammars"));
        let directory = directory.and_then(|path| path.into_os_string().into_string().ok());
        directory.unwrap_or_default()
    });
}
