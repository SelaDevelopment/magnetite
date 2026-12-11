use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A namespaced key made of a namespace and a path.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    namespace: String,
    path: String,
}

impl Key {
    /// The vanilla namespace.
    pub const MINECRAFT: &'static str = "minecraft";

    /// Builds a key and validates both parts.
    pub fn new(namespace: impl Into<String>, path: impl Into<String>) -> Result<Self, InvalidKey> {
        let namespace = namespace.into();
        let path = path.into();
        if namespace.is_empty() || !namespace.chars().all(is_namespace_char) {
            return Err(InvalidKey::new(
                format!("{namespace}:{path}"),
                "bad namespace",
            ));
        }
        if path.is_empty() || !path.chars().all(is_path_char) {
            return Err(InvalidKey::new(format!("{namespace}:{path}"), "bad path"));
        }
        Ok(Self { namespace, path })
    }

    /// Builds a key in the vanilla namespace. Panics on an invalid path.
    pub fn minecraft(path: &str) -> Self {
        Self::new(Self::MINECRAFT, path).expect("invalid minecraft key")
    }

    /// Parses a key. A missing namespace means the vanilla namespace.
    pub fn parse(input: &str) -> Result<Self, InvalidKey> {
        match input.split_once(':') {
            Some((namespace, path)) => Self::new(namespace, path),
            None => Self::new(Self::MINECRAFT, input),
        }
        .map_err(|e| InvalidKey::new(input.to_owned(), e.reason))
    }

    /// The namespace.
    pub fn namespace(&self) -> &str {
        &self.namespace
    }

    /// The path.
    pub fn path(&self) -> &str {
        &self.path
    }
}

fn is_namespace_char(c: char) -> bool {
    matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.')
}

fn is_path_char(c: char) -> bool {
    is_namespace_char(c) || c == '/'
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.namespace, self.path)
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Key({self})")
    }
}

impl FromStr for Key {
    type Err = InvalidKey;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}

impl Serialize for Key {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let s = String::deserialize(deserializer)?;
        Key::parse(&s).map_err(serde::de::Error::custom)
    }
}

/// A string that is not a valid key.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid key {input:?}: {reason}")]
pub struct InvalidKey {
    input: String,
    reason: &'static str,
}

impl InvalidKey {
    fn new(input: String, reason: &'static str) -> Self {
        Self { input, reason }
    }

    /// The rejected input.
    pub fn input(&self) -> &str {
        &self.input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_with_and_without_namespace() {
        let k = Key::parse("stone").unwrap();
        assert_eq!(k, Key::minecraft("stone"));
        let k: Key = "myplugin:items/wand".parse().unwrap();
        assert_eq!(k.namespace(), "myplugin");
        assert_eq!(k.path(), "items/wand");
        assert_eq!(k.to_string(), "myplugin:items/wand");
    }

    #[test]
    fn rejects_bad_keys() {
        assert!(Key::parse("Bad:key").is_err());
        assert!(Key::parse("ns:").is_err());
        assert!(Key::parse("a/b:c").is_err());
        assert_eq!(Key::parse("x y").unwrap_err().input(), "x y");
    }
}
