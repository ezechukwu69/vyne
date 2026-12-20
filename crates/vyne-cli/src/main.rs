//! The `vyne` command: opens the window, runs the server, and talks to it without a
//! window. `vyne tui` is the terminal interface.

mod askpass;
mod attach;
mod engine;
mod mergetool;
mod outside;

use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use vyne_protocol::{Attach, Capabilities, Client, CloseReason, Request, ServerMessage};
use vyne_server::{connect, default_socket};

const USAGE: &str = "\
usage: vyne [--socket PATH] [--session NUMBER] [FILE]
       vyne --list-fonts
       vyne tui [--socket PATH] [--session NUMBER] [FILE]
       vyne health [LANGUAGE]
       vyne server [--socket PATH] [--no-keep]
       vyne board [--socket PATH] [--project FOLDER] [--goal NAME]
       vyne vyne://board[/PROJECT[/GOAL]]
       vyne mcp [--socket PATH] [--project ID] [--http PORT] [--rotate-token]
       vyne hook EVENT [codex|opencode] [--socket PATH] [--injected [--remote]]
       vyne engine --background [--socket PATH]
       vyne relay --remote [--socket PATH] [--project PATH]
       vyne integrations install|uninstall|status [--agent NAME|all] [--scope user|project] [--dry-run] [--editor]
       vyne attach [--socket PATH] [--session NUMBER] [FILE]
       vyne stop [--socket PATH] [--force]
       vyne mergetool [--socket PATH] BASE LOCAL REMOTE MERGED
       vyne diffedit [--socket PATH] LEFT RIGHT
       vyne askpass [--socket PATH] PROMPT
       vyne api [--json] [WORD...]
       vyne call [--socket PATH] WHAT [ARG...]
       vyne mcp --editor [--socket PATH] [--as NAME]
       vyne --version | --help";

/// What a Board command says in a build without the Board.
const BOARD_OFF: &str = "the Board is not in this build: build with `--features board`";

const HELP: &str = "\
The Board (board, vyne://board, mcp, hook, engine, integrations) is in the default build. One
built with `--no-default-features` has it only with `--features board`.

(none)  Open the window, or ask the running one to open another. `vyne --list-fonts`
        lists the fonts installed. Built with the `gui` feature, which is on by default.
tui     Open the editor in this terminal: `vyne tui --help`.
health  List each language with its grammar, language servers and debuggers, and whether each
        is installed; with a language, say where each program is, which server of a group
        runs and what is missing. It loads your packages and init.scm in a process of its
        own, with no socket, and starts no server, debugger or grammar fetch: a server
        that is running is not touched. Colour is left out when NO_COLOR is set or the
        output is not a terminal.
server  Run the editor's server in this terminal until it is stopped. It stays when the
        last window closes (keep syncing in background, which `--no-keep` or
        VYNE_NO_KEEP turns off) in a build with the `board` feature, which is on by default.
board   The board's goals, as buffers of the running editor (a window is started if none
        runs): `--goal` opens one, by name, in `--project`, a folder or its name. A link
        vyne://board/PROJECT/GOAL does the same.
mcp     The board's MCP server on standard input and output, which goes in an agent's
        config. It relays to the engine, and starts `vyne engine --background` if none runs.
        `--http PORT` serves it instead at http://127.0.0.1:PORT/mcp for clients that take
        only a URL, with `Authorization: Bearer` and the token kept in the board directory
        of the state directory (mode 0600); nothing starts it but this. `--rotate-token`
        makes a new token (alone, it only does that). `--editor` is another server: what
        `vyne call` does, as tools for an agent. `--as` names the grant whose permissions
        it has, where VYNE_TOKEN holds no token.
engine  `--background`: run the engine, kept up with no window open.
hook    An agent's hook (Claude Code's, unless `codex` or `opencode` is named): reads the
        event's JSON on standard input, hands it to the engine and prints the answer. Never
        fails the agent. The engine itself gives the agents it starts this hook with
        `--injected` (and `--remote` on another machine, with the forwarded socket): then
        the installed ones are not counted as well.
