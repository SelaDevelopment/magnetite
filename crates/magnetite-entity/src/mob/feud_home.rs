// Doors piglins use and the home and memories piglins and hoglins keep.

use super::brain::near_center;
use super::feud::{BRUTE, Feud, Grudge, HOGLIN};
use super::nav;
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::gameevent::containing;
use crate::item_nbt::{uuid_from_tag, uuid_tag};
use crate::math::Vec3;
use magnetite_data::dims;
use magnetite_nbt::{Compound, Tag};

/// The id of an enemy that was not seen since the mob loaded.
pub(super) const UNSEEN: i32 = 0;
/// Ticks between two looks at the same step of a path.
const DOOR_PAUSE: i32 = 20;
/// How far a brute strays before it goes home.
const STRAYS: f64 = 5.0;
/// Distance at which a brute gives up on its home.
const LOST: f64 = 100.0;

/// The doors a mob opened and the step it looked at last.
#[derive(Debug, Clone, Default)]
pub(super) struct Doors {
    open: Vec<[i32; 3]>,
    step: Option<[i32; 3]>,
    pause: i32,
}

impl<P> Entity<P> {
    /// Opens doors on the path and shuts the ones behind.
    pub(super) fn feud_doors(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.kind.name == HOGLIN {
            return;
        }
        self.m().nav.opens_doors = true;
        let Some((from, to)) = self.m().nav.moving() else {
            return;
        };
        let Some(doors) = self.feud_mut().map(|f| &mut f.doors) else {
            return;
        };
        if doors.step == Some(to) {
            doors.pause = DOOR_PAUSE;
        } else {
            doors.pause -= 1;
            if doors.pause > 0 {
                return;
            }
        }
        doors.step = Some(to);
        let mut open = std::mem::take(&mut doors.open);
        let is_open = |p: [i32; 3]| {
            let state = level.block(p[0], p[1], p[2]);
            let door = nav::mob_door(state).then(|| crate::ext::prop(state, "open"));
            door.flatten().map(|v| v == "true")
        };
        let by = self.id;
        let mut swing = |pos: [i32; 3], open: bool| {
            fx.push(Effect::Game(GameOp::DoorOpen { pos, open, by }));
        };
        for (p, passed) in [(from, true), (to, false)] {
            let Some(was) = is_open(p) else {
                continue;
            };
            if !was {
                swing(p, true);
            }
            if (passed || !was) && !open.contains(&p) {
                open.push(p);
            }
        }
        open.retain(|&d| {
            if d == from || d == to {
                return true;
            }
            if near_center(d, self.pos, 3.0)
                && is_open(d) == Some(true)
                && !self.company_at(d, level)
            {
                swing(d, false);
            }
            false
        });
        if let Some(f) = self.feud_mut() {
            f.doors.open = open;
        }
    }

    // True when another one of its kind stands in a door.
    fn company_at(&self, door: [i32; 3], level: &impl Level) -> bool {
        let mut near = Vec::new();
        level.entities_near(&self.bbox().inflate(4.0, 2.0, 4.0), &mut near);
        near.iter()
            .any(|n| n.id != self.id && n.kind == self.kind.id && near_center(door, n.pos, 2.0))
    }

    /// A new brute remembers where it came to life.
    pub(super) fn settle_down(&mut self) {
        let here = (self.dim, containing(self.pos.to_array()));
        if self.kind.name == BRUTE
            && let Some(f) = self.feud_mut()
            && f.home.is_none()
        {
            f.home = Some(here);
        }
    }

    /// A place near home where a brute walks next.
    pub(super) fn way_home(&mut self, level: &impl Level) -> Option<Vec3> {
        let (dim, home) = self.feud()?.home?;
        if dim != self.dim || !near_center(home, self.pos, LOST) {
            return None;
        }
        if near_center(home, self.pos, STRAYS) && self.rng.next_int(2) == 0 {
            return nav::random_pos(self, level, 8, 6, true);
        }
        (!near_center(home, self.pos, 2.0)).then(|| super::random_pos::bottom_center(home))
    }

    /// Finds the enemy a loaded mob remembers.
    pub(super) fn recall_enemy(&mut self, level: &impl Level) {
        let uuid = self
            .feud()
            .and_then(|f| f.angry)
            .filter(|g| g.id == UNSEEN)
            .and_then(|g| g.uuid);
        let found = uuid.and_then(|u| level.find_uuid(self.pos, u));
        if let Some(id) = found
            && let Some(g) = self.feud_mut().and_then(|f| f.angry.as_mut())
        {
            g.id = id;
        }
    }

    /// Writes the memories of a piglin or hoglin.
    pub(super) fn save_feud(&self, tag: &mut Compound) {
        let Some(f) = self.feud() else {
            return;
        };
        let mut all = Compound::new();
        let mut note = |name: &str, value: Tag, left: i32| {
            let mut c = Compound::new();
            c.insert("value".into(), value);
            if left > 0 {
                c.insert("ttl".into(), Tag::Long(i64::from(left)));
            }
            all.insert(format!("minecraft:{name}"), Tag::Compound(c));
        };
        let piglin = self.kind.name != HOGLIN;
        if let Some(g) = f.angry.filter(|_| piglin)
            && let Some(uuid) = g.uuid
        {
            note("angry_at", uuid_tag(&uuid), g.left);
        }
        if f.every_player > 0 {
            note("universal_anger", Tag::from(true), f.every_player);
        }
        if f.rests > 0 {
            note("hunted_recently", Tag::from(true), f.rests);
        }
        if let Some((dim, pos)) = f.home {
            let mut c = Compound::new();
            c.insert("dimension".into(), Tag::from(dims::key_of(dim)));
            c.insert("pos".into(), Tag::IntArray(pos.to_vec()));
            note("home", Tag::Compound(c), 0);
        }
        if all.is_empty() {
            return;
        }
        let mut brain = Compound::new();
        brain.insert("memories".into(), Tag::Compound(all));
        tag.insert("Brain".into(), Tag::Compound(brain));
    }

    /// Reads what save_feud wrote.
    pub(super) fn load_feud(&mut self, tag: &Compound) {
        let all = tag
            .get("Brain")
            .and_then(Tag::as_compound)
            .and_then(|b| b.get("memories"))
            .and_then(Tag::as_compound);
        if let Some(all) = all
            && let Some(f) = self.feud_mut()
        {
            f.recall(all);
        }
    }
}

impl Feud {
    fn recall(&mut self, all: &Compound) {
        let read = |name: &str| {
            let c = all.get(&format!("minecraft:{name}"))?.as_compound()?;
            let left = c.get("ttl").and_then(Tag::as_i64);
            Some((c.get("value")?, left.map_or(i32::MAX, |t| t as i32)))
        };
        if let Some((value, left)) = read("angry_at") {
            self.angry = uuid_from_tag(value).map(|uuid| Grudge {
                id: UNSEEN,
                uuid: Some(uuid),
                left,
            });
        }
        self.every_player = read("universal_anger").map_or(0, |m| m.1);
        self.rests = read("hunted_recently").map_or(0, |m| m.1);
        self.home = read("home").and_then(|(value, _)| {
            let c = value.as_compound()?;
            let dim = dims::id_of(c.get("dimension")?.as_str()?)?;
            match c.get("pos")? {
                Tag::IntArray(a) if a.len() == 3 => Some((dim, [a[0], a[1], a[2]])),
                _ => None,
            }
        });
    }
}
