use magnetite_anvil::files;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// A player entry in a list file.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    pub uuid: Uuid,
    pub name: String,
}

/// A ban entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Ban {
    /// Banned player.
    pub profile: Option<Profile>,
    /// Banned IP for an IP ban.
    pub ip: Option<String>,
    /// When it was made.
    pub created: String,
    /// Who made it.
    pub source: String,
    pub reason: String,
    /// When it ends in milliseconds since 1970.
    pub expires: Option<i64>,
}

impl Ban {
    /// Whether the ban ended before a moment.
    pub fn expired_at(&self, now_ms: i64) -> bool {
        self.expires.is_some_and(|e| e < now_ms)
    }
}

const OPS: &str = "ops.json";
const WHITELIST: &str = "whitelist.json";
const BANS: &str = "banned-players.json";
const IP_BANS: &str = "banned-ips.json";

/// Operators, whitelist and bans.
#[derive(Debug, Default)]
pub struct Lists {
    dir: PathBuf,
    // Files that never opened since the start.
    unread: Vec<&'static str>,
    /// Operators with their levels.
    pub ops: Vec<(Profile, u8)>,
    /// Operators that may join a full server.
    pub bypass: Vec<Uuid>,
    /// Whitelisted players.
    pub whitelist: Vec<Profile>,
    /// Banned players.
    pub bans: Vec<Ban>,
    /// Banned IPs.
    pub ip_bans: Vec<Ban>,
    /// Whether only whitelisted players may join.
    pub whitelist_on: bool,
    /// Level given by the op command.
    pub op_level: u8,
}

impl Lists {
    /// Loads the files from a server folder.
    pub fn load(dir: &Path, whitelist_on: bool, op_level: u8) -> Self {
        let mut l = Lists {
            dir: dir.to_owned(),
            unread: vec![OPS, WHITELIST, BANS, IP_BANS],
            whitelist_on,
            op_level: op_level.clamp(1, 4),
            ..Default::default()
        };
        l.reload();
        l
    }

    /// Reads every file again. A list whose file does not read stays as it is.
    pub fn reload(&mut self) {
        if let Some(ops) = self.read(OPS) {
            self.ops = ops
                .iter()
                .filter_map(|v| Some((profile(v)?, v["level"].as_u64().unwrap_or(4) as u8)))
                .collect();
            self.bypass = ops
                .iter()
                .filter(|v| v["bypassesPlayerLimit"].as_bool() == Some(true))
                .filter_map(|v| Some(profile(v)?.uuid))
                .collect();
        }
        if let Some(list) = self.read(WHITELIST) {
            self.whitelist = list.iter().filter_map(profile).collect();
        }
        if let Some(list) = self.read(BANS) {
            self.bans = list.iter().filter_map(|v| ban(v, true)).collect();
        }
        if let Some(list) = self.read(IP_BANS) {
            self.ip_bans = list.iter().filter_map(|v| ban(v, false)).collect();
        }
    }

    /// Permission level of a player.
    pub fn level(&self, uuid: Uuid) -> u8 {
        self.ops
            .iter()
            .find(|(p, _)| p.uuid == uuid)
            .map_or(0, |(_, l)| *l)
    }

    /// Makes a player an operator.
    pub fn op(&mut self, p: Profile) -> bool {
        if self.level(p.uuid) > 0 {
            return false;
        }
        self.ops.push((p, self.op_level));
        self.save_ops();
        true
    }

    /// Sets an operator level. False when nothing changed.
    pub fn set_level(&mut self, p: Profile, level: u8) -> bool {
        if level == 0 {
            return self.deop(p.uuid);
        }
        let level = level.min(4);
        if let Some(entry) = self.ops.iter_mut().find(|(o, _)| o.uuid == p.uuid) {
            if entry.1 == level {
                return false;
            }
            entry.1 = level;
        } else {
            self.ops.push((p, level));
        }
        self.save_ops();
        true
    }

    /// Whether an operator may join a full server.
    pub fn bypasses_limit(&self, uuid: Uuid) -> bool {
        self.level(uuid) > 0 && self.bypass.contains(&uuid)
    }

