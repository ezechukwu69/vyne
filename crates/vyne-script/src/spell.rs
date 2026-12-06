//! Spelling: Hunspell dictionaries read once and kept, words found and suggested for,
//! and the personal dictionary kept in the state directory. Which text is checked, and
//! when, is Scheme's: see `docs/features/spelling.md`.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use spellbook::Dictionary;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;
use vyne_core::state_directory;

/// The language whose files come with Vyne.
const BUNDLED: &str = "en_US";
const AFF: &str = include_str!("../dictionaries/en_US.aff");
const DIC: &str = include_str!("../dictionaries/en_US.dic");
/// The most words one call checks, which a window's worth of text is far under, and the
/// most suggestions and bytes of a dictionary file.
const WORDS: usize = 3000;
const SUGGESTIONS: usize = 9;
const FILE: u64 = 64 * 1024 * 1024;
const PERSONAL: &str = "personal-dictionary.txt";

struct Spelling {
    /// The dictionaries read, by the language as it was asked for.
    dictionaries: BTreeMap<String, Dictionary>,
    /// The words the user added, kept in a file, and those ignored until Vyne stops.
    personal: Option<BTreeSet<String>>,
    ignored: BTreeSet<String>,
}

static SPELLING: Mutex<Spelling> = Mutex::new(Spelling {
    dictionaries: BTreeMap::new(),
    personal: None,
    ignored: BTreeSet::new(),
});

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("%spell-check", check);
    engine.register_fn("%spell-suggest", suggest);
    engine.register_fn("%spell-add-word!", add);
    engine.register_fn("%spell-ignore-word!", |word: String| {
        lock().ignored.insert(word);
    });
}

fn lock() -> std::sync::MutexGuard<'static, Spelling> {
    SPELLING.lock().unwrap_or_else(PoisonError::into_inner)
}

fn personal_file() -> Result<std::path::PathBuf, String> {
    let state = state_directory().ok_or("there is no state directory to keep words in")?;
    Ok(state.join(PERSONAL))
}

/// The personal words, read the first time, and the dictionary of a language, read the
/// first time it is asked for.
fn ensure(spelling: &mut Spelling, language: &str) -> Result<(), String> {
    if spelling.personal.is_none() {
        let words = personal_file()
            .ok()
            .and_then(|file| fs::read_to_string(file).ok());
        let words = words.unwrap_or_default();
        let words = words.lines().map(str::trim).filter(|word| !word.is_empty());
        spelling.personal = Some(words.map(str::to_owned).collect());
    }
    if !spelling.dictionaries.contains_key(language) {
        let mut read = load(language)?;
        for word in spelling.personal.iter().flatten() {
            let _ = read.add(word);
        }
        spelling.dictionaries.insert(language.to_owned(), read);
    }
    Ok(())
}

/// A dictionary: Vyne's own, or the `.aff` and `.dic` beside each other that a path names,
/// with or without one of those endings.
fn load(language: &str) -> Result<Dictionary, String> {
    let (aff, dic) = if language == BUNDLED {
        (Cow::Borrowed(AFF), Cow::Borrowed(DIC))
    } else {
        let base = crate::syntax::path(language);
        let base = base.to_string_lossy().into_owned();
        let base = base
            .strip_suffix(".aff")
            .or_else(|| base.strip_suffix(".dic"))
            .unwrap_or(&base)
            .to_owned();
        let read = |ending: &str| {
            let file = format!("{base}.{ending}");
            let size = fs::metadata(&file).map_or(0, |found| found.len());
            if size > FILE {
                return Err(format!("{file} is larger than {FILE} bytes"));
            }
            fs::read_to_string(&file).map_err(|error| format!("cannot read {file}: {error}"))
        };
        (Cow::Owned(read("aff")?), Cow::Owned(read("dic")?))
    };
    Dictionary::new(&aff, &dic)
        .map_err(|error| format!("cannot use the dictionary {language}: {error}"))
}

/// Whether a word is left unchecked: those that are not plain words, such as the parts
/// of names written in code and of paths, and acronyms.
fn skipped(word: &str, before: [Option<char>; 2], after: [Option<char>; 2]) -> bool {
    let joined =
        |next: Option<char>| next.is_some_and(|c| c.is_ascii_digit() || "_/\\@#$%".contains(c));
    let dotted = |near: Option<char>, other: Option<char>| {
        near == Some('.') && other.is_some_and(char::is_alphanumeric)
    };
    let scoped = |near: Option<char>, other: Option<char>| near == Some(':') && other == Some(':');
    let mut letters = word.chars();
    let mixed = letters.next().is_some() && letters.any(char::is_uppercase);
    word.chars().count() < 2
        || mixed
        || joined(before[0])
        || joined(after[0])
        || dotted(before[0], before[1])
        || dotted(after[0], after[1])
        || scoped(before[0], before[1])
        || scoped(after[0], after[1])
}

