use magnetite_api::plugin::PluginId;
use magnetite_api::tick::ExecutionContext;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Slot {
    server: AtomicU64,
    inline: AtomicU64,
    last_server: AtomicU64,
    last_inline: AtomicU64,
    avg_server: AtomicU64,
}

/// Time each plugin spends in listeners and tasks, split by thread and rolled once per tick.
#[derive(Default)]
pub struct Timing {
    slots: RwLock<HashMap<PluginId, Arc<Slot>>>,
}

/// Times of one plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Times {
    /// Server thread time in the last tick.
    pub server_last: Duration,
    /// Moving average of Server thread time per tick.
    pub server_avg: Duration,
    /// Tile worker time in the last tick, summed over workers.
    pub inline_last: Duration,
}

impl Timing {
    fn slot(&self, plugin: PluginId) -> Arc<Slot> {
        if let Some(s) = self.slots.read().get(&plugin) {
            return s.clone();
        }
        self.slots.write().entry(plugin).or_default().clone()
    }

    /// Runs plugin code and charges its time to the thread it ran on.
    pub fn measure<R>(&self, plugin: PluginId, exec: ExecutionContext, f: impl FnOnce() -> R) -> R {
        let start = Instant::now();
        let r = f();
        let ns = start.elapsed().as_nanos() as u64;
        let slot = self.slot(plugin);
        match exec {
            ExecutionContext::Tile { lent: false, .. } => {
                slot.inline.fetch_add(ns, Ordering::Relaxed);
            }
            ExecutionContext::Async | ExecutionContext::Network | ExecutionContext::Foreign => {}
            _ => {
                slot.server.fetch_add(ns, Ordering::Relaxed);
            }
        }
        r
    }

    /// Closes the tick, keeping its totals as the last tick values.
    pub fn roll(&self) {
        for s in self.slots.read().values() {
            let server = s.server.swap(0, Ordering::Relaxed);
            s.last_server.store(server, Ordering::Relaxed);
            s.last_inline
                .store(s.inline.swap(0, Ordering::Relaxed), Ordering::Relaxed);
            // Twenty tick moving average, like the tick time of the server.
            let avg = s.avg_server.load(Ordering::Relaxed);
            let next = (avg as f64 * 0.95 + server as f64 * 0.05) as u64;
            s.avg_server.store(next, Ordering::Relaxed);
        }
    }

    /// Times of a plugin, zero before its code first ran.
    pub fn times(&self, plugin: PluginId) -> Times {
        let Some(s) = self.slots.read().get(&plugin).cloned() else {
            return Times::default();
        };
        Times {
            server_last: Duration::from_nanos(s.last_server.load(Ordering::Relaxed)),
            server_avg: Duration::from_nanos(s.avg_server.load(Ordering::Relaxed)),
            inline_last: Duration::from_nanos(s.last_inline.load(Ordering::Relaxed)),
        }
    }

    /// Forgets a plugin.
    pub fn remove(&self, plugin: PluginId) {
        self.slots.write().remove(&plugin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_goes_to_the_thread_it_ran_on() {
        let t = Timing::default();
        let p = PluginId::from_raw(1);
        let spin = || std::thread::sleep(Duration::from_millis(2));
        t.measure(p, ExecutionContext::MainWindow, spin);
        t.measure(p, ExecutionContext::Async, spin);
        assert_eq!(t.times(p), Times::default());
        t.roll();
        let a = t.times(p);
        assert!(a.server_last >= Duration::from_millis(2));
        assert_eq!(a.inline_last, Duration::ZERO);
        assert!(a.server_avg > Duration::ZERO && a.server_avg < a.server_last);
        t.roll();
        assert_eq!(t.times(p).server_last, Duration::ZERO);
        t.remove(p);
        assert_eq!(t.times(p), Times::default());
    }
}
