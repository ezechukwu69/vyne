//! Runs commands on this machine or on a remote host (M47).
//!
//! Remote hosts are reached with the system's `ssh`, so the user's `ssh_config`, keys,
//! agent and jump hosts apply and no SSH library is linked. Passwords are never stored,
//! and `BatchMode` stops `ssh` from asking for one on a pipe nobody reads. Everything
//! needs only a POSIX shell, `uname`, `cat`, `mv` and `sha256sum` or `shasum` on the far end.
//!
//! The pieces: [`Executor`] runs a script; [`detect`] finds the remote's OS and CPU;
//! [`install`] puts a matching `vyne` build in `~/.vyne/bin/<triple>/vyne`, skipping the
//! upload when the hash already matches; [`Tunnel`] forwards the engine's socket to the
//! remote; [`Session`] does all three and says what command an agent there runs.
//!
//! Not built: one shared connection per host (`ControlMaster`); each call connects anew.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use board_core::{Auth, Remote};
use sha2::{Digest, Sha256};

/// Where on the remote, below `$HOME`, the tunnelled engine socket is.
pub const REMOTE_SOCKET: &str = ".vyne/run/engine.sock";

/// How long a tunnel is given to come up.
const TUNNEL_PATIENCE: Duration = Duration::from_secs(20);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cannot run {program}: {source}")]
    Spawn {
        program: String,
        source: std::io::Error,
    },
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("the command failed ({code}): {stderr}")]
    Failed { code: i32, stderr: String },
    #[error("the remote is {os} on {arch}, which no Vyne build is made for")]
    Unsupported { os: String, arch: String },
    #[error("there is no Vyne build for {triple} (looked in {looked})")]
    NoBuild { triple: String, looked: String },
    #[error("the upload arrived damaged: it hashes to {got}, not {want}")]
    Damaged { want: String, got: String },
    #[error("the tunnel did not come up: {0}")]
    Tunnel(String),
    #[error("bad remote: {0}")]
    Bad(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Quotes `text` as one word for a POSIX shell.
pub fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Where a script runs.
#[derive(Clone, Debug)]
pub enum Executor {
    Local,
    Ssh { remote: Remote, program: PathBuf },
}

impl Executor {
    /// The remote, reached with the `ssh` on `PATH`.
    pub fn ssh(remote: Remote) -> Self {
        Self::Ssh {
            remote,
            program: PathBuf::from("ssh"),
        }
    }

    /// The same, with another program standing in for `ssh` (tests use a script).
    pub fn with_program(remote: Remote, program: impl Into<PathBuf>) -> Self {
        Self::Ssh {
            remote,
            program: program.into(),
        }
    }

    fn command(&self, script: &str) -> Result<Command> {
        match self {
            Self::Local => {
                let mut command = Command::new("sh");
                command.arg("-c").arg(script);
                Ok(command)
            }
            Self::Ssh { remote, program } => {
                let mut command = ssh_base(remote, program)?;
                command.args(["--", &remote.host, script]);
                Ok(command)
            }
        }
    }

    /// Runs `script` with `input` on its standard input; its standard output on success.
    pub fn run(&self, script: &str, input: &[u8]) -> Result<Vec<u8>> {
        let mut command = self.command(script)?;
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let program = format!("{:?}", command.get_program());
        let mut child = command
            .spawn()
            .map_err(|source| Error::Spawn { program, source })?;
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| Error::Bad("no stdin".into()))?;
        // Written from its own thread: a command that answers before it has read all
        // would otherwise block both sides.
        let input = input.to_vec();
        let writer = thread::spawn(move || {
            let _ = stdin.write_all(&input);
        });
        let output = child.wait_with_output()?;
        let _ = writer.join();
        if output.status.success() {
            Ok(output.stdout)
        } else {
            Err(Error::Failed {
                code: output.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
            })
        }
    }

    fn text(&self, script: &str) -> Result<String> {
        let out = self.run(script, b"")?;
        Ok(String::from_utf8_lossy(&out).trim().to_owned())
    }

    /// The target's `$HOME`.
    pub fn home(&self) -> Result<String> {
        self.text("printf %s \"$HOME\"")
    }

    /// Reads a file of the target (artifact sync, one way).
    pub fn fetch(&self, path: &str) -> Result<Vec<u8>> {
        self.run(&format!("cat {}", quote(path)), b"")
    }

    /// Writes a file of the target with `mode`, making its directories, through a
    /// temporary name so that a broken upload never replaces a good file.
    pub fn put(&self, path: &str, bytes: &[u8], mode: u32) -> Result<()> {
        let (file, dir) = (quote(path), quote(parent(path)));
        let script = format!(
            "mkdir -p {dir} && cat > {file}.part && chmod {mode:o} {file}.part && mv {file}.part {file}"
        );
        self.run(&script, bytes).map(drop)
    }

    /// The SHA-256 of a file of the target, if it is there.
    pub fn sha256(&self, path: &str) -> Result<Option<String>> {
        let file = quote(path);
        let script =
            format!("[ -f {file} ] && {{ sha256sum {file} 2>/dev/null || shasum -a 256 {file}; }}");
        match self.text(&script) {
            Ok(text) => Ok(text.split_whitespace().next().map(str::to_owned)),
            // Not there is a fine answer; `[` failed and nothing else did.
            Err(Error::Failed { stderr, .. }) if stderr.is_empty() => Ok(None),
            Err(error) => Err(error),
        }
    }
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or(".", |(dir, _)| dir)
}

