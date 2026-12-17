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
