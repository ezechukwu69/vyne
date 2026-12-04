//! The command line of `vyne-gui`.

use std::path::PathBuf;

pub const USAGE: &str = "\
usage: vyne [--socket PATH] [--session NUMBER] [FILE]
       vyne --list-fonts";

pub const HELP: &str = "\
Opens a window on a Vyne server, starting one if none is running. If a window
process is already running, it opens the window instead and this command leaves.
Command-Q or closing the last window leaves. The server then quits, unless the init
file sets keep-server-running; `vyne stop` stops a kept one.

--list-fonts  Print the fonts installed, as the font settings name them.

The socket is VYNE_SOCKET, or one in a directory of yours alone under
XDG_RUNTIME_DIR or the temporary directory.

Built with the `capture` feature, to check what is drawn without showing a window:
--capture PNG      Draw to this file, then leave
--keys KEYS        First press these keys, in GPUI's notation, or click at a place
                   in pixels: \"ctrl-x b click:200,480\", or drag from one
                   place to another: \"drag:450,300:300,300\", or wait for what the
                   server does in the background, in milliseconds: \"wait:1500\", or until some text shows: \"wait-for:Log+of\"
--size WxH         The window's size in pixels, 900x600 if not given
--appearance NAME  light or dark, whatever the system's is";

/// What to draw to a file instead of showing a window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Capture {
    pub path: PathBuf,
    pub keys: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub dark: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub socket: Option<PathBuf>,
    pub session: Option<u64>,
    pub file: Option<PathBuf>,
    pub capture: Option<Capture>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Asked {
    Help,
    Version,
    Fonts,
    Window(Options),
}

/// Reads the arguments, or returns `None` if they make no sense.
pub fn parse(args: &[String]) -> Option<Asked> {
    match args {
        [one] if one == "--help" => return Some(Asked::Help),
        [one] if one == "--version" => return Some(Asked::Version),
        [one] if one == "--list-fonts" => return Some(Asked::Fonts),
        _ => {}
    }
    let mut options = Options::default();
    let (mut path, mut keys, mut size, mut dark) = (None, None, None, None);
    let mut args = args.iter();
    while let Some(argument) = args.next() {
        match argument.as_str() {
            "--socket" if options.socket.is_none() => {
                options.socket = Some(PathBuf::from(args.next()?));
            }
            "--session" if options.session.is_none() => {
                options.session = Some(args.next()?.parse().ok()?);
            }
            "--capture" if path.is_none() => path = Some(PathBuf::from(args.next()?)),
            "--keys" if keys.is_none() => {
                let all = args.next()?.split_whitespace();
                keys = Some(all.map(str::to_owned).collect());
            }
            "--size" if size.is_none() => {
                let (width, height) = args.next()?.split_once('x')?;
                let side = |text: &str| text.parse().ok().filter(|n| (100..=8000).contains(n));
                size = Some((side(width)?, side(height)?));
            }
            "--appearance" if dark.is_none() => {
                dark = Some(match args.next()?.as_str() {
                    "dark" => true,
                    "light" => false,
                    _ => return None,
                });
            }
            file if options.file.is_none() && !file.starts_with('-') => {
                options.file = Some(PathBuf::from(file));
            }
            _ => return None,
        }
    }
    options.capture = match path {
        Some(path) => {
            let (width, height) = size.unwrap_or((900, 600));
            Some(Capture {
                path,
                keys: keys.unwrap_or_default(),
                width,
                height,
                dark,
            })
        }
        // These say how to draw to a file, so mean nothing without one.
        None if keys.is_some() || size.is_some() || dark.is_some() => return None,
        None => None,
    };
    Some(Asked::Window(options))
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
        assert_eq!(read(&["--version"]), Some(Asked::Version));
        assert_eq!(read(&[]), Some(Asked::Window(Options::default())));
        assert_eq!(
            read(&["f", "--session", "3", "--socket", "s"]),
            Some(Asked::Window(Options {
                socket: Some("s".into()),
                session: Some(3),
                file: Some("f".into()),
                capture: None,
            }))
        );
        let captured = Capture {
            path: "p.png".into(),
            keys: vec!["ctrl-x".into(), "b".into()],
            width: 400,
            height: 300,
            dark: Some(true),
        };
        assert_eq!(
            read(&[
                "--capture",
                "p.png",
                "--keys",
                "ctrl-x  b",
                "--size",
                "400x300",
                "--appearance",
                "dark"
            ]),
            Some(Asked::Window(Options {
                capture: Some(captured),
                ..Options::default()
            }))
        );
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for args in [
            &["a", "b"][..],
            &["--frob"],
            &["--session"],
            &["--session", "x"],
            &["--socket", "a", "--socket", "b"],
            &["--keys", "a"],
            &["--appearance", "dark"],
            &["--capture", "p", "--appearance", "dim"],
            &["--capture", "p", "--size", "10x10"],
            &["--capture", "p", "--size", "400"],
        ] {
            assert_eq!(read(args), None, "{args:?}");
        }
    }
}
