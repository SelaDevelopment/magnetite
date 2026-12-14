use std::path::Path;

/// Every vanilla server.properties key with its default, except distances and the secret.
pub const DEFAULTS: &[(&str, &str)] = &[
    ("accepts-transfers", "false"),
    ("allow-flight", "false"),
    ("allowed-connection-ids", ""),
    ("broadcast-console-to-ops", "true"),
    ("broadcast-rcon-to-ops", "true"),
    ("bug-report-link", ""),
    ("chat-spam-threshold-seconds", "10"),
    ("command-spam-threshold-seconds", "10"),
    ("difficulty", "easy"),
    ("enable-code-of-conduct", "false"),
    ("enable-jmx-monitoring", "false"),
    ("enable-legacy-status", "true"),
    ("enable-query", "false"),
    ("enable-rcon", "false"),
    ("enable-status", "true"),
    ("enforce-secure-profile", "true"),
    ("enforce-whitelist", "false"),
    ("entity-broadcast-range-percentage", "100"),
    ("force-gamemode", "false"),
    ("function-permission-level", "2"),
    ("gamemode", "survival"),
    ("generate-structures", "true"),
    ("generator-settings", "{}"),
    ("hardcore", "false"),
    ("hide-online-players", "false"),
    ("initial-disabled-packs", ""),
    ("initial-enabled-packs", "vanilla"),
    ("key-rotation-period-seconds", "60"),
    ("level-name", "world"),
    ("level-seed", ""),
    ("level-type", "minecraft:normal"),
    ("log-ips", "true"),
    ("management-server-allowed-origins", ""),
    ("management-server-enabled", "false"),
    ("management-server-host", "localhost"),
    ("management-server-port", "0"),
    ("management-server-tls-enabled", "true"),
    ("management-server-tls-keystore", ""),
    ("management-server-tls-keystore-password", ""),
    ("max-chained-neighbor-updates", "1000000"),
    ("max-players", "20"),
    ("max-tick-time", "60000"),
    ("max-world-size", "29999984"),
    ("motd", "A Minecraft Server"),
    ("network-compression-threshold", "256"),
    ("online-mode", "true"),
    ("op-permission-level", "4"),
    ("pause-when-empty-seconds", "60"),
    ("player-idle-timeout", "0"),
    ("prevent-proxy-connections", "false"),
    ("query.port", "25565"),
    ("rate-limit", "0"),
    ("rcon.password", ""),
    ("rcon.port", "25575"),
    ("region-file-compression", "deflate"),
    ("require-resource-pack", "false"),
    ("resource-pack", ""),
    ("resource-pack-id", ""),
    ("resource-pack-prompt", ""),
    ("resource-pack-sha1", ""),
    ("server-ip", ""),
    ("server-port", "25565"),
    ("simulation-distance", "4"),
    ("spawn-protection", "16"),
    ("status-contact-details", ""),
    ("status-heartbeat-interval", "0"),
    ("sync-chunk-writes", "true"),
    ("text-filtering-config", ""),
    ("text-filtering-version", "0"),
    ("use-native-transport", "true"),
    ("view-distance", "12"),
    ("white-list", "true"),
];

/// Old keys and the vanilla keys that replaced them.
const RENAMED: &[(&str, &str)] = &[
    ("accept-transfers", "accepts-transfers"),
    ("resource-pack-hash", "resource-pack-sha1"),
];

/// Characters of a management server secret.
const SECRET_CHARS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// A random 40 character secret.
pub fn generate_secret() -> String {
    let mut seed = uuid::Uuid::new_v4().as_u128() ^ uuid::Uuid::new_v4().as_u128().rotate_left(64);
    (0..40)
        .map(|_| {
            let c = SECRET_CHARS[(seed % SECRET_CHARS.len() as u128) as usize];
            seed /= SECRET_CHARS.len() as u128;
            if seed < SECRET_CHARS.len() as u128 {
                seed ^= uuid::Uuid::new_v4().as_u128();
            }
            c as char
        })
        .collect()
}

/// A server.properties file that keeps every key and the original order.
#[derive(Debug, Default)]
pub struct Properties {
    entries: Vec<(String, String)>,
}

// One escaped UTF 16 unit, the four digits after the u.
fn unit(chars: &mut std::str::Chars<'_>) -> Option<u16> {
    let hex: String = chars.by_ref().take(4).collect();
    u16::from_str_radix(&hex, 16).ok()
}

