//! ACP agents for Scheme (M41): the helpers `agent.scm` draws its panel, approvals, plan,
//! picker and sessions overview from. Rust (`vyne-acp`) keeps each agent's state; these
//! read it as lists of text and do what the user chose. See `docs/features/agent.md`.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use vyne_acp::carry::{self, Plan};
use vyne_acp::model::{AskKind, Entry, Role, ToolStatus, Turn};
use vyne_acp::remote::{self, Remote};
use vyne_acp::{Agent, Answer, Config, Options, registry};

use crate::monitor::{self, Stop, Tracked};

static CONFIGS: Mutex<Option<Vec<Config>>> = Mutex::new(None);
/// The version each agent's last connection settled on, by the agent's name.
static VERSIONS: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

/// An ACP agent that can be started, and the version it was last given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub name: String,
    pub command: String,
    pub found: bool,
    pub asked_v2: bool,
    pub version: Option<u32>,
}

fn listing() -> Vec<Listing> {
    let versions = VERSIONS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    configs()
        .into_iter()
        .map(|c| Listing {
            version: versions.iter().find(|(n, _)| *n == c.name).map(|(_, v)| *v),
            found: registry::on_path(&c.command),
            asked_v2: c.v2,
            command: c.command,
            name: c.name,
        })
        .collect()
}

fn listing_file() -> Option<PathBuf> {
    vyne_core::state_directory().map(|d| d.join("board/acp-agents"))
}

/// Writes what the Agents screen of a Board window (another process) shows of the ACP
/// agents: a line of name, program, found, asked for v2 and the version, tab-separated.
fn publish() {
    // The tests of this crate must not write to the user's state directory.
    if cfg!(test) {
        return;
    }
    let Some(file) = listing_file() else { return };
    let text: String = listing()
        .iter()
        .map(|l| {
            let flag = |on: bool| if on { "yes" } else { "no" };
            let version = l.version.map_or("-".to_owned(), |v| v.to_string());
            let clean = |t: &str| t.replace(['\t', '\n'], " ");
            format!(
                "{}\t{}\t{}\t{}\t{version}\n",
                clean(&l.name),
                clean(&l.command),
                flag(l.found),
                flag(l.asked_v2)
            )
        })
        .collect();
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(file, text);
}

/// The ACP agents as the last `publish` of the server's process wrote them, for a window
/// process to show.
#[must_use]
pub fn read_listing() -> Vec<Listing> {
    let Some(text) = listing_file().and_then(|f| std::fs::read_to_string(f).ok()) else {
        // Nothing was started or defined yet: the agents there are by default.
        return listing();
    };
    text.lines()
        .filter_map(|line| {
            let mut c = line.split('\t');
            let (name, command, found, v2, version) =
                (c.next()?, c.next()?, c.next()?, c.next()?, c.next()?);
            Some(Listing {
                name: name.to_owned(),
                command: command.to_owned(),
                found: found == "yes",
                asked_v2: v2 == "yes",
                version: version.parse().ok(),
            })
        })
        .collect()
}

fn configs() -> Vec<Config> {
    let mut held = CONFIGS.lock().unwrap_or_else(PoisonError::into_inner);
    held.get_or_insert_with(registry::defaults).clone()
}

/// The configured agent of a name, or the first one on the PATH if the name is empty.
pub(crate) fn config_named(name: &str) -> Option<Config> {
    let all = configs();
    if name.is_empty() {
        all.into_iter()
            .find(|config| registry::on_path(&config.command))
    } else {
        all.into_iter().find(|config| config.name == name)
    }
}

fn agent(id: isize) -> Result<Arc<Agent>, String> {
    u64::try_from(id)
        .ok()
        .and_then(registry::get)
        .ok_or_else(|| format!("there is no agent session numbered {id}"))
}

fn row<const N: usize>(cells: [&str; N]) -> Vec<String> {
    cells.iter().map(|c| (*c).to_owned()).collect()
}

fn number(value: isize, what: &str) -> Result<u64, String> {
    u64::try_from(value).map_err(|_| format!("there is no such {what}"))
}

