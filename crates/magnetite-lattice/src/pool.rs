// Worker threads for the parallel work of a tick.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant};

type Task<'a> = dyn Fn(usize) + Sync + 'a;

// How long a worker without work looks for more before it sleeps.
const LOOK: Duration = Duration::from_micros(20);
// Workers that each worker wakes when it finds work for more.
const WAKES: usize = 2;

thread_local! {
    static WORKER: RefCell<Option<(Arc<Shared>, usize)>> = const { RefCell::new(None) };
    // Nanoseconds this thread waited for other workers.
    static WAITED: Cell<u64> = const { Cell::new(0) };
}

/// Nanoseconds the calling thread waited for workers since the last call.
pub fn take_waited_ns() -> u64 {
    WAITED.replace(0)
}

// Adds the time a worker spends on a job until it drops.
struct Busy<'a> {
    total: &'a AtomicU64,
    start: Instant,
    waited: u64,
}

impl<'a> Busy<'a> {
    fn new(total: &'a AtomicU64) -> Self {
        Self {
            total,
            start: Instant::now(),
            waited: WAITED.get(),
        }
    }
}

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        let waited = WAITED.get().saturating_sub(self.waited);
        let worked = (self.start.elapsed().as_nanos() as u64).saturating_sub(waited);
        self.total.fetch_add(worked, Ordering::Relaxed);
    }
}

// A lock that never yields the core while it waits.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

// One call for every index below a count.
struct Job {
    run: *const Task<'static>,
    count: usize,
    next: AtomicUsize,
    left: AtomicUsize,
    failed: Mutex<Option<Box<dyn Any + Send>>>,
    owner: Thread,
}

// Safe because the function is Sync and outlives every call.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    // Indexes that nobody took yet.
    fn open(&self) -> usize {
        self.count.saturating_sub(self.next.load(Ordering::Relaxed))
    }

    // Takes indexes until none are left.
    fn work(&self, mut busy: Option<Busy<'_>>) {
        while self.open() > 0 {
            let i = self.next.fetch_add(1, Ordering::Relaxed);
            if i >= self.count {
                return;
            }
            // Safe because the owner waits for every index that was taken.
            let run = unsafe { &*self.run };
            if let Err(e) = catch_unwind(AssertUnwindSafe(|| run(i))) {
                lock(&self.failed).get_or_insert(e);
            }
            // The owner may look at the time as soon as the last call counts as done.
            if self.open() == 0 {
                drop(busy.take());
            }
            if self.left.fetch_sub(1, Ordering::AcqRel) == 1 {
                self.owner.unpark();
            }
        }
    }

    // Waits for every call and passes the first panic on.
    fn finish(&self) {
        if self.left.load(Ordering::Acquire) > 0 {
            let start = Instant::now();
            while self.left.load(Ordering::Acquire) > 0 {
                std::thread::park();
            }
            WAITED.set(WAITED.get() + start.elapsed().as_nanos() as u64);
        }
        if let Some(e) = lock(&self.failed).take() {
            resume_unwind(e);
        }
    }
}

#[derive(Default)]
struct State {
    jobs: Vec<Arc<Job>>,
    idle: Vec<usize>,
    stop: bool,
}

// Where a worker sleeps.
#[derive(Default)]
struct Bed {
    thread: OnceLock<Thread>,
    awake: AtomicBool,
}

struct Shared {
    state: Mutex<State>,
    // Counts the jobs that were added.
    version: AtomicU64,
    beds: Vec<Bed>,
    // Nanoseconds the workers worked.
    busy: AtomicU64,
}

impl Shared {
    // Adds a job for the workers.
    fn add(&self, count: usize, run: &Task<'_>) -> Arc<Job> {
        // Safe because finish waits for the last call before the function goes away.
        let run = unsafe { std::mem::transmute::<*const Task<'_>, *const Task<'static>>(run) };
        let job = Arc::new(Job {
            run,
            count,
            next: AtomicUsize::new(0),
            left: AtomicUsize::new(count),
            failed: Mutex::new(None),
            owner: std::thread::current(),
        });
        lock(&self.state).jobs.push(job.clone());
        self.version.fetch_add(1, Ordering::Release);
        self.wake(count.min(WAKES));
        job
    }

    fn wake(&self, count: usize) {
        if count == 0 {
            return;
        }
        let ids: Vec<usize> = {
            let mut s = lock(&self.state);
            let from = s.idle.len().saturating_sub(count);
            s.idle.split_off(from)
        };
        for id in ids {
            let bed = &self.beds[id];
            bed.awake.store(true, Ordering::Release);
            if let Some(t) = bed.thread.get() {
                t.unpark();
            }
        }
    }

    // The newest job with work left.
    fn job(&self) -> Option<Arc<Job>> {
        let mut s = lock(&self.state);
        s.jobs.retain(|j| j.open() > 0);
        s.jobs.last().cloned()
    }

