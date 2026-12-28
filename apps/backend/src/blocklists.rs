//! Blocklist downloads, their copies on disk and the sync schedule.
//!
//! Each source has one normalized file under `DATA_DIR/blocklists`. The index is
//! always built from these files, so a restart, a disabled source or a failed
//! download never needs the network.

use std::{
    fs::{self, File},
    io::{self, BufReader},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use jiff::{ToSpan, ZonedDateTime, civil::Time};
use schemars::JsonSchema;
use serde::Serialize;
use tokio::{io::AsyncWriteExt, sync::Mutex as AsyncMutex, task::spawn_blocking};
use tracing::{info, warn};

use crate::{
    app::error_chain,
    db::{Storage, StorageError},
    filter::{Filter, IndexBuilder, ListParser},
    live::{LiveBus, LiveEvent},
    model::{BlocklistSource, BlocklistSourcePatch, SyncSchedule, SyncStatus, Timestamp},
};

const USER_AGENT: &str = concat!("MyDNS/", env!("CARGO_PKG_VERSION"));
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_DOWNLOAD: usize = 256 << 20;
const WRITE_BUFFER: usize = 64 << 10;
const SCHEDULE_CHECK: Duration = Duration::from_secs(600);
const SYNC_TIME: Time = Time::constant(4, 0, 0, 0);

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error("a sync is already running")]
    AlreadyRunning,
    #[error("unknown source")]
    UnknownSource,
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error("cannot build the index: {0}")]
    Index(#[from] io::Error),
}

#[derive(Debug, thiserror::Error)]
enum DownloadError {
    #[error("no HTTP client: {0}")]
    Client(String),
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("larger than {MAX_DOWNLOAD} bytes")]
    TooLarge,
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BlocklistStatus {
    pub syncing: bool,
    pub last_sync_at: Option<Timestamp>,
    pub entry_count: usize,
}

pub struct Blocklists {
    storage: Arc<dyn Storage>,
    filter: Arc<Filter>,
    live: Arc<LiveBus>,
    dir: PathBuf,
    sync: AsyncMutex<()>,
    rebuild: AsyncMutex<()>,
    last_sync_at: Mutex<Option<Timestamp>>,
}

impl Blocklists {
    pub fn new(
        storage: Arc<dyn Storage>,
        filter: Arc<Filter>,
        live: Arc<LiveBus>,
        data_dir: &Path,
    ) -> io::Result<Self> {
        let dir = data_dir.join("blocklists");
        fs::create_dir_all(&dir)?;
        Ok(Self {
            storage,
            filter,
            live,
            dir,
            sync: AsyncMutex::new(()),
            rebuild: AsyncMutex::new(()),
            last_sync_at: Mutex::new(None),
        })
    }

    pub fn status(&self) -> BlocklistStatus {
        BlocklistStatus {
            syncing: self.sync.try_lock().is_err(),
            last_sync_at: *self.last_sync(),
            entry_count: self.filter.blocklist_len(),
        }
    }

    pub async fn load(&self) -> Result<usize, SyncError> {
        let sources = self.storage.blocklist_sources().await?;
        *self.last_sync() = sources
            .iter()
            .filter_map(|source| source.last_sync_at)
            .max();
        self.rebuild().await
    }

    pub async fn sync_all(&self) -> Result<usize, SyncError> {
        self.sync_matching(|source| source.enabled).await
    }

    pub async fn sync_one(&self, id: &str) -> Result<usize, SyncError> {
        if self.storage.blocklist_source(id).await?.is_none() {
            return Err(SyncError::UnknownSource);
        }
        self.sync_matching(|source| source.id == id).await
    }

    pub async fn sync_due(&self, now: &ZonedDateTime) -> Result<Option<usize>, SyncError> {
        let is_due = |source: &BlocklistSource| {
            source.enabled && is_due(source, self.file(&source.id).exists(), now)
        };
        if !self.storage.blocklist_sources().await?.iter().any(is_due) {
            return Ok(None);
        }
        self.sync_matching(is_due).await.map(Some)
    }

