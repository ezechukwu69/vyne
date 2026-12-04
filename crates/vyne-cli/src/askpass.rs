//! `vyne askpass PROMPT`: what Git (`GIT_ASKPASS`) and ssh (`SSH_ASKPASS`) run to get a
//! password or a passphrase, when Vyne itself runs them (it gives them the program, and
//! `VYNE_ASKPASS=1` so that the prompt they pass as the one argument is not taken for a
//! file). It asks the running editor, which shows a prompt of dots, and prints the answer
//! and a newline on standard output, which is the only place it goes: never a file, an
//! argument, a log or the environment. It exits with failure if the question is cancelled
//! or cannot be put. It never starts a server: with none running there is no one to ask.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use vyne_protocol::{Attach, Capabilities, Client, Request, ServerMessage};

use crate::Failure;

/// How often the answer is looked for.
const POLL: Duration = Duration::from_millis(200);
/// How long a person has to answer.
const PATIENCE: Duration = Duration::from_secs(600);

/// Overwrites a secret before it is dropped.
fn scrub(secret: String) {
    let mut bytes = secret.into_bytes();
    bytes.iter_mut().for_each(|byte| *byte = 0);
    std::hint::black_box(&bytes);
}

fn answered(client: &mut Client, request: Request) -> Result<String, String> {
    client.send(request).map_err(|error| error.to_string())?;
    loop {
        match client.receive(Duration::from_secs(10)) {
            Ok(ServerMessage::Message { text }) => return Ok(text),
            Ok(ServerMessage::Error { text, .. }) => return Err(text),
            Ok(ServerMessage::Closed { .. }) => return Err("the server closed".to_owned()),
            Err(error) => return Err(error.to_string()),
            Ok(_) => {}
        }
    }
}

/// Puts the question and waits for the answer, which is written to `out` and nowhere else.
pub fn askpass(socket: &Path, prompt: &str, out: &mut impl Write) -> Result<(), Failure> {
    // `connect` refuses a socket outside a directory only this user can enter.
    let stream = vyne_server::connect(socket)
        .map_err(|error| format!("no editor to ask at {}: {error}", socket.display()))?;
    let mut client = Client::greet(stream, Attach::Control, Capabilities::default())
        .map_err(|error| error.to_string())?;
    let said = answered(
        &mut client,
        Request::Askpass {
            prompt: prompt.to_owned(),
            ticket: 0,
        },
    )?;
    let ticket: u64 = said
        .strip_prefix("ticket ")
        .and_then(|number| number.parse().ok())
        .ok_or_else(|| "the editor did not take the question".to_owned())?;
    let started = Instant::now();
    loop {
        if started.elapsed() > PATIENCE {
            return Err("nobody answered".to_owned().into());
        }
        let text = answered(
            &mut client,
            Request::Askpass {
                prompt: String::new(),
                ticket,
            },
        )
        .map_err(|why| match why.as_str() {
            "cancelled" => "the question was cancelled".to_owned(),
            _ => why,
        })?;
        if text == "pending" {
            std::thread::sleep(POLL);
            continue;
        }
        let Some(secret) = text.strip_prefix("answer ") else {
            scrub(text);
            return Err("the editor gave an answer that was not understood"
                .to_owned()
                .into());
        };
        let mut line = String::with_capacity(secret.len() + 1);
        line.push_str(secret);
        line.push('\n');
        scrub(text);
        let written = out.write_all(line.as_bytes()).and_then(|()| out.flush());
        scrub(line);
        return written.map_err(|error| error.to_string().into());
    }
}
