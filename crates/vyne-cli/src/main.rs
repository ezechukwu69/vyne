//! The `vyne` command: runs the server, and talks to it without a window.

mod attach;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use vyne_protocol::{Attach, Capabilities, Client, CloseReason, Request, ServerMessage};
use vyne_server::{
    Options, Recovery, Server, claim, connect, default_recovery_directory, default_socket,
};

const USAGE: &str = "\
usage: vyne server [--socket PATH]
       vyne attach [--socket PATH] [--session NUMBER] [FILE]
       vyne stop [--socket PATH] [--force]
       vyne --version | --help";

const HELP: &str = "\
server  Run the editor's server in this terminal until it is stopped.
attach  Connect to a server, starting one if none is running, and follow
        commands read from standard input. Try `help` there.
stop    Stop the server. Refused while files have unsaved changes, unless forced.

The socket is VYNE_SOCKET, or one in a directory of yours alone under
XDG_RUNTIME_DIR or the temporary directory. Copies of unsaved text are kept
under VYNE_STATE_DIR, or XDG_STATE_HOME, or ~/.local/state/vyne.";

/// How long a server has to stop.
const PATIENCE: Duration = Duration::from_secs(60);

/// How often a server copies unsaved text, so that a crash loses no more than this.
const COPIES: Duration = Duration::from_secs(5);

/// The exit code of a server that finds another has its socket.
const TAKEN: u8 = 3;

/// Why a command failed, and the exit code that says so.
struct Failure {
    why: String,
    code: u8,
}

impl From<String> for Failure {
    fn from(why: String) -> Self {
        Self { why, code: 1 }
    }
}

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Version,
    Help,
    Server,
    Attach {
        session: Option<u64>,
        file: Option<PathBuf>,
    },
    Stop {
        force: bool,
    },
}

/// Reads the arguments: what is asked for and, if given, the socket.
fn parse(args: &[String]) -> Option<(Asked, Option<PathBuf>)> {
    let (verb, rest) = args.split_first()?;
    let (mut socket, mut session, mut force, mut file) = (None, None, false, None);
    let mut rest = rest.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--socket" if socket.is_none() => socket = Some(PathBuf::from(rest.next()?)),
            "--session" if verb == "attach" && session.is_none() => {
                session = Some(rest.next()?.parse().ok()?);
            }
            "--force" if verb == "stop" => force = true,
            other if verb == "attach" && file.is_none() && !other.starts_with('-') => {
                file = Some(PathBuf::from(other));
            }
            _ => return None,
        }
    }
    let asked = match verb.as_str() {
        "--version" if args.len() == 1 => Asked::Version,
        "--help" if args.len() == 1 => Asked::Help,
        "server" => Asked::Server,
        "attach" => Asked::Attach { session, file },
        "stop" => Asked::Stop { force },
        _ => return None,
    };
    Some((asked, socket))
}

fn serve(socket: &Path) -> Result<(), Failure> {
    let claim = claim(socket).map_err(|error| Failure {
        code: match error.kind() {
            io::ErrorKind::AddrInUse => TAKEN,
            _ => 1,
        },
        why: error.to_string(),
    })?;
    let recovery = default_recovery_directory().map(|directory| Recovery {
        directory,
        every: COPIES,
    });
    if recovery.is_none() {
        eprintln!("vyne: no home directory, so unsaved text is not copied for recovery");
    }
    let options = Options {
        recovery,
        ..Options::default()
    };
    let server = Server::start(options).map_err(|error| error.to_string())?;
    let listening = claim
        .listen(server.connector())
        .map_err(|error| error.to_string())?;
    eprintln!("vyne: listening on {}", socket.display());
    let stopped = server.wait().map_err(|error| error.to_string());
    drop(listening);
    Ok(stopped?)
}

fn stop(socket: &Path, force: bool) -> Result<(), String> {
    let stream =
        connect(socket).map_err(|error| format!("no server at {}: {error}", socket.display()))?;
    let mut client = Client::greet(stream, Attach::Control, Capabilities::default())
        .map_err(|error| error.to_string())?;
    client
        .send(Request::Shutdown { force })
        .map_err(|error| error.to_string())?;
    loop {
        match client.receive(PATIENCE) {
            Ok(ServerMessage::Closed {
                reason: CloseReason::Stopping,
            }) => return Ok(()),
            Ok(ServerMessage::Error { text, .. }) => {
                return Err(format!("{text} (--force)"));
            }
            Ok(_) => {}
            Err(error) => return Err(error.to_string()),
        }
    }
}

fn run(asked: Asked, socket: Option<PathBuf>) -> Result<(), Failure> {
    // Absolute, since a server may be started to run in another directory.
    let socket = || {
        let path = socket.unwrap_or_else(default_socket);
        std::path::absolute(path).map_err(|error| format!("bad socket path: {error}"))
    };
    let say = |text: String| writeln!(io::stdout(), "{text}").map_err(|error| error.to_string());
    match asked {
        Asked::Version => say(format!("vyne {}", env!("CARGO_PKG_VERSION")))?,
        Asked::Help => say(format!("{USAGE}\n\n{HELP}"))?,
        Asked::Server => serve(&socket()?)?,
        Asked::Attach { session, file } => attach::attach(&socket()?, session, file)?,
        Asked::Stop { force } => stop(&socket()?, force)?,
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Option<Vec<String>> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.into_string().ok())
        .collect();
    let Some((asked, socket)) = args.as_deref().and_then(parse) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(asked, socket) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure { why, code }) => {
            // It may name files, whose names could give the terminal orders.
            eprintln!("vyne: {}", attach::printable(&why));
            ExitCode::from(code)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Option<(Asked, Option<PathBuf>)> {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        parse(&args)
    }

    #[test]
    fn the_command_line_says_what_is_asked_for() {
        let socket = Some(PathBuf::from("s"));
        let attach = |session, file: Option<&str>| Asked::Attach {
            session,
            file: file.map(PathBuf::from),
        };
        for (line, asked, socket) in [
            ("--version", Asked::Version, None),
            ("--help", Asked::Help, None),
            ("server", Asked::Server, None),
            ("server --socket s", Asked::Server, socket.clone()),
            ("attach", attach(None, None), None),
            ("attach f --session 3", attach(Some(3), Some("f")), None),
            (
                "attach --socket s f",
                attach(None, Some("f")),
                socket.clone(),
            ),
            ("stop", Asked::Stop { force: false }, None),
            (
                "stop --force --socket s",
                Asked::Stop { force: true },
                socket,
            ),
        ] {
            assert_eq!(read(line), Some((asked, socket)), "{line}");
        }
        for line in [
            "",
            "--version server",
            "server f",
            "server --force",
            "server --session 1",
            "server --socket",
            "server --socket a --socket b",
            "attach a b",
            "attach --session",
            "attach --session x",
            "attach --session 1 --session 2",
            "attach --force",
            "attach -f",
            "stop f",
            "stop --session 1",
            "frob",
        ] {
            assert_eq!(read(line), None, "{line}");
        }
    }
}
