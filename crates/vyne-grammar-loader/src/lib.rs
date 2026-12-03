//! Grammars that the user supplies: fetching and compiling one, and opening the
//! library that is made. Opening is the one part of Vyne with unsafe code: what such
//! a library does cannot be checked, and it runs with all of the user's
//! permissions. See `docs/decisions/0019-loading-grammars.md`.

use std::path::Path;

use libloading::Library;
use tree_sitter_language::LanguageFn;

mod install;

pub use install::{Installed, Source, install, installed, watch_builds};

/// The function of a grammar's library that gives its parser.
type Parser = unsafe extern "C" fn() -> *const ();

/// Opens the library at an absolute path and finds the function of the name given,
/// such as `tree_sitter_zig`. The library stays loaded for as long as the program
/// runs, as the parser is a part of it; opening the same path again gives the one
/// loaded already, even if the file has changed since.
pub fn open(library: &Path, symbol: &str) -> Result<LanguageFn, String> {
    // A bare name would be looked for wherever the system keeps libraries.
    if !library.is_absolute() {
        let named = library.display();
        return Err(format!(
            "a grammar's library is named by its whole path, not {named}"
        ));
    }
    // SAFETY: none that can be checked here. Loading a library runs its code, and the
    // symbol is taken to be a Tree-sitter parser's function. The user asked for this
    // file by its whole path, and the library is never unloaded, so the function
    // stays good.
    #[allow(unsafe_code)]
    unsafe {
        let opened = Library::new(library).map_err(|error| error.to_string())?;
        let found = opened.get::<Parser>(symbol.as_bytes());
        let parser = *found.map_err(|error| error.to_string())?;
        std::mem::forget(opened);
        Ok(LanguageFn::from_raw(parser))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_a_grammar_is_refused() {
        let refused = |path: &str| open(Path::new(path), "tree_sitter_none").err().unwrap();
        assert!(refused("libnone.dylib").contains("whole path"));
        assert!(!refused("/nowhere/libnone.dylib").is_empty());
    }
}
