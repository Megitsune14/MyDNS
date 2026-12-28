use std::{path::PathBuf, sync::Arc};

use mongodb::bson::{DateTime, Document, doc, oid::ObjectId};
use mydns::{
    config::{Config, DatabaseConfig},
    db::{self, Storage},
    model::{
        BlockResponse, BlocklistFormat, BlocklistSourcePatch, ClientCount, DeviceActivity,
        DevicePatch, DomainCount, HourlyStats, LogBatch, LogFilter, LogOrder, LogSort, LogTotals,
        NewBlocklistSource, NewQueryLog, NewRule, PatternType, QueryAction, QueryLog, RulePatch,
        RuleType, SettingsPatch, SortDirection, SyncSchedule, SyncStatus, TimelinePoint, Timestamp,
    },
    password,
};
use tempfile::TempDir;

mod support;
use support::store;

const UNKNOWN_ID: &str = "0123456789abcdef01234567";

struct Database {
    storage: Arc<dyn Storage>,
    config: DatabaseConfig,
    _dir: Option<TempDir>,
}

fn unique_name() -> String {
    format!("mydns_test_{}", ObjectId::new().to_hex())
}

fn required(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("set {name}, or run `pnpm rust:test:db`"))
}

fn config(vars: &[(&str, &str)]) -> DatabaseConfig {
    Config::from_lookup(|name| {
        vars.iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value.into())
    })
    .unwrap()
    .database
}

async fn open(config: DatabaseConfig, dir: Option<TempDir>) -> Database {
    Database {
        storage: db::connect(&config).await.unwrap(),
        config,
        _dir: dir,
    }
}

async fn sqlite() -> Database {
    let dir = tempfile::tempdir().unwrap();
    let path: PathBuf = dir.path().join("mydns.db");
    open(DatabaseConfig::Sqlite { path }, Some(dir)).await
}

async fn postgres() -> Database {
    let server = required("TEST_DATABASE_URL");
    let name = unique_name();
    let admin = sqlx::PgPool::connect(&server).await.unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
        .execute(&admin)
        .await
        .unwrap();
    let mut url = url::Url::parse(&server).unwrap();
    url.set_path(&name);
    let vars = [("DB_BACKEND", "postgres"), ("DATABASE_URL", url.as_str())];
    open(config(&vars), None).await
}

fn mongodb_uri() -> String {
    let mut uri = url::Url::parse(&required("TEST_MONGODB_URI")).unwrap();
    uri.set_path(&unique_name());
    uri.into()
}

async fn mongodb() -> Database {
    let uri = mongodb_uri();
    let vars = [("DB_BACKEND", "mongodb"), ("MONGODB_URI", uri.as_str())];
    open(config(&vars), None).await
}

fn log(age_ms: i64, client: &str, domain: &str, action: QueryAction) -> NewQueryLog {
    NewQueryLog {
        timestamp: Timestamp::now().minus_millis(age_ms),
        client_ip: client.into(),
        domain: domain.into(),
        qtype: 1,
        action,
        block_reason: (action == QueryAction::Blocked).then(|| "blocklist".into()),
        response_time_ms: 3,
        upstream: (action == QueryAction::Allowed).then(|| "1.1.1.1".into()),
    }
}

fn rule(kind: RuleType, pattern: &str, priority: i64) -> NewRule {
    NewRule {
        kind,
        pattern: pattern.into(),
        pattern_type: PatternType::Exact,
        comment: Some("why".into()),
        enabled: true,
        priority,
    }
}

async fn seeding_is_idempotent(db: Database) {
    for password in ["first", "second"] {
        db::seed(&*db.storage, "admin", password).await.unwrap();
    }

    let settings = db.storage.settings().await.unwrap();
    assert_eq!(settings.upstreams, ["1.1.1.1", "8.8.8.8"]);
    assert_eq!(settings.block_response, BlockResponse::NullIp);
    assert_eq!(settings.cache_max_entries, 10_000);
    assert_eq!(settings.log_retention_days, 7);
    assert_eq!(settings.rate_limit_per_ip, 100);

    let sources = db.storage.blocklist_sources().await.unwrap();
    let names: Vec<_> = sources.iter().map(|source| source.name.as_str()).collect();
    assert_eq!(names, ["OISD Big", "Steven Black Unified"]);
    assert_eq!(sources[0].last_sync_status, SyncStatus::Pending);
    assert_eq!(sources[0].last_sync_at, None);

    let admin = db.storage.user("admin").await.unwrap().unwrap();
    let valid = password::verify("first".into(), admin.password_hash).await;
    assert!(valid.unwrap());
}

