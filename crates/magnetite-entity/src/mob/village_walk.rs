// Walks of zombies through villages and the doors they break.

use super::goals::{reduced, swing_for_attack};
use super::grief::{Grief, prop};
use super::nav;
use super::path::Path;
use super::random_pos::{self, Ground};
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::gameevent::{center, containing};
use crate::math::Vec3;
use magnetite_nbt::Tag;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::BlockDestruction;
use magnetite_protocol::types::MetaValue;

/// Saved key of a zombie that breaks doors.
const BREAKS_DOORS: &str = "CanBreakDoors";
/// Level event of a zombie banging on a wooden door.
const BANG: i32 = 1019;
/// Swing ticks of an attack.
const SWING: i32 = 6;
/// Ticks a door lasts.
const DOOR_TICKS: i32 = 240;
/// Sections a village may be away.
const VILLAGE_SECTIONS: i32 = 6;
/// Ticks a zombie far from any village waits before it looks for one again.
const LOOK_AGAIN: u64 = 20;
/// Blocks around a spot that are searched for a point of interest.
const POI_RANGE: i32 = 10;

// The block center lies within a distance.
fn near_center(p: [i32; 3], to: Vec3, dist: f64) -> bool {
    Vec3::from_array(center(p)).distance_sqr(to) < dist * dist
}

fn section(p: [i32; 3]) -> [i32; 3] {
    [p[0] >> 4, p[1] >> 4, p[2] >> 4]
}

/// Walks from one claimed point of a village to the next at night.
#[derive(Debug, Default)]
pub(crate) struct VillageWalk {
    // The point it walks to.
    poi: [i32; 3],
    // Points it has been to.
    visited: Vec<[i32; 3]>,
    path: Path,
    // Section and tick of the last search that found no village.
    none_near: Option<([i32; 3], u64)>,
}

impl VillageWalk {
    /// Finds a point of the village and a path to it.
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        if self.visited.len() > 15 {
            self.visited.remove(0);
        }
        if super::drowned::bright_outside(e.dim, level) {
            return false;
        }
        let at = containing(e.pos.to_array());
        let here = section(at);
        let now = level.tick();
        if self
            .none_near
            .is_some_and(|(s, t)| s == here && now.saturating_sub(t) < LOOK_AGAIN)
        {
            return false;
        }
        let mut villages = Vec::new();
        level.village_sections(here, VILLAGE_SECTIONS, &mut villages);
        if villages.is_empty() {
            self.none_near = Some((here, now));
            return false;
        }
        self.none_near = None;
        let visited = &self.visited;
        let next_poi = |p: [i32; 3]| {
            let mut pois = Vec::new();
            level.village_points(p, POI_RANGE, &mut pois);
            pois.into_iter().find(|p| !visited.contains(p))
        };
        let in_village = |p: [i32; 3]| {
            let s = section(p);
            villages
                .iter()
                .any(|v| (0..3).all(|i| (v[i] - s[i]).abs() <= 1))
        };
        let spot = random_pos::pick(
            e,
            level,
            Ground::Land,
            15.0,
            |r| Some(random_pos::direction(r, 15, 7)),
            |p| {
                if !in_village(p) {
                    return f64::NEG_INFINITY;
                }
                next_poi(p).map_or(f64::NEG_INFINITY, |poi| {
                    -(0..3)
                        .map(|i| f64::from(poi[i] - at[i]).powi(2))
                        .sum::<f64>()
                })
            },
        );
        let Some(poi) = spot.and_then(|p| next_poi(containing(p.to_array()))) else {
            return false;
        };
        self.poi = poi;
        let breaks = e.breaks_doors();
        e.m().nav.opens_doors = breaks;
        let mut path = nav::plan(e, level, poi, 0);
        if path.is_none()
            && let Some(step) = e.pos_towards(level, 10, 7, random_pos::bottom_center(poi))
        {
            path = nav::plan(e, level, containing(step.to_array()), 0);
        }
        // Every later path of the mob may lead through closed doors.
        e.m().nav.opens_doors = true;
        let Some(path) = path else {
            return false;
        };
        let door = path
            .nodes
            .iter()
            .find(|n| nav::mob_door(level.block(n[0], n[1] + 1, n[2])))
            .copied();
        let way = match door {
            Some(n) => nav::plan(e, level, n, 0),
            None => Some(path),
        };
        self.path = way.unwrap_or_default();
        !self.path.nodes.is_empty()
    }

    /// Vanilla canContinueToUse.
    pub(crate) fn can_continue<P>(&self, e: &mut Entity<P>) -> bool {
        let reach = f64::from(e.size().width) + 4.0;
        !e.m().nav.is_done() && !near_center(self.poi, e.pos, reach)
    }

    /// Vanilla start.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        nav::follow_path(e, level, std::mem::take(&mut self.path), 1.0);
    }

    /// The point counts as visited unless something else came up.
    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>) {
        if e.m().nav.is_done() || near_center(self.poi, e.pos, 4.0) {
            self.visited.push(self.poi);
        }
    }
}

