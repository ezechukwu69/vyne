//! Files on other machines (M23): their names, such as `/ssh:user@host#22:/path`, and the
//! running of POSIX shell scripts there. This is the one place that parses a remote name
//! and the one place that builds a command line for one. See `docs/site/remote.md`.
//!
//! Everything that crosses to the other machine goes through [`quote`]; nothing that comes
//! back from it is ever run here.
//!
//! One shared connection per host is brought up first (`ssh -f -N`, its errors to a file,
//! because a master that kept our pipes would hang whoever reads them); every later call is
//! a client of it (`ControlMaster=no`) and still connects by itself if it is gone. This is
//! the approach of the remote agents in `vyne-acp`.

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

pub mod hosts;

/// How long a script may take before it is given up.
pub const PATIENCE: Duration = Duration::from_secs(60);
/// How long a login may take, which may wait for a password to be typed.
const LOGIN: Duration = Duration::from_secs(600);
/// How often a running script is looked at.
const LOOK: Duration = Duration::from_millis(10);

/// The name of a file on another machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name {
    pub method: String,
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
    /// As written: absolute, or from the home directory there (empty is the home itself).
    pub path: String,
}

/// Whether the method names a repository on a forge, which is only read, through its API.
#[must_use]
pub fn is_forge(method: &str) -> bool {
    matches!(method, "github" | "gitlab")
}

/// `owner/repo`, or with groups above it: parts that a URL cannot take amiss.
fn repository(text: &str) -> bool {
    text.contains('/')
        && text.split('/').all(|part| {
            !matches!(part, "" | "." | "..")
                && !part.starts_with('-')
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        })
}

/// A word that a command line cannot take for an option, with nothing hiding in it.
fn word(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && !text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '/' | ':' | '@' | '#'))
}

impl Name {
    /// `/method:[user@]host[#port]:path`, for `ssh`, `tailscale` and the methods added
    /// with [`add_method`]. Anything else is a local name.
    #[must_use]
    pub fn parse(text: &str) -> Option<Name> {
        let (method, rest) = text.strip_prefix('/')?.split_once(':')?;
        if !known(method) {
            return None;
        }
        let (at, path) = rest.split_once(':')?;
        let (user, at) = match at.rsplit_once('@') {
            Some((user, at)) => (Some(user), at),
            None => (None, at),
        };
        let (host, port) = match at.split_once('#') {
            Some((host, port)) => (host, Some(port.parse().ok()?)),
            None => (at, None),
        };
        let fine = if is_forge(method) {
            // `user` is the branch, tag or commit.
            repository(host)
                && port.is_none()
                && user.is_none_or(|r| !r.is_empty() && !r.chars().any(char::is_whitespace))
        } else {
            word(host) && user.is_none_or(word)
        };
        if !fine {
            return None;
        }
        Some(Name {
            method: method.to_owned(),
            user: user.map(str::to_owned),
            host: host.to_owned(),
            port,
            path: path.to_owned(),
        })
    }

    #[must_use]
    pub fn of(path: &Path) -> Option<Name> {
        Self::parse(path.to_str()?)
    }

    /// `/method:user@host#port:`, which a path there is written after.
    #[must_use]
    pub fn prefix(&self) -> String {
        let user = self
            .user
            .as_ref()
            .map_or(String::new(), |u| format!("{u}@"));
        let port = self.port.map_or(String::new(), |p| format!("#{p}"));
        format!("/{}:{user}{}{port}:", self.method, self.host)
    }

    /// The name of another path on the same machine.
    #[must_use]
    pub fn at(&self, path: &str) -> PathBuf {
        PathBuf::from(format!("{}{path}", self.prefix()))
    }

    /// The path as a word of a shell script there.
    #[must_use]
    pub fn shell_path(&self) -> String {
        shell_path(&self.path)
    }
}