async fn data_survives_a_reconnection(db: Database) {
    let created = db
        .storage
        .create_rule(rule(RuleType::Deny, "ads.example", 0))
        .await
        .unwrap();
    db.storage.close().await;

    let reopened = db::connect(&db.config).await.unwrap();
    assert_eq!(reopened.rules(None).await.unwrap(), [created]);
}

async fn settings_patches_only_change_given_fields(db: Database) {
    let before = db.storage.settings().await.unwrap();
    let after = db
        .storage
        .update_settings(SettingsPatch {
            upstreams: Some(vec!["9.9.9.9".into()]),
            block_response: Some(BlockResponse::Nxdomain),
            log_blocked_only: Some(true),
            rate_limit_per_ip: Some(50),
            ..SettingsPatch::default()
        })
        .await
        .unwrap();

    assert_eq!(after.upstreams, ["9.9.9.9"]);
    assert_eq!(after.block_response, BlockResponse::Nxdomain);
    assert!(after.log_blocked_only);
    assert_eq!(after.rate_limit_per_ip, 50);
    assert_eq!(after.cache_max_entries, before.cache_max_entries);
    assert!(after.updated_at >= before.updated_at);
    assert_eq!(db.storage.settings().await.unwrap(), after);
}

async fn users_can_change_password(db: Database) {
    assert_eq!(db.storage.user("root").await.unwrap(), None);
    let created = db.storage.create_user("root", "hash-1").await.unwrap();
    db.storage
        .update_user_password("root", "hash-2")
        .await
        .unwrap();

    let user = db.storage.user("root").await.unwrap().unwrap();
    assert_eq!(user.id, created.id);
    assert_eq!(user.created_at, created.created_at);
    assert_eq!(user.password_hash, "hash-2");
}

async fn blocklist_sources_crud(db: Database) {
    let created = db
        .storage
        .create_blocklist_source(NewBlocklistSource {
            name: "Mine".into(),
            url: "https://lists.example/a.txt".into(),
            enabled: true,
            format: BlocklistFormat::Adblock,
            schedule: SyncSchedule::Weekly,
        })
        .await
        .unwrap();
    let synced_at = Timestamp::now();
    let patch = BlocklistSourcePatch {
        enabled: Some(false),
        last_sync_at: Some(synced_at),
        last_sync_status: Some(SyncStatus::Ok),
        entry_count: Some(42),
        ..BlocklistSourcePatch::default()
    };
    let updated = db
        .storage
        .update_blocklist_source(&created.id, patch.clone())
        .await
        .unwrap()
        .unwrap();

    assert_eq!(updated.name, "Mine");
    assert_eq!(updated.format, BlocklistFormat::Adblock);
    assert_eq!(updated.schedule, SyncSchedule::Weekly);
    assert!(!updated.enabled);
    assert_eq!(updated.last_sync_at, Some(synced_at));
    assert_eq!(updated.last_sync_status, SyncStatus::Ok);
    assert_eq!(updated.entry_count, 42);
    let found = db.storage.blocklist_source(&created.id).await.unwrap();
    assert_eq!(found, Some(updated));

    for id in [UNKNOWN_ID, "not-an-id"] {
        let missing = db.storage.update_blocklist_source(id, patch.clone()).await;
        assert_eq!(missing.unwrap(), None);
        assert!(!db.storage.delete_blocklist_source(id).await.unwrap());
    }
    assert!(
        db.storage
            .delete_blocklist_source(&created.id)
            .await
            .unwrap()
    );
    assert_eq!(db.storage.blocklist_sources().await.unwrap(), []);
}

