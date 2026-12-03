//! `vyne`'s window: what `vyne` with no subcommand does. See `docs/features/gui.md`.

use std::path::PathBuf;
use std::process::ExitCode;

use vyne_protocol::WindowKind;

use crate::args::{self, Asked, HELP, Options, USAGE};
use vyne_server::default_socket;

/// The socket asked for, made absolute since a server may be started to run in
/// another directory.
fn socket(asked: Option<PathBuf>) -> Result<PathBuf, String> {
    let path = asked.unwrap_or_else(default_socket);
    std::path::absolute(path).map_err(|error| format!("bad socket path: {error}"))
}

fn say(what: &str) {
    // It may name files, whose names could give the terminal orders.
    let what: String = what
        .chars()
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect();
    eprintln!("vyne: {what}");
}

fn failed(why: &str, code: u8) -> ExitCode {
    say(why);
    ExitCode::from(code)
}

/// Asks the window process of the server at `socket`, if there is one, to open a
/// window, and returns whether it will. Any other answer, or none, means this process
/// is to be the window process.
fn hand_off(socket: &std::path::Path, options: &Options) -> bool {
    let path = match options.file.as_deref().map(std::path::absolute).transpose() {
        Ok(path) => path.and_then(|path| path.into_os_string().into_string().ok()),
        Err(_) => return false,
    };
    vyne_server::request_window(socket, path, options.session, WindowKind::Editor)
}

/// `vyne board`: asks the running window process for a Board window, or else becomes the
/// window process with one.
pub fn board(
    socket: Option<PathBuf>,
    project: Option<String>,
    card: Option<String>,
) -> Result<(), String> {
    self::socket(socket).and_then(|path| {
        let kind = WindowKind::Board {
            project: project.clone(),
            card: card.clone(),
        };
        if vyne_server::request_window(&path, None, None, kind) {
            return Ok(());
        }
        board_window(&path, project, card)
    })
}

#[cfg(all(any(target_os = "macos", target_os = "linux"), feature = "board"))]
fn board_window(
    socket: &std::path::Path,
    project: Option<String>,
    card: Option<String>,
) -> Result<(), String> {
    crate::app::run_board(socket, project, card)
}

#[cfg(not(all(any(target_os = "macos", target_os = "linux"), feature = "board")))]
fn board_window(_: &std::path::Path, _: Option<String>, _: Option<String>) -> Result<(), String> {
    Err(
        "no Board window can be opened here: it needs macOS or Linux and the `board` feature"
            .to_owned(),
    )
}

/// Runs `vyne` for the arguments after the program's name, which are not a subcommand
/// of the command-line program's.
pub fn cli(args: &[String]) -> ExitCode {
    let Some(asked) = args::parse(args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match asked {
        Asked::Help => println!("{USAGE}\n\n{HELP}"),
        Asked::Version => println!("vyne {}", env!("CARGO_PKG_VERSION")),
        Asked::Fonts => {
            if let Err(why) = fonts() {
                return failed(&why, 1);
            }
        }
        Asked::Window(mut options) => {
            // Before a server is started, which reads it.
            match vyne_server::write_starter_init() {
                Ok(Some(path)) => say(&format!("wrote an init file at {}", path.display())),
                Ok(None) => {}
                Err(why) => say(&format!("cannot write a first init file: {why}")),
            }
            let shown = socket(options.socket.take()).and_then(|path| {
                // A capture is drawn by this process, not by one that is running.
                if options.capture.is_none() && hand_off(&path, &options) {
                    return Ok(());
                }
                window(&path, options)
            });
            if let Err(why) = shown {
                return failed(&why, 1);
            }
        }
    }
    ExitCode::SUCCESS
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn window(socket: &std::path::Path, options: args::Options) -> Result<(), String> {
    crate::app::run(socket, options)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn fonts() -> Result<(), String> {
    crate::app::list_fonts();
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn fonts() -> Result<(), String> {
    Err("fonts are listed only on macOS and Linux so far".to_owned())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn window(_: &std::path::Path, _: args::Options) -> Result<(), String> {
    Err("the graphical client runs only on macOS and Linux so far; use `vyne tui`".to_owned())
}
