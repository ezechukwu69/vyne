//! The board's screens (M56), worked from the keyboard alone against an engine over a store
//! of its own: a goal made in the form, its master's plan approved, the graph walked, the
//! master and a worker messaged, a node accepted and one sent back, a worker paused and
//! stopped, and the goals and agents listed. No pointer event is sent. The master and the
//! workers are rows a second connection to the store writes, as their hosts would have.

use std::sync::Arc;

use board_core::CardId;
use board_core::node::{Actor, NodeAction, events};
use board_store::{NewRun, RunState, Store};
use board_sync::{Engine, Timing};
use serde_json::{Value, json};
use vyne_core::Event;
use vyne_core::ui::{UiData, UiNode};

use crate::common::*;

/// The board's engine is one for the whole runtime (set_board_call): its tests take turns.
static ONE_ENGINE: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// All the text an element and those in it draw, a line for each piece.
fn words(node: &UiNode, out: &mut String) {
    fn data(value: &UiData, out: &mut String) {
        match value {
            UiData::Text(text) => {
                out.push_str(text);
                out.push('\n');
            }
            UiData::List(items) => items.iter().for_each(|item| data(item, out)),
            _ => {}
        }
    }
    node.attributes.values().for_each(|value| data(value, out));
    node.children.iter().for_each(|child| words(child, out));
}

/// Clicks the first element of a surface whose `'key` is this, as a window's mouse does.
fn click(s: &mut Server, name: &str, key: &str) {
    fn find(node: &UiNode, key: &str) -> Option<u64> {
        if node.attributes.get("key") == Some(&UiData::Text(key.into()))
            && let Some(UiData::Integer(id)) = node.attributes.get("id")
        {
            return Some(*id as u64);
        }
        node.children.iter().find_map(|child| find(child, key))
    }
    let surface = s.editor.surfaces().by_name(name).expect("it is open");
    let (id, element) = (
        surface.id,
        find(&surface.tree, key).expect("a row of that key"),
    );
    let window = s.editor.session(A).unwrap().window().id;
    s.send(Event::Ui {
        session: A,
        window,
        surface: id,
        element,
        event: "activate".into(),
        key: String::new(),
    });
    s.settle();
}

fn screen(s: &Server, name: &str) -> String {
    let mut out = String::new();
    if let Some(surface) = s.editor.surfaces().by_name(name) {
        words(&surface.tree, &mut out);
    }
    out
}

/// The goal screen's graph canvas: its items' kinds and faces, and whether it carries the
/// text lines as its 'otherwise.
fn graph_canvas(s: &Server, name: &str) -> Option<(Vec<(String, String)>, bool)> {
    fn find(node: &UiNode) -> Option<&UiNode> {
        if node.kind == "canvas" {
            return Some(node);
        }
        node.children.iter().find_map(find)
    }
    let surface = s.editor.surfaces().by_name(name)?;
    let canvas = find(&surface.tree)?;
    let Some(UiData::List(items)) = canvas.attributes.get("items") else {
        return None;
    };
    let items = items
        .iter()
        .filter_map(|item| match item {
            UiData::List(parts) => match (&parts[0], &parts[1]) {
                (UiData::Text(kind), UiData::Text(face)) => Some((kind.clone(), face.clone())),
                _ => None,
            },
            _ => None,
        })
        .collect();
    Some((items, canvas.children.len() == 1))
}

fn rows(s: &Server, name: &str, kind: &str, model: &str) -> Vec<String> {
    s.editor
        .surfaces()
        .by_name(name)
        .map(|surface| {
            surface
                .shown(kind, model)
                .iter()
                .map(|one| format!("{} {}", one.row.text, one.row.cells.join(" ")))
                .collect()
        })
        .unwrap_or_default()
}

/// The node in focus on a goal's screen.
fn focus(s: &Server, name: &str) -> Option<i64> {
    let surface = s.editor.surfaces().by_name(name)?;
    let UiData::Map(pairs) = &surface.state else {
        return None;
    };
    match pairs.iter().find(|(key, _)| key == "focus") {
        Some((_, UiData::Integer(id))) => Some(*id),
        _ => None,
    }
}

/// The name of the buffer the window shows.
fn showing(s: &Server) -> String {
    let window = s.editor.session(A).unwrap().window();
    s.editor.buffer(window.buffer).unwrap().name().to_owned()
}

/// Types text into what has the keyboard, a key at a time.
fn type_in(s: &mut Server, text: &str) {
    let keys: Vec<String> = text
        .chars()
        .map(|c| {
            if c == ' ' {
                "SPC".to_owned()
            } else {
                c.to_string()
            }
        })
        .collect();
    s.run(&keys.join(" "));
}

/// Answers the prompt the minibuffer shows.
fn answer(s: &mut Server, text: &str) {
    s.enter(A, text);
    s.run("RET");
}

