//! The Scheme function reference in `docs/site/reference` is the one generated from
//! the functions' documentation. Run with `VYNE_BLESS=1` to write it.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use vyne_script::{Runtime, reference};

#[test]
fn the_reference_pages_are_current() {
    let runtime = Runtime::spawn(|_| {}).unwrap();
    let pages = reference(&runtime.documentation());
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/site/reference");
    if std::env::var_os("VYNE_BLESS").is_some() {
        fs::create_dir_all(&directory).unwrap();
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "md") {
                fs::remove_file(path).unwrap();
            }
        }
        for (name, page) in &pages {
            fs::write(directory.join(name), page).unwrap();
        }
    }
    let written: BTreeMap<String, String> = fs::read_dir(&directory)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            (name, fs::read_to_string(entry.path()).unwrap())
        })
        .collect();
    assert_eq!(
        written.keys().collect::<Vec<_>>(),
        pages.keys().collect::<Vec<_>>(),
        "run: VYNE_BLESS=1 cargo test -p vyne-script --test all reference::"
    );
    for (name, page) in &pages {
        assert_eq!(
            &written[name], page,
            "{name}: run VYNE_BLESS=1 cargo test -p vyne-script --test all reference::"
        );
    }
}
