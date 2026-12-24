// Mojang's server jar for plugins that use Minecraft classes.

use crate::config::Config;
use anyhow::{Context, Result, bail};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::{self, Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, UNIX_EPOCH};

/// The Minecraft version of the server jar.
pub(crate) const VERSION: &str = "26.4.1";
// The server download the official 26.4.1 version manifest lists.
const URL: &str =
    "https://piston-data.mojang.com/v1/objects/20079a472e74225dc17f924ae69eb7710b372f58/server.jar";
const SHA1: &str = "20079a472e74225dc17f924ae69eb7710b372f58";
const SIZE: usize = 64_187_408;
const TIMEOUT: Duration = Duration::from_secs(600);
// Libraries of the server the bridge bundle lacks.
const LIBRARIES: [&str; 10] = [
    "com.mojang:datafixerupper",
    "com.mojang:logging",
    "com.mojang:jtracy",
    "commons-io:commons-io",
    "at.yawk.lz4:lz4-java",
    "com.github.oshi:oshi-common",
    "com.github.oshi:oshi-core-ffm",
    "net.java.dev.jna:jna",
    "net.java.dev.jna:jna-platform",
    "net.sf.jopt-simple:jopt-simple",
];
// The folder below the libraries folder.
const DIR: &str = "minecraft";
const STAMP: &str = ".magnetite-vanilla-2";
const SCAN_CACHE: &str = ".magnetite-plugin-scan-2";
const EULA_URL: &str = "https://aka.ms/MinecraftEULA";

static JARS: OnceLock<Vec<PathBuf>> = OnceLock::new();
// The scan of the plugin jars.
static PLUGINS: OnceLock<String> = OnceLock::new();

/// Readies Mojang's server jar when plugins name Minecraft classes and the EULA is accepted.
pub(crate) fn prepare(config: &Config) {
    let libraries = Path::new(&config.libraries_dir);
    // Without bridge libraries there is no JVM to give it to.
    if !libraries.is_dir() && !crate::libraries::embedded() {
        return;
    }
    let dirs = [PathBuf::from(&config.plugins_dir), config.adapters_path()];
    let users = plugins_naming_minecraft(&dirs, &libraries.join(SCAN_CACHE));
    if users.is_empty() {
        return;
    }
    let names = users.join(", ");
    match eula_accepted(&config.server_dir.join("eula.txt")) {
        Ok(true) => {}
        Ok(false) => {
            tracing::warn!(
                "{names} use Minecraft classes, which come from Mojang's server jar. Set eula=true \
                 in eula.txt to agree to the Minecraft EULA at {EULA_URL}, and Magnetite downloads \
                 it from Mojang on the next start. Until then these plugins run without Minecraft \
                 classes"
            );
            return;
        }
        Err(e) => {
            tracing::warn!("could not read eula.txt ({e}), {names} run without Minecraft classes");
            return;
        }
    }
    if crate::authlib::locate(libraries).is_none() {
        tracing::warn!(
            "{names} run without Minecraft classes, which need Mojang authlib and it is missing"
        );
        return;
    }
    let jars = match locate(libraries) {
        Some(jars) => jars,
        None => {
            tracing::info!(
                "downloading the Minecraft {VERSION} server jar from Mojang for {names}"
            );
            match crate::authlib::download(URL, TIMEOUT).and_then(|data| install(libraries, &data))
            {
                Ok(jars) => jars,
                Err(e) => {
                    tracing::warn!(
                        "could not install the Minecraft {VERSION} server jar from {URL} ({e:#}), \
                         {names} run without Minecraft classes"
                    );
                    return;
                }
            }
        }
    };
    tracing::info!("Minecraft {VERSION} classes are on the plugin class path for {names}");
    let _ = JARS.set(jars);
}

/// The marker jar naming the server types when Mojang's server jar is absent.
pub(crate) fn absent_marker(libraries: &Path) -> Option<PathBuf> {
    let path = libraries.join("fallback/magnetite-vanilla-absent.jar");
    path.is_file().then_some(path)
}