fn node_of(engine: &Engine, project: &str, goal: &str, title: &str) -> Value {
    let goal = engine
        .call("board.goal", json!({"project": project, "goal": goal}))
        .unwrap();
    goal["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["title"] == title)
        .cloned()
        .unwrap_or_else(|| panic!("no node {title} in {goal}"))
}

/// Moves a node as an agent's host and the engine would, through a second connection.
fn seed(path: &std::path::Path, change: impl FnOnce(&board_store::Tx<'_>)) {
    let mut store = Store::open(path).unwrap();
    store
        .transaction(|tx| {
            change(tx);
            Ok::<_, board_store::Error>(())
        })
        .unwrap();
}

fn go(tx: &board_store::Tx<'_>, id: i64, actions: &[(NodeAction, Actor)]) {
    let mut card = tx.read().card(CardId(id)).unwrap().unwrap();
    for (action, actor) in actions {
        card.node_go(*action, *actor, true, 1_000).unwrap();
    }
    tx.save_card(&card).unwrap();
}

fn running(tx: &board_store::Tx<'_>, node: i64, role: &str) -> i64 {
    let run = tx
        .new_run(&NewRun {
            node: CardId(node),
            role: role.to_owned(),
            agent: "claude-code".to_owned(),
            model: None,
            dir: "/nowhere".to_owned(),
            worktree: "/nowhere".to_owned(),
            started_ms: 1_000,
            host: None,
        })
        .unwrap();
    tx.set_run_state(run, RunState::Running, 1_000, None)
        .unwrap();
    run
}

#[test]
fn every_board_screen_is_worked_from_the_keyboard_alone() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-screens", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    std::fs::create_dir(root.join(".git")).unwrap();
    let store = directory.0.join("board.db");
    let engine = Arc::new(Engine::new(
        Store::open(&store).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let mut s = Server::new();
    // Room for the whole of each screen: a short window shows a part of the graph (see
    // a_goal_in_a_small_window_shows_what_fits_and_says_what_is_out_of_view).
    s.send(Event::Viewport {
        session: A,
        rows: 50,
    });
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );

    // A new goal: its title typed, a note added, and C-c C-c makes it. Its master cannot
    // start here (the engine has no place for runs), which it says.
    s.run("C-c b n");
    until(&mut s, |s| showing(s) == "*board: new goal*");
    assert!(screen(&s, "*board: new goal*").contains("CONTEXT · 0"));
    // C-c b n again on a form left at its description starts at the title (a live test,
    // 2026-12-18: the title went into the description).
    s.run("TAB");
    type_in(&mut s, "stray");
    s.run("C-c b n");
    until(&mut s, |s| showing(s) == "*board: new goal*");
    type_in(&mut s, "Session restore");
    s.run("C-c n");
    answer(&mut s, "folders only");
    until(&mut s, |s| {
        screen(s, "*board: new goal*").contains("CONTEXT · 1")
    });
    s.run("C-c C-c");
    let goal = "*session-restore · goal*";
    until(&mut s, |s| screen(s, goal).contains("session-restore"));
    until(&mut s, |s| showing(s) == goal);
    let goals = engine.call("board.goals", json!({})).unwrap();
    let project = goals["goals"][0]["project"].as_str().unwrap().to_owned();
    assert_eq!(goals["goals"][0]["title"], "Session restore");

    // The master, as its host would have started it on the goal's plan node, proposes a plan.
    let plan = engine
        .call(
            "board.goal_view",
            json!({"project": project, "goal": "session-restore"}),
        )
        .unwrap()["plan"]["id"]
        .as_i64()
        .unwrap();
    let mut master = 0;
    seed(&store, |tx| {
        go(tx, plan, &[(NodeAction::Start, Actor::Engine)]);
        master = running(tx, plan, "master");
    });
    let session = engine
        .call(
            "sync_start",
            json!({"agent": "claude-code", "cwd": project, "project": project, "run": master}),
        )
        .unwrap()["session_id"]
        .clone();
    engine
        .call(
            "submit_plan",
            json!({"session_id": session, "title": "Session restore", "items": [
                {"title": "Snapshot"}, {"title": "Save on quit", "after": [0]},
                {"title": "Restore on start", "after": [0]}]}),
        )
        .unwrap();
    s.run("g");
    until(&mut s, |s| screen(s, goal).contains("Plan proposed"));

    // Before approval the proposal is drawn as a graph, item #1 in focus; RET shows an item.
    until(&mut s, |s| {
        let shown = screen(s, goal);
        shown.contains("PROPOSED GRAPH") && shown.contains("Restore on start")
    });
    until(&mut s, |s| focus(s, goal) == Some(-1));
    // A window paints it: a card per item, the one in focus accent, every edge dashed as
    // nothing is done; the text lines go to the terminal.
    let (items, otherwise) = graph_canvas(&s, goal).expect("the graph is a canvas");
    assert!(otherwise);
    let boxes: Vec<_> = items.iter().filter(|(kind, _)| kind == "box").collect();
    assert_eq!(boxes.len(), 3);
    assert_eq!(boxes.iter().filter(|(_, face)| face == "accent").count(), 1);
    let edges: Vec<_> = items
        .iter()
        .filter(|(kind, _)| kind == "dashed" || kind == "line")
        .collect();
    assert_eq!(edges.len(), 2);
    assert!(
        edges
            .iter()
            .all(|(kind, face)| kind == "dashed" && face == "accent"),
        "{edges:?}"
    );
    s.run("v");
    assert!(graph_canvas(&s, goal).is_none(), "the outline is lines");
    until(&mut s, |s| screen(s, goal).contains("after: 1"));
    s.run("v");
    s.run("a");
    said(&mut s, "Not a node yet");
    s.run("RET");
    until(&mut s, |s| {
        s.editor.buffers().any(|(_, open)| {
            open.name() == "*board: node*"
                && open
                    .buffer()
                    .text()
                    .to_string()
                    .contains("#1 Snapshot (proposed)")
        })
    });
    s.run("C-x b");
    answer(&mut s, goal);
    until(&mut s, |s| showing(s) == goal);

    // A approves it, and the graph is drawn: Snapshot first, in focus.
    s.run("A");
    until(&mut s, |s| {
        let shown = screen(s, goal);
        !shown.contains("PROPOSED") && shown.contains("Snapshot") && shown.contains("Save on quit")
    });
    let snapshot = node_of(&engine, &project, "session-restore", "Snapshot")["id"]
        .as_i64()
        .unwrap();
    until(&mut s, |s| focus(s, goal) == Some(snapshot));

    // h and l follow edges, j and k move in a layer; v writes it out.
    s.run("l");
    let after = focus(&s, goal).unwrap();
    assert_ne!(after, snapshot, "l goes to what needs Snapshot");
    s.run("j");
    s.run("k");
    assert_eq!(focus(&s, goal), Some(after));
    s.run("h");
    assert_eq!(focus(&s, goal), Some(snapshot));
    s.run("h");
    said(&mut s, "It needs nothing");
    s.run("v");
    until(&mut s, |s| screen(s, goal).contains("needs: "));
    s.run("v");

    // m messages the master, as no worker runs on Snapshot; C-g leaves a prompt unsent.
    s.run("m");
    s.run("C-g");
    s.run("m");
    answer(&mut s, "start with the snapshot");
    until(&mut s, |s| {
        s.said
            .iter()
            .any(|(_, text)| text.starts_with("Sent to the master"))
    });
    let messages = engine
        .call(
            "board.goal",
            json!({"project": project, "goal": "session-restore"}),
        )
        .unwrap()["messages"]
        .clone();
    assert_eq!(messages.as_array().unwrap().len(), 1, "{messages}");
    assert_eq!(messages[0]["body"], "start with the snapshot");

    // A worker on Snapshot: m messages it, p pauses it and p again resumes it, K stops it
    // after asking, and r retries the node it failed.
    let mut worker = 0;
    seed(&store, |tx| {
        go(tx, snapshot, &[(NodeAction::Start, Actor::Engine)]);
        worker = running(tx, snapshot, "worker");
    });
    s.run("g");
    until(&mut s, |s| screen(s, goal).contains("+ 1 worker"));
    s.run("m");
    answer(&mut s, "keep the format");
    until(&mut s, |s| {
        s.said
            .iter()
            .any(|(_, text)| text.contains("Sent to the worker of #"))
    });
    s.run("p");
    until(&mut s, |s| {
        s.said
            .iter()
            .any(|(_, text)| text.starts_with("Paused the worker"))
    });
    until(&mut s, |s| screen(s, goal).contains("paused"));
    s.run("p");
    until(&mut s, |s| {
        s.said
            .iter()
            .any(|(_, text)| text.starts_with("Resumed the worker"))
    });
    s.run("K");
    answer(&mut s, "Stop it");
    until(&mut s, |_| {
        node_of(&engine, &project, "session-restore", "Snapshot")["node"] == "failed"
    });
    s.run("r");
    until(&mut s, |_| {
        node_of(&engine, &project, "session-restore", "Snapshot")["node"] == "open"
    });

    // A node done by its worker waits for review: b sends it back with a note, and a
    // accepts it once it is done again.
    seed(&store, |tx| {
        go(
            tx,
            snapshot,
            &[
                (NodeAction::Start, Actor::Engine),
                (NodeAction::Complete, Actor::Agent),
            ],
        );
        tx.set_run_state(worker, RunState::Exited, 1_000, Some((Some(0), None)))
            .unwrap();
    });
    s.run("g");
    until(&mut s, |s| {
        screen(s, goal).contains("the master reviews it")
    });
    s.run("b");
    answer(&mut s, "add a test");
    until(&mut s, |_| {
        node_of(&engine, &project, "session-restore", "Snapshot")["review"] == "add a test"
    });
    // The timeline says it in words, not as the action's name (a live test, 2026-12-18).
    s.run("g");
    until(&mut s, |s| screen(s, goal).contains("You: send back"));
    seed(&store, |tx| {
        let card = tx.read().card(CardId(snapshot)).unwrap().unwrap();
        if card.node != board_core::node::NodeStatus::Running {
            go(tx, snapshot, &[(NodeAction::Start, Actor::Engine)]);
        }
        go(tx, snapshot, &[(NodeAction::Complete, Actor::Agent)]);
    });
    s.run("g");
    until(&mut s, |s| {
        screen(s, goal).contains("the master reviews it")
    });
    s.run("a");
    until(&mut s, |_| {
        node_of(&engine, &project, "session-restore", "Snapshot")["node"] == "done"
    });

    // RET shows the node in focus.
    s.run("RET");
    until(&mut s, |s| {
        s.editor
            .buffers()
            .any(|(_, open)| open.name() == "*board: node*")
    });

    // The goals: the goal is listed, and RET on it opens it.
    s.run("C-c b t");
    until(&mut s, |s| {
        rows(s, "*board: goals*", "table", "goals")
            .iter()
            .any(|row| row.contains("Session restore"))
    });
    s.run("RET");
    until(&mut s, |s| {
        let state = s.editor.session(A).unwrap();
        s.editor
            .surfaces()
            .by_name(goal)
            .is_some_and(|surface| state.window().buffer == surface.buffer)
    });

    // The agents: the worker, which exited, and the master, which has no host here and so
    // is lost; x takes the one at the cursor out of the list.
    s.run("C-c b a");
    until(&mut s, |s| {
        rows(s, "*board: agents*", "table", "agents").len() == 2
    });
    let listed = rows(&s, "*board: agents*", "table", "agents");
    assert!(listed[0].contains("exited 0"), "{listed:?}");
    assert!(listed[1].contains("master"), "{listed:?}");
    // SPC reaches the peek, though the table has the keys and SPC is a key of its own.
    assert!(screen(&s, "*board: agents*").contains("PEEK · none"));
    s.run("SPC");
    until(&mut s, |s| {
        !screen(s, "*board: agents*").contains("PEEK · none")
    });
    s.run("j");
    s.run("k");
    s.run("x");
    until(&mut s, |s| {
        rows(s, "*board: agents*", "table", "agents").len() == 1
    });

    // C-c b m from the goal's buffer messages its master, which is refused while none runs.
    s.run("C-c b g");
    answer(&mut s, "Session restore · shop");
    s.heard();
    s.run("C-c b m");
    answer(&mut s, "how far along?");
    until(&mut s, |s| !s.said.is_empty());
    let heard = s.heard();
    assert_eq!(
        heard,
        ["goal session-restore has no master running to message"],
        "the refusal, said plainly"
    );

    // M-x board-notifications turns the desktop notifications off.
    s.run("M-x");
    answer(&mut s, "board-notifications");
    answer(&mut s, "Off");
    until(&mut s, |_| {
        engine.call("board.settings", json!({})).unwrap()["notify"] == "false"
    });

    // M-x board-agents-run-on sets the machine the workers run on, and the folder there.
    s.run("M-x");
    answer(&mut s, "board-agents-run-on");
    answer(&mut s, "ssh:devbox");
    answer(&mut s, "~/work");
    until(&mut s, |_| {
        let settings = engine.call("board.settings", json!({})).unwrap();
        settings["agent_host"] == "ssh:devbox" && settings["agent_root"] == "~/work"
    });

    // M-x board-master-agent and M-x board-who-accepts set the master and who accepts nodes.
    s.run("M-x");
    answer(&mut s, "board-master-agent");
    answer(&mut s, "Codex");
    until(&mut s, |_| {
        engine.call("board.settings", json!({})).unwrap()["master_agent"] == "codex"
    });
    s.run("M-x");
    answer(&mut s, "board-who-accepts");
    answer(&mut s, "The master, but not some paths");
    answer(&mut s, "src/db, Cargo.toml");
    until(&mut s, |_| {
        let settings = engine.call("board.settings", json!({})).unwrap();
        settings["who_accepts"] == "master_except"
            && settings["accept_paths"] == "src/db, Cargo.toml"
    });
}

/// The state's value of a key on a goal's screen, as a number.
fn state_number(s: &Server, name: &str, key: &str) -> Option<i64> {
    let surface = s.editor.surfaces().by_name(name)?;
    let UiData::Map(pairs) = &surface.state else {
        return None;
    };
    match pairs.iter().find(|(k, _)| k == key) {
        Some((_, UiData::Integer(n))) => Some(*n),
        _ => None,
    }
}

#[test]
fn a_goal_in_a_small_window_shows_what_fits_and_says_what_is_out_of_view() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // A window of 14 rows (a 640x480 window): the header, the panels, the swarm's line and a
    // row of keys all fit, without the gaps between them, so nothing is left below the last row.
    let mut tiny = Server::new();
    tiny.eval(
        "(let ([g (%board-geometry (hash 'rows 14 'cols 80) (hash))])
           (unless (hash-ref g 'tight) (error \"a 14-row window is short\"))
           ;; The padding, the header and the swarm's line, with no gaps between them.
           (unless (<= (+ 4 (length (hash-ref g 'keys)) (hash-ref g 'main)) 14)
             (error \"the panels push the keys out\"))
           ;; The master's card: border, padding, state, counts, the timeline's head and an entry
           ;; (a live test: with the gaps it had 6 rows, and the swarm and keys went below).
           (unless (>= (hash-ref g 'main) 8) (error \"the master's card is cut\"))
           ;; The graph panel: its border, the legend if it has room, two lines of detail and
           ;; the two rows of graph it keeps at least (a live test: it was a row taller).
           (unless (<= (+ 2 (if (hash-ref g 'tight) 0 1) 2 2) (hash-ref g 'main))
             (error \"the graph panel is taller than the panels' row\")))",
    )
    .unwrap();
    let directory = Directory::with("board-small", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    std::fs::create_dir(root.join(".git")).unwrap();
    let engine = Arc::new(Engine::new(
        Store::open(&directory.0.join("board.db")).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let mut s = Server::new();
    s.send(Event::Viewport {
        session: A,
        rows: 24,
    });
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );
    s.run("C-c b n");
    until(&mut s, |s| showing(s) == "*board: new goal*");
    type_in(&mut s, "Long chain");
    s.run("C-c C-c");
    let goal = "*long-chain · goal*";
    until(&mut s, |s| showing(s) == goal);
    let project = engine.call("board.goals", json!({})).unwrap()["goals"][0]["project"]
        .as_str()
        .unwrap()
        .to_owned();
    // A chain of eight nodes, each with a title too long for a card.
    let title = |n: usize| format!("Step {n} of the chain, whose title runs on past any card");
    let mut before: Option<Value> = None;
    for n in 1..=8 {
        let needs: Vec<Value> = before.iter().cloned().collect();
        let added = engine
            .call(
                "board.add_node",
                json!({"project": project, "goal": "long-chain", "title": title(n), "needs": needs}),
            )
            .unwrap();
        before = Some(added["node"]["id"].clone());
    }
    s.run("g");
    until(&mut s, |s| screen(s, goal).contains("Step 1 of"));
    until(&mut s, |s| focus(s, goal).is_some());
    let first = focus(&s, goal).unwrap();

    // Not every layer fits: the panel says how many are to the right, and the last is not drawn.
    let shown = screen(&s, goal);
    assert!(shown.contains("right ▸"), "{shown}");
    assert!(!shown.contains("LAYER 8"), "{shown}");
    // The node in focus is written out whole under the graph, though its card cuts it.
    assert!(shown.contains(&format!("#{first} {}", title(1))), "{shown}");

    // l to the end of the chain: the graph scrolls with it, and says what is to the left.
    for _ in 0..7 {
        s.run("l");
    }
    let shown = screen(&s, goal);
    assert!(shown.contains("LAYER 8"), "{shown}");
    assert!(shown.contains("left"), "{shown}");
    assert!(!shown.contains("LAYER 1\n"), "{shown}");
    assert!(shown.contains(&title(8)), "{shown}");

    // The timeline shows what fits, newest first, and says how many are older; TAB gives it
    // j and k.
    assert!(shown.contains(" older"), "{shown}");
    s.run("TAB");
    s.run("j");
    assert_eq!(state_number(&s, goal, "timeline"), Some(1));
    assert!(screen(&s, goal).contains("▴ 1 newer"));
    s.run("k");
    assert_eq!(state_number(&s, goal, "timeline"), Some(0));
    s.run("k");
    said(&mut s, "The newest is shown");
    // TAB gives the keys to the agents, then back to the graph: j and k move in a layer again.
    s.run("TAB");
    s.run("TAB");
    s.run("h");
    assert_ne!(focus(&s, goal), None);

    // Five workers in a window too short for their cards: one line says so, and where to see them.
    let ids: Vec<i64> = engine
        .call(
            "board.goal_view",
            json!({"project": project, "goal": "long-chain"}),
        )
        .unwrap()["layout"]["order"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_i64().unwrap())
        .collect();
    seed(&directory.0.join("board.db"), |tx| {
        for id in &ids[..5] {
            running(tx, *id, "worker");
        }
    });
    s.run("g");
    until(&mut s, |s| {
        screen(s, goal).contains("AGENTS · no master + 5 workers: TAB to them, C-c b a lists them")
    });

    // Laid out as the window lays it out, the screen fits short windows whole: a 640 by 480
    // window showed "▾ 2 more below" in place of the swarm's line and the keys (a live test).
    for (cols, rows) in [(80, 14), (64, 14), (80, 16), (100, 18), (120, 24)] {
        s.command(
            "goal-size",
            "C-c 9",
            &format!(
                r#"(ui-update! cx "{goal}" (lambda (st) (hash-insert (hash-insert st 'cols {cols}) 'rows {rows})))"#
            ),
        );
        // A read of the goal that ends in between measures the window again.
        for _ in 0..20 {
            s.run("C-c 9");
            let set = |key| state_number(&s, goal, key);
            if (set("cols"), set("rows")) == (Some(i64::from(cols)), Some(i64::from(rows))) {
                break;
            }
        }
        let tree = wire(&s.editor.surfaces().by_name(goal).unwrap().tree);
        let placed = vyne_client::surface::layout(&tree, cols, rows, |text| text.chars().count());
        let texts: Vec<String> = placed
            .iter()
            .filter_map(|one| match &one.paint {
                vyne_client::surface::Paint::Text(spans) => {
                    Some(spans.iter().map(|span| span.text.as_str()).collect())
                }
                _ => None,
            })
            .collect();
        let all = texts.join("\n");
        assert!(!all.contains("more below"), "{cols}x{rows}:\n{all}");
        assert!(all.contains("AGENTS"), "{cols}x{rows}:\n{all}");
        assert!(
            all.contains("refresh") || all.contains("all keys"),
            "{cols}x{rows}:\n{all}"
        );
    }
}

/// A surface's tree as the server sends it to a client that paints canvases itself.
fn wire(tree: &UiNode) -> vyne_protocol::Node {
    fn value(data: &UiData) -> vyne_protocol::Value {
        use vyne_protocol::Value;
        match data {
            UiData::Bool(on) => Value::Bool(*on),
            UiData::Integer(n) => Value::Integer(*n),
            UiData::Text(text) => Value::Text(text.clone()),
            UiData::List(list) => Value::List(list.iter().map(value).collect()),
            UiData::Map(_) => Value::List(Vec::new()),
        }
    }
    vyne_protocol::Node {
        kind: tree.kind.clone(),
        version: 1,
        attributes: tree
            .attributes
            .iter()
            .map(|(name, data)| (name.clone(), value(data)))
            .collect(),
        children: if tree.kind == "canvas" {
            Vec::new()
        } else {
            tree.children
                .iter()
                .map(|child| vyne_protocol::Element::Node(wire(child)))
                .collect()
        },
    }
}

/// The owner's goal (2026-12-18): the master replaced a node, and a worker asked, then sat idle
/// with its run still running. The replaced node does not turn the goal red and is not drawn;
/// `r` on the blocked node stops its worker and readies the node.
#[test]
fn a_removed_node_counts_for_nothing_and_r_stops_a_worker_still_there() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-retry", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    std::fs::create_dir(root.join(".git")).unwrap();
    let store = directory.0.join("board.db");
    let engine = Arc::new(Engine::new(
        Store::open(&store).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let project = root.to_str().unwrap().to_owned();
    engine
        .call(
            "board.new_goal",
            json!({"project": project, "title": "Loan origin"}),
        )
        .unwrap();
    let goals = engine.call("board.goals", json!({})).unwrap();
    let project = goals["goals"][0]["project"].as_str().unwrap().to_owned();
    let slug = goals["goals"][0]["goal"].as_str().unwrap().to_owned();
    let add = |title: &str| {
        engine
            .call(
                "board.add_node",
                json!({"project": project, "goal": slug, "title": title}),
            )
            .unwrap()["node"]["id"]
            .as_i64()
            .unwrap()
    };
    let reproduce = add("Reproduce");
    let fix = add("Fix the root cause");
    engine
        .call(
            "board.node_action",
            json!({"node": fix, "action": "cancel", "by": "user"}),
        )
        .unwrap();
    let mut worker = 0;
    seed(&store, |tx| {
        go(
            tx,
            reproduce,
            &[
                (NodeAction::Start, Actor::Engine),
                (NodeAction::Ask, Actor::Agent),
            ],
        );
        worker = running(tx, reproduce, "worker");
    });
    assert_eq!(
        node_of(&engine, &project, &slug, "Fix the root cause")["shown"],
        "removed"
    );
    let listed = engine.call("board.goals", json!({})).unwrap();
    assert_ne!(listed["goals"][0]["status"], "failed", "{listed}");
    assert_eq!(listed["goals"][0]["nodes"], 1, "{listed}");

    let mut s = Server::new();
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );
    // The goals list does not show it failed; RET opens it.
    s.run("C-c b t");
    until(&mut s, |s| {
        rows(s, "*board: goals*", "table", "goals")
            .iter()
            .any(|row| row.contains("Loan origin"))
    });
    let listed = rows(&s, "*board: goals*", "table", "goals");
    assert!(!listed[0].contains("failed"), "{listed:?}");
    s.run("j");
    s.run("k");
    s.run("RET");
    let goal = format!("*{slug} · goal*");
    until(&mut s, |s| screen(s, &goal).contains("1 removed"));
    let shown = screen(&s, &goal);
    assert!(shown.contains("1 node: 0 done"), "{shown}");
    assert!(
        !shown.contains("Fix the root cause"),
        "a removed node is not drawn: {shown}"
    );
    assert!(shown.contains(" ⏸ needs you "), "the goal's chip: {shown}");
    assert!(
        shown.contains("1 node  1 worker  "),
        "the master's panel: {shown}"
    );
    until(&mut s, |s| focus(s, &goal) == Some(reproduce));
    s.run("r");
    until(&mut s, |_| {
        node_of(&engine, &project, &slug, "Reproduce")["node"] == "open"
    });
    // Its worker was asked to stop, as K stops one; the beat starts the node anew once it has.
    let events = Store::open(&store).unwrap().read().events(0, 500).unwrap();
    assert!(
        events
            .iter()
            .any(|(_, _, kind, data)| kind == "user_action" && data["stopped"] == worker),
        "{events:?}"
    );
}

#[test]
fn a_paste_in_the_new_goal_form_goes_in_its_field_and_a_picture_in_its_context() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-paste", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    std::fs::create_dir(root.join(".git")).unwrap();
    let engine = Arc::new(Engine::new(
        Store::open(&directory.0.join("board.db")).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let mut s = Server::new();
    s.eval(include_str!("../packages/evil/evil.scm")).unwrap();
    s.eval("(set-setting! 'evil #t)").unwrap();
    visit(&mut s, root.join("src/lib.rs").to_str().unwrap(), "kept\n");
    s.run("y y");
    s.run("C-c b n");
    until(&mut s, |s| showing(s) == "*board: new goal*");
    s.run("TAB");
    // In a field p is typed, and C-y yanks.
    s.run("p");
    s.run("C-y");
    // Evil's p, however it is reached (the live report, 2026-12-18: "evil-paste-after did
    // nothing: the buffer is read-only"), and pasted text.
    s.send(Event::Invoke {
        session: A,
        command: "evil-paste-after".to_owned(),
    });
    s.enter(A, "one\ntwo");
    s.settle();
    let surface = s.editor.surfaces().by_name("*board: new goal*").unwrap();
    assert_eq!(
        surface.focused_value(),
        "pkept\nkept\none\ntwo",
        "{:?}",
        s.said
    );

    // A pasted picture (kept by the server at its path) is added to the context.
    s.send(Event::Image {
        session: A,
        path: "/kept/pasted/1.png".to_owned(),
    });
    until(&mut s, |s| {
        screen(s, "*board: new goal*").contains("CONTEXT · 1")
    });
    let state = &s
        .editor
        .surfaces()
        .by_name("*board: new goal*")
        .unwrap()
        .state;
    let state = format!("{state:?}");
    assert!(
        state.contains(r#"Text("image"), Text("1.png"), Text("/kept/pasted/1.png")"#),
        "{state}"
    );
    // The goal made keeps it as an image its master reads by its path.
    s.run("M-TAB");
    type_in(&mut s, "Shots");
    s.run("C-c C-c");
    until(&mut s, |s| showing(s) == "*shots · goal*");
    let goals = engine.call("board.goals", json!({})).unwrap();
    let project = goals["goals"][0]["project"].as_str().unwrap().to_owned();
    let goal = engine
        .call(
            "board.goal_view",
            json!({"project": project, "goal": "shots"}),
        )
        .unwrap();
    assert_eq!(goal["context"][0]["kind"], "image", "{goal}");
    assert_eq!(goal["context"][0]["body"], "/kept/pasted/1.png");
}

/// The header names what needs the user and its keys, the goal opens on it, n goes to the
/// next, and g brings the focus back from a node that needs nothing.
#[test]
fn a_goal_names_what_needs_you_and_opens_on_it() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-needs", &["loans/src/lib.rs"]);
    let root = directory.0.join("loans");
    std::fs::create_dir(root.join(".git")).unwrap();
    let store = directory.0.join("board.db");
    let engine = Arc::new(Engine::new(
        Store::open(&store).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let project = root.to_str().unwrap().to_owned();
    engine
        .call(
            "board.new_goal",
            json!({"project": project, "title": "Loans API"}),
        )
        .unwrap();
    let goals = engine.call("board.goals", json!({})).unwrap();
    let project = goals["goals"][0]["project"].as_str().unwrap().to_owned();
    let slug = goals["goals"][0]["goal"].as_str().unwrap().to_owned();
    let add = |title: &str| {
        engine
            .call(
                "board.add_node",
                json!({"project": project, "goal": slug, "title": title}),
            )
            .unwrap()["node"]["id"]
            .as_i64()
            .unwrap()
    };
    let waiting = add("Write the client");
    let review = add("Check unified-loans");
    let failed = add("Load the fixtures");
    seed(&store, |tx| {
        go(
            tx,
            review,
            &[
                (NodeAction::Start, Actor::Engine),
                (NodeAction::Complete, Actor::Agent),
            ],
        );
        go(
            tx,
            failed,
            &[
                (NodeAction::Start, Actor::Engine),
                (NodeAction::Fail, Actor::Agent),
            ],
        );
    });
    // The goals list counts both, as the header names them.
    let listed = engine.call("board.goals", json!({})).unwrap();
    assert_eq!(listed["goals"][0]["need_you"], 2, "{listed}");

    let mut s = Server::new();
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );
    s.run("C-c b t");
    until(&mut s, |s| {
        rows(s, "*board: goals*", "table", "goals")
            .iter()
            .any(|row| row.contains("Loans API"))
    });
    s.run("j");
    s.run("k");
    s.run("RET");
    let goal = format!("*{slug} · goal*");
    // RET on a goal that needs you opens it on what does, not on its first node.
    until(&mut s, |s| focus(s, &goal) == Some(review));
    let shown = screen(&s, &goal);
    let named = format!("#{review} Check unified-loans to review");
    assert!(shown.contains(&named), "{shown}");
    // Its keys beside it, not only in the row of keys at the foot.
    let keys = format!(
        "{named}\nwarning\n  \nui-muted\n a \nvc-keycap\n accept  \nui-muted\n b \nvc-keycap\n send back  \nui-muted\n+1 more \nui-muted\n n \nvc-keycap\n next  "
    );
    assert!(shown.contains(&keys), "{shown}");
    assert!(
        !shown.contains(&format!("#{waiting} Write the client to")),
        "{shown}"
    );
    s.run("n");
    until(&mut s, |s| focus(s, &goal) == Some(failed));
    assert!(
        screen(&s, &goal).contains(&format!("#{failed} Load the fixtures failed")),
        "{}",
        screen(&s, &goal)
    );
    // Moved to a node that needs nothing, g brings the focus back to what does.
    s.run("k");
    s.run("k");
    until(&mut s, |s| focus(s, &goal) == Some(waiting));
    // The header still names what needs you, with n to go to it, not keys that would act on
    // the node in focus.
    let shown = screen(&s, &goal);
    let named = format!(
        "#{failed} Load the fixtures failed\nwarning\n  \nui-muted\n n \nvc-keycap\n go to it  "
    );
    assert!(shown.contains(&named), "{shown}");
    s.run("g");
    until(&mut s, |s| focus(s, &goal) != Some(waiting));
    assert!(
        [review, failed].contains(&focus(&s, &goal).unwrap()),
        "{:?}",
        focus(&s, &goal)
    );
}

/// A worker's question is named in the header with y, and y answers it: the question closes,
/// the node runs on and the worker is sent the answer.
#[test]
fn y_answers_the_question_a_worker_asked() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-answer", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    std::fs::create_dir(root.join(".git")).unwrap();
    let store = directory.0.join("board.db");
    let engine = Arc::new(Engine::new(
        Store::open(&store).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let project = root.to_str().unwrap().to_owned();
    engine
        .call(
            "board.new_goal",
            json!({"project": project, "title": "Shop"}),
        )
        .unwrap();
    let goals = engine.call("board.goals", json!({})).unwrap();
    let project = goals["goals"][0]["project"].as_str().unwrap().to_owned();
    let slug = goals["goals"][0]["goal"].as_str().unwrap().to_owned();
    let node = engine
        .call(
            "board.add_node",
            json!({"project": project, "goal": slug, "title": "Pick the DB"}),
        )
        .unwrap()["node"]["id"]
        .as_i64()
        .unwrap();
    let mut run = 0;
    seed(&store, |tx| {
        go(tx, node, &[(NodeAction::Start, Actor::Engine)]);
        run = running(tx, node, "worker");
    });
    let session = engine
        .call(
            "sync_start",
            json!({"agent": "claude-code", "cwd": project, "project": project, "run": run}),
        )
        .unwrap()["session_id"]
        .clone();
    engine
        .call(
            "ask_user",
            json!({"session_id": session, "card_id": node, "question": "Which DB: (a) SQLite or (b) Postgres?"}),
        )
        .unwrap();

    let mut s = Server::new();
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );
    s.run("C-c b t");
    until(&mut s, |s| {
        rows(s, "*board: goals*", "table", "goals")
            .iter()
            .any(|row| row.contains("Shop"))
    });
    s.run("j");
    s.run("k");
    s.run("RET");
    let goal = format!("*{slug} · goal*");
    until(&mut s, |s| focus(s, &goal) == Some(node));
    let shown = screen(&s, &goal);
    // Cut to the row, its keys beside it; RET shows it whole.
    assert!(
        shown.contains(&format!("#{node} Pick the DB asks: Which DB: (a) SQLite")),
        "{shown}"
    );
    assert!(
        shown.contains("…\nwarning\n  \nui-muted\n y \nvc-keycap\n answer  "),
        "{shown}"
    );
    s.run("y");
    answer(&mut s, "SQLite");
    until(&mut s, |_| {
        node_of(&engine, &project, &slug, "Pick the DB")["shown"] == "running"
    });
    let read = Store::open(&store).unwrap();
    let read = read.read();
    let card = read.card(CardId(node)).unwrap().unwrap();
    assert!(read.questions(card.id).unwrap()[0].answer.as_deref() == Some("SQLite"));
    let told = read
        .messages(&card.project, &slug)
        .unwrap()
        .into_iter()
        .any(|m| m.to_run == Some(run) && m.body == "Answer: SQLite");
    assert!(told, "the worker is sent the answer");
}

/// The agents' overview says what each agent is doing, the timeline says each step in its own
/// words, RET on an agent goes to its node, and T g hides the graph, for every goal.
#[test]
fn the_agents_say_what_they_do_and_panels_can_be_hidden() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-agents-overview", &["loans/src/lib.rs"]);
    let root = directory.0.join("loans");
    // A repository with a commit: a step is checked against its node's worktree.
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "."],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-qm",
            "first",
        ],
    ] {
        assert!(
            std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    let store = directory.0.join("board.db");
    let engine = Arc::new(Engine::new(
        Store::open(&store).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let project = root.to_str().unwrap().to_owned();
    engine
        .call(
            "board.new_goal",
            json!({"project": project, "title": "Loans"}),
        )
        .unwrap();
    let goals = engine.call("board.goals", json!({})).unwrap();
    let project = goals["goals"][0]["project"].as_str().unwrap().to_owned();
    let slug = goals["goals"][0]["goal"].as_str().unwrap().to_owned();
    let mut nodes = Vec::new();
    for (title, step) in [
        ("Check the loans API", "Read the loans API"),
        ("Fix the amount", "Ran the amount tests"),
    ] {
        let node = engine
            .call(
                "board.add_node",
                json!({"project": project, "goal": slug, "title": title}),
            )
            .unwrap()["node"]["id"]
            .as_i64()
            .unwrap();
        let mut run = 0;
        seed(&store, |tx| {
            go(tx, node, &[(NodeAction::Start, Actor::Engine)]);
            run = running(tx, node, "worker");
        });
        let session = engine
            .call(
                "sync_start",
                json!({"agent": "claude-code", "cwd": project, "project": project, "run": run}),
            )
            .unwrap()["session_id"]
            .clone();
        engine
            .call(
                "report_step",
                json!({"session_id": session, "card_id": node, "title": step, "kind": "command"}),
            )
            .unwrap();
        nodes.push(node);
    }

    let mut s = Server::new();
    s.send(Event::Viewport {
        session: A,
        rows: 60,
    });
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );
    s.run("C-c b t");
    until(&mut s, |s| {
        rows(s, "*board: goals*", "table", "goals")
            .iter()
            .any(|row| row.contains("Loans"))
    });
    s.run("j");
    s.run("k");
    s.run("RET");
    let goal = format!("*{slug} · goal*");
    until(&mut s, |s| {
        screen(s, &goal).contains("AGENTS · no master + 2 workers")
    });
    let shown = screen(&s, &goal);
    // Each agent's line: its node, who it is and its latest step, with when.
    for (node, step) in [
        (nodes[0], "Read the loans API"),
        (nodes[1], "Ran the amount tests"),
    ] {
        assert!(
            shown.contains(&format!("#{node} Check")) || shown.contains(&format!("#{node} Fix")),
            "{shown}"
        );
        assert!(shown.contains(step), "{step} in {shown}");
    }
    assert!(shown.contains("0 s ago"), "{shown}");
    assert!(!shown.contains("Step reported"), "{shown}");

    // TAB to the agents (past the timeline): j and k choose a worker, and the focus goes to
    // its node; RET goes to it.
    s.run("TAB");
    s.run("TAB");
    s.run("j");
    let first = focus(&s, &goal).unwrap();
    assert!(nodes.contains(&first), "{first}");
    s.run("j");
    let second = focus(&s, &goal).unwrap();
    assert!(nodes.contains(&second) && second != first, "{second}");
    s.run("k");
    assert_eq!(focus(&s, &goal), Some(first));
    assert!(
        screen(&s, &goal).contains("▸ "),
        "the agent chosen is marked"
    );
    s.run("RET");
    assert_eq!(focus(&s, &goal), Some(first));

    // A click on the other agent's row, or on a step of the timeline, goes to its node and
    // leaves the keys with the mode: the surface gives none of its elements the keyboard.
    click(&mut s, &goal, &format!("go:{second}"));
    until(&mut s, |s| focus(s, &goal) == Some(second));
    click(&mut s, &goal, &format!("go:{first}"));
    until(&mut s, |s| focus(s, &goal) == Some(first));
    assert_eq!(s.editor.surfaces().by_name(&goal).unwrap().focus, None);
    // The click gave the keys to the graph, as RET does; TAB is still the mode's.
    s.run("TAB");
    s.run("TAB");
    until(&mut s, |s| {
        screen(s, &goal).contains("RET node  o terminal  m message")
    });

    // T g hides the graph: the master's card and the agents take its room, and the board keeps
    // the choice; with the graph hidden RET on an agent shows its node.
    s.run("T g");
    until(&mut s, |s| !screen(s, &goal).contains("LAYER 1"));
    until(&mut s, |_| {
        Store::open(&store)
            .unwrap()
            .read()
            .setting("goal_panels")
            .unwrap()
            .as_deref()
            == Some("timeline,agents")
    });
    let shown = screen(&s, &goal);
    assert!(shown.contains("graph (hidden)"), "{shown}");
    // The master's card is as wide as the window: the timeline says each step in words, with
    // its node, its agent and how long ago.
    for (node, step) in [
        (nodes[0], "Read the loans API"),
        (nodes[1], "Ran the amount tests"),
    ] {
        assert!(
            shown.contains(&format!("0 s   #{node} claude-code: {step}")),
            "{shown}"
        );
    }
    let title = |node: i64| {
        if node == nodes[0] {
            "Check the loans API"
        } else {
            "Fix the amount"
        }
    };
    // The keys went to the timeline with the graph; TAB to the agents, and RET on the one
    // chosen shows its node.
    s.run("TAB");
    s.run("RET");
    until(&mut s, |s| {
        s.editor.buffers().any(|(_, open)| {
            open.name() == "*board: node*"
                && open.buffer().text().to_string().contains(title(first))
        })
    });
    // With the graph hidden, a click on the other agent shows its node.
    click(&mut s, &goal, &format!("go:{second}"));
    until(&mut s, |s| {
        s.editor.buffers().any(|(_, open)| {
            open.name() == "*board: node*"
                && open.buffer().text().to_string().contains(title(second))
        })
    });
}

#[test]
fn a_new_goal_starts_from_the_branch_chosen_in_its_form() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-base", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&[
        "branch",
        "feature/a-very-long-branch-name-that-the-field-cuts-short-somewhere",
    ]);
    git(&["branch", "release"]);
    let engine = Arc::new(Engine::new(
        Store::open(&directory.0.join("board.db")).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let mut s = Server::new();
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );
    s.run("C-c b n");
    until(&mut s, |s| {
        screen(s, "*board: new goal*").contains("3 branches")
    });
    // The default branch is chosen first, and the field shows it.
    let shown = screen(&s, "*board: new goal*");
    assert_eq!(
        state_number(&s, "*board: new goal*", "base"),
        Some(1),
        "{shown}"
    );
    assert!(shown.contains("main"), "{shown}");
    type_in(&mut s, "Hotfix");
    // C-c r asks in the minibuffer; the branch chosen there is the field's.
    s.run("C-c r");
    answer(&mut s, "release");
    until(&mut s, |s| {
        state_number(s, "*board: new goal*", "base") == Some(2)
    });
    s.run("C-c C-c");
    until(&mut s, |s| {
        screen(s, "*hotfix · goal*").contains("from release")
    });
    let goals = engine.call("board.goals", json!({})).unwrap();
    let project = goals["goals"][0]["project"].as_str().unwrap().to_owned();
    let view = engine
        .call(
            "board.goal_view",
            json!({"project": project, "goal": "hotfix"}),
        )
        .unwrap();
    assert_eq!(view["base"], "release");
}

/// What the engine logs of a conflict and an overlap has its own words and mark in the timeline.
#[test]
fn the_timeline_names_a_conflict_and_an_overlap() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-timeline", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    std::fs::create_dir(root.join(".git")).unwrap();
    let store = directory.0.join("board.db");
    let engine = Arc::new(Engine::new(
        Store::open(&store).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let mut s = Server::new();
    s.send(Event::Viewport {
        session: A,
        rows: 50,
    });
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );
    s.run("C-c b n");
    until(&mut s, |s| showing(s) == "*board: new goal*");
    type_in(&mut s, "Shop");
    s.run("C-c C-c");
    let goal = "*shop · goal*";
    until(&mut s, |s| showing(s) == goal);
    seed(&store, |tx| {
        for kind in [events::CONFLICT, events::OVERLAP] {
            tx.log(1_000, kind, None, None, &json!({"goal": "shop"}))
                .unwrap();
        }
    });
    s.run("g");
    until(&mut s, |s| {
        let shown = screen(s, goal);
        shown.contains("⇄")
            && shown.contains("Merge conflict")
            && shown.contains("Overlap of files")
    });
}

/// Takes reports until no read of the board is under way: the end of one may begin another.
#[track_caller]
fn reads_end(s: &mut Server) {
    let end = std::time::Instant::now() + LIMIT;
    loop {
        let busy = s.scripts.tasks_busy("board.");
        if let Ok(report) = s.reports.recv_timeout(std::time::Duration::from_millis(20)) {
            s.send(report);
            s.settle();
        } else if !busy {
            break;
        }
        assert!(std::time::Instant::now() < end, "the board is still read");
    }
}

/// A slow read that ends after a newer one changes nothing, on every screen that reads the
/// board; one that fails is still told, and the screen goes on to read.
#[test]
fn an_answer_older_than_the_one_shown_is_dropped() {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, Sender, channel};

    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-late", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    std::fs::create_dir(root.join(".git")).unwrap();
    let store = directory.0.join("board.db");
    let engine = Arc::new(Engine::new(
        Store::open(&store).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    // The next read of a tool to hold once it has its answer, whom to tell that it has it, and
    // whether it ends with that answer or fails.
    type Held = (&'static str, Sender<()>, Receiver<bool>);
    let held: Arc<Mutex<Option<Held>>> = Arc::default();
    let trees = Arc::new(AtomicUsize::new(1));
    // The master's words, once there are any: the engine's own chat has none here.
    let words = Arc::new(AtomicUsize::new(0));
    let (asked, hold, left) = (engine.clone(), held.clone(), trees.clone());
    let wrote = words.clone();
    vyne_script::set_board_call(move |tool, args| {
        let answer = if tool == "board.worktrees" {
            let tree = |n| json!({"path": format!("/trees/{n}"), "why": "left", "branch": "b"});
            let all: Vec<Value> = (0..left.load(Ordering::SeqCst)).map(tree).collect();
            Ok(json!({ "worktrees": all }))
        } else if tool == "board.goal_chat" && wrote.load(Ordering::SeqCst) > 0 {
            let (from, to) = (args["from"].as_u64(), wrote.load(Ordering::SeqCst) as u64);
            let word = |n| json!({"kind": "said", "at_ms": n, "text": format!("Word {n}.")});
            let said: Vec<Value> = (from.unwrap_or(0) + 1..=to).map(word).collect();
            Ok(
                json!({"session": "s", "fresh": from.is_none(), "from": from.unwrap_or(0),
                      "to": to, "entries": said}),
            )
        } else {
            asked.call(tool, args)
        };
        let held = hold.lock().unwrap().take_if(|held| held.0 == tool);
        if let Some((_, has_it, go_on)) = held {
            has_it.send(()).unwrap();
            if !go_on.recv().unwrap() {
                return Err("the old read failed".to_owned());
            }
        }
        answer
    });
    let mut s = Server::new();
    s.send(Event::Viewport {
        session: A,
        rows: 50,
    });
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );

    fn hold_next(held: &Mutex<Option<Held>>, tool: &'static str) -> (Receiver<()>, Sender<bool>) {
        let (has_it, reached) = channel();
        let (release, go_on) = channel();
        *held.lock().unwrap() = Some((tool, has_it, go_on));
        (reached, release)
    }

    // The old read is held with `first`; the board changes; the newer, of `second`, is shown.
    // Then the old one ends, well or not, and what is shown stays.
    #[track_caller]
    fn overtaken(
        s: &mut Server,
        held: &Mutex<Option<Held>>,
        (tool, ends_well): (&'static str, bool),
        (first, second): (&str, &str),
        change: impl FnOnce(),
        shown: impl Fn(&Server) -> bool,
    ) {
        reads_end(s);
        let (reached, release) = hold_next(held, tool);
        s.run(first);
        reached.recv_timeout(LIMIT).expect("the board is asked");
        change();
        s.run(second);
        until(s, &shown);
        release.send(ends_well).unwrap();
        reads_end(s);
        assert!(shown(s), "the old answer of {tool} is shown over the newer");
    }

    let project = root.to_str().unwrap();
    let new_goal = |title: &str| {
        let goal = json!({"project": project, "title": title});
        engine.call("board.new_goal", goal).unwrap();
    };
    new_goal("Shop");
    let project = engine.call("board.goals", json!({})).unwrap()["goals"][0]["project"]
        .as_str()
        .unwrap()
        .to_owned();
    let add = |title: &str| {
        let node = json!({"project": project, "goal": "shop", "title": title});
        engine.call("board.add_node", node).unwrap()["node"]["id"]
            .as_i64()
            .unwrap()
    };

    let goals = "*board: goals*";
    s.run("C-c b t");
    until(&mut s, |s| screen(s, goals).contains("1 goal "));
    overtaken(
        &mut s,
        &held,
        ("board.goals", true),
        ("g", "g"),
        || new_goal("Till"),
        |s| screen(s, goals).contains("2 goals"),
    );
    s.said.clear();
    overtaken(
        &mut s,
        &held,
        ("board.goals", false),
        ("g", "g"),
        || new_goal("Yard"),
        |s| screen(s, goals).contains("3 goals"),
    );
    said(&mut s, "the old read failed");

    s.run("W");
    let list = "*board: worktrees*";
    until(&mut s, |s| screen(s, list).contains("1 worktree "));
    overtaken(
        &mut s,
        &held,
        ("board.worktrees", true),
        ("g", "g"),
        || trees.store(2, Ordering::SeqCst),
        |s| screen(s, list).contains("2 worktrees"),
    );

    let cart = add("Cart");
    s.run("C-c b a");
    let agents = "*board: agents*";
    until(&mut s, |s| screen(s, agents).contains("0 ended"));
    overtaken(
        &mut s,
        &held,
        ("board.agents", true),
        // g goes to an agent's node here.
        (
            "M-x b o a r d - r e f r e s h RET",
            "M-x b o a r d - r e f r e s h RET",
        ),
        || {
            seed(&store, |tx| {
                running(tx, cart, "worker");
            })
        },
        // It has no host, so it has ended.
        |s| screen(s, agents).contains("1 ended"),
    );

    s.run("C-c b g");
    answer(&mut s, "Shop");
    let goal = "*shop · goal*";
    until(&mut s, |s| screen(s, goal).contains("0 of 1 node done"));
    overtaken(
        &mut s,
        &held,
        ("board.goal_view", true),
        ("g", "g"),
        || {
            add("Till");
        },
        |s| screen(s, goal).contains("0 of 2 nodes done"),
    );
    overtaken(
        &mut s,
        &held,
        ("board.goal_chat", true),
        ("g", "g"),
        || {
            seed(&store, |tx| {
                let files = json!({"goal": "shop", "files": ["till.rs"]});
                tx.log(1_000, events::CONFLICT, None, None, &files).unwrap();
            })
        },
        |s| screen(s, goal).contains("conflicts with the goal's branch: till.rs"),
    );

    // A node's detail, asked for on one node and then on the next.
    let detail = |s: &Server| {
        let found = s
            .editor
            .buffers()
            .find(|(_, open)| open.name() == "*board: node*");
        found.map_or(String::new(), |(_, open)| open.buffer().text().to_string())
    };
    let (before, at) = (
        focus(&s, goal),
        if focus(&s, goal) == Some(cart) {
            "Till"
        } else {
            "Cart"
        },
    );
    overtaken(
        &mut s,
        &held,
        ("board.card", true),
        ("RET", "j RET"),
        || {},
        |s| detail(s).contains(at),
    );
    assert_ne!(focus(&s, goal), before);

    // Two reads of the chat from one place: the second has a word more, which is not lost
    // though the first was taken before it.
    let write = |n| words.store(n, Ordering::SeqCst);
    write(1);
    s.run("g");
    until(&mut s, |s| screen(s, goal).contains("Word 1."));
    reads_end(&mut s);
    let ends = [2, 3].map(|n| {
        write(n);
        let (reached, release) = hold_next(&held, "board.goal_chat");
        s.run("g");
        reached.recv_timeout(LIMIT).expect("the board is asked");
        release
    });
    ends[0].send(true).unwrap();
    until(&mut s, |s| screen(s, goal).contains("Word 2."));
    ends[1].send(true).unwrap();
    until(&mut s, |s| screen(s, goal).contains("Word 3."));
}

#[test]
fn the_chat_with_the_master_follows_its_words_and_sends_what_is_typed_to_it() {
    use std::io::Write as _;
    use std::sync::atomic::{AtomicU64, Ordering};
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with(
        "board-chat",
        &["shop/src/lib.rs", "agent/.claude/projects/shop/s1.jsonl"],
    );
    let root = directory.0.join("shop");
    std::fs::create_dir(root.join(".git")).unwrap();
    let store = directory.0.join("board.db");
    let transcript = directory.0.join("agent/.claude/projects/shop/s1.jsonl");
    // 08:00 on 2026-12-19, and the transcript's times after it.
    let clock = Arc::new(AtomicU64::new(1_797_667_200_000));
    let now = clock.clone();
    let engine = Arc::new(
        Engine::new(
            Store::open(&store).unwrap(),
            None,
            Arc::new(move || now.load(Ordering::SeqCst)),
            Timing::default(),
        )
        .with_agent_home(directory.0.join("agent")),
    );
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let mut s = Server::new();
    s.send(Event::Viewport {
        session: A,
        rows: 50,
    });
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );
    s.run("C-c b n");
    until(&mut s, |s| showing(s) == "*board: new goal*");
    type_in(&mut s, "Shop");
    s.run("C-c C-c");
    let goal = "*shop · goal*";
    until(&mut s, |s| showing(s) == goal);
    let project = engine.call("board.goals", json!({})).unwrap()["goals"][0]["project"]
        .as_str()
        .unwrap()
        .to_owned();
    engine
        .call(
            "board.add_node",
            json!({"project": project, "goal": "shop", "title": "Cart"}),
        )
        .unwrap();
    s.run("g");
    // No master: the chat has the goal's actions, says why not its words, and has its summary.
    until(&mut s, |s| {
        screen(s, goal).contains("Steps only: no master has run yet")
    });
    until(&mut s, |s| screen(s, goal).contains("0 of 1 node done"));

    // The goal's master, as its host would have started it, then its first hook and its words.
    let mut run = 0;
    seed(&store, |tx| {
        let project = board_core::ProjectId(project.clone());
        let mut plan = tx.read().cards(Some(&project)).unwrap().into_iter();
        let plan = match plan.find(|card| card.kind == board_core::node::NodeKind::Plan) {
            Some(plan) => plan.id,
            None => {
                let mut card = tx.new_card(&project, "Plan", "", 1).unwrap();
                card.deliverable = Some("shop".to_owned());
                card.kind = board_core::node::NodeKind::Plan;
                tx.save_card(&card).unwrap();
                card.id
            }
        };
        run = tx
            .new_run(&NewRun {
                node: plan,
                role: "master".to_owned(),
                agent: "claude-code".to_owned(),
                model: None,
                dir: "/nowhere".to_owned(),
                worktree: root.to_str().unwrap().to_owned(),
                started_ms: 1_000,
                host: None,
            })
            .unwrap();
        tx.set_run_state(run, RunState::Running, 1_000, None)
            .unwrap();
    });
    let second = std::cell::Cell::new(0);
    let write = |kind: &str, text: &str| {
        second.set(second.get() + 1);
        let content = match kind {
            "tool" => {
                json!([{"type": "tool_use", "id": "t", "name": text, "input": {"k": "hidden-input"}}])
            }
            _ => json!([{"type": "text", "text": text}]),
        };
        let line = json!({"type": if kind == "user" { "user" } else { "assistant" }, "sessionId": "s1",
                          "cwd": root.to_str().unwrap(), "message": {"content": content},
                          "timestamp": format!("2026-12-19T08:{:02}:{:02}.000Z", second.get() / 60, second.get() % 60)});
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&transcript)
            .unwrap();
        writeln!(file, "{line}").unwrap();
    };
    write(
        "user",
        &format!("You are the master agent of the goal shop. {}", "x"),
    );
    write("said", "I will plan the cart first.");
    // No hook: the session is the one the engine chose as it started the master.
    s.run("g");
    until(&mut s, |s| {
        screen(s, goal).contains("Steps and screen only: its session is not known")
    });
    seed(&store, |tx| {
        tx.set_run_transcript(run, "s1", None).unwrap();
    });
    s.run("g");
    until(&mut s, |s| {
        screen(s, goal).contains("I will plan the cart first.")
    });
    assert!(!screen(&s, goal).contains("You are the master agent"));

    // While it works only the latest of what it says is kept, and what it uses is said: not
    // each message, nor a tool's input.
    write("tool", "Read");
    write("said", "Reading the store.");
    write("tool", "mcp__vyne-board__report_step");
    s.run("g");
    until(&mut s, |s| {
        let shown = screen(s, goal);
        shown.contains("Reading the store.") && shown.contains("report_step")
    });
    write("said", "The cart is planned.");
    s.run("g");
    until(&mut s, |s| screen(s, goal).contains("The cart is planned."));
    let shown = screen(&s, goal);
    assert!(!shown.contains("Reading the store."), "{shown}");
    assert!(shown.contains("I will plan the cart first."), "{shown}");
    assert!(!shown.contains("hidden-input"), "{shown}");

    // i types to the master: the goal's keys (K, R, A, a, j) are text, a refresh keeps the
    // field, its words and its caret, and ESC leaves it with the words kept.
    let field = |s: &Server| s.editor.surfaces().by_name(goal).unwrap().focus.is_some();
    let before = focus(&s, goal);
    assert!(!field(&s));
    s.run("i");
    assert!(field(&s));
    type_in(&mut s, "KRAaj smal");
    s.run("<left>");
    write("said", "Anything else?");
    s.run("M-x b o a r d - r e f r e s h RET");
    until(&mut s, |s| screen(s, goal).contains("Anything else?"));
    s.run("<right>");
    type_in(&mut s, "l");
    assert!(screen(&s, goal).contains("KRAaj small"));
    s.run("ESC");
    assert!(!field(&s));
    assert!(screen(&s, goal).contains("KRAaj small"));
    assert_eq!(focus(&s, goal), before);
    s.run("i");
    clock.store(1_797_667_200_000 + 600_000, Ordering::SeqCst);
    s.run("RET");
    until(&mut s, |_| {
        let mut kept = Store::open(&store).unwrap();
        kept.transaction(|tx| {
            Ok::<_, board_store::Error>(
                tx.read()
                    .messages(&board_core::ProjectId(project.clone()), "shop")?
                    .iter()
                    .any(|m| {
                        m.body == "KRAaj small" && m.to_run == Some(run) && m.from_run.is_none()
                    }),
            )
        })
        .unwrap()
    });
    until(&mut s, |s| screen(s, goal).contains(" YOU\n"));
    assert!(screen(&s, goal).contains("Message the master…"));
    s.run("TAB");
    assert!(!field(&s));

    // Scrolled up, the text stays where it is read while more comes, which is said with the
    // key that goes to it.
    second.set(900);
    write(
        "said",
        &(1..=60)
            .map(|n| format!("line {n:02} of the plan"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    s.run("g");
    until(&mut s, |s| screen(s, goal).contains("line 60 of the plan"));
    s.run("<prior>");
    s.run("<prior>");
    let top = |s: &Server| {
        screen(s, goal)
            .lines()
            .find(|line| line.contains(" of the plan"))
            .map(str::to_owned)
    };
    let reading = top(&s);
    assert!(reading.is_some() && !screen(&s, goal).contains("line 60"));
    assert!(!screen(&s, goal).contains("newer text below"));
    write("said", "Newest words.");
    s.run("g");
    until(&mut s, |s| screen(s, goal).contains("newer text below · G"));
    assert_eq!(top(&s), reading);
    assert!(!screen(&s, goal).contains("Newest words."));
    s.run("G");
    assert!(screen(&s, goal).contains("Newest words."));

    // The wheel over the screen scrolls the chat.
    s.send(Event::Scroll {
        session: A,
        window: None,
        lines: -5,
        offset: 0,
    });
    s.settle();
    assert!(!screen(&s, goal).contains("Newest words."));

    // c opens the same chat large, ready to type; from there c goes back.
    s.run("c");
    let chat = "*shop · chat*";
    until(&mut s, |s| {
        showing(s) == chat && screen(s, chat).contains("Newest words.")
    });
    assert!(s.editor.surfaces().by_name(chat).unwrap().focus.is_some());
    s.run("ESC");
    s.run("k");
    assert!(screen(&s, chat).contains("1 line below"));
    s.run("c");
    until(&mut s, |s| showing(s) == goal);

    // In a narrow window the large chat wraps at what the window says it shows, less the
    // padding: no row is cut and no word is lost.
    let window = s.editor.session(A).unwrap().window().id;
    s.send(Event::Columns {
        session: A,
        window,
        columns: 60,
        margin: 0,
    });
    let long: Vec<String> = (1..=40).map(|n| format!("item{n:02}")).collect();
    write("said", &long.join(" "));
    s.run("g");
    s.run("c");
    until(&mut s, |s| showing(s) == chat);
    // It was left scrolled up a line.
    s.run("ESC");
    s.run("G");
    until(&mut s, |s| screen(s, chat).contains("item40"));
    let shown = screen(&s, chat);
    let wrapped: Vec<&str> = shown.lines().filter(|l| l.contains("item")).collect();
    assert!(
        wrapped.len() > 1 && wrapped.iter().all(|l| l.len() <= 58),
        "{shown}"
    );
    assert_eq!(wrapped.join(" "), long.join(" "));
    s.run("c");
    until(&mut s, |s| showing(s) == goal);

    // A window too short for the chat: i opens it large instead.
    s.send(Event::Viewport {
        session: A,
        rows: 14,
    });
    s.run("i");
    until(&mut s, |s| showing(s) == chat);
}

/// The open menu's entries: keys, words, and why not if it cannot act now.
fn entries(s: &Server) -> Vec<(String, String, Option<String>)> {
    let menu = s.editor.session(A).unwrap().menu().expect("a menu");
    menu.entries
        .iter()
        .map(|one| {
            let keys: Vec<String> = one.keys.iter().map(ToString::to_string).collect();
            let why = one.off.then(|| one.value.clone());
            (keys.join(" "), one.description.clone(), why)
        })
        .collect()
}

/// Why the menu's entry of these keys cannot act now; None if it can.
fn why_not(s: &Server, keys: &str) -> Option<String> {
    let all = entries(s);
    let found = all.iter().find(|one| one.0 == keys);
    found
        .unwrap_or_else(|| panic!("no {keys} in {all:?}"))
        .2
        .clone()
}

/// Every key a mode binds is in the menu open now, which this leaves.
fn lists_every_key(s: &mut Server, mode: &str) {
    let shown: Vec<String> = entries(s)
        .iter()
        .map(|one| format!("[{}]", one.0))
        .collect();
    s.run("C-g");
    s.command(
        "mode-keys",
        "C-c 8",
        &format!(
            r#"(message! cx (apply string-append (map (lambda (b) (string-append "[" (car b) "]")) (keymap-bindings cx "{mode}"))))"#
        ),
    );
    s.heard();
    s.run("C-c 8");
    let bound = s.heard().pop().unwrap();
    assert!(bound.matches('[').count() > 5, "{bound}");
    let missing: Vec<&str> = bound
        .split_inclusive(']')
        // A prefix with a name runs nothing.
        .filter(|key| *key != "[T]" && *key != "[C]")
        .filter(|key| !shown.iter().any(|one| one == key))
        .collect();
    assert!(missing.is_empty(), "{mode}: {missing:?} not in {shown:?}");
}

/// `D` removes the node in focus once the user says so, its worker stopped and what waited on
/// it ready; a done node and "Keep it" change nothing. `?` shows every key of each screen, with
/// what cannot be done to the node in focus and why.
#[test]
fn a_node_is_removed_after_asking_and_the_menu_has_every_key() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-remove", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    std::fs::create_dir(root.join(".git")).unwrap();
    let store = directory.0.join("board.db");
    let engine = Arc::new(Engine::new(
        Store::open(&store).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    engine
        .call(
            "board.new_goal",
            json!({"project": root.to_str().unwrap(), "title": "Loans"}),
        )
        .unwrap();
    let goals = engine.call("board.goals", json!({})).unwrap();
    let project = goals["goals"][0]["project"].as_str().unwrap().to_owned();
    let slug = goals["goals"][0]["goal"].as_str().unwrap().to_owned();
    let add = |title: &str, needs: &[i64]| {
        engine
            .call(
                "board.add_node",
                json!({"project": project, "goal": slug, "title": title, "needs": needs}),
            )
            .unwrap()["node"]["id"]
            .as_i64()
            .unwrap()
    };
    let schema = add("Schema", &[]);
    let save = add("Save", &[schema]);
    let load = add("Load", &[save]);
    let check = add("Check", &[save, load]);
    let spare = add("Spare", &[schema]);
    seed(&store, |tx| {
        go(
            tx,
            schema,
            &[
                (NodeAction::Start, Actor::Engine),
                (NodeAction::Complete, Actor::Agent),
                (NodeAction::Accept, Actor::User),
            ],
        );
        go(tx, save, &[(NodeAction::Start, Actor::Engine)]);
        running(tx, save, "worker");
    });
    let status = |title: &str| node_of(&engine, &project, &slug, title)["shown"].clone();

    let mut s = Server::new();
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );
    s.run("C-c b t");
    until(&mut s, |s| {
        rows(s, "*board: goals*", "table", "goals")
            .iter()
            .any(|row| row.contains("Loans"))
    });
    s.run("?");
    assert_eq!(why_not(&s, "D"), None);
    lists_every_key(&mut s, "board-goals-mode");
    s.run("? RET");
    let goal = format!("*{slug} · goal*");
    until(&mut s, |s| focus(s, &goal).is_some());
    let on = |s: &mut Server, id: i64| {
        s.command(
            "goal-focus",
            "C-c 7",
            &format!(r#"(ui-update! cx "{goal}" (lambda (st) (hash-insert st 'focus {id})))"#),
        );
        s.run("C-c 7");
        assert_eq!(focus(s, &goal), Some(id));
        s.heard();
    };
    let question = |s: &Server| {
        let prompt = s.editor.session(A).unwrap().prompt().expect("a question");
        prompt.label().to_owned()
    };

    // The foot has the key that shows the rest.
    assert!(screen(&s, &goal).contains("all keys"));

    // A done node stays, and says why; the menu says so too, stays open and changes nothing.
    on(&mut s, schema);
    s.run("D");
    assert!(s.editor.session(A).unwrap().prompt().is_none());
    assert_eq!(
        s.heard().last().unwrap(),
        &format!("#{schema} stays: its work is merged")
    );
    s.run("?");
    assert_eq!(why_not(&s, "D").as_deref(), Some("its work is merged"));
    assert_eq!(why_not(&s, "p").as_deref(), Some("no worker"));
    assert_eq!(why_not(&s, "RET"), None);
    s.run("D");
    assert_eq!(s.heard().last().unwrap(), "Remove: its work is merged");
    assert!(s.editor.session(A).unwrap().menu().is_some());
    lists_every_key(&mut s, "board-goal-mode");
    assert_eq!(status("Schema"), "done");

    // A running node: the question says what goes and what can then start. Kept, it stays.
    on(&mut s, save);
    s.run("D");
    let said = question(&s);
    assert!(said.contains(&format!("Remove #{save} Save?")), "{said}");
    assert!(said.contains("Its worker is stopped"), "{said}");
    assert!(said.contains(&format!("#{load} can then start")), "{said}");
    assert!(said.contains("branch and worktree are kept"), "{said}");
    answer(&mut s, "Keep it");
    assert_eq!(status("Save"), "running");
    assert_eq!(status("Load"), "pending");

    // From the menu, the key acts on the node in focus.
    s.run("?");
    assert_eq!(why_not(&s, "p"), None);
    s.run("D");
    answer(&mut s, "Remove it");
    until(&mut s, |_| status("Save") == "removed");
    // Its worker was asked to stop: there is no host at /nowhere, and the message says so.
    until(&mut s, |s| {
        s.said
            .iter()
            .any(|(_, one)| one.contains(&format!("Removed node #{save}")) && one.contains("host"))
    });
    assert_eq!(status("Load"), "ready");
    assert_eq!(status("Check"), "pending");
    until(&mut s, |s| !screen(s, &goal).contains(" Save"));
    // The focus is on a node beside it, in the same layer.
    assert_eq!(focus(&s, &goal), Some(spare));

    // A ready one, with no worker.
    on(&mut s, load);
    s.run("D");
    let said = question(&s);
    assert!(!said.contains("worker is"), "{said}");
    assert!(said.contains(&format!("#{check} can then start")), "{said}");
    answer(&mut s, "Remove it");
    until(&mut s, |_| status("Load") == "removed");
    assert_eq!(status("Check"), "ready");

    // The plan's node stays, whoever asks.
    let view = engine
        .call("board.goal_view", json!({"project": project, "goal": slug}))
        .unwrap();
    let refused = engine.call(
        "board.node_action",
        json!({"node": view["plan"]["id"], "action": "cancel", "by": "user"}),
    );
    assert!(refused.unwrap_err().to_string().contains("drop the goal"));

    // The large chat and the agents have theirs.
    s.run("c");
    until(&mut s, |s| showing(s).ends_with("chat*"));
    s.run("ESC ?");
    lists_every_key(&mut s, "board-chat-mode");
    s.run("C-c b a");
    until(&mut s, |s| showing(s) == "*board: agents*");
    s.run("?");
    lists_every_key(&mut s, "board-agents-mode");
}

/// Dropping a goal names the key that lists what it left; there, the clean worktree goes and
/// the one with changes is kept and named.
#[test]
fn the_worktrees_a_dropped_goal_left_are_listed_and_the_clean_ones_removed() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-worktrees", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .status()
            .unwrap();
        assert!(done.success(), "git {args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "first"]);
    let engine = Arc::new(Engine::new(
        Store::open(&directory.0.join("board.db")).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let project = root.to_str().unwrap();
    let goal = json!({"project": project, "deliverable": {"title": "Auth", "slug": "auth"}});
    engine.call("board.set_deliverable", goal).unwrap();
    let tree = |title: &str| {
        let node = json!({"project": project, "goal": "auth", "title": title});
        let made = engine.call("board.add_node", node).unwrap();
        board_git::ensure_node(&root, "auth", made["node"]["id"].as_i64().unwrap()).unwrap()
    };
    let told = |s: &Server| {
        let lines: Vec<&str> = s.said.iter().map(|(_, text)| text.as_str()).collect();
        lines.join("\n")
    };
    let clean = tree("Login");
    let dirty = tree("Logout");
    std::fs::write(dirty.join("draft.txt"), "draft\n").unwrap();

    let mut s = Server::new();
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );
    s.run("C-c b t");
    until(&mut s, |s| {
        !rows(s, "*board: goals*", "table", "goals").is_empty()
    });
    s.run("D");
    answer(&mut s, "Drop it");
    until(&mut s, |s| {
        told(s).contains("2 worktrees kept: W in the goals")
    });
    // With no goal left, W still lists them.
    s.run("W");
    let list = "*board: worktrees*";
    until(&mut s, |s| rows(s, list, "table", "worktrees").len() == 2);
    assert_eq!(showing(&s), list);
    let listed = rows(&s, list, "table", "worktrees");
    assert!(
        listed[0].contains("Login") && listed[0].contains("clean"),
        "{listed:?}"
    );
    assert!(listed[1].contains("uncommitted changes"), "{listed:?}");
    s.run("?");
    assert_eq!(why_not(&s, "x"), None);
    lists_every_key(&mut s, "board-worktrees-mode");
    s.run("j");
    until(&mut s, |s| {
        screen(s, list).contains(dirty.file_name().unwrap().to_str().unwrap())
    });
    assert!(
        screen(&s, list).contains("auth · #"),
        "{}",
        screen(&s, list)
    );
    s.run("a");
    until(&mut s, |s| screen(s, list).contains("1 chosen"));
    s.run("m");
    until(&mut s, |s| screen(s, list).contains("2 chosen"));
    // Asked first: kept unless the answer says so.
    s.run("x");
    answer(&mut s, "Keep");
    assert!(clean.exists());
    s.run("x");
    answer(&mut s, "Remove");
    until(&mut s, |s| {
        told(s).contains("Removed 1 worktree, kept 1: it has uncommitted changes")
    });
    assert!(!clean.exists());
    assert!(dirty.join("draft.txt").exists());
    until(&mut s, |s| rows(s, list, "table", "worktrees").len() == 1);
    // The kept one is named on the screen, until the next move.
    let shown = screen(&s, list);
    assert!(shown.contains("Kept auth · #"), "{shown}");
    assert!(
        shown.contains("Logout: it has uncommitted changes"),
        "{shown}"
    );
    s.run("j");
    until(&mut s, |s| !screen(s, list).contains("Kept auth"));
}

/// `w` marks the node in focus for the user's review and takes the mark off, `W` every node, the
/// second question of `e` too; what waits for the master is not counted as needing the user.
#[test]
fn w_marks_a_node_for_review_and_the_rest_wait_for_the_master() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-review", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    std::fs::create_dir(root.join(".git")).unwrap();
    let store = directory.0.join("board.db");
    let engine = Arc::new(Engine::new(
        Store::open(&store).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let mut s = Server::new();
    visit(
        &mut s,
        root.join("src/lib.rs").to_str().unwrap(),
        "fn main() {}\n",
    );
    // The New goal form says who accepts, and its key marks every node of the goal.
    s.run("C-c b n");
    until(&mut s, |s| showing(s) == "*board: new goal*");
    type_in(&mut s, "Loans");
    s.run("C-c w");
    s.run("C-c C-c");
    until(&mut s, |_| {
        engine.call("board.goals", json!({})).unwrap()["goals"][0]["goal"] == "loans"
    });
    let goals = engine.call("board.goals", json!({})).unwrap();
    let project = goals["goals"][0]["project"].as_str().unwrap().to_owned();
    let view = || {
        engine
            .call(
                "board.goal_view",
                json!({"project": project, "goal": "loans"}),
            )
            .unwrap()
    };
    assert_eq!(view()["review_all"], true);
    let add = |title: &str| {
        engine
            .call(
                "board.add_node",
                json!({"project": project, "goal": "loans", "title": title}),
            )
            .unwrap()["node"]["id"]
            .as_i64()
            .unwrap()
    };
    let schema = add("Schema");
    let push = add("Push");
    let plan = view()["plan"]["id"].as_i64().unwrap();
    seed(&store, |tx| {
        for run in tx.read().live_runs().unwrap() {
            tx.set_run_state(run.id, RunState::Killed, 1, None).unwrap();
        }
        running(tx, plan, "master");
        go(
            tx,
            schema,
            &[
                (NodeAction::Start, Actor::Engine),
                (NodeAction::Complete, Actor::Agent),
            ],
        );
    });
    let marked = |title: &str| node_of(&engine, &project, "loans", title)["user_review"].clone();
    let goal = "*loans · goal*";
    until(&mut s, |s| showing(s) == goal);
    s.run("g");
    until(&mut s, |s| {
        screen(s, goal).contains(&format!("#{schema} Schema to review"))
    });
    assert!(screen(&s, goal).contains("1 to review"));
    assert!(screen(&s, goal).contains("◆ you review · ready"));

    // Remote Control: no line while it is off, and a master that is not Claude Code says why.
    assert!(!screen(&s, goal).contains("Remote Control"));
    s.run("C c");
    let heard = s.heard();
    assert!(
        heard.iter().any(|m| m.contains("has no Remote Control")),
        "{heard:?}"
    );
    s.run("C y");
    let heard = s.heard();
    assert!(
        heard
            .iter()
            .any(|m| m == "Remote Control is off: C c turns it on"),
        "{heard:?}"
    );
    // On: the link is on the screen, whole in its buffer, and copied and opened by its keys.
    let link = "https://claude.ai/code/session_01MadeUp";
    let master = view()["master"]["run"].to_string();
    let hook = json!({"event": "PreToolUse", "payload": {"session_id": "s1", "cwd": "/p",
                      "vyne_run": master, "vyne_bridge": "session_01MadeUp"}});
    engine.call("board.hook", hook).unwrap();
    s.run("g");
    until(&mut s, |s| screen(s, goal).contains(link));
    assert!(screen(&s, goal).contains("Remote Control on"));
    // A window too short for the link still says that it is on.
    // (A late refresh measures the window again, so its size is sent until it holds.)
    for (rows, whole) in [(16, false), (50, true)] {
        s.command(
            "goal-rows",
            "C-c 9",
            &format!(r#"(ui-update! cx "{goal}" (lambda (st) (hash-insert st 'rows {rows})))"#),
        );
        let held = (0..20).any(|_| {
            s.run("C-c 9");
            let shown = screen(&s, goal);
            shown.contains(link) == whole && shown.contains("◉ remote on") != whole
        });
        assert!(held, "{rows} rows: {}", screen(&s, goal));
    }
    s.run("C y");
    // (How the goal's master start ended may be said late, after it.)
    let heard = s.heard();
    assert!(heard.iter().any(|m| m == "The link is copied"), "{heard:?}");
    s.run("C o");
    let asked = s.editor.session(A).unwrap().prompt().expect("where to");
    assert!(asked.label().contains(link), "{}", asked.label());
    s.run("C-g");
    s.run("C s");
    until(&mut s, |s| {
        s.editor.buffers().any(|(_, open)| {
            open.name() == "*board: remote control*"
                && open.buffer().text().to_string().contains(link)
        })
    });
    s.run("C-x b");
    answer(&mut s, goal);
    until(&mut s, |s| showing(s) == goal);

    // W asks before the marks go, as they are the goal's gate.
    s.run("W");
    answer(&mut s, "Keep them waiting for me");
    assert_eq!(marked("Push"), true);
    s.run("W");
    answer(&mut s, "Let the master accept them");
    until(&mut s, |_| {
        marked("Push") == false && marked("Schema") == false
    });
    until(&mut s, |s| screen(s, goal).contains("1 with the master"));
    let shown = screen(&s, goal);
    assert!(shown.contains("the master reviews it"), "{shown}");
    assert!(shown.contains("0 to review"), "{shown}");
    assert!(!shown.contains("Schema to review"), "{shown}");
    assert!(!shown.contains("◆ you review ·"), "{shown}");
    let goals = engine.call("board.goals", json!({})).unwrap();
    assert_eq!(goals["goals"][0]["need_you"], 0, "{goals}");

    // w on the node in focus, and again.
    let on = |s: &mut Server, id: i64| {
        s.command(
            "goal-focus",
            "C-c 7",
            &format!(r#"(ui-update! cx "{goal}" (lambda (st) (hash-insert st 'focus {id})))"#),
        );
        s.run("C-c 7");
    };
    on(&mut s, push);
    s.run("w");
    until(&mut s, |_| marked("Push") == true);
    until(&mut s, |s| screen(s, goal).contains("◆ you review · ready"));
    s.run("RET");
    until(&mut s, |s| {
        s.editor.buffers().any(|(_, open)| {
            open.name() == "*board: node*"
                && open
                    .buffer()
                    .text()
                    .to_string()
                    .contains("when done: waits for you: marked for your review")
        })
    });
    assert_eq!(showing(&s), goal);
    on(&mut s, push);
    s.run("w");
    until(&mut s, |_| marked("Push") == false);

    // e asks for the title, then who accepts the node.
    until(&mut s, |s| !screen(s, goal).contains("◆ you review ·"));
    s.run("e");
    s.run("RET");
    answer(&mut s, "It waits for my review");
    until(&mut s, |_| marked("Push") == true);

    // The user may accept what waits for the master too.
    on(&mut s, schema);
    s.run("a");
    until(&mut s, |_| {
        node_of(&engine, &project, "loans", "Schema")["shown"] == "done"
    });
    s.run("w");
    assert!(
        s.heard().last().unwrap().contains("is done: it is not"),
        "a done node has no review"
    );
}

/// A goal made before Vyne was started: RET opens it as soon as the list shows it, with no
/// move to its row first.
#[test]
fn ret_opens_the_goal_of_a_list_just_shown() {
    let _turn = ONE_ENGINE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let directory = Directory::with("board-goals-ret", &["shop/src/lib.rs"]);
    let root = directory.0.join("shop");
    std::fs::create_dir(root.join(".git")).unwrap();
    let engine = Arc::new(Engine::new(
        Store::open(&directory.0.join("board.db")).unwrap(),
        None,
        Arc::new(|| 1_000),
        Timing::default(),
    ));
    engine
        .call("board.new_goal", json!({"project": root, "title": "Shop"}))
        .unwrap();
    let asked = engine.clone();
    vyne_script::set_board_call(move |tool, args| asked.call(tool, args));
    let mut s = Server::new();
    s.run("C-c b t");
    until(&mut s, |s| screen(s, "*board: goals*").contains("1 goal"));
    s.run("RET");
    assert_eq!(showing(&s), "*shop · goal*");
}
