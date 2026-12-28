use std::{
    collections::BTreeSet, fs::OpenOptions, future::poll_fn, io::Write, net::IpAddr, ops::Range,
    path::PathBuf, sync::Arc, time::Duration,
};

use mydns::{
    config::DatabaseConfig,
    db::{self, Storage},
    dns::{QueryEvent, QuerySink},
    live::{LiveBus, LiveEvent},
    model::{LogFilter, LogOrder, NewQueryLog, QueryAction, Timestamp},
    workers::{Journal, Limits, QueryQueue, Recorder, roll_up},
};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tempfile::TempDir;
use tokio::{
    sync::oneshot,
    task::JoinHandle,
    time::{Instant, timeout},
};

mod support;
use support::store;

async fn storage() -> (TempDir, Arc<dyn Storage>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mydns.db");
    let storage = db::connect(&DatabaseConfig::Sqlite { path }).await.unwrap();
    (dir, storage)
}

fn event(client: &str, domain: &str, action: QueryAction) -> QueryEvent {
    QueryEvent {
        timestamp: Timestamp::now(),
        client: client.parse::<IpAddr>().unwrap(),
        domain: domain.into(),
        qtype: 28,
        action,
        block_reason: (action == QueryAction::Blocked).then_some("custom_rule"),
        response_time: Duration::from_micros(1600),
        upstream: (action == QueryAction::Allowed).then(|| "1.1.1.1".into()),
        logged: true,
    }
}

fn log(client: &str, domain: &str, action: QueryAction) -> NewQueryLog {
    NewQueryLog {
        timestamp: Timestamp::now(),
        client_ip: client.into(),
        domain: domain.into(),
        qtype: 1,
        action,
        block_reason: None,
        response_time_ms: 0,
        upstream: None,
    }
}

/// Small enough for tens of thousands of queries to fill it.
const LIMITS: Limits = Limits {
    segment: 64 << 10,
    total: 1 << 20,
    min_free: 0,
    patience: Duration::from_secs(30),
};

struct Running {
    queue: Arc<QueryQueue>,
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
}

impl Running {
    async fn start(dir: &TempDir, storage: &Arc<dyn Storage>) -> Self {
        Self::with_limits(dir, storage, Limits::default()).await
    }

    async fn with_limits(dir: &TempDir, storage: &Arc<dyn Storage>, limits: Limits) -> Self {
        let queue = Arc::new(QueryQueue::new(Arc::default()));
        let recorder = Recorder::new(
            storage.clone(),
            queue.clone(),
            Journal::open(journal_dir(dir), limits).unwrap(),
            Arc::default(),
        );
        let recorder = recorder.await.unwrap();
        let (stop, stopped) = oneshot::channel::<()>();
        let task = tokio::spawn(recorder.run(async {
            let _ = stopped.await;
        }));
        Self { queue, stop, task }
    }

    async fn record(&self, event: QueryEvent) {
        poll_fn(|context| self.queue.poll_record(&event, context)).await;
    }

    /// Sends queries whose domains are the given numbers.
    async fn send(&self, numbers: Range<u32>) {
        for number in numbers {
            let event = event("10.0.0.1", &format!("h{number}"), QueryAction::Allowed);
            self.record(event).await;
        }
    }

    async fn stop(self) {
        self.stop.send(()).unwrap();
        self.task.await.unwrap();
    }
}

fn journal_dir(dir: &TempDir) -> PathBuf {
    dir.path().join("query-logs")
}

fn journal_files(dir: &TempDir) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(journal_dir(dir)).unwrap();
    let mut files: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
    files.sort();
    files
}

fn journal_size(dir: &TempDir) -> u64 {
    let size = |path| std::fs::metadata(path).map_or(0, |file| file.len());
    journal_files(dir).into_iter().map(size).sum()
}

/// Makes every write of query logs fail until [`repair`].
async fn sabotage(dir: &TempDir) -> SqlitePool {
    let path = dir.path().join("mydns.db");
    let pool = SqlitePool::connect(path.to_str().unwrap()).await.unwrap();
    let hide = "ALTER TABLE query_logs RENAME TO hidden_logs";
    sqlx::query(hide).execute(&pool).await.unwrap();
    pool
}