async fn rules_crud_and_order(db: Database) {
    let low = db
        .storage
        .create_rule(rule(RuleType::Deny, "low.example", 0))
        .await
        .unwrap();
    let high = db
        .storage
        .create_rule(rule(RuleType::Allow, "high.example", 5))
        .await
        .unwrap();

    let all = db.storage.rules(None).await.unwrap();
    assert_eq!(all, [high.clone(), low.clone()]);
    let denied = db.storage.rules(Some(RuleType::Deny)).await.unwrap();
    assert_eq!(denied, std::slice::from_ref(&low));

    let updated = db
        .storage
        .update_rule(
            &low.id,
            RulePatch {
                comment: Some(None),
                pattern_type: Some(PatternType::Regex),
                enabled: Some(false),
                ..RulePatch::default()
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated.comment, None);
    assert_eq!(updated.pattern_type, PatternType::Regex);
    assert!(!updated.enabled);
    assert_eq!(updated.pattern, "low.example");
    assert_eq!(updated.created_at, low.created_at);

    let unchanged = db
        .storage
        .update_rule(&high.id, RulePatch::default())
        .await
        .unwrap();
    assert_eq!(unchanged, Some(high.clone()));
    let missing = db
        .storage
        .update_rule(UNKNOWN_ID, RulePatch::default())
        .await
        .unwrap();
    assert_eq!(missing, None);
    assert!(db.storage.delete_rule(&high.id).await.unwrap());
    assert!(!db.storage.delete_rule(&high.id).await.unwrap());
}

async fn logs_are_paginated_and_filtered(db: Database) {
    let logs = [
        log(5000, "10.0.0.1", "ads.example.com", QueryAction::Blocked),
        log(4000, "10.0.0.1", "www.example.com", QueryAction::Allowed),
        log(3000, "10.0.0.2", "www.example.com", QueryAction::Cached),
        log(2000, "10.0.0.2", "Mail.Example.org", QueryAction::Allowed),
        log(1000, "10.0.0.2", "other.test", QueryAction::Allowed),
    ];
    store(&*db.storage, &[], &[]).await;
    store(&*db.storage, &logs, &[]).await;

    let first = db
        .storage
        .query_logs(&LogFilter::default(), LogOrder::NEWEST_FIRST, 1, 2)
        .await
        .unwrap();
    assert_eq!(first.total, 5);
    let domains: Vec<_> = first.items.iter().map(|log| log.domain.as_str()).collect();
    assert_eq!(domains, ["other.test", "Mail.Example.org"]);
    let last = db
        .storage
        .query_logs(&LogFilter::default(), LogOrder::NEWEST_FIRST, 3, 2)
        .await
        .unwrap();
    assert_eq!(last.items.len(), 1);
    let oldest = &last.items[0];
    assert_eq!(oldest.timestamp, logs[0].timestamp);
    assert_eq!(oldest.block_reason.as_deref(), Some("blocklist"));
    assert_eq!(oldest.upstream, None);
    assert_eq!(oldest.client_mac, None);
    assert_eq!(oldest.device_id, None);

    let count = async |filter: LogFilter| {
        let page = db
            .storage
            .query_logs(&filter, LogOrder::NEWEST_FIRST, 1, 50)
            .await
            .unwrap();
        assert_eq!(page.items.len() as i64, page.total);
        page.total
    };
    let domain = |pattern: &str| LogFilter {
        domain: Some(pattern.into()),
        ..LogFilter::default()
    };
    assert_eq!(count(domain("example")).await, 4);
    assert_eq!(count(domain("^www\\.")).await, 2);
    let blocked = LogFilter {
        action: Some(QueryAction::Blocked),
        ..LogFilter::default()
    };
    assert_eq!(count(blocked).await, 1);
    let combined = LogFilter {
        action: Some(QueryAction::Allowed),
        client_ip: Some("10.0.0.2".into()),
        from: Some(logs[3].timestamp),
        to: Some(logs[3].timestamp),
        ..LogFilter::default()
    };
    assert_eq!(count(combined).await, 1);

    let exported = db
        .storage
        .export_query_logs(&LogFilter::default(), 3)
        .await
        .unwrap();
    assert_eq!(exported.len(), 3);
    assert_eq!(db.storage.delete_query_logs().await.unwrap(), 5);
    assert_eq!(count(LogFilter::default()).await, 0);
}

async fn logs_are_sorted(db: Database) {
    let slow = |response_time_ms, log| NewQueryLog {
        response_time_ms,
        ..log
    };
    let logs = [
        slow(9, log(4000, "10.0.0.1", "a.example", QueryAction::Allowed)),
        slow(1, log(3000, "10.0.0.1", "c.example", QueryAction::Allowed)),
        slow(1, log(2000, "10.0.0.1", "b.example", QueryAction::Allowed)),
        slow(5, log(1000, "10.0.0.1", "a.example", QueryAction::Allowed)),
    ];
    store(&*db.storage, &logs, &[]).await;
    let ages = async |sort, direction| -> Vec<i64> {
        let order = LogOrder { sort, direction };
        let filter = LogFilter::default();
        let page = db.storage.query_logs(&filter, order, 1, 10).await.unwrap();
        let age = |log: &QueryLog| {
            let index = logs.iter().position(|it| it.timestamp == log.timestamp);
            4 - index.unwrap() as i64
        };
        page.items.iter().map(age).collect()
    };
    use {LogSort::*, SortDirection::*};
    assert_eq!(ages(Timestamp, Desc).await, [1, 2, 3, 4]);
    assert_eq!(ages(Timestamp, Asc).await, [4, 3, 2, 1]);
    assert_eq!(ages(Domain, Asc).await, [1, 4, 2, 3]);
    assert_eq!(ages(Domain, Desc).await, [3, 2, 1, 4]);
    assert_eq!(ages(ResponseTime, Desc).await, [4, 1, 2, 3]);
    assert_eq!(ages(ResponseTime, Asc).await, [2, 3, 1, 4]);
}

async fn a_stored_batch_is_never_stored_twice(db: Database) {
    let logs: Vec<_> = (0..500)
        .map(|_| log(1000, "10.0.0.1", "same.example", QueryAction::Allowed))
        .collect();
    let batch = |journal, start, end, logs: &[NewQueryLog]| LogBatch {
        journal,
        start,
        end,
        logs: logs.to_vec(),
        devices: vec![DeviceActivity {
            ip: "10.0.0.1".into(),
            first_seen: logs[0].timestamp,
            last_seen: logs[0].timestamp,
            queries: logs.len() as i64,
            blocked: 0,
        }],
    };
    let store = async |batch| db.storage.store_logs(&batch).await.unwrap();
    let count = async || {
        let filter = LogFilter::default();
        let order = LogOrder::NEWEST_FIRST;
        let page = db.storage.query_logs(&filter, order, 1, 1).await.unwrap();
        page.total
    };
    assert_eq!(db.storage.log_position(-7).await.unwrap(), 0);

    assert_eq!(store(batch(-7, 0, 9000, &logs[..300])).await, 9000);
    assert_eq!(store(batch(-7, 0, 9000, &logs[..300])).await, 9000);
    // The first reply was lost, and more logs arrived before the retry.
    assert_eq!(store(batch(-7, 0, 15_000, &logs)).await, 9000);
    assert_eq!(count().await, 300);

    assert_eq!(store(batch(-7, 9000, 15_000, &logs[300..])).await, 15_000);
    assert_eq!(db.storage.log_position(-7).await.unwrap(), 15_000);
    assert_eq!(count().await, 500);
    assert_eq!(db.storage.devices().await.unwrap()[0].query_count, 500);

    assert_eq!(store(batch(8, 0, 15_000, &logs)).await, 15_000);
    assert_eq!(count().await, 1000);
}

async fn retention_removes_only_expired_logs(db: Database) {
    let day = Timestamp::DAY_MS;
    let mut logs = vec![
        log(day, "10.0.0.1", "kept.example", QueryAction::Allowed),
        log(6 * day, "10.0.0.1", "kept.example", QueryAction::Allowed),
    ];
    logs.extend(
        (0..6000).map(|_| log(8 * day, "10.0.0.1", "expired.example", QueryAction::Allowed)),
    );
    store(&*db.storage, &logs, &[]).await;

    let reusable = db.storage.reusable_space().await.unwrap();
    assert_eq!(db.storage.prune_query_logs(7).await.unwrap(), 6000);
    if matches!(db.config, DatabaseConfig::Sqlite { .. }) {
        assert!(db.storage.reusable_space().await.unwrap() > reusable + 100_000);
    }
    assert_eq!(db.storage.prune_query_logs(3).await.unwrap(), 1);
    assert_eq!(db.storage.prune_query_logs(3).await.unwrap(), 0);
}

async fn devices_accumulate_activity(db: Database) {
    let start = Timestamp::now().minus_millis(10_000);
    let later = Timestamp::now();
    let activity = |at, queries, blocked| DeviceActivity {
        ip: "10.0.0.7".into(),
        first_seen: at,
        last_seen: at,
        queries,
        blocked,
    };
    store(&*db.storage, &[], &[activity(start, 3, 0)]).await;
    store(&*db.storage, &[], &[activity(later, 2, 1)]).await;

    let devices = db.storage.devices().await.unwrap();
    assert_eq!(devices.len(), 1);
    let device = &devices[0];
    assert_eq!((device.query_count, device.blocked_count), (5, 1));
    assert_eq!((device.first_seen, device.last_seen), (start, later));
    assert_eq!(device.tags, Vec::<String>::new());
    assert_eq!(device.alias, None);

    let renamed = db
        .storage
        .update_device(
            &device.id,
            DevicePatch {
                alias: Some(Some("NAS".into())),
                tags: Some(vec!["lan".into(), "disk".into()]),
            },
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(renamed.alias.as_deref(), Some("NAS"));
    assert_eq!(renamed.tags, ["lan", "disk"]);
    assert_eq!(renamed.query_count, 5);

    store(&*db.storage, &[], &[activity(later, 1, 0)]).await;
    let device = db.storage.device(&device.id).await.unwrap().unwrap();
    assert_eq!(device.alias.as_deref(), Some("NAS"));
    assert_eq!(device.query_count, 6);
    assert_eq!(db.storage.device(UNKNOWN_ID).await.unwrap(), None);
}

async fn devices_are_rebuilt_from_logs(db: Database) {
    let logs = [
        log(3000, "10.0.0.1", "a.example", QueryAction::Blocked),
        log(1000, "10.0.0.1", "b.example", QueryAction::Allowed),
        log(2000, "10.0.0.2", "a.example", QueryAction::Allowed),
    ];
    store(&*db.storage, &logs, &[]).await;
    store(
        &*db.storage,
        &[],
        &[DeviceActivity {
            ip: "10.0.0.1".into(),
            first_seen: logs[1].timestamp,
            last_seen: logs[1].timestamp,
            queries: 9,
            blocked: 0,
        }],
    )
    .await;

    for _ in 0..2 {
        assert_eq!(db.storage.sync_devices_from_logs().await.unwrap(), 2);
    }
    let devices = db.storage.devices().await.unwrap();
    assert_eq!(devices.len(), 2);
    let first = &devices[0];
    assert_eq!(first.ip, "10.0.0.1");
    assert_eq!((first.query_count, first.blocked_count), (9, 1));
    assert_eq!(first.first_seen, logs[0].timestamp);
    assert_eq!(first.last_seen, logs[1].timestamp);
    assert_eq!((devices[1].query_count, devices[1].blocked_count), (1, 0));
}

async fn statistics_aggregate_logs(db: Database) {
    let empty = db
        .storage
        .log_totals(Timestamp::from_millis(0).onwards())
        .await;
    let zero = LogTotals {
        total: 0,
        blocked: 0,
        clients: 0,
    };
    assert_eq!(empty.unwrap(), zero);

    let hour = Timestamp::now().start_of_hour();
    let previous = hour.minus_millis(Timestamp::HOUR_MS);
    let at = |timestamp, client: &str, domain: &str, action| NewQueryLog {
        timestamp,
        ..log(0, client, domain, action)
    };
    let logs = [
        at(previous, "10.0.0.1", "ads.example", QueryAction::Blocked),
        at(previous, "10.0.0.1", "www.example", QueryAction::Allowed),
        at(hour, "10.0.0.1", "www.example", QueryAction::Cached),
        at(hour, "10.0.0.2", "www.example", QueryAction::Cached),
        at(
            previous.minus_millis(1),
            "10.0.0.9",
            "old.example",
            QueryAction::Blocked,
        ),
        at(
            previous.minus_millis(5 * Timestamp::HOUR_MS),
            "10.0.0.9",
            "older.example",
            QueryAction::Allowed,
        ),
    ];
    store(&*db.storage, &logs, &[]).await;

    let totals = db.storage.log_totals(previous.onwards()).await.unwrap();
    let expected = LogTotals {
        total: 4,
        blocked: 1,
        clients: 2,
    };
    assert_eq!(totals, expected);
    let point = |hours_ago, total, blocked| TimelinePoint {
        hour: hour.minus_millis(hours_ago * Timestamp::HOUR_MS),
        total,
        blocked,
    };
    let timeline = async |since: Timestamp| db.storage.timeline(since.onwards()).await.unwrap();
    assert_eq!(timeline(previous).await, [point(1, 2, 1), point(0, 2, 0)]);
    assert_eq!(
        timeline(previous.minus_millis(1)).await,
        [point(2, 1, 1), point(1, 2, 1), point(0, 2, 0)]
    );
    assert_eq!(timeline(previous.minus_millis(-1)).await, [point(0, 2, 0)]);
    assert_eq!(
        timeline(Timestamp::from_millis(0)).await,
        [
            point(6, 1, 0),
            point(2, 1, 1),
            point(1, 2, 1),
            point(0, 2, 0)
        ]
    );
    assert_eq!(timeline(hour.minus_millis(-1)).await, []);
    let ended = db.storage.timeline(previous.minus_millis(1)..hour).await;
    assert_eq!(ended.unwrap(), [point(2, 1, 1), point(1, 2, 1)]);
    let cut = db
        .storage
        .timeline(previous.minus_millis(1)..previous)
        .await;
    assert_eq!(cut.unwrap(), [point(2, 1, 1)]);
    let domain = |domain: &str, count| DomainCount {
        domain: domain.into(),
        count,
    };
    let top = db
        .storage
        .top_domains(previous.onwards(), None, 10)
        .await
        .unwrap();
    assert_eq!(top, [domain("www.example", 3), domain("ads.example", 1)]);
    let top = db
        .storage
        .top_domains(previous.onwards(), None, 1)
        .await
        .unwrap();
    assert_eq!(top, [domain("www.example", 3)]);
    let first_hour = db.storage.log_totals(previous..hour).await.unwrap();
    assert_eq!((first_hour.total, first_hour.clients), (2, 1));
    let clients = db.storage.top_clients(previous..hour, 10).await.unwrap();
    assert_eq!(clients.len(), 1);
    let top = db.storage.top_domains(previous..hour, None, 10).await;
    assert_eq!(top.unwrap().len(), 2);
    let blocked = db
        .storage
        .top_domains(previous.onwards(), Some(QueryAction::Blocked), 10)
        .await
        .unwrap();
    assert_eq!(blocked, [domain("ads.example", 1)]);
    let clients = db
        .storage
        .top_clients(previous.onwards(), 10)
        .await
        .unwrap();
    let client = |ip: &str, count| ClientCount {
        ip: ip.into(),
        count,
    };
    assert_eq!(clients, [client("10.0.0.1", 3), client("10.0.0.2", 1)]);
}

async fn hourly_stats_are_replaced(db: Database) {
    let hour = Timestamp::now().start_of_hour();
    for total in [1, 2] {
        db.storage
            .upsert_stats_hourly(&HourlyStats {
                hour,
                totals: LogTotals {
                    total,
                    blocked: 1,
                    clients: 1,
                },
                top_domains: vec![DomainCount {
                    domain: "a.example".into(),
                    count: total,
                }],
                top_blocked: vec![],
                top_clients: vec![],
            })
            .await
            .unwrap();
    }

    let stats = db.storage.stats_hourly(hour).await.unwrap();
    assert_eq!(stats.len(), 1);
    assert_eq!(stats[0].hour, hour);
    assert_eq!(stats[0].total_queries, 2);
    assert_eq!(stats[0].top_domains[0].count, 2);
}

macro_rules! contract {
    ($($test:ident),+ $(,)?) => {
        mod on_sqlite {
            $(#[tokio::test]
            async fn $test() {
                super::$test(super::sqlite().await).await;
            })+
        }

        mod on_postgres {
            $(#[tokio::test]
            #[ignore = "needs TEST_DATABASE_URL, run `pnpm rust:test:db`"]
            async fn $test() {
                super::$test(super::postgres().await).await;
            })+
        }

        mod on_mongodb {
            $(#[tokio::test]
            #[ignore = "needs TEST_MONGODB_URI, run `pnpm rust:test:db`"]
            async fn $test() {
                super::$test(super::mongodb().await).await;
            })+
        }
    };
}

contract!(
    seeding_is_idempotent,
    data_survives_a_reconnection,
    settings_patches_only_change_given_fields,
    users_can_change_password,
    blocklist_sources_crud,
    rules_crud_and_order,
    logs_are_paginated_and_filtered,
    logs_are_sorted,
    a_stored_batch_is_never_stored_twice,
    retention_removes_only_expired_logs,
    devices_accumulate_activity,
    devices_are_rebuilt_from_logs,
    statistics_aggregate_logs,
    hourly_stats_are_replaced,
);

#[tokio::test]
#[ignore = "needs TEST_MONGODB_URI, run `pnpm rust:test:db`"]
async fn documents_written_by_the_node_backend_are_readable() {
    let uri = mongodb_uri();
    let client = mongodb::Client::with_uri_str(&uri).await.unwrap();
    let node = client.default_database().unwrap();
    let now = DateTime::now();
    let insert = async |collection: &str, document: Document| {
        node.collection(collection)
            .insert_one(document)
            .await
            .unwrap();
    };
    insert(
        "settings",
        doc! {
            "_id": "global", "upstreams": ["1.1.1.1"], "blockResponse": "nxdomain",
            "cacheMaxEntries": 500, "cacheMinTtl": 60.0, "cacheMaxTtl": 86400,
            "logRetentionDays": 7, "logBlockedOnly": false, "rateLimitPerIp": 100,
            "updatedAt": now,
        },
    )
    .await;
    insert(
        "blocklist_sources",
        doc! {
            "name": "List", "url": "https://lists.example", "enabled": true, "format": "hosts",
            "schedule": "daily", "lastSyncAt": "2026-12-01T04:00:00.000Z",
            "lastSyncStatus": "ok", "entryCount": 12,
        },
    )
    .await;
    insert(
        "devices",
        doc! {
            "ip": "10.0.0.1", "mac": null, "hostname": null, "alias": "PC", "firstSeen": now,
            "lastSeen": now, "queryCount": 4, "tags": [],
        },
    )
    .await;
    let logs = node.collection::<Document>("query_logs");
    logs.create_index(
        mongodb::IndexModel::builder()
            .keys(doc! { "timestamp": 1 })
            .options(
                mongodb::options::IndexOptions::builder()
                    .expire_after(std::time::Duration::from_secs(86_400))
                    .build(),
            )
            .build(),
    )
    .await
    .unwrap();
    let replaced = mongodb::IndexModel::builder().keys(doc! { "timestamp": -1 });
    logs.create_index(replaced.build()).await.unwrap();

    let vars = [("DB_BACKEND", "mongodb"), ("MONGODB_URI", uri.as_str())];
    let storage = db::connect(&config(&vars)).await.unwrap();

    let settings = storage.settings().await.unwrap();
    assert_eq!(settings.cache_max_entries, 500);
    assert_eq!(settings.cache_min_ttl, 60);
    let sources = storage.blocklist_sources().await.unwrap();
    let synced_at = sources[0].last_sync_at.unwrap();
    assert_eq!(synced_at.to_string(), "2026-12-01T04:00:00.000Z");
    let devices = storage.devices().await.unwrap();
    assert_eq!(devices[0].alias.as_deref(), Some("PC"));
    assert_eq!(devices[0].blocked_count, 0);

    storage.prune_query_logs(30).await.unwrap();
    let names = logs.list_index_names().await.unwrap();
    assert_eq!(
        names.iter().filter(|name| *name == "timestamp_1").count(),
        1
    );
    assert!(names.contains(&"timestamp_-1__id_-1".to_owned()));
    assert!(!names.contains(&"timestamp_-1".to_owned()));
}

/// The server has no transactions, so a crash can come between two writes.
#[tokio::test]
#[ignore = "needs TEST_MONGODB_URI, run `pnpm rust:test:db`"]
async fn mongodb_does_not_repeat_logs_stored_without_their_position() {
    let db = mongodb().await;
    let DatabaseConfig::Mongodb { uri } = &db.config else {
        unreachable!()
    };
    let client = mongodb::Client::with_uri_str(uri.expose()).await.unwrap();
    let journals = client.default_database().unwrap();
    let journals = journals.collection::<Document>("log_journals");
    let mut batch = LogBatch {
        journal: 7,
        start: 0,
        end: 9000,
        logs: vec![log(1000, "10.0.0.1", "same.example", QueryAction::Allowed); 300],
        devices: Vec::new(),
    };
    db.storage.store_logs(&batch).await.unwrap();
    journals.delete_many(doc! {}).await.unwrap();

    batch.end = 12_000;
    batch.logs.resize(400, batch.logs[0].clone());
    assert_eq!(db.storage.store_logs(&batch).await.unwrap(), 12_000);
    let filter = LogFilter::default();
    let page = db.storage.query_logs(&filter, LogOrder::NEWEST_FIRST, 1, 1);
    assert_eq!(page.await.unwrap().total, 400);
}

/// The limits are lowered because reaching the real ones takes millions of logs.
#[tokio::test]
#[ignore = "needs TEST_MONGODB_URI, run `pnpm rust:test:db`"]
async fn mongodb_reads_more_logs_than_fit_in_its_memory_limits() {
    let db = mongodb().await;
    let DatabaseConfig::Mongodb { uri } = &db.config else {
        unreachable!()
    };
    let client = mongodb::Client::with_uri_str(uri.expose()).await.unwrap();
    let limit = async |bytes: i64| {
        let limits = doc! {
            "setParameter": 1,
            "internalQueryMaxBlockingSortMemoryUsageBytes": bytes,
            "internalDocumentSourceGroupMaxMemoryBytes": bytes,
        };
        client.database("admin").run_command(limits).await.unwrap();
    };
    let logs: Vec<_> = (0..2000)
        .map(|n| {
            let domain = format!("{n:04}.{}.example", "x".repeat(200));
            log(n * 10, "10.0.0.1", &domain, QueryAction::Allowed)
        })
        .collect();
    store(&*db.storage, &logs, &[]).await;

    limit(100 * 1024).await;
    let period = Timestamp::now().minus_millis(3_600_000)..Timestamp::now();
    let top = db.storage.top_domains(period, None, 10).await;
    let last_page = async |sort| {
        let direction = SortDirection::Desc;
        let order = LogOrder { sort, direction };
        let filter = LogFilter::default();
        db.storage.query_logs(&filter, order, 40, 50).await
    };
    let newest_first = last_page(LogSort::Timestamp).await;
    let by_domain = last_page(LogSort::Domain).await;
    limit(100 * 1024 * 1024).await;

    assert_eq!(top.unwrap().len(), 10);
    assert_eq!(newest_first.unwrap().items[49].domain, logs[1999].domain);
    assert_eq!(by_domain.unwrap().items[49].domain, logs[0].domain);
}
