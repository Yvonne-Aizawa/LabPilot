pub mod credentials;

use sqlx::{
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqliteJournalMode},
    SqlitePool,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, sqlx::Type)]
#[sqlx(rename_all = "snake_case")]
pub enum DeviceType {
    PhysicalServer,
    Vm,
    Lxc,
    DockerContainer,
    NetworkDevice,
    #[default]
    Other,
}

pub const DEFAULT_URL: &str = "sqlite://labpilot.db";

pub async fn open(url: &str) -> Result<SqlitePool, sqlx::Error> {
    open_with_migrations(url, &sqlx::migrate!("../../migrations")).await
}

async fn open_with_migrations(url: &str, migrations: &Migrator) -> Result<SqlitePool, sqlx::Error> {
    let mut options = url
        .parse::<SqliteConnectOptions>()?
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true);
    let has_mode = url.split_once('?').is_some_and(|(_, query)| {
        form_urlencoded::parse(query.as_bytes()).any(|(key, _)| key == "mode")
    });
    if !has_mode {
        options = options.create_if_missing(true);
    }
    let pool = SqlitePool::connect_with(options).await?;
    migrations.run(&pool).await?;
    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Executor;
    use std::fs;

    #[tokio::test]
    async fn service_type_upgrade_preserves_registrations_and_id_sequence() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("services.db").display());
        let migrations = dir.path().join("migrations");
        fs::create_dir(&migrations).unwrap();
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
        for entry in fs::read_dir(source).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name().to_str().unwrap() < "0012" {
                fs::copy(entry.path(), migrations.join(entry.file_name())).unwrap();
            }
        }
        let previous = Migrator::new(migrations.as_path()).await.unwrap();
        let pool = open_with_migrations(&url, &previous).await.unwrap();
        pool.execute(
            "INSERT INTO locations (name) VALUES ('Lab');
             INSERT INTO devices (id, location_id, name, hostname) VALUES (9, 1, 'Host', 'host');
             INSERT INTO services (id, device_id, name, installation_type, description, revision)
             VALUES (42, 9, 'Monitor', 'other', 'Legacy', 7), (50, 9, 'Old', 'systemd', NULL, 1);
             DELETE FROM services WHERE id = 50;",
        )
        .await
        .unwrap();
        pool.close().await;

        let pool = open(&url).await.unwrap();
        pool.execute(
            "INSERT INTO subnets (location_id, name, cidr) VALUES (1, 'LAN', '10.0.0.0/8')",
        )
        .await
        .unwrap();
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM services INDEXED BY services_device_name
             WHERE id=42 AND device_id=9 AND name='Monitor' AND installation_type='other'
             AND description='Legacy' AND revision=7",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(count, 1);
        let insert =
            "INSERT INTO services (device_id, name, installation_type) VALUES (9, 'New', ?)";
        assert!(sqlx::query(insert)
            .bind("unknown")
            .execute(&pool)
            .await
            .is_err());
        assert_eq!(
            sqlx::query(insert)
                .bind("lxc")
                .execute(&pool)
                .await
                .unwrap()
                .last_insert_rowid(),
            51
        );
        pool.execute("DELETE FROM devices WHERE id=9")
            .await
            .unwrap();
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM services")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 0);
    }

    #[tokio::test]
    async fn inventory_upgrade_preserves_existing_jobs() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("jobs.db").display());
        let migrations = dir.path().join("migrations");
        fs::create_dir(&migrations).unwrap();
        for name in [
            "0001_baseline.sql",
            "0002_local_auth.sql",
            "0003_user_roles.sql",
            "0004_provider_credentials.sql",
            "0005_jobs.sql",
        ] {
            let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
            fs::copy(source.join(name), migrations.join(name)).unwrap();
        }
        let previous = Migrator::new(migrations.as_path()).await.unwrap();
        let pool = open_with_migrations(&url, &previous).await.unwrap();
        pool.execute("INSERT INTO users (username, password_hash) VALUES ('operator', 'fixture')")
            .await
            .unwrap();
        pool.execute("INSERT INTO jobs (requester_id, action) VALUES (1, 'check_health')")
            .await
            .unwrap();
        pool.close().await;

        let pool = open(&url).await.unwrap();
        let status: String = sqlx::query_scalar("SELECT status FROM jobs WHERE id=1")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(status, "queued");
        pool.execute("INSERT INTO locations (name, revision) VALUES ('Lab', 1)")
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn upgrade_applies_pending_schema_change_to_existing_rows() {
        let dir = tempfile::tempdir().unwrap();
        let url = format!("sqlite://{}", dir.path().join("upgrade.db").display());
        let migrations = dir.path().join("migrations");
        fs::create_dir(&migrations).unwrap();
        fs::write(
            migrations.join("0001_sample.sql"),
            "CREATE TABLE sample (id INTEGER PRIMARY KEY)",
        )
        .unwrap();
        let previous = Migrator::new(migrations.as_path()).await.unwrap();
        let pool = open_with_migrations(&url, &previous).await.unwrap();
        pool.execute("INSERT INTO sample VALUES (42)")
            .await
            .unwrap();
        pool.close().await;

        fs::write(
            migrations.join("0002_label.sql"),
            "ALTER TABLE sample ADD COLUMN label TEXT NOT NULL DEFAULT 'bestaand'",
        )
        .unwrap();
        let current = Migrator::new(migrations.as_path()).await.unwrap();
        let pool = open_with_migrations(&url, &current).await.unwrap();
        let row: (i64, String) = sqlx::query_as("SELECT id, label FROM sample")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(row, (42, "bestaand".to_owned()));
        pool.close().await;
    }
}