integrations
        `install`, `uninstall` or `status` of an agent's config (`--agent`: claude-code, the
        default, codex, gemini, copilot, cursor, amp, goose, opencode, aider, or all; `--scope user`,
        the default, or `project`). It prints the diff first; `--dry-run` writes nothing.
        `--editor` is for the editor's own server, `vyne mcp --editor`, in place of the
        Board's, and then `--agent` is all unless given.
relay   `--remote`: the agents' MCP server on a remote host, relaying to the desktop engine
        through the forwarded socket (`--socket`, or ~/.vyne/run/engine.sock). It never starts
        an engine.
attach  Connect to a server, starting one if none is running, and follow
        commands read from standard input. Try `help` there.
stop    Stop the server. Refused while files have unsaved changes, unless forced.
mergetool
        Git's merge tool: opens the merge editor of the running editor on the files BASE
        (which may be missing), LOCAL, REMOTE and MERGED, starting a server if none runs, and
        waits until the file is marked resolved (exit 0) or left (exit 1). Set it up with
        `git config merge.tool vyne` and `git config mergetool.vyne.cmd 'vyne mergetool
        \"$BASE\" \"$LOCAL\" \"$REMOTE\" \"$MERGED\"'`; Vyne never changes your Git config.
        Jujutsu's `jj resolve --tool` runs it too: Vyne's own runs of jj give it on the
        command line.
diffedit
        Jujutsu's diff editor, for `jj split -i` and `jj squash -i`: opens the diff editor
        of the running editor on the two directories LEFT and RIGHT (absolute, with no link
        that points out of them), where lines, hunks, files and whole syntax items are
        chosen, and waits until the choice is written into RIGHT (exit 0) or given up
        (exit 1). Vyne's own runs of jj give it on the command line, never in your jj config.
askpass Git's and ssh's askpass, for the commands Vyne runs: asks the running editor for a
        password or a passphrase in a prompt that shows dots and prints the answer on standard
        output, and nothing else. It exits with 1 if the question is cancelled, and never
        starts a server. Vyne's own runs give it to Git and ssh through `GIT_ASKPASS`,
        `SSH_ASKPASS` and `SSH_ASKPASS_REQUIRE=force`, with `VYNE_ASKPASS=1`, which makes `vyne
        PROMPT` mean `vyne askpass PROMPT`; nothing is put in your configuration.
api     List everything Scheme can use and configure, for AI agents and other programs:
        with words, all about the names that contain one. `--json` prints it as JSON.
call    Ask the running editor for one thing, from another program: commands, buffers,
        read BUFFER, open PATH, edit BUFFER OLD NEW, undo, process LINE,
        run COMMAND [ANSWER...] or eval CODE. Reading needs no permission; the rest needs
        a token, which M-x grant-outside-access gives, in VYNE_TOKEN.

The socket is VYNE_SOCKET, or one in a directory of yours alone under
XDG_RUNTIME_DIR or the temporary directory. Copies of unsaved text, saved menu
defaults, and the history if it is saved, are kept under VYNE_STATE_DIR, or
XDG_STATE_HOME, or ~/.local/state/vyne. Packages are kept under VYNE_DATA_DIR, or
XDG_DATA_HOME, or ~/.local/share/vyne.";

/// How long a server has to stop.
const PATIENCE: Duration = Duration::from_secs(60);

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
    /// `vyne call`: one call of the API for outside programs.
    Call {
        words: Vec<String>,
    },
    /// `vyne mcp --editor`: that API as an MCP server on standard input and output.
    /// `agent` names the grant whose permissions it has, without `VYNE_TOKEN`.
    EditorMcp {
        agent: Option<String>,
    },
    Version,
    Help,
    Server {
        keep: bool,
    },
    Board {
        project: Option<String>,
        /// From `--goal` or a `vyne://board/<project>/<goal>` link: the goal to open.
        goal: Option<String>,
    },
    /// The stdio relay that an agent's MCP config runs.
    Mcp {
        project: Option<String>,
        /// Serve over HTTP on this port of `127.0.0.1` instead of standard input.
        http: Option<u16>,
        rotate_token: bool,
    },
    /// An agent's hook, with the event it fires for; `agent` is none for Claude Code.
    Hook {
        event: String,
        agent: Option<String>,
        /// The engine gave it to a run of its own.
        injected: bool,
        /// The run is on another machine than the engine.
        remote: bool,
    },
    /// Puts `vyne mcp` and `vyne hook` in an agent's configuration, or takes them out.
    Integrations {
        action: String,
        scope: String,
        dry_run: bool,
        agent: String,
        /// The editor's own MCP server rather than the board's.
        editor: bool,
    },
    /// The engine, kept running with no window.
    Engine,
    /// `vyne relay --remote`, on a remote host.
    Relay {
        project: Option<String>,
    },
    /// What is there for each language, or for one.
    Health {
        language: Option<String>,
    },
    Attach {
        session: Option<u64>,
        file: Option<PathBuf>,
    },
    Stop {
        force: bool,
    },
    /// Git's merge tool, with the files it is given: base, local, remote, merged.
    Mergetool {
        files: [PathBuf; 4],
    },
    /// Jujutsu's diff editor, with the two trees it is given: left and right.
    Diffedit {
        files: [PathBuf; 2],
    },
    /// Git's and ssh's askpass, with the question they ask.
    Askpass {
        prompt: String,
    },
    Api {
        words: Vec<String>,
        json: bool,
    },
}