// The text of a file in UTF 8, or in Latin 1 when it is not valid UTF 8.
fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes)
        .unwrap_or_else(|e| e.as_bytes().iter().map(|&b| char::from(b)).collect())
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\u{c}'),
            Some('u') => {
                let Some(first) = unit(&mut chars) else {
                    continue;
                };
                let mut units = vec![first];
                // Characters outside the basic plane come as two escaped units.
                if (0xd800..0xdc00).contains(&first) && chars.as_str().starts_with("\\u") {
                    chars.next();
                    chars.next();
                    units.extend(unit(&mut chars));
                }
                out.extend(char::decode_utf16(units).flatten());
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn escape(s: &str, key: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for (i, c) in s.chars().enumerate() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            '=' | ':' | '#' | '!' => {
                out.push('\\');
                out.push(c);
            }
            ' ' if key || i == 0 => out.push_str("\\ "),
            c => out.push(c),
        }
    }
    out
}

impl Properties {
    /// Parses Java properties text.
    pub fn parse(text: &str) -> Self {
        let mut entries = Vec::new();
        let mut pending = String::new();
        for raw in text.lines() {
            let line = raw.trim_start();
            if pending.is_empty()
                && (line.is_empty() || line.starts_with('#') || line.starts_with('!'))
            {
                continue;
            }
            // A trailing odd backslash continues the line.
            let slashes = line.chars().rev().take_while(|&c| c == '\\').count();
            if slashes % 2 == 1 {
                pending.push_str(&line[..line.len() - 1]);
                continue;
            }
            pending.push_str(line);
            let logical = std::mem::take(&mut pending);
            let mut split = None;
            let mut prev_slash = false;
            for (i, c) in logical.char_indices() {
                if !prev_slash && (c == '=' || c == ':' || c.is_whitespace()) {
                    split = Some(i);
                    break;
                }
                prev_slash = c == '\\' && !prev_slash;
            }
            let (k, v) = match split {
                Some(i) => {
                    let rest = logical[i..].trim_start();
                    let rest = rest.strip_prefix(['=', ':']).unwrap_or(rest).trim_start();
                    (&logical[..i], rest)
                }
                None => (logical.as_str(), ""),
            };
            entries.push((unescape(k), unescape(v)));
        }
        Self { entries }
    }

    /// Value of a key.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Adds a key when it is missing.
    pub fn set_default(&mut self, key: &str, value: &str) {
        if self.get(key).is_none() {
            self.entries.push((key.into(), value.into()));
        }
    }

    /// Sets a key.
    pub fn set(&mut self, key: &str, value: &str) {
        match self.entries.iter_mut().find(|(k, _)| k == key) {
            Some(e) => e.1 = value.into(),
            None => self.entries.push((key.into(), value.into())),
        }
    }

    /// Removes a key and returns its value.
    pub fn remove(&mut self, key: &str) -> Option<String> {
        let at = self.entries.iter().position(|(k, _)| k == key)?;
        Some(self.entries.remove(at).1)
    }

    /// Moves values of old keys to the vanilla keys, keeping a vanilla value that is already set.
    pub fn migrate(&mut self) {
        for (old, new) in RENAMED {
            if let Some(v) = self.remove(old)
                && self.get(new).is_none_or(str::is_empty)
            {
                if *old == "resource-pack-hash" {
                    tracing::warn!(
                        "resource-pack-hash is deprecated. Please use resource-pack-sha1 instead."
                    );
                }
                self.set(new, &v);
            }
        }
    }

    /// Sets one key in a file and writes it back.
    pub fn update_file(path: &Path, key: &str, value: &str) -> std::io::Result<()> {
        let mut props = Self::load_or_create(path)?;
        props.set(key, value);
        std::fs::write(path, props.to_text())
    }

    /// Writes the file, keys sorted.
    pub fn to_text(&self) -> String {
        let mut sorted: Vec<&(String, String)> = self.entries.iter().collect();
        sorted.sort_by(|a, b| a.0.cmp(&b.0));
        let mut out = String::from("#Minecraft server properties\n");
        for (k, v) in sorted {
            out.push_str(&format!("{}={}\n", escape(k, true), escape(v, false)));
        }
        out
    }