/// Adds or replaces an agent that can be started. Returns its name.
pub(crate) fn acp_define_agent(
    name: String,
    command: String,
    args: Vec<String>,
    v2: bool,
) -> String {
    let mut held = CONFIGS.lock().unwrap_or_else(PoisonError::into_inner);
    let all = held.get_or_insert_with(registry::defaults);
    let config = Config {
        name: name.clone(),
        command,
        args,
        env: Vec::new(),
        v2,
    };
    match all.iter_mut().find(|c| c.name == name) {
        Some(old) => *old = config,
        None => all.push(config),
    }
    drop(held);
    publish();
    name
}

/// Changes whether version 2 is asked for, for one agent.
pub(crate) fn acp_set_v2(name: String, v2: bool) -> Result<(), String> {
    let mut held = CONFIGS.lock().unwrap_or_else(PoisonError::into_inner);
    let all = held.get_or_insert_with(registry::defaults);
    let done = all
        .iter_mut()
        .find(|c| c.name == name)
        .map(|c| c.v2 = v2)
        .ok_or_else(|| format!("there is no agent named {name}"));
    drop(held);
    publish();
    done
}

/// The agents that can be started: name, program, arguments, "yes" if version 2 is asked
/// for, "yes" if the program is found.
pub(crate) fn acp_agents() -> Vec<Vec<String>> {
    let yes = |on: bool| if on { "yes" } else { "no" }.to_owned();
    configs()
        .iter()
        .map(|c| {
            vec![
                c.name.clone(),
                c.command.clone(),
                c.args.join(" "),
                yes(c.v2),
                yes(registry::on_path(&c.command)),
            ]
        })
        .collect()
}

/// Whether the Board is built in: the `board` feature, which is off while it is under review.
pub(crate) fn board_available() -> bool {
    cfg!(feature = "board")
}

/// Whether a program is found on the PATH.
pub(crate) fn program_on_path(program: String) -> bool {
    registry::on_path(&program)
}

/// Starts the agent of this name in this folder, and a session in it. It waits for the
/// agent, so it is for a task, not a command. Returns the session's number.
pub(crate) fn acp_start(name: String, cwd: String) -> Result<isize, String> {
    let config = configs()
        .into_iter()
        .find(|c| c.name == name)
        .ok_or_else(|| format!("there is no agent named {name}"))?;
    if !registry::on_path(&config.command) {
        return Err(format!(
            "{} is not on the PATH, so {name} cannot start",
            config.command
        ));
    }
    let options = Options {
        write_through: false,
        ..Options::new(PathBuf::from(&cwd))
    };
    let started = Agent::spawn(&config, options).map_err(|e| e.to_string())?;
    started.new_session().map_err(|e| e.to_string())?;
    {
        let version = started.with(|s| s.version.number());
        let mut known = VERSIONS.lock().unwrap_or_else(PoisonError::into_inner);
        known.retain(|(n, _)| *n != name);
        known.push((name.clone(), version));
    }
    publish();
    if let Some(pid) = started.pid {
        monitor::track(Tracked {
            pid,
            name: config.command.clone(),
            kind: "ACP agent".to_owned(),
            started_by: "the agent panel".to_owned(),
            why: format!("{name} in {cwd}"),
            group: false,
            stop: Stop::Allowed("The agent's session ends; what it was doing is lost".to_owned()),
        });
    }
    Ok(isize::try_from(registry::add(started)).unwrap_or(0))
}

/// How many times the agent's state has changed, to see whether to draw again.
pub(crate) fn acp_revision(id: isize) -> Result<isize, String> {
    Ok(agent(id)?.with(|s| isize::try_from(s.revision).unwrap_or(isize::MAX)))
}

fn turn_word(turn: &Turn) -> &'static str {
    match turn {
        Turn::Starting => "starting",
        Turn::Idle(_) => "idle",
        Turn::Running => "running",
        Turn::NeedsYou => "needs-you",
        Turn::Ended(_) => "ended",
    }
}

