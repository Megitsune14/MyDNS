use std::{ops::Range, str::FromStr, time::Duration};

use async_trait::async_trait;
use futures_util::TryStreamExt;
use mongodb::{
    Client, Collection, Database, IndexModel,
    bson::{Bson, DateTime, Document, doc, oid::ObjectId, to_bson},
    error::ErrorKind,
    options::{ClientOptions, IndexOptions, ReturnDocument},
};
use serde::de::DeserializeOwned;

use super::{Result, Storage, StorageError};
use crate::model::{
    BlocklistSource, BlocklistSourcePatch, ClientCount, Device, DeviceActivity, DevicePatch,
    DomainCount, HourlyStats, LogBatch, LogFilter, LogOrder, LogPage, LogSort, LogTotals,
    NewBlocklistSource, NewRule, QueryAction, QueryLog, Rule, RulePatch, RuleType, Settings,
    SettingsPatch, SortDirection, StatsHourly, SyncStatus, TimelinePoint, Timestamp, User,
};

const DEFAULT_DATABASE: &str = "test";
const MAX_POOL_SIZE: u32 = 8;
const TTL_INDEX: &str = "timestamp_1";
const REPLACED_INDEX: &str = "timestamp_-1";
const DUPLICATE_KEY: i32 = 11000;
const INDEX_NOT_FOUND: i32 = 27;

pub struct MongodbStorage {
    client: Client,
    db: Database,
}

impl MongodbStorage {
    pub async fn connect(uri: &str) -> Result<Self> {
        let mut options = ClientOptions::parse(uri).await.map_err(StorageError::new)?;
        options.max_pool_size.get_or_insert(MAX_POOL_SIZE);
        let client = Client::with_options(options).map_err(StorageError::new)?;
        let db = client
            .default_database()
            .unwrap_or_else(|| client.database(DEFAULT_DATABASE));
        let storage = Self { client, db };
        storage.create_indexes().await?;
        Ok(storage)
    }

    fn collection(&self, name: &str) -> Collection<Document> {
        self.db.collection(name)
    }

    async fn create_indexes(&self) -> Result<()> {
        let index = |keys| IndexModel::builder().keys(keys).build();
        let unique = |keys| {
            IndexModel::builder()
                .keys(keys)
                .options(IndexOptions::builder().unique(true).build())
                .build()
        };
        for (collection, indexes) in [
            (
                "query_logs",
                vec![
                    index(doc! { "timestamp": -1, "_id": -1 }),
                    index(doc! { "domain": 1, "timestamp": -1 }),
                    index(doc! { "clientIp": 1, "timestamp": -1 }),
                    index(doc! { "action": 1, "timestamp": -1 }),
                ],
            ),
            ("devices", vec![unique(doc! { "ip": 1 })]),
            ("stats_hourly", vec![unique(doc! { "hour": -1 })]),
            (
                "rules",
                vec![index(doc! { "enabled": 1 }), index(doc! { "type": 1 })],
            ),
        ] {
            self.collection(collection)
                .create_indexes(indexes)
                .await
                .map_err(StorageError::new)?;
        }
        let dropped = self
            .collection("query_logs")
            .drop_index(REPLACED_INDEX)
            .await;
        match dropped {
            Err(error) if !index_not_found(&error) => Err(StorageError::new(error)),
            _ => Ok(()),
        }
    }

    async fn ensure_ttl_index(&self, retention_days: i64) -> Result<()> {
        let logs = self.collection("query_logs");
        let expiry = Duration::from_secs(retention_days.unsigned_abs().saturating_mul(86_400));
        let indexes: Vec<IndexModel> = logs
            .list_indexes()
            .await
            .map_err(StorageError::new)?
            .try_collect()
            .await
            .map_err(StorageError::new)?;
        let existing = indexes
            .iter()
            .filter_map(|index| index.options.as_ref())
            .find(|options| options.name.as_deref() == Some(TTL_INDEX));
        if let Some(options) = existing {
            if options.expire_after == Some(expiry) {
                return Ok(());
            }
            logs.drop_index(TTL_INDEX)
                .await
                .map_err(StorageError::new)?;
        }
        let ttl = IndexModel::builder()
            .keys(doc! { "timestamp": 1 })
            .options(IndexOptions::builder().expire_after(expiry).build())
            .build();
        logs.create_index(ttl).await.map_err(StorageError::new)?;
        Ok(())
    }

