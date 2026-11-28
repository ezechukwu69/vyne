//! The `vyne` command. It will start or attach to a server; for now it only
//! reports its version.

use std::process::ExitCode;

const USAGE: &str = "usage: vyne --version";

fn run(args: &[String]) -> Result<String, &'static str> {
    match args {
        [flag] if flag == "--version" => Ok(format!("vyne {}", env!("CARGO_PKG_VERSION"))),
        _ => Err(USAGE),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(usage) => {
            eprintln!("{usage}");
            ExitCode::from(2)
        }
    }
}