    /// Sets whether an operator may join a full server. False when nothing changed.
    pub fn set_bypass(&mut self, uuid: Uuid, on: bool) -> bool {
        if self.level(uuid) == 0 || self.bypass.contains(&uuid) == on {
            return false;
        }
        if on {
            self.bypass.push(uuid);
        } else {
            self.bypass.retain(|u| *u != uuid);
        }
        self.save_ops();
        true
    }

    /// Removes a player ban by UUID.
    pub fn unban(&mut self, uuid: Uuid) -> bool {
        self.remove_expired();
        let before = self.bans.len();
        self.bans
            .retain(|b| b.profile.as_ref().is_none_or(|p| p.uuid != uuid));
        let changed = before != self.bans.len();
        if changed {
            self.save_bans();
        }
        changed
    }

    /// Removes an operator.
    pub fn deop(&mut self, uuid: Uuid) -> bool {
        let before = self.ops.len();
        self.ops.retain(|(p, _)| p.uuid != uuid);
        self.bypass.retain(|u| *u != uuid);
        let changed = self.ops.len() != before;
        if changed {
            self.save_ops();
        }
        changed
    }

    /// Whether a player is whitelisted.
    pub fn whitelisted(&self, uuid: Uuid) -> bool {
        self.whitelist.iter().any(|p| p.uuid == uuid)
    }

    /// Adds to the whitelist.
    pub fn whitelist_add(&mut self, p: Profile) -> bool {
        if self.whitelisted(p.uuid) {
            return false;
        }
        self.whitelist.push(p);
        self.save_whitelist();
        true
    }

    /// Removes from the whitelist.
    pub fn whitelist_remove(&mut self, uuid: Uuid) -> bool {
        let before = self.whitelist.len();
        self.whitelist.retain(|p| p.uuid != uuid);
        let changed = before != self.whitelist.len();
        if changed {
            self.save_whitelist();
        }
        changed
    }

    /// The ban for a player.
    pub fn banned(&self, uuid: Uuid) -> Option<&Ban> {
        let now = now_ms();
        self.bans
            .iter()
            .find(|b| b.profile.as_ref().is_some_and(|p| p.uuid == uuid) && !b.expired_at(now))
    }

    /// The ban for an IP.
    pub fn ip_banned(&self, ip: &str) -> Option<&Ban> {
        let now = now_ms();
        self.ip_bans
            .iter()
            .find(|b| b.ip.as_deref() == Some(ip) && !b.expired_at(now))
    }

    // Drops ended bans.
    fn remove_expired(&mut self) {
        let now = now_ms();
        let before = self.bans.len() + self.ip_bans.len();
        self.bans.retain(|b| !b.expired_at(now));
        self.ip_bans.retain(|b| !b.expired_at(now));
        if self.bans.len() + self.ip_bans.len() != before {
            self.save_bans();
        }
    }

    /// Adds a ban.
    pub fn ban(&mut self, b: Ban) -> bool {
        self.remove_expired();
        let dup = match (&b.profile, &b.ip) {
            (Some(p), _) => self.banned(p.uuid).is_some(),
            (None, Some(ip)) => self.ip_banned(ip).is_some(),
            _ => true,
        };
        if dup {
            return false;
        }
        if b.profile.is_some() {
            self.bans.push(b);
        } else {
            self.ip_bans.push(b);
        }
        self.save_bans();
        true
    }

    /// Removes a player ban by name.
    pub fn pardon(&mut self, name: &str) -> Option<Profile> {
        self.remove_expired();
        let i = self.bans.iter().position(|b| {
            b.profile
                .as_ref()
                .is_some_and(|p| p.name.eq_ignore_ascii_case(name))
        })?;
        let b = self.bans.remove(i);
        self.save_bans();
        b.profile
    }

    /// Removes an IP ban.
    pub fn pardon_ip(&mut self, ip: &str) -> bool {
        self.remove_expired();
        let before = self.ip_bans.len();
        self.ip_bans.retain(|b| b.ip.as_deref() != Some(ip));
        let changed = before != self.ip_bans.len();
        if changed {
            self.save_bans();
        }
        changed
    }

    fn save_ops(&self) {
        let v: Vec<Value> = self
            .ops
            .iter()
            .map(|(p, l)| json!({"uuid": p.uuid.to_string(), "name": p.name, "level": l, "bypassesPlayerLimit": self.bypass.contains(&p.uuid)}))
            .collect();
        self.write(OPS, v);
    }