/// The server jar and its libraries when plugins use Minecraft classes.
pub(crate) fn jars() -> Option<&'static [PathBuf]> {
    JARS.get().map(Vec::as_slice)
}

/// Names, sizes and times of the plugin jars.
pub(crate) fn plugin_record() -> &'static str {
    PLUGINS.get().map_or("", String::as_str)
}

/// Reads eula.txt and writes it when missing.
pub(crate) fn eula_accepted(path: &Path) -> io::Result<bool> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(text
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with('#') && !l.starts_with('!'))
            .filter_map(|l| l.split_once('='))
            .any(|(k, v)| k.trim() == "eula" && v.trim().eq_ignore_ascii_case("true"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs::write(
                path,
                format!(
                    "# Set eula=true to agree to the Minecraft EULA at {EULA_URL}.\n# Magnetite runs \
                     only after that, and downloads Mojang's server jar for plugins that use \
                     Minecraft classes.\n\
                     eula=false\n"
                ),
            )?;
            Ok(false)
        }
        Err(e) => Err(e),
    }
}

// Plugin jars whose classes name Minecraft classes.
fn plugins_naming_minecraft(dirs: &[PathBuf], cache: &Path) -> Vec<String> {
    let old: HashMap<String, (u64, u128, bool)> = fs::read_to_string(cache)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| {
            let mut f = l.splitn(4, '\t');
            let len = f.next()?.parse().ok()?;
            let modified = f.next()?.parse().ok()?;
            let names = f.next()? == "1";
            Some((f.next()?.to_owned(), (len, modified, names)))
        })
        .collect();
    let mut record = String::new();
    let mut found = Vec::new();
    for dir in dirs {
        let Ok(read) = fs::read_dir(dir) else {
            continue;
        };
        let mut jars: Vec<PathBuf> = read
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "jar") && p.is_file())
            .collect();
        jars.sort();
        for jar in jars {
            let Ok(meta) = fs::metadata(&jar) else {
                continue;
            };
            let key = jar.display().to_string();
            let len = meta.len();
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            let names = match old.get(&key) {
                Some(&(l, m, n)) if l == len && m == modified => n,
                _ => names_minecraft(&jar).unwrap_or(false),
            };
            record.push_str(&format!("{len}\t{modified}\t{}\t{key}\n", u8::from(names)));
            if names {
                let stem = jar.file_stem().unwrap_or_default().to_string_lossy();
                found.push(stem.into_owned());
            }
        }
    }
    if let Some(parent) = cache.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(cache, &record);
    let _ = PLUGINS.set(record);
    found
}

// True when a class of the jar names a Minecraft class.
fn names_minecraft(jar: &Path) -> Result<bool> {
    let mut zip = zip::ZipArchive::new(io::BufReader::new(fs::File::open(jar)?))?;
    let mut buf = Vec::new();
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        if !entry.name()?.ends_with(".class") {
            continue;
        }
        buf.clear();
        entry.read_to_end(&mut buf)?;
        if NEEDS.iter().any(|needle| contains(&buf, needle)) {
            return Ok(true);
        }
    }
    Ok(false)
}

// The last one is an API method that Minecraft's classes answer.
const NEEDS: [&[u8]; 3] = [b"net/minecraft/", b"net.minecraft.", b"computeTooltipLines"];

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

// The jars a verified install wrote.
fn locate(libraries: &Path) -> Option<Vec<PathBuf>> {
    locate_stamped(libraries, SHA1)
}

fn locate_stamped(libraries: &Path, stamp: &str) -> Option<Vec<PathBuf>> {
    let dir = libraries.join(DIR);
    let text = fs::read_to_string(dir.join(STAMP)).ok()?;
    let mut lines = text.lines();
    if lines.next()? != stamp {
        return None;
    }
    let jars: Option<Vec<PathBuf>> = lines
        .map(|l| {
            let (name, size) = l.split_once('\t')?;
            let path = dir.join(plain_name(name)?);
            (fs::metadata(&path).ok()?.len() == size.parse::<u64>().ok()?).then_some(path)
        })
        .collect();
    jars.filter(|j| !j.is_empty())
}

