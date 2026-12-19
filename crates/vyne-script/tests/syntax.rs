//! Grammars as scripts connect them to buffers.

use crate::common;

use vyne_core::{ChangeSet, Event, Origin, Selection, SelectionRange, Transaction};

use common::{A, Server, visit};

/// The grammar that parsed the buffer shown, if one did.
fn grammar(s: &Server) -> Option<&'static str> {
    let window = s.editor.session(A).unwrap().window();
    let open = s.editor.buffer(window.buffer).unwrap();
    open.tree().map(|tree| tree.language().name())
}

#[test]
fn a_file_s_mode_names_its_grammar() {
    let mut s = Server::new();
    assert_eq!(grammar(&s), Some("scheme"));
    for (path, expected) in [
        ("/a.rs", "rust"),
        ("/a.c", "c"),
        ("/a.h", "cpp"),
        ("/a.css", "css"),
        ("/a.diff", "diff"),
        ("/a.dart", "dart"),
        ("/COMMIT_EDITMSG", "gitcommit"),
        ("/a.go", "go"),
        ("/go.mod", "gomod"),
        ("/go.work", "gowork"),
        ("/a.mjs", "javascript"),
        ("/a.json", "json"),
        ("/a.jsonc", "jsonc"),
        ("/tsconfig.json", "jsonc"),
        ("/a.md", "markdown"),
        ("/a.py", "python"),
        ("/.zshrc", "bash"),
        ("/.env", "env"),
        ("/Cargo.toml", "toml"),
        ("/a.tsx", "tsx"),
        ("/a.ts", "typescript"),
        ("/a.vue", "vue"),
        ("/a.yml", "yaml"),
    ] {
        visit(&mut s, path, "x");
        s.settle();
        assert_eq!(grammar(&s), Some(expected), "{path}");
    }
    visit(&mut s, "/a.txt", "x");
    s.settle();
    assert_eq!(grammar(&s), None);
    // Every grammar built in has a mode, but for those only found within others.
    for name in vyne_syntax::names()
        .into_iter()
        .filter(|name| !matches!(*name, "markdown-inline" | "comment"))
    {
        let mode = match name {
            "bash" => "sh",
            "cpp" => "c++",
            "gitcommit" => "git-commit",
            "gomod" => "go-mod",
            "gowork" => "go-work",
            other => other,
        };
        let keys: Vec<String> = format!("{mode}-mode").chars().map(String::from).collect();
        s.run(&format!("M-x {} RET", keys.join(" ")));
        assert_eq!(grammar(&s), Some(name), "{mode}-mode");
    }
}

