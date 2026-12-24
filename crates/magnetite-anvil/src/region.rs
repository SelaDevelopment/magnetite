// One .mca region file with the vanilla header, sectors and external chunk files.

use crate::{files, lz4};
use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const SECTOR: u64 = 4096;
const HEADER_SECTORS: usize = 2;
const EXTERNAL: u8 = 128;
const MAX_INLINE_SECTORS: usize = 255;

/// Compression of chunk payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Compression {
    /// Gzip.
    Gzip = 1,
    /// Zlib.
    #[default]
    Zlib = 2,
    /// Stored.
    None = 3,
    /// LZ4 blocks.
    Lz4 = 4,
}

impl Compression {
    /// From the region file id.
    pub fn from_id(id: u8) -> Option<Self> {
        Some(match id {
            1 => Self::Gzip,
            2 => Self::Zlib,
            3 => Self::None,
            4 => Self::Lz4,
            _ => return None,
        })
    }

    /// From the server.properties name.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.trim() {
            "deflate" => Self::Zlib,
            "none" => Self::None,
            "lz4" => Self::Lz4,
            _ => return None,
        })
    }

    /// Compresses a payload.
    pub fn encode(self, data: &[u8]) -> Result<Vec<u8>> {
        use flate2::Compression as Level;
        Ok(match self {
            Self::Gzip => {
                let mut w = flate2::write::GzEncoder::new(Vec::new(), Level::default());
                w.write_all(data)?;
                w.finish()?
            }
            Self::Zlib => {
                let mut w = flate2::write::ZlibEncoder::new(Vec::new(), Level::default());
                w.write_all(data)?;
                w.finish()?
            }
            Self::None => data.to_vec(),
            Self::Lz4 => lz4::compress(data),
        })
    }

    /// Decompresses a payload.
    pub fn decode(self, data: &[u8]) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        match self {
            Self::Gzip => {
                flate2::read::GzDecoder::new(data).read_to_end(&mut out)?;
            }
            Self::Zlib => {
                flate2::read::ZlibDecoder::new(data).read_to_end(&mut out)?;
            }
            Self::None => out = data.to_vec(),
            Self::Lz4 => out = lz4::decompress(data)?,
        }
        Ok(out)
    }
}

/// An open region file.
pub struct RegionFile {
    file: File,
    dir: PathBuf,
    offsets: Vec<u32>,
    stamps: Vec<u32>,
    used: Vec<bool>,
    compression: Compression,
}

fn index(x: i32, z: i32) -> usize {
    ((x & 31) + (z & 31) * 32) as usize
}

fn bad(msg: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, msg.into())
}

impl RegionFile {
    /// Opens or creates a region file.
    pub fn open(path: &Path, compression: Compression) -> Result<Self> {
        let dir = path.parent().unwrap_or(Path::new(".")).to_owned();
        std::fs::create_dir_all(&dir)?;
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        let mut len = file.metadata()?.len();
        let header = SECTOR * HEADER_SECTORS as u64;
        if len < header {
            file.set_len(header)?;
            len = header;
        }
        if !len.is_multiple_of(SECTOR) {
            len = len.div_ceil(SECTOR) * SECTOR;
            file.set_len(len)?;
        }
        let mut head = vec![0u8; header as usize];
        file.seek(SeekFrom::Start(0))?;
        file.read_exact(&mut head)?;
        let word = |i: usize| {
            u32::from_be_bytes([
                head[i * 4],
                head[i * 4 + 1],
                head[i * 4 + 2],
                head[i * 4 + 3],
            ])
        };
        let mut offsets: Vec<u32> = (0..1024).map(word).collect();
        let stamps: Vec<u32> = (1024..2048).map(word).collect();
        let total = (len / SECTOR) as usize;
        let mut used = vec![false; total];
        used[..HEADER_SECTORS].fill(true);
        for off in offsets.iter_mut() {
            if *off == 0 {
                continue;
            }
            let (start, count) = ((*off >> 8) as usize, (*off & 255) as usize);
            if start < HEADER_SECTORS || count == 0 || start + count > total {
                tracing::warn!("region {} has an invalid sector entry", path.display());
                *off = 0;
                continue;
            }
            used[start..start + count].fill(true);
        }
        Ok(Self {
            file,
            dir,
            offsets,
            stamps,
            used,
            compression,
        })
    }