/// The words of a text, each with where it starts and ends, and the two characters on
/// each side of it.
fn words(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let at = |index: Option<usize>| index.and_then(|index| chars.get(index)).map(|&(_, c)| c);
    let mut found = Vec::new();
    let mut from = 0;
    while from < chars.len() {
        if !chars[from].1.is_alphabetic() {
            from += 1;
            continue;
        }
        let mut to = from;
        while to < chars.len() {
            let c = chars[to].1;
            let inside =
                matches!(c, '\'' | '’' | '-') && at(Some(to + 1)).is_some_and(char::is_alphabetic);
            if !(c.is_alphabetic() || inside) {
                break;
            }
            to += 1;
        }
        let start = chars[from].0;
        let end = chars.get(to).map_or(text.len(), |&(at, _)| at);
        let word = &text[start..end];
        let before = [at(from.checked_sub(1)), at(from.checked_sub(2))];
        let after = [at(Some(to)), at(Some(to + 1))];
        if !skipped(word, before, after) {
            found.push((start, end));
        }
        from = to;
    }
    found
}

/// The stretches of a text, within the pairs of scopes if there are any, where a word is
/// not in the dictionary, as starts and ends in a flat list. Words past the most one
/// call checks are left alone.
fn check(language: String, text: String, scopes: Vec<usize>) -> Result<Vec<usize>, String> {
    let mut guard = lock();
    let spelling = &mut *guard;
    ensure(spelling, &language)?;
    let read = &spelling.dictionaries[&language];
    let whole = [0, text.len()];
    let scopes = if scopes.is_empty() {
        &whole[..]
    } else {
        &scopes[..]
    };
    let (mut wrong, mut checked) = (Vec::new(), 0);
    for scope in scopes.as_chunks::<2>().0 {
        let Some(part) = text.get(scope[0]..scope[1].min(text.len())) else {
            continue;
        };
        for (start, end) in words(part) {
            checked += 1;
            if checked > WORDS {
                return Ok(wrong);
            }
            let word = &part[start..end];
            if !read.check(word)
                && !spelling.ignored.contains(word)
                && !spelling.ignored.contains(&word.to_lowercase())
            {
                wrong.extend([scope[0] + start, scope[0] + end]);
            }
        }
    }
    Ok(wrong)
}

/// What a word may have been meant as, best first.
fn suggest(language: String, word: String) -> Result<Vec<String>, String> {
    let mut guard = lock();
    ensure(&mut guard, &language)?;
    let read = &guard.dictionaries[&language];
    let mut found = Vec::new();
    read.suggest(&word, &mut found);
    found.truncate(SUGGESTIONS);
    Ok(found)
}

/// Keeps a word in the personal dictionary, and in every dictionary read.
fn add(word: String) -> Result<(), String> {
    let word = word.trim();
    if word.is_empty() || word.len() > 100 || word.contains(|c: char| c.is_whitespace() || c == '/')
    {
        return Err(format!("{word:?} is not a word to keep"));
    }
    let mut guard = lock();
    let spelling = &mut *guard;
    // The words are read before one is added to them.
    ensure(spelling, BUNDLED)?;
    if spelling
        .personal
        .get_or_insert_default()
        .insert(word.to_owned())
    {
        let file = personal_file()?;
        let said = |error: std::io::Error| format!("cannot write {}: {error}", file.display());
        fs::create_dir_all(file.parent().unwrap_or(Path::new("."))).map_err(said)?;
        let mut kept = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
            .map_err(said)?;
        writeln!(kept, "{word}").map_err(said)?;
    }
    for read in spelling.dictionaries.values_mut() {
        let _ = read.add(word);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong(text: &str, scopes: Vec<usize>) -> Vec<String> {
        let found = check(BUNDLED.to_owned(), text.to_owned(), scopes).unwrap();
        found
            .chunks(2)
            .map(|at| text[at[0]..at[1]].to_owned())
            .collect()
    }

    #[test]
    fn plurals_and_verb_forms_are_right_and_mistakes_are_found() {
        assert_eq!(
            wrong("cats running edited files", vec![]),
            Vec::<String>::new()
        );
        assert_eq!(wrong("The quik brown fox, don't it", vec![]), ["quik"]);
    }

    #[test]
    fn what_is_not_a_plain_word_is_left_alone() {
        let text = "snake_case camelCase HTTP file.rs std::fmt a/b x2 e.g. foo@bar speling.";
        assert_eq!(wrong(text, vec![]), ["speling"]);
    }

    #[test]
    fn only_the_scopes_are_checked_and_offsets_are_the_texts() {
        let text = "zzzq here zzzr";
        assert_eq!(wrong(text, vec![10, 14]), ["zzzr"]);
        let found = check(BUNDLED.to_owned(), text.to_owned(), vec![10, 14]).unwrap();
        assert_eq!(found, [10, 14]);
    }

    #[test]
    fn a_word_suggests_what_it_may_have_meant() {
        assert!(
            suggest(BUNDLED.to_owned(), "speling".to_owned())
                .unwrap()
                .contains(&"spelling".to_owned())
        );
    }

    #[test]
    fn an_ignored_word_is_not_found_wrong() {
        lock().ignored.insert("blorptest".to_owned());
        assert!(wrong("blorptest", vec![]).is_empty());
    }
}
