//! Plugin surfaces: a component defined in Scheme, opened from a command, drawn again
//! when its state is set, and gone with its buffer.

use crate::common;

use common::*;
use vyne_core::ui::UiData;

const CLOCK: &str = r#"
(define-component "clock"
  (lambda (state)
    (column (list 'gap 1)
      (text (string-append "It is " (hash-ref state 'time)) 'face 'ui-heading)
      (row (text "a") (spacer 2) (text "b"))
      (framed (list 'title "Load" 'border 'rounded) (separator))
      (canvas (list 'bounds (list 0 0 100 10) 'label "Load" 'rows 4)
        (canvas-axes 'ui-border 4 2)
        (canvas-line 'ui-progress 0 2 50 8 100 4))))
  #f
  (hash 'time "noon"))
"#;

#[test]
fn a_component_opens_as_a_surface_in_a_buffer_of_no_text_and_follows_its_state() {
    let mut s = Server::new();
    s.eval(CLOCK).unwrap();
    s.command("open-clock", "C-c 1", r#"(ui-open! cx "clock" "*clock*")"#);
    s.command(
        "later",
        "C-c 2",
        r#"(ui-set-state! cx "*clock*" (hash 'time "one"))"#,
    );
    s.command("away", "C-c 3", r#"(ui-close! cx "*clock*")"#);
    s.run("C-c 1");
    let surface = s.editor.surfaces().by_name("*clock*").expect("it is open");
    assert_eq!(surface.tree.kind, "column");
    assert_eq!(surface.tree.children.len(), 4);
    assert_eq!(
        surface.state,
        UiData::Map(vec![("time".into(), UiData::Text("noon".into()))])
    );
    let (id, first) = (surface.id, surface.revision);
    // The window shows the buffer that holds it.
    let held = s.editor.surface_of(surface.buffer).map(|held| held.id);
    assert_eq!(held, Some(id));
    let state = s.editor.session(A).unwrap();
    assert_eq!(state.window().buffer, surface.buffer);

    s.run("C-c 2");
    let surface = s.editor.surfaces().get(id).unwrap();
    assert!(surface.revision > first);
    let Some(UiData::Text(words)) = surface.tree.children[0].attributes.get("text") else {
        panic!("text")
    };
    assert_eq!(words, "It is one");

    s.run("C-c 3");
    assert!(s.editor.surfaces().by_name("*clock*").is_none());
}

#[test]
fn a_field_drives_the_list_it_names_while_it_is_typed_in() {
    let page = include_str!("../../../docs/site/plugin-ui.md");
    let block = page
        .split("```scheme\n")
        .map(|rest| rest.split("```").next().unwrap())
        .find(|block| block.contains("\"picker\""))
        .unwrap();
    let mut s = Server::new();
    s.eval(block).unwrap();
    s.run("C-c 0");
    // Typing narrows and C-n chooses, both from the field.
    s.run("a n");
    let surface = s
        .editor
        .surfaces()
        .by_name("*pick*")
        .unwrap_or_else(|| panic!("{:?}", s.said));
    assert_eq!(surface.filtered("found"), "an");
    assert_eq!(surface.shown("list", "found").len(), 2);
    s.run("C-n RET");
    assert!(
        s.said
            .iter()
            .any(|m| format!("{m:?}").contains("picked mango")),
        "{:?}",
        s.said
    );
}

#[test]
fn what_a_component_makes_wrongly_is_refused_with_its_reason() {
    let mut s = Server::new();
    s.eval(r#"(define-component "bad" (lambda (state) "not a tree") #f (hash))"#)
        .unwrap();
    s.command("open-bad", "C-c 4", r#"(ui-open! cx "bad" "*bad*")"#);
    s.run("C-c 4");
    assert!(s.editor.surfaces().by_name("*bad*").is_none());
}

#[test]
fn the_code_of_the_guide_to_panels_and_charts_runs() {
    let page = include_str!("../../../docs/site/plugin-ui.md");
    let blocks: Vec<&str> = page
        .split("```scheme\n")
        .skip(1)
        .map(|rest| rest.split("```").next().unwrap())
        .collect();
    assert_eq!(blocks.len(), 11);
    let mut s = Server::new();
    for block in blocks {
        s.eval(block)
            .unwrap_or_else(|why| panic!("{block}\n{why:?}"));
    }
    s.command("show-load", "C-c 5", r#"(ui-open! cx "load" "*load*")"#);
    s.run("C-c 5");
    assert!(s.editor.surfaces().by_name("*load*").is_some());
}

const TREE: &str = r#"
(define-component "files"
  (lambda (state)
    (column (ui-tree "files" 'label "Files" 'rows 5)))
  (lambda (state event)
    (hash-insert state 'last (string-append (ui-event-name event) ":" (ui-event-key event))))
  (hash 'last "none"))
"#;

#[test]
fn a_tree_moves_by_key_and_tells_the_handler_what_was_activated() {
    let mut s = Server::new();
    s.eval(TREE).unwrap();
    s.command(
        "open-files",
        "C-c 1",
        r#"(ui-open! cx "files" "*files*")
           (ui-model-set! cx "*files*" "files"
             (list (list "a" "" "src" "" #t) (list "a/b" "a" "main.rs") (list "c" "" "Cargo.toml")))"#,
    );
    s.run("C-c 1");
    // Down, down, then RET on the second root row.
    s.run("C-n");
    s.run("C-n");
    s.run("RET");
    let surface = s.editor.surfaces().by_name("*files*").unwrap();
    assert_eq!(surface.cursors["files"], "c");
    assert_eq!(
        surface.state,
        UiData::Map(vec![("last".into(), UiData::Text("activate:c".into()))])
    );
    // Opening a node shows what is under it.
    s.run("M-<");
    s.run("C-f");
    let surface = s.editor.surfaces().by_name("*files*").unwrap();
    assert_eq!(surface.shown("tree", "files").len(), 3);
}

const FLAKY: &str = r#"
(define-component "flaky"
  (lambda (state)
    (if (hash-ref state 'boom) (error "bad state") (text "fine")))
  #f
  (hash 'boom #f))
"#;

#[test]
fn a_render_that_fails_three_times_stops_the_surface_and_a_restart_stops_the_rest() {
    let mut s = Server::new();
    s.eval(FLAKY).unwrap();
    s.command("open-flaky", "C-c 1", r#"(ui-open! cx "flaky" "*flaky*")"#);
    s.command(
        "break",
        "C-c 2",
        r#"(ui-set-state! cx "*flaky*" (hash 'boom #t))"#,
    );
    s.run("C-c 1");
    let surface = s.editor.surfaces().by_name("*flaky*").unwrap();
    assert_eq!(
        (surface.tree.kind.as_str(), surface.owner.as_str()),
        ("text", "user")
    );
    s.run("C-c 2");
    s.run("C-c 2");
    // The surface kept what it had, twice.
    assert_eq!(
        s.editor.surfaces().by_name("*flaky*").unwrap().tree.kind,
        "text"
    );
    s.run("C-c 2");
    let surface = s.editor.surfaces().by_name("*flaky*").unwrap();
    assert_eq!(surface.tree.kind, "box");
    assert_eq!(surface.focus, None);
    // Opening it again starts afresh.
    s.run("C-c 1");
    assert_eq!(
        s.editor.surfaces().by_name("*flaky*").unwrap().tree.kind,
        "text"
    );
    s.editor.handle(vyne_core::Event::ScriptRestarted);
    assert_eq!(
        s.editor.surfaces().by_name("*flaky*").unwrap().tree.kind,
        "box"
    );
}

const TABLE: &str = r#"
(define-component "procs"
  (lambda (state)
    (column (ui-table "procs" (list "Name" "CPU") 'label "Processes" 'rows 5)
            (ui-progress 40 'label "Indexing")))
  #f
  (hash))
"#;

#[test]
fn a_table_sorts_and_filters_in_rust_and_a_timer_is_due_while_shown() {
    let mut s = Server::new();
    s.eval(TABLE).unwrap();
    s.command(
        "open-procs",
        "C-c 1",
        r#"(ui-open! cx "procs" "*procs*")
           (ui-model-set! cx "*procs*" "procs"
             (list (ui-table-row "1" "vyne" "12") (ui-table-row "2" "zsh" "3") (ui-table-row "3" "kernel" "9")))
           (ui-every! cx "*procs*" 1 "tick")"#,
    );
    s.command(
        "narrow",
        "C-c 2",
        r#"(ui-model-filter! cx "*procs*" "procs" "ER")"#,
    );
    s.run("C-c 1");
    let names = |s: &Server| -> Vec<String> {
        let surface = s.editor.surfaces().by_name("*procs*").unwrap();
        surface
            .shown("table", "procs")
            .iter()
            .map(|one| one.row.text.clone())
            .collect()
    };
    assert_eq!(names(&s), ["vyne", "zsh", "kernel"]);
    // s sorts by the first column; again by the next, in numbers; again, backwards by the first.
    s.run("s");
    assert_eq!(names(&s), ["kernel", "vyne", "zsh"]);
    s.run("s");
    assert_eq!(names(&s), ["zsh", "kernel", "vyne"]);
    s.run("s");
    assert_eq!(names(&s), ["zsh", "vyne", "kernel"]);
    // A filter keeps what has the text in a cell, in any case.
    s.run("C-c 2");
    assert_eq!(names(&s), ["kernel"]);
    // The timer is due while a window shows the surface.
    assert!(s.editor.surface_due().is_some());
}

#[test]
fn a_table_cell_may_be_several_spans_in_faces_of_their_own() {
    let mut s = Server::new();
    s.eval(TABLE).unwrap();
    s.command(
        "open-procs",
        "C-c 1",
        r#"(ui-open! cx "procs" "*procs*")
           (ui-model-set! cx "*procs*" "procs"
             (list (ui-table-row "1" "vyne"
                     (list (list "RET" "vc-keycap") (list " open" "ui-muted")))))"#,
    );
    s.run("C-c 1");
    let surface = s.editor.surfaces().by_name("*procs*").unwrap();
    let shown = surface.shown("table", "procs");
    let row = shown[0].row;
    // The text of the cell is its spans' joined, and each span keeps its face.
    assert_eq!(row.cells, ["RET open"]);
    assert_eq!(row.cell_faces, ["vc-keycap"]);
    assert_eq!(
        row.cell_spans[0],
        [
            ("RET".to_owned(), "vc-keycap".to_owned()),
            (" open".to_owned(), "ui-muted".to_owned())
        ]
    );
}

#[test]
fn marks_on_text_and_clickable_status_items_belong_to_their_owner() {
    let mut s = Server::new();
    s.command(
        "mark",
        "C-c 1",
        r#"(decorate-line! cx (buffer-name cx) 'todo 0 'gutter "●" 'warning)
           (decorate-line! cx (buffer-name cx) 'note 0 'end "later" 'ui-muted)
           (decorate-range! cx (buffer-name cx) 'word 0 1 'warning)
           (segment-action! cx "buffer" "Buffer name" "mark")
           (define-context-entry! 'text "Mark it" "mark")"#,
    );
    s.run("C-c 1");
    let buffer = s.editor.session(common::A).unwrap().window().buffer;
    assert_eq!(s.editor.decorations(buffer).len(), 3);
    assert_eq!(s.editor.segment_action("buffer"), Some("Buffer name"));
    // Marking again with the same keys changes nothing.
    s.run("C-c 1");
    assert_eq!(s.editor.decorations(buffer).len(), 3);
    s.command(
        "clear",
        "C-c 2",
        r#"(undecorate! cx (buffer-name cx) 'note)"#,
    );
    s.run("C-c 2");
    assert_eq!(s.editor.decorations(buffer).len(), 2);
}

#[test]
fn a_click_on_a_row_above_a_line_runs_its_command() {
    let mut s = Server::new();
    s.command("hit", "C-c 3", r#"(message! cx "hit")"#);
    s.command(
        "mark",
        "C-c 1",
        r#"(decorate-line! cx (buffer-name cx) 'a 0 'above "Run it" 'ui-muted "hit")
           (decorate-line! cx (buffer-name cx) 'b 1 'above "No command" 'ui-muted)"#,
    );
    s.run("C-c 1");
    let window = s.editor.session(common::A).unwrap().window().id;
    let click = |s: &mut Server, line| {
        s.send(vyne_core::Event::Lens {
            session: common::A,
            window,
            line,
        });
        s.settle();
    };
    // A row without a command is not clickable, and the line has no lens.
    click(&mut s, 1);
    assert_ne!(s.heard().last().map(String::as_str), Some("hit"));
    click(&mut s, 0);
    assert_eq!(s.heard().last().map(String::as_str), Some("hit"));
}

#[test]
fn decorations_follow_the_edits_of_the_text_they_are_on() {
    let mut s = Server::new();
    visit(&mut s, "/d.txt", "a\nb\nc\n");
    s.command(
        "mark",
        "C-c 1",
        r#"(decorate-line! cx (buffer-name cx) 'b 1 'above "B" 'ui-muted "hit")
           (decorate-line! cx (buffer-name cx) 'c 2 'end "C" 'ui-muted)
           (decorate-range! cx (buffer-name cx) 'r 2 3 'warning)"#,
    );
    s.run("C-c 1");
    let buffer = s.editor.session(common::A).unwrap().window().buffer;
    let lines = |s: &Server| -> Vec<usize> {
        s.editor
            .decorations(buffer)
            .iter()
            .map(|one| one.line)
            .collect()
    };
    assert_eq!(lines(&s), [1, 2, 0]);
    // A line typed at the top moves them down.
    s.run("M-< x RET");
    assert_eq!(lines(&s), [2, 3, 0]);
    // Deleting the line "b" takes its range, and its row lands on the line after it.
    s.run("C-n C-k C-k");
    assert_eq!(s.text(), "x\na\nc\n");
    let found = s.editor.decorations(buffer);
    assert_eq!(found.len(), 2);
    assert!(found.iter().all(|one| one.line == 2));
}

#[test]
fn hover_content_is_beside_a_cursor_within_its_text() {
    let mut s = Server::new();
    visit(&mut s, "/h.txt", "abc def\n");
    s.command(
        "mark",
        "C-c 1",
        r#"(decorate-hover! cx (buffer-name cx) 'h 4 7 "**def** said")"#,
    );
    s.run("C-c 1");
    let said = |s: &Server| s.editor.decoration_hover(common::A).map(|said| said.text);
    s.run("M-<");
    assert_eq!(said(&s), None);
    s.run("C-f C-f C-f C-f");
    assert_eq!(said(&s).as_deref(), Some("def said"));
    s.run("C-e");
    assert_eq!(said(&s), None);
    // The setting that turns hover off turns this off.
    s.run("C-a C-f C-f C-f C-f");
    s.eval("(set-setting! 'documentation-at-cursor #f)")
        .unwrap();
    assert_eq!(said(&s), None);
}

#[test]
fn a_context_entry_for_a_kind_of_element_is_offered_while_one_has_the_keyboard() {
    let mut s = Server::new();
    s.eval(TREE).unwrap();
    s.eval(r#"(define-context-entry! 'tree "Of trees" "open-files")"#)
        .unwrap();
    s.command("open-files", "C-c 1", r#"(ui-open! cx "files" "*files*")"#);
    let offered = |s: &mut Server| {
        s.run("C-c C-SPC");
        let prompt = s.editor.session(common::A).unwrap().prompt();
        let found = prompt
            .is_some_and(|prompt| prompt.candidates_from(0).any(|one| one.text == "Of trees"));
        s.run("C-g");
        found
    };
    // Not in text: only while a tree has the keyboard.
    assert!(!offered(&mut s));
    s.run("C-c 1");
    assert!(offered(&mut s));
}

const FORM: &str = r#"
(define-component "form"
  (lambda (state)
    (column
      (ui-button "Go")
      (ui-toggle "Hidden" (hash-ref state 'hidden))
      (ui-field "Name" (hash-ref state 'name))
      (ui-choice "Sort" (list "a" "b" "c") (hash-ref state 'sort))
      (ui-selection "Pick" (list "x" "y") (list 1))
      (ui-grid 2 (text "1") (text "2") (text "3"))
      (ui-split 'row 6 (text "left") (text "right"))))
  (lambda (state event)
    (define name (ui-event-name event))
    (define value (ui-event-value event))
    (cond
      [(equal? name "toggle") (hash-insert state 'hidden (equal? value "true"))]
      [(equal? name "input") (hash-insert state 'name value)]
      [(equal? name "choose") (hash-insert state 'sort (string->number value))]
      [else (hash-insert state 'last name)]))
  (hash 'hidden #f 'name "" 'sort 0 'last "none"))
"#;

#[test]
fn controls_take_keys_and_tell_the_handler_what_changed() {
    let mut s = Server::new();
    s.eval(FORM).unwrap();
    s.command("open-form", "C-c 1", r#"(ui-open! cx "form" "*form*")"#);
    s.run("C-c 1");
    let state = |s: &Server, name: &str| -> UiData {
        match &s.editor.surfaces().by_name("*form*").unwrap().state {
            UiData::Map(pairs) => pairs.iter().find(|(key, _)| key == name).unwrap().1.clone(),
            other => panic!("{other:?}"),
        }
    };
    // The button has the keyboard first.
    s.run("RET");
    assert_eq!(state(&s, "last"), UiData::Text("activate".into()));
    // The toggle flips, the field takes text, the choice moves.
    s.run("TAB");
    s.run("SPC");
    assert_eq!(state(&s, "hidden"), UiData::Bool(true));
    s.run("TAB");
    for key in ["h", "i", "SPC", "s"] {
        s.run(key);
    }
    s.run("DEL");
    assert_eq!(state(&s, "name"), UiData::Text("hi ".into()));
    s.run("TAB");
    s.run("<right>");
    s.run("<right>");
    assert_eq!(state(&s, "sort"), UiData::Integer(2));
}

const STALLS: &str = r#"
(define-component "stalls"
  (lambda (state) (column (ui-button "Go")))
  (lambda (state event) (let loop () (loop)))
  (hash 'n 0))
"#;

#[test]
fn a_handler_that_never_ends_is_stopped_and_a_flood_of_updates_ends_with_the_last() {
    let mut s = Server::new();
    s.eval(STALLS).unwrap();
    s.command(
        "open-stalls",
        "C-c 1",
        r#"(ui-open! cx "stalls" "*stalls*")"#,
    );
    s.run("C-c 1");
    // The button has the keyboard: RET starts a handler that never ends.
    s.press(A, "RET");
    assert!(s.waiting(A));
    // The limit is two seconds.
    std::thread::sleep(std::time::Duration::from_millis(2200));
    s.send(vyne_core::Event::SurfaceTick);
    s.settle();
    assert!(!s.waiting(A));
    assert!(
        s.said
            .iter()
            .any(|(_, text)| text.contains("took too long"))
    );
    // A flood: three thousand updates in one command; the last one is what stays.
    s.command(
        "flood",
        "C-c 3",
        r#"(let loop ([n 0])
             (when (< n 3000)
               (ui-set-state! cx "*stalls*" (hash 'n n))
               (loop (+ n 1))))"#,
    );
    let began = std::time::Instant::now();
    s.run("C-c 3");
    assert!(began.elapsed() < std::time::Duration::from_secs(20));
    let state = &s.editor.surfaces().by_name("*stalls*").unwrap().state;
    assert_eq!(
        state,
        &UiData::Map(vec![("n".into(), UiData::Integer(2999))])
    );
    // And typing goes on: a key still reaches the editor.
    s.press(A, "TAB");
    assert!(!s.waiting(A));
}

#[test]
fn the_process_monitor_opens_and_lists_what_vyne_started() {
    let mut s = Server::new();
    vyne_script::monitor::track(vyne_script::monitor::Tracked {
        pid: std::process::id(),
        name: "test".into(),
        kind: "server".into(),
        started_by: "a test".into(),
        why: "being listed".into(),
        group: false,
        stop: vyne_script::monitor::Stop::Never("it is the test".into()),
    });
    s.command(
        "open-monitor",
        "C-c 9",
        r#"(run-command! cx "process-monitor")"#,
    );
    s.run("C-c 9");
    let surface = s
        .editor
        .surfaces()
        .by_name("*processes*")
        .expect("it is open");
    // A padded box round the view, which gives it a margin.
    assert_eq!(surface.tree.kind, "box");
    vyne_script::monitor::forget(std::process::id());
}

#[test]
fn a_link_on_the_cursors_line_is_browsed_in_a_page() {
    let mut s = Server::new();
    s.open(A, "/notes.txt", "see (https://a.test/x?y=1). ok\n");
    s.command("browse-here", "C-c 6", r#"(browse! cx (link-at cx))"#);
    s.run("C-c 6");
    let surface = s
        .editor
        .surfaces()
        .by_name("*browser*")
        .expect("the page is open");
    assert_eq!(surface.tree.kind, "browser");
    assert_eq!(
        surface.tree.attributes.get("url"),
        Some(&UiData::Text("https://a.test/x?y=1".into()))
    );
    s.command("bad-link", "C-c 7", r#"(browse! cx "file:///etc/passwd")"#);
    s.run("C-c 7");
    assert_eq!(
        s.editor
            .surfaces()
            .by_name("*browser*")
            .unwrap()
            .tree
            .attributes
            .get("url"),
        Some(&UiData::Text("https://a.test/x?y=1".into()))
    );
}

#[test]
fn the_link_under_the_cursor_is_chosen_and_enter_asks_only_in_read_only_buffers() {
    let mut s = Server::new();
    s.open(
        A,
        "/notes.txt",
        "https://a.test/one then https://b.test/two\n",
    );
    s.command("under", "C-c 6", r#"(browse! cx (link-at cx))"#);
    s.command("lock", "C-c 5", r#"(set-buffer-read-only! cx #t)"#);
    s.run("C-e C-b C-c 5 RET");
    assert!(
        s.editor.session(A).unwrap().prompt().is_some(),
        "Enter on a link in a read-only buffer asks"
    );
    s.run("RET");
    let page = s
        .editor
        .surfaces()
        .by_name("*browser*")
        .expect("the answer opens the page");
    assert_eq!(
        page.tree.attributes.get("url"),
        Some(&UiData::Text("https://b.test/two".into()))
    );
    // Switching buffers from a page (a surface has no buffer id) works.
    s.run("C-x b");
    assert!(
        s.editor.session(A).unwrap().prompt().is_some(),
        "C-x b from a page asks"
    );
}

#[test]
fn a_popup_surface_shows_beside_the_cursor_in_no_window_and_a_link_is_a_control() {
    let mut s = Server::new();
    s.eval(
        r#"(define-component "hint"
             (lambda (state) (column (text "Hint") (ui-link "The guide" "guide.md")))
             #f (hash))"#,
    )
    .unwrap();
    s.command("hint-up", "C-c 1", r#"(ui-popup! cx "hint" "*hint*")"#);
    s.command("hint-down", "C-c 2", r#"(ui-popup-close! cx)"#);
    s.run("C-c 1");
    let id = s
        .editor
        .surfaces()
        .by_name("*hint*")
        .expect("it is open")
        .id;
    assert_eq!(s.editor.surfaces().popup(), Some(id));
    assert_eq!(s.editor.surfaces().popup_place(), (false, 0));
    s.command(
        "hint-over",
        "C-c 3",
        r#"(ui-popup-beside! cx "hint" "*hint*" #t 2)"#,
    );
    s.run("C-c 3");
    assert_eq!(s.editor.surfaces().popup_place(), (true, 2));
    let id = s.editor.surfaces().popup().expect("it is shown");
    // No window shows its buffer: the one in front is still the buffer it was.
    let held = s.editor.surfaces().get(id).unwrap().buffer;
    assert_ne!(s.editor.session(A).unwrap().window().buffer, held);
    s.run("C-c 2");
    assert_eq!(s.editor.surfaces().popup(), None);
    assert!(s.editor.surfaces().by_name("*hint*").is_some());
}

#[test]
fn the_browse_url_package_keeps_what_was_visited_latest_first_and_offers_it() {
    let mut s = Server::new();
    s.open(A, "/n.txt", "x\n");
    s.command("go-x", "C-c 6", r#"(browse! cx "https://b.test/x")"#);
    s.command("go-y", "C-c 7", r#"(browse! cx "https://b.test/y")"#);
    s.run("C-c 6");
    s.run("C-c 7");
    s.eval(
        r#"(unless (equal? (prompt-history "browse-url") (list "https://b.test/y" "https://b.test/x"))
             (error "history:" (prompt-history "browse-url")))
           (unless (equal? (browse-url-source "") (list "https://b.test/y" "https://b.test/x"))
             (error "source:" (browse-url-source "")))
           (unless (equal? (browse-url-source "test/x") (list "https://b.test/x"))
             (error "narrowed:" (browse-url-source "test/x")))
           (unless (equal? (browse-url-source "new.test") (list (list "https://new.test" "new address")))
             (error "new:" (browse-url-source "new.test")))
           (unless (equal? (browse-url-source "not an address") (list))
             (error "none"))"#,
    )
    .unwrap();
}

const TICKER: &str = r#"
(define-component "ticker"
  (lambda (state) (text (string-append "ticks " (number->string (hash-ref state 'n)))))
  (lambda (state event) (hash-insert state 'n (+ 1 (hash-ref state 'n))))
  (hash 'n 0))
"#;

/// A surface opened by the command a task's answer runs, as the agent panel is when its
/// agent has started, keeps its timer.
#[test]
fn a_timer_set_by_a_task_s_command_is_kept() {
    let mut s = Server::new();
    s.eval(TICKER).unwrap();
    s.define(
        "ticker-opened",
        r#"(ui-open! cx "ticker" "*ticker*") (ui-every! cx "*ticker*" 1 "tick")"#,
    );
    s.command(
        "ticker-later",
        "C-c 1",
        r#"(start-task! cx "t" "ticker-opened" (lambda () "ok"))"#,
    );
    s.run("C-c 1");
    let deadline = std::time::Instant::now() + LIMIT;
    while s.editor.surfaces().by_name("*ticker*").is_none() {
        assert!(
            std::time::Instant::now() < deadline,
            "the task's command never opened it"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
        s.take_reports();
        s.settle();
    }
    // It is shown beside the window with the keyboard, which keeps it: still on show.
    assert!(s.editor.surface_due().is_some(), "no timer is due");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    s.send(vyne_core::Event::SurfaceTick);
    s.settle();
    s.command(
        "ticks",
        "C-c 2",
        r#"(message! cx (to-string (hash-ref (ui-state "*ticker*") 'n)))"#,
    );
    s.heard();
    s.run("C-c 2");
    assert_eq!(s.heard(), ["1"]);
}

/// A timer's tick that came while a command was running took the place of that command,
/// whose outcome was then dropped: a review stayed at "Looking for the pull request".
#[test]
fn a_tick_that_is_due_while_a_command_runs_does_not_take_its_place() {
    let mut s = Server::new();
    s.eval(TICKER).unwrap();
    s.command(
        "ticker-open",
        "C-c 3",
        r#"(ui-open! cx "ticker" "*ticker*") (ui-every! cx "*ticker*" 1 "tick")"#,
    );
    s.command("ticker-slow", "C-c 4", r#"(message! cx "slow done")"#);
    s.run("C-c 3");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    s.heard();
    // The command is sent, and the tick falls due before its end is known.
    s.press(A, "C-c 4");
    assert!(s.waiting(A));
    s.send(vyne_core::Event::SurfaceTick);
    s.settle();
    assert!(s.heard().iter().any(|text| text == "slow done"));
}

#[test]
fn what_a_page_does_reaches_only_the_handlers_its_element_names() {
    let mut s = Server::new();
    s.eval(
        r#"(define-component "page"
             (lambda (state)
               (browser (list 'url "https://a.test/" 'label "Page"
                              'on-message "page-heard" 'on-title "page-heard")))
             #f
             (hash))"#,
    )
    .unwrap();
    s.define(
        "page-heard",
        r#"(let ([data (command-data cx)])
             (message! cx (string-append (list-ref data 2) ": " (list-ref data 3))))"#,
    );
    s.command("page-open", "C-c 6", r#"(ui-open! cx "page" "*page*")"#);
    s.run("C-c 6");
    let surface = s.editor.surfaces().by_name("*page*").expect("it is open");
    let (id, element) = match surface.tree.attributes.get("id") {
        Some(UiData::Integer(element)) => (surface.id, *element as u64),
        other => panic!("no id: {other:?}"),
    };
    let window = s.editor.session(A).unwrap().window().id;
    for (event, value) in [
        ("message", "hello"),
        ("title", "A title"),
        // Named by no option of the element, so dropped.
        ("navigated", "https://a.test/two"),
        ("activate", "x"),
    ] {
        s.send(vyne_core::Event::Ui {
            session: A,
            window,
            surface: id,
            element,
            event: event.into(),
            key: value.into(),
        });
        s.settle();
    }
    assert_eq!(s.heard(), vec!["message: hello", "title: A title"]);
}

/// Two timers due on one tick: the second waited a whole period behind the first's
/// command, and behind a shorter timer's on every tick, never fired. The agenda did not
/// follow its files while the notes' one-second timer ran.
#[test]
fn a_timer_due_with_another_fires_on_the_next_tick() {
    let mut s = Server::new();
    s.eval(TICKER).unwrap();
    s.command(
        "tickers-open",
        "C-c 3",
        r#"(ui-open-hidden! cx "ticker" "*one*") (ui-every-hidden! cx "*one*" 1 "tick")
           (ui-open-hidden! cx "ticker" "*two*") (ui-every-hidden! cx "*two*" 1 "tick")"#,
    );
    s.run("C-c 3");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    for _ in 0..2 {
        s.send(vyne_core::Event::SurfaceTick);
        s.settle();
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    s.command(
        "tickers-count",
        "C-c 4",
        r#"(message! cx (to-string (list (hash-ref (ui-state "*one*") 'n) (hash-ref (ui-state "*two*") 'n))))"#,
    );
    s.heard();
    s.run("C-c 4");
    assert_eq!(s.heard(), ["(1 1)"]);
}

const KEYED: &str = r#"
(define-component "keyed"
  (lambda (state)
    (framed (list 'tab-key "tab" 'newline-key "newline" 'empty-keys "pe")
      (ui-field "Name" (hash-ref state 'name) 'focus #t)))
  (lambda (state event)
    (define name (ui-event-name event))
    (cond
      [(equal? name "input") (hash-insert state 'name (ui-event-value event))]
      [(equal? name "activate") (hash-insert state 'last (ui-event-key event))]
      [else state]))
  (hash 'name "" 'last "none"))
"#;

#[test]
fn tab_and_the_empty_keys_of_a_surface_are_its_own_until_something_is_typed() {
    let mut s = Server::new();
    s.eval(KEYED).unwrap();
    s.command("open-keyed", "C-c 1", r#"(ui-open! cx "keyed" "*keyed*")"#);
    s.run("C-c 1");
    let state = |s: &Server, name: &str| -> UiData {
        match &s.editor.surfaces().by_name("*keyed*").unwrap().state {
            UiData::Map(pairs) => pairs.iter().find(|(key, _)| key == name).unwrap().1.clone(),
            other => panic!("{other:?}"),
        }
    };
    s.run("TAB");
    assert_eq!(state(&s, "last"), UiData::Text("tab".into()));
    // Empty: p is the surface's. Typed into: it is text again.
    s.run("p");
    assert_eq!(state(&s, "last"), UiData::Text("quick:p".into()));
    assert_eq!(state(&s, "name"), UiData::Text(String::new()));
    s.run("x");
    s.run("p");
    assert_eq!(state(&s, "name"), UiData::Text("xp".into()));
    // S-RET is the surface's too, not a RET that would send.
    s.run("S-RET");
    assert_eq!(state(&s, "last"), UiData::Text("newline".into()));
}

#[test]
fn s_ret_is_ret_where_nothing_takes_it() {
    let mut s = Server::new();
    s.open(common::A, "/tmp/s-ret.txt", "ab");
    s.run("C-f");
    s.run("S-RET");
    assert_eq!(s.text(), "a\nb");
}

const BLOCKS: &str = r#"
(define-component "blocks"
  (lambda (state)
    (column
      (row (ui-chip "running" 'tone 'info) (ui-fill) (text (ui-keycaps "C-x RET")))
      (ui-card (list 'title "Load") (ui-progress 40 'label "Indexing" 'face 'ui-accent))
      (ui-button "Save" 'variant 'primary)
      (ui-row-button "Open" (list (list "Open" "ui-text")) (ui-keycaps "RET") 'key "open")))
  #f
  (hash))
"#;

#[test]
fn the_building_blocks_are_public_and_the_private_names_still_work() {
    let mut s = Server::new();
    s.eval(BLOCKS).unwrap();
    s.command(
        "open-blocks",
        "C-c 1",
        r#"(ui-open! cx "blocks" "*blocks*")"#,
    );
    s.run("C-c 1");
    let surface = s
        .editor
        .surfaces()
        .by_name("*blocks*")
        .unwrap_or_else(|| panic!("{:?}", s.said));
    let kinds = |children: &[_]| -> Vec<String> {
        children
            .iter()
            .map(|child: &vyne_core::ui::UiNode| child.kind.clone())
            .collect()
    };
    let [header, card, button, flat] = &surface.tree.children[..] else {
        panic!("{:?}", surface.tree)
    };
    // A chip is text in its tone's face, with a space at each end.
    let chip = &header.children[0];
    assert_eq!(kinds(&header.children), ["text", "box", "text"]);
    let Some(UiData::List(spans)) = chip.attributes.get("spans") else {
        panic!("{chip:?}")
    };
    assert_eq!(
        spans[0],
        UiData::List(vec![
            UiData::Text(" running ".into()),
            UiData::Text("chip-info".into())
        ])
    );
    // A card is a rounded box with padding, and a progress bar may name its face.
    assert_eq!(
        card.attributes.get("border"),
        Some(&UiData::Text("rounded".into()))
    );
    assert_eq!(card.attributes.get("padding"), Some(&UiData::Integer(1)));
    assert_eq!(
        card.children[0].attributes.get("face"),
        Some(&UiData::Text("ui-accent".into()))
    );
    assert_eq!(
        button.attributes.get("variant"),
        Some(&UiData::Text("primary".into()))
    );
    assert_eq!(flat.attributes.get("flat"), Some(&UiData::Bool(true)));
    // The names with a percent sign stay, as aliases of the public ones.
    s.eval(
        r#"(if (and (equal? (%ui-keycaps "a b") (ui-keycaps "a b"))
                   (equal? (%ui-grow) (ui-fill))
                   (equal? (%ui-flat "x" (list) (list)) (ui-row-button "x" (list) (list))))
              #t
              (error "the private names differ"))"#,
    )
    .unwrap();
}

/// A timer runs as the session that last had a key among those showing its surface. It
/// ran as the first, whose client may be long gone with its window size: a goal's screen
/// was laid out for a closed 640 by 480 window in a full-screen one.
#[test]
fn a_timer_runs_as_the_session_last_used_that_shows_it() {
    let mut s = Server::new();
    s.eval(
        r#"(define-component "asker"
             (lambda (state) (text "asker"))
             (lambda (state event)
               (when (equal? (ui-event-name event) "tick")
                 (message! (ui-event-context) "ticked"))
               state)
             (hash))"#,
    )
    .unwrap();
    s.command(
        "asker-open",
        "C-c 3",
        r#"(ui-open! cx "asker" "*asker*") (ui-every! cx "*asker*" 1 "tick")"#,
    );
    s.command("asker-show", "C-c 4", r#"(display-buffer cx "*asker*")"#);
    s.run("C-c 3");
    s.press(B, "C-c 4");
    s.settle();
    s.said.clear();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    s.send(vyne_core::Event::SurfaceTick);
    s.settle();
    let ticked: Vec<_> = s.said.iter().filter(|(_, text)| text == "ticked").collect();
    assert_eq!(ticked, [&(B, "ticked".to_owned())]);
}

const PASTE_FORM: &str = r#"
(define-component "paste-form"
  (lambda (state)
    (column (ui-field "Title" (hash-ref state 'title) 'key "title" 'focus #t)))
  (lambda (state event)
    (if (equal? (ui-event-name event) "input")
        (hash-insert state 'title (ui-event-value event))
        state))
  (hash 'title ""))
"#;

#[test]
fn a_paste_and_a_yank_go_in_the_focused_field_not_the_read_only_buffer() {
    let mut s = Server::new();
    s.open(A, "/tmp/kill.txt", "kept");
    s.run("C-x h M-w");
    s.eval(PASTE_FORM).unwrap();
    s.command(
        "open-form",
        "C-c 1",
        r#"(ui-open! cx "paste-form" "*paste*")"#,
    );
    s.run("C-c 1");
    let title = |s: &Server| {
        s.editor
            .surfaces()
            .by_name("*paste*")
            .unwrap()
            .state
            .clone()
    };
    // A field of one row takes the lines of a paste joined.
    s.enter(A, "one\ntwo");
    s.settle();
    assert_eq!(
        title(&s),
        UiData::Map(vec![("title".into(), UiData::Text("one two".into()))]),
        "{:?}",
        s.said
    );
    s.run("C-y");
    assert_eq!(
        title(&s),
        UiData::Map(vec![("title".into(), UiData::Text("one twokept".into()))]),
        "{:?}",
        s.said
    );
}