/// Quotes `text` as one word for a POSIX shell.
#[must_use]
pub fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// A path as a shell word: `~` and `~/…` stay the home there, and a path that is not
/// absolute is taken from it.
#[must_use]
pub fn shell_path(path: &str) -> String {
    match path.strip_prefix('~') {
        Some("" | "/") => "\"$HOME\"".to_owned(),
        Some(rest) if rest.starts_with('/') => format!("\"$HOME\"{}", quote(rest)),
        _ if path.is_empty() => "\"$HOME\"".to_owned(),
        _ if path.starts_with('/') => quote(path),
        _ => format!("\"$HOME\"/{}", quote(path)),
    }
}

/// `script` run by the user's login shell, so that the PATH their profile sets is there.
#[must_use]
pub fn login(script: &str) -> String {
    format!("exec \"${{SHELL:-/bin/sh}}\" -lc {}", quote(script))
}

/// An argument as the other machine is given it: a name of a file on it becomes its
/// path there.
#[must_use]
pub fn argument(machine: &Name, argument: &str) -> String {
    match Name::parse(argument) {
        Some(name) if name.prefix() == machine.prefix() => name.path,
        _ => argument.to_owned(),
    }
}

/// The script that runs a program with its arguments in a directory there, through the
/// login shell. A shell of this machine given `-c` becomes the user's shell there.
#[must_use]
pub fn in_directory(directory: &Name, command: &[String]) -> String {
    let words = match command {
        [shell, option, line] if shell.starts_with('/') && option == "-c" => {
            format!("\"${{SHELL:-/bin/sh}}\" -c {}", quote(line))
        }
        _ => command
            .iter()
            .map(|word| quote(&argument(directory, word)))
            .collect::<Vec<_>>()
            .join(" "),
    };
    login(&format!("cd {} && exec {words}", directory.shell_path()))
}

/// The command line of this machine that runs a process in a directory of another one.
/// Without a terminal, ending ssh does not end what it started, so a process that reads
/// no input is ended there when its input ends: hold it open while it is to run.
///
/// Nothing is connected here and nothing is asked: the shared connection that reading a
/// file made is used, or one that needs no password is made.
// shortcut: only the process itself is ended, not what it started; use `setsid` where
// there is one if that leaves processes behind.
pub fn process(directory: &Name, command: &[String], reads: bool) -> Result<Vec<String>, String> {
    let run = in_directory(directory, command);
    let script = if reads {
        run
    } else {
        format!(
            "exec 3<&0\n( {run} ) </dev/null 3<&- &\np=$!\n\
             ( cat <&3; kill $p ) >/dev/null 2>&1 &\nw=$!\n\
             wait $p; s=$?\nkill $w 2>/dev/null\nexit $s"
        )
    };
    argv(
        directory,
        false,
        &format!("exec /bin/sh -c {}", quote(&script)),
    )
}

/// The command line of this machine for a terminal in a directory of another one: a
/// shell of this machine alone becomes the user's shell there.
pub fn terminal(directory: &Name, command: &[String]) -> Result<Vec<String>, String> {
    let words = match command {
        [shell] if shell.starts_with('/') => "\"${SHELL:-/bin/sh}\" -i".to_owned(),
        _ => command
            .iter()
            .map(|word| quote(&argument(directory, word)))
            .collect::<Vec<_>>()
            .join(" "),
    };
    let script = login(&format!("cd {} && exec {words}", directory.shell_path()));
    argv(directory, true, &script)
}

/// The methods added to `ssh` and `tailscale`: each a command line that is given a script
/// as its last argument.
static METHODS: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

fn methods() -> std::sync::MutexGuard<'static, Vec<(String, Vec<String>)>> {
    METHODS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Adds a way to reach files, such as `sudo` or a container: `argv` is a command line to
/// which the script is added as one more argument, with `{host}` and `{user}` replaced
/// by those of the name (`{user}` is `root` if the name has none).
pub fn add_method(name: &str, argv: Vec<String>) -> Result<(), String> {
    let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !plain {
        return Err(format!("{name:?} is not a name for a method"));
    }
    if is_ssh(name) || is_forge(name) {
        return Err(format!("the method {name} is built in"));
    }
    if argv.is_empty() {
        return Err("a method needs a command line".to_owned());
    }
    let mut methods = methods();
    methods.retain(|(had, _)| had != name);
    methods.push((name.to_owned(), argv));
    Ok(())
}