    pub async fn run_schedule(&self) {
        loop {
            match self.sync_due(&ZonedDateTime::now()).await {
                Ok(_) | Err(SyncError::AlreadyRunning) => {}
                Err(err) => warn!(%err, "scheduled sync failed"),
            }
            tokio::time::sleep(SCHEDULE_CHECK).await;
        }
    }

    async fn sync_matching(
        &self,
        selected: impl Fn(&BlocklistSource) -> bool,
    ) -> Result<usize, SyncError> {
        let _running = self
            .sync
            .try_lock()
            .map_err(|_| SyncError::AlreadyRunning)?;
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            .build();
        for source in self.storage.blocklist_sources().await? {
            if !selected(&source) {
                continue;
            }
            let downloaded = match &http {
                Ok(http) => self.download(http, &source).await,
                Err(err) => Err(DownloadError::Client(error_chain(err))),
            };
            let patch = match downloaded {
                Ok(entries) => {
                    info!(source = source.name, entries, "blocklist downloaded");
                    let now = Timestamp::now();
                    *self.last_sync() = Some(now);
                    BlocklistSourcePatch {
                        last_sync_at: Some(now),
                        last_sync_status: Some(SyncStatus::Ok),
                        entry_count: Some(entries),
                        ..BlocklistSourcePatch::default()
                    }
                }
                Err(err) => {
                    warn!(
                        source = source.name,
                        err = error_chain(&err),
                        "blocklist download failed"
                    );
                    BlocklistSourcePatch {
                        last_sync_status: Some(SyncStatus::Error),
                        ..BlocklistSourcePatch::default()
                    }
                }
            };
            self.storage
                .update_blocklist_source(&source.id, patch)
                .await?;
        }
        let entries = self.rebuild().await?;
        self.live.publish(&LiveEvent::BlocklistSync {
            status: SyncStatus::Ok,
            entry_count: entries,
        });
        Ok(entries)
    }

    pub async fn rebuild(&self) -> Result<usize, SyncError> {
        let _exclusive = self.rebuild.lock().await;
        let files: Vec<PathBuf> = self
            .storage
            .blocklist_sources()
            .await?
            .iter()
            .filter(|source| source.enabled)
            .map(|source| self.file(&source.id))
            .collect();
        let index = spawn_blocking(move || {
            let mut builder = IndexBuilder::default();
            for file in files {
                match File::open(file) {
                    Ok(file) => builder.insert_lines(BufReader::new(file))?,
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err),
                }
            }
            Ok(builder.build())
        })
        .await
        .map_err(io::Error::other)??;
        let entries = index.len();
        info!(
            entries,
            bytes = index.memory_usage(),
            "blocklist index ready"
        );
        self.filter.set_blocklist(index);
        Ok(entries)
    }

    pub async fn remove(&self, id: &str) -> Result<(), SyncError> {
        match fs::remove_file(self.file(id)) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err.into()),
            _ => self.rebuild().await.map(|_| ()),
        }
    }

    fn file(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.txt"))
    }

    fn last_sync(&self) -> std::sync::MutexGuard<'_, Option<Timestamp>> {
        self.last_sync_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    async fn download(
        &self,
        http: &reqwest::Client,
        source: &BlocklistSource,
    ) -> Result<i64, DownloadError> {
        let mut response = http.get(&source.url).send().await?.error_for_status()?;
        let temporary = self.dir.join(format!("{}.tmp", source.id));
        let mut file = tokio::fs::File::create(&temporary).await?;
        let mut parser = ListParser::new(source.format);
        let mut buffer = Vec::with_capacity(WRITE_BUFFER);
        let mut entries = 0;
        let mut received = 0;
        let mut write = |buffer: &mut Vec<u8>, domain: &str| {
            buffer.extend_from_slice(domain.as_bytes());
            buffer.push(b'\n');
            entries += 1;
        };
        while let Some(chunk) = response.chunk().await? {
            received += chunk.len();
            if received > MAX_DOWNLOAD {
                return Err(DownloadError::TooLarge);
            }
            parser.push(&chunk, |domain| write(&mut buffer, domain));
            if buffer.len() >= WRITE_BUFFER {
                file.write_all(&buffer).await?;
                buffer.clear();
            }
        }
        parser.finish(|domain| write(&mut buffer, domain));
        file.write_all(&buffer).await?;
        file.sync_all().await?;
        tokio::fs::rename(&temporary, self.file(&source.id)).await?;
        Ok(entries)
    }
}

