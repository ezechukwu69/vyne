//! The board's orchestrator (M42) over `VyneAcp` and the fake agent, on ACP v1 and v2 alike:
//! the orchestrator sees only the `VyneAcpAgent` contract, so the answers are the same.
//! No real model or API is called.

use std::sync::Arc;

use board_orchestrator::{Assigned, Grouping, Orchestrator, PlanRequest, VyneAcpBackend};
use board_store::Store;
use board_sync::{Engine, Timing};
use serde_json::{Value, json};
use vyne_acp::Config;
use vyne_acp::board::{Cancel, VyneAcp, VyneAcpAgent};

fn acp(speaks: &[&str]) -> Arc<VyneAcp> {
    Arc::new(VyneAcp::new(vec![Config {
        name: "fake".into(),
        command: env!("CARGO_BIN_EXE_fake-acp-agent").into(),
        args: speaks.iter().map(|a| (*a).to_owned()).collect(),
        env: vec![],
        v2: true,
    }]))
}

fn rig(acp: Arc<VyneAcp>) -> (Arc<Engine>, Orchestrator<impl board_orchestrator::Sink>) {
    let engine = Arc::new(Engine::new(
        Store::in_memory().unwrap(),
        None,
        Arc::new(|| 10_000),
        Timing::default(),
    ));
    let sink = Arc::clone(&engine);
    let orchestrator = Orchestrator::new(
        move |tool: &str, args: Value| sink.call(tool, args),
        Box::new(VyneAcpBackend::new(acp)),
        std::env::temp_dir(),
    );
    (engine, orchestrator)
}

fn card(engine: &Engine, title: &str) -> i64 {
    let made = engine
        .call(
            "board.add_card",
            json!({ "project": "/p", "stage": "build", "title": title }),
        )
        .unwrap();
    made["card"]["id"].as_i64().unwrap()
}

#[test]
fn plan_and_assign_work_the_same_over_acp_v1_and_v2() {
    for (speaks, version) in [(&["1"][..], 1), (&["2"], 2), (&["1", "2"], 2)] {
        let agent = acp(speaks);
        let (engine, orchestrator) = rig(Arc::clone(&agent));
        let cancel = Cancel::default();

        let request = PlanRequest {
            title: "Export".into(),
            description: String::new(),
            criteria: vec![],
        };
        let id = orchestrator.plan("/p", &request, &cancel).unwrap();
        let plans = engine
            .call("board.plans", json!({ "project": "/p" }))
            .unwrap();
        assert_eq!(plans["plans"][0]["id"], id, "{speaks:?}");
        assert_eq!(
            plans["plans"][0]["plan"]["items"][1]["title"],
            "Write the file"
        );
        assert_eq!(agent.version(), Some(version), "{speaks:?}");

        // Approving the plan is the user's, and makes the Build cards.
        let approved = engine
            .call("board.approve_plan", json!({ "plan_id": id }))
            .unwrap();
        assert_eq!(approved["cards"].as_array().unwrap().len(), 2);

        let sure = card(&engine, "Add the export command");
        assert_eq!(
            orchestrator.assign("/p", sure, &cancel).unwrap(),
            Assigned {
                card_id: sure,
                assigned: true
            },
            "{speaks:?}"
        );
        let unsure = card(&engine, "UNSURE what this is");
        assert_eq!(
            orchestrator.assign("/p", unsure, &cancel).unwrap(),
            Assigned {
                card_id: unsure,
                assigned: false
            },
            "{speaks:?}"
        );
        let held = engine
            .call("board.card", json!({ "card_id": unsure }))
            .unwrap();
        assert_eq!(held["card"]["status"], "needs_you");
        assert_eq!(held["assignment"]["confidence"], 30);

        // The calls were logged, and the fake agent's answers parsed from a fenced block.
        let calls = engine.call("board.orchestrator_calls", json!({})).unwrap();
        assert_eq!(calls["calls"].as_array().unwrap().len(), 3, "{speaks:?}");
        assert!(
            calls["calls"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["ok"] == true)
        );
    }
}

#[test]
fn an_agent_that_is_not_there_leaves_the_scanners_grouping() {
    let missing = Arc::new(VyneAcp::new(vec![Config {
        name: "none".into(),
        command: "no-such-acp-program".into(),
        args: vec![],
        env: vec![],
        v2: true,
    }]));
    let dir = std::env::temp_dir().join(format!("orchestrator-acp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("ROADMAP.md"),
        "# Roadmap\n- [ ] Add the export command\n",
    )
    .unwrap();
    let project = dir.to_string_lossy().into_owned();
    let (engine, orchestrator) = rig(missing);
    engine
        .call("board.import_scan", json!({ "project": project }))
        .unwrap();
    engine.wait_for_imports();
    let done = orchestrator
        .group_import(&project, &Cancel::default())
        .unwrap();
    assert!(matches!(done, Grouping::Fallback(_)), "{done:?}");
    std::fs::remove_dir_all(dir).unwrap();
}
