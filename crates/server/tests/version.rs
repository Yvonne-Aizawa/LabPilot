use std::process::Command;

#[test]
fn version_reports_package_name_and_version() {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_labpilot-server"))
        .arg("--version")
        .current_dir(dir.path())
        .env_remove("LABPILOT_DATABASE_URL")
        .output()
        .expect("labpilot-server moet kunnen starten");

    assert!(output.status.success());
    assert_eq!(dir.path().read_dir().unwrap().count(), 0);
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

#[cfg(unix)]
#[test]
fn non_utf8_arguments_follow_command_specific_rules() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};

    let invalid = OsStr::from_bytes(&[0xff]);
    let run = |args: &[&OsStr]| {
        Command::new(env!("CARGO_BIN_EXE_labpilot-server"))
            .args(args)
            .env("LABPILOT_PORT", "invalid")
            .output()
            .unwrap()
    };

    let version = run(&[OsStr::new("--version"), invalid]);
    assert!(version.status.success());
    assert_eq!(
        version.stdout,
        format!("{} {}\n", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")).as_bytes()
    );

    let unknown = run(&[invalid]);
    assert!(unknown.status.success());
    assert!(unknown.stdout.is_empty() && unknown.stderr.is_empty());

    let admin = run(&[OsStr::new("init-admin"), invalid]);
    assert!(!admin.status.success());
    assert!(String::from_utf8_lossy(&admin.stderr).contains("Gebruikersnaam moet UTF-8 zijn"));
}
