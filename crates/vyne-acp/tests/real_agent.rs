//! Against a real agent, which the fake ones of `agents.rs` stand in for. Skipped unless
//! `VYNE_ACP_REAL` names one, as a command and its arguments separated by spaces, such as
//! `opencode acp` or `gemini --acp`. It uses that agent's account.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use vyne_acp::model::{Entry, Role};
use vyne_acp::{Agent, Config, Options, Turn};

#[test]
fn a_real_agent_answers_a_prompt() {
    let Ok(line) = std::env::var("VYNE_ACP_REAL") else {
        return;
    };
    let mut words = line.split_whitespace().map(str::to_owned);
    let command = words.next().expect("a command");
    let directory = std::env::temp_dir().join(format!("vyne-acp-real-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    for v2 in [false, true] {
        let config = Config {
            name: command.clone(),
            command: command.clone(),
            args: words.clone().collect(),
            env: vec![],
            v2,
        };
        let mut options = Options::new(&directory);
        options.headless = true;
        let agent = Agent::spawn(&config, options).expect("the agent starts");
        eprintln!("asked for v2: {v2}, settled on {:?}", agent.version);
        agent.new_session().expect("a session");
        agent
            .prompt("Reply with the single word pong and nothing else.", &[])
            .unwrap();
        let turn = agent.wait_idle(Duration::from_secs(180), &AtomicBool::new(false));
        let said: String = agent.with(|s| {
            s.entries
                .iter()
                .filter_map(|e| match e {
                    Entry::Message(m) if m.role == Role::Agent => Some(m.text.clone()),
                    _ => None,
                })
                .collect()
        });
        let entries = agent.with(|s| format!("{:?}", s.entries));
        agent.stop();
        // A turn that ended as it should, with no reason or the agent's own.
        assert!(
            matches!(&turn, Turn::Idle(None))
                || matches!(&turn, Turn::Idle(Some(r)) if r == "end_turn"),
            "{turn:?}, {entries}"
        );
        assert!(said.to_lowercase().contains("pong"), "{said:?}, {entries}");
    }
    let _ = std::fs::remove_dir_all(&directory);
}