/// Reads the arguments: what is asked for and, if given, the socket.
fn parse(args: &[String]) -> Option<(Asked, Option<PathBuf>)> {
    let (verb, rest) = args.split_first()?;
    // A `vyne://` link, as the desktop entry hands it over.
    if verb.starts_with("vyne://") {
        let link = vyne_protocol::parse_board_link(verb)?;
        let asked = Asked::Board {
            project: link.project,
            goal: link.goal,
        };
        return rest.is_empty().then_some((asked, None));
    }
    if verb == "call" {
        let (socket, rest) = match rest.split_first() {
            Some((option, rest)) if option == "--socket" => {
                let (path, rest) = rest.split_first()?;
                (Some(PathBuf::from(path)), rest)
            }
            _ => (None, rest),
        };
        let words = rest.to_vec();
        return (!words.is_empty()).then_some((Asked::Call { words }, socket));
    }
    if verb == "mcp" && rest.first().is_some_and(|first| first == "--editor") {
        let (mut socket, mut agent) = (None, None);
        let mut options = rest[1..].iter();
        while let Some(option) = options.next() {
            match option.as_str() {
                "--socket" if socket.is_none() => socket = Some(PathBuf::from(options.next()?)),
                "--as" if agent.is_none() => agent = Some(options.next()?.clone()),
                _ => return None,
            }
        }
        return Some((Asked::EditorMcp { agent }, socket));
    }
    if verb == "health" {
        let language = match rest {
            [] => None,
            [one] if !one.starts_with('-') => Some(one.clone()),
            _ => return None,
        };
        return Some((Asked::Health { language }, None));
    }
    if verb == "api" {
        let (options, words): (Vec<&String>, Vec<&String>) =
            rest.iter().partition(|word| word.starts_with('-'));
        let known = options.iter().all(|option| option.as_str() == "--json");
        let asked = Asked::Api {
            words: words.into_iter().cloned().collect(),
            json: !options.is_empty(),
        };
        return known.then_some((asked, None));
    }
    let (mut socket, mut session, mut force, mut file) = (None, None, false, None);
    let (mut project, mut no_keep, mut flag, mut word) = (None, false, false, None);
    let mut goal = None;
    let (mut scope, mut dry_run, mut editor) = (None, false, false);
    let (mut agent, mut http, mut rotate) = (None, None::<u16>, false);
    let mut injected = false;
    let mut files: Vec<PathBuf> = Vec::new();
    let mut rest = rest.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--socket" if socket.is_none() => socket = Some(PathBuf::from(rest.next()?)),
            "--session" if verb == "attach" && session.is_none() => {
                session = Some(rest.next()?.parse().ok()?);
            }
            "--force" if verb == "stop" => force = true,
            "--no-keep" if verb == "server" => no_keep = true,
            "--project"
                if matches!(verb.as_str(), "board" | "mcp" | "relay") && project.is_none() =>
            {
                project = Some(rest.next()?.clone());
            }
            "--goal" if verb == "board" && goal.is_none() => goal = Some(rest.next()?.clone()),
            "--scope" if verb == "integrations" && scope.is_none() => {
                scope = Some(
                    rest.next()
                        .filter(|s| matches!(s.as_str(), "user" | "project"))?,
                );
            }
            "--dry-run" if verb == "integrations" => dry_run = true,
            "--editor" if verb == "integrations" => editor = true,
            "--agent" if verb == "integrations" && agent.is_none() => agent = Some(rest.next()?),
            "--http" if verb == "mcp" && http.is_none() => http = Some(rest.next()?.parse().ok()?),
            "--rotate-token" if verb == "mcp" => rotate = true,
            "--background" if verb == "engine" => flag = true,
            "--remote" if matches!(verb.as_str(), "relay" | "hook") => flag = true,
            "--injected" if verb == "hook" => injected = true,
            other
                if verb == "hook"
                    && word.is_some()
                    && matches!(other, "codex" | "opencode")
                    && agent.is_none() =>
            {
                agent = Some(argument);
            }
            other
                if word.is_none()
                    && match verb.as_str() {
                        "hook" => !other.starts_with('-'),
                        "integrations" => matches!(other, "install" | "uninstall" | "status"),
                        _ => false,
                    } =>
            {
                word = Some(other);
            }
            other if verb == "attach" && file.is_none() && !other.starts_with('-') => {
                file = Some(PathBuf::from(other));
            }
            other if verb == "mergetool" && files.len() < 4 => files.push(PathBuf::from(other)),
            other if verb == "diffedit" && files.len() < 2 => files.push(PathBuf::from(other)),
            other if verb == "askpass" && files.is_empty() => files.push(PathBuf::from(other)),
            _ => return None,
        }
    }
    let asked = match verb.as_str() {
        "--version" if args.len() == 1 => Asked::Version,
        "--help" if args.len() == 1 => Asked::Help,
        "server" => Asked::Server { keep: !no_keep },
        "board" => Asked::Board { project, goal },
        "mcp" => Asked::Mcp {
            project,
            http,
            rotate_token: rotate,
        },
        "hook" if word.is_some() => Asked::Hook {
            event: word?.to_owned(),
            agent: agent.cloned(),
            injected,
            remote: flag,
        },
        "engine" if flag => Asked::Engine,
        "relay" if flag => Asked::Relay { project },
        "integrations" if word.is_some() => Asked::Integrations {
            action: word?.to_owned(),
            scope: scope.cloned().unwrap_or_else(|| "user".to_owned()),
            dry_run,
            // The editor is set up in every agent found; the board in one, unless asked.
            agent: agent
                .cloned()
                .unwrap_or_else(|| if editor { "all" } else { "claude-code" }.to_owned()),
            editor,
        },
        "attach" => Asked::Attach { session, file },
        "stop" => Asked::Stop { force },
        "mergetool" => Asked::Mergetool {
            files: <[PathBuf; 4]>::try_from(files).ok()?,
        },
        "diffedit" => Asked::Diffedit {
            files: <[PathBuf; 2]>::try_from(files).ok()?,
        },
        "askpass" => Asked::Askpass {
            prompt: files.pop()?.to_str()?.to_owned(),
        },
        _ => return None,
    };
    Some((asked, socket))
}

