use std::str::FromStr;

use serde::{Serialize, de::DeserializeOwned};
use sqlx::{
    SqlSafeStr,
    migrate::{Migration, MigrationType, Migrator},
};

use super::StorageError;

pub const INSERT_CHUNK: usize = 1000;
pub const PRUNE_CHUNK: i64 = 5000;

pub fn migrator(scripts: &[(i64, &'static str, &'static str)]) -> Migrator {
    Migrator::with_migrations(
        scripts
            .iter()
            .map(|&(version, name, sql)| {
                Migration::new(
                    version,
                    name.into(),
                    MigrationType::Simple,
                    sql.into_sql_str(),
                    false,
                )
            })
            .collect(),
    )
}

pub fn new_id() -> String {
    mongodb::bson::oid::ObjectId::new().to_hex()
}

pub fn to_json(value: &impl Serialize) -> Result<String, StorageError> {
    serde_json::to_string(value).map_err(StorageError::new)
}

pub fn from_json<T: DeserializeOwned>(value: &str) -> Result<T, StorageError> {
    serde_json::from_str(value).map_err(StorageError::new)
}

pub fn parse<T>(value: &str) -> Result<T, StorageError>
where
    T: FromStr<Err: std::error::Error + Send + Sync + 'static>,
{
    value.parse().map_err(StorageError::new)
}

