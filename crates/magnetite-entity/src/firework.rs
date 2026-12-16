// Firework rockets.

use crate::Gone;
use crate::entity::{DamageSource, Effect, Entity, Level};
use crate::ext::{Ext, make};
use crate::math::{Aabb, Rng, Vec3};
use crate::physics::clip_box;
use crate::sound::{AMBIENT, sound_packet};
use magnetite_data::entities;
use magnetite_protocol::types::{ComponentValue, ItemStack, MetaValue};
use std::convert::Infallible;

const ITEM: u8 = 8;
const ATTACHED: u8 = 9;
const SHOT_AT_ANGLE: u8 = 10;

/// State of a rocket.
#[derive(Debug, Clone)]
pub struct FireworkData {
    /// The rocket item with its explosions.
    pub item: ItemStack,
    /// Ticks flown.
    pub life: i32,
    /// Ticks until it bursts.
    pub lifetime: i32,
    /// Entity the rocket is boosting.
    pub attached: Option<i32>,
    /// Fired from a crossbow.
    pub shot_at_angle: bool,
}

fn explosions(item: &ItemStack) -> usize {
    match crate::item_info::patched(item, "fireworks") {
        Some(ComponentValue::Fireworks(f)) => f.explosions.len(),
        _ => 0,
    }
}

fn flight(item: &ItemStack) -> i32 {
    match crate::item_info::patched(item, "fireworks") {
        Some(ComponentValue::Fireworks(f)) => f.flight_duration,
        _ => 0,
    }
}

fn triangle(rng: &mut Rng, center: f64, spread: f64) -> f64 {
    center + spread * (rng.next_double() - rng.next_double())
}

/// A rocket at a position.
#[allow(clippy::too_many_arguments)]
pub fn new_firework(
    id: i32,
    item: ItemStack,
    pos: Vec3,
    owner: Option<i32>,
    by_player: bool,
    attached: Option<i32>,
    shot: Option<(Vec3, f32)>,
    mut rng: Rng,
) -> Entity<Infallible> {
    let lifetime = 10 * (1 + flight(&item)) + rng.next_int(6) + rng.next_int(7);
    let vel = match shot {
        Some((dir, power)) => crate::thing::shot_velocity(&mut rng, dir, power, 1.0),
        None => Vec3::new(
            triangle(&mut rng, 0.0, 0.002_297),
            0.05,
            triangle(&mut rng, 0.0, 0.002_297),
        ),
    };
    let data = FireworkData {
        item: item.clone(),
        life: 0,
        lifetime,
        attached,
        shot_at_angle: shot.is_some(),
    };
    let mut e = make(
        "minecraft:firework_rocket",
        id,
        pos,
        rng,
        Ext::Firework(Box::new(data)),
    );
    e.no_gravity = true;
    e.vel = vel;
    e.sync_velocity = true;
    let h = vel.horizontal_distance_sqr().sqrt();
    e.yaw = (vel.x.atan2(vel.z) * 57.295_776_367_187_5) as f32;
    e.pitch = (vel.y.atan2(h) * 57.295_776_367_187_5) as f32;
    e.head_yaw = e.yaw;
    e.meta.init(ITEM, MetaValue::ItemStack(item));
    e.meta
        .init(ATTACHED, MetaValue::OptionalUnsignedInt(attached));
    e.meta
        .init(SHOT_AT_ANGLE, MetaValue::Boolean(shot.is_some()));
    if let Some(t) = e.thing_mut() {
        t.owner = owner;
        t.owner_is_player = by_player;
    }
    e
}

