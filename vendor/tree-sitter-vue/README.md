# tree-sitter-vue

The C sources and licence of https://github.com/tree-sitter-grammars/tree-sitter-vue at
commit ce8011a414fdf8091f4e4071752efc376f4afb08, unchanged. Upstream's Rust binding is
written for tree-sitter 0.20, which cannot be built beside the workspace's 0.27, so this
copy has a binding of its own (`lib.rs`, `build.rs`, `Cargo.toml`), shaped like those of
the grammars on crates.io. Vyne's queries for it are in `crates/vyne-syntax/queries/vue`.