/// The subcommands that do not open a window: each is in [`USAGE`] and [`HELP`].
const SUBCOMMANDS: [&str; 15] = [
    "server",
    "attach",
    "stop",
    "mergetool",
    "diffedit",
    "askpass",
    "api",
    "health",
    "call",
    "board",
    "mcp",
    "hook",
    "engine",
    "relay",
    "integrations",
];

/// Whether the first argument names a subcommand that does not open a window.
fn is_subcommand(first: Option<&str>) -> bool {
    first.is_some_and(|first| {
        first.starts_with("vyne://")
            || matches!(first, "--version" | "--help")
            || SUBCOMMANDS.contains(&first)
    })
}

/// `vyne board [PROJECT [GOAL]]` and `vyne://board` links: the board's buffers (M56) in the
/// running editor's window, or in a window started for them when none runs.
fn board(
    socket: Option<PathBuf>,
    project: Option<String>,
    goal: Option<String>,
) -> Result<(), Failure> {
    if !cfg!(feature = "board") {
        return Err(BOARD_OFF.to_owned().into());
    }
    let socket = std::path::absolute(socket.unwrap_or_else(default_socket))
        .map_err(|error| format!("bad socket path: {error}"))?;
    // Session 0 asks for the board in a window that is open, never in a new one: the
    // window started below opens its own, which is where the board goes.
    let ask = |only_shown: bool| {
        let kind = vyne_protocol::WindowKind::Board {
            project: project.clone(),
            goal: goal.clone(),
        };
        vyne_server::request_window(&socket, None, only_shown.then_some(0), kind)
    };
    if ask(false) {
        return Ok(());
    }
    // No window runs: this program starts one, which is asked again once it is up.
    if cfg!(feature = "gui") {
        let program = std::env::current_exe().map_err(|error| error.to_string())?;
        std::process::Command::new(program)
            .arg("--socket")
            .arg(&socket)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|error| format!("cannot start the window: {error}"))?;
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(250));
            if ask(true) {
                return Ok(());
            }
        }
        return Err("the window did not start in 15 seconds".to_owned().into());
    }
    Err(
        "no window is running, and this build has no window: built without `gui`"
            .to_owned()
            .into(),
    )
}

