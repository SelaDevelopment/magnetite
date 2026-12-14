// Log lines waiting for the log thread, so a slow disk or console never holds up a tick.

use parking_lot::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// Lines that may wait before a thread that logs has to wait too.
const MAX_WAITING: usize = 1 << 16;

struct State<T> {
    waiting: Vec<T>,
    // True while the log thread writes lines it took.
    writing: bool,
    // True while the log thread runs.
    open: bool,
}

/// Lines in order, added by any thread and written by one.
pub(crate) struct LogQueue<T> {
    state: Mutex<State<T>>,
    added: Condvar,
    written: Condvar,
    max: usize,
}

// Closes the queue when the log thread ends, also after a panic.
struct Closer<'a, T>(&'a LogQueue<T>);

impl<T> Drop for Closer<'_, T> {
    fn drop(&mut self) {
        let mut s = self.0.state.lock();
        s.open = false;
        s.writing = false;
        self.0.written.notify_all();
    }
}

impl<T> LogQueue<T> {
    /// An empty queue nobody writes yet.
    pub const fn new() -> Self {
        Self::with_max(MAX_WAITING)
    }

    const fn with_max(max: usize) -> Self {
        Self {
            state: Mutex::new(State {
                waiting: Vec::new(),
                writing: false,
                open: false,
            }),
            added: Condvar::new(),
            written: Condvar::new(),
            max,
        }
    }

    /// Stops taking lines, the log thread ends once it wrote the rest.
    #[cfg(test)]
    pub fn close(&self) {
        self.state.lock().open = false;
        self.added.notify_all();
        self.written.notify_all();
    }

    /// Adds a line, waiting while too many are waiting. Gives it back when no log thread runs.
    pub fn push(&self, line: T) -> Result<(), T> {
        let mut s = self.state.lock();
        while s.open && s.waiting.len() >= self.max {
            self.written.wait(&mut s);
        }
        if !s.open {
            return Err(line);
        }
        s.waiting.push(line);
        // A busy log thread looks for more lines by itself.
        if !s.writing {
            self.added.notify_one();
        }
        Ok(())
    }

    /// Runs on the log thread and passes all waiting lines at once. Does nothing while another runs.
    pub fn run(&self, mut write: impl FnMut(&[T])) {
        if std::mem::replace(&mut self.state.lock().open, true) {
            return;
        }
        // Made before the lock is taken, so the lock is free again when it closes the queue.
        let _closer = Closer(self);
        let mut taken = Vec::new();
        let mut s = self.state.lock();
        loop {
            while s.waiting.is_empty() {
                if !s.open {
                    return;
                }
                self.added.wait(&mut s);
            }
            std::mem::swap(&mut s.waiting, &mut taken);
            s.writing = true;
            drop(s);
            write(&taken);
            taken.clear();
            s = self.state.lock();
            s.writing = false;
            self.written.notify_all();
        }
    }

    /// Waits until every line is written, at most this long. False when lines are left.
    pub fn flush(&self, limit: Duration) -> bool {
        let end = Instant::now() + limit;
        let mut s = self.state.lock();
        while s.open && (s.writing || !s.waiting.is_empty()) {
            if self.written.wait_until(&mut s, end).timed_out() {
                return !s.writing && s.waiting.is_empty();
            }
        }
        s.waiting.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn start(
        q: &Arc<LogQueue<u32>>,
        mut write: impl FnMut(&[u32]) + Send + 'static,
    ) -> std::thread::JoinHandle<()> {
        let queue = q.clone();
        let t = std::thread::spawn(move || queue.run(&mut write));
        while !q.state.lock().open {
            std::thread::yield_now();
        }
        t
    }

    #[test]
    fn lines_keep_their_order_and_a_flush_waits_for_them() {
        let q = Arc::new(LogQueue::new());
        assert_eq!(q.push(1), Err(1));
        let out = Arc::new(Mutex::new(Vec::new()));
        let seen = out.clone();
        let t = start(&q, move |lines| {
            std::thread::sleep(Duration::from_millis(5));
            seen.lock().extend_from_slice(lines);
        });
        for n in 0..1000 {
            q.push(n).unwrap();
        }
        assert!(q.flush(Duration::from_secs(60)));
        assert_eq!(*out.lock(), (0..1000).collect::<Vec<_>>());
        // Lines added just before the end are written too.
        q.push(1000).unwrap();
        q.close();
        t.join().unwrap();
        assert_eq!(out.lock().len(), 1001);
        assert_eq!(q.push(5), Err(5));
    }

    #[test]
    fn a_stuck_writer_holds_up_only_a_full_queue() {
        let q = Arc::new(LogQueue::with_max(4));
        let (go, stuck) = std::sync::mpsc::channel::<()>();
        let (started, running) = std::sync::mpsc::channel();
        let out = Arc::new(Mutex::new(Vec::new()));
        let seen = out.clone();
        let t = start(&q, move |lines| {
            let _ = started.send(());
            let _ = stuck.recv();
            seen.lock().extend_from_slice(lines);
        });
        q.push(0).unwrap();
        running.recv().unwrap();
        for n in 1..5 {
            q.push(n).unwrap();
        }
        assert!(!q.flush(Duration::from_millis(20)));
        let late = {
            let q = q.clone();
            std::thread::spawn(move || q.push(5))
        };
        drop(go);
        assert_eq!(late.join().unwrap(), Ok(()));
        assert!(q.flush(Duration::from_secs(60)));
        assert_eq!(*out.lock(), [0, 1, 2, 3, 4, 5]);
        q.close();
        t.join().unwrap();
    }

    #[test]
    fn a_dead_log_thread_gives_lines_back() {
        let q = Arc::new(LogQueue::new());
        let t = start(&q, |_| std::panic::resume_unwind(Box::new(())));
        q.push(1).unwrap();
        assert!(t.join().is_err());
        assert_eq!(q.push(2), Err(2));
        // Nobody waits for a thread that is gone.
        q.flush(Duration::from_secs(60));
    }
}
