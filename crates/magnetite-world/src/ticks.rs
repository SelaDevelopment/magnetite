use std::collections::HashSet;
use std::ops::Deref;

/// A pending block or fluid tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledTick {
    /// Block position.
    pub pos: [i32; 3],
    /// Block or fluid registry id.
    pub kind: u32,
    /// Game time when it runs.
    pub due: i64,
    /// Lower runs first among ticks due together.
    pub priority: i8,
    /// Scheduling order among ticks due together.
    pub sub: i64,
}

// From this length on a search looks into a set.
const LONG: usize = 64;

/// The ticks that wait in a chunk.
#[derive(Debug, Clone, Default)]
pub struct TickList {
    list: Vec<ScheduledTick>,
    // Where a long list waits for what.
    waiting: Option<HashSet<([i32; 3], u32)>>,
}

impl TickList {
    /// True when a tick of a kind waits at a block.
    pub fn has(&self, pos: [i32; 3], kind: u32) -> bool {
        match &self.waiting {
            Some(waiting) => waiting.contains(&(pos, kind)),
            None => self.list.iter().any(|t| t.pos == pos && t.kind == kind),
        }
    }

    /// Adds a tick.
    pub fn push(&mut self, tick: ScheduledTick) {
        self.list.push(tick);
        match &mut self.waiting {
            Some(waiting) => {
                waiting.insert((tick.pos, tick.kind));
            }
            None => self.index(),
        }
    }

    /// Keeps the ticks a check wants to keep.
    pub fn retain(&mut self, mut keep: impl FnMut(&ScheduledTick) -> bool) {
        let waiting = &mut self.waiting;
        self.list.retain(|t| {
            let stays = keep(t);
            if !stays && let Some(waiting) = waiting {
                waiting.remove(&(t.pos, t.kind));
            }
            stays
        });
        if self.list.len() < LONG / 2 {
            self.waiting = None;
        }
    }

    fn index(&mut self) {
        if self.list.len() >= LONG {
            self.waiting = Some(self.list.iter().map(|t| (t.pos, t.kind)).collect());
        }
    }
}

impl Deref for TickList {
    type Target = [ScheduledTick];

    fn deref(&self) -> &[ScheduledTick] {
        &self.list
    }
}

impl From<Vec<ScheduledTick>> for TickList {
    fn from(list: Vec<ScheduledTick>) -> Self {
        let mut out = Self {
            list,
            waiting: None,
        };
        out.index();
        out
    }
}

impl From<TickList> for Vec<ScheduledTick> {
    fn from(ticks: TickList) -> Self {
        ticks.list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tick(n: i32) -> ScheduledTick {
        ScheduledTick {
            pos: [n & 15, n >> 8, (n >> 4) & 15],
            kind: (n % 3) as u32,
            due: i64::from(n),
            priority: 0,
            sub: i64::from(n),
        }
    }

    // Every tick of the list is found and nothing else is.
    fn check(ticks: &TickList, all: i32) {
        for n in 0..all {
            let t = tick(n);
            let waits = ticks.contains(&t);
            assert_eq!(ticks.has(t.pos, t.kind), waits, "{n}");
            assert!(!ticks.has(t.pos, 9));
        }
    }

    #[test]
    fn short_and_long_lists_know_what_waits() {
        let all = LONG as i32 * 6;
        let mut ticks = TickList::default();
        for n in 0..all {
            ticks.push(tick(n));
            if n % 50 == 0 {
                check(&ticks, all);
            }
        }
        assert!(ticks.iter().map(|t| t.sub).eq(0..i64::from(all)));
        check(&TickList::from(ticks.to_vec()), all);
        // Ticks leave in steps down to an empty list.
        for step in [2, 3, 5, 50, 1] {
            ticks.retain(|t| t.due % step != 0);
            check(&ticks, all);
            ticks.push(tick(all - 1));
            check(&ticks, all);
            ticks.retain(|t| t.due != i64::from(all) - 1);
        }
        assert!(ticks.is_empty());
    }

    #[test]
    fn a_chunk_full_of_ticks_is_searched_once_per_new_tick() {
        let mut ticks = TickList::default();
        let all = 16 * 16 * 384;
        for n in (0..all).chain(0..all) {
            let t = tick(n);
            if !ticks.has(t.pos, t.kind) {
                ticks.push(t);
            }
        }
        assert_eq!(ticks.len(), all as usize);
    }
}
