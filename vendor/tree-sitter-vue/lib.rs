//! The Vue grammar's parser, as a `LanguageFn`.

use tree_sitter_language::LanguageFn;

extern "C" {
    fn tree_sitter_vue() -> *const ();
}

/// The Vue grammar.
pub const LANGUAGE: LanguageFn = unsafe { LanguageFn::from_raw(tree_sitter_vue) };
