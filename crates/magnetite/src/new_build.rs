// Puts a newer published build in the place of the file this server runs from.

use anyhow::{Context, Result, ensure};
use magnetite_anvil::files::beside;
use magnetite_data::version::VERSION_NAME;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Cursor};
use std::path::{Path, PathBuf};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(15 * 60);
// The names a published zip and the server inside it have here.
const PLATFORM: &str = if cfg!(windows) {
    "windows-x86_64"
} else {
    "linux-x86_64"
};
const BINARY: &str = if cfg!(windows) {
    "magnetite.exe"
} else {
    "magnetite"
};
// Ends the name of a file that ran while a newer build took its place.
const REPLACED: &str = ".replaced";

/// One file of a release.
#[derive(Deserialize)]
pub(crate) struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

/// Deletes the file an earlier update left behind.
pub(crate) fn clean_up(own: &Path) {
    let _ = fs::remove_file(beside(own, REPLACED));
}

/// Downloads a build and puts it in the place of the given file.
pub(crate) async fn install(build: u32, assets: &[Asset], own: PathBuf) -> Result<()> {
    let name = format!("magnetite-{VERSION_NAME}-build.{build}-{PLATFORM}.zip");
    let asset = assets
        .iter()
        .find(|a| a.name == name)
        .with_context(|| format!("the release has no {name}"))?;
    let digest = asset.digest.clone().context("it has no checksum")?;
    let zip = magnetite_net::fetch::download(&asset.browser_download_url, TIMEOUT).await?;
    tokio::task::spawn_blocking(move || unpack(&zip, &digest, &own)).await?
}

fn unpack(zip: &[u8], digest: &str, own: &Path) -> Result<()> {
    let sum: String = Sha256::digest(zip)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    ensure!(
        digest.strip_prefix("sha256:") == Some(&*sum),
        "the download does not match its checksum"
    );
    let mut zip = zip::ZipArchive::new(Cursor::new(zip))?;
    let new = beside(own, ".new");
    let done = write(&mut zip.by_name(BINARY)?, &new, own).and_then(|()| swap(&new, own));
    if done.is_err() {
        let _ = fs::remove_file(&new);
    }
    done.with_context(|| format!("replacing {}", own.display()))
}

// Writes the new file with the rights of the old one.
fn write(from: &mut impl io::Read, new: &Path, own: &Path) -> io::Result<()> {
    let rights = fs::metadata(own)?.permissions();
    let mut file = fs::File::create(new)?;
    io::copy(from, &mut file)?;
    file.sync_all()?;
    fs::set_permissions(new, rights)
}

// Windows lets a running program move away but not be overwritten.
fn swap(new: &Path, own: &Path) -> io::Result<()> {
    if fs::rename(new, own).is_ok() {
        return Ok(());
    }
    let old = beside(own, REPLACED);
    fs::rename(own, &old)?;
    fs::rename(new, own).inspect_err(|_| {
        let _ = fs::rename(&old, own);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_build_replaces_the_server_only_with_its_checksum() {
        let dir = std::env::temp_dir().join(format!("magnetite-new-build-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let own = dir.join("server");
        fs::write(&own, "old").unwrap();
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(BINARY, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"new").unwrap();
        let zip = zip.finish().unwrap().into_inner();
        let sum: String = Sha256::digest(&zip)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert!(unpack(&zip, &format!("sha256:{}", "0".repeat(64)), &own).is_err());
        assert!(unpack(&zip, &sum, &own).is_err());
        assert_eq!(fs::read(&own).unwrap(), b"old");
        unpack(&zip, &format!("sha256:{sum}"), &own).unwrap();
        assert_eq!(fs::read(&own).unwrap(), b"new");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        fs::remove_dir_all(&dir).unwrap();
    }
}
