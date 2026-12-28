use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use axum::{Router, extract::State, http::StatusCode, routing::get};
use jiff::ZonedDateTime;
use mydns::{
    blocklists::{Blocklists, SyncError},
    config::DatabaseConfig,
    db::{self, Storage},
    filter::Filter,
    live::LiveBus,
    model::{BlocklistFormat, BlocklistSourcePatch, NewBlocklistSource, SyncSchedule, SyncStatus},
};
use tempfile::TempDir;
use tokio::net::TcpListener;

type Pages = Arc<Mutex<HashMap<String, String>>>;

struct Setup {
    dir: TempDir,
    storage: Arc<dyn Storage>,
    filter: Arc<Filter>,
    live: Arc<LiveBus>,
    blocklists: Arc<Blocklists>,
    pages: Pages,
    url: String,
}

async fn page(
    State(pages): State<Pages>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> (StatusCode, String) {
    if name == "slow" {
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    match pages.lock().unwrap().get(&name) {
        Some(content) => (StatusCode::OK, content.clone()),
        None => (StatusCode::NOT_FOUND, String::new()),
    }
}

async fn setup() -> Setup {
    let pages = Pages::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let app = Router::new()
        .route("/{name}", get(page))
        .with_state(pages.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mydns.db");
    let storage = db::connect(&DatabaseConfig::Sqlite { path }).await.unwrap();
    let filter = Arc::new(Filter::default());
    let live = Arc::new(LiveBus::default());
    let blocklists =
        Blocklists::new(storage.clone(), filter.clone(), live.clone(), dir.path()).unwrap();
    Setup {
        dir,
        storage,
        filter,
        live,
        blocklists: Arc::new(blocklists),
        pages,
        url,
    }
}

impl Setup {
    fn publish(&self, name: &str, content: &str) {
        let mut pages = self.pages.lock().unwrap();
        pages.insert(name.into(), content.into());
    }

    async fn add(&self, name: &str, format: BlocklistFormat, schedule: SyncSchedule) -> String {
        let source = NewBlocklistSource {
            name: name.into(),
            url: format!("{}/{name}", self.url),
            enabled: true,
            format,
            schedule,
        };
        let source = self.storage.create_blocklist_source(source).await.unwrap();
        source.id
    }

    async fn status(&self, id: &str) -> (SyncStatus, i64, bool) {
        let source = self.storage.blocklist_source(id).await.unwrap().unwrap();
        (
            source.last_sync_status,
            source.entry_count,
            source.last_sync_at.is_some(),
        )
    }

    fn blocks(&self, domain: &str) -> bool {
        self.filter.check(domain).blocked
    }
}

#[tokio::test]
async fn sync_all_downloads_every_source_and_records_the_result() {
    let setup = setup().await;
    setup.publish("hosts", "0.0.0.0 ads.example\n0.0.0.0 shared.example\n");
    setup.publish("domains", "*.wild.example\nshared.example\n");
    let hosts = setup
        .add("hosts", BlocklistFormat::Hosts, SyncSchedule::Daily)
        .await;
    let domains = setup
        .add("domains", BlocklistFormat::Domains, SyncSchedule::Daily)
        .await;
    let missing = setup
        .add("missing", BlocklistFormat::Domains, SyncSchedule::Daily)
        .await;

    let mut live = setup.live.subscribe();
    assert_eq!(setup.blocklists.sync_all().await.unwrap(), 3);
    assert_eq!(
        live.recv().await.unwrap().as_str(),
        r#"{"type":"blocklist:sync","status":"ok","entryCount":3}"#
    );
    assert_eq!(setup.status(&hosts).await, (SyncStatus::Ok, 2, true));
    assert_eq!(setup.status(&domains).await, (SyncStatus::Ok, 2, true));
    assert_eq!(setup.status(&missing).await, (SyncStatus::Error, 0, false));
    assert!(setup.blocks("ads.example"));
    assert!(setup.blocks("a.wild.example"));
    let status = setup.blocklists.status();
    assert_eq!(status.entry_count, 3);
    assert!(!status.syncing);
    assert!(status.last_sync_at.is_some());
}

#[tokio::test]
async fn a_restart_loads_the_copies_on_disk_without_the_network() {
    let setup = setup().await;
    setup.publish("hosts", "0.0.0.0 ads.example\n");
    setup
        .add("hosts", BlocklistFormat::Hosts, SyncSchedule::Daily)
        .await;
    setup.blocklists.sync_all().await.unwrap();
    let last_sync = setup.blocklists.status().last_sync_at;
    setup.pages.lock().unwrap().clear();

    let filter = Arc::new(Filter::default());
    let restarted = Blocklists::new(
        setup.storage.clone(),
        filter.clone(),
        setup.live.clone(),
        setup.dir.path(),
    )
    .unwrap();
    assert_eq!(restarted.load().await.unwrap(), 1);
    assert!(filter.check("ads.example").blocked);
    assert_eq!(restarted.status().last_sync_at, last_sync);
    assert_eq!(
        restarted.sync_due(&ZonedDateTime::now()).await.unwrap(),
        None
    );
}

#[tokio::test]
async fn a_failed_download_keeps_the_previous_copy() {
    let setup = setup().await;
    setup.publish("hosts", "0.0.0.0 ads.example\n");
    let id = setup
        .add("hosts", BlocklistFormat::Hosts, SyncSchedule::Daily)
        .await;
    setup.blocklists.sync_all().await.unwrap();
    setup.pages.lock().unwrap().clear();

    assert_eq!(setup.blocklists.sync_all().await.unwrap(), 1);
    assert_eq!(setup.status(&id).await, (SyncStatus::Error, 1, true));
    assert!(setup.blocks("ads.example"));
}

#[tokio::test]
async fn sync_one_only_downloads_that_source() {
    let setup = setup().await;
    setup.publish("one", "one.example\n");
    setup.publish("two", "two.example\n");
    let one = setup
        .add("one", BlocklistFormat::Domains, SyncSchedule::Manual)
        .await;
    let two = setup
        .add("two", BlocklistFormat::Domains, SyncSchedule::Manual)
        .await;

    setup.blocklists.sync_one(&one).await.unwrap();
    assert!(setup.blocks("one.example"));
    assert!(!setup.blocks("two.example"));
    assert_eq!(setup.status(&two).await, (SyncStatus::Pending, 0, false));
    let unknown = setup.blocklists.sync_one("0123456789abcdef01234567").await;
    assert!(matches!(unknown, Err(SyncError::UnknownSource)));
}

#[tokio::test]
async fn disabled_and_removed_sources_stop_blocking_at_once() {
    let setup = setup().await;
    setup.publish("one", "one.example\n");
    setup.publish("two", "two.example\n");
    let one = setup
        .add("one", BlocklistFormat::Domains, SyncSchedule::Daily)
        .await;
    let two = setup
        .add("two", BlocklistFormat::Domains, SyncSchedule::Daily)
        .await;
    setup.blocklists.sync_all().await.unwrap();

    let enable = async |enabled| {
        let patch = BlocklistSourcePatch {
            enabled: Some(enabled),
            ..BlocklistSourcePatch::default()
        };
        setup
            .storage
            .update_blocklist_source(&one, patch)
            .await
            .unwrap();
        setup.blocklists.rebuild().await.unwrap();
        setup.blocks("one.example")
    };
    assert!(!enable(false).await);
    assert!(setup.blocks("two.example"));
    assert!(enable(true).await);

    setup.storage.delete_blocklist_source(&two).await.unwrap();
    setup.blocklists.remove(&two).await.unwrap();
    assert!(!setup.blocks("two.example"));
    let files = std::fs::read_dir(setup.dir.path().join("blocklists")).unwrap();
    assert_eq!(files.count(), 1);
}

#[tokio::test]
async fn the_schedule_syncs_only_due_sources() {
    let setup = setup().await;
    setup.publish("daily", "daily.example\n");
    setup.publish("manual", "manual.example\n");
    setup
        .add("daily", BlocklistFormat::Domains, SyncSchedule::Daily)
        .await;
    let manual = setup
        .add("manual", BlocklistFormat::Domains, SyncSchedule::Manual)
        .await;

    let now = ZonedDateTime::now();
    assert_eq!(setup.blocklists.sync_due(&now).await.unwrap(), Some(1));
    assert_eq!(setup.blocklists.sync_due(&now).await.unwrap(), None);
    assert_eq!(setup.status(&manual).await.0, SyncStatus::Pending);
}

#[tokio::test]
async fn a_second_sync_is_refused_and_lookups_continue_meanwhile() {
    let setup = setup().await;
    setup.publish("fast", "fast.example\n");
    setup
        .add("fast", BlocklistFormat::Domains, SyncSchedule::Daily)
        .await;
    setup.blocklists.sync_all().await.unwrap();
    setup.publish("slow", "slow.example\n");
    setup
        .add("slow", BlocklistFormat::Domains, SyncSchedule::Daily)
        .await;

    let blocklists = setup.blocklists.clone();
    let running = tokio::spawn(async move { blocklists.sync_all().await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(setup.blocklists.status().syncing);
    let second = setup.blocklists.sync_all().await;
    assert!(matches!(second, Err(SyncError::AlreadyRunning)));
    assert!(setup.blocks("fast.example"));

    assert_eq!(running.await.unwrap().unwrap(), 2);
    assert!(setup.blocks("slow.example"));
}