    async fn find_by_id(&self, collection: &str, id: &str) -> Result<Option<Document>> {
        let Ok(id) = ObjectId::parse_str(id) else {
            return Ok(None);
        };
        self.collection(collection)
            .find_one(doc! { "_id": id })
            .await
            .map_err(StorageError::new)
    }

    async fn update_by_id(&self, collection: &str, id: &str, set: Document) -> Result<()> {
        let Ok(id) = ObjectId::parse_str(id) else {
            return Ok(());
        };
        if set.is_empty() {
            return Ok(());
        }
        self.collection(collection)
            .update_one(doc! { "_id": id }, doc! { "$set": set })
            .await
            .map_err(StorageError::new)?;
        Ok(())
    }

    async fn delete_by_id(&self, collection: &str, id: &str) -> Result<bool> {
        let Ok(id) = ObjectId::parse_str(id) else {
            return Ok(false);
        };
        let result = self
            .collection(collection)
            .delete_one(doc! { "_id": id })
            .await
            .map_err(StorageError::new)?;
        Ok(result.deleted_count == 1)
    }

    async fn list<T>(
        &self,
        collection: &str,
        filter: Document,
        sort: Document,
        map: fn(&Document) -> Result<T>,
    ) -> Result<Vec<T>> {
        let documents: Vec<Document> = self
            .collection(collection)
            .find(filter)
            .sort(sort)
            .await
            .map_err(StorageError::new)?
            .try_collect()
            .await
            .map_err(StorageError::new)?;
        documents.iter().map(map).collect()
    }

    async fn logs(
        &self,
        filter: Document,
        order: LogOrder,
        limit: i64,
        skip: u64,
    ) -> Result<Vec<QueryLog>> {
        let documents: Vec<Document> = self
            .collection("query_logs")
            .find(filter)
            .sort(log_sort(order))
            .skip(skip)
            .limit(limit)
            .allow_disk_use(true)
            .await
            .map_err(StorageError::new)?
            .try_collect()
            .await
            .map_err(StorageError::new)?;
        documents.iter().map(query_log).collect()
    }

    async fn aggregate(&self, pipeline: Vec<Document>) -> Result<Vec<Document>> {
        self.collection("query_logs")
            .aggregate(pipeline)
            .allow_disk_use(true)
            .await
            .map_err(StorageError::new)?
            .try_collect()
            .await
            .map_err(StorageError::new)
    }

    async fn top(&self, filter: Document, field: &str, limit: i64) -> Result<Vec<(String, i64)>> {
        self.aggregate(vec![
            doc! { "$match": filter },
            doc! { "$group": { "_id": field, "count": { "$sum": 1 } } },
            doc! { "$sort": { "count": -1, "_id": 1 } },
            doc! { "$limit": limit },
        ])
        .await?
        .iter()
        .map(|row| Ok((text(row, "_id")?, integer(row, "count")?)))
        .collect()
    }

    async fn record_devices(&self, activity: &[DeviceActivity]) -> Result<()> {
        let devices = self.collection("devices");
        for seen in activity {
            devices
                .update_one(
                    doc! { "ip": &seen.ip },
                    doc! {
                        "$set": { "lastSeen": date(seen.last_seen) },
                        "$setOnInsert": {
                            "mac": null,
                            "hostname": null,
                            "alias": null,
                            "firstSeen": date(seen.first_seen),
                            "tags": [],
                        },
                        "$inc": { "queryCount": seen.queries, "blockedCount": seen.blocked },
                    },
                )
                .upsert(true)
                .await
                .map_err(StorageError::new)?;
        }
        Ok(())
    }
}

