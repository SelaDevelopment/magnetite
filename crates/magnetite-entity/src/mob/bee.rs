// Bees, pollinating flowers and carrying nectar to a hive.

use crate::Gone;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearPlayer};
use crate::math::{Vec3, mth};
use crate::potion::{EffectApply, EffectSpec};
use magnetite_data::entity_data::bee;
use magnetite_protocol::types::MetaValue;
use std::collections::HashSet;
use std::sync::OnceLock;

const ROLLS: i8 = 2;
const STUNG: i8 = 4;
const NECTAR: i8 = 8;
/// Ticks between two tries to sting.
const REST: i32 = 20;
/// Ticks a bee waits after a plugin kept it out of a hive.
const BARRED: i32 = 400;
/// Ticks under water a bee stands.
const SOAKED: i32 = 20;

/// What a bee is doing.
#[derive(Debug, Clone, Default)]
pub struct BeeState {
    nectar: bool,
    flower: Option<[i32; 3]>,
    hive: Option<[i32; 3]>,
    timer: i32,
    work: i32,
    // Ticks since it lost its sting.
    since_sting: i32,
    // Ticks under water without a break.
    soaked: i32,
    // Ticks it stays out of every hive.
    barred: i32,
}

impl BeeState {
    /// Whether the bee carries nectar.
    pub fn nectar(&self) -> bool {
        self.nectar
    }

    /// The hive and the flower the bee remembers.
    pub fn places(&self) -> (Option<[i32; 3]>, Option<[i32; 3]>) {
        (self.hive, self.flower)
    }

    /// State of a bee loaded from a save.
    pub fn saved(nectar: bool, hive: Option<[i32; 3]>, flower: Option<[i32; 3]>) -> Self {
        Self {
            nectar,
            hive,
            flower,
            ..Self::default()
        }
    }
}

fn flowers() -> &'static HashSet<i32> {
    static S: OnceLock<HashSet<i32>> = OnceLock::new();
    S.get_or_init(|| {
        magnetite_data::network::tags()
            .get("minecraft:block")
            .and_then(|t| t.get("minecraft:flowers"))
            .map(|v| v.iter().copied().collect())
            .unwrap_or_default()
    })
}

fn is_flower(state: u32) -> bool {
    magnetite_data::blocks::block_of_state(state)
        .and_then(|b| magnetite_data::registries::BLOCK.id(b.name))
        .is_some_and(|id| flowers().contains(&(id as i32)))
}

fn is_hive(state: u32) -> bool {
    magnetite_data::blocks::block_of_state(state)
        .is_some_and(|b| matches!(b.name, "minecraft:beehive" | "minecraft:bee_nest"))
}

// Nearest block in a box around a point that passes the test.
fn nearest(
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

// The nearest bee home with space within 20 blocks from the poi index.
fn locate_hive(level: &impl Level, at: Vec3) -> Option<[i32; 3]> {
    let c = [mth::floor(at.x), mth::floor(at.y), mth::floor(at.z)];
    let Some(mut homes) = level.pois_in_range("minecraft:bee_home", c, 20) else {
        // Levels without an index look at the blocks around.
        return nearest(level, at, 12, is_hive);
    };
    homes.retain(|h| level.hive_full(*h) != Some(true));
    let d = |h: &[i32; 3]| (0..3).map(|i| i64::from(h[i] - c[i]).pow(2)).sum::<i64>();
    homes.into_iter().min_by_key(d)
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
}

impl Sting {
    /// Flies at the target and stings it once it is in reach.
    pub(crate) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level, fx: &mut Vec<Effect>) {
        let Some(t) = bee_target(e, level) else {
            return;
        };
        let eye = t.pos + Vec3::new(0.0, t.eye_height, 0.0);
        e.m().look.set_look_at(eye);
        e.m().x.fly_to = Some(t.pos + Vec3::new(0.0, t.eye_height * 0.6, 0.0));
        self.rest = (self.rest - 1).max(0);
        if self.rest == 0
            && super::goals::within_reach(e, &t)
            && super::zombie_targets::sees(e, level, &t)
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
    /// One tick of bee behaviour.
    pub(crate) fn bee_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let mut st = self.m().x.bee.take().unwrap_or_default();
        let (angry, stung) = (self.raging(level), self.has_stung());
        self.wear_out(&mut st, level.tick(), stung, fx);
        self.roll(level, angry && !stung);
        if angry {
            self.m().x.bee = Some(st);
            return;
        }
        st.timer -= 1;
        st.barred = (st.barred - 1).max(0);
        let pos = self.pos;
        if st.nectar && (stung || st.barred > 0) {
            // A bee without its sting stays out of the hive.
        } else if st.nectar {
            if st.hive.is_none() && st.timer <= 0 {
                st.timer = 100;
                st.hive = locate_hive(level, pos);
            }
            if let Some(h) = st.hive {
                let at = Vec3::new(h[0] as f64 + 0.5, h[1] as f64 + 0.5, h[2] as f64 + 0.5);
                if !is_hive(level.block(h[0], h[1], h[2])) {
                    st.hive = None;
                } else if at.distance_sqr(pos) < 4.0 {
                    if crate::mob_hooks::enter_block(self, h) {
                        st.barred = BARRED;
                    } else if let Some(tag) = crate::nbt::entity_to_nbt(self) {
                        fx.push(Effect::HiveEnter {
                            pos: h,
                            nectar: true,
                            data: Box::new(tag),
                        });
                        self.remove(Gone::EnterBlock, fx);
                    }
                } else {
                    self.m().x.fly_to = Some(at);
                }
            }
        } else {
            if st.flower.is_none() && st.timer <= 0 {
                st.timer = 60;
                st.flower = nearest(level, pos, 6, is_flower);
            }
            if let Some(f) = st.flower {
                let at = Vec3::new(f[0] as f64 + 0.5, f[1] as f64 + 0.9, f[2] as f64 + 0.5);
                if !is_flower(level.block(f[0], f[1], f[2])) {
                    st.flower = None;
                } else if at.distance_sqr(pos) < 1.0 {
                    self.vel = self.vel * 0.5;
                    st.work += 1;
                    if st.work >= 80 {
                        st.work = 0;
                        st.nectar = true;
                        st.flower = None;
                        self.set_bee_flag(NECTAR, true);
                    }
                } else {
                    self.m().x.fly_to = Some(at);
                }
            }
        }
        self.m().x.bee = Some(st);
    }

    // Water harms a bee.
    fn wear_out(&mut self, st: &mut BeeState, tick: u64, stung: bool, fx: &mut Vec<Effect>) {
        st.soaked = if self.in_water { st.soaked + 1 } else { 0 };
        if st.soaked > SOAKED {
            self.hurt(&DamageSource::named("minecraft:drown"), 1.0, tick, fx);
        }
        if !stung {
            return;
        }
        st.since_sting += 1;
        let odds = (1200 - st.since_sting).clamp(1, 1200);
        if st.since_sting % 5 == 0 && self.rng.next_int(odds) == 0 {
            let all = self.m().health;
            self.hurt(&DamageSource::named("minecraft:generic"), all, tick, fx);
        }
    }

    // A bee about to sting turns its sting forward.
    fn roll(&mut self, level: &impl Level, ready: bool) {
        let near =
            ready && bee_target(self, level).is_some_and(|t| t.pos.distance_sqr(self.pos) < 4.0);
        self.set_bee_flag(ROLLS, near);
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
