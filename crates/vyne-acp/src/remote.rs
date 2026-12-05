//! Agents on another machine: the system's `ssh` (or `tailscale ssh`) runs the agent there,
//! and the files and commands it asks for are served there over the same connection.
//!
//! One master connection per host is brought up first (`open`), on its own with no pipes,
//! because a call that turned itself into a persisting master would keep its pipes open and
//! hang whoever reads them. Every later call is a client of it (`ControlMaster=no`), and still
//! connects by itself if the master is gone.
//!
//! What runs there goes through the user's login shell (`$SHELL -lc`), so the PATH their
//! profile sets (nvm, ~/.local/bin) finds the agent; the check (`command -v`) and the start use
//! the same wrapping. Every word sent is quoted with [`quote`].

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;

use serde_json::Value;

/// How the host is reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Ssh,
    Tailscale,
}

/// Another machine an agent runs on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub via: Via,
    pub host: String,
    /// The program standing in for `ssh` (or `tailscale`): tests use a script.
    pub program: Option<PathBuf>,
    /// Variables that make ssh ask for a password, passphrase or host key through the editor
    /// (`SSH_ASKPASS`), for the one login of the shared connection; empty: keys or an agent
    /// only. Every later call rides that connection and asks nothing.
    pub askpass: Vec<(String, String)>,
}

/// Quotes `text` as one word for a POSIX shell.
#[must_use]
pub fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A folder as a shell word: `~` and `~/…` stay the remote's home.
#[must_use]
pub fn folder(dir: &str) -> String {
    match dir.strip_prefix('~') {
        Some("") => "\"$HOME\"".to_owned(),
        Some(rest) if rest.starts_with('/') => format!("\"$HOME\"{}", quote(rest)),
        _ => quote(dir),
    }
}

/// The script that runs a program with its arguments and variables in a folder, through the
/// user's login shell.
#[must_use]
pub fn in_folder(dir: &str, program: &str, args: &[String], env: &[(String, String)]) -> String {
    login(&in_folder_bare(dir, program, args, env))
}

fn in_folder_bare(dir: &str, program: &str, args: &[String], env: &[(String, String)]) -> String {
    let mut words = Vec::new();
    if !env.is_empty() {
        words.push("env".to_owned());
        words.extend(env.iter().map(|(n, v)| quote(&format!("{n}={v}"))));
    }
    words.push(quote(program));
    words.extend(args.iter().map(|a| quote(a)));
    format!("cd {} && exec {}", folder(dir), words.join(" "))
}

/// As [`in_folder`], inside the tmux session `session` when tmux is installed there, so the
/// program outlives a dropped connection: `new-session -A` attaches to the session when it
/// is already there (the program then keeps running as it was), else makes it. Without
/// tmux, or when tmux cannot start (a terminal it does not support), a plain session.
#[must_use]
pub fn in_tmux_or_folder(dir: &str, program: &str, args: &[String], session: &str) -> String {
    let plain = in_folder_bare(dir, program, args, &[]);
    // shortcut: any failure of the tmux client falls back to a plain run, also one after the
    // session ran (its server killed); check the terminal first if that ever starts it twice.
    login(&format!(
        "if command -v tmux >/dev/null 2>&1; then {} && tmux new-session -A -s {} {} || {plain}; else {plain}; fi",
        format_args!("cd {}", folder(dir)),
        quote(session),
        quote(&in_folder(dir, program, args, &[])),
    ))
}