/// Every log takes at least one byte of journal, so ids of two batches never
/// overlap. The first four bytes are the time, as in ids that MongoDB creates.
fn log_id(batch: &LogBatch, index: usize, timestamp: Timestamp) -> ObjectId {
    let mut id = [0; 12];
    id[..4].copy_from_slice(&((timestamp.as_millis() / 1000) as u32).to_be_bytes());
    id[4..8].copy_from_slice(&(batch.journal as u32).to_be_bytes());
    id[8..].copy_from_slice(&((batch.start + index as i64) as u32).to_be_bytes());
    ObjectId::from_bytes(id)
}

fn only_duplicates(error: &mongodb::error::Error) -> bool {
    let ErrorKind::InsertMany(failure) = &*error.kind else {
        return false;
    };
    failure.write_concern_error.is_none()
        && failure
            .write_errors
            .as_ref()
            .is_some_and(|errors| errors.iter().all(|error| error.code == DUPLICATE_KEY))
}

fn index_not_found(error: &mongodb::error::Error) -> bool {
    matches!(&*error.kind, ErrorKind::Command(command) if command.code == INDEX_NOT_FOUND)
}

fn missing(field: &str) -> StorageError {
    StorageError::new(format!("field {field} is missing or has the wrong type"))
}

fn text(document: &Document, field: &str) -> Result<String> {
    optional_text(document, field).ok_or_else(|| missing(field))
}

fn optional_text(document: &Document, field: &str) -> Option<String> {
    match document.get(field)? {
        Bson::String(value) => Some(value.clone()),
        Bson::ObjectId(id) => Some(id.to_hex()),
        _ => None,
    }
}

fn parsed<T>(document: &Document, field: &str) -> Result<T>
where
    T: FromStr<Err: std::error::Error + Send + Sync + 'static>,
{
    text(document, field)?.parse().map_err(StorageError::new)
}

fn boolean(document: &Document, field: &str) -> Result<bool> {
    document.get_bool(field).map_err(|_| missing(field))
}

fn integer(document: &Document, field: &str) -> Result<i64> {
    match document.get(field) {
        Some(Bson::Int32(value)) => Ok((*value).into()),
        Some(Bson::Int64(value)) => Ok(*value),
        Some(Bson::Double(value)) => Ok(*value as i64),
        _ => Err(missing(field)),
    }
}

fn optional_time(document: &Document, field: &str) -> Option<Timestamp> {
    match document.get(field)? {
        Bson::DateTime(value) => Some(Timestamp::from_millis(value.timestamp_millis())),
        Bson::String(value) => value.parse().ok(),
        _ => None,
    }
}

fn time(document: &Document, field: &str) -> Result<Timestamp> {
    optional_time(document, field).ok_or_else(|| missing(field))
}

fn list<T: DeserializeOwned>(document: &Document, field: &str) -> Result<Vec<T>> {
    match document.get(field) {
        Some(value) => mongodb::bson::from_bson(value.clone()).map_err(StorageError::new),
        None => Ok(Vec::new()),
    }
}

fn date(timestamp: Timestamp) -> DateTime {
    DateTime::from_millis(timestamp.as_millis())
}

fn settings(document: &Document) -> Result<Settings> {
    Ok(Settings {
        id: Settings::ID,
        upstreams: list(document, "upstreams")?,
        block_response: parsed(document, "blockResponse")?,
        cache_max_entries: integer(document, "cacheMaxEntries")?,
        cache_min_ttl: integer(document, "cacheMinTtl")?,
        cache_max_ttl: integer(document, "cacheMaxTtl")?,
        log_retention_days: integer(document, "logRetentionDays")?,
        log_blocked_only: boolean(document, "logBlockedOnly")?,
        rate_limit_per_ip: integer(document, "rateLimitPerIp")?,
        updated_at: time(document, "updatedAt")?,
    })
}

fn user(document: &Document) -> Result<User> {
    Ok(User {
        id: text(document, "_id")?,
        username: text(document, "username")?,
        password_hash: text(document, "passwordHash")?,
        created_at: time(document, "createdAt")?,
    })
}

