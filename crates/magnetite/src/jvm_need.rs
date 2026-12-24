// Decides whether anything on this server needs the JVM.

use crate::Config;
use std::path::Path;

// What a new commands.yml holds.
const COMMANDS: [&str; 5] = [
    "command-block-overrides: []",
    "ignore-vanilla-permissions: false",
    "aliases:",
    "icanhasbukkit:",
    "- version $1-",
];

/// True when a plugin, an adapter or a changed Bukkit command or permission file needs the JVM.
pub(crate) fn jvm_needed(config: &Config) -> bool {
    has_jar(Path::new(&config.plugins_dir))
        || has_jar(&config.adapters_path())
        || changed(&config.server_dir.join("commands.yml"), &COMMANDS)
        || changed(&config.server_dir.join("permissions.yml"), &[])
}

/// Makes the folders that hold plugins and adapters.
pub(crate) fn make_folders(config: &Config) {
    for dir in [config.plugins_dir.clone().into(), config.adapters_path()] {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            tracing::warn!("could not create {}: {e}", dir.display());
        }
    }
}

// Update folders hold jars that move into the plugins folder.
fn has_jar(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|found| {
        found.flatten().any(|e| {
            let path = e.path();
            path.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("jar"))
                || path.file_name().is_some_and(|n| n == "update") && has_jar(&path)
        })
    })
}

// True when a file holds other lines than the usual ones.
fn changed(file: &Path, usual: &[&str]) -> bool {
    let Ok(text) = std::fs::read_to_string(file) else {
        return file.exists();
    };
    let mut lines = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .peekable();
    lines.peek().is_some() && !lines.eq(usual.iter().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_runs_only_for_jars_and_changed_bukkit_files() {
        let dir = std::env::temp_dir().join(format!("magnetite-need-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let config = Config {
            server_dir: dir.clone(),
            plugins_dir: dir.join("plugins").display().to_string(),
            ..Config::default()
        };
        assert!(!jvm_needed(&config));
        make_folders(&config);
        assert!(dir.join("adapters").is_dir());
        std::fs::create_dir_all(dir.join("plugins/data")).unwrap();
        std::fs::write(dir.join("plugins/data/library.jar"), "").unwrap();
        std::fs::write(dir.join("permissions.yml"), "# nothing\n").unwrap();
        let usual = "# Notes\r\n".to_owned() + &COMMANDS.join("\r\n");
        std::fs::write(dir.join("commands.yml"), &usual).unwrap();
        assert!(!jvm_needed(&config));

        std::fs::write(dir.join("commands.yml"), usual + "\n  hi:\n  - say hi\n").unwrap();
        assert!(jvm_needed(&config));
        std::fs::remove_file(dir.join("commands.yml")).unwrap();
        std::fs::write(dir.join("permissions.yml"), "a.b:\n  default: true\n").unwrap();
        assert!(jvm_needed(&config));
        std::fs::remove_file(dir.join("permissions.yml")).unwrap();
        for jar in [
            "plugins/Some.JAR",
            "adapters/some.jar",
            "plugins/update/new.jar",
        ] {
            let jar = dir.join(jar);
            std::fs::create_dir_all(jar.parent().unwrap()).unwrap();
            assert!(!jvm_needed(&config));
            std::fs::write(&jar, "").unwrap();
            assert!(jvm_needed(&config));
            std::fs::remove_file(&jar).unwrap();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