/// `ssh` with the remote's options, up to where the host goes.
fn ssh_base(remote: &Remote, program: &Path) -> Result<Command> {
    remote.check().map_err(Error::Bad)?;
    let mut command = Command::new(program);
    command.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=15"]);
    if let Some(port) = remote.port {
        command.args(["-p", &port.to_string()]);
    }
    if let Auth::Key(path) = &remote.auth {
        command.args(["-i", path]);
    }
    if let Some(jump) = &remote.jump {
        command.args(["-J", jump]);
    }
    if let Some(user) = &remote.user {
        command.args(["-l", user]);
    }
    Ok(command)
}

/// What a remote runs on: operating system and CPU, as `uname -sm` says them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub os: String,
    pub arch: String,
}

impl Target {
    pub fn parse(uname: &str) -> Self {
        let mut words = uname.split_whitespace();
        Self {
            os: words.next().unwrap_or_default().to_owned(),
            arch: words.next().unwrap_or_default().to_owned(),
        }
    }

    /// The Rust target triple of the build that runs there.
    pub fn triple(&self) -> Result<&'static str> {
        match (self.os.as_str(), self.arch.as_str()) {
            ("Linux", "x86_64") => Ok("x86_64-unknown-linux-gnu"),
            ("Linux", "aarch64" | "arm64") => Ok("aarch64-unknown-linux-gnu"),
            ("Darwin", "x86_64") => Ok("x86_64-apple-darwin"),
            ("Darwin", "arm64" | "aarch64") => Ok("aarch64-apple-darwin"),
            _ => Err(Error::Unsupported {
                os: self.os.clone(),
                arch: self.arch.clone(),
            }),
        }
    }
}

/// Finds out what the executor's machine is.
pub fn detect(executor: &Executor) -> Result<Target> {
    Ok(Target::parse(&executor.text("uname -sm")?))
}

/// The builds of `vyne` there are to upload.
#[derive(Clone, Debug)]
pub struct Builds {
    /// `<dir>/<triple>/vyne` for each triple built for.
    pub dir: PathBuf,
    /// The running executable and the triple it is for, which serves a remote of the same.
    pub own: Option<(String, PathBuf)>,
}

impl Builds {
    /// `dir`, and the running executable for this machine's own triple.
    pub fn standard(dir: PathBuf) -> Self {
        let own = detect(&Executor::Local)
            .ok()
            .and_then(|target| target.triple().ok())
            .zip(std::env::current_exe().ok())
            .map(|(triple, exe)| (triple.to_owned(), exe));
        Self { dir, own }
    }

