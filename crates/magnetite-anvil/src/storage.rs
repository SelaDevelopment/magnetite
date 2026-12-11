// A folder of region files with a small cache of open files.

use crate::region::{Compression, RegionFile};
use magnetite_nbt::{Compound, read_named, write_named};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const OPEN_FILES: usize = 24;

/// Every chunk write reaches the disk before the next, the sync-chunk-writes key.
static SYNC_WRITES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turns synchronous chunk writes on or off, like vanilla opening region files with DSYNC.
pub fn set_sync_writes(on: bool) {
    SYNC_WRITES.store(on, std::sync::atomic::Ordering::Relaxed);
}
// How long a region without a file is trusted to stay missing, another storage may create it.
const ABSENT_FOR: Duration = Duration::from_secs(2);

type Shared = Arc<Mutex<RegionFile>>;

/// Chunk NBT stored in a folder of region files.
pub struct RegionStorage {
    dir: PathBuf,
    compression: Compression,
    open: Mutex<Vec<((i32, i32), Shared)>>,
    // Regions found without a file and when, so reads of new land check the disk once.
    absent: Mutex<HashMap<(i32, i32), Instant>>,
}

fn epoch_seconds() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as u32)
}

impl RegionStorage {
    /// Storage in a folder, which is created on the first write.
    pub fn new(dir: impl Into<PathBuf>, compression: Compression) -> Self {
        Self {
            dir: dir.into(),
            compression,
            open: Mutex::new(Vec::new()),
            absent: Mutex::new(HashMap::new()),
        }
    }

    /// The folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn path(&self, rx: i32, rz: i32) -> PathBuf {
        self.dir.join(format!("r.{rx}.{rz}.mca"))
    }

    // The open file of a region, opened on demand and only created when asked to.
    fn region(&self, rx: i32, rz: i32, create: bool) -> Result<Option<Shared>> {
        let mut open = self.open.lock();
        if let Some(i) = open.iter().position(|(k, _)| *k == (rx, rz)) {
            let entry = open.remove(i);
            let file = entry.1.clone();
            open.push(entry);
            return Ok(Some(file));
        }
        // Checked while the open list is locked, so a file made here is never missed.
        let mut absent = self.absent.lock();
        if !create
            && absent
                .get(&(rx, rz))
                .is_some_and(|t| t.elapsed() < ABSENT_FOR)
        {
            return Ok(None);
        }
        let path = self.path(rx, rz);
        if !create && !path.exists() {
            if absent.len() > 4096 {
                absent.retain(|_, t| t.elapsed() < ABSENT_FOR);
            }
            absent.insert((rx, rz), Instant::now());
            return Ok(None);
        }
        absent.remove(&(rx, rz));
        drop(absent);
        let file = Arc::new(Mutex::new(RegionFile::open(&path, self.compression)?));
        // A file in use stays cached, so two handles never work on one region.
        if open.len() >= OPEN_FILES
            && let Some(i) = open.iter().position(|(_, f)| Arc::strong_count(f) == 1)
        {
            open.remove(i);
        }
        open.push(((rx, rz), file.clone()));
        Ok(Some(file))
    }

    /// True if the chunk has an entry, found from the region header.
    pub fn contains(&self, x: i32, z: i32) -> bool {
        match self.region(x >> 5, z >> 5, false) {
            Ok(Some(r)) => r.lock().has_chunk(x, z),
            _ => false,
        }
    }

    /// Reads the NBT of a chunk.
    pub fn read(&self, x: i32, z: i32) -> Result<Option<Compound>> {
        let Some(region) = self.region(x >> 5, z >> 5, false)? else {
            return Ok(None);
        };
        let bytes = region.lock().read(x, z)?;
        let Some(bytes) = bytes else {
            return Ok(None);
        };
        let (_, tag) = read_named(&mut bytes.as_slice())
            .map_err(|e| Error::new(ErrorKind::InvalidData, e.to_string()))?;
        Ok(Some(tag))
    }

    /// Writes the NBT of a chunk, or removes the chunk for none.
    pub fn write(&self, x: i32, z: i32, tag: Option<&Compound>) -> Result<()> {
        let Some(tag) = tag else {
            if let Some(r) = self.region(x >> 5, z >> 5, false)? {
                r.lock().delete(x, z)?;
            }
            return Ok(());
        };
        let mut bytes = Vec::with_capacity(64 * 1024);
        write_named(&mut bytes, "", tag);
        let region = self
            .region(x >> 5, z >> 5, true)?
            .ok_or_else(|| Error::other("region"))?;
        let mut file = region.lock();
        file.write(x, z, &bytes, epoch_seconds())?;
        if SYNC_WRITES.load(std::sync::atomic::Ordering::Relaxed) {
            file.sync()?;
        }
        Ok(())
    }

    /// Every stored chunk position, found by listing the folder.
    pub fn list(&self) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        let Ok(dir) = std::fs::read_dir(&self.dir) else {
            return out;
        };
        for e in dir.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let parts: Vec<&str> = name.split('.').collect();
            if parts.len() != 4 || parts[0] != "r" || parts[3] != "mca" {
                continue;
            }
            let (Ok(rx), Ok(rz)) = (parts[1].parse::<i32>(), parts[2].parse::<i32>()) else {
                continue;
            };
            if let Ok(Some(r)) = self.region(rx, rz, false) {
                for (x, z) in r.lock().stored() {
                    out.push((rx * 32 + x, rz * 32 + z));
                }
            }
        }
        out
    }

    /// Forces open files to disk.
    pub fn sync(&self) {
        for ((rx, rz), f) in self.open.lock().iter() {
            if let Err(e) = f.lock().sync() {
                tracing::error!("syncing region {rx} {rz} failed: {e}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_nbt::{Tag, compound};

    #[test]
    fn roundtrip_across_regions() {
        let dir = std::env::temp_dir().join(format!("magnetite-storage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = RegionStorage::new(&dir, Compression::Zlib);
        assert!(s.read(40, -3).unwrap().is_none());
        assert!(!s.contains(-1, -1));
        assert!(!dir.exists(), "reads create nothing");
        let tag = compound! { "xPos" => 40i32, "list" => Tag::List(vec![Tag::Int(1)]) };
        s.write(40, -3, Some(&tag)).unwrap();
        s.write(-1, -1, Some(&tag)).unwrap();
        assert_eq!(s.read(40, -3).unwrap(), Some(tag.clone()));
        assert_eq!(s.read(-1, -1).unwrap(), Some(tag));
        let mut l = s.list();
        l.sort();
        assert_eq!(l, vec![(-1, -1), (40, -3)]);
        s.write(40, -3, None).unwrap();
        assert!(s.read(40, -3).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