impl<P> Entity<P> {
    /// One tick of a firework rocket.
    pub(crate) fn tick_firework(
        &mut self,
        view: &impl Level,
        d: &mut FireworkData,
        fx: &mut Vec<Effect>,
    ) {
        self.base_fluids(view);
        self.old_pos = self.pos;
        let (owner, by_player) = self
            .thing()
            .map_or((None, false), |t| (t.owner, t.owner_is_player));
        let mut hit: Option<bool> = None;
        if let Some(target) = d.attached {
            if let Some(p) = view.player(target) {
                self.pos = p.pos;
            } else {
                self.remove(Gone::Despawn, fx);
                return;
            }
        } else {
            if !d.shot_at_angle {
                let h = if self.horizontal_collision { 1.0 } else { 1.15 };
                self.vel = self.vel.multiply(h, 1.0, h) + Vec3::new(0.0, 0.04, 0.0);
            }
            let movement = self.vel;
            let to = self.pos + movement;
            let block = self.clip(view, self.pos, to);
            let mut near = Vec::new();
            let area = Aabb::new(
                Vec3::new(
                    self.pos.x.min(to.x),
                    self.pos.y.min(to.y),
                    self.pos.z.min(to.z),
                ),
                Vec3::new(
                    self.pos.x.max(to.x),
                    self.pos.y.max(to.y),
                    self.pos.z.max(to.z),
                ),
            )
            .inflate(1.0, 1.0, 1.0);
            view.entities_near(&area, &mut near);
            let mut struck: Option<(f64, crate::entity::NearEntity)> = None;
            let grace = d.life < 5;
            for n in near {
                if n.id == self.id
                    || !n.alive
                    || crate::fireball::skips(view, owner.filter(|_| grace), &n)
                {
                    continue;
                }
                if !crate::fireball::hittable(n.kind) || (n.is_player && !n.attackable) {
                    continue;
                }
                let b = n.bbox().inflate(0.3, 0.3, 0.3);
                if let Some(t) = clip_box(self.pos, to, &b)
                    && struck.as_ref().is_none_or(|(c, _)| t < *c)
                {
                    struck = Some((t, n));
                }
            }
            let from = self.pos;
            self.move_self(view, movement, 0.0, false);
            self.vel = movement;
            self.needs_sync = true;
            // A cancelled hit is ignored and the rocket flies on.
            let cancelled = match (&block, &struck) {
                (_, Some((_, n))) => crate::projectile_hooks::hit(self, Some(n.id), || None),
                (Some(_), None) => crate::projectile_hooks::hit(self, None, || {
                    crate::projectile_hooks::block_hit(view, from, to)
                }),
                _ => false,
            };
            match (block, struck) {
                _ if cancelled => {}
                (_, Some((_, n))) => {
                    self.redirect_hit(&n, fx);
                    hit = Some(true);
                }
                (Some(_), None) => hit = Some(false),
                _ => {}
            }
        }
        if d.life == 0 {
            let seed = self.rng.next_long();
            if let Some(packet) = sound_packet(
                "minecraft:entity.firework_rocket.launch",
                AMBIENT,
                self.pos,
                3.0,
                1.0,
                seed,
            ) {
                fx.push(Effect::Sound {
                    pos: self.pos,
                    packet,
                });
            }
        }
        d.life += 1;
        let has_explosion = explosions(&d.item) > 0;
        if hit == Some(true) || (hit == Some(false) && has_explosion) || d.life > d.lifetime {
            self.explode_firework(view, d, owner, by_player, fx);
        }
    }

    fn explode_firework(
        &mut self,
        view: &impl Level,
        d: &FireworkData,
        owner: Option<i32>,
        by_player: bool,
        fx: &mut Vec<Effect>,
    ) {
        if crate::mob_hooks::firework(self) {
            self.remove(Gone::Explode, fx);
            return;
        }
        self.broadcast_event(17, fx);
        let n = explosions(&d.item);
        if n > 0 {
            let amount = 5.0 + n as f32 * 2.0;
            let src = DamageSource::projectile("minecraft:fireworks", owner, by_player, self.pos)
                .dealt_by(self.id);
            if let Some(target) = d.attached {
                fx.push(Effect::Hurt {
                    target,
                    src,
                    amount,
                });
            }
            let mut near = Vec::new();
            view.entities_near(
                &Aabb::new(self.pos, self.pos).inflate(5.0, 5.0, 5.0),
                &mut near,
            );
            for t in near {
                if Some(t.id) == d.attached || t.id == self.id || !t.alive {
                    continue;
                }
                let Some(info) = entities::by_id(t.kind) else {
                    continue;
                };
                if !info.is_living() {
                    continue;
                }
                let dist2 = t.pos.distance_sqr(self.pos);
                if dist2 > 25.0 {
                    continue;
                }
                let sees = (0..2).any(|step| {
                    let to = Vec3::new(
                        t.pos.x,
                        t.pos.y + info.height as f64 * 0.5 * step as f64,
                        t.pos.z,
                    );
                    self.clip(view, self.pos, to).is_none()
                });
                if sees {
                    let damage = amount * ((5.0 - dist2.sqrt()) / 5.0).sqrt() as f32;
                    fx.push(Effect::Hurt {
                        target: t.id,
                        src,
                        amount: damage,
                    });
                }
            }
        }
        self.remove(Gone::Explode, fx);
    }
}
