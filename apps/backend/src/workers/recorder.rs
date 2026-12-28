use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex, PoisonError},
    thread,
};

use tokio::{
    sync::Notify,
    task::spawn_blocking,
    time::{Duration, Instant, MissedTickBehavior, interval, sleep, timeout},
};
use tracing::{error, info, warn};

use super::{
    journal::{AppendError, Frame, Journal, Reader, Writer},
    queue::QueryQueue,
};
use crate::{
    db::{Result, Storage, StorageError},
    model::Timestamp,
};

const FLUSH_INTERVAL: Duration = Duration::from_secs(2);
/// Backlog that is worth a transaction before the next flush.
const FLUSH_BYTES: u64 = 256 << 10;
const STORE_BATCH: usize = 4096;
const STORE_TIMEOUT: Duration = Duration::from_secs(30);
/// Pause between two writes to the journal, so that waking its thread does not
/// cost more than the writes. A crash loses at most the queries of this time.
const WRITE_INTERVAL: Duration = Duration::from_millis(1);
const RETRY_INTERVAL: Duration = Duration::from_millis(20);
const REPORT_INTERVAL: Duration = Duration::from_secs(10);
/// Docker kills the process 10 seconds after asking it to stop, and requests
/// still running can take the first five.
const SHUTDOWN_FLUSH: Duration = Duration::from_secs(3);

/// Hours that got new logs since the last rollup.
#[derive(Default)]
pub struct StoredHours(Mutex<BTreeSet<Timestamp>>);

