// Libraries folders for the JVM tests, made from the bridge bundle and the local Mojang extract.

use super::{DIR, JARS, LIBRARIES, VERSION, strip_signature};
use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The bridge bundle and the test plugin jar, none with a skip note before the Java build ran.
pub(crate) fn artifacts() -> Option<(PathBuf, PathBuf)> {
    let java = root().join("java");
    let found = fs::read_dir(java.join("magnetite-testplugin/build/libs"))
        .ok()
        .and_then(|libs| {
            libs.filter_map(|e| e.ok().map(|e| e.path())).find(|p| {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                name.ends_with(".jar")
                    && !name.ends_with("-sources.jar")
                    && !name.ends_with("-javadoc.jar")
            })
        });
    let bundle = java.join("magnetite-bridge/build/bundle");
    let found = found
        .filter(|_| bundle.is_dir())
        .map(|plugin| (bundle, plugin));
    if found.is_none() {
        magnetite_data::skip_test(
            "the bridge bundle or test plugin is missing, run cargo xtask java",
        );
    }
    found
}

/// Ends the whole test process when the test runs five minutes, dropping the sender stops the watch.
pub(crate) fn watchdog(what: &str) -> std::sync::mpsc::Sender<()> {
    let what = what.to_owned();
    let (alive, watch) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        if let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
            watch.recv_timeout(std::time::Duration::from_secs(300))
        {
            eprintln!("the {what} test hung");
            std::process::exit(101);
        }
    });
    alive
}

/// A fresh libraries folder with the bridge jars, the fallback markers and this authlib jar.
pub(crate) fn with_authlib(bundle: &Path, dir: &Path, authlib: &Path) -> PathBuf {
    let _ = fs::remove_dir_all(dir);
    link_jars(bundle, dir);
    link_jars(&bundle.join("fallback"), &dir.join("fallback"));
    let data = fs::read(authlib).expect("cached authlib");
    crate::authlib::store(dir, &data).expect("the cached jar matches the manifest SHA1");
    dir.to_path_buf()
}

// Links or copies the jars of one folder into another.
fn link_jars(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("libraries folder");
    for entry in fs::read_dir(from).expect("bundle folder") {
        let from = entry.expect("bundle entry").path();
        if from.extension().is_some_and(|x| x == "jar") {
            let to = to.join(from.file_name().expect("jar name"));
            if fs::hard_link(&from, &to).is_err() {
                fs::copy(&from, &to).expect("copy a bridge jar");
            }
        }
    }
}

/// Adds Mojang's server jar from cargo xtask extract like a server with eula=true, false without it.
pub(crate) fn add_vanilla(libraries: &Path) -> bool {
    let bundler = root().join("generated/bundler");
    let server = bundler.join(format!("versions/{VERSION}/server-{VERSION}.jar"));
    let Ok(server) = fs::read(server) else {
        return false;
    };
    let dir = libraries.join(DIR);
    fs::create_dir_all(&dir).expect("vanilla folder");
    let path = dir.join(format!("server-{VERSION}.jar"));
    let stripped = strip_signature(&server).expect("the server jar unpacks");
    fs::write(&path, stripped).expect("write the server jar");
    let mut jars = vec![path];
    for lib in LIBRARIES {
        let Some(found) = library(&bundler.join("libraries"), lib) else {
            return false;
        };
        let to = dir.join(found.file_name().expect("jar name"));
        fs::copy(&found, &to).expect("copy a vanilla library");
        jars.push(to);
    }
    let _ = JARS.set(jars);
    JARS.get().is_some()
}

// The jar of one group and name among the extracted bundler libraries.
fn library(libraries: &Path, lib: &str) -> Option<PathBuf> {
    let (group, name) = lib.split_once(':')?;
    let folder = libraries.join(group.replace('.', "/")).join(name);
    fs::read_dir(folder)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|version| {
            fs::read_dir(version.path())
                .ok()?
                .filter_map(|f| f.ok().map(|f| f.path()))
                .find(|p| p.extension().is_some_and(|x| x == "jar"))
        })
}
