// Reads and replaces saved files without losing what is there.

use std::ffi::OsString;
use std::fs;
use std::io::{Error, ErrorKind, Result};
use std::path::{Path, PathBuf};

/// True when the bytes themselves are wrong and another try gives the same.
pub fn is_damage(e: &Error) -> bool {
    matches!(
        e.kind(),
        ErrorKind::InvalidData | ErrorKind::InvalidInput | ErrorKind::UnexpectedEof
    )
}

/// The path with an ending behind its whole name.
pub fn beside(path: &Path, ending: &str) -> PathBuf {
    let mut name = OsString::from(path.file_name().unwrap_or_default());
    name.push(ending);
    path.with_file_name(name)
}

/// The bytes of a file. None when there is no such file.
pub fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Replaces a file in one step where that works.
pub fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    // A link keeps leading to its file.
    let real = path.is_symlink().then(|| fs::canonicalize(path).ok());
    let path = real.flatten().unwrap_or_else(|| path.to_owned());
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let part = beside(&path, ".part");
    match fs::write(&part, bytes) {
        Ok(()) => {
            if let Ok(old) = fs::metadata(&path) {
                let _ = fs::set_permissions(&part, old.permissions());
            }
            if fs::rename(&part, &path).is_ok() {
                return Ok(());
            }
        }
        Err(e) if !is_closed(&e) => return Err(e),
        Err(_) => {}
    }
    // A file that is mounted on its own can only be written in place.
    fs::write(&path, bytes)?;
    let _ = fs::remove_file(&part);
    Ok(())
}

// True when a folder takes no new files.
fn is_closed(e: &Error) -> bool {
    matches!(
        e.kind(),
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem
    )
}

/// Copies a damaged file so that the next save does not take it away.
pub fn set_aside(path: &Path) -> Result<()> {
    let kept = beside(path, ".damaged");
    fs::copy(path, &kept)?;
    tracing::error!(
        "{} is damaged, a copy is kept in {}",
        path.display(),
        kept.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_replaced_whole_and_damaged_ones_stay() {
        let dir = std::env::temp_dir().join(format!("magnetite-files-{}", std::process::id()));
        let path = dir.join("a/list.json");
        assert_eq!(read(&path).unwrap(), None);
        replace(&path, b"one").unwrap();
        replace(&path, b"two").unwrap();
        assert_eq!(read(&path).unwrap().unwrap(), b"two");
        assert_eq!(fs::read_dir(dir.join("a")).unwrap().count(), 1);
        set_aside(&path).unwrap();
        replace(&path, b"three").unwrap();
        assert_eq!(fs::read(dir.join("a/list.json.damaged")).unwrap(), b"two");
        assert!(read(&dir).is_err(), "a folder is no missing file");
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_stays_linked_and_keeps_its_rights() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = std::env::temp_dir().join(format!("magnetite-links-{}", std::process::id()));
        let shared = dir.join("shared.json");
        replace(&shared, b"one").unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o600)).unwrap();
        let link = dir.join("list.json");
        symlink(&shared, &link).unwrap();
        replace(&link, b"two").unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read(&shared).unwrap(), b"two");
        let mode = fs::metadata(&shared).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let _ = fs::remove_dir_all(dir);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_cannot_move_is_written_in_place() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("magnetite-in-place-{}", std::process::id()));
        let path = dir.join("list.json");
        replace(&path, b"one").unwrap();
        // Others may read and write it but not take it away.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(3)
            .open(&path)
            .unwrap();
        replace(&path, b"second").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"second");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        drop(held);
        let _ = fs::remove_dir_all(dir);
    }
}
