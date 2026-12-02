//! `vyne-gui`: Vyne in a window.

use std::path::PathBuf;
use std::process::ExitCode;

use vyne_gui::args::{self, Asked, HELP, USAGE};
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
    eprintln!("vyne-gui: {what}");
}

fn failed(why: &str, code: u8) -> ExitCode {
    say(why);
    ExitCode::from(code)
}

fn main() -> ExitCode {
    // A terminal's program is started by this binary again: see `vyne_server::terminals`.
    let all: Vec<String> = std::env::args().collect();
    if let Some(error) = vyne_server::terminal_helper(&all) {
        eprintln!("vyne: cannot start the program: {error}");
        return ExitCode::from(127);
    }
    let args: Option<Vec<String>> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.into_string().ok())
        .collect();
    let Some(asked) = args.as_deref().and_then(args::parse) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match asked {
        Asked::Help => println!("{USAGE}\n\n{HELP}"),
        Asked::Version => println!("vyne-gui {}", env!("CARGO_PKG_VERSION")),
        Asked::Fonts => {
            if let Err(why) = fonts() {
                return failed(&why, 1);
            }
        }
        Asked::Server { socket: asked } => {
            let served = socket(asked).map_err(|why| (why, 1)).and_then(|socket| {
                vyne_server::serve(&socket).map_err(|error| {
                    let code = match error.kind() {
                        std::io::ErrorKind::AddrInUse => vyne_server::TAKEN,
                        _ => 1,
                    };
                    (error.to_string(), code)
                })
            });
            if let Err((why, code)) = served {
                return failed(&why, code);
            }
        }
        Asked::Window(mut options) => {
            // Before a server is started, which reads it.
            match vyne_server::write_starter_init() {
                Ok(Some(path)) => say(&format!("wrote an init file at {}", path.display())),
                Ok(None) => {}
                Err(why) => say(&format!("cannot write a first init file: {why}")),
            }
            let shown = socket(options.socket.take()).and_then(|path| window(&path, options));
            if let Err(why) = shown {
                return failed(&why, 1);
            }
        }
    }
    ExitCode::SUCCESS
}

#[cfg(target_os = "macos")]
fn window(socket: &std::path::Path, options: args::Options) -> Result<(), String> {
    vyne_gui::app::run(socket, options)
}

#[cfg(target_os = "macos")]
fn fonts() -> Result<(), String> {
    vyne_gui::app::list_fonts();
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn fonts() -> Result<(), String> {
    Err("fonts are listed only on macOS so far".to_owned())
}

#[cfg(not(target_os = "macos"))]
fn window(_: &std::path::Path, _: args::Options) -> Result<(), String> {
    Err("the graphical client runs only on macOS so far; use `vyne attach`".to_owned())
}
