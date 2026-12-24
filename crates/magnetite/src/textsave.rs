// Text files such as player stats and advancements.

use magnetite_anvil::files;
use parking_lot::{Condvar, Mutex};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

#[derive(Default)]
struct State {
    jobs: HashMap<PathBuf, Arc<String>>,
    queue: VecDeque<PathBuf>,
    // Files that could not be read and stay as they are.
    held: HashSet<PathBuf>,
    busy: bool,
}

struct Writer {
    state: Mutex<State>,
    wake: Condvar,
    idle: Condvar,
}

fn writer() -> &'static Writer {
    static W: OnceLock<&'static Writer> = OnceLock::new();
    W.get_or_init(|| {
        let w: &'static Writer = Box::leak(Box::new(Writer {
            state: Mutex::new(State::default()),
            wake: Condvar::new(),
            idle: Condvar::new(),
        }));
        let _ = std::thread::Builder::new()
            .name("io-text".into())
            .spawn(move || run(w));
        w
    })
}

fn run(w: &Writer) {
    loop {
        let (path, text) = {
            let mut st = w.state.lock();
            loop {
                if let Some(p) = st.queue.pop_front() {
                    if let Some(t) = st.jobs.get(&p).cloned() {
                        st.busy = true;
                        break (p, t);
                    }
                    continue;
                }
                w.wake.wait(&mut st);
            }
        };
        if let Err(e) = files::replace(&path, text.as_bytes()) {
            tracing::error!("saving {} failed: {e}", path.display());
        }
        let mut st = w.state.lock();
        st.busy = false;
        // A newer write for the same file stays queued.
        if st.jobs.get(&path).is_some_and(|j| Arc::ptr_eq(j, &text)) && !st.queue.contains(&path) {
            st.jobs.remove(&path);
        }
        if st.jobs.is_empty() {
            w.idle.notify_all();
        }
    }
}

/// Queues a text file write.
pub(crate) fn write(path: PathBuf, text: String) {
    let w = writer();
    let mut st = w.state.lock();
    if st.held.contains(&path) {
        return;
    }
    if st.jobs.insert(path.clone(), Arc::new(text)).is_none() || !st.queue.contains(&path) {
        st.queue.push_back(path);
    }
    w.wake.notify_one();
}

/// Bytes of a file.
pub(crate) fn read(path: &Path) -> Option<Vec<u8>> {
    if let Some(t) = writer().state.lock().jobs.get(path) {
        return Some(t.as_bytes().to_vec());
    }
    let read = files::read(path);
    let mut st = writer().state.lock();
    match read {
        Ok(bytes) => {
            st.held.remove(path);
            bytes
        }
        Err(e) => {
            tracing::error!(
                "could not read {} and leaves it as it is: {e}",
                path.display()
            );
            st.held.insert(path.to_owned());
            None
        }
    }
}

/// The JSON of a file. A damaged one is copied first.
pub(crate) fn read_json(path: &Path) -> Option<serde_json::Value> {
    let bytes = read(path)?;
    let json = serde_json::from_slice(&bytes).ok();
    if json.is_none() {
        let _ = files::set_aside(path);
    }
    json
}

/// True when the file exists or a write for it is queued.
pub(crate) fn exists(path: &Path) -> bool {
    writer().state.lock().jobs.contains_key(path) || path.exists()
}

/// Waits until every queued text file is written.
pub(crate) fn flush() {
    let w = writer();
    let mut st = w.state.lock();
    while !st.jobs.is_empty() || st.busy {
        w.idle.wait(&mut st);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_writes_are_read_back_and_land() {
        let dir = std::env::temp_dir().join(format!("textsave-{}", std::process::id()));
        let path = dir.join("a/b.json");
        write(path.clone(), "one".into());
        write(path.clone(), "two".into());
        assert_eq!(read(&path).as_deref(), Some(&b"two"[..]));
        flush();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert!(exists(&path));
        assert!(read_json(&path).is_none());
        assert!(files::beside(&path, ".damaged").exists());
        // A file that does not open keeps what it holds.
        let folder = dir.join("a");
        assert!(read(&folder).is_none());
        write(folder.clone(), "gone".into());
        flush();
        assert!(folder.is_dir());
        let _ = std::fs::remove_dir_all(dir);
    }
}
