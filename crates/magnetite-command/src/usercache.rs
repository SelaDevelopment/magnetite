use crate::lists::{Profile, format_date, from_utc_parts, parse_date, utc_parts};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;

/// Entries the file keeps, the most recently used ones, like GAMEPROFILES_MRU_LIMIT.
pub const MRU_LIMIT: usize = 1000;

/// What a name of a game profile argument stands for.
#[derive(Debug, Clone, PartialEq)]
pub enum NameLookup {
    /// The account.
    Found(Profile),
    /// No account has this name.
    Unknown,
}

// One cached account. Both maps share the access counter like the Java object they hold.
#[derive(Debug, Clone)]
struct Info {
    profile: Profile,
    expires: i64,
    last_access: Arc<AtomicU64>,
}

impl Info {
    fn access(&self) -> u64 {
        self.last_access.load(Ordering::Relaxed)
    }
}

/// The name to UUID cache in usercache.json, like vanilla CachedUserNameToIdResolver.
#[derive(Debug)]
pub struct UserCache {
    path: PathBuf,
    by_name: HashMap<String, Info>,
    by_id: HashMap<Uuid, Info>,
    ops: u64,
}

/// Whether a name may belong to an account, like StringUtil isValidPlayerName.
pub fn valid_player_name(name: &str) -> bool {
    name.encode_utf16().count() <= 16 && !name.chars().any(|c| c <= ' ' || c >= '\u{7f}')
}

