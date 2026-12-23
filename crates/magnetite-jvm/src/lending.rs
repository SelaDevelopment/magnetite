use crossbeam::queue::SegQueue;
use parking_lot::{Condvar, Mutex};
use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

struct Job {
    run: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    done: AtomicBool,
    waiter: Thread,
}

struct JobPtr(*const Job);

// Safe because the job outlives its queue entry.
unsafe impl Send for JobPtr {}

/// Longest wait for the other tiles to stand still.
const PAUSE_LIMIT: Duration = Duration::from_millis(100);

thread_local! {
    // True while this thread runs the code of a tile.
    static IN_TILE: Cell<bool> = const { Cell::new(false) };
}

#[derive(Default)]
struct Gate {
    // Threads that run tile code and do not wait for a job.
    running: usize,
    // True while tiles must stand still.
    paused: bool,
    // True after a pause of the current job ran out of time.
    gave_up: bool,
}

/// Runs work from tile workers on the Server thread while the worker waits.
#[derive(Default)]
pub struct Lending {
    queue: SegQueue<JobPtr>,
    lock: Mutex<()>,
    wake: Condvar,
    busy_ns: AtomicU64,
    // Time the Server thread had no job to serve.
    idle_ns: AtomicU64,
    jobs: AtomicU64,
    // Time the lending threads waited.
    waited_ns: AtomicU64,
    gate: Mutex<Gate>,
    moved: Condvar,
}

/// Counts this thread as running a tile until it drops.
pub struct TileGuard<'a>(Option<&'a Lending>);

impl Drop for TileGuard<'_> {
    fn drop(&mut self) {
        if let Some(l) = self.0 {
            IN_TILE.with(|t| t.set(false));
            l.leave();
        }
    }
}

