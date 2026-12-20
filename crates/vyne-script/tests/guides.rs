//! The code shown to users to copy does what it says.

use crate::common;

use common::*;

/// The blocks of Scheme in a page.
fn blocks(page: &str) -> Vec<&str> {
    page.split("```scheme\n")
        .skip(1)
        .map(|rest| rest.split("```").next().expect("a block ends"))
        .collect()
}

#[test]
fn the_code_of_the_guide_to_live_changes_runs_as_a_buffer() {
    let mut s = Server::new();
    let blocks = blocks(include_str!("../../../docs/site/live.md"));
    assert!(blocks.len() >= 7, "{blocks:?}");
    // So that a block that fails would be seen to.
    s.open(A, "/broken.scm", "(no-such-function)");
    s.heard();
    s.run("C-c C-b");
    let said = s.heard();
    assert!(said.iter().any(|said| said.starts_with("eval")), "{said:?}");
    for (number, block) in blocks.into_iter().enumerate() {
        s.open(A, &format!("/block{number}.scm"), block);
        s.heard();
        s.run("C-c C-b");
        let said = s.heard();
        assert!(
            !said.iter().any(|said| said.starts_with("eval")),
            "{block}\n{said:?}"
        );
    }
}

#[test]
fn the_starting_init_file_holds_the_defaults_and_its_examples_run() {
    let file = include_str!("../../vyne-server/src/starter-init.scm");
    let mut s = Server::new();
    let expected = file.replace("(set-setting! ", "(%expect ");
    s.eval(&format!(
        "(define (%expect name value)
           (unless (equal? (setting name) value) (error \"not the default:\" name value)))
         {expected}"
    ))
    .unwrap();
    s.eval(file).unwrap();
    let examples: Vec<&str> = file
        .lines()
        .filter_map(|line| line.strip_prefix(";; ("))
        .collect();
    assert_eq!(examples.len(), 8);
    for example in examples {
        s.eval(&format!("({example}")).unwrap();
    }
}

#[test]
fn the_command_in_the_windows_guide_shows_the_messages_beside() {
    let mut s = Server::new();
    for block in blocks(include_str!("../../../docs/site/windows.md")) {
        s.eval(block).unwrap();
    }
    s.heard();
    s.run("M-x m e s s a g e s - b e s i d e RET");
    assert_eq!(s.heard(), Vec::<String>::new());
    let session = s.editor.session(A).unwrap();
    assert_eq!(session.windows().count(), 2);
    let shown = s.editor.buffer(session.window().buffer).unwrap();
    assert_eq!(shown.name(), "*messages*");
}

#[test]
fn the_rules_of_the_display_rules_guide_are_taken() {
    let mut s = Server::new();
    let page = include_str!("../../../docs/site/display-rules.md");
    let blocks = blocks(page);
    assert_eq!(blocks.len(), 7, "{blocks:?}");
    s.send(vyne_core::Event::Viewport {
        session: A,
        rows: 20,
    });
    s.eval(blocks[0]).unwrap();
    s.run("C-h b");
    assert_eq!(s.editor.session(A).unwrap().windows().count(), 2);
    // The panel and the popups.
    for block in &blocks[1..] {
        s.eval(block).unwrap();
    }
    s.run("C-x 1 C-h b");
    assert!(s.editor.session(A).unwrap().floating().is_some());
}

#[test]
fn the_examples_of_the_syntax_guide_run() {
    let page = include_str!("../../../docs/site/syntax.md");
    let mut s = Server::new();
    // Not those about grammars of one's own, which are not there to be had.
    let blocks = blocks(page)
        .into_iter()
        .filter(|block| !block.contains("grammar-source!") && !block.contains("load-grammar!"));
    let blocks: Vec<&str> = blocks.collect();
    assert_eq!(blocks.len(), 10, "{blocks:?}");
    for block in blocks {
        s.eval(block).unwrap();
    }
    // The mode made for a grammar of one's own, but not the fetching of it.
    let own = self::blocks(page)
        .into_iter()
        .find(|block| block.contains("grammar-source!"))
        .expect("the guide has it");
    let mode = own.lines().filter(|line| !line.contains("grammar-source!"));
    s.eval(&mode.collect::<Vec<_>>().join("\n")).unwrap();
}

#[test]
fn the_examples_of_the_font_lock_guide_run() {
    let page = include_str!("../../../docs/site/font-lock.md");
    let mut s = Server::new();
    for block in blocks(page) {
        s.eval(block).unwrap();
    }
    let window = s.editor.session(A).unwrap().window();
    let open = s.editor.buffer(window.buffer).unwrap();
    assert_eq!(s.editor.locks_of(open).count(), 3);
}

#[test]
fn the_examples_of_the_language_servers_guide_run() {
    let page = include_str!("../../../docs/site/language-servers.md");
    let blocks = blocks(page);
    assert_eq!(blocks.len(), 17);
    let mut s = Server::new();
    for block in blocks {
        s.eval(block).unwrap();
    }
}

#[test]
fn the_examples_of_the_workspaces_guide_run() {
    let page = include_str!("../../../docs/site/workspaces.md");
    let blocks = blocks(page);
    assert_eq!(blocks.len(), 6);
    let mut s = Server::new();
    for block in blocks {
        s.eval(block).unwrap();
    }
    s.run("M-x n o t e s RET");
    assert!(s.editor.workspaces().iter().any(|one| one.name == "notes"));
}

#[test]
fn the_action_in_the_prompts_guide_shows_the_buffer_in_another_window() {
    let mut s = Server::new();
    let page = include_str!("../../../docs/site/prompts.md");
    let code = blocks(page);
    let action = code
        .iter()
        .find(|block| block.contains("candidate-other-window"));
    s.eval(action.expect("the guide has it")).unwrap();
    s.heard();
    s.run("C-x b * m e s s a g e s * C-c o");
    assert_eq!(s.heard(), Vec::<String>::new());
    let session = s.editor.session(A).unwrap();
    assert!(s.editor.session(A).unwrap().prompt().is_none());
    assert_eq!(session.windows().count(), 2);
    let shown = s.editor.buffer(session.window().buffer).unwrap();
    assert_eq!(shown.name(), "*messages*");
}

#[test]
fn the_commands_of_the_tasks_guide_work() {
    let mut s = Server::new();
    let blocks = blocks(include_str!("../../../docs/site/tasks.md"));
    assert_eq!(blocks.len(), 4, "{blocks:?}");
    for block in blocks {
        // The request of the last one asks a server that nothing here runs.
        let code: Vec<&str> = block
            .lines()
            .filter(|line| !line.starts_with("(http-request!"))
            .collect();
        s.eval(&code.join("\n")).unwrap();
    }
    s.open(A, "/words", "one two\nthree\n");
    s.heard();
    s.run("M-x c o u n t - w o r d s RET");
    let mut heard = s.heard();
    while !heard.iter().any(|said| said == "Words: 3") {
        let report = s.reports.recv_timeout(LIMIT);
        s.send(report.unwrap_or_else(|_| panic!("nothing is counted: {heard:?}")));
        s.settle();
        heard.extend(s.heard());
    }
    s.run("M-x c a n c e l - t a s k s RET");
    assert_eq!(s.heard(), Vec::<String>::new());
}

#[test]
fn the_source_of_the_prompts_guide_offers_what_is_typed() {
    let mut s = Server::new();
    let page = include_str!("../../../docs/site/prompts.md");
    let code = blocks(page);
    let source = code.iter().find(|block| block.contains("pick-line"));
    s.eval(source.expect("the guide has it")).unwrap();
    s.run("M-x p i c k - l i n e RET");
    s.enter(A, "3");
    while s.editor.session(A).unwrap().prompt().unwrap().is_loading() {
        let report = s.reports.recv_timeout(LIMIT).expect("the source answers");
        s.send(report);
        s.settle();
    }
    s.heard();
    s.run("C-n RET");
    assert_eq!(s.heard(), ["line 2"]);
}

#[test]
fn the_matching_of_one_s_own_in_the_prompts_guide_chooses() {
    let mut s = Server::new();
    let page = include_str!("../../../docs/site/prompts.md");
    let code = blocks(page);
    let own = code
        .iter()
        .find(|block| block.contains("define-matching-style"));
    s.eval(own.expect("the guide has it")).unwrap();
    // `M-x` takes it from the setting: only what ends so is offered.
    s.run("M-x - b u f f e r");
    while s.editor.session(A).unwrap().prompt().unwrap().is_loading() {
        s.next_report();
    }
    let prompt = s.editor.session(A).unwrap().prompt().unwrap();
    let offered: Vec<&str> = prompt
        .candidates_from(0)
        .map(|candidate| candidate.text.as_str())
        .collect();
    assert!(!offered.is_empty());
    assert!(
        offered.iter().all(|name| name.ends_with("-buffer")),
        "{offered:?}"
    );
}

#[test]
fn the_examples_of_the_projects_guide_run() {
    let page = include_str!("../../../docs/site/projects.md");
    let mut s = Server::new();
    let scheme: Vec<_> = blocks(page)
        .into_iter()
        .filter(|block| block.starts_with('('))
        .collect();
    assert_eq!(scheme.len(), 5);
    for block in scheme {
        s.eval(block).unwrap();
    }
}

#[test]
fn the_examples_of_the_status_line_guide_run() {
    let page = include_str!("../../../docs/site/status-line.md");
    let mut s = Server::new();
    let scheme: Vec<_> = blocks(page)
        .into_iter()
        .filter(|block| block.starts_with('('))
        .collect();
    assert_eq!(scheme.len(), 10);
    for block in scheme {
        s.eval(block).unwrap();
    }
}

#[test]
fn the_examples_of_the_bookmarks_guide_run() {
    let page = include_str!("../../../docs/site/bookmarks.md");
    let blocks = blocks(page);
    let scheme: Vec<_> = blocks
        .iter()
        .filter(|block| block.starts_with('('))
        .collect();
    assert_eq!(scheme.len(), 1);
    let mut s = Server::new();
    for block in scheme {
        s.eval(block).unwrap();
    }
}

#[test]
fn the_examples_of_the_tabs_guide_run() {
    let page = include_str!("../../../docs/site/tabs.md");
    let mut s = Server::new();
    let scheme: Vec<_> = blocks(page)
        .into_iter()
        .filter(|block| block.starts_with('('))
        .collect();
    assert_eq!(scheme.len(), 4);
    for block in scheme {
        s.eval(block).unwrap();
    }
}

#[test]
fn the_examples_of_the_completion_guide_run() {
    let page = include_str!("../../../docs/site/completion.md");
    let blocks = blocks(page);
    assert_eq!(blocks.len(), 6);
    let mut s = Server::new();
    for block in blocks {
        s.eval(block).unwrap();
    }
    // The guide turns the list off as you type, so ask for it: the source answers.
    s.run("h o C-M-i");
    until(&mut s, |s| {
        let offered = s.editor.completion(A);
        offered.is_some_and(|all| all.items.iter().any(|(one, _)| one.label == "howdy"))
    });
}