impl StoredHours {
    pub fn add(&self, hours: impl IntoIterator<Item = Timestamp>) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        all.extend(hours);
    }

    pub fn take(&self) -> BTreeSet<Timestamp> {
        std::mem::take(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// What the thread that writes the journal and the task that empties it share.
struct Shared {
    journal: Journal,
    /// Wakes the storing task before its next flush.
    ready: Notify,
    failing_since: Mutex<Option<Instant>>,
}

impl Shared {
    fn failing_since(&self) -> Option<Instant> {
        *self
            .failing_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn set_failing(&self, failing: bool) {
        let mut since = self
            .failing_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *since = failing.then(|| since.unwrap_or_else(Instant::now));
    }

    /// Whether storing the backlog can still make room in the journal.
    fn room_will_come(&self) -> bool {
        let patience = self.journal.limits().patience;
        self.journal.can_shrink()
            && self
                .failing_since()
                .is_none_or(|since| since.elapsed() < patience)
    }
}

/// Moves query events from the engine to the database, through a journal on
/// disk that absorbs any difference in speed.
pub struct Recorder {
    shared: Arc<Shared>,
    writer: JournalThread,
    store: Store,
}

impl Recorder {
    pub async fn new(
        storage: Arc<dyn Storage>,
        queue: Arc<QueryQueue>,
        journal: Journal,
        stored_hours: Arc<StoredHours>,
    ) -> Result<Self> {
        let stored = storage.log_position(journal.id()).await?.unsigned_abs();
        let backlog = journal.backlog(stored);
        if backlog > 0 {
            info!(bytes = backlog, "storing query logs left by the last run");
        }
        let writer = Writer::new(&journal, stored);
        let shared = Arc::new(Shared {
            journal,
            ready: Notify::new(),
            failing_since: Mutex::new(None),
        });
        Ok(Self {
            writer: JournalThread {
                shared: shared.clone(),
                writer,
                queue: queue.clone(),
                lost: Lost::default(),
                waited: None,
                unannounced: 0,
            },
            store: Store {
                shared: shared.clone(),
                storage,
                reader: Arc::new(Mutex::new(Reader::new(stored))),
                stored_hours,
            },
            shared,
        })
    }

    pub async fn run(self, shutdown: impl Future<Output = ()>) {
        let Self {
            shared,
            writer,
            store,
        } = self;
        let queue = CloseOnDrop(writer.queue.clone());
        let mut writer = spawn_blocking(move || writer.run());
        tokio::select! {
            () = shutdown => {}
            _ = &mut writer => {}
            () = store.run() => {}
        }
        drop(queue);
        if !writer.is_finished()
            && let Err(err) = writer.await
        {
            error!(%err, "the query log journal stopped");
        }
        // The journal keeps whatever does not fit in this time.
        if let Ok(Err(err)) = timeout(SHUTDOWN_FLUSH, store.store_backlog()).await {
            warn!(%err, "cannot write query logs");
        }
        let backlog = shared.journal.backlog(store.position());
        if backlog > 0 {
            info!(
                bytes = backlog,
                "query logs kept on disk for the next start"
            );
        }
    }
}

/// Without this, dropping the recorder would leave its thread waiting forever.
struct CloseOnDrop(Arc<QueryQueue>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[derive(Default)]
struct Lost {
    queries: u64,
    reason: String,
    reported: Option<Instant>,
}

struct JournalThread {
    shared: Arc<Shared>,
    writer: Writer,
    queue: Arc<QueryQueue>,
    lost: Lost,
    waited: Option<Instant>,
    /// Bytes written since the storing task was last woken.
    unannounced: u64,
}

impl JournalThread {
    fn run(mut self) {
        let mut frame = Frame::default();
        while self.queue.take(&mut frame) {
            self.write(&mut frame);
            thread::sleep(WRITE_INTERVAL);
        }
        self.report_lost(true);
        if let Err(err) = self.writer.sync() {
            warn!(%err, "cannot sync the query log journal");
        }
    }

    /// While this waits, the queue fills up and DNS answers wait too.
    fn write(&mut self, frame: &mut Frame) {
        let mut waiting = false;
        loop {
            // DNS has stopped by then, so only the queue is left to write.
            let stopping = self.queue.is_closed();
            let journal = &self.shared.journal;
            let err = match self.writer.append(journal, frame, stopping) {
                Ok(()) => break,
                Err(err) => err,
            };
            if stopping || !self.shared.room_will_come() {
                self.lost.queries += frame.logged();
                self.lost.reason = err.to_string();
                self.report_lost(false);
                return;
            }
            if !waiting {
                waiting = true;
                self.shared.ready.notify_one();
                self.report_waiting(&err);
            }
            thread::sleep(RETRY_INTERVAL);
        }
        self.report_lost(true);
        self.unannounced += frame.len();
        if self.unannounced >= FLUSH_BYTES {
            self.unannounced = 0;
            self.shared.ready.notify_one();
        }
    }

    fn report_waiting(&mut self, err: &AppendError) {
        let recent = |at: Instant| at.elapsed() < REPORT_INTERVAL;
        if !self.waited.replace(Instant::now()).is_some_and(recent) {
            warn!(%err, "DNS answers wait for the database to store query logs");
        }
    }

    fn report_lost(&mut self, now: bool) {
        let recent = |at: Instant| at.elapsed() < REPORT_INTERVAL;
        if self.lost.queries == 0 || (!now && self.lost.reported.is_some_and(recent)) {
            return;
        }
        error!(
            lost = self.lost.queries,
            reason = self.lost.reason,
            "queries were not logged"
        );
        self.lost.queries = 0;
        self.lost.reported = Some(Instant::now());
    }
}

struct Store {
    shared: Arc<Shared>,
    storage: Arc<dyn Storage>,
    reader: Arc<Mutex<Reader>>,
    stored_hours: Arc<StoredHours>,
}

impl Store {
    async fn run(&self) {
        let mut ticks = interval(FLUSH_INTERVAL);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            let failing = self.shared.failing_since().is_some();
            tokio::select! {
                _ = ticks.tick() => {}
                () = self.shared.ready.notified(), if !failing => {}
            }
            let result = self.store_backlog().await;
            self.shared.set_failing(result.is_err());
            if let Ok(bytes) = self.storage.reusable_space().await {
                self.shared.journal.set_reusable(bytes.unsigned_abs());
            }
            match result {
                Err(err) if !failing => error!(%err, "cannot write query logs, will retry"),
                Ok(()) if failing => info!("query logs are written again"),
                _ => {}
            }
        }
    }

    async fn store_backlog(&self) -> Result<()> {
        let journal = &self.shared.journal;
        let mut started = Instant::now();
        let mut backlog = journal.backlog(self.position());
        while let Some(batch) = self
            .with_reader(|reader, journal| reader.read(journal, STORE_BATCH))
            .await?
            .map_err(StorageError::new)?
        {
            let stored = timeout(STORE_TIMEOUT, self.storage.store_logs(&batch))
                .await
                .map_err(StorageError::new)??;
            self.shared.set_failing(false);
            let hours: BTreeSet<_> = batch
                .logs
                .iter()
                .map(|log| log.timestamp.start_of_hour())
                .collect();
            self.stored_hours.add(hours);
            self.with_reader(move |reader, journal| {
                reader.commit(journal, stored.unsigned_abs());
            })
            .await?;
            // DNS goes first: while queries arrive faster than they are stored,
            // and the journal has room, leave the processor half of the time.
            let left = journal.backlog(self.position());
            if left > backlog && left < journal.limits().total / 2 {
                sleep(started.elapsed()).await;
            }
            started = Instant::now();
            backlog = left;
        }
        Ok(())
    }

    /// Reading and deleting files can wait for a slow disk.
    async fn with_reader<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Reader, &Journal) -> T + Send + 'static,
    ) -> Result<T> {
        let (reader, shared) = (self.reader.clone(), self.shared.clone());
        spawn_blocking(move || {
            let mut reader = reader.lock().unwrap_or_else(PoisonError::into_inner);
            action(&mut reader, &shared.journal)
        })
        .await
        .map_err(StorageError::new)
    }

    fn position(&self) -> u64 {
        let reader = self.reader.lock().unwrap_or_else(PoisonError::into_inner);
        reader.position()
    }
}
