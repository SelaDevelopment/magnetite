// Armadillo rolling up when scared.

use crate::entity::{DamageSource, Effect, Entity, Level};
use crate::gameevent::GameEvent;
use crate::loot::{LootContext, roll_loot};
use crate::math::{Rng, Vec3};
use magnetite_data::entity_data::armadillo::ARMADILLO_STATE;
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Calm and walking about.
pub const IDLE: i32 = 0;
/// Curling into the shell.
pub const ROLLING: i32 = 1;
/// Hiding in the shell.
pub const SCARED: i32 = 2;
/// Coming out of the shell.
pub const UNROLLING: i32 = 3;

/// Ticks the danger memory lives.
const DANGER_TICKS: i64 = 80;

/// Rolling state and brain memory of an armadillo.
#[derive(Debug, Clone)]
pub struct Roll {
    /// Ticks spent in the current state.
    pub in_state: i64,
    /// Ticks until the next scute falls off.
    pub scute_time: i32,
    /// Ticks the danger memory has left.
    pub danger: Option<i64>,
    sensor: i32,
    panic_activity: bool,
    ball_up_end: Option<i64>,
    next_peek: i32,
    danger_was_around: bool,
}

impl Roll {
    pub(crate) fn new(rng: &mut Rng) -> Self {
        Self {
            in_state: 0,
            scute_time: next_scute_time(rng),
            danger: None,
            sensor: rng.next_int(5),
            panic_activity: false,
            ball_up_end: None,
            next_peek: 0,
            danger_was_around: false,
        }
    }
}

// Five to ten minutes.
fn next_scute_time(rng: &mut Rng) -> i32 {
    rng.next_int(6000) + 6000
}

// Peek animation length plus five to twenty seconds.
fn next_peek(rng: &mut Rng) -> i32 {
    50 + rng.next_int(301) + 100
}

impl<P> Entity<P> {
    /// Synched armadillo state.
    pub fn armadillo_state(&self) -> i32 {
        if self.kind.name != "minecraft:armadillo" {
            return IDLE;
        }
        match self.meta.get(ARMADILLO_STATE.index) {
            Some(MetaValue::ArmadilloState(s)) => *s,
            _ => IDLE,
        }
    }

    /// True while an armadillo is not idle.
    pub fn armadillo_scared(&self) -> bool {
        self.armadillo_state() != IDLE
    }

    fn switch_roll_state(&mut self, state: i32) {
        if self.armadillo_state() == state {
            return;
        }
        self.meta
            .set(ARMADILLO_STATE.index, MetaValue::ArmadilloState(state));
        if let Some(r) = self.roll_mut() {
            r.in_state = 0;
        }
    }

    fn armadillo_panicking(&self) -> bool {
        self.mob().is_some_and(|m| m.goals.panicking())
    }

    // Vanilla canStayRolledUp.
    fn can_stay_rolled_up(&self) -> bool {
        !self.armadillo_panicking()
            && !self.in_water
            && !self.in_lava
            && self.leash.is_none()
            && self.vehicle.is_none()
            && self.passengers.is_empty()
    }

    /// Curls up.
    pub fn armadillo_roll_up(&mut self, fx: &mut Vec<Effect>) {
        if self.kind.name == "minecraft:armadillo" {
            self.roll_up(fx);
        }
    }

    /// Comes out of the shell.
    pub fn armadillo_roll_out(&mut self, fx: &mut Vec<Effect>) {
        if self.kind.name == "minecraft:armadillo" {
            self.roll_out(fx);
        }
    }

    // Stops in place and curls into the shell.
    fn roll_up(&mut self, fx: &mut Vec<Effect>) {
        if self.armadillo_scared() {
            return;
        }
        let m = self.m();
        m.nav.stop();
        m.xxa = 0.0;
        m.zza = 0.0;
        m.speed = 0.0;
        m.x.love = 0;
        self.vel = Vec3::new(0.0, self.vel.y, 0.0);
        self.game_event(GameEvent::EntityAction, fx);
        let pitch = self.voice_pitch();
        self.play_sound("minecraft:entity.armadillo.roll", 1.0, pitch, fx);
        self.switch_roll_state(ROLLING);
    }

