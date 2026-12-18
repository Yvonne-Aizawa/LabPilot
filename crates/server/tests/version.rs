use std::process::Command;

#[test]
fn version_reports_package_name_and_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_labpilot-server"))
        .arg("--version")
        .output()
        .expect("labpilot-server moet kunnen starten");

    assert!(output.status.success());
    let expected = format!("{} {}\n", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION"));
    assert_eq!(output.stdout, expected.as_bytes());
}

#[test]
fn unknown_argument_exits_before_server_configuration() {
    let output = Command::new(env!("CARGO_BIN_EXE_labpilot-server"))
        .arg("--versoin")
        .env("LABPILOT_PORT", "invalid")
        .output()
        .expect("labpilot-server moet kunnen starten");

    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}