/// The key of a name in the cache, the lower case form like toLowerCase with the root locale.
pub fn name_key(name: &str) -> String {
    name.to_lowercase()
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The moment one calendar month later, the day kept or cut to the month end like Calendar add.
pub fn one_month_later(ms: i64) -> i64 {
    let ((y, m, d), time, milli) = utc_parts(ms);
    let (y, m) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    from_utc_parts((y, m, d.min(days_in_month(y, m))), time) + milli
}

// One entry of the file, skipped when it lacks a UUID, a name or a readable date.
fn read_entry(v: &Value) -> Option<(Profile, i64)> {
    let o = v.as_object()?;
    let uuid = Uuid::parse_str(o.get("uuid")?.as_str()?).ok()?;
    let name = match o.get("name")? {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        _ => return None,
    };
    let expires = parse_date(o.get("expiresOn")?.as_str()?)?;
    Some((Profile { uuid, name }, expires))
}

impl UserCache {
    /// An empty cache that saves to a file.
    pub fn new(path: &Path) -> Self {
        Self {
            path: path.to_owned(),
            by_name: HashMap::new(),
            by_id: HashMap::new(),
            ops: 0,
        }
    }

    /// Reads the file. A missing or unreadable file gives an empty cache, the latter with a reason.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let mut cache = Self::new(path);
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (cache, None),
            Err(e) => return (cache, Some(e.to_string())),
        };
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return (cache, None);
        }
        let list = match serde_json::from_slice::<Value>(&bytes) {
            Ok(Value::Array(list)) => list,
            Ok(Value::Null) => return (cache, None),
            Ok(_) => return (cache, Some("not a JSON array".into())),
            Err(e) => return (cache, Some(e.to_string())),
        };
        let entries: Vec<(Profile, i64)> = list.iter().filter_map(read_entry).collect();
        // The last entry comes in first, so the first entry of the file is the most recent.
        for (profile, expires) in entries.into_iter().rev() {
            cache.insert(profile, expires);
        }
        (cache, None)
    }

    fn next_op(&mut self) -> u64 {
        self.ops += 1;
        self.ops
    }

    fn insert(&mut self, profile: Profile, expires: i64) {
        let info = Info {
            profile,
            expires,
            last_access: Arc::new(AtomicU64::new(self.next_op())),
        };
        self.by_name
            .insert(name_key(&info.profile.name), info.clone());
        self.by_id.insert(info.profile.uuid, info);
    }

    /// The file the cache saves to.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Adds an account that expires a month from now, like add. The caller saves.
    pub fn add(&mut self, profile: Profile, now_ms: i64) {
        self.insert(profile, one_month_later(now_ms));
    }

    /// The cached account of a name without lookup. An expired entry goes and the flag tells of it.
    pub fn get(&mut self, name: &str, now_ms: i64) -> (Option<Profile>, bool) {
        let key = name_key(name);
        let Some(info) = self.by_name.get(&key).cloned() else {
            return (None, false);
        };
        if now_ms >= info.expires {
            self.by_id.remove(&info.profile.uuid);
            self.by_name.remove(&name_key(&info.profile.name));
            return (None, true);
        }
        info.last_access.store(self.next_op(), Ordering::Relaxed);
        (Some(info.profile), false)
    }

    /// The cached account of a name even when expired, like the Paper getIfCached.
    pub fn get_if_cached(&mut self, name: &str) -> Option<Profile> {
        let info = self.by_name.get(&name_key(name))?.clone();
        info.last_access.store(self.next_op(), Ordering::Relaxed);
        Some(info.profile)
    }

    /// The cached account of a UUID, like get by id.
    pub fn by_id(&mut self, id: Uuid) -> Option<Profile> {
        let info = self.by_id.get(&id)?.clone();
        info.last_access.store(self.next_op(), Ordering::Relaxed);
        Some(info.profile)
    }

    // The entries the file keeps, most recently used first.
    fn top(&self) -> Vec<&Info> {
        let mut all: Vec<&Info> = self.by_id.values().collect();
        all.sort_by_key(|i| std::cmp::Reverse(i.access()));
        all.truncate(MRU_LIMIT);
        all
    }

    /// The accounts the file keeps, most recently used first.
    pub fn entries(&self) -> Vec<Profile> {
        self.top().into_iter().map(|i| i.profile.clone()).collect()
    }

    /// The file text, a compact array of uuid, name and expiresOn like Gson writes it.
    pub fn to_json(&self) -> String {
        let quote = |s: &str| serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into());
        let items: Vec<String> = self
            .top()
            .into_iter()
            .map(|i| {
                format!(
                    "{{\"uuid\":{},\"name\":{},\"expiresOn\":{}}}",
                    quote(&i.profile.uuid.hyphenated().to_string()),
                    quote(&i.profile.name),
                    quote(&format_date(i.expires))
                )
            })
            .collect();
        format!("[{}]", items.join(","))
    }

    /// Writes the file now.
    pub fn save(&self) -> std::io::Result<()> {
        std::fs::write(&self.path, self.to_json())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;

    fn p(name: &str, n: u128) -> Profile {
        Profile {
            uuid: Uuid::from_u128(n),
            name: name.into(),
        }
    }

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("magnetite-usercache-{name}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir.join("usercache.json")
    }

    #[test]
    fn player_names() {
        assert!(valid_player_name("ItsRishon"));
        assert!(valid_player_name("a.b-c"));
        assert!(valid_player_name(""));
        assert!(!valid_player_name("seventeen_chars_x"));
        assert!(!valid_player_name("two words"));
        assert!(!valid_player_name("caf\u{e9}"));
    }

    #[test]
    fn months_end_like_calendar() {
        let jan31 = from_utc_parts((2026, 1, 31), (10, 20, 30));
        assert_eq!(
            format_date(one_month_later(jan31)),
            "2026-02-28 10:20:30 +0000"
        );
        let leap = from_utc_parts((2028, 1, 30), (0, 0, 0));
        assert_eq!(
            format_date(one_month_later(leap)),
            "2028-02-29 00:00:00 +0000"
        );
        let dec = from_utc_parts((2026, 12, 15), (23, 59, 59));
        assert_eq!(
            format_date(one_month_later(dec)),
            "2027-01-15 23:59:59 +0000"
        );
    }

    #[test]
    fn round_trip_keeps_order_names_and_dates() {
        let path = temp("round");
        let now = from_utc_parts((2026, 12, 1), (12, 0, 0));
        let mut c = UserCache::new(&path);
        c.add(p("Notch", 1), now);
        c.add(p("jeb_", 2), now);
        c.add(p("ItsRishon", 3), now);
        // A use makes Notch the most recent.
        assert_eq!(c.get("NOTCH", now).0, Some(p("Notch", 1)));
        c.save().expect("save");
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(text.starts_with(
            "[{\"uuid\":\"00000000-0000-0000-0000-000000000001\",\"name\":\"Notch\",\"expiresOn\":\"2027-01-01 12:00:00 +0000\"}"
        ));
        let (mut back, warn) = UserCache::load(&path);
        assert_eq!(warn, None);
        assert_eq!(back.entries(), c.entries());
        assert_eq!(
            back.entries()
                .iter()
                .map(|e| e.name.as_str())
                .collect::<Vec<_>>(),
            ["Notch", "ItsRishon", "jeb_"]
        );
        assert_eq!(back.get("itsrishon", now).0, Some(p("ItsRishon", 3)));
        assert_eq!(back.by_id(Uuid::from_u128(2)), Some(p("jeb_", 2)));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn reads_vanilla_files_with_zones() {
        let path = temp("vanilla");
        std::fs::write(
            &path,
            r#"[{"uuid":"069a79f4-44e9-4726-a5be-fca90e38aaf5","name":"Notch","expiresOn":"2027-01-01 13:00:00 +0100"},
            {"name":"NoId","expiresOn":"2027-01-01 13:00:00 +0100"},
            {"uuid":"853c80ef-3c37-49fd-aa49-938b674adae6","name":"jeb_","expiresOn":"not a date"},
            {"uuid":"not a uuid","name":"Bad","expiresOn":"2027-01-01 13:00:00 +0100"}]"#,
        )
        .expect("write");
        let (mut c, warn) = UserCache::load(&path);
        assert_eq!(warn, None);
        assert_eq!(c.entries().len(), 1);
        let before = from_utc_parts((2027, 1, 1), (11, 59, 59));
        let notch = c.get("notch", before).0.expect("cached");
        assert_eq!(
            notch.uuid.to_string(),
            "069a79f4-44e9-4726-a5be-fca90e38aaf5"
        );
        // The offset counts, so the entry ends at noon UTC.
        let at = from_utc_parts((2027, 1, 1), (12, 0, 0));
        assert_eq!(c.get("Notch", at), (None, true));
        assert_eq!(c.by_id(notch.uuid), None);
        std::fs::write(&path, "{\"not\":\"a list\"}").expect("write");
        assert!(UserCache::load(&path).1.is_some());
        std::fs::write(&path, "").expect("write");
        assert_eq!(UserCache::load(&path).1, None);
        let _ = std::fs::remove_file(&path);
        assert_eq!(UserCache::load(&path).1, None);
    }

    #[test]
    fn entries_expire_after_a_month() {
        let path = temp("expiry");
        let now = from_utc_parts((2026, 3, 31), (8, 0, 0));
        let mut c = UserCache::new(&path);
        c.add(p("Steve", 7), now);
        assert!(c.get("steve", now + 29 * DAY).0.is_some());
        // March 31 plus a month is April 30.
        let end = from_utc_parts((2026, 4, 30), (8, 0, 0));
        assert!(c.get("steve", end - 1000).0.is_some());
        assert_eq!(c.get("steve", end), (None, true));
        assert_eq!(c.get("steve", end), (None, false));
        assert!(c.entries().is_empty());
    }

    #[test]
    fn expired_entries_stay_for_if_cached() {
        let now = from_utc_parts((2026, 1, 1), (0, 0, 0));
        let mut c = UserCache::new(Path::new("unused.json"));
        c.add(p("Alex", 9), now);
        let later = now + 40 * DAY;
        assert_eq!(c.get_if_cached("ALEX"), Some(p("Alex", 9)));
        assert_eq!(c.get("alex", later), (None, true));
        assert_eq!(c.get_if_cached("alex"), None);
    }

    #[test]
    fn file_keeps_the_most_recent_thousand() {
        let now = from_utc_parts((2026, 6, 1), (0, 0, 0));
        let mut c = UserCache::new(Path::new("unused.json"));
        for i in 0..1100u128 {
            c.add(p(&format!("p{i}"), i + 1), now);
        }
        c.by_id(Uuid::from_u128(1));
        let kept = c.entries();
        assert_eq!(kept.len(), MRU_LIMIT);
        assert_eq!(kept[0].name, "p0");
        assert_eq!(kept[1].name, "p1099");
        assert!(!kept.iter().any(|e| e.name == "p100"));
        assert!(kept.iter().any(|e| e.name == "p101"));
    }

    #[test]
    fn renamed_accounts_keep_one_saved_entry() {
        let now = from_utc_parts((2026, 6, 1), (0, 0, 0));
        let mut c = UserCache::new(Path::new("unused.json"));
        c.add(p("OldName", 5), now);
        c.add(p("NewName", 5), now);
        assert_eq!(c.entries(), [p("NewName", 5)]);
        assert_eq!(c.get("newname", now).0, Some(p("NewName", 5)));
        assert_eq!(c.by_id(Uuid::from_u128(5)), Some(p("NewName", 5)));
    }
}