    // Comes out of the shell at once.
    fn roll_out(&mut self, fx: &mut Vec<Effect>) {
        if !self.armadillo_scared() {
            return;
        }
        self.game_event(GameEvent::EntityAction, fx);
        let pitch = self.voice_pitch();
        self.play_sound("minecraft:entity.armadillo.unroll_finish", 1.0, pitch, fx);
        self.switch_roll_state(IDLE);
    }

    /// Damage to a rolled armadillo shrinks.
    pub(crate) fn armadillo_damage(&self, amount: f32) -> f32 {
        if self.armadillo_scared() {
            (amount - 1.0) / 2.0
        } else {
            amount
        }
    }

    /// An attacker scares it into the shell and harm from the world brings it out.
    pub(crate) fn armadillo_hurt(&mut self, src: &DamageSource, fx: &mut Vec<Effect>) {
        if self.roll_state().is_none() || self.m().x.no_ai || self.m().is_dead_or_dying() {
            return;
        }
        if src.attacker.is_some() {
            if let Some(r) = self.roll_mut() {
                r.danger = Some(DANGER_TICKS);
            }
            if self.can_stay_rolled_up() {
                self.roll_up(fx);
            }
        } else if src.is("minecraft:panic_environmental_causes") {
            self.roll_out(fx);
        }
    }

    // Undead.
    fn scary_near(&self, level: &impl Level) -> bool {
        let area = self.bbox().inflate(7.0, 2.0, 7.0);
        let mut near = Vec::new();
        level.entities_near(&area, &mut near);
        let now = level.tick();
        let attacker = self
            .mob()
            .and_then(|m| m.last_hurt_by)
            .filter(|&(_, at)| now.saturating_sub(at) <= 100)
            .map(|(id, _)| id);
        near.iter().any(|n| {
            let Some(kind) = magnetite_data::entities::by_id(n.kind) else {
                return false;
            };
            if n.id == self.id || !n.alive || !kind.is_living() || !n.bbox().intersects(&area) {
                return false;
            }
            crate::ext::in_entity_tag(n.kind, "minecraft:undead")
                || attacker == Some(n.id)
                || n.is_player && level.sprints_or_rides(n.id)
        })
    }

