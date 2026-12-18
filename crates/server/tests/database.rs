use std::{net::TcpListener, process::Command};

#[tokio::test]
async fn migration_failure_stops_startup_before_binding_http() {
    let dir = tempfile::tempdir().unwrap();
    let url = format!("sqlite://{}", dir.path().join("broken.db").display());
    let pool = labpilot_database::open(&url).await.unwrap();
    use sqlx::Executor;
    pool.execute(
        "DELETE FROM _sqlx_migrations;
                  CREATE TRIGGER reject_migration BEFORE INSERT ON _sqlx_migrations
                  BEGIN SELECT RAISE(ABORT, 'migration blocked by test'); END",
    )
    .await
    .unwrap();
    pool.close().await;

    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_labpilot-server"))
        .env("LABPILOT_DATABASE_URL", url)
        .env("LABPILOT_HOST", "127.0.0.1")
        .env(
            "LABPILOT_PORT",
            occupied.local_addr().unwrap().port().to_string(),
        )
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("migration blocked by test"), "{error}");
}
