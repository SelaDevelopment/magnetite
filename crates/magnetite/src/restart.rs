// The restart command of a server without a JVM.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

static ASKED: AtomicBool = AtomicBool::new(false);

/// Remembers that the server should start again after it stopped.
pub(crate) fn ask() {
    ASKED.store(true, Ordering::Relaxed);
}

/// Runs the restart script when the restart command stopped the server.
pub fn restart_if_asked(dir: &Path) {
    if !ASKED.load(Ordering::Relaxed) {
        return;
    }
    let settings = std::fs::read_to_string(dir.join("spigot.yml")).unwrap_or_default();
    let name = script(&settings);
    let path = dir.join(&name);
    if !path.is_file() {
        tracing::info!("Startup script '{name}' does not exist! Stopping server.");
        return;
    }
    tracing::info!("Attempting to restart with {name}");
    if let Err(e) = run(&path).spawn() {
        tracing::error!("Could not run the restart script {name}: {e}");
    }
}

// The quotes keep the characters of the path away from cmd.
#[cfg(windows)]
fn run(script: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    let mut line = std::ffi::OsString::from("/c start \"\" cmd /k @\"");
    line.push(script);
    line.push("\"");
    let mut cmd = Command::new("cmd");
    cmd.raw_arg(line);
    cmd
}

#[cfg(not(windows))]
fn run(script: &Path) -> Command {
    let mut sh = Command::new("sh");
    sh.arg(script);
    sh
}

// The script spigot.yml names.
fn script(settings: &str) -> String {
    crate::config::yaml_text(settings, "settings", "restart-script")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "./start.sh".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spigot_yml_names_the_restart_script() {
        assert_eq!(script(""), "./start.sh");
        let text = "settings:\n  restart-script: ./again.sh\n";
        assert_eq!(script(text), "./again.sh");
    }
}
