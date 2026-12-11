// Mojang authlib for plugins, never shipped. It is downloaded at first start like Paper does.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The authlib version the official 26.3 version manifest lists.
pub(crate) const VERSION: &str = "10.0.77";
// The manifest path, kept below the libraries folder like the launcher keeps it.
const PATH: &str = "com/mojang/authlib/10.0.77/authlib-10.0.77.jar";
const URL: &str = "https://libraries.minecraft.net/com/mojang/authlib/10.0.77/authlib-10.0.77.jar";
const SHA1: &str = "add8754cda96cf0cd840441632875648836f8a71";
const SIZE: usize = 152_645;
const TIMEOUT: Duration = Duration::from_secs(30);

// True for the exact jar the manifest names.
fn genuine(data: &[u8]) -> bool {
    data.len() == SIZE && magnetite_net::fetch::sha1_hex(data) == SHA1
}

/// The verified jar below a libraries folder, None when it is missing or damaged.
pub(crate) fn locate(libraries: &Path) -> Option<PathBuf> {
    let path = libraries.join(PATH);
    let data = fs::read(&path).ok()?;
    genuine(&data).then_some(path)
}

/// The marker jar for a server without authlib. It only names the profile type.
pub(crate) fn absent_marker(libraries: &Path) -> Option<PathBuf> {
    let path = libraries.join("fallback/magnetite-authlib-absent.jar");
    path.is_file().then_some(path)
}

/// Stores the jar below a libraries folder once its size and SHA1 match the manifest.
pub(crate) fn store(libraries: &Path, data: &[u8]) -> io::Result<PathBuf> {
    if !genuine(data) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the download does not match the SHA1 of the version manifest",
        ));
    }
    let path = libraries.join(PATH);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    // A cut download never takes the real name.
    let part = path.with_extension("jar.part");
    fs::write(&part, data)?;
    fs::rename(&part, &path)?;
    Ok(path)
}

/// Downloads authlib unless a verified copy is there. A failure logs one warning.
pub(crate) fn fetch(libraries: &Path) {
    if locate(libraries).is_some() {
        return;
    }
    // Without bridge libraries there is no JVM to give it to.
    if !libraries.is_dir() && !crate::libraries::embedded() {
        return;
    }
    match download(URL, TIMEOUT).and_then(|data| store(libraries, &data).map_err(Into::into)) {
        Ok(path) => tracing::info!("downloaded Mojang authlib {VERSION} to {}", path.display()),
        Err(e) => tracing::warn!(
            "could not download Mojang authlib {VERSION} from {URL} ({e:#}), plugins get the \
             profile API without com.mojang.authlib"
        ),
    }
}

/// Downloads a file whole on a short lived runtime of its own thread, away from any caller runtime.
pub(crate) fn download(url: &'static str, timeout: Duration) -> anyhow::Result<Vec<u8>> {
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(magnetite_net::fetch::download(url, timeout))
    })
    .join()
    .map_err(|_| anyhow::anyhow!("the download thread panicked"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("magnetite-authlib-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn only_the_manifest_jar_is_stored_or_found() {
        let dir = temp("store");
        let fake = vec![7u8; SIZE];
        assert!(store(&dir, &fake).is_err());
        assert!(!dir.join(PATH).exists());
        // A damaged file in place is not used.
        fs::create_dir_all(dir.join(PATH).parent().unwrap()).unwrap();
        fs::write(dir.join(PATH), &fake).unwrap();
        assert_eq!(locate(&dir), None);
        if let Some(real) = jvm_tests::cached_jar() {
            let data = fs::read(real).unwrap();
            let path = store(&dir, &data).unwrap();
            assert_eq!(path, dir.join(PATH));
            assert_eq!(locate(&dir), Some(path));
            assert!(!dir.join(PATH).with_extension("jar.part").exists());
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_fetched_without_bridge_libraries() {
        // A build with embedded libraries would download, which no test may do.
        if crate::libraries::embedded() {
            return;
        }
        let dir = temp("none");
        fetch(&dir);
        assert!(!dir.exists());
    }
}

#[cfg(test)]
#[path = "authlib_jvm_tests.rs"]
pub(crate) mod jvm_tests;