async fn repair(pool: SqlitePool) {
    let show = "ALTER TABLE hidden_logs RENAME TO query_logs";
    sqlx::query(show).execute(&pool).await.unwrap();
    pool.close().await;
}

/// Checks that each of the given numbers was logged once, and nothing else.
async fn assert_logged(dir: &TempDir, numbers: Range<u32>) {
    let path = dir.path().join("mydns.db");
    let pool = SqlitePool::connect(path.to_str().unwrap()).await.unwrap();
    let mut domains: Vec<String> = sqlx::query_scalar("SELECT domain FROM query_logs")
        .fetch_all(&pool)
        .await
        .unwrap();
    let queries: i64 = sqlx::query_scalar("SELECT SUM(query_count) FROM devices")
        .fetch_one(&pool)
        .await
        .unwrap();
    pool.close().await;
    let mut expected: Vec<_> = numbers.map(|number| format!("h{number}")).collect();
    domains.sort();
    expected.sort();
    assert!(
        domains == expected,
        "{} logs instead of {}",
        domains.len(),
        expected.len()
    );
    assert_eq!(queries, expected.len() as i64);
}

async fn logged(storage: &Arc<dyn Storage>) -> i64 {
    let page = storage
        .query_logs(&LogFilter::default(), LogOrder::NEWEST_FIRST, 1, 1)
        .await;
    page.unwrap().total
}