#[cfg(feature = "gui")]
fn window(args: &[String]) -> ExitCode {
    vyne_gui::cli::cli(args)
}

/// A build without the window, which is what a remote host needs.
#[cfg(not(feature = "gui"))]
fn window(_: &[String]) -> ExitCode {
    eprintln!("vyne: built without the `gui` feature, so there is no window\n{USAGE}");
    ExitCode::from(2)
}

fn serve(socket: &Path, keep: bool) -> Result<(), Failure> {
    // Without the board there is no background sync to keep the server for.
    let kept = keep
        && cfg!(feature = "board")
        && std::env::var_os("VYNE_NO_KEEP").is_none_or(|set| set.is_empty());
    vyne_server::serve(socket, kept).map_err(|error| Failure {
        code: match error.kind() {
            io::ErrorKind::AddrInUse => vyne_server::TAKEN,
            _ => 1,
        },
        why: error.to_string(),
    })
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
    let socket_arg = socket.clone();
    // Absolute, since a server may be started to run in another directory.
    let socket = || {
        let path = socket.unwrap_or_else(default_socket);
        std::path::absolute(path).map_err(|error| format!("bad socket path: {error}"))
    };
    let say = |text: String| writeln!(io::stdout(), "{text}").map_err(|error| error.to_string());
    match asked {
        Asked::Call { words } => say(outside::call(&socket()?, &words)?)?,
        Asked::EditorMcp { agent } => outside::mcp(&socket()?, agent)?,
        Asked::Version => say(format!("vyne {}", env!("CARGO_PKG_VERSION")))?,
        Asked::Help => say(format!("{USAGE}\n\n{HELP}"))?,
        Asked::Health { language } => {
            let colour = io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
            let asked = vyne_server::HealthAsked {
                language: language.as_deref(),
                colour,
            };
            let said = vyne_server::health(&asked).map_err(|error| error.to_string())??;
            say(said.trim_end().to_owned())?;
        }
        Asked::Server { keep } => serve(&socket()?, keep)?,
        Asked::Board { project, goal } => board(Some(socket()?), project, goal)?,
        Asked::Mcp {
            project,
            http,
            rotate_token,
        } => engine::mcp(&socket()?, project, http, rotate_token)?,
        Asked::Engine => engine::background(&socket()?)?,
        Asked::Hook {
            event,
            agent,
            injected,
            remote,
        } => engine::hook(&socket()?, &event, agent.as_deref(), injected, remote)?,
        Asked::Integrations {
            action,
            scope,
            dry_run,
            agent,
            editor,
        } => engine::integrations(&action, &scope, dry_run, &agent, editor)?,
        Asked::Relay { project } => engine::relay_remote(socket_arg, project)?,
        Asked::Attach { session, file } => attach::attach(&socket()?, session, file)?,
        Asked::Stop { force } => stop(&socket()?, force)?,
        Asked::Mergetool { files } => mergetool::mergetool(&socket()?, files)?,
        Asked::Diffedit { files } => mergetool::diffedit(&socket()?, files)?,
        Asked::Askpass { prompt } => askpass::askpass(&socket()?, &prompt, &mut io::stdout())?,
        Asked::Api { words, json } => {
            let listed = vyne_server::describe(&words, json).map_err(|error| error.to_string())?;
            // Whoever reads it may have read enough.
            match writeln!(io::stdout(), "{listed}") {
                Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
                    return Err(error.to_string().into());
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    // A terminal's program is started by this binary again: see `vyne_server::terminals`.
    let all: Vec<String> = std::env::args().collect();
    if let Some(error) = vyne_server::terminal_helper(&all) {
        eprintln!("vyne: cannot start the program: {error}");
        return ExitCode::from(127);
    }
    // An agent's host (M51): before anything else, so it runs none of a first run's work.
    #[cfg(feature = "board")]
    if let Some(code) = board_host::main(&all, vyne_server::TERMINAL_HELPER) {
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    let mut args: Option<Vec<String>> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.into_string().ok())
        .collect();
    // Git and ssh run their askpass with the question as the only argument.
    if std::env::var_os("VYNE_ASKPASS").is_some_and(|set| set == "1")
        && let Some(only) = args.as_mut().filter(|args| args.len() == 1)
    {
        only.insert(0, "askpass".to_owned());
    }
    if let Some(args) = args.as_deref() {
        match args.split_first() {
            Some((verb, rest)) if verb == "tui" => return vyne_tui::cli::cli(rest),
            // Anything that is not one of the subcommands is the window's.
            first if !is_subcommand(first.map(|(verb, _)| verb.as_str())) => return window(args),
            _ => {}
        }
    }
    let Some((asked, socket)) = args.as_deref().and_then(parse) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match run(asked, socket) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure { why, code }) => {
            // It may name files, whose names could give the terminal orders.
            eprintln!("vyne: {}", vyne_client::status::printable(&why));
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

    /// `--help` names every subcommand, and the usage every option that `parse` reads.
    #[test]
    fn the_help_names_every_subcommand_and_option() {
        for verb in SUBCOMMANDS {
            assert!(USAGE.contains(&format!("       vyne {verb} ")), "{verb}");
            let entry = |line: &str| line.split(' ').next() == Some(verb);
            assert!(HELP.lines().any(entry), "{verb}");
        }
        let source = include_str!("main.rs").split("\nfn parse(").nth(1).unwrap();
        let parse = source.split("\n}\n").next().unwrap();
        for option in parse.split('"').filter(|word| word.starts_with("--")) {
            assert!(USAGE.contains(option), "{option}");
        }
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
            ("server", Asked::Server { keep: true }, None),
            ("health", Asked::Health { language: None }, None),
            (
                "health rust",
                Asked::Health {
                    language: Some("rust".to_owned()),
                },
                None,
            ),
            (
                "server --socket s",
                Asked::Server { keep: true },
                socket.clone(),
            ),
            ("server --no-keep", Asked::Server { keep: false }, None),
            (
                "board",
                Asked::Board {
                    project: None,
                    goal: None,
                },
                None,
            ),
            (
                "vyne://board/p/c",
                Asked::Board {
                    project: Some("p".to_owned()),
                    goal: Some("c".to_owned()),
                },
                None,
            ),
            (
                "board --project shop --goal restore",
                Asked::Board {
                    project: Some("shop".to_owned()),
                    goal: Some("restore".to_owned()),
                },
                None,
            ),
            (
                "board --project p --socket s",
                Asked::Board {
                    project: Some("p".to_owned()),
                    goal: None,
                },
                socket.clone(),
            ),
            (
                "mcp",
                Asked::Mcp {
                    project: None,
                    http: None,
                    rotate_token: false,
                },
                None,
            ),
            (
                "mcp --http 7637",
                Asked::Mcp {
                    project: None,
                    http: Some(7637),
                    rotate_token: false,
                },
                None,
            ),
            (
                "mcp --rotate-token",
                Asked::Mcp {
                    project: None,
                    http: None,
                    rotate_token: true,
                },
                None,
            ),
            (
                "mcp --project p",
                Asked::Mcp {
                    project: Some("p".to_owned()),
                    http: None,
                    rotate_token: false,
                },
                None,
            ),
            ("engine --background", Asked::Engine, None),
            (
                "hook SessionStart",
                Asked::Hook {
                    event: "SessionStart".to_owned(),
                    agent: None,
                    injected: false,
                    remote: false,
                },
                None,
            ),
            (
                "hook Stop --injected --remote --socket /s",
                Asked::Hook {
                    event: "Stop".to_owned(),
                    agent: None,
                    injected: true,
                    remote: true,
                },
                Some("/s".into()),
            ),
            (
                "hook Stop codex",
                Asked::Hook {
                    event: "Stop".to_owned(),
                    agent: Some("codex".to_owned()),
                    injected: false,
                    remote: false,
                },
                None,
            ),
            (
                "hook Stop opencode --injected --socket /s",
                Asked::Hook {
                    event: "Stop".to_owned(),
                    agent: Some("opencode".to_owned()),
                    injected: true,
                    remote: false,
                },
                Some("/s".into()),
            ),
            (
                "integrations install --scope project --dry-run",
                Asked::Integrations {
                    action: "install".to_owned(),
                    scope: "project".to_owned(),
                    dry_run: true,
                    agent: "claude-code".to_owned(),
                    editor: false,
                },
                None,
            ),
            (
                "integrations status",
                Asked::Integrations {
                    action: "status".to_owned(),
                    scope: "user".to_owned(),
                    dry_run: false,
                    agent: "claude-code".to_owned(),
                    editor: false,
                },
                None,
            ),
            (
                "integrations install --agent codex",
                Asked::Integrations {
                    action: "install".to_owned(),
                    scope: "user".to_owned(),
                    dry_run: false,
                    agent: "codex".to_owned(),
                    editor: false,
                },
                None,
            ),
            (
                "integrations status --editor",
                Asked::Integrations {
                    action: "status".to_owned(),
                    scope: "user".to_owned(),
                    dry_run: false,
                    agent: "all".to_owned(),
                    editor: true,
                },
                None,
            ),
            (
                "mcp --editor --as codex --socket s",
                Asked::EditorMcp {
                    agent: Some("codex".to_owned()),
                },
                socket.clone(),
            ),
            ("relay --remote", Asked::Relay { project: None }, None),
            (
                "relay --remote --socket s",
                Asked::Relay { project: None },
                socket.clone(),
            ),
            ("attach", attach(None, None), None),
            ("attach f --session 3", attach(Some(3), Some("f")), None),
            (
                "attach --socket s f",
                attach(None, Some("f")),
                socket.clone(),
            ),
            (
                "mergetool ./b ./l ./r ./m",
                Asked::Mergetool {
                    files: ["./b", "./l", "./r", "./m"].map(PathBuf::from),
                },
                None,
            ),
            (
                "mergetool --socket s b l r m",
                Asked::Mergetool {
                    files: ["b", "l", "r", "m"].map(PathBuf::from),
                },
                socket.clone(),
            ),
            ("stop", Asked::Stop { force: false }, None),
            (
                "askpass --socket s Password:",
                Asked::Askpass {
                    prompt: "Password:".to_owned(),
                },
                socket.clone(),
            ),
            (
                "api",
                Asked::Api {
                    words: Vec::new(),
                    json: false,
                },
                None,
            ),
            (
                "api face --json",
                Asked::Api {
                    words: vec!["face".to_owned()],
                    json: true,
                },
                None,
            ),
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
            "board f",
            "vyne://board/p/c x",
            "vyne://elsewhere",
            "board --project",
            "board --no-keep",
            "engine",
            "relay",
            "hook",
            "hook --x",
            "integrations",
            "integrations frob",
            "integrations install --scope other",
            "hook X --dry-run",
            "mcp x",
            "mcp --http",
            "mcp --http x",
            "board --http 1",
            "mcp --background",
            "engine --project p",
            "attach a b",
            "attach --session",
            "attach --session x",
            "attach --session 1 --session 2",
            "attach --force",
            "attach -f",
            "stop f",
            "stop --session 1",
            "mergetool",
            "mergetool b l r",
            "mergetool b l r m x",
            "mergetool --force b l r m",
            "askpass",
            "askpass a b",
            "frob",
        ] {
            assert_eq!(read(line), None, "{line}");
        }
    }
}
