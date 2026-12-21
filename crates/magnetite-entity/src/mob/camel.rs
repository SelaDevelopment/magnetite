// Camels and camel husks sit, stand up and dash.

use crate::body_hooks::sit;
use crate::entity::{Effect, Entity, Level};
use crate::math::mth;
use magnetite_data::entity_data::{camel, entity};
use magnetite_protocol::types::MetaValue;

/// Ticks of the sitting down animation.
const SIT_TICKS: i64 = 40;
/// Ticks of the standing up animation.
const STAND_TICKS: i64 = 52;
/// Least time in a pose before a camel changes it on its own.
const MIN_POSE_TICKS: i64 = 20 * 20;
/// Degrees a sitting camel turns its head.
const HEAD_TURN: f32 = 30.0;
/// Pose ids.
const STANDING: i32 = 0;
const SITTING: i32 = 10;

/// Sitting and dashing state of a camel.
#[derive(Debug, Clone, Default)]
pub struct CamelState {
    /// The first tick ran.
    pub started: bool,
    /// The dash flag clients animate.
    pub dashing: bool,
    /// Game time the dash flag went up.
    dash_since: i64,
    /// Sounds and vibrations of a pose it changed outside of its own tick.
    rises: bool,
    /// Game time of its last tick.
    now: i64,
}

impl<P> Entity<P> {
    /// True for camels and camel husks.
    pub fn is_camel(&self) -> bool {
        matches!(self.kind.name, "minecraft:camel" | "minecraft:camel_husk")
    }

    fn camel_sound(&mut self, what: &str, fx: &mut Vec<Effect>) {
        let name = format!("{}.{what}", self.kind.name.replacen(':', ":entity.", 1));
        let pitch = self.voice_pitch();
        self.play_sound(&name, 1.0, pitch, fx);
    }

    fn camel(&mut self) -> &mut CamelState {
        self.m().x.camel.get_or_insert_with(Box::default)
    }

    fn pose_tick(&self) -> i64 {
        match self.meta.get(camel::LAST_POSE_CHANGE_TICK.index) {
            Some(MetaValue::Long(t)) => *t,
            _ => 0,
        }
    }

    fn set_pose_tick(&mut self, t: i64) {
        self.meta
            .set(camel::LAST_POSE_CHANGE_TICK.index, MetaValue::Long(t));
    }

    /// True while the camel sits or sits down.
    pub fn camel_sitting(&self) -> bool {
        self.pose_tick() < 0
    }

    fn pose_time(&self, now: i64) -> i64 {
        now - self.pose_tick().abs()
    }

    fn in_pose_transition(&self, now: i64) -> bool {
        let limit = if self.camel_sitting() {
            SIT_TICKS
        } else {
            STAND_TICKS
        };
        self.pose_time(now) < limit
    }

    /// True while the camel refuses to move.
    pub fn camel_refuses_to_move(&self, now: i64) -> bool {
        self.camel_sitting() || self.in_pose_transition(now)
    }

    /// True when the camel wears a saddle.
    pub fn camel_saddled(&self) -> bool {
        !self.equipment(super::equip::SADDLE).is_empty()
    }

    /// True when a player in the saddle steers the camel.
    pub fn camel_driven(&self) -> bool {
        self.is_camel() && self.player_rider && self.camel_saddled()
    }

    fn set_dashing(&mut self, on: bool) {
        self.camel().dashing = on;
        self.meta.set(camel::DASH.index, MetaValue::Boolean(on));
    }

    fn sit_down(&mut self, now: i64, fx: &mut Vec<Effect>) {
        if !self.camel_sitting() && !sit(self, true) {
            self.camel_sound("sit", fx);
            self.take_pose(SITTING);
            self.game_event(crate::gameevent::GameEvent::EntityAction, fx);
            self.set_pose_tick(-now);
        }
    }

    fn stand_up(&mut self, now: i64, fx: &mut Vec<Effect>) {
        if self.camel_sitting() && !sit(self, false) {
            self.camel_sound("stand", fx);
            self.take_pose(STANDING);
            self.game_event(crate::gameevent::GameEvent::EntityAction, fx);
            self.set_pose_tick(now);
        }
    }