/// A tmux session name for a program in a folder: `vyne-<program>-<folder>`, with only
/// letters, digits, `-` and `_` (tmux takes `.` and `:` as separators).
#[must_use]
pub fn session_name(program: &str, dir: &str) -> String {
    let last = |text: &str| {
        text.trim_end_matches('/')
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_owned()
    };
    let name = format!("vyne-{}-{}", last(program), last(dir));
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// `script` run by the user's login shell.
#[must_use]
pub fn login(script: &str) -> String {
    format!("exec \"${{SHELL:-/bin/sh}}\" -lc {}", quote(script))
}

/// Says in words why ssh failed, from what it printed.
#[must_use]
pub fn explain(host: &str, via: Via, stderr: &str) -> String {
    let lower = stderr.to_lowercase();
    // `tailscale ssh` trusts only the host keys a machine advertises to the tailnet, which it
    // does while its Tailscale SSH server runs.
    let tailscale_off = via == Via::Tailscale
        && (lower.contains("host key verification failed")
            || lower.contains("no ed25519 host key is known"));
    let why = if tailscale_off {
        "Tailscale SSH is not on there (the machine advertises no host key to the tailnet): run `sudo tailscale set --ssh` on it, check that `tailscale debug prefs` there says RunSSH true, and allow the user in the tailnet policy's ssh rules"
    } else if lower.contains("permission denied") {
        "it refused the login (check the user, your key or ssh agent, or the password)"
    } else if lower.contains("could not resolve") || lower.contains("name or service not known") {
        "the host is not known"
    } else if lower.contains("timed out") || lower.contains("timeout") {
        "it did not answer in time"
    } else if lower.contains("host key verification failed") {
        "its host key is not trusted (it was not accepted, or it changed)"
    } else if lower.contains("connection refused") {
        "it refused the connection (is sshd running?)"
    } else {
        "ssh failed"
    };
    let said = stderr.trim();
    if said.is_empty() {
        format!("Cannot reach {host}: {why}")
    } else {
        format!("Cannot reach {host}: {why}: {said}")
    }
}

impl Remote {
    /// `ssh:host` or `tailscale:host` (a bare host is ssh); an empty text is this machine.
    pub fn parse(spec: &str) -> Result<Option<Remote>, String> {
        if spec.is_empty() {
            return Ok(None);
        }
        let (via, host) = match spec.split_once(':') {
            Some(("ssh", host)) => (Via::Ssh, host),
            Some(("tailscale", host)) => (Via::Tailscale, host),
            _ => (Via::Ssh, spec),
        };
        // A host is one word that ssh cannot take for an option.
        if host.is_empty() || host.starts_with('-') || host.chars().any(char::is_whitespace) {
            return Err(format!("{host:?} is not a host"));
        }
        Ok(Some(Remote {
            via,
            host: host.to_owned(),
            program: None,
            askpass: Vec::new(),
        }))
    }

    /// The text `parse` reads back.
    #[must_use]
    pub fn spec(&self) -> String {
        match self.via {
            Via::Ssh => format!("ssh:{}", self.host),
            Via::Tailscale => format!("tailscale:{}", self.host),
        }
    }

    /// The whole command line: `ssh <options> -- host script`, or `tailscale ssh host
    /// <options> script` (ssh reads options after the host too). `tty` asks for a terminal;
    /// `batch` stops ssh from asking for a password nobody could type.
    #[must_use]
    pub fn argv(&self, tty: bool, batch: bool, extra: &[&str], script: &str) -> Vec<String> {
        // The user's own shared connections when their config has them, so one they opened
        // (with a password, say) is used. Else ours: short, as a socket path is at most about
        // 104 bytes on macOS (%C is a hash of the host), and in ~/.ssh, not /tmp, where
        // another user could leave a socket of theirs.
        let control = if self.users_control_path() {
            Vec::new()
        } else {
            vec!["-o".to_owned(), "ControlPath=~/.ssh/vyne-%C".to_owned()]
        };
        let mut options: Vec<String> = control;
        options.extend(
            [
                "-o",
                "ConnectTimeout=10",
                "-o",
                "ServerAliveInterval=15",
                "-o",
                "ServerAliveCountMax=3",
            ]
            .map(str::to_owned),
        );
        if batch {
            options.extend(["-o".to_owned(), "BatchMode=yes".to_owned()]);
        }
        options.extend(extra.iter().map(|e| (*e).to_owned()));
        options.push(if tty { "-t" } else { "-T" }.to_owned());
        let program = |default: &str| {
            self.program
                .as_ref()
                .map_or_else(|| default.to_owned(), |p| p.display().to_string())
        };
        let mut argv = match self.via {
            Via::Ssh => {
                let mut argv = vec![program("ssh")];
                argv.extend(options);
                argv.extend(["--".to_owned(), self.host.clone()]);
                argv
            }
            Via::Tailscale => {
                let mut argv = vec![program("tailscale"), "ssh".to_owned(), self.host.clone()];
                argv.extend(options);
                argv
            }
        };
        if !script.is_empty() {
            argv.push(script.to_owned());
        }
        argv
    }

    /// Whether the user's ssh config gives this host a ControlPath of its own (`ssh -G`, which
    /// reads the config and connects nowhere). Asked once per host.
    fn users_control_path(&self) -> bool {
        static SEEN: std::sync::Mutex<Vec<(String, bool)>> = std::sync::Mutex::new(Vec::new());
        // A stand-in program (tests), or tailscale, which names the host its own way.
        if self.program.is_some() || self.via == Via::Tailscale {
            return false;
        }
        let mut seen = SEEN
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, has)) = seen.iter().find(|(h, _)| *h == self.host) {
            return *has;
        }
        let has = Command::new("ssh")
            .args(["-G", "--", &self.host])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .is_ok_and(|out| {
                String::from_utf8_lossy(&out.stdout).lines().any(|line| {
                    line.strip_prefix("controlpath ")
                        .is_some_and(|path| path.trim() != "none")
                })
            });
        seen.push((self.host.clone(), has));
        has
    }

    /// A client call: uses the master if there is one.
    #[must_use]
    pub fn command(&self, tty: bool, batch: bool, script: &str) -> Command {
        let argv = self.argv(tty, batch, &["-o", "ControlMaster=no"], script);
        let mut command = Command::new(&argv[0]);
        command.args(&argv[1..]);
        command
    }

    /// Brings up the shared connection to the host, or says why it cannot.
    pub fn open(&self) -> Result<(), String> {
        let check = self.argv(false, true, &["-O", "check"], "");
        let up = Command::new(&check[0])
            .args(&check[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if up.is_ok_and(|s| s.success()) {
            return Ok(());
        }
        if let Some(home) = std::env::var_os("HOME") {
            let dir = PathBuf::from(home).join(".ssh");
            if !dir.exists() {
                let _ = std::fs::create_dir(&dir);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
                }
            }
        }
        let mut extra = vec![
            "-o",
            "ControlMaster=auto",
            "-o",
            "ControlPersist=600",
            "-f",
            "-N",
        ];
        // Asked once: a prompt cancelled would otherwise be asked again, twice.
        if !self.askpass.is_empty() {
            extra.extend(["-o", "NumberOfPasswordPrompts=1"]);
        }
        let argv = self.argv(false, self.askpass.is_empty(), &extra, "");
        // Its error goes to a file: a pipe would be held open by the master it leaves behind.
        let log = std::env::temp_dir().join(format!(
            "vyne-ssh-{}-{}.log",
            std::process::id(),
            self.host.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
        ));
        let file = std::fs::File::create(&log).map_err(|e| e.to_string())?;
        let status = Command::new(&argv[0])
            .args(&argv[1..])
            .envs(self.askpass.iter().map(|(n, v)| (n, v)))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(file)
            .status()
            .map_err(|e| format!("Cannot run {}: {e}", argv[0]))?;
        let said = std::fs::read_to_string(&log).unwrap_or_default();
        let _ = std::fs::remove_file(&log);
        if status.success() {
            Ok(())
        } else {
            Err(explain(&self.host, self.via, &said))
        }
    }

    /// Runs `script` there with `input` on its standard input; its output on success.
    pub fn run(&self, script: &str, input: &[u8]) -> Result<Vec<u8>, String> {
        let mut child = self
            .command(false, true, script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot run ssh: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("no stdin")?;
        let input = input.to_vec();
        // From its own thread: a command that answers before reading all would block both.
        let writer = thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        let _ = writer.join();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        match output.status.code() {
            Some(0) => Ok(output.stdout),
            // ssh's own failure, not the command's.
            Some(255) | None => Err(explain(&self.host, self.via, &stderr)),
            Some(code) => Err(if stderr.is_empty() {
                format!("the command failed on {} ({code})", self.host)
            } else {
                stderr
            }),
        }
    }

    /// Whether the program is installed there, as the login shell finds it.
    pub fn check_program(&self, program: &str) -> Result<(), String> {
        let script = login(&format!("command -v {} >/dev/null", quote(program)));
        match self.run(&script, b"") {
            Ok(_) => Ok(()),
            Err(why) if why.starts_with("Cannot reach") => Err(why),
            Err(_) => Err(format!("{program} is not installed on {}", self.host)),
        }
    }

    /// The folder with `~` made the remote's home, so that it is a full path.
    pub fn expand(&self, dir: &str) -> Result<String, String> {
        let Some(rest) = dir
            .strip_prefix('~')
            .filter(|r| r.is_empty() || r.starts_with('/'))
        else {
            return Ok(dir.to_owned());
        };
        let home = self.run("printf %s \"$HOME\"", b"")?;
        Ok(format!(
            "{}{rest}",
            String::from_utf8_lossy(&home).trim_end_matches('/')
        ))
    }

    /// A folder there made whole (`~` and `..` resolved) and the folders in it, by name,
    /// sorted. Hidden ones are left out.
    pub fn folders(&self, dir: &str) -> Result<(String, Vec<String>), String> {
        let dir = if dir.is_empty() { "~" } else { dir };
        let script = format!(
            "cd {} && pwd && find . -mindepth 1 -maxdepth 1 -type d ! -name '.*'",
            folder(dir)
        );
        let out = self.run(&script, b"").map_err(|why| {
            if why.starts_with("Cannot reach") {
                why
            } else {
                format!("{dir} is not a folder on {}", self.host)
            }
        })?;
        let text = String::from_utf8_lossy(&out);
        let mut lines = text.lines();
        let whole = lines.next().unwrap_or_default().to_owned();
        let mut names: Vec<String> = lines
            .filter_map(|l| l.strip_prefix("./"))
            .map(str::to_owned)
            .collect();
        names.sort();
        Ok((whole, names))
    }

    /// Whether a folder is there.
    pub fn has_folder(&self, dir: &str) -> Result<bool, String> {
        match self.run(&format!("test -d {}", folder(dir)), b"") {
            Ok(_) => Ok(true),
            Err(why) if why.starts_with("Cannot reach") => Err(why),
            Err(_) => Ok(false),
        }
    }

    /// Runs `git -C dir <args>` there, with `input` on its standard input.
    pub fn git(&self, dir: &str, args: &[&str], input: &[u8]) -> Result<String, String> {
        let words: Vec<String> = args.iter().map(|a| quote(a)).collect();
        let script = login(&format!("git -C {} {}", folder(dir), words.join(" ")));
        self.run(&script, input)
            .map(|out| String::from_utf8_lossy(&out).trim().to_owned())
    }
}

/// A machine of the tailnet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub name: String,
    /// Its MagicDNS name, or else its first address: what ssh is given.
    pub address: String,
    pub online: bool,
    /// Tailscale SSH is on for it, so `tailscale ssh` reaches it.
    pub ssh: bool,
    pub os: String,
}