// Unpacks the server jar and the libraries the bridge lacks from the downloaded bundler.
fn install(libraries: &Path, bundler: &[u8]) -> Result<Vec<PathBuf>> {
    if bundler.len() != SIZE || magnetite_net::fetch::sha1_hex(bundler) != SHA1 {
        bail!("the download does not match the SHA1 of the version manifest");
    }
    install_from(libraries, bundler, SHA1)
}

// One line of a bundler list.
struct Listed {
    sha256: String,
    id: String,
    path: String,
}

fn install_from(libraries: &Path, bundler: &[u8], stamp: &str) -> Result<Vec<PathBuf>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bundler))?;
    let versions = listed(&mut zip, "versions")?;
    let libs = listed(&mut zip, "libraries")?;
    let server = versions
        .iter()
        .find(|e| e.id == VERSION)
        .with_context(|| format!("the bundler lists no {VERSION} server"))?;
    let mut files = vec![(
        format!("server-{VERSION}.jar"),
        strip_signature(&checked(&mut zip, "versions", server)?)?,
    )];
    for lib in LIBRARIES {
        let entry = libs
            .iter()
            .find(|e| e.id.rsplit_once(':').is_some_and(|(name, _)| name == lib))
            .with_context(|| format!("the bundler lists no {lib}"))?;
        let name = entry
            .path
            .rsplit('/')
            .next()
            .and_then(plain_name)
            .with_context(|| format!("odd library path {}", entry.path))?;
        files.push((name.to_owned(), checked(&mut zip, "libraries", entry)?));
    }
    let dir = libraries.join(DIR);
    // Files of another version go first.
    let old = fs::read_to_string(dir.join(STAMP)).unwrap_or_default();
    for name in old.lines().skip(1).filter_map(|l| l.split('\t').next()) {
        if let Some(name) = plain_name(name) {
            let _ = fs::remove_file(dir.join(name));
        }
    }
    fs::create_dir_all(&dir)?;
    let mut record = String::from(stamp);
    let mut jars = Vec::new();
    for (name, data) in &files {
        let path = dir.join(name);
        // A cut write never takes the real name.
        let part = path.with_extension("jar.part");
        fs::write(&part, data)?;
        fs::rename(&part, &path)?;
        record.push_str(&format!("\n{name}\t{}", data.len()));
        jars.push(path);
    }
    fs::write(dir.join(STAMP), record)?;
    Ok(jars)
}

// A jar file name without any path part.
fn plain_name(name: &str) -> Option<&str> {
    (name.ends_with(".jar") && !name.contains(['/', '\\']) && !name.starts_with('.'))
        .then_some(name)
}

fn listed(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, kind: &str) -> Result<Vec<Listed>> {
    let mut text = String::new();
    zip.by_name(&format!("META-INF/{kind}.list"))
        .with_context(|| format!("not a server bundler, no {kind} list"))?
        .read_to_string(&mut text)?;
    Ok(text
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            Some(Listed {
                sha256: f.next()?.to_owned(),
                id: f.next()?.to_owned(),
                path: f.next()?.to_owned(),
            })
        })
        .collect())
}

// A file of the bundler once it matches the SHA-256 the bundler lists for it.
fn checked(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, kind: &str, e: &Listed) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    zip.by_name(&format!("META-INF/{kind}/{}", e.path))
        .with_context(|| format!("the bundler lacks {}", e.path))?
        .read_to_end(&mut data)?;
    let sum: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if !sum.eq_ignore_ascii_case(&e.sha256) {
        bail!("{} does not match the SHA-256 of the bundler", e.path);
    }
    Ok(data)
}

