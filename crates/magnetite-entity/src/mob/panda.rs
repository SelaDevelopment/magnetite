// What only pandas do.

use super::goals::{JUMP, LOOK, MOVE, live_target, reduced};
use super::herd::HerdOp;
use super::loot_goals::{PANDA_LIES, PANDA_ROLLS};
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::math::{Vec3, mth};
use magnetite_data::blocks;
use magnetite_data::entity_data::panda;
use magnetite_protocol::types::MetaValue;

/// Flag bit of a sneezing panda.
const SNEEZES: i8 = 2;
/// Ticks a sneeze builds up.
const SNEEZE_TICKS: i32 = 20;
/// Ticks one roll takes.
const ROLL_TICKS: i32 = 32;
/// Ticks of a roll in which the panda bounces off the ground.
const BOUNCES: [i32; 3] = [7, 15, 23];
/// Upward speed of a bounce.
const BOUNCE: f64 = 0.27;
/// Ticks a lazy panda stays on its feet after it lay down.
const REST_PAUSE: u32 = 200;
/// How far a sneeze scares other pandas.
const SNEEZE_RANGE: f64 = 10.0;
const PLAYFUL: i8 = 3;
const WEAK: i8 = 5;

/// Goals of a panda that rests or plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PandaGoal {
    /// A lazy panda lies on its back.
    LieOnBack {
        /// Age from which it lies down again.
        wait: u32,
    },
    /// A cub sneezes.
    Sneeze,
    /// A cub or a playful panda rolls around.
    Roll,
}

/// What a panda is in the middle of.
#[derive(Debug, Clone, Copy, Default)]
pub struct PandaState {
    // Ticks into a roll.
    rolled: i32,
    // Speed over the ground while it rolls.
    pace: Vec3,
}

/// The goals of a panda with their priority and flags.
pub(super) const GOALS: [(i32, u8, PandaGoal); 3] = [
    (8, 0, PandaGoal::LieOnBack { wait: 0 }),
    (8, 0, PandaGoal::Sneeze),
    (12, MOVE | LOOK | JUMP, PandaGoal::Roll),
];

impl PandaGoal {
    /// The Paper VanillaGoal key name of the goal.
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            PandaGoal::LieOnBack { .. } => "panda_lie_on_back",
            PandaGoal::Sneeze => "panda_sneeze",
            PandaGoal::Roll => "panda_roll",
        }
    }

    /// The class name for the goal selector debug value.
    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            PandaGoal::LieOnBack { .. } => "PandaLieOnBackGoal",
            PandaGoal::Sneeze => "PandaSneezeGoal",
            PandaGoal::Roll => "PandaRollGoal",
        }
    }

    /// True for a goal that no other one ends.
    pub(super) fn firm(&self) -> bool {
        matches!(self, PandaGoal::Roll)
    }

    /// True when the goal may start.
    pub(crate) fn can_use<P>(&self, e: &mut Entity<P>, level: &impl Level) -> bool {
        if !e.panda_can_act() {
            return false;
        }
        match self {
            PandaGoal::LieOnBack { wait } => {
                *wait < e.age && e.panda_lazy() && e.rng.next_int(reduced(400)) == 1
            }
            PandaGoal::Sneeze => {
                let weak = e.panda_weak();
                e.is_young()
                    && (weak && e.rng.next_int(reduced(500)) == 1
                        || e.rng.next_int(reduced(6000)) == 1)
            }
            PandaGoal::Roll => {
                let playful = e.panda_gene() == PLAYFUL;
                (e.is_young() || playful)
                    && e.on_ground
                    && (e.faces_edge(level)
                        || playful && e.rng.next_int(reduced(60)) == 1
                        || e.rng.next_int(reduced(500)) == 1)
            }
        }
    }

    /// True when the goal keeps running.
    pub(crate) fn can_continue<P>(&self, e: &mut Entity<P>) -> bool {
        matches!(self, PandaGoal::LieOnBack { .. })
            && !e.in_water
            && (e.panda_lazy() || e.rng.next_int(reduced(600)) != 1)
            && e.rng.next_int(reduced(2000)) != 1
    }

    /// Starts the goal.
    pub(crate) fn start<P>(&mut self, e: &mut Entity<P>) {
        match self {
            PandaGoal::LieOnBack { wait } => {
                *wait = 0;
                e.panda_flag(PANDA_LIES, true);
            }
            PandaGoal::Sneeze => e.panda_flag(SNEEZES, true),
            PandaGoal::Roll => e.panda_flag(PANDA_ROLLS, true),
        }
    }

    /// Stops the goal.
    pub(crate) fn stop<P>(&mut self, e: &mut Entity<P>) {
        if let PandaGoal::LieOnBack { wait } = self {
            e.panda_flag(PANDA_LIES, false);
            *wait = e.age + REST_PAUSE;
        }
    }
}

impl<P> Entity<P> {
    fn panda_flag(&mut self, flag: i8, on: bool) {
        let flags = self.panda_flags() & !flag | if on { flag } else { 0 };
        self.meta
            .set(panda::DATA_ID_FLAGS.index, MetaValue::Byte(flags));
    }

