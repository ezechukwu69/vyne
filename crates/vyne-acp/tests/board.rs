//! `VyneAcpAgent` through the fake agent's program.

use std::path::PathBuf;
use std::time::Duration;

use vyne_acp::board::{AcpError, AcpRequest, Cancel, VyneAcp, VyneAcpAgent, extract_json};
use vyne_acp::{Config, Version};

fn agent(args: &[&str], v2: bool) -> VyneAcp {
    VyneAcp::new(vec![Config {
        name: "fake".into(),
        command: env!("CARGO_BIN_EXE_fake-acp-agent").into(),
        args: args.iter().map(|a| (*a).to_owned()).collect(),
        env: vec![],
        v2,
    }])
}

fn request(prompt: &str) -> AcpRequest {
    AcpRequest {
        prompt: prompt.into(),
        schema: None,
        agent: None,
        model: None,
        tools: vec![],
        cwd: std::env::temp_dir(),
        timeout: Duration::from_secs(10),
    }
}

#[test]
fn a_run_gives_the_same_answer_on_both_versions_and_reports_which_one_it_used() {
    for (speaks, version) in [
        (&["1"][..], Version::V1),
        (&["2"], Version::V2),
        (&["1", "2"], Version::V2),
    ] {
        let acp = agent(speaks, true);
        assert!(acp.available());
        assert_eq!(acp.version(), None);
        let answer = acp.run(&request("json"), &Cancel::default()).unwrap();
        assert_eq!(
            answer.json,
            Some(serde_json::json!({"answer": 42})),
            "{speaks:?}"
        );
        assert_eq!(
            (answer.stop.as_str(), answer.version),
            ("end_turn", version.number())
        );
        assert_eq!(acp.version(), Some(version.number()));
    }
}

#[test]
fn what_it_asked_for_is_refused_and_said_because_nobody_can_be_asked() {
    let answer = agent(&["1"], true)
        .run(&request("ask"), &Cancel::default())
        .unwrap();
    assert_eq!(answer.text, "outcome: no");
    assert_eq!(answer.refused.len(), 1);
    assert!(answer.refused[0].contains("cargo test"));
}

#[test]
fn a_run_can_be_cancelled_and_can_time_out() {
    let acp = agent(&["2"], true);
    let cancel = Cancel::default();
    let stop = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        stop.cancel();
    });
    assert!(matches!(
        acp.run(&request("loop"), &cancel),
        Err(AcpError::Cancelled)
    ));
    let mut short = request("loop");
    short.timeout = Duration::from_millis(300);
    assert!(matches!(
        acp.run(&short, &Cancel::default()),
        Err(AcpError::TimedOut)
    ));
}

#[test]
fn models_are_what_the_agent_named_after_a_run_and_a_missing_agent_is_unavailable() {
    let acp = agent(&["2"], true);
    assert_eq!(acp.models().len(), 1);
    acp.run(&request("hello"), &Cancel::default()).unwrap();
    let models: Vec<String> = acp.models().into_iter().map(|m| m.model).collect();
    assert_eq!(models, ["small", "big"]);
    let mut asked = request("hello");
    asked.model = Some("big".into());
    assert!(acp.run(&asked, &Cancel::default()).is_ok());
    let none = VyneAcp::new(vec![Config {
        command: "/no/such/agent".into(),
        ..acp_config()
    }]);
    assert!(!none.available());
    assert!(matches!(
        none.run(&request("hello"), &Cancel::default()),
        Err(AcpError::Unavailable(_))
    ));
    let _ = PathBuf::new();
}

fn acp_config() -> Config {
    Config {
        name: "x".into(),
        command: String::new(),
        args: vec![],
        env: vec![],
        v2: true,
    }
}

#[test]
fn json_is_found_in_a_fence_and_among_words() {
    assert_eq!(
        extract_json("{\"a\": 1}"),
        Some(serde_json::json!({"a": 1}))
    );
    assert_eq!(
        extract_json("Sure:\n```json\n[1, 2]\n```\nDone."),
        Some(serde_json::json!([1, 2]))
    );
    assert_eq!(
        extract_json("The value is {\"a\": {\"b\": 2}} as asked"),
        Some(serde_json::json!({"a": {"b": 2}}))
    );
    assert_eq!(extract_json("no json here"), None);
}
