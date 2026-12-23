use std::sync::atomic::{AtomicU32, Ordering};

// Batches on their way once the client confirmed its first one.
const MOST_OPEN: u32 = 10;
const FIRST_RATE: f32 = 9.0;

/// Paces the chunks of one client by the batches it confirms.
#[derive(Debug)]
pub struct ChunkPace {
    rate: AtomicU32,
    open: AtomicU32,
    most: AtomicU32,
}

impl Default for ChunkPace {
    fn default() -> Self {
        Self {
            rate: AtomicU32::new(FIRST_RATE.to_bits()),
            open: AtomicU32::new(0),
            most: AtomicU32::new(1),
        }
    }
}

impl ChunkPace {
    /// The pace of a link without a client that could confirm batches.
    pub fn unlimited() -> Self {
        Self {
            most: AtomicU32::new(u32::MAX),
            ..Self::default()
        }
    }

    /// Chunks per tick the client asked for.
    pub fn rate(&self) -> f32 {
        f32::from_bits(self.rate.load(Ordering::Relaxed))
    }

    /// True while the client takes another batch.
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Relaxed) < self.most.load(Ordering::Relaxed)
    }

    /// Counts a batch that goes out.
    pub fn sent(&self) {
        self.open.fetch_add(1, Ordering::Relaxed);
    }

    /// Takes the answer of the client to a batch.
    pub fn confirmed(&self, rate: f32) {
        let rate = if rate.is_finite() {
            rate.clamp(0.01, 64.0)
        } else {
            FIRST_RATE
        };
        self.rate.store(rate.to_bits(), Ordering::Relaxed);
        self.most.fetch_max(MOST_OPEN, Ordering::Relaxed);
        // A client can confirm more than it got.
        let _ = self
            .open
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_batch_waits_for_the_first_answer_and_ten_after_it() {
        let pace = ChunkPace::default();
        assert_eq!(pace.rate(), 9.0);
        assert!(pace.is_open());
        pace.sent();
        assert!(!pace.is_open());
        pace.confirmed(200.0);
        assert_eq!(pace.rate(), 64.0);
        for _ in 0..10 {
            assert!(pace.is_open());
            pace.sent();
        }
        assert!(!pace.is_open());
        pace.confirmed(f32::NAN);
        assert!(pace.is_open());
        assert_eq!(pace.rate(), 9.0);
    }

    #[test]
    fn extra_answers_give_no_extra_batches() {
        let pace = ChunkPace::default();
        for _ in 0..5 {
            pace.confirmed(0.0);
        }
        assert_eq!(pace.rate(), 0.01);
        for _ in 0..10 {
            pace.sent();
        }
        assert!(!pace.is_open());
    }
}