    fn stand_up_instantly(&mut self, now: i64, fx: &mut Vec<Effect>) {
        if self.camel_sitting() && sit(self, false) {
            return;
        }
        self.take_pose(STANDING);
        self.game_event(crate::gameevent::GameEvent::EntityAction, fx);
        self.set_pose_tick((now - STAND_TICKS - 1).max(0));
    }

    /// The rider started a jump.
    pub fn camel_start_jump(&mut self, data: i32, now: i64, fx: &mut Vec<Effect>) -> bool {
        if !self.camel_saddled() || self.camel_refuses_to_move(now) || data <= 0 {
            return false;
        }
        self.camel_sound("dash", fx);
        self.game_event(crate::gameevent::GameEvent::EntityAction, fx);
        self.set_dashing(true);
        self.camel().dash_since = now;
        true
    }

    /// The rider pressed forward.
    pub fn camel_forward(&mut self, now: i64, fx: &mut Vec<Effect>) {
        if self.camel_sitting() && !self.in_pose_transition(now) {
            self.stand_up(now, fx);
        }
    }

    // Room for the other pose above the camel.
    fn can_change_pose(&self, level: &impl Level) -> bool {
        let other = if self.camel_sitting() {
            STANDING
        } else {
            SITTING
        };
        let b = self.size_in(other).at(self.pos).deflate(1.0e-7);
        self.no_collision(level, &b)
    }

    /// One tick of camel behaviour.
    pub(crate) fn tick_camel(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let now = level.game_time();
        if !std::mem::replace(&mut self.camel().started, true) {
            if self.meta.get(camel::LAST_POSE_CHANGE_TICK.index).is_none() {
                // A new camel stands fully.
                self.set_pose_tick((now - STAND_TICKS - 1).max(0));
            } else if self.camel_sitting() {
                // A loaded camel that sat keeps sitting.
                self.meta
                    .set(entity::DATA_POSE.index, MetaValue::Pose(SITTING));
            }
        }
        let dashing = self
            .mob()
            .and_then(|m| m.x.camel.as_ref())
            .is_some_and(|c| c.dashing && c.dash_since < now);
        // The server never runs the rider jump.
        if dashing && (self.on_ground || self.in_water || self.in_lava || self.vehicle.is_some()) {
            self.set_dashing(false);
        }
        if self.camel_sitting() && self.in_water {
            self.stand_up_instantly(now, fx);
        }
        self.camel().now = now;
        if std::mem::take(&mut self.camel().rises) {
            self.stand_up(now, fx);
        }
        // Its head stays in front while it sits.
        if self.camel_refuses_to_move(now) {
            let off = mth::wrap_degrees(self.head_yaw - self.body_yaw);
            self.head_yaw = self.body_yaw + off.clamp(-HEAD_TURN, HEAD_TURN);
        }
    }

    /// True when a camel may sit down or stand up on its own.
    pub(super) fn camel_may_change(&self, level: &impl Level) -> bool {
        let driven = !self.passengers.is_empty() && (!self.player_rider || self.camel_saddled());
        self.is_camel()
            && !self.in_water
            && self.pose_time(level.game_time()) >= MIN_POSE_TICKS
            && self.leash.is_none()
            && self.on_ground
            && !driven
            && self.can_change_pose(level)
    }

    /// A camel sits down or stands up.
    pub(super) fn change_camel_pose(&mut self, now: i64, fx: &mut Vec<Effect>) {
        if self.camel_sitting() {
            self.stand_up(now, fx);
        } else {
            self.sit_down(now, fx);
        }
    }

    /// A camel with somewhere to go stands up.
    pub(super) fn camel_gets_up(&mut self, level: &impl Level) {
        let settled = !self.in_pose_transition(level.game_time());
        if self.camel_sitting() && settled && self.can_change_pose(level) {
            self.camel().rises = true;
        }
    }

    /// A camel jumps to its feet when something hurts it.
    pub(super) fn startle_camel(&mut self, fx: &mut Vec<Effect>) {
        if self.is_camel() {
            let now = self.camel().now;
            self.stand_up_instantly(now, fx);
        }
    }

    /// A lead pulls a sitting camel to its feet.
    pub(crate) fn pull_up_camel(&mut self) {
        let now = self.camel().now;
        if self.camel_sitting() && !self.in_pose_transition(now) {
            self.camel().rises = true;
        }
    }
}
