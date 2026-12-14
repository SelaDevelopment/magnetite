// Libraries folders for the JVM tests, made from the bridge bundle.

use std::fs;
use std::path::{Path, PathBuf};

/// The authlib jar cached for tests, the plugin cache copy or the one the vanilla extract unpacked.
pub(crate) fn cached_authlib() -> Option<PathBuf> {
    let generated = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generated");
    let v = crate::authlib::VERSION;
    [
        generated.join(format!("plugin-cache/authlib-{v}.jar")),
        generated.join(format!(
            "bundler/libraries/com/mojang/authlib/{v}/authlib-{v}.jar"
        )),
    ]
    .into_iter()
    .find(|p| p.is_file())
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