    fn external_path(&self, x: i32, z: i32) -> PathBuf {
        self.dir.join(format!("c.{x}.{z}.mcc"))
    }

    /// True if the chunk is stored here.
    pub fn has_chunk(&self, x: i32, z: i32) -> bool {
        self.offsets[index(x, z)] != 0
    }

    /// Last write time of a chunk in epoch seconds.
    pub fn timestamp(&self, x: i32, z: i32) -> u32 {
        self.stamps[index(x, z)]
    }

    /// Local coordinates of every stored chunk.
    pub fn stored(&self) -> Vec<(i32, i32)> {
        (0..1024)
            .filter(|&i| self.offsets[i] != 0)
            .map(|i| ((i % 32) as i32, (i / 32) as i32))
            .collect()
    }

    /// Reads and decompresses the NBT bytes of a chunk.
    pub fn read(&mut self, x: i32, z: i32) -> Result<Option<Vec<u8>>> {
        let off = self.offsets[index(x, z)];
        if off == 0 {
            return Ok(None);
        }
        let (start, count) = ((off >> 8) as u64, (off & 255) as usize);
        self.file.seek(SeekFrom::Start(start * SECTOR))?;
        let mut head = [0u8; 5];
        self.file.read_exact(&mut head)?;
        let length = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        if length == 0 || length > count * SECTOR as usize - 4 {
            return Err(bad(format!(
                "chunk {x} {z} has length {length} for {count} sectors"
            )));
        }
        let kind = head[4];
        let compression = Compression::from_id(kind & !EXTERNAL)
            .ok_or_else(|| bad(format!("compression {kind}")))?;
        let payload = if kind & EXTERNAL != 0 {
            std::fs::read(self.external_path(x, z))?
        } else {
            let mut p = vec![0u8; length - 1];
            self.file.read_exact(&mut p)?;
            p
        };
        compression.decode(&payload).map(Some)
    }

    /// The sectors of a chunk with the bytes of its own file behind them.
    pub fn stored_bytes(&mut self, x: i32, z: i32) -> Result<Vec<u8>> {
        let off = self.offsets[index(x, z)];
        let (start, count) = ((off >> 8) as u64, (off & 255) as usize);
        let mut bytes = vec![0; count * SECTOR as usize];
        self.file.seek(SeekFrom::Start(start * SECTOR))?;
        self.file.read_exact(&mut bytes)?;
        if bytes.get(4).is_some_and(|kind| kind & EXTERNAL != 0)
            && let Some(more) = files::read(&self.external_path(x, z))?
        {
            bytes.extend(more);
        }
        Ok(bytes)
    }

    // First fit run of free sectors.
    fn allocate(&mut self, count: usize) -> usize {
        let mut run = 0;
        for i in HEADER_SECTORS..self.used.len() {
            if self.used[i] {
                run = 0;
            } else {
                run += 1;
                if run == count {
                    let start = i + 1 - count;
                    self.used[start..=i].fill(true);
                    return start;
                }
            }
        }
        // A free tail run extends into the new space.
        let tail = self.used.iter().rev().take_while(|u| !**u).count();
        let start = self.used.len() - tail;
        self.used.resize(start + count, true);
        self.used[start..].fill(true);
        start
    }

    fn free(&mut self, off: u32) {
        if off != 0 {
            let (start, count) = ((off >> 8) as usize, (off & 255) as usize);
            self.used[start..start + count].fill(false);
        }
    }

    fn set_entry(&mut self, i: usize, off: u32, stamp: u32) -> Result<()> {
        self.offsets[i] = off;
        self.stamps[i] = stamp;
        self.file.seek(SeekFrom::Start(i as u64 * 4))?;
        self.file.write_all(&off.to_be_bytes())?;
        self.file.seek(SeekFrom::Start(SECTOR + i as u64 * 4))?;
        self.file.write_all(&stamp.to_be_bytes())
    }

