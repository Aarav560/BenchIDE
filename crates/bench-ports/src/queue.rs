use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// What a subscriber receives, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Data {
        at: Instant,
        bytes: Arc<[u8]>,
    },
    /// This subscriber was too slow and missed this many bytes. Parsers must resynchronise.
    Lost(usize),
    /// An upload has the port. Data stops until `Resumed`.
    Paused,
    Resumed,
    /// The port is gone. Nothing follows.
    Closed(String),
}

/// A bounded queue between the port thread and one subscriber. When full it drops the
/// oldest data, so a slow subscriber can never hold up the port or the others.
#[derive(Debug)]
pub(crate) struct Queue {
    state: Mutex<State>,
    ready: Condvar,
    capacity: usize,
}

#[derive(Debug, Default)]
struct State {
    events: VecDeque<Event>,
    bytes: usize,
    lost: usize,
    closed: bool,
}

impl Queue {
    pub fn new(capacity: usize) -> Self {
        Queue {
            state: Mutex::default(),
            ready: Condvar::new(),
            capacity,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // Nothing panics while holding this lock, so a poisoned state is still consistent.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn push(&self, event: Event) {
        let mut state = self.lock();
        if state.closed {
            return;
        }
        match &event {
            Event::Data { bytes, .. } => state.bytes += bytes.len(),
            Event::Closed(_) => state.closed = true,
            _ => {}
        }
        state.events.push_back(event);
        while state.bytes > self.capacity {
            // Only data is dropped: losing a `Paused` or `Closed` would confuse the subscriber.
            let Some(oldest) = state.events.iter().position(|e| matches!(e, Event::Data { .. })) else {
                break;
            };
            if let Some(Event::Data { bytes, .. }) = state.events.remove(oldest) {
                state.bytes -= bytes.len();
                state.lost += bytes.len();
            }
        }
        drop(state);
        self.ready.notify_one();
    }

    fn pop(&self, timeout: Duration) -> Option<Event> {
        let (mut state, _) = self
            .ready
            .wait_timeout_while(self.lock(), timeout, |s| s.events.is_empty() && s.lost == 0)
            .unwrap_or_else(PoisonError::into_inner);
        if state.lost > 0 {
            return Some(Event::Lost(std::mem::take(&mut state.lost)));
        }
        let event = state.events.pop_front()?;
        if let Event::Data { bytes, .. } = &event {
            state.bytes -= bytes.len();
        }
        Some(event)
    }
}

/// One listener on a port. Dropping it unsubscribes.
#[derive(Debug)]
pub struct Subscription {
    pub(crate) queue: Arc<Queue>,
}

impl Subscription {
    /// The next event, or `None` if nothing happened in time.
    pub fn next(&self, timeout: Duration) -> Option<Event> {
        self.queue.pop(timeout)
    }
}
