// Geysers of potent sulfur lift entities and leak gas.

use crate::blocks::{ChunkAccess, GameLevel};
use crate::game::{Game, GameEntity};
use magnetite_block::blocks::{GEYSER_COUNTDOWN, GEYSER_STATE, geyser_height, geyser_mouth};
use magnetite_block::state::{prop, with};
use magnetite_block::{GameEvent, Level, Pos, flags};
use magnetite_entity::entity_events::{Who, cause};
use magnetite_entity::{BlockView, Effect, EffectApply, EffectSpec, GameOp, Vec3, body_hooks};
use magnetite_nbt::Tag;
use magnetite_worldgen::random::{RandomSource, XoroshiroRandomSource};

/// Block entity type of potent sulfur.
pub(crate) const KIND: &str = "minecraft:potent_sulfur";

const SALT: i64 = -904011478;
/// Ticks between two looks at the gas.
const GAS_EVERY: i64 = 10;
const GAS_TICKS: i32 = 80;
const GAS_RANGE: f64 = 3.0;
const COUNT_EVERY: i64 = 20;
const LIFT: f64 = 0.20000000298023224;
const BASE_SPEED: f64 = 0.30000001192092896;

struct View<'a>(&'a dyn Level);

impl BlockView for View<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.block([x, y, z])
    }
}

/// One tick of potent sulfur.
pub(crate) fn tick<A: ChunkAccess>(level: &mut GameLevel<'_, A>, pos: Pos, fx: &mut Vec<Effect>) {
    let state = level.block(pos);
    let Some(now) = prop(state, GEYSER_STATE).filter(|s| *s != "dry") else {
        return;
    };
    let Some(mouth) = geyser_mouth(level, pos) else {
        return;
    };
    let water = mouth[1] - pos[1] - 1;
    if matches!(now, "erupting" | "continuous") {
        lift(level, pos, mouth, water, fx);
    }
    if matches!(now, "dormant" | "erupting") && level.game_time() % COUNT_EVERY == 0 {
        count_down(level, pos, state, water);
    }
    if matches!(now, "wet" | "dormant") && level.game_time() % GAS_EVERY == 0 {
        leak(level, mouth, fx);
    }
}

// Entities in the jet.
fn lift<A: ChunkAccess>(
    level: &GameLevel<'_, A>,
    pos: Pos,
    mouth: Pos,
    water: i32,
    fx: &mut Vec<Effect>,
) {
    let height = geyser_height(level, pos, water);
    let lo = [pos[0], pos[1] + 1, pos[2]].map(f64::from);
    let hi = [lo[0] + 1.0, lo[1] + f64::from(height.max(1)), lo[2] + 1.0];
    for e in level.entities_in_box(lo, hi) {
        fx.push(Effect::Game(GameOp::GeyserLift {
            target: e.id,
            sulfur: pos,
            mouth,
            most: BASE_SPEED + f64::from(water) * 0.1,
        }));
    }
}

// Seconds a geyser keeps doing what it does.
fn wait(seed: i64, pos: Pos, dormant: bool, water: i32) -> i32 {
    let mut rng = XoroshiroRandomSource::new(seed ^ SALT)
        .fork_positional()
        .at(pos[0], pos[1], pos[2]);
    if dormant {
        return 10 * (water - 1) + rng.next_int_between_inclusive(15, 30);
    }
    rng.next_int();
    water - 1 + rng.next_int_between_inclusive(1, 2)
}

fn count_down<A: ChunkAccess>(level: &mut GameLevel<'_, A>, pos: Pos, state: u32, water: i32) {
    let dormant = prop(state, GEYSER_STATE) == Some("dormant");
    let saved = level
        .block_entity(pos)
        .and_then(|be| be.data.get(GEYSER_COUNTDOWN))
        .and_then(Tag::as_i64)
        .unwrap_or(-1);
    let mut left = saved as i32;
    if left <= 0 {
        left = wait(level.world_seed(), pos, dormant, water);
    }
    left = (left - 1).max(0);
    if let Some(be) = level.block_entity_mut(pos) {
        be.data.insert(GEYSER_COUNTDOWN.into(), Tag::Int(left));
    }
    if left > 0 {
        return;
    }
    let next = if dormant { "erupting" } else { "dormant" };
    magnetite_block::set_block(level, pos, with(state, GEYSER_STATE, next), flags::ALL);
    if !dormant {
        magnetite_block::game_event(level, GameEvent::BlockDeactivate, pos, None, Some(state));
    }
}

