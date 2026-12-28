use std::{collections::BTreeSet, sync::Arc};

use tokio::time::{Duration, MissedTickBehavior, interval};
use tracing::{info, warn};

use crate::{
    db::{Result, Storage},
    dns::Engine,
    live::{LiveBus, LiveEvent},
    model::{HourlyStats, LogTotals, QueryAction, Timestamp},
};

use super::StoredHours;

const ROLLUP_INTERVAL: Duration = Duration::from_secs(5 * 60);
const RETENTION_INTERVAL: Duration = Duration::from_secs(60 * 60);
const TOP_LEN: i64 = 10;

pub struct Maintenance {
    pub storage: Arc<dyn Storage>,
    pub engine: Arc<Engine>,
    pub live: Arc<LiveBus>,
    pub stored_hours: Arc<StoredHours>,
}

impl Maintenance {
    pub async fn run(self) {
        match self.storage.sync_devices_from_logs().await {
            Ok(devices) => info!(devices, "devices synced from query logs"),
            Err(err) => warn!(%err, "cannot sync devices from query logs"),
        }
        let mut rollups = interval(ROLLUP_INTERVAL);
        let mut retention = interval(RETENTION_INTERVAL);
        rollups.set_missed_tick_behavior(MissedTickBehavior::Delay);
        retention.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = rollups.tick() => self.roll_up().await,
                _ = retention.tick() => self.prune().await,
            }
        }
    }

    async fn roll_up(&self) {
        let hours = self.stored_hours.take();
        let result = roll_up(&*self.storage, Timestamp::now(), &hours).await;
        if result.is_err() {
            self.stored_hours.add(hours);
        }
        match result {
            Ok(totals) => self.live.publish(&LiveEvent::StatsTick {
                total: totals.total,
                blocked: totals.blocked,
            }),
            Err(err) => warn!(%err, "hourly stats rollup failed"),
        }
    }

    async fn prune(&self) {
        let days = self.engine.settings().log_retention_days;
        match self.storage.prune_query_logs(days).await {
            Ok(0) => {}
            Ok(deleted) => info!(deleted, "expired query logs deleted"),
            Err(err) => warn!(%err, "cannot delete expired query logs"),
        }
    }
}

/// Computes the current hour, the one before it, and the earlier `hours` that
/// got logs late, from a backlog.
pub async fn roll_up(
    storage: &dyn Storage,
    now: Timestamp,
    hours: &BTreeSet<Timestamp>,
) -> Result<LogTotals> {
    let hour = now.start_of_hour();
    let previous = hour.minus_millis(Timestamp::HOUR_MS);
    let late = hours.iter().copied().filter(|&late| late < previous);
    for start in late.chain([previous]) {
        let end = start.minus_millis(-Timestamp::HOUR_MS);
        let finished = hourly_stats(storage, start, end).await?;
        if finished.totals.total > 0 {
            storage.upsert_stats_hourly(&finished).await?;
        }
    }
    let current = hourly_stats(storage, hour, hour.onwards().end).await?;
    storage.upsert_stats_hourly(&current).await?;
    Ok(current.totals)
}

async fn hourly_stats(
    storage: &dyn Storage,
    hour: Timestamp,
    end: Timestamp,
) -> Result<HourlyStats> {
    let blocked = Some(QueryAction::Blocked);
    Ok(HourlyStats {
        hour,
        totals: storage.log_totals(hour..end).await?,
        top_domains: storage.top_domains(hour..end, None, TOP_LEN).await?,
        top_blocked: storage.top_domains(hour..end, blocked, TOP_LEN).await?,
        top_clients: storage.top_clients(hour..end, TOP_LEN).await?,
    })
}
