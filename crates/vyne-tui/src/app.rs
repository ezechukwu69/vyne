//! Runs the terminal client: connects, takes the terminal and drives the renderer.

use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc;

use vyne_client::connection::{Connection, capabilities};
use vyne_client::status::printable;
use vyne_client::{Event, Frontend, drive};
use vyne_protocol::{Attach, Request};

use crate::args::Options;
use crate::colour::{Depth, dark_background};
use crate::draw::{Options as Drawing, Screen};
use crate::input;
use crate::mouse::Shared;
use crate::terminal::Terminal;

/// Opens Vyne in this terminal on the server at `socket` and runs until it is left.
pub fn run(socket: &Path, options: Options) -> Result<(), String> {
    let file = options
        .file
        .map(|file| {
            let path = std::path::absolute(&file).map_err(|error| error.to_string())?;
            path.into_os_string()
                .into_string()
                .map_err(|_| format!("{} is not UTF-8", file.display()))
        })
        .transpose()?;
    // A server, if one is needed, is this program run again.
    let program =
        std::env::current_exe().map_err(|error| format!("cannot start a server: {error}"))?;
    let stream = vyne_server::connect_or_start(socket, &program)?;
    let attach = options.session.map_or(Attach::New, Attach::Session);
    let (send, events) = mpsc::channel();
    let from_server = send.clone();
    let mut connection = Connection::open(stream, attach, capabilities(), move |message| {
        from_server.send(Event::Server(message)).is_ok()
    })
    .map_err(|error| error.to_string())?;
    let session = connection.session();
    if let Some(path) = file {
        connection.send(Request::Open { path });
    } else if options.session.is_none() {
        // The setting start-screen says whether this does anything.
        connection.send(Request::Command {
            name: "start-screen-at-start".to_owned(),
        });
    }
    let env = |name: &str| std::env::var(name).ok();
    let depth = options.colours.unwrap_or_else(|| {
        Depth::detect(
            env("COLORTERM").as_deref(),
            env("TERM").as_deref(),
            env("NO_COLOR").is_some_and(|set| !set.is_empty()),
        )
    });
    let dark = options
        .dark
        .unwrap_or_else(|| dark_background(env("COLORFGBG").as_deref()));
    let terminal =
        Terminal::enter().map_err(|error| format!("cannot use the terminal: {error}"))?;
    let (columns, rows) = Terminal::size();
    let shared = Arc::new(Shared::new(columns, rows));
    input::spawn(send.clone(), shared.clone(), terminal.kitty())
        .map_err(|error| format!("cannot read the terminal: {error}"))?;
    let drawing = Drawing {
        dark,
        theme_background: options.theme_background,
        canvas: crate::canvas::Mode::detect(&|name| std::env::var(name).ok()),
    };
    let mut screen = Screen::new(io::stdout(), depth, drawing, shared, send);
    let mut frontend = Frontend::new(connection);
    let why = drive(&mut frontend, &mut screen, &events);
    // Before saying anything, which would be lost on the alternate screen.
    drop(terminal);
    if let Some(why) = why {
        println!("{}", printable(&why));
    }
    // Not said of a server that is stopping, whose sessions go with it.
    if frontend.resumable() {
        println!("session {session}; attach again with --session {session}");
    }
    Ok(())
}
