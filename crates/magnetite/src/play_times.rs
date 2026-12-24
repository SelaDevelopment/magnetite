// When players first and last played.

use crate::game::GameEntity;
use crate::host::GameHost;
use crate::storage::SavedPlayers;
use magnetite_jvm::wire::WireWriter;
use magnetite_nbt::{Compound, Tag};
use std::time::{SystemTime, UNIX_EPOCH};

// Saved compound of the Bukkit times.
const BUKKIT: &str = "bukkit";
// Saved compound of the Paper times.
const PAPER: &str = "Paper";

/// The play times of an online player in milliseconds since 1970.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PlayTimes {
    /// True when the player had a save at the join.
    returning: bool,
    first: i64,
    last: i64,
    login: i64,
}

fn millis(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn now() -> i64 {
    millis(SystemTime::now())
}

// A number in a compound of the save.
fn saved(tag: &Compound, group: &str, key: &str) -> Option<i64> {
    tag.get(group)?.as_compound()?.get(key)?.as_i64()
}

impl PlayTimes {
    /// The times of a player who joins with this save.
    pub(crate) fn join(tag: Option<&Compound>) -> Self {
        let read = |key| tag.and_then(|t| saved(t, BUKKIT, key));
        let login = now();
        Self {
            returning: tag.is_some(),
            first: read("firstPlayed").unwrap_or(login),
            last: read("lastPlayed").unwrap_or(0),
            login,
        }
    }
}

/// Writes the times of a player into its save.
pub(crate) fn save(e: &GameEntity, tag: &mut Compound) {
    let Some(p) = e.player() else {
        return;
    };
    let times = *p.host.times.lock();
    let now = now();
    let mut bukkit = Compound::new();
    bukkit.insert("firstPlayed".into(), Tag::Long(times.first));
    bukkit.insert("lastPlayed".into(), Tag::Long(now));
    bukkit.insert(
        "lastKnownName".into(),
        Tag::from(p.link.profile.name.as_str()),
    );
    crate::survival::save_next_life(&p.survival, &mut bukkit);
    tag.insert(BUKKIT.into(), Tag::Compound(bukkit));
    let mut paper = Compound::new();
    paper.insert("LastLogin".into(), Tag::Long(times.login));
    paper.insert("LastSeen".into(), Tag::Long(now));
    tag.insert(PAPER.into(), Tag::Compound(paper));
}

// Three or two numbers of a saved list.
fn numbers<const N: usize>(tag: &Compound, key: &str) -> Option<[f64; N]> {
    let Some(Tag::List(list)) = tag.get(key) else {
        return None;
    };
    let mut out = [0.0; N];
    for (slot, v) in out.iter_mut().zip(list) {
        *slot = match v {
            Tag::Double(d) => *d,
            Tag::Float(f) => f64::from(*f),
            _ => return None,
        };
    }
    (list.len() >= N).then_some(out)
}

impl GameHost {
    /// Answers when a player played and where it left.
    pub(crate) fn play_times(
        &self,
        saves: &SavedPlayers,
        uuid: uuid::Uuid,
        online: Option<i32>,
        w: &mut WireWriter,
    ) {
        if let Some(p) = online.and_then(|id| self.players.read().get(&id).cloned()) {
            let t = *p.times.lock();
            w.int(i32::from(t.returning))
                .long(t.first)
                .long(t.last)
                .long(t.login)
                .long(now())
                .str(&p.link.profile.name)
                .int(0);
            return;
        }
        let Ok(Some(tag)) = saves.read(uuid) else {
            w.int(0).long(0).long(0).long(0).long(0).str("").int(0);
            return;
        };
        // A save of another server tells its age by the file.
        let modified = || {
            std::fs::metadata(saves.path(uuid))
                .and_then(|m| m.modified())
                .map_or(0, millis)
        };
        let time = |group, key| saved(&tag, group, key).unwrap_or_else(modified);
        let name = tag
            .get(BUKKIT)
            .and_then(Tag::as_compound)
            .and_then(|b| b.get("lastKnownName"))
            .and_then(Tag::as_str);
        w.int(1)
            .long(time(BUKKIT, "firstPlayed"))
            .long(time(BUKKIT, "lastPlayed"))
            .long(time(PAPER, "LastLogin"))
            .long(time(PAPER, "LastSeen"))
            .str(name.unwrap_or(""));
        let place = numbers::<3>(&tag, "Pos")
            .zip(numbers::<2>(&tag, "Rotation"))
            .zip(tag.get("Dimension").and_then(Tag::as_str));
        match place {
            Some((([x, y, z], [yaw, pitch]), world)) => {
                w.int(1).str(world).double(x).double(y).double(z);
                w.double(yaw).double(pitch);
            }
            None => {
                w.int(0);
            }
        }
    }
}

/// Answers the uuid of every player with a save.
pub(crate) fn saved_players(saves: &SavedPlayers, w: &mut WireWriter) {
    let found = saves.all();
    w.int(found.len() as i32);
    for uuid in found {
        let (hi, lo) = uuid.as_u64_pair();
        w.long(hi as i64).long(lo as i64);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::test_server::TestServer;
    use magnetite_jvm::wire::WireReader;

    fn times(
        s: &TestServer,
        saves: &SavedPlayers,
        uuid: uuid::Uuid,
        online: Option<i32>,
    ) -> Vec<u8> {
        let mut w = WireWriter::new();
        s.game.host.play_times(saves, uuid, online, &mut w);
        w.finish()
    }

    #[test]
    fn play_times_stay_in_the_save_of_a_player() {
        let mut s = TestServer::new("play-times");
        s.join(0, 1, false);
        s.tick();
        let id = *s.game.views.keys().next().expect("player");
        let host = s.game.host.clone();
        let saves = host.saves.get().expect("a world folder");
        let uuid = s.game.entities.get(id).expect("player").uuid;
        let bytes = times(&s, saves, uuid, Some(id));
        let mut r = WireReader::new(&bytes);
        assert_eq!(r.int(), Some(0), "a first visit");
        let first = r.long().expect("first");
        assert!(first > 0);
        assert_eq!(r.long(), Some(0), "never left before");
        let mut tag = Compound::new();
        save(s.game.entities.get(id).expect("player"), &mut tag);
        tag.insert("Dimension".into(), Tag::from("minecraft:the_nether"));
        let list = |v: &[f64]| Tag::List(v.iter().map(|&n| Tag::Double(n)).collect());
        tag.insert("Pos".into(), list(&[1.0, 2.0, 3.0]));
        tag.insert("Rotation".into(), list(&[90.0, 10.0]));
        // The next join keeps the first visit.
        let again = PlayTimes::join(Some(&tag));
        assert!(again.returning && again.first == first && again.last >= first);
        saves.write(uuid, tag);
        let bytes = times(&s, saves, uuid, None);
        let mut r = WireReader::new(&bytes);
        assert_eq!((r.int(), r.long()), (Some(1), Some(first)));
        assert!(r.long() >= Some(first) && r.long() >= Some(first) && r.long() >= Some(first));
        assert_eq!((r.str(), r.int()), (Some("p0"), Some(1)));
        assert_eq!(r.str(), Some("minecraft:the_nether"));
        let place: Vec<f64> = (0..5).filter_map(|_| r.double()).collect();
        assert_eq!(place, [1.0, 2.0, 3.0, 90.0, 10.0]);
        let mut w = WireWriter::new();
        saved_players(saves, &mut w);
        let bytes = w.finish();
        let mut r = WireReader::new(&bytes);
        let found = r.int().expect("count");
        let (hi, lo) = uuid.as_u64_pair();
        let here = (0..found).any(|_| (r.long(), r.long()) == (Some(hi as i64), Some(lo as i64)));
        assert!(here);
        let bytes = times(&s, saves, uuid::Uuid::from_u128(5), None);
        assert_eq!(WireReader::new(&bytes).int(), Some(0), "nobody");
    }
}