/// What a file prompt's input becomes when `:` ends the name of a method typed after the
/// directory it began with, as in `/home/me/dir//ssh:`: the start of a remote name.
#[must_use]
pub(crate) fn restart(typed: &str, home: &str) -> Option<String> {
    let (before, method) = typed.rsplit_once('/')?;
    let restarts = before.ends_with('/') || format!("{before}/") == home;
    // `remote:` starts the name of a host kept, which `hosts::target` reads.
    (restarts && (known(method) || method == "remote")).then(|| format!("/{method}:"))
}

fn known(method: &str) -> bool {
    is_ssh(method) || is_forge(method) || methods().iter().any(|(name, _)| name == method)
}

/// Whether the method is OpenSSH's, which shares a connection and may ask for a password.
fn is_ssh(method: &str) -> bool {
    matches!(method, "ssh" | "tailscale")
}

/// The variables that make ssh ask through the editor, which the server says how to find.
static ASKPASS: OnceLock<Variables> = OnceLock::new();

/// What finds the names and values of variables.
pub type Variables = fn() -> Vec<(String, String)>;

/// Says where the variables for `SSH_ASKPASS` come from. The first said stays.
pub fn ask_through(variables: Variables) {
    let _ = ASKPASS.set(variables);
}

/// The ssh (or `tailscale ssh`) command line: options, then the host, then the script.
/// No host key check is ever weakened here.
fn ssh_argv(name: &Name, extra: &[&str], script: &str) -> Vec<String> {
    let mut options = Vec::new();
    // The user's own shared connections when their config has them; else ours, in ~/.ssh
    // (not /tmp, where another user could leave a socket) and short (%C is a hash).
    if !users_control_path(name) {
        options.extend(["-o".to_owned(), "ControlPath=~/.ssh/vyne-%C".to_owned()]);
    }
    for option in [
        "ConnectTimeout=10",
        "ServerAliveInterval=15",
        "ServerAliveCountMax=3",
    ] {
        options.extend(["-o".to_owned(), option.to_owned()]);
    }
    options.extend(extra.iter().map(|e| (*e).to_owned()));
    // The key file kept for it; only that one, or a full agent's keys use up the tries.
    if let Some(key) = hosts::identity_of(name) {
        options.extend(["-i".to_owned(), key]);
        options.extend(["-o".to_owned(), "IdentitiesOnly=yes".to_owned()]);
    }
    if let Some(port) = name.port {
        options.extend(["-p".to_owned(), port.to_string()]);
    }
    let host = match &name.user {
        Some(user) => format!("{user}@{}", name.host),
        None => name.host.clone(),
    };
    let mut argv = if name.method == "tailscale" {
        let mut argv = vec!["tailscale".to_owned(), "ssh".to_owned(), host];
        argv.extend(options);
        argv
    } else {
        let mut argv = vec!["ssh".to_owned()];
        argv.extend(options);
        argv.extend(["--".to_owned(), host]);
        argv
    };
    if !script.is_empty() {
        argv.push(script.to_owned());
    }
    argv
}

/// Whether the user's ssh config gives this host a ControlPath of its own (`ssh -G`, which
/// reads the config and connects nowhere). Asked once per host.
fn users_control_path(name: &Name) -> bool {
    static SEEN: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());
    if name.method != "ssh" {
        return false;
    }
    let key = name.prefix();
    let seen = || SEEN.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, has)) = seen().iter().find(|(host, _)| *host == key) {
        return *has;
    }
    let mut ask = Command::new("ssh");
    ask.arg("-G");
    if let Some(user) = &name.user {
        ask.args(["-l", user]);
    }
    let has = ask
        .args(["--", &name.host])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|out| {
            String::from_utf8_lossy(&out.stdout).lines().any(|line| {
                line.strip_prefix("controlpath ")
                    .is_some_and(|path| path.trim() != "none")
            })
        });
    seen().push((key, has));
    has
}