/// The wooden door a mob bumped into on its path.
pub(crate) fn door_ahead<P>(e: &mut Entity<P>, level: &impl Level) -> Option<[i32; 3]> {
    if !e.horizontal_collision || e.m().nav.is_done() {
        return None;
    }
    let is_door = |p: [i32; 3]| nav::mob_door(level.block(p[0], p[1], p[2]));
    let pos = e.pos;
    let (path, next) = e.m().nav.debug_path();
    let on_path = path
        .iter()
        .take(next + 2)
        .map(|n| [n[0], n[1] + 1, n[2]])
        .find(|d| {
            let (x, z) = (f64::from(d[0]) - pos.x, f64::from(d[2]) - pos.z);
            x * x + z * z <= 2.25 && is_door(*d)
        });
    let at = containing(pos.to_array());
    let above = [at[0], at[1] + 1, at[2]];
    on_path.or_else(|| is_door(above).then_some(above))
}

/// Breaks a wooden door in its way on hard difficulty.
#[derive(Debug)]
pub(crate) struct BreakDoor {
    // Only breaks doors in a raid and also on normal difficulty.
    raids: bool,
    // Upper half of the door.
    door: [i32; 3],
    time: i32,
    shown: i32,
    // Ticks left of the last swing.
    swing: i32,
}

impl BreakDoor {
    /// A goal that has not seen a door yet.
    pub(crate) fn new() -> Self {
        Self {
            raids: false,
            door: [0; 3],
            time: 0,
            shown: -1,
            swing: 0,
        }
    }

    /// The goal of a vindicator.
    pub(crate) fn in_raids() -> Self {
        Self {
            raids: true,
            ..Self::new()
        }
    }

    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        if self.raids {
            "vindicator_break_door"
        } else {
            "break_door"
        }
    }

    /// The class name for the goal selector debug value.
    pub(crate) fn debug_name(&self) -> &'static str {
        if self.raids {
            "VindicatorBreakDoorGoal"
        } else {
            "BreakDoorGoal"
        }
    }

    // The difficulty lets the mob break doors.
    fn hard_enough(&self, level: &impl Level) -> bool {
        level.difficulty() >= if self.raids { 2 } else { 3 }
    }

    // A vindicator needs a raid that runs.
    fn has_cause<P>(&self, e: &Entity<P>) -> bool {
        !self.raids || e.mob().is_some_and(|m| m.x.raid.is_some_and(|r| r.active))
    }

    fn closed(&self, level: &impl Level) -> bool {
        let s = level.block(self.door[0], self.door[1], self.door[2]);
        nav::mob_door(s) && prop(s, "open") == Some("false")
    }

    /// The mob bumped into a closed door on its path.
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        if !self.has_cause(e) || self.raids && e.rng.next_int(reduced(10)) != 0 {
            return false;
        }
        let Some(door) = door_ahead(e, level) else {
            return false;
        };
        self.door = door;
        level.mob_griefing() && self.hard_enough(level) && self.closed(level)
    }

    /// Vanilla canContinueToUse.
    pub(crate) fn can_continue<P>(&self, e: &Entity<P>, level: &impl Level) -> bool {
        self.has_cause(e)
            && self.time <= DOOR_TICKS
            && self.closed(level)
            && near_center(self.door, e.pos, 2.0)
            && self.hard_enough(level)
    }

    /// Vanilla start.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>) {
        self.time = 0;
        if self.raids {
            e.m().no_action_time = 0;
        }
    }

    /// Starts the work on the door over.
    pub(crate) fn restart(&mut self) {
        self.time = 0;
    }

    /// The cracks go away.
    pub(crate) fn stop<P>(&self, e: &Entity<P>, fx: &mut Vec<Effect>) {
        self.cracks(e, -1, fx);
    }

    /// Bangs on the door until it falls.
    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        self.swing = (self.swing - 1).max(0);
        if e.rng.next_int(20) == 0 {
            fx.push(Effect::Game(GameOp::LevelEvent {
                event: BANG,
                pos: self.door,
                data: 0,
            }));
            if self.swing == 0 {
                swing_for_attack(e, fx);
                self.swing = SWING;
            }
        }
        self.time += 1;
        let stage = (self.time as f32 / DOOR_TICKS as f32 * 10.0) as i32;
        if stage != self.shown {
            self.cracks(e, stage, fx);
            self.shown = stage;
        }
        if self.time == DOOR_TICKS && self.hard_enough(level) {
            fx.push(Effect::Game(GameOp::Grief(Grief::BreakDoor {
                mob: e.id,
                pos: self.door,
                from: level.block(self.door[0], self.door[1], self.door[2]),
            })));
        }
    }

    // The crack stage of the door for the players around.
    fn cracks<P>(&self, e: &Entity<P>, stage: i32, fx: &mut Vec<Effect>) {
        crate::entity_hooks::break_progress(e.id, self.door, stage);
        let [x, y, z] = self.door;
        let packet = BlockDestruction {
            id: e.id,
            pos: magnetite_protocol::types::BlockPos { x, y, z },
            progress: stage as i8 as u8,
        };
        fx.push(Effect::Tracking {
            id: e.id,
            packet: std::sync::Arc::new(packet.to_bytes()),
        });
    }
}

