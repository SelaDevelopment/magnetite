// Cats rest on beds, chests and furnaces. They join a sleeping owner and bring a gift in the morning.

use super::control::in_block_tag;
use super::goals::reduced;
use super::grief::{MoveTo, Walk, prop};
use super::nav;
use crate::entity::{Effect, Entity, Level, Sleeper};
use crate::gameevent::containing;
use crate::math::{Aabb, Vec3};
use magnetite_data::blocks;
use magnetite_data::entity_data::cat::{IS_LYING, RELAX_STATE_ONE};
use magnetite_protocol::types::MetaValue;

const LIE_WALK: Walk = Walk {
    speed: 1.1,
    range: 8,
    vertical_start: -2,
    vertical: 6,
    lift: 1,
    accepted: 1.0,
    repath: 40,
};

const SIT_WALK: Walk = Walk {
    speed: 0.8,
    range: 8,
    vertical_start: 0,
    vertical: 1,
    lift: 1,
    accepted: 1.0,
    repath: 40,
};

const TO_BED: f64 = 1.100000023841858;
const DEEP_SLEEP: i32 = 100;
const GIFT_CHANCE: f32 = 0.7;
/// Hours of the day a cat brings a gift in.
const MORNING: (i64, i64) = (23667, 362);

/// What tamed cats do on their own.
#[derive(Debug, Clone)]
pub(crate) enum CatGoal {
    /// Lies down next to its sleeping owner.
    Relax { bed: [i32; 3], ticks: i32 },
    /// Lies on a bed.
    Lie { walk: MoveTo },
    /// Sits on a chest or a furnace.
    Sit { walk: MoveTo },
}

fn empty_above(level: &impl Level, p: [i32; 3]) -> bool {
    blocks::is_air_state(level.block(p[0], p[1] + 1, p[2]))
}

fn may_lie(level: &impl Level, p: [i32; 3]) -> bool {
    let state = level.block(p[0], p[1], p[2]);
    empty_above(level, p) && in_block_tag(state, "minecraft:cats_can_lie_on")
}

fn may_sit(level: &impl Level, p: [i32; 3]) -> bool {
    let state = level.block(p[0], p[1], p[2]);
    if !in_block_tag(state, "minecraft:cats_can_sit_on") || !empty_above(level, p) {
        return false;
    }
    match blocks::block_of_state(state).map(|b| b.name) {
        Some("minecraft:chest") => level.container_at(p).is_none_or(|c| c.viewers < 1),
        Some("minecraft:furnace") => prop(state, "lit") == Some("true"),
        _ => prop(state, "part") != Some("head"),
    }
}

// The foot of the bed the owner sleeps in.
fn bed_of<P>(e: &mut Entity<P>, level: &impl Level) -> Option<[i32; 3]> {
    let (at, sleep) = owner(e, level)?;
    if !sleep.asleep || at.distance_sqr(e.pos) > 100.0 {
        return None;
    }
    let p = containing(at.to_array());
    let state = level.block(p[0], p[1], p[2]);
    if !in_block_tag(state, "minecraft:cats_can_lie_on") {
        return None;
    }
    let (x, z) = match prop(state, "facing") {
        Some("north") => (0, 1),
        Some("south") => (0, -1),
        Some("west") => (1, 0),
        Some("east") => (-1, 0),
        _ => (0, 0),
    };
    Some([p[0] + x, p[1], p[2] + z])
}

fn owner<P>(e: &mut Entity<P>, level: &impl Level) -> Option<(Vec3, Sleeper)> {
    let id = e.m().x.owner.filter(|_| !e.m().x.sitting)?;
    Some((level.player(id)?.pos, level.sleeper(id)?))
}

// Another cat rests at the bed.
fn taken(me: i32, level: &impl Level, bed: [i32; 3]) -> bool {
    let p = Vec3::new(f64::from(bed[0]), f64::from(bed[1]), f64::from(bed[2]));
    let area = Aabb::new(p, p + Vec3::new(1.0, 1.0, 1.0)).inflate(2.0, 2.0, 2.0);
    let mut near = Vec::new();
    level.entities_near(&area, &mut near);
    let rests = |id: i32| {
        [IS_LYING, RELAX_STATE_ONE]
            .iter()
            .any(|s| level.meta_of(id, s.index) == Some(MetaValue::Boolean(true)))
    };
    near.iter()
        .any(|n| n.id != me && crate::entity::kind_name(n.kind) == "minecraft:cat" && rests(n.id))
}

fn walk_to<P>(e: &mut Entity<P>, level: &impl Level, bed: [i32; 3]) {
    let to = Vec3::new(f64::from(bed[0]), f64::from(bed[1]), f64::from(bed[2]));
    nav::move_to(e, level, to, TO_BED);
}

impl CatGoal {
    pub(super) fn relax() -> Self {
        let bed = [0; 3];
        Self::Relax { bed, ticks: 0 }
    }

    pub(super) fn lie() -> Self {
        let walk = MoveTo::default();
        Self::Lie { walk }
    }

    pub(super) fn sit() -> Self {
        let walk = MoveTo::default();
        Self::Sit { walk }
    }