/// Everything the agent panel shows, as rows of text whose first cell says what the row is:
/// meta, msg, tool, change, note, plan, ask, hunk, config, choice, auth.
pub(crate) fn acp_snapshot(id: isize) -> Result<Vec<Vec<String>>, String> {
    let agent = agent(id)?;
    let prompts = agent.prompts().to_string();
    let mut rows = Vec::new();
    agent.with(|s| {
        let (stop, why) = match &s.turn {
            Turn::Idle(Some(reason)) => (reason.as_str(), ""),
            Turn::Ended(why) => ("", why.as_str()),
            _ => ("", ""),
        };
        let cwd = agent.options.cwd.display().to_string();
        rows.push(row([
            "meta",
            &s.version.number().to_string(),
            &s.agent,
            turn_word(&s.turn),
            &s.title,
            &s.revision.to_string(),
            &s.session_id,
            &prompts,
            stop,
            why,
            &cwd,
            &agent.config.name,
        ]));
        for entry in &s.entries {
            match entry {
                Entry::Message(m) => {
                    let role = match m.role {
                        Role::User => "you",
                        Role::Agent => "agent",
                        Role::Thought => "thought",
                    };
                    rows.push(row(["msg", role, &m.id, &m.text]));
                }
                Entry::Note(text) => rows.push(row(["note", text])),
                Entry::Tool(t) => {
                    let output = t
                        .terminal
                        .as_deref()
                        .and_then(|id| agent.terminal_output(id))
                        .unwrap_or_else(|| t.output.clone());
                    rows.push(row([
                        "tool",
                        &t.id,
                        &t.title,
                        &t.kind,
                        t.status.map_or("pending", ToolStatus::word),
                        &t.locations.join(", "),
                        &output,
                        &t.input,
                        if t.cancellable { "yes" } else { "" },
                    ]));
                    for c in &t.changes {
                        rows.push(row([
                            "change",
                            &t.id,
                            &c.path,
                            &c.operation,
                            c.patch.as_deref().unwrap_or(""),
                        ]));
                    }
                }
            }
        }
        for p in &s.plan {
            rows.push(row(["plan", &p.content, &p.status]));
        }
        for ask in &s.asks {
            let kind = match ask.kind {
                AskKind::Permission { .. } => "permission",
                AskKind::Write => "write",
                AskKind::Command { .. } => "command",
            };
            let can_always = match &ask.kind {
                AskKind::Permission { options, tool_kind } => {
                    tool_kind == "execute" && options.iter().any(|o| o.kind == "allow_always")
                }
                AskKind::Command { .. } => true,
                AskKind::Write => false,
            };
            let id = ask.id.to_string();
            // The command and folder of a question about running one, for the panel's box.
            let (command, folder) = match &ask.kind {
                AskKind::Command { command, cwd } => (command.as_str(), cwd.as_str()),
                AskKind::Permission { tool_kind, .. } if tool_kind == "execute" => {
                    // Version 2 says the folder after the command.
                    ask.detail.rsplit_once("\nin ").unwrap_or((&ask.detail, ""))
                }
                _ => ("", ""),
            };
            let folder = if folder.is_empty() { &cwd } else { folder };
            let folder = match std::env::var("HOME") {
                Ok(home) if !home.is_empty() => match folder.strip_prefix(&home) {
                    Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("~{rest}"),
                    _ => folder.to_owned(),
                },
                _ => folder.to_owned(),
            };
            rows.push(row([
                "ask",
                &id,
                &ask.title,
                &ask.detail,
                kind,
                if ask.whole_only { "yes" } else { "" },
                if can_always { "yes" } else { "" },
                command,
                &folder,
            ]));
            for (f, file) in ask.files.iter().enumerate() {
                let f = f.to_string();
                if file.hunks.is_empty() {
                    // A patch that came as text, or a file with nothing to split.
                    rows.push(row([
                        "hunk", &id, &f, "0", &file.path, "whole", "", &file.new, "",
                    ]));
                }
                for (h, hunk) in file.hunks.iter().enumerate() {
                    let state = match file.decided[h] {
                        None => "undecided",
                        Some(true) => "accepted",
                        Some(false) => "rejected",
                    };
                    rows.push(row([
                        "hunk",
                        &id,
                        &f,
                        &h.to_string(),
                        &file.path,
                        state,
                        &hunk.old.concat(),
                        &hunk.new.concat(),
                        &(hunk.at + 1).to_string(),
                    ]));
                }
            }
        }
        for option in &s.config {
            rows.push(row([
                "config",
                &option.id,
                &option.name,
                &option.current,
                &option.category,
            ]));
            for (value, name) in &option.choices {
                rows.push(row(["choice", &option.id, value, name]));
            }
        }
        for (id, name) in &s.auth_methods {
            rows.push(row(["auth", id, name]));
        }
    });
    Ok(rows)
}

