use crossbeam::queue::SegQueue;
use parking_lot::{Condvar, Mutex};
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

// Safe because the job outlives its queue entry, the worker waits until it is done.
unsafe impl Send for JobPtr {}

/// Runs work from tile workers on the Server thread while the worker waits.
#[derive(Default)]
pub struct Lending {
    queue: SegQueue<JobPtr>,
    lock: Mutex<()>,
    wake: Condvar,
    busy_ns: AtomicU64,
}

impl Lending {
    /// Runs the closure on the Server thread and returns its result. None if it panicked.
    pub fn lend<R: Send>(&self, f: impl FnOnce() -> R + Send) -> Option<R> {
        let mut out = None;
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
            self.queue.push(JobPtr(&job));
            self.notify();
            while !job.done.load(Ordering::Acquire) {
                thread::park();
            }
        }
        out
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
        loop {
            while let Some(JobPtr(p)) = self.queue.pop() {
                let job = unsafe { &*p };
                if let Some(f) = job.run.lock().take() {
                    let start = Instant::now();
                    let _ = catch_unwind(AssertUnwindSafe(f));
                    self.busy_ns
                        .fetch_add(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
                }
                let waiter = job.waiter.clone();
                job.done.store(true, Ordering::Release);
                waiter.unpark();
            }
            if done.load(Ordering::Acquire) && self.queue.is_empty() {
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
    }
}
