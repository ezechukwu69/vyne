//! What cargo's JSON messages say was built, for debugging a program it made.

use serde_json::Value;
use steel::steel_vm::engine::Engine;
use steel::steel_vm::register_fn::RegisterFn;

/// The launch given, with the `program` the build made added: the executable of the
/// last `compiler-artifact` message that names one. None if the output names none.
/// Build scripts are not what is debugged, nor are the libraries built on the way.
fn launch(output: &str, launch: &str) -> Option<String> {
    let executable = output
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
        .filter(|message| message["reason"] == "compiler-artifact")
        .filter(|message| {
            let kinds = message["target"]["kind"].as_array();
            !kinds.is_some_and(|kinds| kinds.iter().any(|kind| kind == "custom-build"))
        })
        .filter_map(|message| message["executable"].as_str().map(str::to_owned))
        .next_back()?;
    let mut launch: Value = serde_json::from_str(launch).ok()?;
    launch["program"] = executable.into();
    Some(launch.to_string())
}

pub(crate) fn register(engine: &mut Engine) {
    engine.register_fn("%cargo-launch", |output: String, started: String| {
        launch(&output, &started).unwrap_or_default()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_a_build_made_is_the_last_executable_it_names() {
        let output = [
            "   Compiling t v0.1.0 (/p)",
            r#"{"reason":"compiler-artifact","target":{"kind":["lib"]},"executable":null}"#,
            r#"{"reason":"compiler-artifact","target":{"kind":["custom-build"]},"executable":"/p/target/debug/build/t/build-script-build"}"#,
            r#"{"reason":"compiler-message","message":{"rendered":"warning"}}"#,
            r#"{"reason":"compiler-artifact","target":{"kind":["lib"]},"executable":"/p/target/debug/deps/t-1"}"#,
            r#"{"reason":"compiler-artifact","target":{"kind":["bin"]},"executable":"/p/target/debug/deps/t-2"}"#,
            r#"{"reason":"build-finished","success":true}"#,
            "    Finished `test` profile",
        ]
        .join("\n");
        let made = launch(&output, r#"{"args":["a"],"cwd":"/p"}"#).unwrap();
        let made: Value = serde_json::from_str(&made).unwrap();
        assert_eq!(made["program"], "/p/target/debug/deps/t-2");
        assert_eq!(made["args"][0], "a");
        assert_eq!(made["cwd"], "/p");
        // Nothing made is nothing to debug.
        assert_eq!(
            launch("Finished\n{\"reason\":\"build-finished\"}", "{}"),
            None
        );
        assert_eq!(launch(&output, "not JSON"), None);
    }
}
