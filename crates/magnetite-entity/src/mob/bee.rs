// Bees and how they sting.

use super::control::in_block_tag;
use super::grief::prop;
use super::nav;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearPlayer};
use crate::math::{Vec3, mth};
use crate::potion::{EffectApply, EffectSpec};
use magnetite_data::entity_data::{bee, entity};
use magnetite_protocol::types::MetaValue;

const ROLLS: i8 = 2;
const STUNG: i8 = 4;
const NECTAR: i8 = 8;
/// Ticks between two tries to sting.
const REST: i32 = 20;
/// Speed of a bee that chases its target.
const CHASE: f64 = 1.399999976158142;
/// Ticks under water a bee stands.
const SOAKED: i32 = 20;

/// What a bee is doing.
#[derive(Debug, Clone, Default)]
pub struct BeeState {
    nectar: bool,
    pub(super) flower: Option<[i32; 3]>,
    pub(super) hive: Option<[i32; 3]>,
    /// Whether it sits on a flower.
    pub(super) pollinating: bool,
    /// Ticks until it looks for another flower.
    pub(super) flower_wait: i32,
    /// Ticks until it looks for another hive.
    pub(super) hive_wait: i32,
    /// Hives it could not get to.
    pub(super) shunned: Vec<[i32; 3]>,
    // Crops it grew since it got its nectar.
    crops: i32,
    // Ticks since it lost its sting.
    since_sting: i32,
    // Ticks under water without a break.
    soaked: i32,
    // Ticks it stays out of every hive.
    barred: i32,
    // Ticks without nectar.
    dry: i32,
    // Whether it rolls when a plugin chose that.
    rolls: Option<bool>,
}

impl BeeState {
    /// Whether the bee carries nectar.
    pub fn nectar(&self) -> bool {
        self.nectar
    }

    /// Sets whether a loaded bee carries nectar.
    pub(super) fn set_nectar(&mut self, nectar: bool) {
        self.nectar = nectar;
    }

    /// The hive and the flower the bee remembers.
    pub fn places(&self) -> (Option<[i32; 3]>, Option<[i32; 3]>) {
        (self.hive, self.flower)
    }

    /// Ticks since the bee lost its sting.
    pub fn since_sting(&self) -> i32 {
        self.since_sting
    }

    /// Sets the ticks since the bee lost its sting.
    pub fn set_since_sting(&mut self, ticks: i32) {
        self.since_sting = ticks;
    }

    /// Ticks the bee stays out of every hive.
    pub fn barred(&self) -> i32 {
        self.barred
    }

    /// Keeps the bee out of every hive for some ticks.
    pub fn set_barred(&mut self, ticks: i32) {
        self.barred = ticks;
    }

    /// Sets the hive the bee remembers.
    pub fn set_hive(&mut self, hive: Option<[i32; 3]>) {
        self.hive = hive;
    }

    /// Sets the flower the bee remembers.
    pub fn set_flower(&mut self, flower: Option<[i32; 3]>) {
        self.flower = flower;
    }

    /// Crops the bee grew since it got its nectar.
    pub fn crops(&self) -> i32 {
        self.crops
    }

    /// Sets the crops the bee grew since it got its nectar.
    pub fn set_crops(&mut self, crops: i32) {
        self.crops = crops;
    }

    /// Ticks the bee has no nectar.
    pub fn dry(&self) -> i32 {
        self.dry
    }

    /// Sets the ticks the bee has no nectar.
    pub fn set_dry(&mut self, ticks: i32) {
        self.dry = ticks;
    }

    /// Whether the bee rolls when a plugin chose that.
    pub fn rolls(&self) -> Option<bool> {
        self.rolls
    }

    /// Chooses whether the bee rolls.
    pub fn set_rolls(&mut self, rolls: Option<bool>) {
        self.rolls = rolls;
    }
}

/// True for a block bees collect nectar from.
pub(super) fn attracts_bees(state: u32) -> bool {
    let sunflower = magnetite_data::blocks::block_of_state(state)
        .is_some_and(|b| b.name == "minecraft:sunflower");
    in_block_tag(state, "minecraft:bee_attractive")
        && prop(state, "waterlogged") != Some("true")
        && (!sunflower || prop(state, "half") == Some("upper"))
}

/// True when fire burns around a hive.
pub(super) fn burns(level: &impl Level, hive: [i32; 3]) -> bool {
    let fire = |at: [i32; 3]| {
        let b = magnetite_data::blocks::block_of_state(level.block(at[0], at[1], at[2]));
        b.is_some_and(|b| b.name == "minecraft:fire")
    };
    (0..27).any(|i| {
        let step = [i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1];
        fire([hive[0] + step[0], hive[1] + step[1], hive[2] + step[2]])
    })
}