/// The other machines in `tailscale status --json`, those online first.
#[must_use]
pub fn tailscale_peers(json: &str) -> Vec<Peer> {
    let Ok(status) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let mut peers: Vec<Peer> = status["Peer"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter_map(|p| {
            let dns = p["DNSName"].as_str().unwrap_or("").trim_end_matches('.');
            let ip = p["TailscaleIPs"][0].as_str().unwrap_or("");
            let address = if dns.is_empty() { ip } else { dns };
            if address.is_empty() {
                return None;
            }
            // By its MagicDNS name, which is the tailnet's own and unique; two machines may
            // share a host name.
            let short = dns.split('.').next().filter(|n| !n.is_empty());
            let name = short.or(p["HostName"].as_str().filter(|n| !n.is_empty()));
            Some(Peer {
                name: name.unwrap_or(address).to_owned(),
                address: address.to_owned(),
                online: p["Online"].as_bool().unwrap_or(false),
                ssh: p["sshHostKeys"].as_array().is_some_and(|k| !k.is_empty()),
                os: p["OS"].as_str().unwrap_or("").to_owned(),
            })
        })
        .collect();
    peers.sort_by(|a, b| b.online.cmp(&a.online).then(a.name.cmp(&b.name)));
    peers
}

/// The hosts named in an ssh config: `Host` lines' words without wildcards or negations.
/// shortcut: `Include`d files are not read; read them too if hosts there are missed.
#[must_use]
pub fn ssh_config_hosts(text: &str) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for line in text.lines() {
        let Some((key, rest)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        if !key.eq_ignore_ascii_case("host") {
            continue;
        }
        for word in rest.split_whitespace() {
            if !word.contains(['*', '?', '!']) && !hosts.iter().any(|h| h == word) {
                hosts.push(word.to_owned());
            }
        }
    }
    hosts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_quoted_and_the_home_stays_the_remotes() {
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(quote("$(rm -rf /)"), "'$(rm -rf /)'");
        assert_eq!(folder("~"), "\"$HOME\"");
        assert_eq!(folder("~/a b"), "\"$HOME\"'/a b'");
        assert_eq!(folder("/srv/x;y"), "'/srv/x;y'");
        let script = in_folder(
            "/p q",
            "claude",
            &["--a".into(), "b'c".into()],
            &[("K".into(), "v w".into())],
        );
        assert_eq!(
            script,
            login(r"cd '/p q' && exec env 'K=v w' 'claude' '--a' 'b'\''c'")
        );
        // What the login shell is given is one word, whatever was inside.
        assert_eq!(
            login("echo 'x'"),
            r#"exec "${SHELL:-/bin/sh}" -lc 'echo '\''x'\'''"#
        );
    }

    #[test]
    fn hosts_are_one_word_and_the_command_line_ends_in_the_script() {
        assert_eq!(Remote::parse("").unwrap(), None);
        assert!(Remote::parse("ssh:-oProxyCommand=x").is_err());
        assert!(Remote::parse("ssh:a b").is_err());
        let ssh = Remote::parse("box").unwrap().unwrap();
        assert_eq!(ssh.spec(), "ssh:box");
        let argv = ssh.argv(false, true, &[], "echo hi");
        assert_eq!(argv[0], "ssh");
        assert!(argv.contains(&"BatchMode=yes".to_owned()));
        assert_eq!(argv[argv.len() - 4..], ["-T", "--", "box", "echo hi"]);
        let ts = Remote::parse("tailscale:pi.tail.ts.net").unwrap().unwrap();
        let argv = ts.argv(true, false, &[], "x");
        assert_eq!(argv[..3], ["tailscale", "ssh", "pi.tail.ts.net"]);
        assert_eq!(argv[argv.len() - 2..], ["-t", "x"]);
        assert!(!argv.contains(&"BatchMode=yes".to_owned()));
    }

    #[test]
    fn a_program_runs_in_tmux_when_it_is_there_and_attaches_to_its_session() {
        assert_eq!(
            session_name("/usr/bin/claude", "~/my work.v2/"),
            "vyne-claude-my-work-v2"
        );
        let script = in_tmux_or_folder("~/w", "claude", &["--x".into()], "vyne-claude-w");
        assert!(script.contains("command -v tmux"), "{script}");
        assert!(script.contains("tmux new-session -A -s"), "{script}");
        assert!(script.contains("vyne-claude-w"), "{script}");
        // Without tmux, the program runs as in_folder runs it.
        assert!(script.contains("else cd"), "{script}");
        assert!(script.contains("|| cd"), "{script}");
    }

    #[test]
    fn ssh_failures_are_said_in_words() {
        assert!(
            explain("h", Via::Ssh, "Permission denied (publickey).").contains("refused the login")
        );
        assert!(explain("h", Via::Ssh, "ssh: Could not resolve hostname h").contains("not known"));
        assert!(
            explain(
                "h",
                Via::Ssh,
                "connect to host h port 22: Operation timed out"
            )
            .contains("in time")
        );
        let off = "No ED25519 host key is known for h. and you have requested strict checking.\nHost key verification failed.";
        assert!(explain("h", Via::Tailscale, off).contains("Tailscale SSH is not on there"));
        assert!(!explain("h", Via::Ssh, off).contains("Tailscale"));
    }

    #[test]
    fn tailnet_peers_and_ssh_config_hosts_are_read() {
        let json = r#"{"Self":{"HostName":"me"},"Peer":{
            "a":{"HostName":"box-1","DNSName":"box.tail1.ts.net.","TailscaleIPs":["100.1.1.1"],"Online":true,"sshHostKeys":["ssh-ed25519 AAA"],"OS":"linux"},
            "b":{"HostName":"phone","DNSName":"","TailscaleIPs":["100.1.1.2"],"Online":false,"sshHostKeys":null,"OS":"iOS"}}}"#;
        let peers = tailscale_peers(json);
        assert_eq!(peers.len(), 2);
        assert_eq!(peers[0].address, "box.tail1.ts.net");
        assert_eq!(peers[0].name, "box");
        assert_eq!(peers[1].name, "phone");
        assert!(peers[0].ssh && peers[0].online);
        assert_eq!(peers[1].address, "100.1.1.2");
        assert!(!peers[1].ssh);
        assert!(tailscale_peers("not json").is_empty());
        let config = "Host *\n  User x\nHost box web !bad\nhost box\nHostName 1.2.3.4\nHost db?\n";
        assert_eq!(ssh_config_hosts(config), ["box", "web"]);
    }
}
