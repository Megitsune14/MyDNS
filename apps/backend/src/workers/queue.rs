use std::{
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    task::{Context, Poll, Waker},
};

use super::journal::Frame;
use crate::{
    dns::{QueryEvent, QuerySink},
    live::LiveBus,
};

/// Queries kept in memory while the disk is slow.
const MAX_BYTES: u64 = 256 << 10;

#[derive(Default)]
struct State {
    frame: Frame,
    waiting: Vec<Waker>,
    closed: bool,
}

/// The bounded queue between the DNS engine and the journal. The engine writes
/// events directly in the format of the journal: passing them one by one to
/// another thread costs more than answering the query.
pub struct QueryQueue {
    state: Mutex<State>,
    filled: Condvar,
    live: Arc<LiveBus>,
}

impl QueryQueue {
    pub fn new(live: Arc<LiveBus>) -> Self {
        Self {
            state: Mutex::default(),
            filled: Condvar::new(),
            live,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Swaps `frame` with everything queued. Blocks until there is something,
    /// and returns false once the queue is closed and empty.
    pub(super) fn take(&self, frame: &mut Frame) -> bool {
        frame.clear();
        let mut state = self.state();
        while state.frame.is_empty() && !state.closed {
            state = self
                .filled
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        std::mem::swap(&mut state.frame, frame);
        let waiting = std::mem::take(&mut state.waiting);
        drop(state);
        waiting.into_iter().for_each(Waker::wake);
        !frame.is_empty()
    }

    /// Later events are ignored: call it once the DNS server has stopped.
    pub(super) fn close(&self) {
        let mut state = self.state();
        state.closed = true;
        let waiting = std::mem::take(&mut state.waiting);
        drop(state);
        self.filled.notify_one();
        waiting.into_iter().for_each(Waker::wake);
    }

    pub(super) fn is_closed(&self) -> bool {
        self.state().closed
    }
}

impl QuerySink for QueryQueue {
    fn poll_record(&self, event: &QueryEvent, context: &mut Context<'_>) -> Poll<()> {
        let mut state = self.state();
        if state.closed {
            return Poll::Ready(());
        }
        if state.frame.len() >= MAX_BYTES {
            state.waiting.push(context.waker().clone());
            return Poll::Pending;
        }
        let was_empty = state.frame.is_empty();
        state.frame.push(event);
        drop(state);
        if was_empty {
            self.filled.notify_one();
        }
        if event.logged {
            self.live.publish_query(event);
        }
        Poll::Ready(())
    }
}