/// The command line that runs `script` on the machine of `name`. `tty` asks ssh for a
/// terminal. Nothing is connected here.
pub fn argv(name: &Name, tty: bool, script: &str) -> Result<Vec<String>, String> {
    if is_ssh(&name.method) {
        // A client never makes a master of itself, and never asks: the login did that.
        let terminal = if tty { "-t" } else { "-T" };
        let extra = ["-o", "ControlMaster=no", "-o", "BatchMode=yes", terminal];
        return Ok(ssh_argv(name, &extra, script));
    }
    if is_forge(&name.method) {
        return Err(format!(
            "a repository on {} can only be read: clone it to run or search there",
            name.method
        ));
    }
    let methods = methods();
    let (_, words) = methods
        .iter()
        .find(|(method, _)| *method == name.method)
        .ok_or_else(|| format!("there is no method {}", name.method))?;
    let user = name.user.as_deref().unwrap_or("root");
    let mut argv: Vec<String> = words
        .iter()
        .map(|word| word.replace("{host}", &name.host).replace("{user}", user))
        .collect();
    argv.push(script.to_owned());
    Ok(argv)
}

/// Brings up the shared connection to the machine, asking for what ssh needs to be told,
/// or says why it cannot. Methods other than ssh's need none.
pub fn open(name: &Name, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
    if !is_ssh(&name.method) {
        return Ok(());
    }
    // One login at a time per machine, so that one password is asked for once.
    static LOGINS: Mutex<Vec<(String, Arc<Mutex<()>>)>> = Mutex::new(Vec::new());
    let key = name.prefix();
    let turn = {
        let mut logins = LOGINS.lock().unwrap_or_else(PoisonError::into_inner);
        match logins.iter().find(|(host, _)| *host == key) {
            Some((_, turn)) => Arc::clone(turn),
            None => {
                let turn = Arc::default();
                logins.push((key, Arc::clone(&turn)));
                turn
            }
        }
    };
    let _turn = turn.lock().unwrap_or_else(PoisonError::into_inner);
    if connected(name) {
        return Ok(());
    }
    make_ssh_directory();
    let asking = ASKPASS.get().map(|ask| ask()).unwrap_or_default();
    let mut extra = vec![
        "-o",
        "ControlMaster=auto",
        "-o",
        "ControlPersist=600",
        "-f",
        "-N",
    ];
    // Asked once: a prompt cancelled would otherwise be asked again, twice.
    if asking.is_empty() {
        extra.extend(["-o", "BatchMode=yes"]);
    } else {
        extra.extend(["-o", "NumberOfPasswordPrompts=1"]);
    }
    let argv = ssh_argv(name, &extra, "");
    let log = Scratch::new()?;
    let file = std::fs::File::create(&log.0).map_err(|e| e.to_string())?;
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .envs(asking)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(file)
        .spawn()
        .map_err(|e| format!("cannot run {}: {e}", argv[0]))?;
    if wait(&mut child, cancelled, LOGIN)?.success() {
        Ok(())
    } else {
        let said = std::fs::read_to_string(&log.0).unwrap_or_default();
        // A key it wants and was not given, or one kept that it refused, is asked for in
        // the editor, and kept in place of the old.
        if name.method == "ssh" && hosts::wants_key(&said) {
            hosts::want_key(name);
            return Err(format!("{}; give its key file", explain(&name.host, &said)));
        }
        Err(explain(&name.host, &said))
    }
}

fn make_ssh_directory() {
    use std::os::unix::fs::DirBuilderExt;
    if let Some(home) = std::env::var_os("HOME") {
        let directory = PathBuf::from(home).join(".ssh");
        // Fails if it is there, which is as wanted.
        let _ = std::fs::DirBuilder::new().mode(0o700).create(directory);
    }
}

/// A file of our own in the temporary directory, removed when done with.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self, String> {
        use std::os::unix::fs::OpenOptionsExt;
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("vyne-ssh-{}-{count}.log", std::process::id()));
        let _ = std::fs::remove_file(&path);
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| e.to_string())?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// One line of what the other side said, to be shown and never obeyed.
fn shown(said: &str) -> String {
    said.trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(300)
        .collect()
}