/// The sessions there are: number, agent name, version, state, folder, files changed, the
/// question waiting, why it ended.
pub(crate) fn acp_sessions() -> Vec<Vec<String>> {
    registry::all()
        .iter()
        .map(|(id, a)| {
            a.with(|s| {
                let files = s
                    .entries
                    .iter()
                    .filter_map(|e| match e {
                        Entry::Tool(t) => Some(t.changes.iter().map(|c| c.path.as_str())),
                        _ => None,
                    })
                    .flatten()
                    .collect::<BTreeSet<_>>()
                    .len();
                vec![
                    id.to_string(),
                    a.config.name.clone(),
                    s.version.number().to_string(),
                    turn_word(&s.turn).to_owned(),
                    a.options.cwd.display().to_string(),
                    files.to_string(),
                    s.asks
                        .first()
                        .map_or(String::new(), |ask| ask.title.clone()),
                    match &s.turn {
                        Turn::Ended(why) => why.clone(),
                        _ => String::new(),
                    },
                    a.started.elapsed().as_secs().to_string(),
                ]
            })
        })
        .collect()
}

pub(crate) fn acp_prompt(
    id: isize,
    text: String,
    attachments: Vec<Vec<String>>,
) -> Result<(), String> {
    let files: Vec<(String, String)> = attachments
        .into_iter()
        .filter_map(|a| {
            <[String; 2]>::try_from(a)
                .ok()
                .map(|[path, text]| (path, text))
        })
        .collect();
    agent(id)?.prompt(&text, &files)
}

/// The text of a file to mention to the agent, if it is text of at most 200,000 bytes.
pub(crate) fn acp_read_file(path: String) -> Result<String, String> {
    const LIMIT: u64 = 200_000;
    let size = std::fs::metadata(&path)
        .map_err(|e| format!("{path}: {e}"))?
        .len();
    if size > LIMIT {
        return Err(format!("{path} is {size} bytes: mention at most {LIMIT}"));
    }
    std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))
}

pub(crate) fn acp_cancel(id: isize) -> Result<(), String> {
    agent(id)?.cancel();
    Ok(())
}

pub(crate) fn acp_cancel_tool(id: isize, tool: String) -> Result<(), String> {
    agent(id)?.cancel_tool(&tool)
}

/// Ends the session and the agent's process.
pub(crate) fn acp_stop(id: isize) -> Result<(), String> {
    let found = u64::try_from(id)
        .ok()
        .and_then(registry::remove)
        .ok_or_else(|| format!("there is no agent session numbered {id}"))?;
    if let Some(pid) = found.pid {
        monitor::forget(pid);
    }
    found.stop();
    Ok(())
}

/// Answers a question of the agent: `answer` is "once", "always" or "deny".
pub(crate) fn acp_answer(id: isize, ask: isize, answer: String) -> Result<(), String> {
    let answer = match answer.as_str() {
        "once" => Answer::AllowOnce,
        "always" => Answer::AllowAlways,
        "deny" => Answer::Deny,
        other => return Err(format!("an answer is once, always or deny, not {other}")),
    };
    agent(id)?.answer(number(ask, "question")?, &answer)
}

pub(crate) fn acp_decide(
    id: isize,
    ask: isize,
    file: isize,
    hunk: isize,
    accept: bool,
) -> Result<(), String> {
    let n = |v: isize| usize::try_from(v).map_err(|_| "there is no such hunk".to_owned());
    agent(id)?.decide(number(ask, "question")?, n(file)?, n(hunk)?, accept)
}

