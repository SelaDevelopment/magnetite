// Java classes prepared by an earlier start.

use magnetite_jvm::JvmConfig;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

// The folder below the libraries folder.
const DIR: &str = ".magnetite-cache";
const PATCHED: &str = "minecraft-";
const PROPERTY: &str = "magnetite.patched-classes";

/// The folder of the prepared classes.
pub(crate) fn dir(libraries: &Path) -> PathBuf {
    libraries.join(DIR)
}

/// Tells the bridge where the changed Minecraft classes belong and uses them when they are there.
pub(crate) fn use_patched(jvm: &mut JvmConfig) {
    let jar = patched_jar(&jvm.libraries, &jvm.tail_jars);
    jvm.properties
        .push((PROPERTY.into(), jar.display().to_string()));
    add_patched(jvm);
}

/// Puts the changed Minecraft classes in front of Mojang's jars once they exist.
pub(crate) fn add_patched(jvm: &mut JvmConfig) {
    let named = jvm.properties.iter().find(|(name, _)| name == PROPERTY);
    if let Some(jar) = named.map(|(_, path)| PathBuf::from(path))
        && jar.is_file()
        && !jvm.tail_jars.contains(&jar)
    {
        jvm.tail_jars.insert(0, jar);
    }
}

// The jar with the Minecraft classes the bridge changed for these plugins.
fn patched_jar(libraries: &Path, minecraft: &[PathBuf]) -> PathBuf {
    let mut facts = String::from(crate::vanilla::plugin_record());
    for jar in jars(libraries).iter().chain(minecraft) {
        facts.push_str(&fact(jar));
    }
    let dir = dir(libraries);
    let name = format!("{PATCHED}{}.jar", key(&facts));
    forget_others(&dir, PATCHED, &name);
    dir.join(name)
}

fn jars(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .map(|read| read.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    found.retain(|p| p.extension().is_some_and(|x| x == "jar"));
    found.sort();
    found
}

/// What tells one version of a file from another.
pub(crate) fn fact(file: &Path) -> String {
    let meta = fs::metadata(file).ok();
    let len = meta.as_ref().map_or(0, fs::Metadata::len);
    let modified = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    format!("{len}\t{modified}\t{}\n", file.display())
}

/// A short name for some facts.
pub(crate) fn key(facts: &str) -> String {
    let mut hash = magnetite_net::fetch::sha1_hex(facts.as_bytes());
    hash.truncate(16);
    hash
}

/// Deletes the files of a kind that belong to older jars.
pub(crate) fn forget_others(dir: &Path, prefix: &str, keep: &str) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(prefix) && name != keep {
            let _ = fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_jar_gets_a_new_file_and_the_old_one_goes() {
        let dir = std::env::temp_dir().join(format!("magnetite-classes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join(DIR)).unwrap();
        fs::write(dir.join("bridge.jar"), "one").unwrap();
        let first = patched_jar(&dir, &[]);
        fs::write(&first, "").unwrap();
        assert_eq!(patched_jar(&dir, &[]), first);
        assert!(first.exists());
        fs::write(dir.join("bridge.jar"), "other").unwrap();
        assert_ne!(patched_jar(&dir, &[]), first);
        assert!(!first.exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