    fn save_whitelist(&self) {
        let v: Vec<Value> = self
            .whitelist
            .iter()
            .map(|p| json!({"uuid": p.uuid.to_string(), "name": p.name}))
            .collect();
        self.write(WHITELIST, v);
    }

    fn save_bans(&self) {
        let entry = |b: &Ban| {
            let expires = b.expires.map_or_else(|| "forever".to_owned(), format_date);
            let mut v = json!({"created": b.created, "source": b.source, "expires": expires, "reason": b.reason});
            if let Some(p) = &b.profile {
                v["uuid"] = json!(p.uuid.to_string());
                v["name"] = json!(p.name);
            }
            if let Some(ip) = &b.ip {
                v["ip"] = json!(ip);
            }
            v
        };
        self.write(BANS, self.bans.iter().map(entry).collect());
        self.write(IP_BANS, self.ip_bans.iter().map(entry).collect());
    }

    // The entries of a list. None when the file is there and does not read.
    fn read(&mut self, name: &'static str) -> Option<Vec<Value>> {
        let path = self.dir.join(name);
        let bytes = match files::read(&path) {
            Ok(bytes) => bytes.unwrap_or_default(),
            Err(e) => {
                tracing::error!("could not read {}: {e}", path.display());
                return None;
            }
        };
        self.unread.retain(|n| *n != name);
        if bytes.trim_ascii().is_empty() {
            return Some(Vec::new());
        }
        let list = serde_json::from_slice(&bytes).ok();
        if list.is_none() {
            let _ = files::set_aside(&path);
        }
        list
    }

    fn write(&self, name: &'static str, v: Vec<Value>) {
        let path = self.dir.join(name);
        if self.unread.contains(&name) {
            tracing::error!(
                "{} could not be read before and stays as it is, this change ends with the next start",
                path.display()
            );
            return;
        }
        if let Ok(s) = serde_json::to_string_pretty(&v)
            && let Err(e) = files::replace(&path, s.as_bytes())
        {
            tracing::warn!("could not write {}: {e}", path.display());
        }
    }
}

fn profile(v: &Value) -> Option<Profile> {
    Some(Profile {
        uuid: Uuid::parse_str(v["uuid"].as_str()?).ok()?,
        name: v["name"].as_str().unwrap_or("").to_owned(),
    })
}

fn ban(v: &Value, player: bool) -> Option<Ban> {
    Some(Ban {
        profile: if player { Some(profile(v)?) } else { None },
        ip: if player {
            None
        } else {
            Some(v["ip"].as_str()?.to_owned())
        },
        created: v["created"].as_str().unwrap_or("").to_owned(),
        source: v["source"].as_str().unwrap_or("(Unknown)").to_owned(),
        reason: v["reason"]
            .as_str()
            .unwrap_or("Banned by an operator.")
            .to_owned(),
        // Forever and unreadable dates never end.
        expires: v["expires"].as_str().and_then(parse_date),
    })
}

/// Milliseconds since 1970 now.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Current time in the vanilla list file format.
pub fn now() -> String {
    format_date(now_ms())
}

// Civil date of days since 1970.
fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

// Days since 1970 of a civil date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Splits milliseconds since 1970 into the UTC date, the time of day and the milliseconds.
pub fn utc_parts(ms: i64) -> ((i64, i64, i64), (i64, i64, i64), i64) {
    let secs = ms.div_euclid(1000);
    let rem = secs.rem_euclid(86_400);
    (
        civil(secs.div_euclid(86_400)),
        (rem / 3600, rem % 3600 / 60, rem % 60),
        ms.rem_euclid(1000),
    )
}

/// Milliseconds since 1970 of a UTC date and time.
pub fn from_utc_parts(date: (i64, i64, i64), time: (i64, i64, i64)) -> i64 {
    let (y, m, d) = date;
    let (h, min, s) = time;
    (days_from_civil(y, m, d) * 86_400 + h * 3600 + min * 60 + s) * 1000
}

/// A moment in the vanilla list file format.
pub fn format_date(ms: i64) -> String {
    let ((y, m, d), (h, min, s), _) = utc_parts(ms);
    format!("{y:04}-{m:02}-{d:02} {h:02}:{min:02}:{s:02} +0000")
}

