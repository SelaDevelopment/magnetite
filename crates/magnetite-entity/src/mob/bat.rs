// Bats hang from blocks and flutter around.

use super::goals::line_of_sight;
use super::kinds::Behaviour;
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::gameevent::center;
use crate::math::{Vec3, mth};
use crate::mob_hooks;
use magnetite_data::block_data::is_redstone_conductor;
use magnetite_data::blocks;
use magnetite_data::entity_data::bat;
use magnetite_protocol::types::MetaValue;

/// Flag of a bat that hangs.
const RESTING: i8 = 1;
/// How close a player gets before a bat wakes.
const WAKE_RANGE: f64 = 4.0;
/// Level event of a bat taking off.
const TAKE_OFF: i32 = 1025;

// Zero for zero and else one with the sign of the value.
fn sign(v: f64) -> f64 {
    if v == 0.0 { 0.0 } else { v.signum() }
}

impl<P> Entity<P> {
    /// True for a bat that hangs from a block.
    pub fn bat_rests(&self) -> bool {
        let flags = self.meta.get(bat::DATA_ID_FLAGS.index);
        self.kind.name == "minecraft:bat"
            && matches!(flags, Some(MetaValue::Byte(b)) if b & RESTING != 0)
    }

    pub(crate) fn set_bat_rests(&mut self, on: bool) {
        let index = bat::DATA_ID_FLAGS.index;
        let flags = match self.meta.get(index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        let flags = if on {
            flags | RESTING
        } else {
            flags & !RESTING
        };
        self.meta.set(index, MetaValue::Byte(flags));
    }

    /// Summoned bats start in flight.
    pub fn summon_awake(&mut self) {
        if self.bat_rests() {
            self.set_bat_rests(false);
        }
    }

    /// Wakes a resting bat unless a plugin keeps it asleep.
    pub(crate) fn wake_bat(&mut self) -> bool {
        let wakes = self.bat_rests() && !mob_hooks::bat_sleep(self, true);
        if wakes {
            self.set_bat_rests(false);
        }
        wakes
    }

    // True when a player the bat notices is near.
    fn bat_notices(&self, level: &impl Level) -> bool {
        level.nearest_player(self.pos, WAKE_RANGE).is_some_and(|p| {
            let range = (WAKE_RANGE * level.visibility(p.id, self.kind.id)).max(2.0);
            p.pos.distance_sqr(self.pos) <= range * range && line_of_sight(self, level, &p)
        })
    }

    /// Rest and flight of a bat.
    pub(crate) fn bat_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let at = self.block_pos();
        let roof = is_redstone_conductor(level.block(at[0], at[1] + 1, at[2]));
        if self.bat_rests() {
            if roof && self.rng.next_int(200) == 0 {
                self.head_yaw = self.rng.next_int(360) as f32;
            }
            if (!roof || self.bat_notices(level)) && self.wake_bat() && !self.is_silent() {
                fx.push(Effect::Game(GameOp::LevelEvent {
                    event: TAKE_OFF,
                    pos: at,
                    data: 0,
                }));
            }
            return;
        }
        let to = self.bat_goal(level);
        let d = Vec3::new(
            f64::from(to[0]) + 0.5 - self.pos.x,
            f64::from(to[1]) + 0.1 - self.pos.y,
            f64::from(to[2]) + 0.5 - self.pos.z,
        );
        let v = self.vel;
        let steer = Vec3::new(
            sign(d.x) * 0.5 - v.x,
            sign(d.y) * 0.699999988079071 - v.y,
            sign(d.z) * 0.5 - v.z,
        );
        self.vel = v + steer * 0.10000000149011612;
        let yaw = (self.vel.z.atan2(self.vel.x) * 57.2957763671875) as f32 - 90.0;
        self.yaw += mth::wrap_degrees(yaw - self.yaw);
        if self.rng.next_int(100) == 0 && roof && !mob_hooks::bat_sleep(self, false) {
            self.set_bat_rests(true);
        }
    }

    /// The block a bat flies to.
    pub fn bat_target(&self) -> Option<[i32; 3]> {
        match self.mob()?.x.behaviour.as_deref() {
            Some(Behaviour::Bat { target }) => *target,
            _ => None,
        }
    }

    /// Sends a bat to a block.
    pub fn set_bat_target(&mut self, to: Option<[i32; 3]>) {
        if let Some(Behaviour::Bat { target }) =
            self.mob_mut().and_then(|m| m.x.behaviour.as_deref_mut())
        {
            *target = to;
        }
    }

    // The block a bat flies to. It often picks another one.
    fn bat_goal(&mut self, level: &impl Level) -> [i32; 3] {
        let old = match self.m().x.behaviour.as_deref() {
            Some(Behaviour::Bat { target }) => *target,
            _ => None,
        };
        let floor = magnetite_data::dims::type_of(self.dim).min_y;
        let old =
            old.filter(|t| blocks::is_air_state(level.block(t[0], t[1], t[2])) && t[1] > floor);
        let keep = old.filter(|t| {
            let center = Vec3::from_array(center(*t));
            self.rng.next_int(30) != 0 && center.distance_sqr(self.pos) >= 4.0
        });
        if let Some(t) = keep {
            return t;
        }
        let mut off = |n: i32| f64::from(self.rng.next_int(n));
        let (x, y, z) = (off(7) - off(7), off(6) - 2.0, off(7) - off(7));
        let t = [
            mth::floor(self.pos.x + x),
            mth::floor(self.pos.y + y),
            mth::floor(self.pos.z + z),
        ];
        if let Some(Behaviour::Bat { target }) = self.m().x.behaviour.as_deref_mut() {
            *target = Some(t);
        }
        t
    }

    /// A resting bat stays under its block and a flying one falls slowly.
    pub(crate) fn settle_bat(&mut self) {
        if self.bat_rests() {
            self.vel = Vec3::ZERO;
            self.pos.y = self.pos.y.floor() + 1.0 - f64::from(self.size().height);
        } else {
            self.vel.y *= 0.6;
        }
    }
}
