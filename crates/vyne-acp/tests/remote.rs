//! Remote agents without a remote: a fake `ssh` (a script that logs how it was called and runs
//! the script it was given here) stands in for the connection. The fake ACP agent is started
//! through it, and its reads, writes and commands are shown to have gone through it too.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use vyne_acp::carry::{Plan, prepare};
use vyne_acp::model::{Entry, Role};
use vyne_acp::remote::{Remote, Via};
use vyne_acp::{Agent, Answer, Config, Options};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vyne-remote-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The path as the shell will name it (macOS's temp folder is behind a link).
    dir.canonicalize().unwrap()
}

/// A fake `ssh` that logs its arguments to `log` and runs its last one with `sh`.
fn fake_ssh(dir: &Path) -> (Remote, PathBuf) {
    let log = dir.join("ssh.log");
    let program = dir.join("ssh");
    let script = format!(
        "#!/bin/sh\nprintf '%s askpass=%s\\n' \"$*\" \"$SSH_ASKPASS\" >> '{}'\ncase \" $* \" in *' -N '*) exit 0;; esac\nfor last; do :; done\nSHELL=/bin/sh exec /bin/sh -c \"$last\"\n",
        log.display()
    );
    std::fs::write(&program, script).unwrap();
    Command::new("chmod")
        .args(["+x", &program.display().to_string()])
        .status()
        .unwrap();
    let remote = Remote {
        via: Via::Ssh,
        host: "box".into(),
        program: Some(program),
        askpass: vec![("SSH_ASKPASS".into(), "/bin/echo".into())],
    };
    (remote, log)
}