pub(crate) fn acp_set_config(id: isize, config: String, value: String) -> Result<(), String> {
    agent(id)?.set_config(&config, &value)
}

pub(crate) fn acp_login(id: isize, method: String) -> Result<(), String> {
    agent(id)?.login(&method)
}

pub(crate) fn acp_logout(id: isize) -> Result<(), String> {
    agent(id)?.logout()
}

pub(crate) fn acp_resume(id: isize, session: String) -> Result<(), String> {
    agent(id)?.resume(&session)
}

/// The unsaved text of open files, as path and text, for the agent to read in place of the disk.
pub(crate) fn acp_overlay(id: isize, buffers: Vec<Vec<String>>) -> Result<(), String> {
    let map: HashMap<String, String> = buffers
        .into_iter()
        .filter_map(|b| <[String; 2]>::try_from(b).ok().map(|[p, t]| (p, t)))
        .collect();
    agent(id)?.set_overlay(map);
    Ok(())
}

/// Edits the agent was allowed to make that the editor has not yet put in place: write
/// number, path, whole new text.
pub(crate) fn acp_take_writes(id: isize) -> Result<Vec<Vec<String>>, String> {
    Ok(agent(id)?
        .take_writes()
        .into_iter()
        .map(|w| vec![w.id.to_string(), w.path, w.text])
        .collect())
}

/// The paths the agent says it changed itself, each once.
pub(crate) fn acp_take_changed(id: isize) -> Result<Vec<String>, String> {
    Ok(agent(id)?.take_changed())
}

/// Says that a write was put in the buffer, or why it was not.
pub(crate) fn acp_wrote(id: isize, write: isize, why: String) -> Result<(), String> {
    agent(id)?.wrote(
        number(write, "write")?,
        if why.is_empty() { Ok(()) } else { Err(why) },
    );
    Ok(())
}

/// Writes an edit to the file itself, for a file no buffer holds.
pub(crate) fn acp_write_to_disk(id: isize, write: isize) -> Result<(), String> {
    agent(id)?.write_to_disk(number(write, "write")?)
}

/// Readies the folder for a project of this machine on the host, in `root` there by the
/// project's last name, cloned when missing (without the uncommitted work), as the Board's
/// "start agent" does. Returns the folder made whole. A password, passphrase or host key the
/// login asks for is asked in the editor of the server at `server` (`vyne askpass`), once for
/// the shared connection the agent's terminal then rides.
pub fn ready_remote_project(
    host: &str,
    project: &Path,
    root: &str,
    server: &Path,
) -> Result<String, String> {
    let name = project
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("{} has no folder name", project.display()))?;
    let root = if root.is_empty() {
        "~"
    } else {
        root.trim_end_matches('/')
    };
    let mut remote = Remote::parse(host)?.ok_or("say which host")?;
    if let Ok(program) = crate::vcjj::vyne_program() {
        remote.askpass = pairs(&crate::vcaskpass::settings(&program, server));
    }
    remote.open()?;
    let folder = format!("{root}/{name}");
    let plan = Plan {
        clone: true,
        ..Plan::default()
    };
    let work = carry::prepare(&remote, project, &folder, &plan)?;
    remote.expand(&work)
}

/// A folder made whole (`~` and `..` resolved) and the folders in it, sorted, hidden ones
/// left out: on this machine when host is "", else on the host, after connecting. It reads
/// the disk or connects, so it is for a task.
pub(crate) fn folder_list(host: String, dir: String) -> Result<Vec<String>, String> {
    let (whole, names) = match remote_of(&host)? {
        Some(remote) => {
            remote.open()?;
            remote.folders(&dir)?
        }
        None => local_folders(&dir)?,
    };
    Ok(std::iter::once(whole).chain(names).collect())
}