fn source(document: &Document) -> Result<BlocklistSource> {
    Ok(BlocklistSource {
        id: text(document, "_id")?,
        name: text(document, "name")?,
        url: text(document, "url")?,
        enabled: boolean(document, "enabled")?,
        format: parsed(document, "format")?,
        last_sync_at: optional_time(document, "lastSyncAt"),
        last_sync_status: parsed(document, "lastSyncStatus")?,
        entry_count: integer(document, "entryCount")?,
        schedule: parsed(document, "schedule")?,
    })
}

fn rule(document: &Document) -> Result<Rule> {
    Ok(Rule {
        id: text(document, "_id")?,
        kind: parsed(document, "type")?,
        pattern: text(document, "pattern")?,
        pattern_type: parsed(document, "patternType")?,
        comment: optional_text(document, "comment"),
        enabled: boolean(document, "enabled")?,
        priority: integer(document, "priority")?,
        created_at: time(document, "createdAt")?,
    })
}

fn query_log(document: &Document) -> Result<QueryLog> {
    Ok(QueryLog {
        id: text(document, "_id")?,
        timestamp: time(document, "timestamp")?,
        client_ip: text(document, "clientIp")?,
        client_mac: optional_text(document, "clientMac"),
        device_id: optional_text(document, "deviceId"),
        domain: text(document, "domain")?,
        qtype: integer(document, "qtype")?,
        action: parsed(document, "action")?,
        block_reason: optional_text(document, "blockReason"),
        response_time_ms: integer(document, "responseTimeMs")?,
        upstream: optional_text(document, "upstream"),
    })
}

fn device(document: &Document) -> Result<Device> {
    Ok(Device {
        id: text(document, "_id")?,
        ip: text(document, "ip")?,
        mac: optional_text(document, "mac"),
        hostname: optional_text(document, "hostname"),
        alias: optional_text(document, "alias"),
        first_seen: time(document, "firstSeen")?,
        last_seen: time(document, "lastSeen")?,
        query_count: integer(document, "queryCount")?,
        blocked_count: integer(document, "blockedCount").unwrap_or(0),
        tags: list(document, "tags")?,
    })
}

fn stats_hourly(document: &Document) -> Result<StatsHourly> {
    Ok(StatsHourly {
        id: text(document, "_id")?,
        hour: time(document, "hour")?,
        total_queries: integer(document, "totalQueries")?,
        blocked_queries: integer(document, "blockedQueries")?,
        unique_clients: integer(document, "uniqueClients")?,
        top_domains: list(document, "topDomains")?,
        top_blocked: list(document, "topBlocked")?,
        top_clients: list(document, "topClients")?,
    })
}

fn log_filter(filter: &LogFilter) -> Document {
    let mut query = Document::new();
    if let Some(action) = filter.action {
        query.insert("action", action.as_str());
    }
    if let Some(domain) = &filter.domain {
        query.insert("domain", doc! { "$regex": domain, "$options": "i" });
    }
    if let Some(client_ip) = &filter.client_ip {
        query.insert("clientIp", client_ip);
    }
    let mut range = Document::new();
    if let Some(from) = filter.from {
        range.insert("$gte", date(from));
    }
    if let Some(to) = filter.to {
        range.insert("$lte", date(to));
    }
    if !range.is_empty() {
        query.insert("timestamp", range);
    }
    query
}

fn log_sort(order: LogOrder) -> Document {
    let direction = match order.direction {
        SortDirection::Asc => 1,
        SortDirection::Desc => -1,
    };
    match order.sort {
        LogSort::Timestamp => doc! { "timestamp": direction, "_id": direction },
        LogSort::Domain | LogSort::ResponseTime => {
            doc! { order.sort.as_str(): direction, "timestamp": -1, "_id": -1 }
        }
    }
}

fn period_filter(period: Range<Timestamp>) -> Document {
    doc! { "timestamp": { "$gte": date(period.start), "$lt": date(period.end) } }
}

fn count_blocked() -> Document {
    doc! { "$sum": { "$cond": [{ "$eq": ["$action", "blocked"] }, 1, 0] } }
}

