//! Remote agents without a remote: a fake `ssh` (a script that logs how it was called and runs
//! the script it was given here) stands in for the connection. The project is cloned and
//! carried there, and its folders listed, through it.

use std::path::{Path, PathBuf};
use std::process::Command;

use vyne_acp::carry::{Plan, prepare};
use vyne_acp::remote::{Remote, Via};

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
    assert_eq!(remote.folders("~").unwrap().0, home);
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
    let read = remote.run(
        &format!("cat {}", vyne_acp::remote::quote(&format!("{there}/a.txt"))),
        b"",
    );
    let _ = remote.run(&format!("rm -rf {}", vyne_acp::remote::quote(&there)), b"");
    std::fs::remove_dir_all(&dir).unwrap();
    done.unwrap();
    assert_eq!(read.unwrap(), b"changed\n");
}

#[test]
fn the_folders_there_are_listed_through_ssh_with_dot_dot_made_whole() {
    let dir = scratch("folders");
    let (remote, log) = fake_ssh(&dir);
    for sub in ["tree/b", "tree/a/inner", "tree/.hidden"] {
        std::fs::create_dir_all(dir.join(sub)).unwrap();
    }
    std::fs::write(dir.join("tree/file"), "").unwrap();
    let (whole, names) = remote
        .folders(&format!("{}/tree/a/..", dir.display()))
        .unwrap();
    assert_eq!(whole, dir.join("tree").display().to_string());
    assert_eq!(names, ["a", "b"]);
    let missing = remote
        .folders(&format!("{}/none", dir.display()))
        .unwrap_err();
    assert!(missing.contains("is not a folder on box"), "{missing}");
    assert!(std::fs::read_to_string(log).unwrap().contains("find ."));
}