#[test]
fn a_pattern_over_names_links_a_grammar_whatever_the_mode() {
    let mut s = Server::new();
    s.eval(
        r#"(set-setting-for! (list 'pattern "\\.conf$") 'grammar "yaml")
           (set-setting-for! (list 'pattern "build\\.rs$") 'grammar "scheme")"#,
    )
    .unwrap();
    visit(&mut s, "/a.conf", "a: 1");
    s.settle();
    assert_eq!(grammar(&s), Some("yaml"));
    // Before the mode's own, for some of a mode's files.
    visit(&mut s, "/build.rs", "");
    s.settle();
    assert_eq!(grammar(&s), Some("scheme"));
    visit(&mut s, "/main.rs", "");
    s.settle();
    assert_eq!(grammar(&s), Some("rust"));
    // A second file of the same name is a buffer called more, which still counts.
    visit(&mut s, "/other/build.rs", "");
    s.settle();
    assert_eq!(grammar(&s), Some("scheme"));
    // One there is no grammar for has no tree.
    s.eval(r#"(set-setting-for! (list 'mode 'rust-mode) 'grammar "cobol")"#)
        .unwrap();
    visit(&mut s, "/main.rs", "");
    s.settle();
    assert_eq!(grammar(&s), None);
}

const CODE: &str = "struct A;\n\nimpl A {\n    fn b() { one(); }\n}\n\nfn c() { two(); }\n";

/// What is selected: the primary selection's text, and the line its cursor is on.
fn selected(s: &Server) -> (String, usize) {
    let text = s.text();
    let (anchor, head) = s.selection()[0];
    let line = text[..head].matches('\n').count();
    (text[anchor.min(head)..anchor.max(head)].to_owned(), line)
}

#[test]
fn symbols_are_listed_and_gone_to() {
    let mut s = Server::new();
    visit(&mut s, "/a.rs", CODE);
    s.run("M-g i f n SPC c RET");
    assert_eq!(selected(&s).1, 6);
    s.run("M-g i i m p l SPC A SPC / SPC f n SPC b RET");
    assert_eq!(selected(&s).1, 3, "{:?}", s.heard());
    // Those of a kind together, under a heading of it.
    s.run("C-u M-g i");
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    let mut groups: Vec<String> = prompt
        .candidates_from(0)
        .map(|candidate| candidate.group.clone())
        .collect();
    let listed = groups.len();
    groups.dedup();
    let mut kinds = groups.clone();
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(groups.len(), kinds.len(), "{groups:?}");
    assert!(
        listed > kinds.len() && !kinds.contains(&String::new()),
        "{kinds:?}"
    );
    s.run("C-g C-u M-g i s t r u c t RET");
    assert_eq!(selected(&s).1, 0);
    // A letter and a space leave the kinds that begin with it.
    s.run("M-g i f SPC");
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    let kinds = |one: &vyne_core::Candidate| one.narrow == "function";
    assert!(prompt.candidates_from(0).count() > 0);
    assert!(prompt.candidates_from(0).all(kinds));
    s.run("C-g");
    visit(&mut s, "/a.txt", "");
    s.run("M-g i");
    assert_eq!(s.heard().last().unwrap(), "This buffer has no syntax");
}

#[test]
fn parts_are_moved_over_selected_and_grown_to() {
    let mut s = Server::new();
    visit(&mut s, "/a.rs", CODE);
    s.run("M-g f");
    assert_eq!(selected(&s).1, 3);
    s.run("M-g f");
    assert_eq!(selected(&s).1, 6);
    s.run("M-g f");
    assert_eq!(s.heard(), ["No further function"]);
    s.run("M-g F");
    assert_eq!(selected(&s).1, 3);
    s.run("M-s a f");
    assert_eq!(selected(&s).0, "fn b() { one(); }");
    s.run("M-s a k");
    assert_eq!(selected(&s).0, "impl A {\n    fn b() { one(); }\n}");
    s.run("M-< M-s i f");
    assert_eq!(selected(&s).0, "one();");
    // A part chosen by name, from those the grammar names or captures.
    s.run("M-< M-s a o f u n c t i o n RET");
    assert_eq!(selected(&s).0, "fn b() { one(); }");
    s.run("M-> M-g [ c l a s s RET");
    assert_eq!(selected(&s).1, 2, "{:?}", s.heard());
    // Growing by the syntax, and back the same way.
    s.run("M-< M-g f C-= C-=");
    let (grown, _) = selected(&s);
    assert!(grown.len() > 2, "{grown}");
    s.run("C-=");
    s.run("C-M-=");
    assert_eq!(selected(&s).0, grown);
    // What is selected is a region, which can be killed.
    s.run("M-< M-s a k C-w");
    assert!(!s.text().contains("impl"), "{}", s.text());
}

#[test]
fn lines_are_commented_and_uncommented() {
    let mut s = Server::new();
    let code = "fn a() {\n    one();\n\n        two();\n}\n";
    visit(&mut s, "/a.rs", code);
    // One line, where the cursor stays beside the text it was on.
    s.run("C-n M-;");
    assert_eq!(s.text(), "fn a() {\n    // one();\n\n        two();\n}\n");
    s.run("M-;");
    assert_eq!(s.text(), code);
    // As many as the argument says, at the least indentation, past blank ones.
    s.run("M-< C-n C-u 3 M-;");
    assert_eq!(
        s.text(),
        "fn a() {\n    // one();\n\n    //     two();\n}\n"
    );
    s.run("M-< C-n C-u 3 M-;");
    assert_eq!(s.text(), code);
    // A region, made comments unless all of it is.
    s.run("M-< C-x h M-;");
    assert!(
        s.text().starts_with("// fn a() {\n//     one();"),
        "{}",
        s.text()
    );
    s.run("C-x h M-;");
    assert_eq!(s.text(), code);
    // The mark that leaves behind marks no region any more.
    s.run("M-< C-n M-;");
    assert_eq!(s.text(), "fn a() {\n    // one();\n\n        two();\n}\n");
    s.run("M-;");
    assert_eq!(s.text(), code);
    // One with a comment on each side, and a line with nothing on it.
    visit(&mut s, "/a.css", "  a {}\n/*b*/\n\n");
    s.run("M-;");
    assert_eq!(s.text(), "  /* a {} */\n/*b*/\n\n");
    s.run("M-; C-n M-;");
    assert_eq!(s.text(), "  a {}\nb\n\n");
    s.run("C-n M-;");
    assert_eq!(s.text(), "  a {}\nb\n/*  */\n");
    s.run("M-;");
    assert_eq!(s.text(), "  a {}\nb\n\n");
    visit(&mut s, "/a.json", "1");
    s.run("M-;");
    assert_eq!(s.heard(), ["This buffer has no comment syntax"]);
    assert_eq!(s.text(), "1");
}

#[test]
fn queries_are_added_to() {
    let mut s = Server::new();
    s.eval(r#"(syntax-query! 'yaml 'objects "(block_mapping_pair) @entry.around")"#)
        .unwrap();
    visit(&mut s, "/a.yml", "a: 1\nb: 2\n");
    s.run("M-g ] e n t r y RET");
    assert_eq!(selected(&s).1, 1);
    let refused = s.eval(r#"(syntax-query! 'yaml 'highlights "(nothing) @x")"#);
    assert!(refused.is_err());
    assert!(s.eval(r#"(syntax-query! 'yaml 'colours "")"#).is_err());
}

/// Run with `VYNE_TEST_GRAMMAR_SOURCE` set to the directory of a Scheme grammar's
/// source, such as the one of the `tree-sitter-scheme` crate: it builds it, so it
/// needs a C compiler.
#[test]
fn a_grammar_is_installed_from_a_directory_and_loaded_again() {
    let Ok(source) = std::env::var("VYNE_TEST_GRAMMAR_SOURCE") else {
        return;
    };
    let under = std::env::temp_dir().join(format!("vyne-installed-{}", std::process::id()));
    let mut s = Server::new();
    s.eval(&format!(
        "(set-setting! 'grammar-directory \"{}\")",
        under.display()
    ))
    .unwrap();
    let declare = format!("(grammar-source! 'scheme \"{source}\")");
    s.eval(&declare).unwrap();
    let done = |s: &Server| {
        let said = "Installed the grammar scheme";
        s.said.iter().any(|(_, line)| line.contains(said))
    };
    // A window that opens afterwards has it built.
    let session = vyne_core::SessionId(3);
    s.send(vyne_core::Event::SessionStarted { session, user: 3 });
    common::until(&mut s, done);
    assert!(under.join("scheme/built").is_file());
    // And it is built again when asked for.
    s.said.clear();
    let keys: String = format!("scheme {source}")
        .chars()
        .map(|c| {
            if c == ' ' {
                "SPC ".to_owned()
            } else {
                format!("{c} ")
            }
        })
        .collect();
    s.run(&format!("M-x i n s t a l l - g r a m m a r RET {keys}RET"));
    common::until(&mut s, done);
    // Built already, so declaring it loads it, and a source that is wrong says so.
    s.eval(&declare).unwrap();
    visit(&mut s, "/a.scm", "(define x \"y\")");
    assert_eq!(grammar(&s), Some("scheme"));
    let refused = s.eval(r#"(load-grammar! "scheme" "relative" "/tmp")"#);
    assert!(refused.is_err());
    std::fs::remove_dir_all(under).unwrap();
}

/// The text of the buffer shown.
fn text(s: &Server) -> String {
    let window = s.editor.session(A).unwrap().window();
    let open = s.editor.buffer(window.buffer).unwrap();
    open.buffer().text().to_string()
}

#[test]
fn lines_are_indented_by_the_syntax() {
    let mut s = Server::new();
    visit(&mut s, "/a.rs", "");
    // A line broken off, and the cursor left after its indentation.
    s.run("f n SPC f ( ) SPC { RET x ( 1 ) ; RET }");
    // The brace that closes it was typed with the first, and is gone to.
    assert_eq!(text(&s), "fn f() {\n    x(1);\n}");
    // TAB puts a line where it belongs, wherever in it the cursor is.
    s.run("TAB RET y");
    assert_eq!(text(&s), "fn f() {\n    x(1);\n}\ny");
    // A region, each line by the ones before it.
    visit(&mut s, "/b.rs", "fn f() {\nif a {\nb();\n\n}\n}\n");
    s.run("C-x h TAB");
    assert_eq!(text(&s), "fn f() {\n    if a {\n        b();\n\n    }\n}\n");
    // The mode's own step.
    visit(&mut s, "/a.ts", "");
    s.run("{ RET a");
    assert_eq!(text(&s), "{\n  a\n}");
    // Spaces left behind go.
    visit(&mut s, "/c.rs", "ab  cd");
    s.run("C-f C-f C-f RET");
    assert_eq!(text(&s), "ab\ncd");
    // Two cursors, each left after its own line's indentation.
    visit(&mut s, "/d.rs", "fn f() {a\nfn g() {b");
    let after = |at| SelectionRange::cursor(at);
    select(&mut s, vec![after(8), after(18)]);
    s.run("RET x");
    assert_eq!(text(&s), "fn f() {\n    xa\nfn g() {\n    xb");
    // Two whose stretches meet only break the line.
    visit(&mut s, "/e.rs", "{a  b");
    select(&mut s, vec![after(2), after(4)]);
    s.run("RET");
    assert_eq!(text(&s), "{a\n  \nb");
    // Without rules, with nothing typed in pairs and `smart-indent` off, and with an
    // argument, RET only breaks the line, and TAB adds a step of indentation.
    s.eval("(set-setting! 'smart-indent #f) (set-setting! 'auto-pairs \"\")")
        .unwrap();
    visit(&mut s, "/a.txt", "");
    s.run("a { RET TAB b C-u 2 RET");
    assert_eq!(text(&s), "a{\n    b\n\n");
    // With an argument, TAB types tabs themselves.
    s.run("C-u 2 TAB");
    assert_eq!(text(&s), "a{\n    b\n\n\t\t");
    // Where the indentation is the syntax, TAB adds a step.
    visit(&mut s, "/a.py", "def f():\n    pass\nx");
    s.run("C-n C-n TAB");
    assert_eq!(text(&s), "def f():\n    pass\n    x");
}

/// Puts several cursors in the buffer shown.
fn select(s: &mut Server, ranges: Vec<SelectionRange>) {
    let window = s.editor.session(A).unwrap().window();
    let buffer = window.buffer;
    let version = s.editor.buffer(buffer).unwrap().buffer().version();
    let transaction = Transaction {
        view: Some(window.view),
        selection: Selection::new(ranges, 0),
        ..Transaction::new(version, ChangeSet::default(), Origin::user(0))
    };
    s.send(Event::Edit {
        buffer,
        transaction,
    });
}

/// Which of a buffer's lines the window folds away.
fn hidden(s: &Server) -> Vec<usize> {
    let window = s.editor.session(A).unwrap().window();
    let hidden = s.editor.hidden(window);
    let lines = text(s).split('\n').count();
    (0..lines)
        .filter(|&line| hidden.holding(line).is_some())
        .collect()
}

#[test]
fn parts_are_folded_and_opened() {
    let mut s = Server::new();
    visit(
        &mut s,
        "/a.rs",
        "fn a() {\n    one();\n    two();\n}\n\nfn b() {\n    c();\n}",
    );
    // From within: the part that holds the cursor, which goes to the line shown.
    s.run("C-n C-c @ C-c");
    assert_eq!(hidden(&s), [1, 2]);
    assert_eq!(s.selection(), [(8, 8)]);
    // Moving over lines passes what is folded.
    s.run("C-n");
    assert_eq!(s.selection(), [(32, 32)]);
    s.run("C-p");
    assert_eq!(s.selection(), [(8, 8)]);
    // A fold moves with the text, and opens when the cursor goes into it.
    s.run("RET");
    assert_eq!(hidden(&s), [2, 3]);
    s.run("M-> M-< C-n C-e C-f");
    assert_eq!(hidden(&s), [] as [usize; 0]);
    // All the outermost at once, and again nothing.
    s.run("C-c @ C-M-h");
    assert_eq!(hidden(&s), [1, 2, 3, 7]);
    s.run("C-c @ C-M-s");
    assert_eq!(hidden(&s), [] as [usize; 0]);
    // The command that folds also opens.
    s.run("M-< C-n C-c @ C-c C-c @ C-c");
    assert_eq!(hidden(&s), [] as [usize; 0]);
    // Going to a line that is folded away opens its fold.
    s.run("C-c @ C-M-h M-g g 3 RET");
    assert_eq!(hidden(&s), [7]);
    // So does a search that finds something in one.
    s.run("M-< C-c @ C-M-h C-s o n e RET");
    assert_eq!(hidden(&s), [7]);
    // Scrolling, and a second window, which folds the same.
    s.run("C-c @ C-M-h C-v M-v C-l C-x 2 C-x o C-n");
    assert_eq!(hidden(&s), [1, 2, 3, 7]);
    visit(&mut s, "/a.txt", "a");
    s.run("C-c @ C-c");
    assert_eq!(s.heard().last().unwrap(), "Nothing to fold here");
}

/// The folds made by hand in the window, open or closed.
fn made(s: &Server) -> Vec<(usize, usize)> {
    s.editor.made_folds(s.editor.session(A).unwrap().window())
}

const NONE: [usize; 0] = [];

#[test]
fn lines_are_folded_by_hand() {
    let mut s = Server::new();
    visit(&mut s, "/a.txt", "a\nb\nc\nd\ne\nf\n");
    // The lines a region touches, but not one it ends at the start of.
    s.run("C-n C-SPC C-n C-n C-c @ C-r");
    assert_eq!((hidden(&s), made(&s)), (vec![2], vec![(1, 2)]));
    s.run("C-c @ C-M-d");
    assert_eq!((hidden(&s), made(&s)), (vec![], vec![]));
    s.run("M-< C-n C-SPC C-n C-n C-f C-c @ C-r");
    assert_eq!((hidden(&s), made(&s)), (vec![2, 3], vec![(1, 3)]));
    // The cursor is on the first line, and the region over.
    assert_eq!(s.selection(), [(3, 3)]);
    s.run("C-c @ C-d M-< C-u 3 C-c @ C-r");
    assert_eq!((hidden(&s), made(&s)), (vec![1, 2], vec![(0, 2)]));
    // More lines than there are: to the last, but not the empty one after it.
    s.run("C-c @ C-d M-< C-n C-n C-u 9 C-c @ C-r");
    assert_eq!((hidden(&s), made(&s)), (vec![3, 4, 5], vec![(2, 5)]));
    s.run("C-c @ C-M-d M-<");

    let one = "Nothing to fold: one line has none to hide under it";
    let refused = [
        (
            "C-c @ C-r",
            "Nothing to fold: select lines, or say how many with an argument",
        ),
        ("C-u 1 C-c @ C-r", one),
        ("C-u - 2 C-c @ C-r", one),
        ("C-SPC C-f C-c @ C-r", one),
        ("C-c @ C-d", "No fold made by hand here"),
        ("C-c @ C-M-d", "No folds made by hand in this window"),
    ];
    for (keys, said) in refused {
        s.run(keys);
        assert_eq!(s.heard().last().unwrap(), said, "{keys}");
        assert_eq!((hidden(&s), made(&s)), (vec![], vec![]), "{keys}");
    }
}

#[test]
fn a_fold_made_by_hand_is_remembered_as_its_text_is_edited() {
    let mut s = Server::new();
    visit(&mut s, "/a.txt", "a\nb\nc\nd\ne\nf");
    s.run("C-n C-u 3 C-c @ C-r");
    assert_eq!(hidden(&s), [2, 3]);
    // Opened, it closes again from any of its lines.
    s.run("C-c @ C-c");
    assert_eq!(hidden(&s), NONE);
    s.run("C-n C-n C-c @ C-c");
    assert_eq!(hidden(&s), [2, 3]);
    // A search that ends in it opens it, as does going to a line of it.
    s.run("M-< C-s d RET");
    assert_eq!((hidden(&s), made(&s)), (vec![], vec![(1, 3)]));
    s.run("C-c @ C-c M-g g 3 RET");
    assert_eq!((hidden(&s), made(&s)), (vec![], vec![(1, 3)]));
    // Lines added above it, under its first and after its last.
    s.run("M-< RET");
    assert_eq!(made(&s), [(2, 4)]);
    s.run("M-g g 3 RET C-e RET");
    assert_eq!(made(&s), [(2, 5)]);
    s.run("M-g g 7 RET RET");
    assert_eq!(
        (text(&s), made(&s)),
        ("\na\nb\n\nc\nd\n\ne\nf".to_owned(), vec![(2, 5)])
    );
    // Its last line taken away, and its first: what is left is still folded.
    s.run("M-g g 6 RET C-k C-k");
    assert_eq!(
        (text(&s), made(&s)),
        ("\na\nb\n\nc\n\ne\nf".to_owned(), vec![(2, 4)])
    );
    s.run("C-/ C-/");
    assert_eq!(text(&s), "\na\nb\n\nc\nd\n\ne\nf");
    s.run("M-g g 3 RET C-k C-k C-c @ C-c");
    assert_eq!(
        (text(&s), hidden(&s)),
        ("\na\n\nc\nd\n\ne\nf".to_owned(), vec![3])
    );
    // Lines joined and parted again by undoing it are folded as they were.
    s.run("C-c @ C-M-d M-g g 2 RET C-u 2 C-c @ C-r C-c @ C-c");
    assert_eq!(made(&s), [(1, 2)]);
    s.run("C-e C-d");
    assert_eq!(made(&s), []);
    s.run("C-/");
    assert_eq!(made(&s), [(1, 2)]);
    // All of it gone, the fold is too, and undoing that does not bring it back.
    s.run("M-g g 2 RET C-SPC C-n C-n C-w");
    assert_eq!(made(&s), []);
    s.run("C-/");
    assert_eq!(
        (text(&s), made(&s)),
        ("\na\n\nc\nd\n\ne\nf".to_owned(), vec![])
    );
}

#[test]
fn folds_made_by_hand_lie_within_and_across_others() {
    let mut s = Server::new();
    visit(
        &mut s,
        "/a.rs",
        "fn a() {\n    one();\n    two();\n    three();\n}\n\nfn b() {\n    c();\n}",
    );
    // Around a part that is closed, which is so still once it is opened.
    s.run("C-c @ C-c");
    assert_eq!(hidden(&s), [1, 2, 3]);
    s.run("C-u 7 C-c @ C-r");
    assert_eq!(hidden(&s), [1, 2, 3, 4, 5, 6]);
    s.run("C-c @ C-c");
    assert_eq!(hidden(&s), [1, 2, 3]);
    s.run("C-c @ C-c");
    assert_eq!(hidden(&s), NONE);
    // Within both, and the smallest that holds the cursor is what closes.
    s.run("M-g g 2 RET C-u 2 C-c @ C-r C-c @ C-c");
    assert_eq!((hidden(&s), made(&s)), (vec![], vec![(0, 6), (1, 2)]));
    s.run("C-n C-c @ C-c");
    assert_eq!(hidden(&s), [2]);
    // The part is the smaller of two that start on a line.
    s.run("M-< C-c @ C-c");
    assert_eq!(hidden(&s), [1, 2, 3]);
    s.run("C-c @ C-c");
    assert_eq!(hidden(&s), [2]);
    // All of them, one level of them, and none; none is forgotten.
    s.run("C-c @ C-M-h");
    assert_eq!(hidden(&s), [1, 2, 3, 4, 5, 6, 7]);
    s.run("M-< C-c @ C-c");
    assert_eq!(hidden(&s), [1, 2, 3, 7]);
    s.run("C-c @ C-M-s");
    assert_eq!((hidden(&s), made(&s)), (vec![], vec![(0, 6), (1, 2)]));
    // Two that share only some lines are each their own.
    s.run("C-c @ C-M-d M-< C-u 3 C-c @ C-r C-c @ C-c C-n C-n C-u 4 C-c @ C-r");
    assert_eq!(
        (hidden(&s), made(&s)),
        (vec![3, 4, 5], vec![(0, 2), (2, 5)])
    );
    s.run("M-< C-u 3 C-c @ C-r");
    assert_eq!(hidden(&s), [1, 2, 3, 4, 5]);
    s.run("C-c @ C-c");
    assert_eq!(hidden(&s), [3, 4, 5]);
    // A last line that others are folded under has them with it.
    s.run("C-c @ C-M-s C-c @ C-M-d M-g g 3 RET C-u 2 C-c @ C-r M-< C-u 3 C-c @ C-r");
    assert_eq!(made(&s), [(0, 3), (2, 3)]);
    // Forgetting one shows its lines and leaves the other.
    s.run("C-c @ C-d");
    assert_eq!((hidden(&s), made(&s)), (vec![3], vec![(2, 3)]));
    s.run("C-c @ C-d");
    assert_eq!(s.heard().last().unwrap(), "No fold made by hand here");
    s.run("C-c @ C-M-d");
    assert_eq!((hidden(&s), made(&s)), (vec![], vec![]));
}

#[test]
fn a_window_split_from_another_has_its_folds_made_by_hand() {
    let mut s = Server::new();
    visit(&mut s, "/a.txt", "a\nb\nc\nd\ne");
    s.run("C-u 2 C-c @ C-r M-g g 4 RET C-u 2 C-c @ C-r C-c @ C-c C-x 2 C-x o");
    assert_eq!((hidden(&s), made(&s)), (vec![1], vec![(0, 1), (3, 4)]));
    // From then on each is its own window's.
    s.run("C-c @ C-M-d");
    assert_eq!((hidden(&s), made(&s)), (vec![], vec![]));
    s.run("C-x o");
    assert_eq!((hidden(&s), made(&s)), (vec![1], vec![(0, 1), (3, 4)]));
    s.run("C-n C-c @ C-c");
    assert_eq!(hidden(&s), [1, 4]);
}

#[test]
fn fold_cycle_goes_from_all_folded_to_one_level_to_all_open() {
    let mut s = Server::new();
    visit(
        &mut s,
        "/a.rs",
        "fn a() {\n    if x {\n        y();\n    }\n}\n\nfn b() {\n    c();\n}",
    );
    s.run("C-c @ C-M-c");
    assert_eq!(hidden(&s), [1, 2, 3, 7]);
    s.run("C-c @ C-M-c");
    assert_eq!(hidden(&s), [2]);
    s.run("C-c @ C-M-c");
    assert_eq!(hidden(&s), [] as [usize; 0]);
    // From a state of its own, everything is folded first.
    s.run("M-> C-p C-c @ C-c");
    assert_eq!(hidden(&s), [7]);
    s.run("C-c @ C-M-c");
    assert_eq!(hidden(&s), [1, 2, 3, 7]);
}

#[test]
fn a_diff_is_folded_to_its_headings() {
    let mut s = Server::new();
    // Two files, the first with two changed parts.
    visit(
        &mut s,
        "/a.diff",
        "▾ a  ▎1\n▾ line 1\n x\n▾ lines 5–6   fn f\n y\n▾ b  ▎1\n▾ line 2\n z\n",
    );
    let hidden = |s: &Server| -> Vec<usize> {
        let window = s.editor.session(A).unwrap().window();
        let hidden = s.editor.hidden(window);
        (0..8).filter(|&line| hidden.shown(line) != line).collect()
    };
    // A changed part, from a line within it, and again to show it.
    s.run("C-n C-n M-x t o g g l e - d i f f - s e c t i o n RET");
    assert_eq!(hidden(&s), [2]);
    s.run("M-x t o g g l e - d i f f - s e c t i o n RET");
    assert_eq!(hidden(&s), [0; 0]);
    // A whole file from its heading.
    s.run("M-< M-x t o g g l e - d i f f - s e c t i o n RET");
    assert_eq!(hidden(&s), [1, 2, 3, 4]);
    // Anything folded is shown, and then every changed part is folded.
    s.run("M-x t o g g l e - d i f f - c o m p a c t RET");
    assert_eq!(hidden(&s), [0; 0]);
    s.run("M-x t o g g l e - d i f f - c o m p a c t RET");
    assert_eq!(hidden(&s), [2, 4, 7]);
    // A click on a heading.
    let window = s.editor.session(A).unwrap().window().id;
    s.send(vyne_core::Event::Lens {
        session: A,
        window,
        line: 3,
    });
    s.settle();
    assert_eq!(hidden(&s), [2, 7]);
}

#[test]
fn the_changed_parts_of_a_diff_are_gone_to_in_turn() {
    let mut s = Server::new();
    // As `diff -u` writes them and as Vyne does; a heading within a line starts nothing.
    visit(
        &mut s,
        "/a.diff",
        "x @@ y\n@@ -1 +1 @@\n-a\n▾ lines 9–9\n+b\n",
    );
    for (keys, at) in [("M-n", 7), ("M-n", 22), ("M-n", 7), ("M-p", 22), ("M-p", 7)] {
        s.run(keys);
        assert_eq!(s.selection(), [(at, at)], "{keys}");
    }
    visit(&mut s, "/b.diff", "none\n");
    s.run("M-n");
    assert_eq!(s.heard().last().unwrap(), "No differences in this buffer");
}

#[test]
fn helix_s_languages_have_modes_and_grammars() {
    let mut s = Server::new();
    // One whose grammar is built in uses it.
    visit(&mut s, "/a.rkt", "(define x 1)");
    assert_eq!(grammar(&s), Some("scheme"));
    // Others name a grammar of the catalogue, there to be built.
    s.command(
        "say-grammar",
        "C-t",
        "(message! cx (buffer-setting cx 'grammar))",
    );
    for (path, mode, expected) in [
        ("/a.zig", "zig-mode", "zig"),
        ("/a.ex", "elixir-mode", "elixir"),
        ("/index.html", "html-mode", "html"),
        ("/Dockerfile", "dockerfile-mode", "dockerfile"),
    ] {
        visit(&mut s, path, "x");
        s.heard();
        s.run("C-t");
        assert_eq!(s.heard(), [expected], "{path}");
        let window = s.editor.session(common::A).unwrap().window();
        let open = s.editor.buffer(window.buffer).unwrap();
        assert_eq!(open.modes().major.as_deref(), Some(mode), "{path}");
        assert!(s.eval(&format!("(%grammar-source \"{expected}\")")).is_ok());
    }
    s.command(
        "say-source",
        "C-t",
        "(message! cx (car (%grammar-source \"zig\")))",
    );
    s.heard();
    s.run("C-t");
    assert_eq!(
        s.heard(),
        ["https://github.com/tree-sitter-grammars/tree-sitter-zig"]
    );
}

/// A grammar of the catalogue built before is loaded when a file of it is opened.
/// VYNE_TEST_CATALOGUE_GRAMMARS names where `every_grammar_of_the_catalogue` built
/// them; the test does nothing without.
#[test]
fn a_catalogued_grammar_built_before_is_loaded_for_its_file() {
    let Ok(under) = std::env::var("VYNE_TEST_CATALOGUE_GRAMMARS") else {
        return;
    };
    let mut s = Server::new();
    s.eval(&format!("(set-setting! 'grammar-directory \"{under}\")"))
        .unwrap();
    visit(&mut s, "/a.zig", "const x = 1;\n");
    s.settle();
    assert_eq!(grammar(&s), Some("zig"));
}

/// A file whose grammar is not built has it built beside the editor, and is then
/// parsed by it. VYNE_TEST_CATALOGUE_GRAMMARS is as above; the source is taken
/// from the copy there, so nothing is fetched.
#[test]
fn a_file_s_grammar_is_built_when_it_is_opened() {
    let Ok(built) = std::env::var("VYNE_TEST_CATALOGUE_GRAMMARS") else {
        return;
    };
    // A grammar no other test loads: one loaded lasts as long as the process.
    let under = std::env::temp_dir().join(format!("vyne-fetched-{}", std::process::id()));
    let mut s = Server::new();
    s.eval(&format!(
        "(set-setting! 'grammar-directory \"{}\")
         (set-setting! 'grammar-fetching #t)
         (set! %grammar-sources (hash-insert %grammar-sources \"gleam\" (list \"{built}/gleam/source\" \"\" \"\")))",
        under.display()
    ))
    .unwrap();
    visit(&mut s, "/a.gleam", "pub fn main() { 1 }\n");
    common::until(&mut s, |s| {
        s.said
            .iter()
            .any(|(_, line)| line.contains("Installed the grammar gleam"))
    });
    s.settle();
    assert_eq!(grammar(&s), Some("gleam"));
    std::fs::remove_dir_all(under).unwrap();
}

#[test]
fn yank_reindented_fits_what_was_put_to_the_code_around_it() {
    let mut s = Server::new();
    visit(
        &mut s,
        "/a.rs",
        "fn a() {\n        x();\n        y();\n}\nfn b() {\n    \n}",
    );
    // Kill the two lines, which a yank in the other function then puts back.
    s.run("C-n C-SPC C-n C-n C-w M-> C-p C-e M-x y a n k - r e i n d e n t e d RET");
    assert_eq!(text(&s), "fn a() {\n}\nfn b() {\n    x();\n    y();\n\n}");
}