#[async_trait]
impl Storage for MongodbStorage {
    async fn ping(&self) -> Result<()> {
        self.db
            .run_command(doc! { "ping": 1 })
            .await
            .map_err(StorageError::new)?;
        Ok(())
    }

    async fn close(&self) {
        self.client.clone().shutdown().await;
    }

    async fn settings(&self) -> Result<Settings> {
        let defaults = Settings::defaults(Timestamp::now());
        let document = self
            .collection("settings")
            .find_one_and_update(
                doc! { "_id": Settings::ID },
                doc! { "$setOnInsert": {
                    "upstreams": defaults.upstreams,
                    "blockResponse": defaults.block_response.as_str(),
                    "cacheMaxEntries": defaults.cache_max_entries,
                    "cacheMinTtl": defaults.cache_min_ttl,
                    "cacheMaxTtl": defaults.cache_max_ttl,
                    "logRetentionDays": defaults.log_retention_days,
                    "logBlockedOnly": defaults.log_blocked_only,
                    "rateLimitPerIp": defaults.rate_limit_per_ip,
                    "updatedAt": date(defaults.updated_at),
                } },
            )
            .upsert(true)
            .return_document(ReturnDocument::After)
            .await
            .map_err(StorageError::new)?;
        settings(&document.ok_or_else(|| missing("settings"))?)
    }

    async fn update_settings(&self, patch: SettingsPatch) -> Result<Settings> {
        self.settings().await?;
        let mut set = doc! { "updatedAt": date(Timestamp::now()) };
        if let Some(upstreams) = patch.upstreams {
            set.insert("upstreams", upstreams);
        }
        if let Some(response) = patch.block_response {
            set.insert("blockResponse", response.as_str());
        }
        if let Some(only) = patch.log_blocked_only {
            set.insert("logBlockedOnly", only);
        }
        for (field, value) in [
            ("cacheMaxEntries", patch.cache_max_entries),
            ("cacheMinTtl", patch.cache_min_ttl),
            ("cacheMaxTtl", patch.cache_max_ttl),
            ("logRetentionDays", patch.log_retention_days),
            ("rateLimitPerIp", patch.rate_limit_per_ip),
        ] {
            if let Some(value) = value {
                set.insert(field, value);
            }
        }
        self.collection("settings")
            .update_one(doc! { "_id": Settings::ID }, doc! { "$set": set })
            .await
            .map_err(StorageError::new)?;
        self.settings().await
    }

    async fn user(&self, username: &str) -> Result<Option<User>> {
        self.collection("users")
            .find_one(doc! { "username": username })
            .await
            .map_err(StorageError::new)?
            .as_ref()
            .map(user)
            .transpose()
    }

    async fn create_user(&self, username: &str, password_hash: &str) -> Result<User> {
        let id = ObjectId::new();
        let created_at = Timestamp::now();
        self.collection("users")
            .insert_one(doc! {
                "_id": id,
                "username": username,
                "passwordHash": password_hash,
                "createdAt": date(created_at),
            })
            .await
            .map_err(StorageError::new)?;
        Ok(User {
            id: id.to_hex(),
            username: username.into(),
            password_hash: password_hash.into(),
            created_at,
        })
    }

    async fn update_user_password(&self, username: &str, password_hash: &str) -> Result<()> {
        self.collection("users")
            .update_one(
                doc! { "username": username },
                doc! { "$set": { "passwordHash": password_hash } },
            )
            .await
            .map_err(StorageError::new)?;
        Ok(())
    }

    async fn blocklist_sources(&self) -> Result<Vec<BlocklistSource>> {
        let sort = doc! { "name": 1, "_id": 1 };
        self.list("blocklist_sources", doc! {}, sort, source).await
    }

    async fn blocklist_source(&self, id: &str) -> Result<Option<BlocklistSource>> {
        self.find_by_id("blocklist_sources", id)
            .await?
            .as_ref()
            .map(source)
            .transpose()
    }