    /// Loads the file, adds missing defaults and writes it back.
    pub fn load_or_create(path: &Path) -> std::io::Result<Self> {
        let text = match std::fs::read(path) {
            Ok(bytes) => decode(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let mut props = Self::parse(&text);
        let before = props.entries.clone();
        props.migrate();
        for (k, v) in DEFAULTS {
            props.set_default(k, v);
        }
        props.set_default("management-server-secret", &generate_secret());
        // Escaped characters are written back readable.
        if before != props.entries || text.contains("\\u") {
            std::fs::write(path, props.to_text())?;
        }
        Ok(props)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_vanilla_lines() {
        let p = Properties::parse(
            "#Minecraft server properties\n#Fri Nov 20\nserver-port=25570\nmotd=\\u00A7aHi there\nserver-ip=\nquery.port = 25570\nlevel-name\\:x=w\n",
        );
        assert_eq!(p.get("server-port"), Some("25570"));
        assert_eq!(p.get("motd"), Some("§aHi there"));
        assert_eq!(p.get("server-ip"), Some(""));
        assert_eq!(p.get("query.port"), Some("25570"));
        assert_eq!(p.get("level-name:x"), Some("w"));
    }

    #[test]
    fn defaults_cover_vanilla_and_migrate_old_keys() {
        let dir = std::env::temp_dir().join(format!("magnetite-props-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.properties");
        std::fs::write(
            &path,
            "accept-transfers=true\nresource-pack-hash=abc\nmotd=Hi\n",
        )
        .unwrap();
        let p = Properties::load_or_create(&path).unwrap();
        assert_eq!(p.get("accepts-transfers"), Some("true"));
        assert_eq!(p.get("accept-transfers"), None);
        assert_eq!(p.get("resource-pack-sha1"), Some("abc"));
        assert_eq!(p.get("white-list"), Some("true"));
        assert_eq!(p.get("pause-when-empty-seconds"), Some("60"));
        assert_eq!(p.get("function-permission-level"), Some("2"));
        assert_eq!(p.get("max-tick-time"), Some("60000"));
        assert_eq!(p.get("motd"), Some("Hi"));
        let secret = p.get("management-server-secret").unwrap().to_owned();
        assert_eq!(secret.len(), 40);
        assert!(secret.chars().all(|c| c.is_ascii_alphanumeric()));
        // Every key is written back, and a second load keeps the same secret.
        let again = Properties::load_or_create(&path).unwrap();
        assert_eq!(again.get("management-server-secret"), Some(secret.as_str()));
        for (k, _) in DEFAULTS {
            assert!(again.get(k).is_some(), "{k}");
        }
        assert_ne!(generate_secret(), generate_secret());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn characters_stay_readable_in_the_file() {
        let dir = std::env::temp_dir().join(format!("magnetite-motd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("server.properties");
        let motd = "§x§3§6§b§f§e§a§lᴛʜᴇ 😀\n§7ʙʏ";
        std::fs::write(&path, "motd=§x§3§6§b§f§e§a§lᴛʜᴇ 😀\\n§7ʙʏ\n").unwrap();
        let p = Properties::load_or_create(&path).unwrap();
        assert_eq!(p.get("motd"), Some(motd));
        let line = |path: &Path| {
            let text = std::fs::read_to_string(path).unwrap();
            let found = text.lines().find(|l| l.starts_with("motd=")).unwrap();
            found.to_owned()
        };
        assert_eq!(line(&path), "motd=§x§3§6§b§f§e§a§lᴛʜᴇ 😀\\n§7ʙʏ");
        // Escapes are read, pairs included, and come back readable.
        let text = std::fs::read_to_string(&path).unwrap();
        let escaped = text.replace('§', "\\u00a7").replace('😀', "\\uD83D\\uDE00");
        std::fs::write(&path, escaped).unwrap();
        let p = Properties::load_or_create(&path).unwrap();
        assert_eq!(p.get("motd"), Some(motd));
        assert_eq!(line(&path), "motd=§x§3§6§b§f§e§a§lᴛʜᴇ 😀\\n§7ʙʏ");
        // Files in the older Latin 1 encoding load too.
        std::fs::write(&path, b"motd=\xa7aHi\n").unwrap();
        let p = Properties::load_or_create(&path).unwrap();
        assert_eq!(p.get("motd"), Some("§aHi"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn write_then_read() {
        let mut p = Properties::default();
        p.set_default("motd", "§bA server: one=two");
        p.set_default("server-port", "25565");
        let back = Properties::parse(&p.to_text());
        assert_eq!(back.get("motd"), Some("§bA server: one=two"));
        assert_eq!(back.get("server-port"), Some("25565"));
    }
}
