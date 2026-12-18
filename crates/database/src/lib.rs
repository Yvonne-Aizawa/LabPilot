use sqlx::{
    migrate::Migrator,
    sqlite::{SqliteConnectOptions, SqliteJournalMode},
    SqlitePool,
};

pub const DEFAULT_URL: &str = "sqlite://labpilot.db";

pub async fn open(url: &str) -> Result<SqlitePool, sqlx::Error> {
    open_with_migrations(url, &sqlx::migrate!("../../migrations")).await
}

async fn open_with_migrations(url: &str, migrations: &Migrator) -> Result<SqlitePool, sqlx::Error> {
    let options = url
        .parse::<SqliteConnectOptions>()?
        .create_if_missing(true)
        .journal_mode(SqliteJournalMode::Wal)
        .foreign_keys(true);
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
