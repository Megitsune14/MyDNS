use std::{
    net::IpAddr,
    sync::{Mutex, PoisonError},
};

use axum::extract::ws::Utf8Bytes;
use schemars::JsonSchema;
use serde::Serialize;
use tokio::{
    sync::broadcast,
    time::{Duration, Instant},
};

use crate::{
    dns::QueryEvent,
    model::{QueryAction, SyncStatus, Timestamp},
};

const BUFFER: usize = 256;
const MAX_QUERIES_PER_WINDOW: u32 = 100;
const WINDOW: Duration = Duration::from_secs(1);

#[derive(Serialize, JsonSchema)]
#[serde(tag = "type")]
pub enum LiveEvent<'a> {
    #[serde(rename = "query")]
    Query { data: LiveQuery<'a> },
    #[serde(rename = "rules:updated")]
    RulesUpdated,
    #[serde(rename = "blocklist:sync", rename_all = "camelCase")]
    BlocklistSync {
        status: SyncStatus,
        entry_count: usize,
    },
    #[serde(rename = "stats:tick")]
    StatsTick { total: i64, blocked: i64 },
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LiveQuery<'a> {
    timestamp: Timestamp,
    client_ip: IpAddr,
    domain: &'a str,
    action: QueryAction,
    block_reason: Option<&'static str>,
    response_time_ms: i64,
}

impl<'a> LiveQuery<'a> {
    pub fn new(event: &'a QueryEvent) -> Self {
        Self {
            timestamp: event.timestamp,
            client_ip: event.client,
            domain: &event.domain,
            action: event.action,
            block_reason: event.block_reason,
            response_time_ms: event.response_time_ms(),
        }
    }
}

struct Window {
    start: Instant,
    sent: u32,
}

pub struct LiveBus {
    sender: broadcast::Sender<Utf8Bytes>,
    window: Mutex<Window>,
}

impl Default for LiveBus {
    fn default() -> Self {
        Self {
            sender: broadcast::Sender::new(BUFFER),
            window: Mutex::new(Window {
                start: Instant::now(),
                sent: 0,
            }),
        }
    }
}

impl LiveBus {
    pub fn subscribe(&self) -> broadcast::Receiver<Utf8Bytes> {
        self.sender.subscribe()
    }

    pub fn publish(&self, event: &LiveEvent) {
        if self.sender.receiver_count() == 0 {
            return;
        }
        if let Ok(message) = serde_json::to_string(event) {
            let _ = self.sender.send(message.into());
        }
    }

    pub fn publish_query(&self, event: &QueryEvent) {
        if self.sender.receiver_count() > 0 && self.has_room() {
            self.publish(&LiveEvent::Query {
                data: LiveQuery::new(event),
            });
        }
    }

    fn has_room(&self) -> bool {
        let mut window = self.window.lock().unwrap_or_else(PoisonError::into_inner);
        if window.start.elapsed() >= WINDOW {
            *window = Window {
                start: Instant::now(),
                sent: 0,
            };
        }
        window.sent += 1;
        window.sent <= MAX_QUERIES_PER_WINDOW
    }
}
