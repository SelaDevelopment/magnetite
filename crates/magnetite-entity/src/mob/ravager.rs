// Ravager bite pause, the stun after a shield block and the roar, like vanilla Ravager.

use crate::entity::{DamageSource, Effect, Entity, GameOp, Level};
use crate::gameevent::GameEvent;
use crate::math::{Aabb, Vec3, mth};

/// Ticks a ravager stays stunned after a shield block.
pub const STUN_TICKS: i32 = 40;

/// Attack, stun and roar timers of a ravager, like the vanilla Ravager fields.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stun {
    /// Ticks left of the bite pause.
    pub attack: i32,
    /// Ticks left of the stun.
    pub stunned: i32,
    /// Ticks left of the roar, it goes off at ten.
    pub roar: i32,
}

// Push of vanilla strongKnockback, away from the ravager and stronger up close.
fn strong_knockback(from: Vec3, to: Vec3) -> Vec3 {
    let (xd, zd) = (to.x - from.x, to.z - from.z);
    let dd = (xd * xd + zd * zd).max(0.001);
    Vec3::new(xd / dd * 4.0, 0.2, zd / dd * 4.0)
}

impl<P> Entity<P> {
    /// A ravager bit, it stands still for ten ticks like vanilla doHurtTarget.
    pub(crate) fn ravager_attacked(&mut self) {
        if let Some(s) = self.stun_mut() {
            s.attack = 10;
        }
    }

    /// A shield blocked the bite, like vanilla blockedByItem. Returns the push for the defender.
    pub fn ravager_blocked(&mut self, defender: Vec3, fx: &mut Vec<Effect>) -> Option<Vec3> {
        if self.stun_state()?.roar != 0 {
            return None;
        }
        if self.rng.next_double() >= 0.5 {
            return Some(strong_knockback(self.pos, defender));
        }
        if let Some(s) = self.stun_mut() {
            s.stunned = STUN_TICKS;
        }
        self.play_sound("minecraft:entity.ravager.stunned", 1.0, 1.0, fx);
        self.broadcast_event(39, fx);
        // The defender and the ravager push each other apart, like vanilla Entity push.
        let (mut xa, mut za) = (self.pos.x - defender.x, self.pos.z - defender.z);
        let mut dd = xa.abs().max(za.abs());
        if dd < 0.009999999776482582 {
            return Some(Vec3::ZERO);
        }
        dd = dd.sqrt();
        xa /= dd;
        za /= dd;
        let pow = (1.0 / dd).min(1.0);
        xa *= pow * 0.05000000074505806;
        za *= pow * 0.05000000074505806;
        if self.passengers.is_empty() {
            self.vel = self.vel + Vec3::new(xa, 0.0, za);
            self.needs_sync = true;
            self.sync_velocity = true;
        }
        Some(Vec3::new(-xa, 0.0, -za))
    }

    // Speed, roar, bite and stun timers after the move, like the end of vanilla Ravager aiStep.
    pub(crate) fn ravager_tail(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.is_alive() {
            return;
        }
        let speed = if self.immobile() {
            0.0
        } else {
            let max = if self.m().x.target.is_some() {
                0.35
            } else {
                0.3
            };
            let base = self.m().movement_speed();
            base + 0.1 * (max - base)
        };
        self.m().set_movement_speed(speed);
        if self.horizontal_collision && level.mob_griefing() {
            self.break_leaves(level, fx);
        }
        let Some(mut s) = self.stun_state().copied() else {
            return;
        };
        if s.roar > 0 {
            s.roar -= 1;
            if s.roar == 10 {
                self.roar(level, fx);
            }
        }
        if s.attack > 0 {
            s.attack -= 1;
        }
        if s.stunned > 0 {
            s.stunned -= 1;
            // Stun particles are drawn by the client, the server only draws their randoms.
            if self.rng.next_int(6) == 0 {
                self.rng.next_double();
                self.rng.next_double();
            }
            if s.stunned == 0 {
                self.play_sound("minecraft:entity.ravager.roar", 1.0, 1.0, fx);
                s.roar = 20;
            }
        }
        if let Some(t) = self.stun_mut() {
            *t = s;
        }
    }

    // Breaks the leaves it walks into, or jumps when there are none, like vanilla Ravager aiStep.
    fn break_leaves(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let b = self.bbox().inflate(0.2, 0.2, 0.2);
        let mut broke = false;
        for x in mth::floor(b.min.x)..=mth::floor(b.max.x) {
            for y in mth::floor(b.min.y)..=mth::floor(b.max.y) {
                for z in mth::floor(b.min.z)..=mth::floor(b.max.z) {
                    let state = level.block(x, y, z);
                    if super::nav::is_leaves(state) {
                        fx.push(Effect::Game(GameOp::DestroyBlock {
                            pos: [x, y, z],
                            from: state,
                            by: Some(self.id),
                        }));
                        broke = true;
                    }
                }
            }
        }
        if !broke && self.on_ground {
            self.jump_from_ground(level);
        }
    }

    // Hurts and throws back living things around it, like vanilla Ravager roar.
    fn roar(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.is_alive() {
            return;
        }
        let griefing = level.mob_griefing();
        let area = self.bbox().inflate(4.0, 4.0, 4.0);
        let mut near = Vec::new();
        level.entities_near(&area, &mut near);
        for n in near {
            let Some(kind) = magnetite_data::entities::by_id(n.kind) else {
                continue;
            };
            let skip = !n.alive
                || !kind.is_living()
                || kind.name == "minecraft:ravager"
                || !griefing && kind.name == "minecraft:armor_stand";
            if skip || !Aabb::of_entity(n.pos, kind.width, kind.height).intersects(&area) {
                continue;
            }
            if !crate::ext::in_entity_tag(n.kind, "minecraft:illager") {
                fx.push(Effect::Hurt {
                    target: n.id,
                    src: DamageSource::mob_attack(self.id, self.pos),
                    amount: 6.0,
                });
            }
            // Players are thrown by their own client when it sees the roar.
            if !n.is_player {
                fx.push(Effect::Push {
                    target: n.id,
                    vel: strong_knockback(self.pos, n.pos),
                });
            }
        }
        self.game_event(GameEvent::EntityAction, fx);
        self.broadcast_event(69, fx);
    }
}
