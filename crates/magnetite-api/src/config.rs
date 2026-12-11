use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Failure while loading or saving a config file.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// Reading or writing the file failed.
    #[error("could not access {}: {source}", path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// The cause.
        #[source]
        source: std::io::Error,
    },
    /// The file is not valid TOML for the target type.
    #[error("invalid config {}: {message}", path.display())]
    Parse {
        /// The file.
        path: PathBuf,
        /// Parser message with line and column.
        message: String,
    },
    /// The defaults could not be written as TOML.
    #[error("could not serialize config: {0}")]
    Serialize(String),
}

fn io_error(path: &Path, source: std::io::Error) -> ConfigError {
    ConfigError::Io {
        path: path.to_owned(),
        source,
    }
}

/// Parses TOML text into a typed config.
pub fn from_toml_str<T: DeserializeOwned>(text: &str) -> Result<T, ConfigError> {
    toml::from_str(text).map_err(|e| ConfigError::Parse {
        path: PathBuf::from("inline"),
        message: e.to_string(),
    })
}

/// Formats a typed config as pretty TOML.
pub fn to_toml_string<T: Serialize>(value: &T) -> Result<String, ConfigError> {
    toml::to_string_pretty(value).map_err(|e| ConfigError::Serialize(e.to_string()))
}

/// Loads a TOML file.
pub fn load<T: DeserializeOwned>(path: impl AsRef<Path>) -> Result<T, ConfigError> {
    let path = path.as_ref();
    let text = fs::read_to_string(path).map_err(|e| io_error(path, e))?;
    toml::from_str(&text).map_err(|e| ConfigError::Parse {
        path: path.to_owned(),
        message: e.to_string(),
    })
}

/// Loads a TOML file or writes the defaults if missing. Fields added later need serde default.
pub fn load_or_create<T>(path: impl AsRef<Path>) -> Result<T, ConfigError>
where
    T: DeserializeOwned + Serialize + Default,
{
    let path = path.as_ref();
    match fs::read_to_string(path) {
        Ok(text) => toml::from_str(&text).map_err(|e| ConfigError::Parse {
            path: path.to_owned(),
            message: e.to_string(),
        }),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let value = T::default();
            save(path, &value)?;
            Ok(value)
        }
        Err(e) => Err(io_error(path, e)),
    }
}

/// Writes a typed config as TOML, creating parent folders.
pub fn save<T: Serialize>(path: impl AsRef<Path>, value: &T) -> Result<(), ConfigError> {
    let path = path.as_ref();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| io_error(parent, e))?;
    }
    let text = to_toml_string(value)?;
    fs::write(path, text).map_err(|e| io_error(path, e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    #[serde(default)]
    struct Settings {
        greeting: String,
        radius: u32,
    }

    impl Default for Settings {
        fn default() -> Self {
            Self {
                greeting: "hi".into(),
                radius: 8,
            }
        }
    }

    #[test]
    fn parses_with_defaults() {
        let s: Settings = from_toml_str("radius = 3").unwrap();
        assert_eq!(
            s,
            Settings {
                greeting: "hi".into(),
                radius: 3
            }
        );
        assert!(matches!(
            from_toml_str::<Settings>("radius = \"x\""),
            Err(ConfigError::Parse { .. })
        ));
    }

    #[test]
    fn creates_then_reloads() {
        let dir = std::env::temp_dir().join(format!("magnetite-api-config-{}", std::process::id()));
        let file = dir.join("nested").join("config.toml");
        let _ = fs::remove_dir_all(&dir);
        let first: Settings = load_or_create(&file).unwrap();
        assert_eq!(first, Settings::default());
        fs::write(&file, "greeting = \"hello\"\n").unwrap();
        let second: Settings = load_or_create(&file).unwrap();
        assert_eq!(second.greeting, "hello");
        assert_eq!(second.radius, 8);
        let _ = fs::remove_dir_all(&dir);
    }
}