    // Sleeps until there is work. False once the pool stops.
    fn sleep(&self, me: usize) -> bool {
        let bed = &self.beds[me];
        {
            let mut s = lock(&self.state);
            if s.stop {
                return false;
            }
            if s.jobs.iter().any(|j| j.open() > 0) {
                return true;
            }
            bed.awake.store(false, Ordering::Relaxed);
            s.idle.push(me);
        }
        while !bed.awake.load(Ordering::Acquire) {
            std::thread::park();
        }
        true
    }

    fn serve(self: Arc<Self>, me: usize) {
        let _ = self.beds[me].thread.set(std::thread::current());
        WORKER.set(Some((self.clone(), me)));
        loop {
            let seen = self.version.load(Ordering::Acquire);
            if let Some(job) = self.job() {
                self.wake(job.open().saturating_sub(1).min(WAKES));
                job.work(Some(Busy::new(&self.busy)));
                continue;
            }
            let start = Instant::now();
            while self.version.load(Ordering::Acquire) == seen && start.elapsed() < LOOK {
                std::hint::spin_loop();
            }
            if self.version.load(Ordering::Acquire) == seen && !self.sleep(me) {
                return;
            }
        }
    }
}

/// Threads that share the parallel work of a tick.
pub struct Pool {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    /// Starts the workers. Each one calls start first.
    pub fn new(threads: usize, name: &str, start: fn()) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::default(),
            version: AtomicU64::new(0),
            beds: (0..threads.max(1)).map(|_| Bed::default()).collect(),
            busy: AtomicU64::new(0),
        });
        let mut pool = Self {
            shared: shared.clone(),
            threads: Vec::new(),
        };
        for i in 0..shared.beds.len() {
            let shared = shared.clone();
            let thread = std::thread::Builder::new().name(format!("{name}-{i}"));
            pool.threads.push(thread.spawn(move || {
                start();
                shared.serve(i);
            })?);
        }
        Ok(pool)
    }

    /// Worker threads.
    pub fn threads(&self) -> usize {
        self.shared.beds.len()
    }

    /// Nanoseconds the workers worked since the last call.
    pub fn take_busy_ns(&self) -> u64 {
        self.shared.busy.swap(0, Ordering::Relaxed)
    }

    // True on a worker of this pool.
    fn is_here(&self) -> bool {
        WORKER.with_borrow(|w| {
            w.as_ref()
                .is_some_and(|(s, _)| Arc::ptr_eq(s, &self.shared))
        })
    }

    /// Runs a function on a worker and waits for it. Parallel work inside uses this pool.
    pub fn install<R: Send>(&self, f: impl FnOnce() -> R + Send) -> R {
        if self.is_here() {
            return f();
        }
        let f = Mutex::new(Some(f));
        let out = Mutex::new(None);
        self.shared
            .add(1, &|_| {
                let f = lock(&f).take();
                *lock(&out) = f.map(|f| f());
            })
            .finish();
        let out = lock(&out).take();
        out.expect("the worker ran the function")
    }

    /// Calls a function for every index below a count on the workers.
    pub fn each(&self, count: usize, f: impl Fn(usize) + Sync) {
        if self.is_here() {
            each(count, f);
        } else if count > 0 {
            self.shared.add(count, &f).finish();
        }
    }

    /// Runs one function on a worker and another one here at the same time.
    pub fn beside<R>(&self, there: impl FnOnce() + Send, here: impl FnOnce() -> R) -> R {
        let there = Mutex::new(Some(there));
        let run = |_: usize| {
            let there = lock(&there).take();
            if let Some(f) = there {
                f();
            }
        };
        let job = self.shared.add(1, &run);
        let out = catch_unwind(AssertUnwindSafe(here));
        job.finish();
        out.unwrap_or_else(|e| resume_unwind(e))
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        lock(&self.shared.state).stop = true;
        self.shared.version.fetch_add(1, Ordering::Release);
        self.shared.wake(self.threads());
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

/// The number of the calling worker.
pub fn worker() -> Option<usize> {
    WORKER.with_borrow(|w| w.as_ref().map(|(_, me)| *me))
}

/// Calls a function for every index below a count. Other workers help when a worker calls it.
pub fn each(count: usize, f: impl Fn(usize) + Sync) {
    let shared = WORKER.with_borrow(|w| w.as_ref().map(|(s, _)| s.clone()));
    let Some(shared) = shared.filter(|_| count > 1) else {
        (0..count).for_each(f);
        return;
    };
    let job = shared.add(count, &f);
    job.work(None);
    job.finish();
}

/// Calls a function for every item. A worker takes as many items at once as part says.
pub fn each_mut<T: Send>(items: &mut [T], part: usize, f: impl Fn(&mut T) + Sync) {
    let parts: Vec<Mutex<&mut [T]>> = items.chunks_mut(part.max(1)).map(Mutex::new).collect();
    each(parts.len(), |i| lock(&parts[i]).iter_mut().for_each(&f));
}

/// Keeps what a function makes of the items in their order.
pub fn filter_map<T: Sync, R: Send>(
    items: &[T],
    part: usize,
    f: impl Fn(&T) -> Option<R> + Sync,
) -> Vec<R> {
    let parts: Vec<&[T]> = items.chunks(part.max(1)).collect();
    gather(parts.len(), |i| parts[i].iter().filter_map(&f).collect())
}

/// Keeps what a function makes of the items it takes in their order.
pub fn filter_map_vec<T: Send, R: Send>(
    items: Vec<T>,
    part: usize,
    f: impl Fn(T) -> Option<R> + Sync,
) -> Vec<R> {
    let mut items: Vec<Option<T>> = items.into_iter().map(Some).collect();
    let parts: Vec<Mutex<&mut [Option<T>]>> =
        items.chunks_mut(part.max(1)).map(Mutex::new).collect();
    gather(parts.len(), |i| {
        let mut part = lock(&parts[i]);
        part.iter_mut()
            .filter_map(|t| t.take().and_then(&f))
            .collect()
    })
}

// Joins the lists of every index.
fn gather<R: Send>(count: usize, f: impl Fn(usize) -> Vec<R> + Sync) -> Vec<R> {
    let made: Vec<Mutex<Vec<R>>> = (0..count).map(|_| Mutex::default()).collect();
    each(count, |i| {
        let list = f(i);
        *lock(&made[i]) = list;
    });
    let lists = made
        .into_iter()
        .map(|m| m.into_inner().unwrap_or_else(PoisonError::into_inner));
    lists.flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(threads: usize) -> Pool {
        Pool::new(threads, "test", || {}).unwrap()
    }

    #[test]
    fn results_keep_their_order() {
        let p = pool(4);
        let items: Vec<i32> = (0..1000).collect();
        let odd = p.install(|| filter_map(&items, 7, |&i| (i % 2 == 1).then_some(i * 2)));
        let wanted: Vec<i32> = (0..1000).filter(|i| i % 2 == 1).map(|i| i * 2).collect();
        assert_eq!(odd, wanted);
        let taken = p.install(|| filter_map_vec(items.clone(), 7, Some));
        assert_eq!(taken, items);
        let mut twice = items.clone();
        p.install(|| each_mut(&mut twice, 3, |i| *i *= 2));
        assert!(twice.iter().enumerate().all(|(i, &v)| v == 2 * i as i32));
    }

    #[test]
    fn every_index_runs_once_in_many_short_jobs() {
        let p = pool(4);
        for round in 0..5000usize {
            let count = round % 9;
            let hits: Vec<AtomicUsize> = (0..count).map(|_| AtomicUsize::new(0)).collect();
            p.each(count, |i| {
                hits[i].fetch_add(1, Ordering::Relaxed);
            });
            assert!(hits.iter().all(|h| h.load(Ordering::Relaxed) == 1));
        }
    }

    #[test]
    fn work_stays_on_the_workers_and_reaches_all_of_them() {
        let p = pool(4);
        assert_eq!(worker(), None);
        let seen = Mutex::new(Vec::new());
        p.each(8, |_| {
            std::thread::sleep(Duration::from_millis(20));
            lock(&seen).push(worker().unwrap());
        });
        let mut seen = lock(&seen).clone();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen, [0, 1, 2, 3]);
        assert!(p.install(worker).is_some());
        // Work inside work ends as well.
        let sum = AtomicUsize::new(0);
        p.each(6, |i| {
            each(6, |j| {
                sum.fetch_add(i * j, Ordering::Relaxed);
            });
        });
        assert_eq!(sum.load(Ordering::Relaxed), 225);
        // Without a pool everything runs here.
        let here = std::thread::current().id();
        each(5, |_| assert_eq!(std::thread::current().id(), here));
    }

    #[test]
    fn workers_and_waiting_callers_count_their_time() {
        const NAP: Duration = Duration::from_millis(20);
        let p = pool(3);
        take_waited_ns();
        p.each(3, |_| std::thread::sleep(NAP));
        let (busy, waited) = (p.take_busy_ns(), take_waited_ns());
        assert!(busy >= 3 * NAP.as_nanos() as u64, "{busy}");
        assert!(waited >= NAP.as_nanos() as u64, "{waited}");
        // A worker that waits for others does not work.
        p.install(|| {
            each(3, |i| {
                if i > 0 {
                    std::thread::sleep(NAP);
                }
            });
        });
        let busy = p.take_busy_ns();
        assert!(busy >= 2 * NAP.as_nanos() as u64, "{busy}");
        assert!(busy < 10 * NAP.as_nanos() as u64, "{busy}");
    }

    #[test]
    fn a_panic_reaches_the_caller_after_the_other_work() {
        let p = pool(3);
        let ran = AtomicUsize::new(0);
        let failed = catch_unwind(AssertUnwindSafe(|| {
            p.each(20, |i| {
                ran.fetch_add(1, Ordering::Relaxed);
                assert_ne!(i, 5, "boom");
            });
        }));
        assert!(failed.is_err());
        assert_eq!(ran.load(Ordering::Relaxed), 20);
        assert_eq!(p.install(|| 7), 7);
    }

    #[test]
    fn a_worker_runs_beside_the_caller() {
        let p = pool(2);
        let done = AtomicBool::new(false);
        let here = p.beside(
            || {
                assert!(worker().is_some());
                done.store(true, Ordering::Release);
            },
            || {
                while !done.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                worker()
            },
        );
        assert_eq!(here, None);
    }
}