    // The weak gene only counts twice.
    fn panda_weak(&self) -> bool {
        let hidden = self.meta.get(panda::HIDDEN_GENE_ID.index);
        self.panda_gene() == WEAK && matches!(hidden, Some(MetaValue::Byte(WEAK)))
    }

    // True when the block it faces has nothing to stand on.
    fn faces_edge(&self, level: &impl Level) -> bool {
        let turn = f64::from(self.yaw * mth::DEG_TO_RAD);
        let step = |v: f32| if v.abs() > 0.5 { v.signum() as i32 } else { 0 };
        let p = self.block_pos();
        let (x, z) = (step(-mth::sin(turn)), step(mth::cos(turn)));
        blocks::is_air_state(level.block(p[0] + x, p[1] - 1, p[2] + z))
    }

    /// True for a worried panda in a thunderstorm.
    pub(super) fn panda_scared(&self, level: &impl Level) -> bool {
        self.panda_worried() && level.thundering()
    }

    /// Runs what a panda does besides its goals.
    pub(super) fn panda_stir(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.panda_worried() {
            self.panda_cower(level);
        }
        self.panda_glare(level);
        self.panda_sneeze_tick(level, fx);
        self.panda_roll_tick();
    }

    // A scared panda sits until the storm is over.
    fn panda_cower(&mut self, level: &impl Level) {
        if self.panda_scared(level) && !self.in_water {
            self.panda_set_sitting(true);
            if self.panda_bites() != 0 {
                self.panda_set_bites(0);
            }
        } else if self.panda_bites() == 0 {
            self.panda_set_sitting(false);
        }
    }

    // Looks at its target while it is sad.
    fn panda_glare(&mut self, level: &impl Level) {
        let sad = panda::UNHAPPY_COUNTER.index;
        if !matches!(self.meta.get(sad), Some(MetaValue::Int(n)) if *n > 0) {
            return;
        }
        if let Some(t) = live_target(self, level) {
            let eyes = t.pos + Vec3::new(0.0, t.eye_height, 0.0);
            self.m().look.look_at_by(eyes, 90.0, 90.0);
        }
    }

    // One tick of a sneeze.
    fn panda_sneeze_tick(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if self.panda_flags() & SNEEZES == 0 {
            return;
        }
        let at = panda::SNEEZE_COUNTER.index;
        let ticks = match self.meta.get(at) {
            Some(MetaValue::Int(n)) => n + 1,
            _ => 1,
        };
        if ticks <= SNEEZE_TICKS {
            self.meta.set(at, MetaValue::Int(ticks));
            if ticks == 1 {
                self.play_sound("minecraft:entity.panda.pre_sneeze", 1.0, 1.0, fx);
            }
            return;
        }
        self.panda_flag(SNEEZES, false);
        self.meta.set(at, MetaValue::Int(0));
        self.play_sound("minecraft:entity.panda.sneeze", 1.0, 1.0, fx);
        let mut near = Vec::new();
        let area = self
            .bbox()
            .inflate(SNEEZE_RANGE, SNEEZE_RANGE, SNEEZE_RANGE);
        level.entities_near(&area, &mut near);
        for n in near {
            if n.kind == self.kind.id && n.id != self.id && n.alive && n.adult {
                fx.push(Effect::Game(GameOp::Herd(HerdOp::Startle(n.id))));
            }
        }
        self.panda_startle();
        if level.mob_drops() {
            self.drop_loot_table("gameplay/panda_sneeze", fx);
        }
    }

    /// A grown panda jumps when one sneezes close to it.
    pub fn panda_startle(&mut self) {
        let free = self.on_ground && !self.in_water && self.panda_can_act();
        if free && !self.is_young() {
            self.m().jump_requested = true;
        }
    }

    // One tick of a roll.
    fn panda_roll_tick(&mut self) {
        if self.panda_flags() & PANDA_ROLLS == 0 {
            self.m().x.panda = None;
            return;
        }
        let mut s = self
            .m()
            .x
            .panda
            .take()
            .map_or_else(PandaState::default, |s| *s);
        s.rolled += 1;
        if s.rolled > ROLL_TICKS {
            self.panda_flag(PANDA_ROLLS, false);
            return;
        }
        let v = self.vel;
        if s.rolled == 1 {
            let turn = f64::from(self.yaw * mth::DEG_TO_RAD);
            let push = if self.is_young() { 0.1 } else { 0.2 };
            let x = v.x - f64::from(mth::sin(turn)) * push;
            s.pace = Vec3::new(x, 0.0, v.z + f64::from(mth::cos(turn)) * push);
            self.vel = s.pace + Vec3::new(0.0, BOUNCE, 0.0);
        } else if BOUNCES.contains(&s.rolled) {
            let up = if self.on_ground { BOUNCE } else { v.y };
            self.vel = Vec3::new(0.0, up, 0.0);
        } else {
            self.vel = Vec3::new(s.pace.x, v.y, s.pace.z);
        }
        self.needs_sync = true;
        self.m().x.panda = Some(Box::new(s));
    }
}

#[cfg(test)]
#[path = "panda_tests.rs"]
mod tests;
