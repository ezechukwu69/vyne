use std::process::Command;

fn vyne(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_vyne"))
        .args(args)
        .output()
        .expect("failed to run the vyne binary")
}

#[test]
fn version_flag_prints_the_version() {
    let output = vyne(&["--version"]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("vyne {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn unknown_arguments_fail_with_usage() {
    let output = vyne(&["--nope"]);
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).starts_with("usage:"));
}