    pub(super) fn paper_key(&self) -> &'static str {
        match self {
            Self::Relax { .. } => "cat_relax_on_owner",
            Self::Lie { .. } => "cat_lie_on_block",
            Self::Sit { .. } => "cat_sit_on_block",
        }
    }

    pub(super) fn debug_name(&self) -> &'static str {
        match self {
            Self::Relax { .. } => "CatRelaxOnOwnerGoal",
            Self::Lie { .. } => "CatLieOnBlockGoal",
            Self::Sit { .. } => "CatSitOnBlockGoal",
        }
    }

    pub(super) fn every_tick(&self) -> bool {
        !matches!(self, Self::Relax { .. })
    }

    pub(super) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        if !e.has_owner() || e.m().x.sitting {
            return false;
        }
        match self {
            Self::Relax { bed, .. } => {
                let Some(found) = bed_of(e, level) else {
                    return false;
                };
                *bed = found;
                !taken(e.id, level, found)
            }
            Self::Lie { walk } => {
                !e.cat_marked(IS_LYING.index)
                    && walk.can_use_in(40, e, &LIE_WALK, |p| may_lie(level, p))
            }
            Self::Sit { walk } => walk.can_use(e, &SIT_WALK, |p| may_sit(level, p)),
        }
    }

    pub(super) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Relax { bed, .. } => {
                let asleep = owner(e, level).is_some_and(|(_, s)| s.asleep);
                asleep && !taken(e.id, level, *bed)
            }
            Self::Lie { walk } => walk.can_continue(may_lie(level, walk.target())),
            Self::Sit { walk } => walk.can_continue(may_sit(level, walk.target())),
        }
    }

    pub(super) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            Self::Relax { bed, .. } => walk_to(e, level, *bed),
            Self::Lie { walk } => walk.start(e, level, &LIE_WALK),
            Self::Sit { walk } => walk.start(e, level, &SIT_WALK),
        }
        e.sit_pose(false);
    }

    pub(super) fn stop<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        match self {
            Self::Relax { ticks, .. } => {
                e.cat_mark(IS_LYING.index, false);
                let slept = owner(e, level).is_some_and(|(_, s)| s.ticks >= DEEP_SLEEP);
                if slept && e.rng.next_float() < gift_chance(e.dim, level.day_time()) {
                    e.morning_gift(level, fx);
                }
                *ticks = 0;
                e.cat_mark(RELAX_STATE_ONE.index, false);
                e.m().nav.stop();
            }
            Self::Lie { .. } => e.cat_mark(IS_LYING.index, false),
            Self::Sit { .. } => e.sit_pose(false),
        }
    }

    pub(super) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            Self::Relax { bed, ticks } => {
                let Some((at, _)) = owner(e, level) else {
                    return;
                };
                e.sit_pose(false);
                walk_to(e, level, *bed);
                if e.pos.distance_sqr(at) >= 2.5 {
                    e.cat_mark(IS_LYING.index, false);
                    return;
                }
                *ticks += 1;
                let lies = *ticks > reduced(16);
                if lies {
                    e.cat_mark(IS_LYING.index, true);
                } else {
                    e.m().look.look_at_by(at, 45.0, 45.0);
                }
                e.cat_mark(RELAX_STATE_ONE.index, !lies);
            }
            Self::Lie { walk } => {
                walk.tick(e, level, &LIE_WALK);
                e.sit_pose(false);
                e.cat_mark(IS_LYING.index, walk.reached());
            }
            Self::Sit { walk } => {
                walk.tick(e, level, &SIT_WALK);
                e.sit_pose(walk.reached());
            }
        }
    }
}

fn gift_chance(dim: u8, time: i64) -> f32 {
    let hour = time.rem_euclid(24000);
    let morning = hour >= MORNING.0 || hour < MORNING.1;
    let sun = !magnetite_data::dims::type_of(dim).fixed_time;
    if morning && sun { GIFT_CHANCE } else { 0.0 }
}

impl<P> Entity<P> {
    fn cat_marked(&self, slot: u8) -> bool {
        self.meta.get(slot) == Some(&MetaValue::Boolean(true))
    }

    fn cat_mark(&mut self, slot: u8, on: bool) {
        if self.cat_marked(slot) != on {
            self.meta.set(slot, MetaValue::Boolean(on));
        }
    }

    // Jumps to a free spot close by and leaves a gift there.
    fn morning_gift(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let [x, y, z] = self.block_pos();
        let to = [
            x + self.rng.next_int(11) - 5,
            y + self.rng.next_int(5) - 2,
            z + self.rng.next_int(11) - 5,
        ];
        self.hop_to(level, to);
        let turn = f64::from(self.body_yaw.to_radians());
        let [x, y, z] = self.block_pos();
        let at = Vec3::new(
            f64::from(x) - turn.sin(),
            f64::from(y),
            f64::from(z) + turn.cos(),
        );
        self.gift_from("gameplay/cat_morning_gift", at, None, fx);
    }

    // Lands on the ground below a block when there is room.
    fn hop_to(&mut self, level: &impl Level, to: [i32; 3]) -> bool {
        let [x, mut y, z] = to;
        let lowest = magnetite_data::dims::type_of(self.dim).min_y;
        let lands = |y: i32| {
            in_block_tag(
                level.block(x, y - 1, z),
                "minecraft:entities_can_teleport_to",
            )
        };
        while y > lowest && !lands(y) {
            y -= 1;
        }
        if y <= lowest {
            return false;
        }
        let place = Vec3::new(f64::from(x), f64::from(y), f64::from(z));
        let body = self.size().at(place);
        if level
            .border()
            .is_some_and(|b| b.stops(place.x, place.z, &body))
        {
            return false;
        }
        let ground = level.block(x, y - 1, z);
        if in_block_tag(ground, "minecraft:cat_does_not_teleport_to")
            || !super::teleport::box_clear(level, &body)
        {
            return false;
        }
        self.appear(place)
    }
}

#[cfg(test)]
#[path = "cat_rest_tests.rs"]
mod tests;