    /// Compresses and stores the NBT bytes of a chunk.
    pub fn write(&mut self, x: i32, z: i32, nbt: &[u8], now: u32) -> Result<()> {
        let data = self.compression.encode(nbt)?;
        let i = index(x, z);
        let old = self.offsets[i];
        let external = (data.len() + 5).div_ceil(SECTOR as usize) > MAX_INLINE_SECTORS;
        let (kind, payload): (u8, &[u8]) = if external {
            files::replace(&self.external_path(x, z), &data)?;
            (self.compression as u8 | EXTERNAL, &[])
        } else {
            (self.compression as u8, &data)
        };
        let need = (payload.len() + 5).div_ceil(SECTOR as usize);
        // The old sectors stay untouched until the header names the new ones.
        let start = self.allocate(need);
        let mut buf = Vec::with_capacity(need * SECTOR as usize);
        buf.extend_from_slice(&(payload.len() as u32 + 1).to_be_bytes());
        buf.push(kind);
        buf.extend_from_slice(payload);
        buf.resize(need * SECTOR as usize, 0);
        let new = ((start as u32) << 8) | need as u32;
        let written = self
            .file
            .seek(SeekFrom::Start(start as u64 * SECTOR))
            .and_then(|_| self.file.write_all(&buf))
            .and_then(|()| self.set_entry(i, new, now));
        if let Err(e) = written {
            self.offsets[i] = old;
            self.free(new);
            return Err(e);
        }
        self.free(old);
        if !external && old != 0 {
            let _ = std::fs::remove_file(self.external_path(x, z));
        }
        Ok(())
    }

    /// Removes a chunk.
    pub fn delete(&mut self, x: i32, z: i32) -> Result<()> {
        let i = index(x, z);
        let old = self.offsets[i];
        if old == 0 {
            return Ok(());
        }
        self.free(old);
        self.set_entry(i, 0, 0)?;
        let _ = std::fs::remove_file(self.external_path(x, z));
        Ok(())
    }

    /// Forces data to disk.
    pub fn sync(&mut self) -> Result<()> {
        self.file.sync_data()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("magnetite-anvil-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn write_read_all_compressions() {
        let dir = temp("compress");
        for (n, c) in [
            Compression::Gzip,
            Compression::Zlib,
            Compression::None,
            Compression::Lz4,
        ]
        .into_iter()
        .enumerate()
        {
            let path = dir.join(format!("r.{n}.0.mca"));
            let mut r = RegionFile::open(&path, c).unwrap();
            let data: Vec<u8> = (0..30_000u32).map(|i| (i % 97) as u8).collect();
            r.write(3, -2, &data, 100).unwrap();
            r.write(0, 0, b"small", 100).unwrap();
            assert_eq!(r.read(3, -2).unwrap().unwrap(), data);
            assert_eq!(r.read(0, 0).unwrap().unwrap(), b"small");
            assert!(r.read(1, 1).unwrap().is_none());
            drop(r);
            let mut r = RegionFile::open(&path, c).unwrap();
            assert_eq!(r.read(3, -2).unwrap().unwrap(), data);
            assert_eq!(r.timestamp(0, 0), 100);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rewrite_reuses_sectors_and_big_chunks_go_external() {
        let dir = temp("sectors");
        let path = dir.join("r.0.0.mca");
        let mut r = RegionFile::open(&path, Compression::None).unwrap();
        let a = vec![7u8; 10_000];
        r.write(1, 1, &a, 1).unwrap();
        r.write(2, 2, &a, 1).unwrap();
        // The first rewrite needs new sectors and later ones take the free ones.
        r.write(1, 1, &a, 2).unwrap();
        let len = std::fs::metadata(&path).unwrap().len();
        r.write(1, 1, &a, 2).unwrap();
        r.write(1, 1, &a, 3).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), len, "no growth");
        let big = vec![9u8; 1_200_000];
        r.write(5, 5, &big, 4).unwrap();
        assert!(dir.join("c.5.5.mcc").exists());
        assert_eq!(r.read(5, 5).unwrap().unwrap(), big);
        r.write(5, 5, b"tiny", 5).unwrap();
        assert!(!dir.join("c.5.5.mcc").exists());
        r.delete(2, 2).unwrap();
        assert!(!r.has_chunk(2, 2));
        assert_eq!(r.read(1, 1).unwrap().unwrap(), a);
        let _ = std::fs::remove_dir_all(dir);
    }
}
