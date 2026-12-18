use labpilot_database::open;
use sqlx::{sqlite::SqliteConnectOptions, Connection, Executor, SqliteConnection};

#[tokio::test]
async fn first_start_and_reopen_preserve_data_and_migration_history() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("labpilot.db");
    let url = format!("sqlite://{}", path.display());
    let pool = open(&url).await.unwrap();
    assert!(path.is_file());

    pool.execute("CREATE TABLE parent (id INTEGER PRIMARY KEY)")
        .await
        .unwrap();
    pool.execute("INSERT INTO parent VALUES (1)").await.unwrap();
    pool.execute("CREATE TABLE child (parent_id INTEGER REFERENCES parent(id))")
        .await
        .unwrap();
    let mut first = pool.acquire().await.unwrap();
    let mut second = pool.acquire().await.unwrap();
    for conn in [&mut first, &mut second] {
        let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&mut **conn)
            .await
            .unwrap();
        assert_eq!(mode, "wal");
        let err = conn
            .execute("INSERT INTO child VALUES (2)")
            .await
            .unwrap_err();
        assert!(err.as_database_error().unwrap().is_foreign_key_violation());
    }
    drop((first, second));

    // Een tweede uitvoering zou de registratie van dezelfde migratie blokkeren.
    pool.execute(
        "CREATE TRIGGER reject_repeat BEFORE INSERT ON _sqlx_migrations
                  BEGIN SELECT RAISE(ABORT, 'onverwachte migratie'); END",
    )
    .await
    .unwrap();
    pool.close().await;
    let pool = open(&url).await.unwrap();
    let id: i64 = sqlx::query_scalar("SELECT id FROM parent")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(id, 1);
    pool.close().await;
}

#[tokio::test]
async fn upgrade_from_unversioned_database_preserves_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.db");
    let mut old = SqliteConnection::connect_with(
        &SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true),
    )
    .await
    .unwrap();
    old.execute("CREATE TABLE sample (value TEXT); INSERT INTO sample VALUES ('bestaand')")
        .await
        .unwrap();
    old.close().await.unwrap();

    let pool = open(&format!("sqlite://{}", path.display())).await.unwrap();
    let value: String = sqlx::query_scalar("SELECT value FROM sample")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(value, "bestaand");
    let success: bool =
        sqlx::query_scalar("SELECT success FROM _sqlx_migrations WHERE version = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(success);
    pool.close().await;
}

#[tokio::test]
async fn read_write_mode_requires_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("missing.db");
    for query in ["mode=rw", "cache=private&%6dode=rw"] {
        let url = format!("sqlite://{}?{query}", path.display());
        assert!(open(&url).await.is_err());
        assert!(!path.try_exists().unwrap());
    }
}
