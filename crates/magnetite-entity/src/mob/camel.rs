// Camels and camel husks sit, stand up and dash, like vanilla Camel and CamelAi.

use crate::entity::{Effect, Entity, Level};
use crate::math::Aabb;
use magnetite_data::entity_data::{camel, entity};
use magnetite_protocol::types::MetaValue;

/// Ticks of the sitting down animation.
const SIT_TICKS: i64 = 40;
/// Ticks of the standing up animation.
const STAND_TICKS: i64 = 52;
/// Least time in a pose before a camel changes it on its own, twenty seconds.
const MIN_POSE_TICKS: i64 = 20 * 20;
/// Ticks one idle behaviour of the camel brain runs before another is picked.
const IDLE_BEHAVIOUR: i32 = 60;
/// Pose ids like vanilla Pose.
const STANDING: i32 = 0;
const SITTING: i32 = 10;
/// Height of an adult camel when sitting.
const SITTING_HEIGHT: f32 = 2.375 - 1.43;

/// Sitting and dashing state of a camel, the pose time lives in its synched data.
#[derive(Debug, Clone, Default)]
pub struct CamelState {
    /// The first tick ran, which settles a new camel standing.
    pub started: bool,
    /// The dash flag clients animate.
    pub dashing: bool,
    /// Game time the dash flag went up.
    dash_since: i64,
    /// Ticks left of the idle behaviour the brain picked.
    idle: i32,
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

    /// True while the camel refuses to move, sitting or changing its pose.
    pub fn camel_refuses_to_move(&self, now: i64) -> bool {
        self.camel_sitting() || self.in_pose_transition(now)
    }

    /// True when the camel wears a saddle.
    pub fn camel_saddled(&self) -> bool {
        !self.equipment(super::equip::SADDLE).is_empty()
    }

    /// True when a player in the saddle steers the camel, its client moves it.
    pub fn camel_driven(&self) -> bool {
        self.is_camel() && self.player_rider && self.camel_saddled()
    }

    fn set_dashing(&mut self, on: bool) {
        self.camel().dashing = on;
        self.meta.set(camel::DASH.index, MetaValue::Boolean(on));
    }

    fn sit_down(&mut self, now: i64, fx: &mut Vec<Effect>) {
        if !self.camel_sitting() {
            self.camel_sound("sit", fx);
            self.meta
                .set(entity::DATA_POSE.index, MetaValue::Pose(SITTING));
            self.game_event(crate::gameevent::GameEvent::EntityAction, fx);
            self.set_pose_tick(-now);
        }
    }

    fn stand_up(&mut self, now: i64, fx: &mut Vec<Effect>) {
        if self.camel_sitting() {
            self.camel_sound("stand", fx);
            self.meta
                .set(entity::DATA_POSE.index, MetaValue::Pose(STANDING));
            self.game_event(crate::gameevent::GameEvent::EntityAction, fx);
            self.set_pose_tick(now);
        }
    }

    fn stand_up_instantly(&mut self, now: i64, fx: &mut Vec<Effect>) {
        self.meta
            .set(entity::DATA_POSE.index, MetaValue::Pose(STANDING));
        self.game_event(crate::gameevent::GameEvent::EntityAction, fx);
        self.set_pose_tick((now - STAND_TICKS - 1).max(0));
    }

    /// The rider started a jump, which a camel turns into a dash, like vanilla handleStartJump.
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

    /// The rider pressed forward, which stands a sitting camel up, like vanilla tickRidden.
    pub fn camel_forward(&mut self, now: i64, fx: &mut Vec<Effect>) {
        if self.camel_sitting() && !self.in_pose_transition(now) {
            self.stand_up(now, fx);
        }
    }

    // Room for the other pose above the camel, like wouldNotSuffocateAtTargetPose.
    fn can_change_pose(&self, level: &impl Level) -> bool {
        let height = if self.camel_sitting() {
            self.kind.height
        } else {
            SITTING_HEIGHT
        };
        let b = Aabb::of_entity(self.pos, self.kind.width, height).deflate(1.0e-7);
        self.no_collision(level, &b)
    }

    /// One tick of camel behaviour, the dash flag, water and random sitting.
    pub(crate) fn tick_camel(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let now = level.game_time();
        if !std::mem::replace(&mut self.camel().started, true) {
            if self.meta.get(camel::LAST_POSE_CHANGE_TICK.index).is_none() {
                // A new camel stands fully, like vanilla finalizeSpawn.
                self.set_pose_tick((now - STAND_TICKS - 1).max(0));
            } else if self.camel_sitting() {
                // A loaded camel that sat keeps sitting, like vanilla readAdditionalSaveData.
                self.meta
                    .set(entity::DATA_POSE.index, MetaValue::Pose(SITTING));
            }
        }
        let dashing = self
            .mob()
            .and_then(|m| m.x.camel.as_ref())
            .is_some_and(|c| c.dashing && c.dash_since < now);
        // The server never runs the rider jump, so the dash flag lives one tick like vanilla.
        if dashing && (self.on_ground || self.in_water || self.in_lava || self.vehicle.is_some()) {
            self.set_dashing(false);
        }
        if self.camel_sitting() && self.in_water {
            self.stand_up_instantly(now, fx);
        }
        let refuse = self.camel_refuses_to_move(now);
        self.m().x.sitting = refuse;
        let controlled =
            !self.passengers.is_empty() && (!self.player_rider || self.camel_saddled());
        let idle = {
            let c = self.camel();
            c.idle -= 1;
            c.idle
        };
        if idle > 0 || !self.m().nav.is_done() {
            return;
        }
        self.camel().idle = IDLE_BEHAVIOUR;
        // The idle brain picks one of four behaviours, one of them toggles sitting.
        if self.rng.next_int(4) != 2 {
            return;
        }
        let ready = !self.in_water
            && self.pose_time(now) >= MIN_POSE_TICKS
            && self.leash.is_none()
            && self.on_ground
            && !controlled
            && self.can_change_pose(level);
        if !ready {
            return;
        }
        if self.camel_sitting() {
            self.stand_up(now, fx);
        } else if self.m().hurt_time == 0 {
            self.sit_down(now, fx);
        }
    }
}