fn said(agent: &Agent) -> String {
    agent.with(|s| {
        s.entries
            .iter()
            .filter_map(|e| match e {
                Entry::Message(m) if m.role == Role::Agent => Some(m.text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("|")
    })
}

fn finish(agent: &Agent) {
    agent.wait_idle(Duration::from_secs(20), &AtomicBool::new(false));
}

fn wait_for_ask(agent: &Agent) -> u64 {
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        if let Some(id) = agent.with(|s| s.asks.first().map(|a| a.id)) {
            return id;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("the agent asked nothing: {}", said(agent));
}

#[test]
fn an_acp_agent_runs_through_ssh_and_its_files_and_commands_are_served_there() {
    let dir = scratch("acp");
    let (remote, log) = fake_ssh(&dir);
    remote.open().unwrap();
    remote
        .check_program(env!("CARGO_BIN_EXE_fake-acp-agent"))
        .unwrap();
    assert!(
        remote
            .check_program("surely-not-installed-anywhere")
            .unwrap_err()
            .contains("not installed on box")
    );
    let file = dir.join("w.txt");
    std::fs::write(&file, "a\nb\nc\nd\ne\n").unwrap();
    let config = Config {
        name: "fake".into(),
        command: env!("CARGO_BIN_EXE_fake-acp-agent").into(),
        args: vec!["1".into()],
        env: vec![],
        v2: false,
    };
    let options = Options {
        remote: Some(remote),
        ..Options::new(&dir)
    };
    let agent = Agent::spawn(&config, options).unwrap();
    agent.new_session().unwrap();

    agent
        .prompt(&format!("read {}", file.display()), &[])
        .unwrap();
    finish(&agent);
    assert_eq!(said(&agent), "read: a\nb\nc\nd\ne\n");

    agent
        .prompt(&format!("write {}", file.display()), &[])
        .unwrap();
    let id = wait_for_ask(&agent);
    // The hunks are of the file there.
    assert_eq!(agent.with(|s| s.asks[0].files[0].hunks.len()), 2);
    agent.decide(id, 0, 0, true).unwrap();
    agent.decide(id, 0, 1, true).unwrap();
    finish(&agent);
    assert!(said(&agent).ends_with("|written"), "{}", said(&agent));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "A\nb\nc\nd\nE\n");

    agent.prompt("read /etc/hosts", &[]).unwrap();
    finish(&agent);
    assert!(said(&agent).contains("refused: the path must be absolute and inside the project"));

    agent.prompt("run", &[]).unwrap();
    let id = wait_for_ask(&agent);
    agent.answer(id, &Answer::AllowOnce).unwrap();
    finish(&agent);
    assert!(said(&agent).ends_with("|ran: hi"), "{}", said(&agent));
    agent.stop();

    let calls = std::fs::read_to_string(&log).unwrap();
    let quoted = |p: &Path| format!("'{}'", p.display());
    // The login asks through the editor, not refusing in batch mode; nothing else asks.
    let login = calls.lines().find(|l| l.contains(" -N ")).unwrap();
    assert!(login.contains("ControlMaster=auto") && login.ends_with("askpass=/bin/echo"));
    assert!(!login.contains("BatchMode"), "{login}");
    assert!(login.contains("NumberOfPasswordPrompts=1"), "{login}");
    assert!(calls.contains("fake-acp-agent'\\'' '\\''1'\\''"), "{calls}");
    assert!(
        calls.contains(&format!("cat -- {}", quoted(&file))),
        "{calls}"
    );
    assert!(calls.contains(&format!("cat > {}.vyne-part", quoted(&file))));
    assert!(calls.contains("'\\''echo'\\'' '\\''hi'\\''"), "{calls}");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@t", "-C"])
        .arg(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn the_project_is_cloned_there_with_unpushed_commits_and_uncommitted_work() {
    let dir = scratch("carry");
    let (remote, log) = fake_ssh(&dir);
    let local = dir.join("local");
    git(&dir, &["init", "-q", "--bare", "origin.git"]);
    git(&dir, &["clone", "-q", "origin.git", "local"]);
    std::fs::write(local.join("a.txt"), "one\n").unwrap();
    std::fs::write(local.join(".gitignore"), "secret\n").unwrap();
    git(&local, &["add", "."]);
    git(&local, &["commit", "-q", "-m", "first"]);
    git(&local, &["push", "-q", "origin", "HEAD"]);
    std::fs::write(local.join("b.txt"), "unpushed\n").unwrap();
    git(&local, &["add", "b.txt"]);
    git(&local, &["commit", "-q", "-m", "second"]);
    std::fs::write(local.join("a.txt"), "changed\n").unwrap();
    std::fs::write(local.join("new.txt"), "untracked\n").unwrap();
    std::fs::write(local.join("secret"), "ignored\n").unwrap();
    let status_before = git(&local, &["status", "--porcelain"]);

    let there = dir.join("there").display().to_string();
    let plan = Plan {
        clone: true,
        carry: true,
        worktree: None,
    };
    let work = prepare(&remote, &local, &there, &plan).unwrap();
    assert_eq!(work, there);
    let there = PathBuf::from(there);
    assert_eq!(
        git(&there, &["rev-parse", "HEAD"]),
        git(&local, &["rev-parse", "HEAD"])
    );
    let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
    assert_eq!(read(there.join("a.txt")), "changed\n");
    assert_eq!(read(there.join("b.txt")), "unpushed\n");
    assert_eq!(read(there.join("new.txt")), "untracked\n");
    assert!(!there.join("secret").exists());
    // Carried as uncommitted work, and this machine's project is as it was.
    let status = git(&there, &["status", "--porcelain"]);
    assert!(
        status.contains("M a.txt") && status.contains("?? new.txt"),
        "{status}"
    );
    assert_eq!(git(&local, &["status", "--porcelain"]), status_before);
    assert!(git(&local, &["for-each-ref", "refs/vyne"]).is_empty());

    // The folder is there now: carrying again needs a new worktree, which it gets.
    let again = Plan {
        carry: true,
        ..Plan::default()
    };
    let at = there.display().to_string();
    assert!(prepare(&remote, &local, &at, &again).is_err());
    let wt = dir.join("there-wt").display().to_string();
    let with_worktree = Plan {
        carry: true,
        worktree: Some((wt.clone(), "agent/x".into())),
        ..Plan::default()
    };
    assert_eq!(prepare(&remote, &local, &at, &with_worktree).unwrap(), wt);
    assert_eq!(read(PathBuf::from(&wt).join("a.txt")), "changed\n");
    // With nothing uncommitted, a folder that has the commit is sent nothing.
    git(&local, &["stash", "-u", "-q"]);
    std::fs::write(&log, "").unwrap();
    let clean = Plan {
        carry: true,
        worktree: Some((
            dir.join("there-wt2").display().to_string(),
            "agent/y".into(),
        )),
        ..Plan::default()
    };
    prepare(&remote, &local, &at, &clean).unwrap();
    assert!(!read(log.clone()).contains("vyne-carry-"));

    // An origin the host cannot clone: the whole history is sent instead.
    git(&local, &["stash", "pop", "-q"]);
    git(
        &local,
        &["remote", "set-url", "origin", "/nowhere/at/all.git"],
    );
    let elsewhere = dir.join("elsewhere").display().to_string();
    let fresh = Plan {
        clone: true,
        carry: true,
        worktree: None,
    };
    prepare(&remote, &local, &elsewhere, &fresh).unwrap();
    let elsewhere = PathBuf::from(elsewhere);
    assert_eq!(read(elsewhere.join("b.txt")), "unpushed\n");
    assert_eq!(read(elsewhere.join("a.txt")), "changed\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Against a real machine, only when `VYNE_REMOTE_HOST` names one (`ssh:name` or
/// `tailscale:name`): the connection, the program check, a file written and read back, and a
/// throwaway project cloned there with its uncommitted work, all in `~/vyne-smoke-<pid>`,
/// which is taken away after. `VYNE_REMOTE_ACP` (an agent's command line, such as
/// `opencode acp`) also starts that agent there and sees it answer.
#[test]
fn a_real_host_when_one_is_named() {
    let Ok(spec) = std::env::var("VYNE_REMOTE_HOST") else {
        return;
    };
    let remote = Remote::parse(&spec).unwrap().unwrap();
    if let Err(why) = remote.open() {
        panic!("{why}");
    }
    remote.check_program("sh").unwrap();
    assert!(
        remote
            .check_program("surely-not-installed-anywhere")
            .is_err()
    );
    let home = remote.expand("~").unwrap();
    let there = format!("{home}/vyne-smoke-{}", std::process::id());
    let dir = scratch("real");
    let local = dir.join("local");
    git(&dir, &["init", "-q", "local"]);
    std::fs::write(local.join("a.txt"), "one\n").unwrap();
    git(&local, &["add", "."]);
    git(&local, &["commit", "-q", "-m", "first"]);
    std::fs::write(local.join("a.txt"), "changed\n").unwrap();
    let plan = Plan {
        clone: true,
        carry: true,
        worktree: None,
    };
    let done = prepare(&remote, &local, &there, &plan);
    let read = remote.read(&format!("{there}/a.txt"));
    let wrote = remote.write(&format!("{there}/b.txt"), "written\n");
    let back = remote.read(&format!("{there}/b.txt"));
    let agent = std::env::var("VYNE_REMOTE_ACP").ok().map(|line| {
        let mut words = line.split_whitespace().map(str::to_owned);
        let config = Config {
            name: "real".into(),
            command: words.next().unwrap(),
            args: words.collect(),
            env: vec![],
            v2: true,
        };
        remote.check_program(&config.command)?;
        let options = Options {
            remote: Some(remote.clone()),
            ..Options::new(&there)
        };
        let agent = Agent::spawn(&config, options).map_err(|e| e.to_string())?;
        agent.new_session().map_err(|e| e.to_string())?;
        let version = agent.with(|s| s.version.number());
        agent.stop();
        Ok::<u32, String>(version)
    });
    let _ = remote.run(&format!("rm -rf {}", vyne_acp::remote::quote(&there)), b"");
    std::fs::remove_dir_all(&dir).unwrap();
    done.unwrap();
    assert_eq!(read.unwrap(), "changed\n");
    wrote.unwrap();
    assert_eq!(back.unwrap(), "written\n");
    if let Some(agent) = agent {
        eprintln!("the agent there settled on ACP v{}", agent.unwrap());
    }
}
