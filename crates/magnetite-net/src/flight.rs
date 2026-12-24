// How long packets of the game take to leave the server.

use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

/// The bursts of one connection that have not left yet.
#[derive(Default)]
pub(crate) struct Flight(Mutex<VecDeque<Instant>>);

/// Travels with packets and is dropped once they left.
pub struct Ticket(Load);

enum Load {
    Burst(Arc<Flight>),
    Answer(Answers, usize),
}

/// Bytes of answers to a client that have not left yet.
#[derive(Default, Clone)]
pub(crate) struct Answers(Arc<AtomicUsize>);

// Most bytes of answers that wait for the client.
const MAX_ANSWERS: usize = 256 * 1024;
// What an answer takes besides its bytes.
const ANSWER_ROOM: usize = 128;

impl Answers {
    /// Notes an answer of so many bytes.
    pub(crate) fn board(&self, bytes: usize) -> Ticket {
        let size = bytes + ANSWER_ROOM;
        self.0.fetch_add(size, Ordering::Relaxed);
        Ticket(Load::Answer(self.clone(), size))
    }

    /// Whether the client asks for more than it reads.
    pub(crate) fn is_full(&self) -> bool {
        self.0.load(Ordering::Relaxed) > MAX_ANSWERS
    }
}

impl Flight {
    /// Notes a burst sent now.
    pub(crate) fn board(self: &Arc<Self>) -> Ticket {
        self.0.lock().push_back(Instant::now());
        Ticket(Load::Burst(self.clone()))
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
        match &self.0 {
            Load::Burst(flight) => {
                flight.0.lock().pop_front();
            }
            Load::Answer(answers, size) => {
                answers.0.fetch_sub(*size, Ordering::Relaxed);
            }
        }
    }
}