    async fn create_blocklist_source(&self, new: NewBlocklistSource) -> Result<BlocklistSource> {
        let id = ObjectId::new();
        let document = doc! {
            "_id": id,
            "name": new.name,
            "url": new.url,
            "enabled": new.enabled,
            "format": new.format.as_str(),
            "schedule": new.schedule.as_str(),
            "lastSyncAt": null,
            "lastSyncStatus": SyncStatus::Pending.as_str(),
            "entryCount": 0,
        };
        self.collection("blocklist_sources")
            .insert_one(&document)
            .await
            .map_err(StorageError::new)?;
        source(&document)
    }

    async fn update_blocklist_source(
        &self,
        id: &str,
        patch: BlocklistSourcePatch,
    ) -> Result<Option<BlocklistSource>> {
        let mut set = Document::new();
        if let Some(name) = patch.name {
            set.insert("name", name);
        }
        if let Some(url) = patch.url {
            set.insert("url", url);
        }
        if let Some(enabled) = patch.enabled {
            set.insert("enabled", enabled);
        }
        if let Some(format) = patch.format {
            set.insert("format", format.as_str());
        }
        if let Some(schedule) = patch.schedule {
            set.insert("schedule", schedule.as_str());
        }
        if let Some(at) = patch.last_sync_at {
            set.insert("lastSyncAt", at.to_string());
        }
        if let Some(status) = patch.last_sync_status {
            set.insert("lastSyncStatus", status.as_str());
        }
        if let Some(count) = patch.entry_count {
            set.insert("entryCount", count);
        }
        self.update_by_id("blocklist_sources", id, set).await?;
        self.blocklist_source(id).await
    }

    async fn delete_blocklist_source(&self, id: &str) -> Result<bool> {
        self.delete_by_id("blocklist_sources", id).await
    }

    async fn rules(&self, kind: Option<RuleType>) -> Result<Vec<Rule>> {
        let filter = kind.map_or_else(Document::new, |kind| doc! { "type": kind.as_str() });
        let sort = doc! { "priority": -1, "createdAt": -1, "_id": -1 };
        self.list("rules", filter, sort, rule).await
    }

    async fn create_rule(&self, new: NewRule) -> Result<Rule> {
        let document = doc! {
            "_id": ObjectId::new(),
            "type": new.kind.as_str(),
            "pattern": new.pattern,
            "patternType": new.pattern_type.as_str(),
            "comment": new.comment,
            "enabled": new.enabled,
            "priority": new.priority,
            "createdAt": date(Timestamp::now()),
        };
        self.collection("rules")
            .insert_one(&document)
            .await
            .map_err(StorageError::new)?;
        rule(&document)
    }

    async fn update_rule(&self, id: &str, patch: RulePatch) -> Result<Option<Rule>> {
        let mut set = Document::new();
        if let Some(kind) = patch.kind {
            set.insert("type", kind.as_str());
        }
        if let Some(pattern) = patch.pattern {
            set.insert("pattern", pattern);
        }
        if let Some(pattern_type) = patch.pattern_type {
            set.insert("patternType", pattern_type.as_str());
        }
        if let Some(comment) = patch.comment {
            set.insert("comment", comment);
        }
        if let Some(enabled) = patch.enabled {
            set.insert("enabled", enabled);
        }
        if let Some(priority) = patch.priority {
            set.insert("priority", priority);
        }
        self.update_by_id("rules", id, set).await?;
        self.find_by_id("rules", id)
            .await?
            .as_ref()
            .map(rule)
            .transpose()
    }

    async fn delete_rule(&self, id: &str) -> Result<bool> {
        self.delete_by_id("rules", id).await
    }

    async fn log_position(&self, journal: i64) -> Result<i64> {
        let found = self
            .collection("log_journals")
            .find_one(doc! { "_id": journal })
            .await
            .map_err(StorageError::new)?;
        found.map_or(Ok(0), |journal| integer(&journal, "position"))
    }

