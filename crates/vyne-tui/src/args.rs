//! The command line of `vyne-tui`.

use std::path::PathBuf;

use crate::colour::Depth;

pub const USAGE: &str = "\
usage: vyne-tui [--socket PATH] [--session NUMBER] [--colours DEPTH]
                [--appearance light|dark] [--theme-background] [FILE]
       vyne-tui server [--socket PATH]
       vyne-tui --version | --help";

pub const HELP: &str = "\
Opens Vyne in this terminal on a server, starting one if none is running. C-x C-c
leaves; the server then quits, unless the init file sets keep-server-running.

server              Run the editor's server in this terminal.
--colours DEPTH     auto (the default), 24bit, 256, 16 or none. Detection goes by
                    COLORTERM and TERM, and NO_COLOR turns colours off.
--appearance NAME   light or dark: which of the theme's two looks to use. By default
                    COLORFGBG says, or else dark.
--theme-background  Paint the theme's background. By default the terminal's own
                    shows, with whatever transparency it has.

The socket is VYNE_SOCKET, or one in a directory of yours alone under
XDG_RUNTIME_DIR or the temporary directory.";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub socket: Option<PathBuf>,
    pub session: Option<u64>,
    pub file: Option<PathBuf>,
    /// None: whatever the environment says.
    pub colours: Option<Depth>,
    pub dark: Option<bool>,
    pub theme_background: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    Help,
    Version,
    Server { socket: Option<PathBuf> },
    Terminal(Options),
}

/// Reads the arguments, or returns `None` if they make no sense.
pub fn parse(args: &[String]) -> Option<Asked> {
    match args {
        [one] if one == "--help" => return Some(Asked::Help),
        [one] if one == "--version" => return Some(Asked::Version),
        [verb, rest @ ..] if verb == "server" => {
            let socket = match rest {
                [] => None,
                [flag, path] if flag == "--socket" => Some(PathBuf::from(path)),
                _ => return None,
            };
            return Some(Asked::Server { socket });
        }
        _ => {}
    }
    let mut options = Options::default();
    let mut args = args.iter();
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--socket" if options.socket.is_none() => {
                options.socket = Some(PathBuf::from(args.next()?));
            }
            "--session" if options.session.is_none() => {
                options.session = Some(args.next()?.parse().ok()?);
            }
            "--colours" if options.colours.is_none() => {
                options.colours = Depth::named(args.next()?)?;
            }
            "--appearance" if options.dark.is_none() => {
                options.dark = Some(match args.next()?.as_str() {
                    "dark" => true,
                    "light" => false,
                    _ => return None,
                });
            }
            "--theme-background" if !options.theme_background => options.theme_background = true,
            file if options.file.is_none() && !file.starts_with('-') => {
                options.file = Some(PathBuf::from(file));
            }
            _ => return None,
        }
    }
    Some(Asked::Terminal(options))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(args: &[&str]) -> Option<Asked> {
        let args: Vec<String> = args.iter().map(|&a| a.to_owned()).collect();
        parse(&args)
    }

    #[test]
    fn the_command_line_says_what_is_asked_for() {
        assert_eq!(read(&["--help"]), Some(Asked::Help));
        assert_eq!(
            read(&["server", "--socket", "s"]),
            Some(Asked::Server {
                socket: Some("s".into())
            })
        );
        assert_eq!(read(&[]), Some(Asked::Terminal(Options::default())));
        assert_eq!(
            read(&[
                "f",
                "--session",
                "3",
                "--colours",
                "256",
                "--appearance",
                "light",
                "--theme-background"
            ]),
            Some(Asked::Terminal(Options {
                session: Some(3),
                file: Some("f".into()),
                colours: Some(Depth::Palette256),
                dark: Some(false),
                theme_background: true,
                ..Options::default()
            }))
        );
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for args in [
            &["a", "b"][..],
            &["--frob"],
            &["--session", "x"],
            &["--colours", "lots"],
            &["--appearance", "dim"],
            &["server", "file"],
        ] {
            assert_eq!(read(args), None, "{args:?}");
        }
    }
}
