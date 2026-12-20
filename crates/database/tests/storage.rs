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

#[tokio::test]
async fn role_upgrade_preserves_accounts_and_sessions() {
    let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
    db.execute(include_str!("../../../migrations/0002_local_auth.sql"))
        .await
        .unwrap();
    db.execute("INSERT INTO users VALUES (7,'a','hash-a',1),(9,'v','hash-v',0); INSERT INTO sessions VALUES (x'01',7,100),(x'02',9,101)").await.unwrap();
    db.execute(include_str!("../../../migrations/0003_user_roles.sql"))
        .await
        .unwrap();
    let rows: Vec<(i64,String,String,bool,String,i64)>=sqlx::query_as("SELECT id,password_hash,role,active,hex(token_hash),expires_at FROM users JOIN sessions ON users.id=user_id ORDER BY id").fetch_all(&mut db).await.unwrap();
    assert_eq!(
        rows,
        vec![
            (7, "hash-a".into(), "admin".into(), true, "01".into(), 100),
            (9, "hash-v".into(), "viewer".into(), true, "02".into(), 101)
        ]
    );
    assert!(db
        .execute("UPDATE users SET role='root' WHERE id=9")
        .await
        .is_err());
}

#[tokio::test]
async fn device_type_and_service_migrations_preserve_inventory() {
    use labpilot_database::DeviceType;
    let mut db = SqliteConnection::connect("sqlite::memory:").await.unwrap();
    for migration in [
        include_str!("../../../migrations/0006_inventory.sql"),
        include_str!("../../../migrations/0007_inventory_writes.sql"),
        include_str!("../../../migrations/0008_drop_inventory_create_receipts.sql"),
    ] {
        db.execute(migration).await.unwrap();
    }
    db.execute("INSERT INTO locations (id, name) VALUES (9, 'Lab')")
        .await
        .unwrap();
    db.execute(
        "INSERT INTO devices (id, location_id, name, hostname, ip, labels, notes, revision)
                VALUES (42, 9, 'NAS', 'nas.lab', '::1', 'backup', 'Rack 2', 7)",
    )
    .await
    .unwrap();
    db.execute(include_str!("../../../migrations/0009_device_type.sql"))
        .await
        .unwrap();
    db.execute(include_str!("../../../migrations/0010_device_services.sql"))
        .await
        .unwrap();
    for migration in [
        include_str!("../../../migrations/0011_service_revision.sql"),
        include_str!("../../../migrations/0012_service_installation_types.sql"),
        include_str!("../../../migrations/0013_location_subnets.sql"),
        include_str!("../../../migrations/0014_device_addresses.sql"),
    ] {
        db.execute(migration).await.unwrap();
    }
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM device_addresses")
        .fetch_one(&mut db)
        .await
        .unwrap();
    assert_eq!(count, 0);
    let kind: DeviceType = sqlx::query_scalar(
        "SELECT device_type FROM devices WHERE id=42 AND location_id=9 AND name='NAS'
         AND hostname='nas.lab' AND ip='::1' AND labels='backup' AND notes='Rack 2' AND revision=7",
    )
    .fetch_one(&mut db)
    .await
    .unwrap();
    assert_eq!(kind, DeviceType::Other);
}

#[tokio::test]
async fn device_types_round_trip_and_reject_unknown_values() {
    use labpilot_database::DeviceType;
    let pool = open("sqlite::memory:").await.unwrap();
    pool.execute("INSERT INTO locations (name) VALUES ('Lab')")
        .await
        .unwrap();
    for kind in [
        DeviceType::PhysicalServer,
        DeviceType::Vm,
        DeviceType::Lxc,
        DeviceType::DockerContainer,
        DeviceType::NetworkDevice,
        DeviceType::Other,
    ] {
        let id = sqlx::query("INSERT INTO devices (location_id,name,hostname,device_type) VALUES (1,'NAS','nas.lab',?)")
            .bind(kind).execute(&pool).await.unwrap().last_insert_rowid();
        let stored: DeviceType = sqlx::query_scalar("SELECT device_type FROM devices WHERE id=?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stored, kind);
    }
    let err = pool
        .execute("UPDATE devices SET device_type='unknown'")
        .await
        .unwrap_err();
    assert!(err.as_database_error().unwrap().is_check_violation());
}