// Whether gas reaches a pair of eyes.
fn breathes(level: &dyn Level, e: &GameEntity, mouth: Pos) -> bool {
    let eye = Vec3::new(e.pos.x, e.pos.y + e.eye_height(), e.pos.z);
    let at = eye.to_array().map(|v| v.floor() as i32);
    let middle = |y: i32| Vec3::from_array([mouth[0], y, mouth[2]].map(|v| f64::from(v) + 0.5));
    let low = Vec3::new(eye.x, eye.y - 1.0, eye.z);
    let below = low.to_array().map(|v| v.floor() as i32);
    magnetite_data::blocks::collision_boxes(level.block(at)).is_empty()
        && eye.distance_sqr(middle(mouth[1])) <= GAS_RANGE * GAS_RANGE
        && magnetite_block::blocks::is_water_source(level.block(below))
        && e.clip(&View(level), middle(mouth[1] - 1), low).is_none()
}

// Gas over the water makes whoever stands in it dizzy.
fn leak<A: ChunkAccess>(level: &GameLevel<'_, A>, mouth: Pos, fx: &mut Vec<Effect>) {
    let Some(store) = level.store() else { return };
    let lo = mouth.map(f64::from);
    let hi = [lo[0] + 3.5, lo[1] + 1.0, lo[2] + 3.5];
    for r in level.entities_in_box([lo[0] - 2.5, lo[1], lo[2] - 2.5], hi) {
        // Safe because entities do not change while block code runs.
        let Some(e) = (unsafe { store.get_shared(r.id) }) else {
            continue;
        };
        if !r.living || r.spectator || !e.is_alive() || !breathes(level, e, mouth) {
            continue;
        }
        let nausea = magnetite_data::registries::MOB_EFFECT.id("minecraft:nausea");
        fx.extend(nausea.map(|effect| {
            Effect::MobEffect(EffectApply {
                target: r.id,
                spec: EffectSpec {
                    effect: effect as i32,
                    amplifier: 0,
                    duration: GAS_TICKS,
                    ambient: true,
                    visible: true,
                    icon: true,
                    hidden: None,
                },
                scale: 1.0,
                source: None,
                origin: None,
                cause: cause::UNKNOWN,
            })
        }));
    }
}

fn unmoved(e: &GameEntity) -> bool {
    e.is_player()
        || !e.is_alive()
        || e.vehicle.is_some()
        || magnetite_block::items::stack::in_tag(
            "minecraft:entity_type",
            "minecraft:not_affected_by_geysers",
            e.kind.id as i32,
        )
}

impl Game {
    /// Speeds an entity in a geyser up.
    pub(crate) fn geyser_lift(&mut self, target: i32, sulfur: Pos, mouth: Pos, most: f64) {
        let tick = self.tick;
        let Some(e) = self.entities.get_mut(target) else {
            return;
        };
        if e.vel.y > -0.5 && e.fall_distance > 1.0 {
            e.fall_distance = 1.0;
        }
        if unmoved(e) || e.boat_driven() || e.driven(tick) || e.vel.y >= most {
            return;
        }
        let add = Vec3::new(0.0, LIFT, 0.0);
        let top = Vec3::from_array(mouth.map(f64::from));
        body_hooks::geyser(Who::of(e), sulfur, top, add);
        e.vel = e.vel + add;
        e.needs_sync = true;
    }
}

#[cfg(test)]
#[path = "geyser_tests.rs"]
mod tests;
