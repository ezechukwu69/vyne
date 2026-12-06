//! The grammars Vyne knows of but does not compile in: where each one's source is,
//! to be fetched and built when it is first wanted, and the queries it is given,
//! which are Helix's. `scripts/helix-catalogue.py` writes the table.

mod table;

/// A grammar of the catalogue.
pub(crate) struct Catalogued {
    pub(crate) name: &'static str,
    /// A Git repository's address.
    pub(crate) from: &'static str,
    pub(crate) revision: &'static str,
    /// Where in the repository the grammar is, if not at its top.
    pub(crate) subdirectory: &'static str,
    /// Each query file, by name, with what it holds.
    pub(crate) queries: &'static [(&'static str, &'static str)],
}

impl Catalogued {
    pub(crate) fn query(&self, file: &str) -> Option<&'static str> {
        let found = self.queries.iter().find(|(name, _)| *name == file);
        found.map(|(_, text)| *text)
    }
}

pub(crate) fn find(name: &str) -> Option<&'static Catalogued> {
    table::CATALOGUE.iter().find(|entry| entry.name == name)
}

/// Where a grammar of the catalogue comes from: its repository, revision and the
/// directory within it.
pub fn catalogued(name: &str) -> Option<[&'static str; 3]> {
    find(name).map(|entry| [entry.from, entry.revision, entry.subdirectory])
}

/// The names of the grammars of the catalogue.
pub fn catalogue() -> impl Iterator<Item = &'static str> {
    table::CATALOGUE.iter().map(|entry| entry.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_grammar_has_a_source_and_highlights_but_one() {
        for entry in table::CATALOGUE {
            assert!(entry.from.starts_with("https://"), "{}", entry.name);
            assert!(!entry.revision.is_empty(), "{}", entry.name);
            // Helix has none for these: their sources' own are used.
            let highlights = entry.query("highlights.scm").is_some();
            let own = ["drools", "idris"].contains(&entry.name);
            assert!(highlights || own, "{}", entry.name);
            assert!(
                crate::language(entry.name).is_none(),
                "{} is built in",
                entry.name
            );
        }
    }

    /// Fetches and compiles every grammar of the catalogue, which takes long and needs
    /// the network, `git` and a C compiler, then loads each with its queries. Run it
    /// with `cargo test -p vyne-syntax every_grammar -- --ignored`; VYNE_GRAMMARS names
    /// where they are built, kept between runs.
    #[test]
    #[ignore = "fetches and compiles every grammar of the catalogue"]
    fn every_grammar_of_the_catalogue_builds_and_its_queries_compile() {
        let under = std::env::var_os("VYNE_GRAMMARS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("vyne-catalogue-grammars"));
        let names: Vec<&str> = catalogue().collect();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let failed = std::sync::Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    loop {
                        let at = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(name) = names.get(at) else { break };
                        if let Err(why) = build_and_load(&under, name) {
                            eprintln!("{name}: {why}");
                            failed.lock().unwrap().push(format!("{name}: {why}"));
                        }
                    }
                });
            }
        });
        let failed = failed.into_inner().unwrap();
        assert!(
            failed.is_empty(),
            "{} of {} failed:\n{}",
            failed.len(),
            names.len(),
            failed.join("\n")
        );
    }

    fn build_and_load(under: &std::path::Path, name: &str) -> Result<(), String> {
        let [from, revision, subdirectory] = catalogued(name).unwrap();
        let source = crate::Source {
            from,
            revision,
            subdirectory,
        };
        let found = match crate::installed(under, name, source) {
            Some(found) => found,
            None => crate::install(under, name, source)?,
        };
        crate::load(name, &found.library, None, &found.queries)?;
        let language = crate::language(name).ok_or("not loaded")?;
        for file in ["injections.scm", "textobjects.scm"] {
            if let Some(text) = find(name).and_then(|entry| entry.query(file)) {
                tree_sitter::Query::new(language.grammar(), text)
                    .map_err(|error| format!("{file}: {error}"))?;
            }
        }
        Ok(())
    }
}