    pub fn find(&self, triple: &str) -> Result<PathBuf> {
        let file = self.dir.join(triple).join("vyne");
        if file.is_file() {
            return Ok(file);
        }
        match &self.own {
            Some((own, exe)) if own == triple => Ok(exe.clone()),
            _ => Err(Error::NoBuild {
                triple: triple.to_owned(),
                looked: file.display().to_string(),
            }),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// A `vyne` on the remote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installed {
    /// Absolute, on the remote.
    pub path: String,
    pub triple: String,
    /// False when the build there already had this hash.
    pub uploaded: bool,
}

/// Makes sure the remote has the build for its OS and CPU in `~/.vyne/bin/<triple>/vyne`.
pub fn install(executor: &Executor, builds: &Builds) -> Result<Installed> {
    let triple = detect(executor)?.triple()?;
    let local = builds.find(triple)?;
    let mut bytes = Vec::new();
    std::fs::File::open(&local)?.read_to_end(&mut bytes)?;
    let want = hex(&Sha256::digest(&bytes));
    let path = format!("{}/.vyne/bin/{triple}/vyne", executor.home()?);
    let uploaded = executor.sha256(&path)?.as_deref() != Some(want.as_str());
    if uploaded {
        executor.put(&path, &bytes, 0o755)?;
        let got = executor.sha256(&path)?.unwrap_or_default();
        if got != want {
            return Err(Error::Damaged { want, got });
        }
    }
    Ok(Installed {
        path,
        triple: triple.to_owned(),
        uploaded,
    })
}

/// `ssh -R`: the engine's socket, forwarded to a socket on the remote. Ends with this value.
pub struct Tunnel {
    child: Child,
}

impl Tunnel {
    /// Forwards `remote_socket` (absolute, on the remote) to `local_socket`, and waits
    /// for it to exist there.
    pub fn open(executor: &Executor, remote_socket: &str, local_socket: &Path) -> Result<Self> {
        let Executor::Ssh { remote, program } = executor else {
            return Err(Error::Bad("a tunnel needs a remote".into()));
        };
        let mut command = ssh_base(remote, program)?;
        let forward = format!("{remote_socket}:{}", local_socket.display());
        command
            .args(["-N", "-o", "ExitOnForwardFailure=yes"])
            // A socket left by an earlier tunnel would refuse the forward.
            .args(["-o", "StreamLocalBindUnlink=yes", "-R", &forward])
            .args(["--", &remote.host])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let program = format!("{program:?}");
        let child = command
            .spawn()
            .map_err(|source| Error::Spawn { program, source })?;
        let mut tunnel = Self { child };
        let deadline = Instant::now() + TUNNEL_PATIENCE;
        let test = format!("[ -S {} ]", quote(remote_socket));
        loop {
            if let Some(status) = tunnel.child.try_wait()? {
                let mut why = String::new();
                if let Some(mut err) = tunnel.child.stderr.take() {
                    let _ = err.read_to_string(&mut why);
                }
                return Err(Error::Tunnel(format!(
                    "ssh ended ({status}): {}",
                    why.trim()
                )));
            }
            if executor.run(&test, b"").is_ok() {
                return Ok(tunnel);
            }
            if Instant::now() > deadline {
                return Err(Error::Tunnel("timed out".into()));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Tunnel {
    /// `ssh -L`: forwards `remote_socket` (absolute, on the remote) to `local_socket` here, and
    /// waits for it to exist here (M58: a remote agent's host, peeked at and typed to here).
    pub fn bring(executor: &Executor, remote_socket: &str, local_socket: &Path) -> Result<Self> {
        let Executor::Ssh { remote, program } = executor else {
            return Err(Error::Bad("a tunnel needs a remote".into()));
        };
        let mut command = ssh_base(remote, program)?;
        let forward = format!("{}:{remote_socket}", local_socket.display());
        command
            .args(["-N", "-o", "ExitOnForwardFailure=yes"])
            .args(["-o", "StreamLocalBindUnlink=yes", "-L", &forward])
            .args(["--", &remote.host])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        let program = format!("{program:?}");
        let child = command
            .spawn()
            .map_err(|source| Error::Spawn { program, source })?;
        let mut tunnel = Self { child };
        let deadline = Instant::now() + TUNNEL_PATIENCE;
        loop {
            if let Some(status) = tunnel.child.try_wait()? {
                let mut why = String::new();
                if let Some(mut err) = tunnel.child.stderr.take() {
                    let _ = err.read_to_string(&mut why);
                }
                return Err(Error::Tunnel(format!(
                    "ssh ended ({status}): {}",
                    why.trim()
                )));
            }
            if local_socket.exists() {
                return Ok(tunnel);
            }
            if Instant::now() > deadline {
                return Err(Error::Tunnel("timed out".into()));
            }
            thread::sleep(Duration::from_millis(100));
        }
    }

    /// Whether its `ssh` still runs.
    pub fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A remote made ready: the build installed and the engine's socket tunnelled to it.
pub struct Session {
    pub installed: Installed,
    /// What an agent on the remote runs as its MCP server.
    pub command: String,
    /// The forwarded engine socket, a path on the remote.
    pub socket: String,
    tunnel: Tunnel,
}

impl Session {
    pub fn open(remote: Remote, builds: &Builds, engine_socket: &Path) -> Result<Self> {
        Self::open_with(Executor::ssh(remote), builds, engine_socket)
    }

    pub fn open_with(executor: Executor, builds: &Builds, engine_socket: &Path) -> Result<Self> {
        let installed = install(&executor, builds)?;
        let socket = format!("{}/{REMOTE_SOCKET}", executor.home()?);
        let tunnel = Tunnel::open(&executor, &socket, engine_socket)?;
        let command = format!(
            "{} relay --remote --socket {}",
            quote(&installed.path),
            quote(&socket)
        );
        Ok(Self {
            installed,
            command,
            socket,
            tunnel,
        })
    }

    /// Whether the tunnel's `ssh` still runs.
    pub fn alive(&mut self) -> bool {
        matches!(self.tunnel.child.try_wait(), Ok(None))
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// Waits until a script just written can be run.
    fn runnable(script: &Path) {
        // On Linux a child another test forks while the copy is open for writing keeps
        // it open until that child runs its program, and running the copy meanwhile
        // fails with "Text file busy". Wait for that to pass.
        for _ in 0..100 {
            let tried = std::process::Command::new(script)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            match tried {
                Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                _ => break,
            }
        }
    }

    /// A directory with the fake `ssh` in it, which keeps its HOME and its log there.
    struct Fake(PathBuf);

    impl Fake {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("bx-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let script = dir.join("ssh");
            std::fs::copy(
                concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fake-ssh"),
                &script,
            )
            .unwrap();
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
            runnable(&script);
            let _ = std::fs::remove_file(dir.join("ssh.log"));
            Self(dir)
        }

        fn executor(&self) -> Executor {
            let remote = Remote {
                name: "box".into(),
                host: "localhost".into(),
                port: Some(2222),
                user: Some("me".into()),
                auth: Auth::Key("/k".into()),
                jump: Some("jump.test".into()),
            };
            Executor::with_program(remote, self.0.join("ssh"))
        }

        fn builds(&self, bytes: &[u8]) -> Builds {
            let triple = detect(&Executor::Local).unwrap().triple().unwrap();
            let build = self.0.join("builds").join(triple);
            std::fs::create_dir_all(&build).unwrap();
            std::fs::write(build.join("vyne"), bytes).unwrap();
            Builds {
                dir: self.0.join("builds"),
                own: None,
            }
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_os_and_cpu_pick_the_build_and_others_are_said_not_to_have_one() {
        let triple = |text| Target::parse(text).triple();
        assert_eq!(triple("Linux x86_64").unwrap(), "x86_64-unknown-linux-gnu");
        assert_eq!(
            triple("Linux aarch64").unwrap(),
            "aarch64-unknown-linux-gnu"
        );
        assert_eq!(triple("Darwin arm64").unwrap(), "aarch64-apple-darwin");
        let said = triple("FreeBSD amd64").unwrap_err().to_string();
        assert!(said.contains("FreeBSD") && said.contains("amd64"), "{said}");
    }

    #[test]
    fn a_missing_build_is_named() {
        let builds = Builds {
            dir: PathBuf::from("/nowhere"),
            own: None,
        };
        let said = builds
            .find("x86_64-unknown-linux-gnu")
            .unwrap_err()
            .to_string();
        assert!(
            said.contains("no Vyne build for x86_64-unknown-linux-gnu"),
            "{said}"
        );
    }

    #[test]
    fn ssh_gets_the_remotes_options_and_hostile_ones_are_refused() {
        let fake = Fake::new("args");
        let executor = fake.executor();
        assert_eq!(executor.text("echo hi").unwrap(), "hi");
        let log = std::fs::read_to_string(fake.0.join("ssh.log")).unwrap();
        assert!(
            log.contains("-p 2222 -i /k -J jump.test -l me -- localhost echo hi"),
            "{log}"
        );
        let Executor::Ssh {
            mut remote,
            program,
        } = executor
        else {
            unreachable!()
        };
        remote.host = "-oProxyCommand=evil".into();
        let bad = Executor::with_program(remote, program);
        assert!(matches!(bad.run("true", b""), Err(Error::Bad(_))));
    }

    #[test]
    fn a_build_is_uploaded_once_and_again_only_when_it_changes() {
        let fake = Fake::new("upload");
        let executor = fake.executor();
        let first = install(&executor, &fake.builds(b"one")).unwrap();
        assert!(first.uploaded);
        assert!(
            first
                .path
                .ends_with(&format!(".vyne/bin/{}/vyne", first.triple))
        );
        assert_eq!(executor.fetch(&first.path).unwrap(), b"one");
        let mode = std::fs::metadata(&first.path).unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111);

        let again = install(&executor, &fake.builds(b"one")).unwrap();
        assert!(!again.uploaded);
        let changed = install(&executor, &fake.builds(b"two")).unwrap();
        assert!(changed.uploaded);
        assert_eq!(executor.fetch(&first.path).unwrap(), b"two");
    }

    #[test]
    fn a_tunnel_reaches_the_socket_and_goes_with_its_owner() {
        let fake = Fake::new("tunnel");
        let executor = fake.executor();
        let local = fake.0.join("e.sock");
        let _listening = std::os::unix::net::UnixListener::bind(&local).unwrap();
        let remote = format!("{}/r/engine.sock", executor.home().unwrap());
        let tunnel = Tunnel::open(&executor, &remote, &local).unwrap();
        assert!(std::os::unix::net::UnixStream::connect(&remote).is_ok());
        drop(tunnel);
    }

    #[test]
    fn a_socket_there_is_brought_here_and_goes_with_its_owner() {
        let fake = Fake::new("bring");
        let there = fake.0.join("there.sock");
        let _listening = std::os::unix::net::UnixListener::bind(&there).unwrap();
        let here = fake.0.join("here.sock");
        let mut tunnel =
            Tunnel::bring(&fake.executor(), &there.to_string_lossy(), &here).unwrap();
        assert!(tunnel.running());
        assert!(std::os::unix::net::UnixStream::connect(&here).is_ok());
        let log = std::fs::read_to_string(fake.0.join("ssh.log")).unwrap();
        assert!(log.contains("StreamLocalBindUnlink=yes -L"), "{log}");
        drop(tunnel);
    }

    #[test]
    fn a_tunnel_that_ssh_refuses_says_so() {
        let fake = Fake::new("refused");
        std::fs::write(fake.0.join("ssh"), "#!/bin/sh\necho denied >&2\nexit 255\n").unwrap();
        runnable(&fake.0.join("ssh"));
        let said = Tunnel::open(&fake.executor(), "/r/s", Path::new("/l"))
            .err()
            .unwrap()
            .to_string();
        assert!(said.contains("denied"), "{said}");
    }
}