impl Lending {
    /// Starts a tile on this thread.
    pub fn tile(&self) -> TileGuard<'_> {
        // A thread that took a second tile while it waits in the first counts once.
        if IN_TILE.with(|t| t.replace(true)) {
            return TileGuard(None);
        }
        self.join();
        TileGuard(Some(self))
    }

    fn join(&self) {
        let mut g = self.gate.lock();
        while g.paused {
            self.moved.wait(&mut g);
        }
        g.running += 1;
    }

    fn leave(&self) {
        let mut g = self.gate.lock();
        g.running -= 1;
        if g.paused && g.running == 0 {
            self.moved.notify_all();
        }
    }

    /// Stops every tile until the job the Server thread runs now ends. False when one did not stop in time.
    pub fn pause(&self) -> bool {
        let mut g = self.gate.lock();
        if g.paused || g.gave_up {
            return g.paused;
        }
        g.paused = true;
        let until = Instant::now() + PAUSE_LIMIT;
        while g.running > 0 {
            if self.moved.wait_until(&mut g, until).timed_out() && g.running > 0 {
                g.paused = false;
                g.gave_up = true;
                self.moved.notify_all();
                return false;
            }
        }
        true
    }

    // Lets the tiles go on after a job.
    fn resume(&self) {
        let mut g = self.gate.lock();
        g.gave_up = false;
        if g.paused {
            g.paused = false;
            self.moved.notify_all();
        }
    }

    /// Runs the closure on the Server thread and returns its result. None if it panicked.
    pub fn lend<R: Send>(&self, f: impl FnOnce() -> R + Send) -> Option<R> {
        let mut out = None;
        let start = Instant::now();
        {
            let slot = &mut out;
            let job: Box<dyn FnOnce() + Send + '_> = Box::new(move || *slot = Some(f()));
            // Safe because this thread blocks below until the Server thread has run the job.
            let job: Box<dyn FnOnce() + Send + 'static> = unsafe { std::mem::transmute(job) };
            let job = Job {
                run: Mutex::new(Some(job)),
                done: AtomicBool::new(false),
                waiter: thread::current(),
            };
            let in_tile = IN_TILE.with(Cell::get);
            if in_tile {
                self.leave();
            }
            self.queue.push(JobPtr(&job));
            self.notify();
            while !job.done.load(Ordering::Acquire) {
                thread::park();
            }
            if in_tile {
                self.join();
            }
        }
        self.jobs.fetch_add(1, Ordering::Relaxed);
        self.waited_ns
            .fetch_add(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
        out
    }

    /// Jobs lent since the last call and the nanoseconds their threads waited.
    pub fn take_handoffs(&self) -> (u64, u64) {
        let take = |n: &AtomicU64| n.swap(0, Ordering::Relaxed);
        (take(&self.jobs), take(&self.waited_ns))
    }

    /// Nanoseconds the Server thread waited for jobs since the last call.
    pub fn take_idle_ns(&self) -> u64 {
        self.idle_ns.swap(0, Ordering::Relaxed)
    }

    /// Nanoseconds spent running lent jobs since the last call.
    pub fn take_busy_ns(&self) -> u64 {
        self.busy_ns.swap(0, Ordering::Relaxed)
    }

    /// Wakes the Server thread.
    pub fn notify(&self) {
        let _g = self.lock.lock();
        self.wake.notify_one();
    }

    /// Serves jobs until the flag is set and the queue is empty. Runs on the Server thread.
    pub fn serve_until(&self, done: &AtomicBool) {
        let entered = Instant::now();
        let mut worked = Duration::ZERO;
        loop {
            while let Some(JobPtr(p)) = self.queue.pop() {
                let job = unsafe { &*p };
                if let Some(f) = job.run.lock().take() {
                    let start = Instant::now();
                    let _ = catch_unwind(AssertUnwindSafe(f));
                    self.resume();
                    let took = start.elapsed();
                    worked += took;
                    self.busy_ns
                        .fetch_add(took.as_nanos() as u64, Ordering::Relaxed);
                }
                let waiter = job.waiter.clone();
                job.done.store(true, Ordering::Release);
                waiter.unpark();
            }
            if done.load(Ordering::Acquire) && self.queue.is_empty() {
                let idle = entered.elapsed().saturating_sub(worked);
                self.idle_ns
                    .fetch_add(idle.as_nanos() as u64, Ordering::Relaxed);
                return;
            }
            let mut g = self.lock.lock();
            if self.queue.is_empty() && !done.load(Ordering::Acquire) {
                self.wake.wait_for(&mut g, Duration::from_millis(5));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn jobs_run_on_the_serving_thread() {
        let lending = Arc::new(Lending::default());
        let done = Arc::new(AtomicBool::new(false));
        let server = thread::current().id();
        let hits = Arc::new(AtomicUsize::new(0));
        let workers: Vec<_> = (0..8)
            .map(|i| {
                let (l, h) = (lending.clone(), hits.clone());
                thread::spawn(move || {
                    for j in 0..200 {
                        let local = i * 1000 + j;
                        let r = l.lend(|| {
                            h.fetch_add(1, Ordering::Relaxed);
                            (thread::current().id(), local * 2)
                        });
                        let (ran_on, value) = r.unwrap();
                        assert_eq!(value, local * 2);
                        assert_eq!(ran_on, server, "job ran on the serving thread");
                    }
                })
            })
            .collect();
        let d = done.clone();
        let l = lending.clone();
        let stopper = thread::spawn(move || {
            for w in workers {
                w.join().unwrap();
            }
            d.store(true, Ordering::Release);
            l.notify();
        });
        lending.serve_until(&done);
        stopper.join().unwrap();
        assert_eq!(hits.load(Ordering::Relaxed), 1600);
        let (jobs, waited) = lending.take_handoffs();
        assert_eq!(jobs, 1600);
        assert!(waited > 0 && lending.take_idle_ns() > 0);
        assert_eq!(lending.take_handoffs(), (0, 0));
    }

    #[test]
    fn a_pause_stops_the_other_tiles_until_the_job_ends() {
        let lending = Arc::new(Lending::default());
        let done = Arc::new(AtomicBool::new(false));
        let steps = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let busy: Vec<_> = (0..3)
            .map(|_| {
                let (l, n, s) = (lending.clone(), steps.clone(), stop.clone());
                thread::spawn(move || {
                    while !s.load(Ordering::Relaxed) {
                        let _t = l.tile();
                        n.fetch_add(1, Ordering::Relaxed);
                    }
                })
            })
            .collect();
        let (l, n, s, d) = (lending.clone(), steps.clone(), stop.clone(), done.clone());
        let asking = thread::spawn(move || {
            let mut still = true;
            for _ in 0..20 {
                let _t = l.tile();
                still &= l
                    .lend(|| {
                        assert!(l.pause());
                        let before = n.load(Ordering::Relaxed);
                        thread::sleep(Duration::from_millis(1));
                        l.pause() && before == n.load(Ordering::Relaxed)
                    })
                    .unwrap();
            }
            s.store(true, Ordering::Relaxed);
            for b in busy {
                b.join().unwrap();
            }
            d.store(true, Ordering::Release);
            l.notify();
            still
        });
        lending.serve_until(&done);
        assert!(asking.join().unwrap(), "no tile moved during a pause");
        assert!(steps.load(Ordering::Relaxed) > 0);
    }

    #[test]
    fn a_pause_gives_up_on_a_tile_that_never_stops() {
        let lending = Arc::new(Lending::default());
        let done = Arc::new(AtomicBool::new(false));
        let (l, d) = (lending.clone(), done.clone());
        let hold = Arc::new(AtomicBool::new(true));
        let h = hold.clone();
        let other = lending.clone();
        let stuck = thread::spawn(move || {
            let _t = other.tile();
            while h.load(Ordering::Relaxed) {
                thread::yield_now();
            }
        });
        while lending.gate.lock().running == 0 {
            thread::yield_now();
        }
        let asking = thread::spawn(move || {
            let _t = l.tile();
            let first = l.lend(|| (l.pause(), l.pause())).unwrap();
            hold.store(false, Ordering::Relaxed);
            stuck.join().unwrap();
            let second = l.lend(|| l.pause()).unwrap();
            d.store(true, Ordering::Release);
            l.notify();
            (first, second)
        });
        lending.serve_until(&done);
        assert_eq!(asking.join().unwrap(), ((false, false), true));
    }
}