/// Says in words why ssh failed, from what it printed.
#[must_use]
pub fn explain(host: &str, stderr: &str) -> String {
    let lower = stderr.to_lowercase();
    let why = if lower.contains("permission denied") {
        "it refused the login"
    } else if lower.contains("could not resolve") || lower.contains("name or service not known") {
        "the host is not known"
    } else if lower.contains("timed out") || lower.contains("timeout") {
        "it did not answer in time"
    } else if lower.contains("host key verification failed") {
        "its host key is not trusted (it was not accepted, or it changed)"
    } else if lower.contains("connection refused") {
        "it refused the connection"
    } else {
        "ssh failed"
    };
    match shown(stderr).as_str() {
        "" => format!("cannot reach {host}: {why}"),
        said => format!("cannot reach {host}: {why}: {said}"),
    }
}

/// Waits for a child, killing it if it is no longer wanted or too slow.
fn wait(
    child: &mut std::process::Child,
    cancelled: &dyn Fn() -> bool,
    patience: Duration,
) -> Result<std::process::ExitStatus, String> {
    let start = Instant::now();
    let mut pause = Duration::from_micros(200);
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(status);
        }
        let why = if cancelled() {
            "cancelled"
        } else if start.elapsed() > patience {
            "the other machine did not answer in time"
        } else {
            thread::sleep(pause);
            pause = (pause * 2).min(LOOK);
            continue;
        };
        let _ = child.kill();
        let _ = child.wait();
        return Err(why.to_owned());
    }
}

/// What a script printed and how it ended.
#[derive(Debug)]
pub struct Output {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

impl Output {
    /// What the script said had gone wrong, or its exit code.
    #[must_use]
    pub fn problem(&self) -> String {
        match shown(&self.stderr) {
            said if said.is_empty() => format!("the command failed there ({})", self.code),
            said => said,
        }
    }
}

/// Runs a POSIX script on the machine of `name` with `input` on its standard input. An
/// error is a failure to run it at all (no connection, cancelled, too slow); a script
/// that ran and failed says so in the output's `code`.
pub fn run(
    name: &Name,
    script: &str,
    input: Vec<u8>,
    cancelled: &dyn Fn() -> bool,
    patience: Duration,
) -> Result<Output, String> {
    open(name, cancelled)?;
    execute(name, script, input, cancelled, patience)
}

/// As [`run`] for what must not wait for a login: only over a shared connection that is
/// already there, which is looked for on this machine alone.
pub fn run_connected(
    name: &Name,
    script: &str,
    cancelled: &dyn Fn() -> bool,
    patience: Duration,
) -> Result<Output, String> {
    if !connected(name) {
        return Err(format!("there is no connection to {} yet", name.host));
    }
    execute(name, script, Vec::new(), cancelled, patience)
}

/// Whether nothing needs to log in before a script is run there.
#[must_use]
pub fn connected(name: &Name) -> bool {
    if !is_ssh(&name.method) {
        return true;
    }
    let check = ssh_argv(name, &["-O", "check"], "");
    Command::new(&check[0])
        .args(&check[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

fn execute(
    name: &Name,
    script: &str,
    input: Vec<u8>,
    cancelled: &dyn Fn() -> bool,
    patience: Duration,
) -> Result<Output, String> {
    // Not the login shell: scripts of our own want a plain `sh`, with nothing a profile
    // prints in what they answer.
    let argv = argv(name, false, &format!("exec /bin/sh -c {}", quote(script)))?;
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("cannot run {}: {e}", argv[0]))?;
    let mut stdin = child.stdin.take().ok_or("no input")?;
    // From threads of their own: a command that answers before it has read all would
    // otherwise block both. They are not joined if we give up, as what the command left
    // behind may hold its pipes open.
    thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut bytes);
            }
            bytes
        })
    };
    let stdout = read(child.stdout.take().map(|p| Box::new(p) as _));
    let stderr = read(child.stderr.take().map(|p| Box::new(p) as _));
    let status = wait(&mut child, cancelled, patience)?;
    let stdout = stdout.join().map_err(|_| "reading its output failed")?;
    let stderr = stderr.join().map_err(|_| "reading its errors failed")?;
    let stderr = String::from_utf8_lossy(&stderr).into_owned();
    // A signal means the connection or the client went, as ssh's own 255 does.
    let code = status.code().unwrap_or(255);
    if code == 255 && is_ssh(&name.method) {
        return Err(explain(&name.host, &stderr));
    }
    Ok(Output {
        code,
        stdout,
        stderr,
    })
}