/// True for a block bees live in.
pub(super) fn is_hive(state: u32) -> bool {
    magnetite_data::blocks::block_of_state(state)
        .is_some_and(|b| matches!(b.name, "minecraft:beehive" | "minecraft:bee_nest"))
}

/// Nearest block in a box around a point that passes the test.
pub(super) fn nearest(
    level: &impl Level,
    at: Vec3,
    radius: i32,
    test: impl Fn(u32) -> bool,
) -> Option<[i32; 3]> {
    let c = [mth::floor(at.x), mth::floor(at.y), mth::floor(at.z)];
    let mut best: Option<([i32; 3], i32)> = None;
    for dx in -radius..=radius {
        for dy in -radius / 2..=radius / 2 {
            for dz in -radius..=radius {
                let d = dx * dx + dy * dy + dz * dz;
                if best.is_some_and(|b| b.1 <= d) {
                    continue;
                }
                let p = [c[0] + dx, c[1] + dy, c[2] + dz];
                if test(level.block(p[0], p[1], p[2])) {
                    best = Some((p, d));
                }
            }
        }
    }
    best.map(|b| b.0)
}

fn bee_target<P>(e: &Entity<P>, level: &impl Level) -> Option<NearPlayer> {
    let id = e.mob()?.x.target?;
    let found = level.player(id).or_else(|| level.living(id));
    found.filter(|t| t.attackable)
}

/// The goal of an angry bee.
#[derive(Debug, Clone, Default)]
pub(crate) struct Sting {
    // Ticks until it may sting.
    rest: i32,
    // Ticks until it looks for a new way.
    recalc: i32,
    // Where its way leads.
    pathed: Option<Vec3>,
}

impl Sting {
    /// Flies at the target and stings it once it is in reach.
    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(t) = bee_target(e, level) else {
            return;
        };
        let eye = t.pos + Vec3::new(0.0, t.eye_height, 0.0);
        e.m().look.set_look_at(eye);
        self.recalc = (self.recalc - 1).max(0);
        let moved = |p: Vec3| t.pos.distance_sqr(p) >= 1.0;
        if self.recalc == 0 && (self.pathed.is_none_or(moved) || e.rng.next_float() < 0.05) {
            self.pathed = Some(t.pos);
            self.recalc = 4 + e.rng.next_int(7);
            let far = e.pos.distance_sqr(t.pos);
            if far > 1024.0 {
                self.recalc += 10;
            } else if far > 256.0 {
                self.recalc += 5;
            }
            if !nav::chase(e, level, &t, CHASE) {
                self.recalc += 15;
            }
        }
        self.rest = (self.rest - 1).max(0);
        if self.rest == 0 && super::goals::within_reach(e, &t) && super::targets::sees(e, level, &t)
        {
            self.rest = REST;
            super::goals::swing_for_attack(e, fx);
            fx.push(Effect::Game(GameOp::Melee {
                attacker: e.id,
                target: t.id,
                damage: e.m().x.attack,
            }));
        }
    }
}

impl<P> Entity<P> {
    /// What a bee remembers.
    pub(super) fn bee_state(&mut self) -> &mut BeeState {
        self.m().x.bee.get_or_insert_with(Box::default)
    }

