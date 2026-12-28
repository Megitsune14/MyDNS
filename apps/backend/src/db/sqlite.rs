use std::{path::Path, time::Duration};

use sqlx::{
    Sqlite, SqlitePool,
    sqlite::{
        SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteRow, SqliteSynchronous,
    },
};

use super::{
    StorageError,
    sql::{impl_sql_storage, migrator},
};

const MAX_CONNECTIONS: u32 = 4;
const CACHE_SIZE_KIB: &str = "-2048";
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

pub struct SqliteStorage {
    pool: SqlitePool,
}

impl SqliteStorage {
    pub async fn open(path: &Path) -> Result<Self, StorageError> {
        let dir = path.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir).map_err(StorageError::new)?;
        let temporary_files = dir.display().to_string().replace('\'', "''");
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .busy_timeout(BUSY_TIMEOUT)
            .pragma("cache_size", CACHE_SIZE_KIB)
            .pragma("temp_store", "FILE")
            .pragma("temp_store_directory", format!("'{temporary_files}'"))
            .with_regexp();
        let pool = SqlitePoolOptions::new()
            .max_connections(MAX_CONNECTIONS)
            .connect_with(options)
            .await
            .map_err(StorageError::new)?;
        migrator(&[
            (
                1,
                "init",
                include_str!("../../migrations/sqlite/0001_init.sql"),
            ),
            (
                2,
                "log order",
                include_str!("../../migrations/sqlite/0002_log_order.sql"),
            ),
            (
                3,
                "log journals",
                include_str!("../../migrations/sqlite/0003_log_journals.sql"),
            ),
        ])
        .run(&pool)
        .await
        .map_err(StorageError::new)?;
        Ok(Self { pool })
    }
}

impl_sql_storage!(
    SqliteStorage,
    Sqlite,
    SqliteRow,
    regex = "REGEXP",
    greatest = "MAX",
    least = "MIN",
    reusable_space =
        "SELECT freelist_count * page_size FROM pragma_freelist_count, pragma_page_size"
);