    /// Armadillo brain and scute timer. True while it hides.
    pub(crate) fn armadillo_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) -> bool {
        let now = level.game_time();
        let Some(r) = self.roll_mut() else {
            return false;
        };
        // Memories age first.
        r.danger = match r.danger {
            Some(t) if t <= 0 => None,
            other => other.map(|t| t - 1),
        };
        r.sensor -= 1;
        if r.sensor <= 0 {
            r.sensor = 5;
            if !self.can_stay_rolled_up() {
                if let Some(r) = self.roll_mut() {
                    r.danger = None;
                }
            } else if self.scary_near(level)
                && let Some(r) = self.roll_mut()
            {
                r.danger = Some(DANGER_TICKS);
            }
        }
        // Fleeing from fire or harm brings it out.
        let panicking = self.armadillo_panicking();
        if panicking {
            self.roll_out(fx);
        }
        let Some(r) = self.roll_mut().map(|r| r.clone()) else {
            return false;
        };
        if r.danger.is_none() {
            self.roll_out(fx);
        }
        let liquid = self.in_water || self.in_lava;
        if r.panic_activity && r.ball_up_end.is_none() && self.on_ground && !liquid {
            let end = now + 6000 + self.rng.next_int(1) as i64;
            if let Some(r) = self.roll_mut() {
                r.ball_up_end = Some(end);
            }
            self.roll_up(fx);
        }
        if let Some(end) = self.roll_state().and_then(|r| r.ball_up_end) {
            if now > end || !self.armadillo_scared() {
                if let Some(r) = self.roll_mut() {
                    r.ball_up_end = None;
                }
                if !self.can_stay_rolled_up() {
                    self.roll_out(fx);
                }
            } else {
                self.ball_up_tick(fx);
            }
        }
        let panic = self.roll_state().is_some_and(|r| r.danger.is_some()) && !panicking;
        if let Some(r) = self.roll_mut() {
            r.panic_activity = panic;
        }
        self.scute_tick(level.mob_drops(), fx);
        self.armadillo_scared()
    }

    // Vanilla ArmadilloBallUp tick.
    fn ball_up_tick(&mut self, fx: &mut Vec<Effect>) {
        let state = self.armadillo_state();
        let on_ground = self.on_ground;
        let Some(mut r) = self.roll_state().cloned() else {
            return;
        };
        if r.next_peek > 0 {
            r.next_peek -= 1;
        }
        if state == ROLLING && r.in_state > 10 {
            self.put_roll(r);
            self.switch_roll_state(SCARED);
            if on_ground {
                self.play_sound("minecraft:entity.armadillo.land", 1.0, 1.0, fx);
            }
            return;
        }
        let left = r.danger.unwrap_or(i64::MAX);
        let around = left > 75;
        if around != r.danger_was_around {
            r.next_peek = next_peek(&mut self.rng);
        }
        r.danger_was_around = around;
        if state == SCARED {
            if r.next_peek == 0 && on_ground && around {
                self.broadcast_event(64, fx);
                r.next_peek = next_peek(&mut self.rng);
            }
            self.put_roll(r);
            if left < 30 {
                self.play_sound("minecraft:entity.armadillo.unroll_start", 1.0, 1.0, fx);
                self.switch_roll_state(UNROLLING);
            }
            return;
        }
        self.put_roll(r);
        if state == UNROLLING && left > 30 {
            self.switch_roll_state(SCARED);
        }
    }

    fn put_roll(&mut self, r: Roll) {
        if let Some(mine) = self.roll_mut() {
            *mine = r;
        }
    }

    // A scute falls off every five to ten minutes when mobs drop loot.
    fn scute_tick(&mut self, drops: bool, fx: &mut Vec<Effect>) {
        if !self.is_alive() {
            return;
        }
        let baby = self.m().x.age < 0;
        let Some(r) = self.roll_mut() else {
            return;
        };
        r.scute_time = r.scute_time.saturating_sub(1);
        if r.scute_time > 0 || baby || !drops {
            return;
        }
        if self.drop_loot_table("gameplay/armadillo_shed", fx) {
            let pitch = self.voice_pitch();
            self.play_sound("minecraft:entity.armadillo.scute_drop", 1.0, pitch, fx);
            self.game_event(GameEvent::EntityPlace, fx);
        }
        let next = next_scute_time(&mut self.rng);
        if let Some(r) = self.roll_mut() {
            r.scute_time = next;
        }
    }

    // Drops a gift or interaction table at the feet.
    pub(crate) fn drop_loot_table(&mut self, table: &str, fx: &mut Vec<Effect>) -> bool {
        self.gift_from(table, self.pos, None, fx)
    }

    /// Drops the items of a table at a place.
    pub(crate) fn gift_from(
        &mut self,
        table: &str,
        at: Vec3,
        tool: Option<&ItemStack>,
        fx: &mut Vec<Effect>,
    ) -> bool {
        let this = self.loot_entity();
        let ctx = LootContext {
            this: Some(&this),
            origin: Some(self.pos.to_array()),
            tool,
            ..Default::default()
        };
        let drops = roll_loot(table, &ctx, &mut self.rng);
        let any = !drops.is_empty();
        for stack in drops {
            let it = crate::item::new_item(0, at, stack, None, 10, crate::entity::entity_rng());
            self.drop_by(it, fx);
        }
        any
    }

    /// Brushes a scute off an adult armadillo. False for babies.
    pub fn brush_off_scute(&mut self, brush: &ItemStack, fx: &mut Vec<Effect>) -> bool {
        if self.mob().is_none_or(|m| m.x.age < 0) {
            return false;
        }
        self.gift_from("brush/armadillo", self.pos, Some(brush), fx);
        self.play_sound("minecraft:entity.armadillo.brush", 1.0, 1.0, fx);
        self.game_event(GameEvent::EntityInteract, fx);
        true
    }
}