macro_rules! impl_sql_storage {
    ($storage:ty, $db:ty, $row:ty, regex = $regex:literal, greatest = $greatest:literal, least = $least:literal, reusable_space = $reusable_space:literal) => {
        const _: () = {
            use std::ops::Range;

            use async_trait::async_trait;
            use sqlx::{QueryBuilder, Row};

            use $crate::{
                db::{
                    Result, Storage, StorageError,
                    sql::{INSERT_CHUNK, PRUNE_CHUNK, from_json, new_id, parse, to_json},
                },
                model::*,
            };

            fn get<'r, T>(row: &'r $row, column: &str) -> Result<T>
            where
                T: sqlx::Decode<'r, $db> + sqlx::Type<$db>,
            {
                row.try_get(column).map_err(StorageError::new)
            }

            fn time(row: &$row, column: &str) -> Result<Timestamp> {
                get(row, column).map(Timestamp::from_millis)
            }

            fn settings(row: &$row) -> Result<Settings> {
                Ok(Settings {
                    id: Settings::ID,
                    upstreams: from_json(get(row, "upstreams")?)?,
                    block_response: parse(get(row, "block_response")?)?,
                    cache_max_entries: get(row, "cache_max_entries")?,
                    cache_min_ttl: get(row, "cache_min_ttl")?,
                    cache_max_ttl: get(row, "cache_max_ttl")?,
                    log_retention_days: get(row, "log_retention_days")?,
                    log_blocked_only: get(row, "log_blocked_only")?,
                    rate_limit_per_ip: get(row, "rate_limit_per_ip")?,
                    updated_at: time(row, "updated_at")?,
                })
            }

            fn user(row: &$row) -> Result<User> {
                Ok(User {
                    id: get(row, "id")?,
                    username: get(row, "username")?,
                    password_hash: get(row, "password_hash")?,
                    created_at: time(row, "created_at")?,
                })
            }

            fn source(row: &$row) -> Result<BlocklistSource> {
                Ok(BlocklistSource {
                    id: get(row, "id")?,
                    name: get(row, "name")?,
                    url: get(row, "url")?,
                    enabled: get(row, "enabled")?,
                    format: parse(get(row, "format")?)?,
                    last_sync_at: get::<Option<i64>>(row, "last_sync_at")?
                        .map(Timestamp::from_millis),
                    last_sync_status: parse(get(row, "last_sync_status")?)?,
                    entry_count: get(row, "entry_count")?,
                    schedule: parse(get(row, "schedule")?)?,
                })
            }

            fn rule(row: &$row) -> Result<Rule> {
                Ok(Rule {
                    id: get(row, "id")?,
                    kind: parse(get(row, "kind")?)?,
                    pattern: get(row, "pattern")?,
                    pattern_type: parse(get(row, "pattern_type")?)?,
                    comment: get(row, "comment")?,
                    enabled: get(row, "enabled")?,
                    priority: get(row, "priority")?,
                    created_at: time(row, "created_at")?,
                })
            }

            fn query_log(row: &$row) -> Result<QueryLog> {
                Ok(QueryLog {
                    id: get::<i64>(row, "id")?.to_string(),
                    timestamp: time(row, "time")?,
                    client_ip: get(row, "client_ip")?,
                    client_mac: get(row, "client_mac")?,
                    device_id: get(row, "device_id")?,
                    domain: get(row, "domain")?,
                    qtype: get(row, "qtype")?,
                    action: parse(get(row, "action")?)?,
                    block_reason: get(row, "block_reason")?,
                    response_time_ms: get(row, "response_time_ms")?,
                    upstream: get(row, "upstream")?,
                })
            }

            fn device(row: &$row) -> Result<Device> {
                Ok(Device {
                    id: get(row, "id")?,
                    ip: get(row, "ip")?,
                    mac: get(row, "mac")?,
                    hostname: get(row, "hostname")?,
                    alias: get(row, "alias")?,
                    first_seen: time(row, "first_seen")?,
                    last_seen: time(row, "last_seen")?,
                    query_count: get(row, "query_count")?,
                    blocked_count: get(row, "blocked_count")?,
                    tags: from_json(get(row, "tags")?)?,
                })
            }

            fn stats_hourly(row: &$row) -> Result<StatsHourly> {
                Ok(StatsHourly {
                    id: get(row, "id")?,
                    hour: time(row, "hour")?,
                    total_queries: get(row, "total_queries")?,
                    blocked_queries: get(row, "blocked_queries")?,
                    unique_clients: get(row, "unique_clients")?,
                    top_domains: from_json(get(row, "top_domains")?)?,
                    top_blocked: from_json(get(row, "top_blocked")?)?,
                    top_clients: from_json(get(row, "top_clients")?)?,
                })
            }

            fn push_filter(query: &mut QueryBuilder<$db>, filter: &LogFilter) {
                // Even WHERE TRUE prevents SQLite from using its COUNT(*) fast path.
                if filter == &LogFilter::default() {
                    return;
                }
                query.push(" WHERE TRUE");
                if let Some(action) = filter.action {
                    query.push(" AND action = ").push_bind(action.as_str());
                }
                if let Some(domain) = &filter.domain {
                    query
                        .push(concat!(" AND domain ", $regex, " "))
                        .push_bind(format!("(?i){domain}"));
                }
                if let Some(client_ip) = &filter.client_ip {
                    query.push(" AND client_ip = ").push_bind(client_ip.clone());
                }
                if let Some(from) = filter.from {
                    query.push(" AND time >= ").push_bind(from.as_millis());
                }
                if let Some(to) = filter.to {
                    query.push(" AND time <= ").push_bind(to.as_millis());
                }
            }

            /// With the same direction on both columns, SQLite reads the pages from its index.
            const fn order_by(order: LogOrder) -> &'static str {
                match (order.sort, order.direction) {
                    (LogSort::Timestamp, SortDirection::Desc) => "time DESC, id DESC",
                    (LogSort::Timestamp, SortDirection::Asc) => "time, id",
                    (LogSort::Domain, SortDirection::Desc) => "domain DESC, time DESC, id DESC",
                    (LogSort::Domain, SortDirection::Asc) => "domain, time DESC, id DESC",
                    (LogSort::ResponseTime, SortDirection::Desc) => {
                        "response_time_ms DESC, time DESC, id DESC"
                    }
                    (LogSort::ResponseTime, SortDirection::Asc) => {
                        "response_time_ms, time DESC, id DESC"
                    }
                }
            }

            impl $storage {
                async fn fetch_logs(
                    &self,
                    filter: &LogFilter,
                    order: LogOrder,
                    limit: i64,
                    offset: i64,
                ) -> Result<Vec<QueryLog>> {
                    let mut query = QueryBuilder::<$db>::new("SELECT * FROM query_logs");
                    push_filter(&mut query, filter);
                    query
                        .push(" ORDER BY ")
                        .push(order_by(order))
                        .push(" LIMIT ")
                        .push_bind(limit)
                        .push(" OFFSET ")
                        .push_bind(offset);
                    let rows = query
                        .build()
                        .fetch_all(&self.pool)
                        .await
                        .map_err(StorageError::new)?;
                    rows.iter().map(query_log).collect()
                }

                async fn execute(&self, mut query: QueryBuilder<$db>) -> Result<u64> {
                    let done = query
                        .build()
                        .persistent(false)
                        .execute(&self.pool)
                        .await
                        .map_err(StorageError::new)?;
                    Ok(done.rows_affected())
                }

                async fn delete_by_id(&self, sql: &'static str, id: &str) -> Result<bool> {
                    let done = sqlx::query(sql)
                        .bind(id)
                        .execute(&self.pool)
                        .await
                        .map_err(StorageError::new)?;
                    Ok(done.rows_affected() == 1)
                }

                async fn row_by_id(&self, sql: &'static str, id: &str) -> Result<Option<$row>> {
                    sqlx::query(sql)
                        .bind(id)
                        .fetch_optional(&self.pool)
                        .await
                        .map_err(StorageError::new)
                }

                async fn rows(&self, sql: &'static str) -> Result<Vec<$row>> {
                    sqlx::query(sql)
                        .fetch_all(&self.pool)
                        .await
                        .map_err(StorageError::new)
                }
            }

            #[async_trait]
            impl Storage for $storage {
                async fn ping(&self) -> Result<()> {
                    sqlx::query("SELECT 1")
                        .execute(&self.pool)
                        .await
                        .map_err(StorageError::new)?;
                    Ok(())
                }

                async fn close(&self) {
                    self.pool.close().await;
                }

                async fn settings(&self) -> Result<Settings> {
                    let select = "SELECT * FROM settings WHERE id = $1";
                    if let Some(row) = self.row_by_id(select, Settings::ID).await? {
                        return settings(&row);
                    }
                    let defaults = Settings::defaults(Timestamp::now());
                    sqlx::query(
                        "INSERT INTO settings (id, upstreams, block_response, cache_max_entries, \
                         cache_min_ttl, cache_max_ttl, log_retention_days, log_blocked_only, \
                         rate_limit_per_ip, updated_at) \
                         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
                         ON CONFLICT (id) DO NOTHING",
                    )
                    .bind(Settings::ID)
                    .bind(to_json(&defaults.upstreams)?)
                    .bind(defaults.block_response.as_str())
                    .bind(defaults.cache_max_entries)
                    .bind(defaults.cache_min_ttl)
                    .bind(defaults.cache_max_ttl)
                    .bind(defaults.log_retention_days)
                    .bind(defaults.log_blocked_only)
                    .bind(defaults.rate_limit_per_ip)
                    .bind(defaults.updated_at.as_millis())
                    .execute(&self.pool)
                    .await
                    .map_err(StorageError::new)?;
                    match self.row_by_id(select, Settings::ID).await? {
                        Some(row) => settings(&row),
                        None => Err(StorageError::new("settings row is missing")),
                    }
                }

                async fn update_settings(&self, patch: SettingsPatch) -> Result<Settings> {
                    self.settings().await?;
                    let mut query = QueryBuilder::<$db>::new("UPDATE settings SET updated_at = ");
                    query.push_bind(Timestamp::now().as_millis());
                    if let Some(upstreams) = &patch.upstreams {
                        query.push(", upstreams = ").push_bind(to_json(upstreams)?);
                    }
                    if let Some(response) = patch.block_response {
                        query.push(", block_response = ").push_bind(response.as_str());
                    }
                    if let Some(only) = patch.log_blocked_only {
                        query.push(", log_blocked_only = ").push_bind(only);
                    }
                    for (column, value) in [
                        ("cache_max_entries", patch.cache_max_entries),
                        ("cache_min_ttl", patch.cache_min_ttl),
                        ("cache_max_ttl", patch.cache_max_ttl),
                        ("log_retention_days", patch.log_retention_days),
                        ("rate_limit_per_ip", patch.rate_limit_per_ip),
                    ] {
                        if let Some(value) = value {
                            query.push(", ").push(column).push(" = ").push_bind(value);
                        }
                    }
                    query.push(" WHERE id = ").push_bind(Settings::ID);
                    self.execute(query).await?;
                    self.settings().await
                }

                async fn user(&self, username: &str) -> Result<Option<User>> {
                    self.row_by_id("SELECT * FROM users WHERE username = $1", username)
                        .await?
                        .as_ref()
                        .map(user)
                        .transpose()
                }

                async fn create_user(&self, username: &str, password_hash: &str) -> Result<User> {
                    let user = User {
                        id: new_id(),
                        username: username.into(),
                        password_hash: password_hash.into(),
                        created_at: Timestamp::now(),
                    };
                    sqlx::query(
                        "INSERT INTO users (id, username, password_hash, created_at) \
                         VALUES ($1, $2, $3, $4)",
                    )
                    .bind(&user.id)
                    .bind(username)
                    .bind(password_hash)
                    .bind(user.created_at.as_millis())
                    .execute(&self.pool)
                    .await
                    .map_err(StorageError::new)?;
                    Ok(user)
                }

                async fn update_user_password(
                    &self,
                    username: &str,
                    password_hash: &str,
                ) -> Result<()> {
                    sqlx::query("UPDATE users SET password_hash = $1 WHERE username = $2")
                        .bind(password_hash)
                        .bind(username)
                        .execute(&self.pool)
                        .await
                        .map_err(StorageError::new)?;
                    Ok(())
                }

                async fn blocklist_sources(&self) -> Result<Vec<BlocklistSource>> {
                    self.rows("SELECT * FROM blocklist_sources ORDER BY name, id")
                        .await?
                        .iter()
                        .map(source)
                        .collect()
                }

                async fn blocklist_source(&self, id: &str) -> Result<Option<BlocklistSource>> {
                    self.row_by_id("SELECT * FROM blocklist_sources WHERE id = $1", id)
                        .await?
                        .as_ref()
                        .map(source)
                        .transpose()
                }

                async fn create_blocklist_source(
                    &self,
                    new: NewBlocklistSource,
                ) -> Result<BlocklistSource> {
                    let source = BlocklistSource {
                        id: new_id(),
                        name: new.name,
                        url: new.url,
                        enabled: new.enabled,
                        format: new.format,
                        last_sync_at: None,
                        last_sync_status: SyncStatus::Pending,
                        entry_count: 0,
                        schedule: new.schedule,
                    };
                    sqlx::query(
                        "INSERT INTO blocklist_sources \
                         (id, name, url, enabled, format, schedule, last_sync_status, entry_count) \
                         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
                    )
                    .bind(&source.id)
                    .bind(&source.name)
                    .bind(&source.url)
                    .bind(source.enabled)
                    .bind(source.format.as_str())
                    .bind(source.schedule.as_str())
                    .bind(source.last_sync_status.as_str())
                    .bind(source.entry_count)
                    .execute(&self.pool)
                    .await
                    .map_err(StorageError::new)?;
                    Ok(source)
                }

                async fn update_blocklist_source(
                    &self,
                    id: &str,
                    patch: BlocklistSourcePatch,
                ) -> Result<Option<BlocklistSource>> {
                    let mut query =
                        QueryBuilder::<$db>::new("UPDATE blocklist_sources SET id = id");
                    for (column, value) in [
                        ("name", patch.name),
                        ("url", patch.url),
                        ("format", patch.format.map(|value| value.as_str().into())),
                        ("schedule", patch.schedule.map(|value| value.as_str().into())),
                        (
                            "last_sync_status",
                            patch.last_sync_status.map(|value| value.as_str().into()),
                        ),
                    ] {
                        if let Some(value) = value {
                            query.push(", ").push(column).push(" = ").push_bind(value);
                        }
                    }
                    if let Some(enabled) = patch.enabled {
                        query.push(", enabled = ").push_bind(enabled);
                    }
                    if let Some(at) = patch.last_sync_at {
                        query.push(", last_sync_at = ").push_bind(at.as_millis());
                    }
                    if let Some(count) = patch.entry_count {
                        query.push(", entry_count = ").push_bind(count);
                    }
                    query.push(" WHERE id = ").push_bind(id.to_owned());
                    self.execute(query).await?;
                    self.blocklist_source(id).await
                }

                async fn delete_blocklist_source(&self, id: &str) -> Result<bool> {
                    self.delete_by_id("DELETE FROM blocklist_sources WHERE id = $1", id)
                        .await
                }

                async fn rules(&self, kind: Option<RuleType>) -> Result<Vec<Rule>> {
                    let mut query = QueryBuilder::<$db>::new("SELECT * FROM rules");
                    if let Some(kind) = kind {
                        query.push(" WHERE kind = ").push_bind(kind.as_str());
                    }
                    query.push(" ORDER BY priority DESC, created_at DESC, id DESC");
                    let rows = query
                        .build()
                        .fetch_all(&self.pool)
                        .await
                        .map_err(StorageError::new)?;
                    rows.iter().map(rule).collect()
                }

                async fn create_rule(&self, new: NewRule) -> Result<Rule> {
                    let rule = Rule {
                        id: new_id(),
                        kind: new.kind,
                        pattern: new.pattern,
                        pattern_type: new.pattern_type,
                        comment: new.comment,
                        enabled: new.enabled,
                        priority: new.priority,
                        created_at: Timestamp::now(),
                    };
                    sqlx::query(
                        "INSERT INTO rules \
                         (id, kind, pattern, pattern_type, comment, enabled, priority, created_at) \
                         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
                    )
                    .bind(&rule.id)
                    .bind(rule.kind.as_str())
                    .bind(&rule.pattern)
                    .bind(rule.pattern_type.as_str())
                    .bind(&rule.comment)
                    .bind(rule.enabled)
                    .bind(rule.priority)
                    .bind(rule.created_at.as_millis())
                    .execute(&self.pool)
                    .await
                    .map_err(StorageError::new)?;
                    Ok(rule)
                }

                async fn update_rule(&self, id: &str, patch: RulePatch) -> Result<Option<Rule>> {
                    let mut query = QueryBuilder::<$db>::new("UPDATE rules SET id = id");
                    if let Some(kind) = patch.kind {
                        query.push(", kind = ").push_bind(kind.as_str());
                    }
                    if let Some(pattern) = patch.pattern {
                        query.push(", pattern = ").push_bind(pattern);
                    }
                    if let Some(pattern_type) = patch.pattern_type {
                        query.push(", pattern_type = ").push_bind(pattern_type.as_str());
                    }
                    if let Some(comment) = patch.comment {
                        query.push(", comment = ").push_bind(comment);
                    }
                    if let Some(enabled) = patch.enabled {
                        query.push(", enabled = ").push_bind(enabled);
                    }
                    if let Some(priority) = patch.priority {
                        query.push(", priority = ").push_bind(priority);
                    }
                    query.push(" WHERE id = ").push_bind(id.to_owned());
                    self.execute(query).await?;
                    self.row_by_id("SELECT * FROM rules WHERE id = $1", id)
                        .await?
                        .as_ref()
                        .map(rule)
                        .transpose()
                }

                async fn delete_rule(&self, id: &str) -> Result<bool> {
                    self.delete_by_id("DELETE FROM rules WHERE id = $1", id).await
                }

                async fn log_position(&self, journal: i64) -> Result<i64> {
                    let position =
                        sqlx::query_scalar("SELECT position FROM log_journals WHERE journal = $1")
                            .bind(journal)
                            .fetch_optional(&self.pool)
                            .await
                            .map_err(StorageError::new)?;
                    Ok(position.unwrap_or(0))
                }

                async fn store_logs(&self, batch: &LogBatch) -> Result<i64> {
                    let mut transaction = self.pool.begin().await.map_err(StorageError::new)?;
                    let moved = sqlx::query(
                        "INSERT INTO log_journals (journal, position) VALUES ($1, $2) \
                         ON CONFLICT (journal) DO UPDATE SET position = excluded.position \
                         WHERE log_journals.position <= $3",
                    )
                    .bind(batch.journal)
                    .bind(batch.end)
                    .bind(batch.start)
                    .execute(&mut *transaction)
                    .await
                    .map_err(StorageError::new)?;
                    if moved.rows_affected() == 0 {
                        drop(transaction);
                        return self.log_position(batch.journal).await;
                    }
                    for chunk in batch.logs.chunks(INSERT_CHUNK) {
                        let mut query = QueryBuilder::<$db>::new(
                            "INSERT INTO query_logs (time, client_ip, domain, qtype, action, \
                             block_reason, response_time_ms, upstream) ",
                        );
                        query.push_values(chunk, |mut row, log| {
                            row.push_bind(log.timestamp.as_millis())
                                .push_bind(log.client_ip.clone())
                                .push_bind(log.domain.clone())
                                .push_bind(i64::from(log.qtype))
                                .push_bind(log.action.as_str())
                                .push_bind(log.block_reason.clone())
                                .push_bind(log.response_time_ms)
                                .push_bind(log.upstream.clone());
                        });
                        query
                            .build()
                            .persistent(chunk.len() == INSERT_CHUNK)
                            .execute(&mut *transaction)
                            .await
                            .map_err(StorageError::new)?;
                    }
                    for seen in &batch.devices {
                        sqlx::query(
                            "INSERT INTO devices \
                             (id, ip, first_seen, last_seen, query_count, blocked_count, tags) \
                             VALUES ($1, $2, $3, $4, $5, $6, '[]') \
                             ON CONFLICT (ip) DO UPDATE SET \
                             last_seen = excluded.last_seen, \
                             query_count = devices.query_count + excluded.query_count, \
                             blocked_count = devices.blocked_count + excluded.blocked_count",
                        )
                        .bind(new_id())
                        .bind(&seen.ip)
                        .bind(seen.first_seen.as_millis())
                        .bind(seen.last_seen.as_millis())
                        .bind(seen.queries)
                        .bind(seen.blocked)
                        .execute(&mut *transaction)
                        .await
                        .map_err(StorageError::new)?;
                    }
                    transaction.commit().await.map_err(StorageError::new)?;
                    Ok(batch.end)
                }

                async fn query_logs(
                    &self,
                    filter: &LogFilter,
                    order: LogOrder,
                    page: i64,
                    limit: i64,
                ) -> Result<LogPage> {
                    let mut count = QueryBuilder::<$db>::new("SELECT COUNT(*) FROM query_logs");
                    push_filter(&mut count, filter);
                    let total = count
                        .build_query_scalar()
                        .fetch_one(&self.pool)
                        .await
                        .map_err(StorageError::new)?;
                    let offset = page.saturating_sub(1).saturating_mul(limit);
                    let items = self.fetch_logs(filter, order, limit, offset).await?;
                    Ok(LogPage { items, total })
                }

                async fn export_query_logs(
                    &self,
                    filter: &LogFilter,
                    limit: i64,
                ) -> Result<Vec<QueryLog>> {
                    self.fetch_logs(filter, LogOrder::NEWEST_FIRST, limit, 0)
                        .await
                }

                async fn reusable_space(&self) -> Result<i64> {
                    sqlx::query_scalar($reusable_space)
                        .fetch_one(&self.pool)
                        .await
                        .map_err(StorageError::new)
                }

                async fn delete_query_logs(&self) -> Result<u64> {
                    self.execute(QueryBuilder::new("DELETE FROM query_logs")).await
                }

                async fn prune_query_logs(&self, retention_days: i64) -> Result<u64> {
                    let age = retention_days.saturating_mul(Timestamp::DAY_MS);
                    let cutoff = Timestamp::now().minus_millis(age).as_millis();
                    let mut deleted = 0;
                    loop {
                        let done = sqlx::query(
                            "DELETE FROM query_logs WHERE id IN \
                             (SELECT id FROM query_logs WHERE time < $1 LIMIT $2)",
                        )
                        .bind(cutoff)
                        .bind(PRUNE_CHUNK)
                        .execute(&self.pool)
                        .await
                        .map_err(StorageError::new)?
                        .rows_affected();
                        deleted += done;
                        if done < PRUNE_CHUNK as u64 {
                            return Ok(deleted);
                        }
                    }
                }

                async fn sync_devices_from_logs(&self) -> Result<u64> {
                    // Two passes that each read only an index. A single one looks up
                    // every row in the table for its action. The `|| ''` keeps
                    // SQLite from choosing an index that needs the table again.
                    let rows = self
                        .rows(
                            "SELECT seen.client_ip, queries, first_seen, last_seen, \
                             COALESCE(blocked, 0) AS blocked \
                             FROM (SELECT client_ip, COUNT(*) AS queries, \
                             MIN(time) AS first_seen, MAX(time) AS last_seen \
                             FROM query_logs GROUP BY client_ip) AS seen \
                             LEFT JOIN (SELECT MIN(client_ip) AS client_ip, COUNT(*) AS blocked \
                             FROM query_logs WHERE action || '' = 'blocked' \
                             GROUP BY client_ip || '') AS refused \
                             ON refused.client_ip = seen.client_ip",
                        )
                        .await?;
                    let mut transaction = self.pool.begin().await.map_err(StorageError::new)?;
                    for row in &rows {
                        sqlx::query(concat!(
                            "INSERT INTO devices ",
                            "(id, ip, first_seen, last_seen, query_count, blocked_count, tags) ",
                            "VALUES ($1, $2, $3, $4, $5, $6, '[]') ",
                            "ON CONFLICT (ip) DO UPDATE SET ",
                            "first_seen = ", $least, "(devices.first_seen, excluded.first_seen), ",
                            "last_seen = ", $greatest, "(devices.last_seen, excluded.last_seen), ",
                            "query_count = ", $greatest,
                            "(devices.query_count, excluded.query_count), ",
                            "blocked_count = ", $greatest,
                            "(devices.blocked_count, excluded.blocked_count)",
                        ))
                        .bind(new_id())
                        .bind(get::<String>(row, "client_ip")?)
                        .bind(get::<i64>(row, "first_seen")?)
                        .bind(get::<i64>(row, "last_seen")?)
                        .bind(get::<i64>(row, "queries")?)
                        .bind(get::<i64>(row, "blocked")?)
                        .execute(&mut *transaction)
                        .await
                        .map_err(StorageError::new)?;
                    }
                    transaction.commit().await.map_err(StorageError::new)?;
                    Ok(rows.len() as u64)
                }

                async fn devices(&self) -> Result<Vec<Device>> {
                    self.rows("SELECT * FROM devices ORDER BY last_seen DESC, id DESC")
                        .await?
                        .iter()
                        .map(device)
                        .collect()
                }

                async fn device(&self, id: &str) -> Result<Option<Device>> {
                    self.row_by_id("SELECT * FROM devices WHERE id = $1", id)
                        .await?
                        .as_ref()
                        .map(device)
                        .transpose()
                }

                async fn update_device(
                    &self,
                    id: &str,
                    patch: DevicePatch,
                ) -> Result<Option<Device>> {
                    let mut query = QueryBuilder::<$db>::new("UPDATE devices SET id = id");
                    if let Some(alias) = patch.alias {
                        query.push(", alias = ").push_bind(alias);
                    }
                    if let Some(tags) = &patch.tags {
                        query.push(", tags = ").push_bind(to_json(tags)?);
                    }
                    query.push(" WHERE id = ").push_bind(id.to_owned());
                    self.execute(query).await?;
                    self.device(id).await
                }

                async fn log_totals(&self, period: Range<Timestamp>) -> Result<LogTotals> {
                    let row = sqlx::query(
                        "SELECT COUNT(*) AS total, \
                         COUNT(*) FILTER (WHERE action = 'blocked') AS blocked, \
                         COUNT(DISTINCT client_ip) AS clients \
                         FROM query_logs WHERE time >= $1 AND time < $2",
                    )
                    .bind(period.start.as_millis())
.bind(period.end.as_millis())
                    .fetch_one(&self.pool)
                    .await
                    .map_err(StorageError::new)?;
                    Ok(LogTotals {
                        total: get(&row, "total")?,
                        blocked: get(&row, "blocked")?,
                        clients: get(&row, "clients")?,
                    })
                }

                async fn timeline(&self, period: Range<Timestamp>) -> Result<Vec<TimelinePoint>> {
                    // Jumps from hour to hour and counts each one in the indexes.
                    // GROUP BY on the hour would sort every row of the period.
                    let rows = sqlx::query(concat!(
                        "WITH RECURSIVE hours (hour) AS (",
                        "SELECT MIN(time) / 3600000 * 3600000 FROM query_logs ",
                        "WHERE time >= $1 AND time < $2 ",
                        "UNION ALL ",
                        "SELECT (SELECT MIN(time) / 3600000 * 3600000 FROM query_logs ",
                        "WHERE time >= hour + 3600000 AND time < $2) FROM hours WHERE hour IS NOT NULL) ",
                        "SELECT hour, ",
                        "(SELECT COUNT(*) FROM query_logs WHERE time >= ", $greatest,
                        "(hour, $1) AND time < ", $least, "(hour + 3600000, $2)) AS total, ",
                        "(SELECT COUNT(*) FROM query_logs WHERE action = 'blocked' AND time >= ",
                        $greatest, "(hour, $1) AND time < ", $least, "(hour + 3600000, $2)) AS blocked ",
                        "FROM hours WHERE hour IS NOT NULL ORDER BY hour",
                    ))
                    .bind(period.start.as_millis())
                    .bind(period.end.as_millis())
                    .fetch_all(&self.pool)
                    .await
                    .map_err(StorageError::new)?;
                    rows.iter()
                        .map(|row| {
                            Ok(TimelinePoint {
                                hour: time(row, "hour")?,
                                total: get(row, "total")?,
                                blocked: get(row, "blocked")?,
                            })
                        })
                        .collect()
                }

                async fn top_domains(
                    &self,
                    period: Range<Timestamp>,
                    action: Option<QueryAction>,
                    limit: i64,
                ) -> Result<Vec<DomainCount>> {
                    let mut query = QueryBuilder::<$db>::new(
                        "SELECT domain, COUNT(*) AS count FROM query_logs WHERE time >= ",
                    );
                    query
.push_bind(period.start.as_millis())
.push(" AND time < ")
.push_bind(period.end.as_millis());
                    if let Some(action) = action {
                        query.push(" AND action = ").push_bind(action.as_str());
                    }
                    query
                        .push(" GROUP BY domain ORDER BY 2 DESC, 1 LIMIT ")
                        .push_bind(limit);
                    let rows = query
                        .build()
                        .fetch_all(&self.pool)
                        .await
                        .map_err(StorageError::new)?;
                    rows.iter()
                        .map(|row| {
                            Ok(DomainCount {
                                domain: get(row, "domain")?,
                                count: get(row, "count")?,
                            })
                        })
                        .collect()
                }

                async fn top_clients(
                    &self,
                    period: Range<Timestamp>,
                    limit: i64,
                ) -> Result<Vec<ClientCount>> {
                    let rows = sqlx::query(
                        "SELECT client_ip, COUNT(*) AS count FROM query_logs WHERE time >= $1 AND time < $2 \
                         GROUP BY client_ip ORDER BY 2 DESC, 1 LIMIT $3",
                    )
                    .bind(period.start.as_millis())
.bind(period.end.as_millis())
                    .bind(limit)
                    .fetch_all(&self.pool)
                    .await
                    .map_err(StorageError::new)?;
                    rows.iter()
                        .map(|row| {
                            Ok(ClientCount {
                                ip: get(row, "client_ip")?,
                                count: get(row, "count")?,
                            })
                        })
                        .collect()
                }

                async fn upsert_stats_hourly(&self, stats: &HourlyStats) -> Result<()> {
                    sqlx::query(
                        "INSERT INTO stats_hourly (id, hour, total_queries, blocked_queries, \
                         unique_clients, top_domains, top_blocked, top_clients) \
                         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
                         ON CONFLICT (hour) DO UPDATE SET \
                         total_queries = excluded.total_queries, \
                         blocked_queries = excluded.blocked_queries, \
                         unique_clients = excluded.unique_clients, \
                         top_domains = excluded.top_domains, \
                         top_blocked = excluded.top_blocked, \
                         top_clients = excluded.top_clients",
                    )
                    .bind(new_id())
                    .bind(stats.hour.as_millis())
                    .bind(stats.totals.total)
                    .bind(stats.totals.blocked)
                    .bind(stats.totals.clients)
                    .bind(to_json(&stats.top_domains)?)
                    .bind(to_json(&stats.top_blocked)?)
                    .bind(to_json(&stats.top_clients)?)
                    .execute(&self.pool)
                    .await
                    .map_err(StorageError::new)?;
                    Ok(())
                }

                async fn stats_hourly(&self, since: Timestamp) -> Result<Vec<StatsHourly>> {
                    let rows =
                        sqlx::query("SELECT * FROM stats_hourly WHERE hour >= $1 ORDER BY hour")
                            .bind(since.as_millis())
                            .fetch_all(&self.pool)
                            .await
                            .map_err(StorageError::new)?;
                    rows.iter().map(stats_hourly).collect()
                }
            }
        };
    };
}

pub(super) use impl_sql_storage;