    /// A standalone server has no transactions. Every log therefore gets an id
    /// made from its place in the journal, and the position is written last. A
    /// retry can count a device twice, but never adds a log twice.
    async fn store_logs(&self, batch: &LogBatch) -> Result<i64> {
        let stored = self.log_position(batch.journal).await?;
        if stored > batch.start {
            return Ok(stored);
        }
        let documents = batch.logs.iter().enumerate().map(|(index, log)| {
            doc! {
                "_id": log_id(batch, index, log.timestamp),
                "timestamp": date(log.timestamp),
                "clientIp": &log.client_ip,
                "clientMac": null,
                "deviceId": null,
                "domain": &log.domain,
                "qtype": i32::from(log.qtype),
                "action": log.action.as_str(),
                "blockReason": &log.block_reason,
                "responseTimeMs": log.response_time_ms,
                "upstream": &log.upstream,
            }
        });
        if !batch.logs.is_empty() {
            let inserted = self
                .collection("query_logs")
                .insert_many(documents)
                .ordered(false)
                .await;
            if let Err(error) = inserted
                && !only_duplicates(&error)
            {
                return Err(StorageError::new(error));
            }
        }
        self.record_devices(&batch.devices).await?;
        self.collection("log_journals")
            .update_one(
                doc! { "_id": batch.journal },
                doc! { "$set": { "position": batch.end } },
            )
            .upsert(true)
            .await
            .map_err(StorageError::new)?;
        Ok(batch.end)
    }

    async fn query_logs(
        &self,
        filter: &LogFilter,
        order: LogOrder,
        page: i64,
        limit: i64,
    ) -> Result<LogPage> {
        let filter = log_filter(filter);
        let total = self
            .collection("query_logs")
            .count_documents(filter.clone())
            .await
            .map_err(StorageError::new)?;
        let skip = page.saturating_sub(1).saturating_mul(limit);
        let items = self.logs(filter, order, limit, skip.unsigned_abs()).await?;
        Ok(LogPage {
            items,
            total: i64::try_from(total).map_err(StorageError::new)?,
        })
    }

    async fn export_query_logs(&self, filter: &LogFilter, limit: i64) -> Result<Vec<QueryLog>> {
        self.logs(log_filter(filter), LogOrder::NEWEST_FIRST, limit, 0)
            .await
    }

    async fn reusable_space(&self) -> Result<i64> {
        Ok(0)
    }

    async fn delete_query_logs(&self) -> Result<u64> {
        let result = self
            .collection("query_logs")
            .delete_many(doc! {})
            .await
            .map_err(StorageError::new)?;
        Ok(result.deleted_count)
    }

    async fn prune_query_logs(&self, retention_days: i64) -> Result<u64> {
        self.ensure_ttl_index(retention_days).await?;
        let age = retention_days.saturating_mul(Timestamp::DAY_MS);
        let cutoff = date(Timestamp::now().minus_millis(age));
        let result = self
            .collection("query_logs")
            .delete_many(doc! { "timestamp": { "$lt": cutoff } })
            .await
            .map_err(StorageError::new)?;
        Ok(result.deleted_count)
    }

    async fn sync_devices_from_logs(&self) -> Result<u64> {
        let rows = self
            .aggregate(vec![doc! { "$group": {
                "_id": "$clientIp",
                "queryCount": { "$sum": 1 },
                "blockedCount": count_blocked(),
                "firstSeen": { "$min": "$timestamp" },
                "lastSeen": { "$max": "$timestamp" },
            } }])
            .await?;
        let devices = self.collection("devices");
        for row in &rows {
            devices
                .update_one(
                    doc! { "ip": text(row, "_id")? },
                    doc! {
                        "$setOnInsert": {
                            "mac": null,
                            "hostname": null,
                            "alias": null,
                            "tags": [],
                        },
                        "$max": {
                            "lastSeen": row.get("lastSeen"),
                            "queryCount": row.get("queryCount"),
                            "blockedCount": row.get("blockedCount"),
                        },
                        "$min": { "firstSeen": row.get("firstSeen") },
                    },
                )
                .upsert(true)
                .await
                .map_err(StorageError::new)?;
        }
        Ok(rows.len() as u64)
    }