    /// One tick of bee behaviour.
    pub(crate) fn bee_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let (angry, stung) = (self.raging(level), self.has_stung());
        self.wear_out(level.tick(), stung, fx);
        let chosen = self.bee_state().rolls;
        self.roll(level, angry && !stung, chosen);
        let st = self.bee_state();
        st.barred = (st.barred - 1).max(0);
        st.hive_wait = (st.hive_wait - 1).max(0);
        st.flower_wait = (st.flower_wait - 1).max(0);
        st.dry += i32::from(!st.nectar);
        if self.age.is_multiple_of(20) && !super::bee_goals::hive_valid(self, level) {
            self.bee_state().hive = None;
        }
    }

    /// Gives a bee nectar or takes it.
    pub fn set_bee_nectar(&mut self, nectar: bool) {
        let st = self.bee_state();
        st.nectar = nectar;
        if nectar {
            st.dry = 0;
        }
        self.set_bee_flag(NECTAR, nectar);
    }

    /// Lets a bee rest before it looks for another flower.
    pub(super) fn bee_flower_pause(&mut self) {
        let ticks = 20 + self.rng.next_int(41);
        self.bee_state().flower_wait = ticks;
    }

    /// True while a bee sits on a flower.
    pub(super) fn bee_pollinates(&self) -> bool {
        let st = self.mob().and_then(|m| m.x.bee.as_deref());
        st.is_some_and(|st| st.pollinating)
    }

    /// A hurt bee leaves its flower.
    pub(super) fn startle_bee(&mut self) {
        if let Some(st) = self.mob_mut().and_then(|m| m.x.bee.as_deref_mut()) {
            st.pollinating = false;
        }
    }

    /// Keeps a flying bee in the air.
    pub(super) fn float_bee(&mut self) {
        if !self.no_gravity {
            self.no_gravity = true;
            let index = entity::DATA_NO_GRAVITY.index;
            self.meta.set(index, MetaValue::Boolean(true));
        }
    }

    /// A bee comes out of its hive.
    pub fn leave_hive(&mut self, flower: Option<[i32; 3]>, honey: bool) {
        if self.mob().is_none() {
            return;
        }
        self.float_bee();
        let st = self.bee_state();
        st.flower = st.flower.or(flower);
        if honey {
            st.crops = 0;
            self.set_bee_nectar(false);
        }
    }

    /// Keeps a bee out of every hive for some ticks.
    pub fn stay_out_of_hives(&mut self, ticks: i32) {
        if self.mob().is_some() {
            self.bee_state().barred = ticks;
        }
    }

    // Water harms a bee.
    fn wear_out(&mut self, tick: u64, stung: bool, fx: &mut Vec<Effect>) {
        let wet = self.in_water;
        let st = self.bee_state();
        st.soaked = if wet { st.soaked + 1 } else { 0 };
        let drowns = st.soaked > SOAKED;
        st.since_sting += i32::from(stung);
        let since = st.since_sting;
        if drowns {
            self.hurt(&DamageSource::named("minecraft:drown"), 1.0, tick, fx);
        }
        let odds = (1200 - since).clamp(1, 1200);
        if stung && since % 5 == 0 && self.rng.next_int(odds) == 0 {
            let all = self.m().health;
            self.hurt(&DamageSource::named("minecraft:generic"), all, tick, fx);
        }
    }

    // A bee about to sting turns its sting forward.
    fn roll(&mut self, level: &impl Level, ready: bool, chosen: Option<bool>) {
        let near =
            ready && bee_target(self, level).is_some_and(|t| t.pos.distance_sqr(self.pos) < 4.0);
        self.set_bee_flag(ROLLS, chosen.unwrap_or(near));
    }

    /// True once a bee lost its sting.
    pub(crate) fn has_stung(&self) -> bool {
        let flags = self.meta.get(bee::DATA_FLAGS_ID.index);
        self.kind.name == "minecraft:bee"
            && matches!(flags, Some(MetaValue::Byte(b)) if b & STUNG != 0)
    }

    /// True while an angry bee has a target and its sting.
    pub(crate) fn may_sting(&mut self, level: &impl Level) -> bool {
        self.raging(level) && !self.has_stung() && bee_target(self, level).is_some()
    }

    /// Leaves the sting of a bee in what it hurt.
    pub fn lose_sting(&mut self, target: i32, living: bool, difficulty: u8, fx: &mut Vec<Effect>) {
        let seconds = match difficulty {
            2 => 10,
            3 => 18,
            _ => 0,
        };
        if living
            && seconds > 0
            && let Some(poison) = magnetite_data::registries::MOB_EFFECT.id("poison")
        {
            fx.push(Effect::MobEffect(EffectApply {
                target,
                spec: EffectSpec {
                    effect: poison as i32,
                    amplifier: 0,
                    duration: seconds * 20,
                    ambient: false,
                    visible: true,
                    icon: true,
                    hidden: None,
                },
                scale: 1.0,
                source: Some(self.id),
                origin: Some(self.id),
                cause: crate::entity_events::cause::ATTACK,
            }));
        }
        self.set_bee_flag(STUNG, true);
        self.stop_being_angry();
        self.play_sound("minecraft:entity.bee.sting", 1.0, 1.0, fx);
    }

    fn set_bee_flag(&mut self, bit: i8, on: bool) {
        let idx = bee::DATA_FLAGS_ID.index;
        let cur = match self.meta.get(idx) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        let v = if on { cur | bit } else { cur & !bit };
        if v != cur {
            self.meta.set(idx, MetaValue::Byte(v));
        }
    }
}

#[cfg(test)]
#[path = "bee_tests.rs"]
mod tests;