// The server jar without its signature.
fn strip_signature(jar: &[u8]) -> Result<Vec<u8>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(jar))?;
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::with_capacity(jar.len())));
    for i in 0..zip.len() {
        let name = zip
            .name_for_index(i)
            .and_then(Result::ok)
            .unwrap_or_default()
            .into_owned();
        if signature_file(&name) {
            continue;
        }
        if name.eq_ignore_ascii_case("META-INF/MANIFEST.MF") {
            let mut text = String::new();
            zip.by_index(i)?.read_to_string(&mut text)?;
            // Only the main section stays.
            let main = text.replace("\r\n", "\n");
            let main = main.split("\n\n").next().unwrap_or_default().trim_end();
            out.start_file(name, zip::write::SimpleFileOptions::default())?;
            out.write_all(main.replace('\n', "\r\n").as_bytes())?;
            out.write_all(b"\r\n\r\n")?;
            continue;
        }
        out.raw_copy_file(zip.by_index_raw(i)?)?;
    }
    Ok(out.finish()?.into_inner())
}

fn signature_file(name: &str) -> bool {
    let Some(file) = name.strip_prefix("META-INF/") else {
        return false;
    };
    let upper = file.to_ascii_uppercase();
    !file.contains('/')
        && (upper.starts_with("SIG-")
            || [".SF", ".RSA", ".DSA", ".EC"]
                .iter()
                .any(|x| upper.ends_with(x)))
}