    async fn devices(&self) -> Result<Vec<Device>> {
        let sort = doc! { "lastSeen": -1, "_id": -1 };
        self.list("devices", doc! {}, sort, device).await
    }

    async fn device(&self, id: &str) -> Result<Option<Device>> {
        self.find_by_id("devices", id)
            .await?
            .as_ref()
            .map(device)
            .transpose()
    }

    async fn update_device(&self, id: &str, patch: DevicePatch) -> Result<Option<Device>> {
        let mut set = Document::new();
        if let Some(alias) = patch.alias {
            set.insert("alias", alias);
        }
        if let Some(tags) = patch.tags {
            set.insert("tags", tags);
        }
        self.update_by_id("devices", id, set).await?;
        self.device(id).await
    }

    async fn log_totals(&self, period: Range<Timestamp>) -> Result<LogTotals> {
        let rows = self
            .aggregate(vec![
                doc! { "$match": period_filter(period) },
                doc! { "$group": {
                    "_id": "$clientIp",
                    "total": { "$sum": 1 },
                    "blocked": count_blocked(),
                } },
                doc! { "$group": {
                    "_id": null,
                    "total": { "$sum": "$total" },
                    "blocked": { "$sum": "$blocked" },
                    "clients": { "$sum": 1 },
                } },
            ])
            .await?;
        let Some(row) = rows.first() else {
            return Ok(LogTotals {
                total: 0,
                blocked: 0,
                clients: 0,
            });
        };
        Ok(LogTotals {
            total: integer(row, "total")?,
            blocked: integer(row, "blocked")?,
            clients: integer(row, "clients")?,
        })
    }

    async fn timeline(&self, period: Range<Timestamp>) -> Result<Vec<TimelinePoint>> {
        let millis = doc! { "$toLong": "$timestamp" };
        self.aggregate(vec![
            doc! { "$match": period_filter(period) },
            doc! { "$group": {
                "_id": { "$subtract": [&millis, { "$mod": [&millis, Timestamp::HOUR_MS] }] },
                "total": { "$sum": 1 },
                "blocked": count_blocked(),
            } },
            doc! { "$sort": { "_id": 1 } },
        ])
        .await?
        .iter()
        .map(|row| {
            Ok(TimelinePoint {
                hour: Timestamp::from_millis(integer(row, "_id")?),
                total: integer(row, "total")?,
                blocked: integer(row, "blocked")?,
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
        let mut filter = period_filter(period);
        if let Some(action) = action {
            filter.insert("action", action.as_str());
        }
        let top = self.top(filter, "$domain", limit).await?;
        Ok(top
            .into_iter()
            .map(|(domain, count)| DomainCount { domain, count })
            .collect())
    }

    async fn top_clients(&self, period: Range<Timestamp>, limit: i64) -> Result<Vec<ClientCount>> {
        let top = self.top(period_filter(period), "$clientIp", limit).await?;
        Ok(top
            .into_iter()
            .map(|(ip, count)| ClientCount { ip, count })
            .collect())
    }

    async fn upsert_stats_hourly(&self, stats: &HourlyStats) -> Result<()> {
        let hour = date(stats.hour);
        self.collection("stats_hourly")
            .update_one(
                doc! { "hour": hour },
                doc! { "$set": {
                    "totalQueries": stats.totals.total,
                    "blockedQueries": stats.totals.blocked,
                    "uniqueClients": stats.totals.clients,
                    "topDomains": to_bson(&stats.top_domains).map_err(StorageError::new)?,
                    "topBlocked": to_bson(&stats.top_blocked).map_err(StorageError::new)?,
                    "topClients": to_bson(&stats.top_clients).map_err(StorageError::new)?,
                } },
            )
            .upsert(true)
            .await
            .map_err(StorageError::new)?;
        Ok(())
    }

    async fn stats_hourly(&self, since: Timestamp) -> Result<Vec<StatsHourly>> {
        let filter = doc! { "hour": { "$gte": date(since) } };
        self.list("stats_hourly", filter, doc! { "hour": 1 }, stats_hourly)
            .await
    }
}
