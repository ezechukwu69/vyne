//! `vyne tui`: Vyne in a terminal.

use std::path::PathBuf;
use std::process::ExitCode;

use vyne_client::status::printable;
use vyne_server::default_socket;

use crate::args::{self, Asked, HELP, USAGE};

/// The socket asked for, made absolute since a server may be started to run in
/// another directory.
fn socket(asked: Option<PathBuf>) -> Result<PathBuf, String> {
    let path = asked.unwrap_or_else(default_socket);
    std::path::absolute(path).map_err(|error| format!("bad socket path: {error}"))
}

fn failed(why: &str, code: u8) -> ExitCode {
    // It may name files, whose names could give the terminal orders.
    eprintln!("vyne tui: {}", printable(why));
    ExitCode::from(code)
}

/// Runs `vyne tui` for the arguments after `tui`.
pub fn cli(args: &[String]) -> ExitCode {
    let Some(asked) = args::parse(args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    match asked {
        Asked::Help => println!("{USAGE}\n\n{HELP}"),
        Asked::Version => println!("vyne {}", env!("CARGO_PKG_VERSION")),
        Asked::Terminal(mut options) => {
            // Before a server is started, which reads it.
            match vyne_server::write_starter_init() {
                Ok(Some(path)) => eprintln!("wrote an init file at {}", path.display()),
                Ok(None) => {}
                Err(why) => eprintln!("cannot write a first init file: {why}"),
            }
            let shown =
                socket(options.socket.take()).and_then(|path| crate::app::run(&path, options));
            if let Err(why) = shown {
                return failed(&why, 1);
            }
        }
    }
    ExitCode::SUCCESS
}