fn local_folders(dir: &str) -> Result<(String, Vec<String>), String> {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_owned());
    let path = match dir.strip_prefix('~') {
        _ if dir.is_empty() => PathBuf::from(&home),
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            PathBuf::from(format!("{home}{rest}"))
        }
        _ => PathBuf::from(dir),
    };
    let whole = path
        .canonicalize()
        .map_err(|e| format!("{dir} is not a folder here: {e}"))?;
    let mut names: Vec<String> = std::fs::read_dir(&whole)
        .map_err(|e| format!("{}: {e}", whole.display()))?
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .collect();
    names.sort();
    Ok((whole.display().to_string(), names))
}

/// The host of this text, whose login asks for a password, passphrase or host key in the
/// editor (`vyne askpass`, as Git's remote commands do) when this server allows it.
fn remote_of(host: &str) -> Result<Option<Remote>, String> {
    Ok(Remote::parse(host)?.map(|mut remote| {
        remote.askpass = pairs(&crate::vcaskpass::environment());
        remote
    }))
}

/// `NAME=value` settings as the pairs a [`Remote`]'s `askpass` holds.
fn pairs(settings: &[String]) -> Vec<(String, String)> {
    settings
        .iter()
        .filter_map(|set| set.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

/// The machines an agent can run on, as rows of the host (as `agent-terminal-launch-on!` takes it), its
/// name and what it is: the hosts of `~/.ssh/config`, then the tailnet's machines when the
/// `tailscale` program is there. It runs `tailscale status`, so it is for a task.
pub fn remote_hosts() -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".ssh/config"))
        .and_then(|file| std::fs::read_to_string(file).ok())
        .map(|text| remote::ssh_config_hosts(&text))
        .unwrap_or_default()
        .into_iter()
        .map(|h| vec![format!("ssh:{h}"), h, "ssh config".to_owned()])
        .collect();
    // macOS's app keeps its program inside the app when it is not on the PATH.
    let tailscale = [
        "tailscale",
        "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
    ]
    .into_iter()
    .find(|p| registry::on_path(p) || std::path::Path::new(p).is_file());
    let status = tailscale.and_then(|program| {
        std::process::Command::new(program)
            .args(["status", "--json"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()
    });
    if let Some(out) = status.filter(|o| o.status.success()) {
        for peer in remote::tailscale_peers(&String::from_utf8_lossy(&out.stdout)) {
            let (via, how) = if peer.ssh {
                ("tailscale", "tailscale ssh")
            } else {
                ("ssh", "ssh")
            };
            let state = if peer.online { "online" } else { "offline" };
            rows.push(vec![
                format!("{via}:{}", peer.address),
                peer.name,
                format!("Tailscale, {state}, {}, {how}", peer.os),
            ]);
        }
    }
    rows
}

/// Whether the program is installed on the host, as its login shell finds it; an error says
/// why not, or why the host could not be reached. It connects, so it is for a task.
pub(crate) fn remote_check(host: String, program: String) -> Result<(), String> {
    let remote = remote_of(&host)?.ok_or("say which host")?;
    remote.open()?;
    remote.check_program(&program)
}

/// Readies the folder on the host an agent works in: clones this machine's project there
/// when it is missing and clone is #t, makes a new worktree there on branch when it is not
/// "", and carries the uncommitted work over when carry is #t. Returns the folder the agent
/// works in, the folder named (with `~` made whole), and the worktree's folder and branch
/// ("" when none was made). It connects, so it is for a task.
pub(crate) fn remote_prepare(
    host: String,
    project: String,
    folder: String,
    clone: bool,
    carry: bool,
    branch: String,
) -> Result<Vec<String>, String> {
    let remote = remote_of(&host)?.ok_or("say which host")?;
    remote.open()?;
    let named = if folder.trim().is_empty() {
        &project
    } else {
        folder.trim()
    };
    let dir = remote.expand(named)?;
    let worktree = (!branch.is_empty()).then(|| {
        let at = format!(
            "{}-wt/{}",
            dir.trim_end_matches('/'),
            branch.replace('/', "-")
        );
        (at, branch.clone())
    });
    let plan = Plan {
        clone,
        carry,
        worktree: worktree.clone(),
    };
    let work = carry::prepare(&remote, std::path::Path::new(&project), &dir, &plan)?;
    let (at, branch) = worktree.unwrap_or_default();
    Ok(vec![work, dir, at, branch])
}