/// Reads a date of the vanilla list files with its zone offset.
pub fn parse_date(text: &str) -> Option<i64> {
    let (date, rest) = text.trim().split_once(' ')?;
    let (time, zone) = rest.trim().split_once(' ')?;
    let num = |s: &str| s.parse::<i64>().ok();
    let mut dp = date.split('-');
    let (y, m, d) = (num(dp.next()?)?, num(dp.next()?)?, num(dp.next()?)?);
    let mut tp = time.split(':');
    let (h, min, s) = (num(tp.next()?)?, num(tp.next()?)?, num(tp.next()?)?);
    let valid = (1..=12).contains(&m)
        && (1..=31).contains(&d)
        && (0..24).contains(&h)
        && (0..60).contains(&min)
        && (0..60).contains(&s);
    if dp.next().is_some() || tp.next().is_some() || !valid {
        return None;
    }
    let zone = zone.trim();
    let (sign, digits) = match zone.as_bytes().first()? {
        b'+' => (1, &zone[1..]),
        b'-' => (-1, &zone[1..]),
        _ => return None,
    };
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let offset = sign * (num(&digits[..2])? * 3600 + num(&digits[2..])? * 60);
    Some(from_utc_parts((y, m, d), (h, min, s)) - offset * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ban(expires: Option<i64>) -> Ban {
        Ban {
            profile: Some(Profile {
                uuid: Uuid::from_u128(1),
                name: "Steve".into(),
            }),
            ip: None,
            created: now(),
            source: "Server".into(),
            reason: "Banned by an operator.".into(),
            expires,
        }
    }

    #[test]
    fn list_dates_like_vanilla() {
        assert_eq!(format_date(0), "1970-01-01 00:00:00 +0000");
        let t = parse_date("2026-11-24 10:30:05 +0100").unwrap();
        assert_eq!(format_date(t), "2026-11-24 09:30:05 +0000");
        assert_eq!(parse_date(&format_date(t)), Some(t));
        assert_eq!(
            parse_date("2000-02-29 23:59:59 -0230"),
            Some(951_877_799_000)
        );
        assert_eq!(parse_date("forever"), None);
        assert_eq!(parse_date("2026-13-01 00:00:00 +0000"), None);
        assert_eq!(parse_date("2026-01-01 00:00:00"), None);
    }

    #[test]
    fn a_list_that_never_opened_is_not_replaced() {
        let dir = std::env::temp_dir().join(format!("magnetite-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // A folder in its place does not open.
        let ips = dir.join(IP_BANS);
        std::fs::create_dir_all(&ips).unwrap();
        let mut l = Lists::load(&dir, false, 4);
        assert_eq!(l.unread, [IP_BANS]);
        std::fs::remove_dir(&ips).unwrap();
        assert!(l.ban(ban(None)));
        assert!(dir.join(BANS).exists() && !ips.exists());
        // Once it opens its changes count again.
        std::fs::write(&ips, r#"[{"ip": "192.0.2.1"}]"#).unwrap();
        l.reload();
        assert!(l.pardon_ip("192.0.2.1"));
        assert_eq!(std::fs::read(&ips).unwrap(), b"[]");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expired_bans_count_as_gone_and_bypass_needs_an_op() {
        let dir = std::env::temp_dir().join(format!("magnetite-lists-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut l = Lists::load(&dir, false, 4);
        let uuid = Uuid::from_u128(1);
        assert!(l.ban(ban(Some(now_ms() - 1000))));
        assert!(l.banned(uuid).is_none(), "an ended ban lets the player in");
        // A new ban replaces the ended one.
        let later = now_ms() + 60_000;
        assert!(l.ban(ban(Some(later))));
        assert_eq!(l.bans.len(), 1);
        let back = Lists::load(&dir, false, 4);
        assert_eq!(
            back.banned(uuid).and_then(|b| b.expires),
            Some(later / 1000 * 1000)
        );
        // Only an operator can bypass the player limit.
        let p = Profile {
            uuid,
            name: "Steve".into(),
        };
        assert!(!l.set_bypass(uuid, true));
        l.op(p);
        assert!(l.set_bypass(uuid, true));
        assert!(Lists::load(&dir, false, 4).bypasses_limit(uuid));
        l.deop(uuid);
        assert!(!l.bypasses_limit(uuid));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