async fn wait_until(mut done: impl AsyncFnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done().await {
        assert!(Instant::now() < deadline, "timed out");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn queries_and_devices_are_written_in_the_background() {
    let (dir, storage) = storage().await;
    let running = Running::start(&dir, &storage).await;
    for (client, domain, action) in [
        ("10.0.0.1", "ads.example", QueryAction::Blocked),
        ("10.0.0.1", "www.example", QueryAction::Allowed),
        ("10.0.0.2", "www.example", QueryAction::Cached),
    ] {
        running.record(event(client, domain, action)).await;
    }

    wait_until(async || storage.devices().await.unwrap().len() == 2).await;
    let page = storage
        .query_logs(&LogFilter::default(), LogOrder::NEWEST_FIRST, 1, 10)
        .await
        .unwrap();
    assert_eq!(page.total, 3);
    let blocked = page
        .items
        .iter()
        .find(|log| log.action == QueryAction::Blocked)
        .unwrap();
    assert_eq!(blocked.domain, "ads.example");
    assert_eq!(blocked.qtype, 28);
    assert_eq!(blocked.response_time_ms, 2);
    assert_eq!(blocked.block_reason.as_deref(), Some("custom_rule"));
    let mut devices = storage.devices().await.unwrap();
    devices.sort_by(|a, b| a.ip.cmp(&b.ip));
    assert_eq!((devices[0].query_count, devices[0].blocked_count), (2, 1));
    assert_eq!((devices[1].query_count, devices[1].blocked_count), (1, 0));
}

#[tokio::test]
async fn shutdown_writes_everything_already_queued() {
    let (dir, storage) = storage().await;
    let running = Running::start(&dir, &storage).await;
    for number in 0..3000 {
        let domain = format!("h{number}.example");
        running
            .record(event("10.0.0.1", &domain, QueryAction::Allowed))
            .await;
    }
    running.stop().await;
    assert_eq!(logged(&storage).await, 3000);
    assert_eq!(storage.devices().await.unwrap()[0].query_count, 3000);
}

#[tokio::test]
async fn queries_kept_out_of_the_log_still_count_for_their_device() {
    let (dir, storage) = storage().await;
    let running = Running::start(&dir, &storage).await;
    for action in [
        QueryAction::Allowed,
        QueryAction::Cached,
        QueryAction::Blocked,
    ] {
        let event = QueryEvent {
            logged: action == QueryAction::Blocked,
            ..event("10.0.0.1", "a.example", action)
        };
        running.record(event).await;
    }
    running.stop().await;
    assert_eq!(logged(&storage).await, 1);
    assert_eq!(storage.devices().await.unwrap()[0].query_count, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn queries_faster_than_the_database_wait_instead_of_being_lost() {
    let (dir, storage) = storage().await;
    let running = Running::with_limits(&dir, &storage, LIMITS).await;
    let mut largest = 0;
    for start in (0..60_000).step_by(1000) {
        running.send(start..start + 1000).await;
        largest = largest.max(journal_size(&dir));
    }
    assert!(largest <= LIMITS.total, "{largest}");
    assert!(largest > LIMITS.total / 2, "never overloaded: {largest}");
    running.stop().await;
    assert_logged(&dir, 0..60_000).await;
    assert_eq!(journal_files(&dir).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn queries_wait_on_disk_while_the_database_fails() {
    let (dir, storage) = storage().await;
    let running = Running::start(&dir, &storage).await;
    running.send(0..100).await;
    wait_until(async || logged(&storage).await == 100).await;

    let sabotaged = sabotage(&dir).await;
    running.send(100..20_000).await;
    // Longer than a flush, so that at least one write fails.
    tokio::time::sleep(Duration::from_secs(3)).await;
    repair(sabotaged).await;
    running.send(20_000..20_100).await;

    wait_until(async || logged(&storage).await == 20_100).await;
    running.stop().await;
    assert_logged(&dir, 0..20_100).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backlog_is_stored_once_after_a_restart() {
    let (dir, storage) = storage().await;
    let sabotaged = sabotage(&dir).await;
    let running = Running::start(&dir, &storage).await;
    running.send(0..10_000).await;
    running.stop().await;
    let running = Running::start(&dir, &storage).await;
    running.send(10_000..20_000).await;
    running.stop().await;
    repair(sabotaged).await;

    for start in [20_000, 20_100, 20_200] {
        let running = Running::start(&dir, &storage).await;
        running.send(start..start + 100).await;
        running.stop().await;
        assert_logged(&dir, 0..start + 100).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_a_full_journal_and_a_failing_database_together_lose_queries() {
    let (dir, storage) = storage().await;
    let sabotaged = sabotage(&dir).await;
    let limits = Limits {
        patience: Duration::ZERO,
        ..LIMITS
    };
    let running = Running::with_limits(&dir, &storage, limits).await;
    let sent = timeout(Duration::from_secs(10), running.send(0..50_000)).await;
    assert!(sent.is_ok(), "DNS waits for a database that does not work");
    assert!(journal_size(&dir) <= LIMITS.total);

    repair(sabotaged).await;
    wait_until(async || logged(&storage).await > 0).await;
    let kept = async || journal_files(&dir).len() == 1;
    wait_until(kept).await;
    let before = logged(&storage).await;
    assert!(before < 50_000);
    running.send(0..1000).await;
    running.stop().await;
    assert_eq!(logged(&storage).await, before + 1000);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_almost_full_disk_is_left_to_the_database() {
    let (dir, storage) = storage().await;
    let limits = Limits {
        min_free: u64::MAX / 2,
        ..LIMITS
    };
    let running = Running::with_limits(&dir, &storage, limits).await;
    let sent = timeout(Duration::from_secs(10), running.send(0..50_000)).await;
    assert!(sent.is_ok(), "DNS waits for space on the disk");
    assert_eq!(journal_size(&dir), 0);
    running.stop().await;

    let running = Running::start(&dir, &storage).await;
    running.send(0..10).await;
    running.stop().await;
    let before = logged(&storage).await;
    assert!((10..50_000).contains(&before), "{before}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_journal_cut_by_a_power_failure_loses_only_its_end() {
    let (dir, storage) = storage().await;
    let sabotaged = sabotage(&dir).await;
    let running = Running::start(&dir, &storage).await;
    running.send(0..5000).await;
    running.stop().await;
    let last = journal_files(&dir).pop().unwrap();
    let mut file = OpenOptions::new().append(true).open(last).unwrap();
    file.write_all(&[0; 5000]).unwrap();
    std::fs::write(journal_dir(&dir).join("00000000ffffffff.journal"), []).unwrap();
    repair(sabotaged).await;

    let running = Running::start(&dir, &storage).await;
    running.send(5000..6000).await;
    running.stop().await;
    assert_logged(&dir, 0..6000).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn queries_are_logged_after_the_journal_lost_what_the_database_has() {
    let (dir, storage) = storage().await;
    let running = Running::start(&dir, &storage).await;
    running.send(0..5000).await;
    running.stop().await;
    let last = journal_files(&dir).pop().unwrap();
    let file = OpenOptions::new().write(true).open(last).unwrap();
    file.set_len(100).unwrap();

    let running = Running::start(&dir, &storage).await;
    running.send(5000..5010).await;
    running.stop().await;
    assert_logged(&dir, 0..5010).await;
}

#[tokio::test]
async fn live_events_have_the_shape_the_frontend_reads() {
    let bus = LiveBus::default();
    let blocked = event("10.0.0.1", "ads.example", QueryAction::Blocked);
    bus.publish_query(&blocked);

    let mut events = bus.subscribe();
    bus.publish_query(&blocked);
    bus.publish(&LiveEvent::RulesUpdated);
    bus.publish(&LiveEvent::StatsTick {
        total: 5,
        blocked: 2,
    });
    let mut next = async || -> Value {
        let message = events.recv().await.unwrap();
        serde_json::from_str(message.as_str()).unwrap()
    };
    assert_eq!(
        next().await,
        json!({ "type": "query", "data": {
            "timestamp": blocked.timestamp.to_string(), "clientIp": "10.0.0.1",
            "domain": "ads.example", "action": "blocked", "blockReason": "custom_rule",
            "responseTimeMs": 2,
        } })
    );
    assert_eq!(next().await, json!({ "type": "rules:updated" }));
    let tick = json!({ "type": "stats:tick", "total": 5, "blocked": 2 });
    assert_eq!(next().await, tick);
}

#[tokio::test(start_paused = true)]
async fn live_queries_are_limited_per_second() {
    let bus = LiveBus::default();
    let mut events = bus.subscribe();
    let query = event("10.0.0.1", "www.example", QueryAction::Cached);
    let mut burst = || {
        for _ in 0..200 {
            bus.publish_query(&query);
        }
        std::iter::from_fn(|| events.try_recv().ok()).count()
    };
    assert_eq!(burst(), 100);
    assert_eq!(burst(), 0);
    tokio::time::advance(Duration::from_secs(1)).await;
    assert_eq!(burst(), 100);
}

#[tokio::test]
async fn rollup_closes_the_previous_hour_and_updates_the_current_one() {
    let (_dir, storage) = storage().await;
    let now = Timestamp::now();
    let hour = now.start_of_hour();
    let previous = hour.minus_millis(Timestamp::HOUR_MS);
    let at = |timestamp, client, domain, action| NewQueryLog {
        timestamp,
        ..log(client, domain, action)
    };
    let logs = [
        at(previous, "10.0.0.1", "ads.example", QueryAction::Blocked),
        at(previous, "10.0.0.2", "www.example", QueryAction::Allowed),
        at(hour, "10.0.0.1", "www.example", QueryAction::Cached),
    ];
    store(&*storage, &logs, &[]).await;
    for _ in 0..2 {
        let totals = roll_up(&*storage, now, &BTreeSet::new()).await.unwrap();
        assert_eq!((totals.total, totals.blocked), (1, 0));
    }

    let stats = storage.stats_hourly(previous).await.unwrap();
    assert_eq!(stats.len(), 2);
    assert_eq!(stats[0].hour, previous);
    assert_eq!((stats[0].total_queries, stats[0].blocked_queries), (2, 1));
    assert_eq!(stats[0].unique_clients, 2);
    assert_eq!(stats[0].top_blocked[0].domain, "ads.example");
    assert_eq!(stats[1].hour, hour);
    assert_eq!(stats[1].total_queries, 1);
    assert_eq!(stats[1].top_clients[0].ip, "10.0.0.1");
}

#[tokio::test]
async fn rollup_repeats_older_hours_that_got_logs_late() {
    let (_dir, storage) = storage().await;
    let now = Timestamp::now();
    let old = now.start_of_hour().minus_millis(5 * Timestamp::HOUR_MS);
    let log = NewQueryLog {
        timestamp: old,
        ..log("10.0.0.1", "late.example", QueryAction::Allowed)
    };
    let total = async || {
        let stats = storage.stats_hourly(old).await.unwrap();
        stats[0].total_queries
    };
    store(&*storage, std::slice::from_ref(&log), &[]).await;
    roll_up(&*storage, now, &BTreeSet::from([old]))
        .await
        .unwrap();
    assert_eq!(total().await, 1);

    store(&*storage, &[log], &[]).await;
    roll_up(&*storage, now, &BTreeSet::from([old]))
        .await
        .unwrap();
    assert_eq!(total().await, 2);
}