#[cfg(test)]
#[path = "jvm_test_libs.rs"]
pub(crate) mod jvm_test_libs;

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("magnetite-vanilla-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn jar(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in files {
            w.start_file(*name, SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    fn sha256(data: &[u8]) -> String {
        Sha256::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    const SIGNED_MANIFEST: &[u8] = b"Manifest-Version: 1.0\r\nMain-Class: net.minecraft.server.Main\r\n\r\nName: net/minecraft/server/Bootstrap.class\r\nSHA-384-Digest: abc\r\n\r\n";

    // A bundler.
    fn bundler(broken: bool) -> Vec<u8> {
        let server = jar(&[
            ("META-INF/MANIFEST.MF", SIGNED_MANIFEST),
            ("META-INF/MOJANGCS.SF", b"sig"),
            ("META-INF/MOJANGCS.RSA", b"sig"),
            ("net/minecraft/server/Bootstrap.class", b"class"),
        ]);
        let mut versions = format!(
            "{}\t{VERSION}\t{VERSION}/server-{VERSION}.jar\n",
            sha256(&server)
        );
        let server_path = format!("META-INF/versions/{VERSION}/server-{VERSION}.jar");
        let mut entries: Vec<(String, Vec<u8>)> = vec![(server_path, server)];
        let mut libs = String::new();
        for (i, lib) in LIBRARIES.iter().enumerate() {
            let (group, name) = lib.split_once(':').unwrap();
            let path = format!("{}/{name}/1.0/{name}-1.0.jar", group.replace('.', "/"));
            let data = jar(&[("x.class", name.as_bytes())]);
            let sum = if broken && i == 2 {
                sha256(b"other")
            } else {
                sha256(&data)
            };
            libs.push_str(&format!("{sum}\t{lib}:1.0\t{path}\n"));
            entries.push((format!("META-INF/libraries/{path}"), data));
        }
        // A library the bridge has already stays in the bundler.
        libs.push_str(&format!(
            "{}\tcom.google.code.gson:gson:2.14.0\tcom/google/code/gson/gson/2.14.0/gson-2.14.0.jar\n",
            sha256(b"")
        ));
        versions.push('\n');
        entries.push(("META-INF/versions.list".into(), versions.into_bytes()));
        entries.push(("META-INF/libraries.list".into(), libs.into_bytes()));
        let refs: Vec<(&str, &[u8])> = entries
            .iter()
            .map(|(n, d)| (n.as_str(), d.as_slice()))
            .collect();
        jar(&refs)
    }

    #[test]
    fn install_checks_hashes_strips_the_signature_and_is_found_again() {
        let dir = temp("install");
        assert!(install_from(&dir, &bundler(true), "test").is_err());
        assert_eq!(locate_stamped(&dir, "test"), None);

        let jars = install_from(&dir, &bundler(false), "test").unwrap();
        assert_eq!(jars.len(), 1 + LIBRARIES.len());
        assert_eq!(locate_stamped(&dir, "test"), Some(jars.clone()));
        assert_eq!(locate_stamped(&dir, "other"), None);
        assert!(install(&dir, &bundler(false)).is_err());

        let server = fs::read(&jars[0]).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(server.as_slice())).unwrap();
        let names: Vec<String> = zip
            .file_names()
            .filter_map(Result::ok)
            .map(std::borrow::Cow::into_owned)
            .collect();
        assert!(!names.iter().any(|n| signature_file(n)));
        assert!(names.contains(&"net/minecraft/server/Bootstrap.class".to_owned()));
        let mut manifest = String::new();
        zip.by_name("META-INF/MANIFEST.MF")
            .unwrap()
            .read_to_string(&mut manifest)
            .unwrap();
        assert!(manifest.contains("Main-Class: net.minecraft.server.Main"));
        assert!(!manifest.contains("Digest"));

        // A damaged file is not used.
        fs::write(&jars[1], b"cut").unwrap();
        assert_eq!(locate_stamped(&dir, "test"), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_jars_naming_minecraft_count() {
        let dir = temp("scan");
        let plugins = dir.join("plugins");
        fs::create_dir_all(&plugins).unwrap();
        let class = |text: &[u8]| jar(&[("a/B.class", text), ("plugin.yml", b"name: x")]);
        fs::write(
            plugins.join("Direct.jar"),
            class(b"\x01\x00net/minecraft/world/entity/Entity"),
        )
        .unwrap();
        fs::write(
            plugins.join("Reflects.jar"),
            class(b"\x01\x00net.minecraft.server.MinecraftServer"),
        )
        .unwrap();
        fs::write(
            plugins.join("Plain.jar"),
            class(b"\x01\x00org/bukkit/Bukkit"),
        )
        .unwrap();
        fs::write(plugins.join("notes.txt"), b"net/minecraft/").unwrap();
        let cache = dir.join("libraries").join(SCAN_CACHE);
        let dirs = [plugins.clone(), dir.join("missing")];
        assert_eq!(
            plugins_naming_minecraft(&dirs, &cache),
            ["Direct", "Reflects"]
        );
        assert_eq!(fs::read_to_string(&cache).unwrap().lines().count(), 3);
        // The second start reads the cache and finds the same.
        assert_eq!(
            plugins_naming_minecraft(&dirs, &cache),
            ["Direct", "Reflects"]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn eula_is_written_false_and_read_like_vanilla() {
        let dir = temp("eula");
        let path = dir.join("eula.txt");
        assert!(!eula_accepted(&path).unwrap());
        assert!(fs::read_to_string(&path).unwrap().contains("eula=false"));
        assert!(!eula_accepted(&path).unwrap());
        fs::write(&path, "#eula=true\neula = TRUE\n").unwrap();
        assert!(eula_accepted(&path).unwrap());
        fs::write(&path, "#eula=true\neula=false\n").unwrap();
        assert!(!eula_accepted(&path).unwrap());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_prepared_without_bridge_libraries() {
        // A build with embedded libraries would download.
        if crate::libraries::embedded() {
            return;
        }
        let dir = temp("none");
        let config = Config {
            libraries_dir: dir.join("libraries").display().to_string(),
            plugins_dir: dir.join("plugins").display().to_string(),
            server_dir: dir.clone(),
            ..Config::default()
        };
        prepare(&config);
        assert!(!dir.join("eula.txt").exists());
        assert!(jars().is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
