// Plugin bridge libraries built into release binaries and unpacked on first start.

use std::fs;
use std::io;
use std::path::{Component, Path};

static BUNDLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/libraries.bin"));
const STAMP: &str = include_str!(concat!(env!("OUT_DIR"), "/libraries.stamp"));
// Holds the stamp of the unpacked bundle, then the files it wrote, one per line.
const STAMP_FILE: &str = ".magnetite-libraries";

/// Unpacks the built in libraries when the folder lacks them or holds an older bundle.
pub(crate) fn install(dir: &Path) -> io::Result<bool> {
    install_from(BUNDLE, STAMP, dir)
}

/// True when this binary carries the bridge libraries.
pub(crate) fn embedded() -> bool {
    !BUNDLE.is_empty()
}

fn install_from(bundle: &[u8], stamp: &str, dir: &Path) -> io::Result<bool> {
    if bundle.is_empty() {
        return Ok(false);
    }
    let record = dir.join(STAMP_FILE);
    let old = fs::read_to_string(&record).ok();
    if old.as_deref().and_then(|s| s.lines().next()) == Some(stamp) {
        return Ok(false);
    }
    // The build script compresses the whole archive once.
    let archive = zstd::stream::decode_all(bundle)?;
    let files = entries(&archive)?;
    // Files of an older bundle go first, so two versions of one jar never meet.
    for name in old.iter().flat_map(|s| s.lines().skip(1)) {
        if safe(name)
            && let Err(e) = fs::remove_file(dir.join(name))
        {
            tracing::warn!("could not remove {name} from the libraries: {e}");
        }
    }
    let mut written = String::from(stamp);
    for (name, data) in files {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, data)?;
        written.push('\n');
        written.push_str(name);
    }
    fs::write(record, written)?;
    Ok(true)
}

// A relative path that stays inside the folder.
fn safe(name: &str) -> bool {
    !name.is_empty()
        && Path::new(name)
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
}

// Splits the archive the build script wrote into names and contents.
fn entries(mut b: &[u8]) -> io::Result<Vec<(&str, &[u8])>> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "broken library archive");
    let mut out = Vec::new();
    while !b.is_empty() {
        let len = u16::from_le_bytes(b.get(..2).ok_or_else(bad)?.try_into().map_err(|_| bad())?);
        b = &b[2..];
        let name = b.get(..usize::from(len)).ok_or_else(bad)?;
        let name = std::str::from_utf8(name).map_err(|_| bad())?;
        b = &b[usize::from(len)..];
        let size = u32::from_le_bytes(b.get(..4).ok_or_else(bad)?.try_into().map_err(|_| bad())?);
        b = &b[4..];
        let size = usize::try_from(size).map_err(|_| bad())?;
        let data = b.get(..size).ok_or_else(bad)?;
        b = &b[size..];
        if !safe(name) {
            return Err(bad());
        }
        out.push((name, data));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, data) in files {
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(data);
        }
        out
    }

    fn zst(archive: &[u8]) -> Vec<u8> {
        zstd::stream::encode_all(archive, 3).unwrap()
    }

    fn temp(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("magnetite-libs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn installs_once_and_replaces_an_older_bundle() {
        let dir = temp("install");
        let v1 = zst(&pack(&[("api-1.jar", b"one"), ("nested/lib.jar", b"we")]));
        assert!(install_from(&v1, "aaaa", &dir).unwrap());
        assert_eq!(fs::read(dir.join("nested/lib.jar")).unwrap(), b"we");
        // The same bundle again writes nothing.
        assert!(!install_from(&v1, "aaaa", &dir).unwrap());
        // A user file stays, the old jar of the bundle goes.
        fs::write(dir.join("mine.txt"), b"keep").unwrap();
        let v2 = zst(&pack(&[("api-2.jar", b"two"), ("nested/lib.jar", b"we2")]));
        assert!(install_from(&v2, "bbbb", &dir).unwrap());
        assert!(!dir.join("api-1.jar").exists());
        assert_eq!(fs::read(dir.join("api-2.jar")).unwrap(), b"two");
        assert_eq!(fs::read(dir.join("nested/lib.jar")).unwrap(), b"we2");
        assert!(dir.join("mine.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_empty_bundle_or_a_bad_name_writes_nothing() {
        let dir = temp("empty");
        assert!(!install_from(&[], "", &dir).unwrap());
        assert!(!dir.exists());
        let evil = zst(&pack(&[("../escape.jar", b"x")]));
        assert!(install_from(&evil, "cccc", &dir).is_err());
        assert!(!dir.join("../escape.jar").exists());
        let cut = pack(&[("a.jar", b"abc")]);
        assert!(entries(&cut[..cut.len() - 1]).is_err());
        // A damaged compressed archive fails before any file is written.
        let packed = zst(&cut);
        assert!(install_from(&packed[..packed.len() - 2], "dddd", &dir).is_err());
        assert!(!dir.exists());
    }
}
