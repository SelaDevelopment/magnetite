// How long packets of the game take to leave the server.

use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The bursts of one connection that have not left yet.
#[derive(Default)]
pub(crate) struct Flight(Mutex<VecDeque<Instant>>);

/// Travels with a burst and is dropped once it left.
pub struct Ticket(Arc<Flight>);

impl Flight {
    /// Notes a burst sent now.
    pub(crate) fn board(self: &Arc<Self>) -> Ticket {
        self.0.lock().push_back(Instant::now());
        Ticket(self.clone())
    }

    /// The age of the oldest burst.
    pub(crate) fn behind(&self) -> Duration {
        self.0
            .lock()
            .front()
            .map(Instant::elapsed)
            .unwrap_or_default()
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.0.0.lock().pop_front();
    }
}