/// Follows the links of `$p` and makes its directory whole, as the scripts that read and
/// write a file start by doing.
pub const RESOLVE: &str = r#"n=0
while [ -L "$p" ] && [ $n -lt 40 ]; do
  t=$(readlink "$p")
  case $t in /*) p=$t ;; *) p=$(dirname "$p")/$t ;; esac
  n=$((n+1))
done
if [ -L "$p" ]; then echo 'too many links' >&2; exit 1; fi
if [ "$p" != / ] && d=$(cd -P "$(dirname "$p")" 2>/dev/null && pwd -P); then p=${d%/}/$(basename "$p"); fi
"#;

/// What is at a name: see [`read`].
#[derive(Debug, PartialEq, Eq)]
pub enum At {
    Nothing,
    Directory,
    File(Vec<u8>),
}

/// The one name of the file of `name`, with `~` and links followed, and what is there.
pub fn read(name: &Name, cancelled: &dyn Fn() -> bool) -> Result<(PathBuf, At), String> {
    let script = format!(
        r#"p={}
{RESOLVE}if [ -d "$p" ]; then k=d
elif [ -f "$p" ]; then k=f
elif [ -e "$p" ]; then echo 'it is not a regular file' >&2; exit 1
else k=n; fi
printf '%s\0%s\0' "$k" "$p"
if [ $k = f ]; then cat "$p"; fi"#,
        name.shell_path()
    );
    let out = run(name, &script, Vec::new(), cancelled, PATIENCE)?;
    if out.code != 0 {
        return Err(out.problem());
    }
    let mut parts = out.stdout.splitn(3, |&byte| byte == 0);
    let (Some(kind), Some(path), Some(contents)) = (parts.next(), parts.next(), parts.next())
    else {
        return Err("the other machine gave an answer that makes no sense".to_owned());
    };
    // Its name for the file is taken as a name there and nothing else.
    let path = std::str::from_utf8(path)
        .ok()
        .filter(|path| path.starts_with('/') && !path.chars().any(char::is_control))
        .ok_or("the file's name there cannot be used here")?;
    let at = match kind {
        b"d" => At::Directory,
        b"f" => At::File(contents.to_vec()),
        _ => At::Nothing,
    };
    Ok((name.at(path), at))
}

/// A method for tests: the scripts run here, so that they are tried for real.
#[doc(hidden)]
pub fn add_test_method() {
    add_method("fake", vec!["/bin/sh".to_owned(), "-c".to_owned()]).expect("a plain name");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_name_is_parsed_and_written_the_same() {
        for text in [
            "/ssh:host:/a/b",
            "/ssh:me@host#2222:~/x",
            "/ssh:host:",
            "/ssh:host:/",
            "/tailscale:root@box.tail.ts.net:/etc",
            "/github:o/r:/src",
            "/gitlab:v1.2@group/sub/project:",
        ] {
            let name = Name::parse(text).unwrap();
            assert_eq!(name.at(&name.path).to_str(), Some(text));
        }
        let name = Name::parse("/ssh:me@host#2222:/a:b").unwrap();
        assert_eq!(
            (name.user.as_deref(), name.host.as_str(), name.port),
            (Some("me"), "host", Some(2222))
        );
        assert_eq!(name.path, "/a:b");
        // Paths are taken apart as any other, and keep the machine.
        let path = Path::new("/ssh:h:/a/b");
        assert_eq!(path.parent(), Some(Path::new("/ssh:h:/a")));
        assert_eq!(Name::of(path.parent().unwrap()).unwrap().path, "/a");
        for local in [
            "/etc/hosts",
            "/ssh:host",
            "/nope:host:/x",
            "ssh:host:/x",
            "/ssh::/x",
            "/ssh:-oProxyCommand=x:/x",
            "/ssh:-l@h:/x",
            "/ssh:a b:/x",
            "/ssh:h#port:/x",
            "/github:noslash:/x",
            "/github:o/..:/x",
        ] {
            assert_eq!(Name::parse(local), None, "{local}");
        }
    }

    #[test]
    fn a_method_typed_after_the_directory_starts_the_name_again() {
        let of = |typed| restart(typed, "/home/me/");
        assert_eq!(of("/srv/x//ssh").as_deref(), Some("/ssh:"));
        // The slash after home is already there, so only one was taken.
        assert_eq!(of("/home/me/ssh").as_deref(), Some("/ssh:"));
        assert_eq!(of("/srv/ssh"), None);
        assert_eq!(of("/srv//nope"), None);
        assert_eq!(of("/ssh:h:/a//ssh"), Some("/ssh:".to_owned()));
    }

    #[test]
    fn words_are_quoted_and_the_home_stays_the_remotes() {
        assert_eq!(quote("$(rm -rf /) 'x'"), r"'$(rm -rf /) '\''x'\'''");
        assert_eq!(shell_path(""), "\"$HOME\"");
        assert_eq!(shell_path("~/a b"), "\"$HOME\"'/a b'");
        assert_eq!(shell_path("x;y"), "\"$HOME\"/'x;y'");
        assert_eq!(shell_path("/srv/`id`"), "'/srv/`id`'");
    }

    #[test]
    fn a_process_there_runs_in_its_directory_by_the_shell_there() {
        add_test_method();
        let name = Name::parse("/fake:h:/").unwrap();
        let command = ["/no/such/zsh".into(), "-c".into(), "pwd; exit 4".into()];
        let argv = process(&name, &command, false).unwrap();
        let mut child = Command::new(&argv[0])
            .args(&argv[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // Held open while it runs, as the server holds it.
        let held = child.stdin.take();
        let out = child.wait_with_output().unwrap();
        drop(held);
        assert_eq!(out.status.code(), Some(4));
        assert_eq!(out.stdout, b"/\n");
    }

    #[test]
    fn a_terminal_there_starts_in_its_directory() {
        add_test_method();
        let name = Name::parse("/fake:h:/").unwrap();
        let argv = terminal(&name, &["pwd".into()]).unwrap();
        let out = Command::new(&argv[0]).args(&argv[1..]).output().unwrap();
        assert!(out.stdout.ends_with(b"/\n"), "{out:?}");
    }

    #[test]
    fn ssh_is_given_the_host_after_its_options_and_never_a_weaker_check() {
        let name = Name::parse("/ssh:me@box#22:/x").unwrap();
        let argv = argv(&name, false, "true").unwrap();
        assert_eq!(argv[0], "ssh");
        assert_eq!(argv[argv.len() - 3..], ["--", "me@box", "true"]);
        assert!(argv.contains(&"BatchMode=yes".to_owned()));
        assert!(!argv.iter().any(|word| word.contains("StrictHostKey")));
    }

    #[test]
    fn a_method_added_runs_the_script_and_gives_up_when_slow_or_cancelled() {
        add_test_method();
        assert!(add_method("ssh", vec!["x".into()]).is_err());
        let name = Name::parse("/fake:h:/").unwrap();
        let never = || false;
        let script = "cat; echo no >&2; exit 3";
        let out = run(&name, script, b"in".to_vec(), &never, PATIENCE).unwrap();
        assert_eq!((out.code, out.stdout.as_slice()), (3, b"in".as_slice()));
        assert_eq!(out.problem(), "no");
        let started = Instant::now();
        let short = Duration::from_millis(100);
        assert!(run(&name, "exec sleep 30", Vec::new(), &never, short).is_err());
        assert_eq!(
            run(&name, "exec sleep 30", Vec::new(), &|| true, PATIENCE).unwrap_err(),
            "cancelled"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
