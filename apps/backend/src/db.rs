//! Storage behind the [`Storage`] trait. Only this module knows which database
//! is in use.

mod mongodb;
mod postgres;
mod sql;
mod sqlite;

use std::{ops::Range, sync::Arc};

use async_trait::async_trait;

use crate::{
    config::DatabaseConfig,
    model::{
        BlocklistSource, BlocklistSourcePatch, ClientCount, Device, DevicePatch, DomainCount,
        HourlyStats, LogBatch, LogFilter, LogOrder, LogPage, LogTotals, NewBlocklistSource,
        NewRule, QueryAction, QueryLog, Rule, RulePatch, RuleType, Settings, SettingsPatch,
        StatsHourly, TimelinePoint, Timestamp, User,
    },
    password::{self, PasswordError},
};

pub type Result<T> = std::result::Result<T, StorageError>;

/// What every storage backend provides.
#[async_trait]
pub trait Storage: Send + Sync {
    /// Checks that the database answers.
    async fn ping(&self) -> Result<()>;

    /// Flushes and closes connections. Call once, at shutdown.
    async fn close(&self);

    async fn settings(&self) -> Result<Settings>;
    async fn update_settings(&self, patch: SettingsPatch) -> Result<Settings>;

    async fn user(&self, username: &str) -> Result<Option<User>>;
    async fn create_user(&self, username: &str, password_hash: &str) -> Result<User>;
    async fn update_user_password(&self, username: &str, password_hash: &str) -> Result<()>;

    async fn blocklist_sources(&self) -> Result<Vec<BlocklistSource>>;
    async fn blocklist_source(&self, id: &str) -> Result<Option<BlocklistSource>>;
    async fn create_blocklist_source(&self, source: NewBlocklistSource) -> Result<BlocklistSource>;
    async fn update_blocklist_source(
        &self,
        id: &str,
        patch: BlocklistSourcePatch,
    ) -> Result<Option<BlocklistSource>>;
    async fn delete_blocklist_source(&self, id: &str) -> Result<bool>;

    async fn rules(&self, kind: Option<RuleType>) -> Result<Vec<Rule>>;
    async fn create_rule(&self, rule: NewRule) -> Result<Rule>;
    async fn update_rule(&self, id: &str, patch: RulePatch) -> Result<Option<Rule>>;
    async fn delete_rule(&self, id: &str) -> Result<bool>;

    /// Position up to which a journal is stored, 0 when it is unknown.
    async fn log_position(&self, journal: i64) -> Result<i64>;
    /// Stores the logs, the device activity and the new position, and returns
    /// that position. When the journal is already stored past the start of the
    /// batch, it changes nothing and returns how far. After an error, whether
    /// the batch was stored is unknown, and trying again settles it.
    async fn store_logs(&self, batch: &LogBatch) -> Result<i64>;
    async fn query_logs(
        &self,
        filter: &LogFilter,
        order: LogOrder,
        page: i64,
        limit: i64,
    ) -> Result<LogPage>;
    async fn export_query_logs(&self, filter: &LogFilter, limit: i64) -> Result<Vec<QueryLog>>;
    async fn delete_query_logs(&self) -> Result<u64>;
    /// Bytes that new logs can fill before the database takes more of the disk
    /// that holds `DATA_DIR`. Deleted logs do not make an SQLite file smaller.
    async fn reusable_space(&self) -> Result<i64>;
    async fn prune_query_logs(&self, retention_days: i64) -> Result<u64>;

    async fn sync_devices_from_logs(&self) -> Result<u64>;
    async fn devices(&self) -> Result<Vec<Device>>;
    async fn device(&self, id: &str) -> Result<Option<Device>>;
    async fn update_device(&self, id: &str, patch: DevicePatch) -> Result<Option<Device>>;

    async fn log_totals(&self, period: Range<Timestamp>) -> Result<LogTotals>;
    async fn timeline(&self, period: Range<Timestamp>) -> Result<Vec<TimelinePoint>>;
    async fn top_domains(
        &self,
        period: Range<Timestamp>,
        action: Option<QueryAction>,
        limit: i64,
    ) -> Result<Vec<DomainCount>>;
    async fn top_clients(&self, period: Range<Timestamp>, limit: i64) -> Result<Vec<ClientCount>>;
    async fn upsert_stats_hourly(&self, stats: &HourlyStats) -> Result<()>;
    async fn stats_hourly(&self, since: Timestamp) -> Result<Vec<StatsHourly>>;
}

/// A storage failure. The driver error stays private, so callers cannot depend
/// on which database is in use.
#[derive(Debug, thiserror::Error)]
#[error("storage: {0}")]
pub struct StorageError(#[source] Box<dyn std::error::Error + Send + Sync>);

impl StorageError {
    pub fn new(source: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> Self {
        Self(source.into())
    }
}

/// Opens the configured backend, migrates it and checks that it answers.
pub async fn connect(config: &DatabaseConfig) -> Result<Arc<dyn Storage>> {
    let storage: Arc<dyn Storage> = match config {
        DatabaseConfig::Sqlite { path } => Arc::new(sqlite::SqliteStorage::open(path).await?),
        DatabaseConfig::Postgres { url } => {
            Arc::new(postgres::PostgresStorage::connect(url.expose()).await?)
        }
        DatabaseConfig::Mongodb { uri } => {
            Arc::new(mongodb::MongodbStorage::connect(uri.expose()).await?)
        }
    };
    storage.ping().await?;
    Ok(storage)
}

#[derive(Debug, thiserror::Error)]
pub enum SeedError {
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Password(#[from] PasswordError),
}

pub async fn seed(
    storage: &dyn Storage,
    admin_username: &str,
    admin_password: &str,
) -> std::result::Result<Settings, SeedError> {
    let settings = storage.settings().await?;
    if storage.blocklist_sources().await?.is_empty() {
        for source in NewBlocklistSource::defaults() {
            storage.create_blocklist_source(source).await?;
        }
    }
    if storage.user(admin_username).await?.is_none() {
        let hash = password::hash(admin_password.into()).await?;
        storage.create_user(admin_username, &hash).await?;
        tracing::info!(username = admin_username, "admin user created");
    }
    Ok(settings)
}
