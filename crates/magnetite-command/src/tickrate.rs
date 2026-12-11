use crate::outbox::Outbox;
use magnetite_protocol::packets::play::{TickingState, TickingStep};
use std::time::Instant;

/// Tick rate, freeze, step and sprint state, like vanilla ServerTickRateManager.
#[derive(Debug, Clone)]
pub struct TickState {
    /// Target ticks per second.
    pub rate: f32,
    /// Whether the game is frozen.
    pub frozen: bool,
    /// Ticks to run while frozen.
    pub steps: i32,
    /// Whether game elements run this tick.
    pub runs: bool,
    sprint_left: i64,
    sprint_total: i64,
    sprint_spent_ns: u128,
    sprint_started: Option<Instant>,
    was_frozen: bool,
    /// Packets to send.
    pub out: Outbox,
    /// Sprint reports waiting for the game, ticks per second and milliseconds per tick.
    pub reports: Vec<(i32, String)>,
}

impl Default for TickState {
    fn default() -> Self {
        Self {
            rate: 20.0,
            frozen: false,
            steps: 0,
            runs: true,
            sprint_left: 0,
            sprint_total: 0,
            sprint_spent_ns: 0,
            sprint_started: None,
            was_frozen: false,
            out: Outbox::default(),
            reports: Vec::new(),
        }
    }
}

impl TickState {
    /// Nanoseconds in one tick at the current rate.
    pub fn nanos_per_tick(&self) -> u64 {
        (1.0e9 / self.rate as f64) as u64
    }

    /// Whether a sprint is running.
    pub fn sprinting(&self) -> bool {
        self.sprint_total > 0
    }

    /// Packet for the frozen state.
    pub fn state_packet(&self) -> TickingState {
        TickingState {
            tick_rate: self.rate,
            frozen: self.frozen,
        }
    }

    /// Packet for the step count.
    pub fn step_packet(&self) -> TickingStep {
        TickingStep { steps: self.steps }
    }

    fn send_state(&mut self) {
        let p = self.state_packet();
        self.out.broadcast(&p);
    }

    fn send_steps(&mut self) {
        let p = self.step_packet();
        self.out.broadcast(&p);
    }

    /// Sets the rate, at least one tick per second.
    pub fn set_rate(&mut self, rate: f32) {
        self.rate = rate.max(1.0);
        self.send_state();
    }

    /// Freezes or unfreezes.
    pub fn set_frozen(&mut self, f: bool) {
        self.frozen = f;
        self.send_state();
    }

    /// Runs ticks while frozen, false when not frozen.
    pub fn step(&mut self, ticks: i32) -> bool {
        if !self.frozen {
            return false;
        }
        self.steps = ticks;
        self.send_steps();
        true
    }

    /// Stops stepping, false when not stepping.
    pub fn stop_step(&mut self) -> bool {
        if self.steps > 0 {
            self.steps = 0;
            self.send_steps();
            true
        } else {
            false
        }
    }

    /// Starts a sprint, true when it interrupted another.
    pub fn start_sprint(&mut self, ticks: i32) -> bool {
        let interrupted = self.sprint_left > 0;
        self.sprint_spent_ns = 0;
        self.sprint_total = ticks as i64;
        self.sprint_left = ticks as i64;
        self.was_frozen = self.frozen;
        self.set_frozen(false);
        interrupted
    }

    /// Stops a sprint, false when none runs.
    pub fn stop_sprint(&mut self) -> bool {
        if self.sprint_left > 0 {
            self.finish_sprint();
            true
        } else {
            false
        }
    }

    fn finish_sprint(&mut self) {
        let done = self.sprint_total - self.sprint_left;
        let ms = (self.sprint_spent_ns.max(1) as f64) / 1.0e6;
        let per_second = (1000.0 * done as f64 / ms) as i32;
        let per_tick = if done == 0 {
            1000.0 / self.rate as f64
        } else {
            ms / done as f64
        };
        self.sprint_total = 0;
        self.sprint_spent_ns = 0;
        self.sprint_left = 0;
        self.reports.push((per_second, format!("{per_tick:.2}")));
        let f = self.was_frozen;
        self.set_frozen(f);
    }

    /// Called at the start of every tick, true when the tick should run without waiting.
    pub fn begin_tick(&mut self) -> bool {
        self.runs = !self.frozen || self.steps > 0;
        if self.steps > 0 {
            self.steps -= 1;
        }
        if !self.runs {
            return false;
        }
        if self.sprint_left > 0 {
            self.sprint_started = Some(Instant::now());
            self.sprint_left -= 1;
            return true;
        }
        if self.sprint_total > 0 {
            self.finish_sprint();
        }
        false
    }

    /// Called at the end of every tick.
    pub fn end_tick(&mut self) {
        if let Some(s) = self.sprint_started.take() {
            self.sprint_spent_ns += s.elapsed().as_nanos();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rate_changes_tick_length() {
        let mut t = TickState::default();
        assert_eq!(t.nanos_per_tick(), 50_000_000);
        t.set_rate(100.0);
        assert_eq!(t.nanos_per_tick(), 10_000_000);
        t.set_rate(0.1);
        assert_eq!(t.rate, 1.0);
    }

    #[test]
    fn freeze_and_step() {
        let mut t = TickState::default();
        assert!(!t.step(2));
        t.set_frozen(true);
        assert!(!t.begin_tick());
        assert!(!t.runs);
        assert!(t.step(2));
        t.begin_tick();
        assert!(t.runs);
        t.begin_tick();
        assert!(t.runs);
        t.begin_tick();
        assert!(!t.runs);
    }

    #[test]
    fn sprint_reports_and_restores_freeze() {
        let mut t = TickState::default();
        t.set_frozen(true);
        assert!(!t.start_sprint(2));
        assert!(!t.frozen);
        assert!(t.begin_tick());
        t.end_tick();
        assert!(t.begin_tick());
        t.end_tick();
        assert!(!t.begin_tick());
        assert!(t.frozen);
        assert_eq!(t.reports.len(), 1);
    }
}
