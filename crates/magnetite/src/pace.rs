// How often players get movement while packet plugins slow the tick down.

/// Milliseconds of a tick that make movement rarer.
const LATE: f32 = 45.0;
/// Milliseconds of a tick that make it more frequent again.
const RELAXED: f32 = 35.0;
// Ticks between two looks at a late tick.
const STEP: u64 = 20;
// Ticks the tick must stay fast before movement gets more frequent.
const CALM: u64 = 200;
// Players move every second tick anyway. A far turn is always a near turn too.
const EVERY: [Every; 4] = [
    Every { near: 1, far: 1 },
    Every { near: 3, far: 6 },
    Every { near: 4, far: 12 },
    Every { near: 5, far: 20 },
];

/// Ticks between two movement updates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Every {
    /// In the chunks around a player.
    pub near: u64,
    /// In all other chunks.
    pub far: u64,
}

/// The ticks between two movement updates of a player whose packets plugins read.
#[derive(Default)]
pub(crate) struct Stretch {
    level: usize,
    // The last tick that was too slow for a lower level.
    busy: u64,
}

impl Stretch {
    /// Ticks between two movement updates.
    pub fn every(&self) -> Every {
        EVERY[self.level]
    }

    /// Looks at the smoothed tick time. True when movement gets rarer than normal now.
    pub fn look(&mut self, tick: u64, mspt: f32, hooked: bool) -> bool {
        if !hooked {
            self.level = 0;
            return false;
        }
        if mspt > RELAXED {
            self.busy = tick;
        }
        if !tick.is_multiple_of(STEP) {
            return false;
        }
        if mspt > LATE {
            self.level = (self.level + 1).min(EVERY.len() - 1);
            return self.level == 1;
        }
        if self.level > 0 && tick >= self.busy + CALM {
            self.level -= 1;
            self.busy = tick;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_far_turn_is_a_near_turn() {
        assert!(EVERY.iter().all(|e| e.far.is_multiple_of(e.near)));
    }

    #[test]
    fn movement_gets_rare_fast_and_frequent_slowly() {
        let mut s = Stretch::default();
        let mut run = |ticks: std::ops::RangeInclusive<u64>, mspt: f32, hooked: bool| {
            let told = ticks.filter(|&t| s.look(t, mspt, hooked)).count();
            (told, s.every().near)
        };
        assert_eq!(run(1..=100, 30.0, true), (0, 1));
        assert_eq!(run(101..=120, 60.0, true), (1, 3));
        assert_eq!(run(121..=400, 60.0, true), (0, 5));
        // Between the limits nothing changes.
        assert_eq!(run(401..=900, 40.0, true), (0, 5));
        assert_eq!(run(901..=1080, 30.0, true), (0, 5));
        assert_eq!(run(1081..=1100, 30.0, true), (0, 4));
        assert_eq!(run(1101..=1500, 30.0, true), (0, 1));
        assert_eq!(run(1501..=1520, 60.0, true), (1, 3));
        assert_eq!(run(1521..=1521, 60.0, false), (0, 1));
    }
}
