//! Running a formatter or linter: a program given its words, which no shell reads, the
//! text on its input, and a time and a size it may not pass.
//!
//! It leads a process group, which is ended with it, so that what it started does not
//! outlive it or hold its pipes open.

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, kill_process_group};
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

/// The most a tool may print on either output.
const MOST: usize = 8 * 1024 * 1024;
/// The longest a tool may be given.
const LONGEST: u64 = 300;

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn(
        "%run-tool",
        |argv: Vec<String>, directory: String, file: String, input: String, seconds: isize| {
            let seconds = u64::try_from(seconds).unwrap_or(0).clamp(1, LONGEST);
            let directory = Path::new(&directory);
            let argv = filled(argv, directory, &file);
            run(
                &argv,
                directory,
                input,
                Duration::from_secs(seconds),
                &crate::tasks::wanted,
            )
            .map_or_else(
                // Not an error, which would be written with quotes about it.
                |why| vec!["failed".to_owned(), String::new(), why],
                |(code, out, errors)| vec![code.to_string(), out, errors],
            )
        },
    );
    // What the lines a linter printed say: for each that fits, the line of the output
    // and the pattern's four groups.
    engine.register_fn("%lint-lines", |pattern: String, printed: String| {
        vyne_core::regexp_groups(&[pattern], &printed, 4)
    });
    engine.register_fn("%tool-found?", |program: String| found(&program));
}

/// Whether a program is there to be run, as the system would look for it.
fn found(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).is_file();
    }
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|at| at.join(program).is_file()))
}

/// The words with `{file}` and `{edition}` replaced: the file's path, and the Rust
/// edition of the nearest `Cargo.toml`, which `rustfmt` is not told when given input.
fn filled(argv: Vec<String>, directory: &Path, file: &str) -> Vec<String> {
    argv.into_iter()
        .map(|word| match word.as_str() {
            "{edition}" => edition(directory),
            _ => word.replace("{file}", file),
        })
        .collect()
}

fn edition(directory: &Path) -> String {
    // The first manifest that names one: a member's says `edition.workspace = true`.
    directory
        .ancestors()
        .filter_map(|at| std::fs::read_to_string(at.join("Cargo.toml")).ok())
        .find_map(|manifest| {
            manifest.lines().find_map(|line| {
                let value = line.trim().strip_prefix("edition")?.trim_start();
                let value = value.strip_prefix('=')?.trim();
                let value = value.strip_prefix('"')?.split('"').next()?;
                value
                    .chars()
                    .all(|c| c.is_ascii_digit())
                    .then(|| value.to_owned())
            })
        })
        .unwrap_or_else(|| "2021".to_owned())
}

fn end(child: &mut Child) {
    if let Some(group) = i32::try_from(child.id()).ok().and_then(Pid::from_raw) {
        let _ = kill_process_group(group, Signal::KILL);
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn drain(mut from: impl Read + Send + 'static) -> Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut said = Vec::new();
        let _ = (&mut from).take(MOST as u64 + 1).read_to_end(&mut said);
        let _ = send.send(said);
    });
    receive
}

/// The exit code, -1 for a signal, what was printed and what was complained of; or why
/// there is none: it cannot be run, takes too long, prints too much or is not wanted.
fn run(
    argv: &[String],
    directory: &Path,
    input: String,
    patience: Duration,
    wanted: &dyn Fn() -> bool,
) -> Result<(i32, String, String), String> {
    let (program, arguments) = argv.split_first().ok_or("no program is named")?;
    let mut child = Command::new(program)
        .args(arguments)
        .current_dir(directory)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(|error| format!("cannot run {program}: {error}"))?;
    let _listed = crate::monitor::list_tool(child.id(), argv);
    let (Some(mut stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        end(&mut child);
        return Err(format!("{program} has no pipes"));
    };
    // Written beside the reading, or each could wait on the other. A tool that does not
    // read it all is its own affair.
    thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let (out, errors) = (drain(stdout), drain(stderr));
    let until = Instant::now() + patience;
    let mut pause = Duration::from_micros(200);
    let late = || format!("{program} took longer than {} s", patience.as_secs());
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < until && wanted() => {}
            _ => {
                end(&mut child);
                return Err(late());
            }
        }
        thread::sleep(pause);
        pause = (pause * 2).min(Duration::from_millis(10));
    };
    // Something it started may still hold a pipe.
    let wait = |from: Receiver<Vec<u8>>| {
        from.recv_timeout(until.saturating_duration_since(Instant::now()))
    };
    let (out, errors) = (wait(out), wait(errors));
    end(&mut child);
    let (Ok(out), Ok(errors)) = (out, errors) else {
        return Err(late());
    };
    if out.len() > MOST {
        return Err(format!("{program} printed more than {MOST} bytes"));
    }
    let out =
        String::from_utf8(out).map_err(|_| format!("{program} printed what is not UTF-8 text"))?;
    let kept = errors.len().saturating_sub(16 * 1024);
    let errors = String::from_utf8_lossy(&errors[kept..]).into_owned();
    Ok((status.code().unwrap_or(-1), out, errors))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shell(script: &str, input: &str, seconds: u64) -> Result<(i32, String, String), String> {
        let argv = ["sh", "-c", script].map(str::to_owned);
        let patience = Duration::from_secs(seconds);
        run(&argv, Path::new("/"), input.to_owned(), patience, &|| true)
    }

    #[test]
    fn a_tool_reads_its_input_and_one_that_hangs_is_ended_with_what_it_started() {
        let found = shell("tr a-z A-Z; echo no >&2; exit 3", "abc", 10).unwrap();
        assert_eq!(found, (3, "ABC".to_owned(), "no\n".to_owned()));
        let started = Instant::now();
        assert!(shell("sleep 30", "", 1).is_err());
        // A child left holding the pipe does not keep the answer waiting past the time.
        assert!(shell("sleep 30 &", "", 1).is_err());
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