fn is_due(source: &BlocklistSource, downloaded: bool, now: &ZonedDateTime) -> bool {
    let days_between_syncs = match source.schedule {
        SyncSchedule::Daily => 1,
        SyncSchedule::Weekly => 7,
        SyncSchedule::Manual => return !downloaded && source.last_sync_at.is_some(),
    };
    let Some(synced_at) = source.last_sync_at.filter(|_| downloaded) else {
        return true;
    };
    let days_ago = days_between_syncs - i64::from(now.time() >= SYNC_TIME);
    let slot = now
        .checked_sub(days_ago.days())
        .and_then(|day| day.with().time(SYNC_TIME).build());
    slot.is_ok_and(|slot| synced_at.as_millis() < slot.timestamp().as_millisecond())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BlocklistFormat;

    fn due(schedule: SyncSchedule, synced: Option<&str>, downloaded: bool, now: &str) -> bool {
        let source = BlocklistSource {
            id: "s".into(),
            name: "List".into(),
            url: "https://lists.example".into(),
            enabled: true,
            format: BlocklistFormat::Hosts,
            last_sync_at: synced.map(|at| at.parse().unwrap()),
            last_sync_status: SyncStatus::Ok,
            entry_count: 0,
            schedule,
        };
        is_due(&source, downloaded, &now.parse().unwrap())
    }

    #[test]
    fn daily_sources_sync_after_four_in_the_morning_local_time() {
        let synced = Some("2026-12-20T10:00:00Z");
        let due = |now| due(SyncSchedule::Daily, synced, true, now);
        assert!(!due("2026-12-20T23:00:00+01:00[Europe/Paris]"));
        assert!(!due("2026-12-21T03:59:00+01:00[Europe/Paris]"));
        assert!(due("2026-12-21T04:00:00+01:00[Europe/Paris]"));
        assert!(due("2026-12-25T01:00:00+01:00[Europe/Paris]"));
    }

    #[test]
    fn weekly_sources_wait_a_week() {
        let synced = Some("2026-12-14T03:00:10Z");
        let due = |now| due(SyncSchedule::Weekly, synced, true, now);
        assert!(!due("2026-12-20T12:00:00+01:00[Europe/Paris]"));
        assert!(!due("2026-12-21T03:00:00+01:00[Europe/Paris]"));
        assert!(due("2026-12-21T04:00:00+01:00[Europe/Paris]"));
    }

    #[test]
    fn sources_without_a_local_copy_are_due() {
        let now = "2026-12-20T12:00:00+00:00[UTC]";
        let synced = Some("2026-12-20T11:00:00Z");
        for schedule in [SyncSchedule::Daily, SyncSchedule::Weekly] {
            assert!(due(schedule, None, false, now));
            assert!(due(schedule, synced, false, now));
            assert!(!due(schedule, synced, true, now));
        }
        assert!(!due(SyncSchedule::Manual, None, false, now));
        assert!(due(SyncSchedule::Manual, synced, false, now));
        assert!(!due(
            SyncSchedule::Manual,
            Some("2020-01-01T00:00:00Z"),
            true,
            now
        ));
    }
}
