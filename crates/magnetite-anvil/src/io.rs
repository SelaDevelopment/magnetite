// A background thread that writes chunk data.

use crate::storage::RegionStorage;
use magnetite_nbt::Compound;
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Result;
use std::sync::Arc;
use std::thread::JoinHandle;

/// Something that turns into saved NBT on the IO thread.
pub trait Savable: Send + Sync + 'static {
    /// Builds the saved form.
    fn to_nbt(&self) -> Compound;
}

impl Savable for Compound {
    fn to_nbt(&self) -> Compound {
        self.clone()
    }
}

struct Pending {
    // None removes the chunk.
    payload: Option<Arc<dyn Savable>>,
    version: u64,
}

#[derive(Default)]
struct State {
    pending: HashMap<(i32, i32), Pending>,
    queue: VecDeque<(i32, i32)>,
    // Chunks whose stored data stays as it is.
    held: HashSet<(i32, i32)>,
    next_version: u64,
    busy: bool,
    closing: bool,
}

struct Shared {
    storage: RegionStorage,
    state: Mutex<State>,
    wake: Condvar,
    idle: Condvar,
}

/// Asynchronous writes in front of a region folder.
pub struct IoWorker {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl IoWorker {
    /// Starts the thread for a storage.
    pub fn new(storage: RegionStorage, name: &str) -> Self {
        let shared = Arc::new(Shared {
            storage,
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
            idle: Condvar::new(),
        });
        let s = shared.clone();
        let thread = std::thread::Builder::new()
            .name(format!("io-{name}"))
            .spawn(move || run(&s))
            .expect("io thread");
        Self {
            shared,
            thread: Mutex::new(Some(thread)),
        }
    }

    /// The storage behind the worker.
    pub fn storage(&self) -> &RegionStorage {
        &self.shared.storage
    }

    fn put(&self, x: i32, z: i32, payload: Option<Arc<dyn Savable>>) {
        let mut st = self.shared.state.lock();
        if st.held.contains(&(x, z)) {
            return;
        }
        st.next_version += 1;
        let version = st.next_version;
        if st
            .pending
            .insert((x, z), Pending { payload, version })
            .is_none()
        {
            st.queue.push_back((x, z));
        }
        self.shared.wake.notify_one();
    }

    /// Queues a write.
    pub fn store(&self, x: i32, z: i32, payload: Arc<dyn Savable>) {
        self.put(x, z, Some(payload));
    }

    /// Queues the removal of a chunk.
    pub fn remove(&self, x: i32, z: i32) {
        self.put(x, z, None);
    }

    /// Ignores writes of a chunk from now on. False when they were ignored before.
    pub fn hold(&self, x: i32, z: i32) -> bool {
        self.shared.state.lock().held.insert((x, z))
    }

    /// Takes writes of a chunk again.
    pub fn release(&self, x: i32, z: i32) {
        self.shared.state.lock().held.remove(&(x, z));
    }

    /// Reads a chunk.
    pub fn load(&self, x: i32, z: i32) -> Result<Option<Compound>> {
        let queued = {
            let st = self.shared.state.lock();
            st.pending.get(&(x, z)).map(|p| p.payload.clone())
        };
        match queued {
            Some(Some(p)) => Ok(Some(p.to_nbt())),
            Some(None) => Ok(None),
            None => self.shared.storage.read(x, z),
        }
    }

    /// True if a chunk is stored or queued.
    pub fn contains(&self, x: i32, z: i32) -> bool {
        let queued = {
            let st = self.shared.state.lock();
            st.pending.get(&(x, z)).map(|p| p.payload.is_some())
        };
        queued.unwrap_or_else(|| self.shared.storage.contains(x, z))
    }

    /// Chunk writes waiting for the thread.
    pub fn pending(&self) -> usize {
        self.shared.state.lock().pending.len()
    }

    /// Waits until every queued write is on disk.
    pub fn flush(&self) {
        let mut st = self.shared.state.lock();
        while !st.pending.is_empty() || st.busy {
            self.shared.idle.wait(&mut st);
        }
        drop(st);
        self.shared.storage.sync();
    }

    /// Flushes and stops the thread.
    pub fn close(&self) {
        self.flush();
        self.shared.state.lock().closing = true;
        self.shared.wake.notify_all();
        if let Some(t) = self.thread.lock().take()
            && t.join().is_err()
        {
            tracing::error!("chunk io thread panicked");
        }
    }
}

impl Drop for IoWorker {
    fn drop(&mut self) {
        self.close();
    }
}

fn run(s: &Shared) {
    loop {
        let (key, payload, version) = {
            let mut st = s.state.lock();
            loop {
                if let Some(k) = st.queue.pop_front() {
                    st.busy = true;
                    let p = &st.pending[&k];
                    break (k, p.payload.clone(), p.version);
                }
                if st.closing {
                    return;
                }
                s.wake.wait(&mut st);
            }
        };
        let tag = payload.map(|p| p.to_nbt());
        if let Err(e) = s.storage.write(key.0, key.1, tag.as_ref()) {
            tracing::error!("saving chunk {} {} failed: {e}", key.0, key.1);
        }
        let mut st = s.state.lock();
        st.busy = false;
        if st.pending.get(&key).is_some_and(|p| p.version == version) {
            st.pending.remove(&key);
        } else {
            // Rewritten while saving.
            st.queue.push_back(key);
        }
        if st.pending.is_empty() {
            s.idle.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::Compression;
    use magnetite_nbt::compound;

    #[test]
    fn queued_writes_are_readable_and_flush() {
        let dir = std::env::temp_dir().join(format!("magnetite-io-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let io = IoWorker::new(RegionStorage::new(&dir, Compression::Zlib), "test");
        for i in 0..50 {
            io.store(i, 0, Arc::new(compound! { "v" => i }));
        }
        assert_eq!(io.load(7, 0).unwrap(), Some(compound! { "v" => 7i32 }));
        io.flush();
        assert_eq!(io.pending(), 0);
        assert_eq!(
            io.storage().read(49, 0).unwrap(),
            Some(compound! { "v" => 49i32 })
        );
        assert!(io.hold(49, 0));
        assert!(!io.hold(49, 0));
        io.store(49, 0, Arc::new(compound! { "v" => 1i32 }));
        io.remove(49, 0);
        assert_eq!(io.load(49, 0).unwrap(), Some(compound! { "v" => 49i32 }));
        io.release(49, 0);
        io.remove(49, 0);
        assert_eq!(io.load(49, 0).unwrap(), None);
        io.close();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