/// True for zombies that walk on the ground and so may break doors.
pub(crate) fn may_break_doors(name: &str) -> bool {
    matches!(
        name,
        "zombie" | "husk" | "zombie_villager" | "zombified_piglin" | "frostbite"
    )
}

impl<P> Entity<P> {
    /// True for a zombie that breaks doors.
    pub fn breaks_doors(&self) -> bool {
        self.kept(BREAKS_DOORS)
            .and_then(Tag::as_i64)
            .is_some_and(|v| v != 0)
            && self.mob().is_some_and(|m| may_break_doors(m.x.name))
    }

    /// Lets a zombie break doors or not.
    pub fn set_breaks_doors(&mut self, on: bool) {
        if self.mob().is_some_and(|m| may_break_doors(m.x.name)) {
            self.set_kept(BREAKS_DOORS, on.then(|| Tag::from(true)));
        }
    }

    /// Starts the work on a door over after a plugin kept it.
    pub fn restart_break_door(&mut self) {
        if let Some(m) = self.mob_mut() {
            m.goals.restart_break_door();
        }
    }

    /// Arms or disarms a rabbit whose kind changed.
    pub fn rabbit_changed(&mut self) {
        if self.killer_rabbit() {
            self.m().goals.set_fierce();
            self.turn_fierce();
        } else if self.kind.name == "minecraft:rabbit" {
            self.remove_mob_modifier("attack_damage", "minecraft:evil");
        }
    }

    /// Lists the goals with those that its doors and weapon and kind bring.
    pub fn list_goals(&mut self) -> Option<Vec<super::GoalInfo>> {
        self.mob()?;
        self.sync_door_goal();
        self.sync_weapon_goal();
        Some(self.m().goal_infos())
    }

    /// Gives a skeleton the goal of its weapon and a killer rabbit its teeth.
    pub(crate) fn sync_weapon_goal(&mut self) {
        static BOW: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
        if self.killer_rabbit() {
            if self.m().goals.set_fierce() {
                self.turn_fierce();
            }
            return;
        }
        let m = self.m();
        if !matches!(
            m.x.name,
            "skeleton" | "stray" | "bogged" | "parched" | "wither_skeleton"
        ) {
            return;
        }
        let bow = *BOW.get_or_init(|| {
            magnetite_data::registries::ITEM
                .id("bow")
                .map_or(-1, |i| i as i32)
        });
        let hands = [super::equip::MAINHAND, super::equip::OFFHAND];
        let shoots = hands.iter().any(|&h| {
            let s = &m.x.equip.slots[h];
            !s.is_empty() && s.item == bow
        });
        m.goals.set_weapon(shoots);
    }

    /// False for a drowned without a trident in its main hand.
    pub(super) fn can_throw(&self) -> bool {
        static TRIDENT: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
        if self.kind.name != "minecraft:drowned" {
            return true;
        }
        let trident = *TRIDENT.get_or_init(|| magnetite_data::registries::ITEM.id("trident"));
        let held = self.mob().map(|m| &m.x.equip.slots[super::equip::MAINHAND]);
        held.is_some_and(|s| !s.is_empty() && Some(s.item as u32) == trident)
    }

    /// True for the rabbit that bites.
    pub(super) fn killer_rabbit(&self) -> bool {
        self.kind.name == "minecraft:rabbit"
            && matches!(
                self.meta
                    .get(magnetite_data::entity_data::rabbit::DATA_TYPE_ID.index),
                Some(MetaValue::Int(99))
            )
    }

    /// Adds or takes the door goal and the paths through doors once the saved switch changed.
    pub(crate) fn sync_door_goal(&mut self) {
        let on = self.breaks_doors();
        if self.m().goals.breaks_doors != on {
            let m = self.m();
            m.goals.set_break_door(on);
            m.nav.opens_doors = on;
        }
    }
}

#[cfg(test)]
#[path = "village_walk_tests.rs"]
mod tests;
