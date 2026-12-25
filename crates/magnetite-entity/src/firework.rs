// Firework rockets.

use crate::Gone;
use crate::edge::Stop;
use crate::entity::{DamageSource, Effect, Entity, Level, NearEntity};
use crate::ext::{Ext, make};
use crate::gameevent::GameEvent;
use crate::math::{Aabb, Rng, Vec3};
use crate::physics::clip_entering;
use crate::sound::{AMBIENT, sound_packet};
use magnetite_data::entities;
use magnetite_protocol::types::{ComponentValue, ItemStack, MetaValue};
use std::convert::Infallible;

const ITEM: u8 = 8;
const ATTACHED: u8 = 9;
pub(crate) const SHOT_AT_ANGLE: u8 = 10;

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
    match crate::item_info::component(item, "fireworks") {
        Some(ComponentValue::Fireworks(f)) => f.explosions.len(),
        _ => 0,
    }
}

fn flight(item: &ItemStack) -> i32 {
    match crate::item_info::component(item, "fireworks") {
        Some(ComponentValue::Fireworks(f)) => f.flight_duration,
        _ => 0,
    }
}

/// Ticks a fresh rocket of an item flies.
pub fn flight_time(item: &ItemStack, rng: &mut Rng) -> i32 {
    10 * (1 + flight(item)) + rng.next_int(6) + rng.next_int(7)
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
    let lifetime = flight_time(&item, &mut rng);
    let vel = match shot {
        Some((dir, power)) => crate::missile::shoot_velocity(&mut rng, dir, power, 1.0),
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
        self.start_way();
        let (owner, by_player) = self
            .thing()
            .map_or((None, false), |t| (t.owner, t.owner_is_player));
        // Where it hit and whether that was an entity.
        let mut hit: Option<(Stop, bool)> = None;
        if d.attached.is_none() {
            self.check_left_owner(view);
        }
        if let Some(target) = d.attached {
            let Some(p) = view.player(target) else {
                self.remove(Gone::Despawn, fx);
                return;
            };
            // A teleport is no flight.
            let flown = p.pos - self.pos;
            self.vel = if flown.length_sqr() > 100.0 {
                Vec3::ZERO
            } else {
                flown
            };
            self.pos = p.pos;
        } else if !d.shot_at_angle {
            let h = if self.horizontal_collision { 1.0 } else { 1.15 };
            self.vel = self.vel.multiply(h, 1.0, h) + Vec3::new(0.0, 0.04, 0.0);
        }
        let (from, movement) = (self.pos, self.vel);
        let to = from + movement;
        let left = self.thing().is_some_and(|t| t.left_owner());
        let spared = owner.filter(|_| d.attached.is_some() || !left);
        let (block, struck) = self.rocket_hit(view, to, spared);
        if d.attached.is_none() {
            let (_, landed) = self.move_self(view, movement, 0.0, false);
            self.touch_events(view, landed, fx);
            self.vel = movement;
            self.needs_sync = true;
        }
        // A cancelled hit is ignored and the rocket flies on.
        let cancelled = match (block, &struck) {
            (_, Some((_, n))) => crate::projectile_hooks::hit(self, Some(n.id), || None),
            (Some(stop), None) => {
                crate::projectile_hooks::hit(self, None, || stop.block(view, from, to))
            }
            _ => false,
        };
        match (block, struck) {
            _ if cancelled => {}
            (_, Some((at, n))) => {
                self.redirect_hit(&n, fx);
                hit = Some((Stop { at, border: None }, true));
            }
            (Some(stop), None) => hit = Some((stop, false)),
            _ => {}
        }
        if d.life == 0 && !self.is_silent() {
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
        d.life = d.life.saturating_add(1);
        let has_explosion = explosions(&d.item) > 0;
        let bursts = hit.is_some_and(|h| h.1 || has_explosion);
        if bursts || d.life > d.lifetime {
            self.explode_firework(view, d, owner, by_player, fx);
        }
        match hit {
            Some((stop, true)) => {
                self.game_event_at(GameEvent::ProjectileLand, stop.at.to_array(), None, fx);
            }
            Some((stop, false)) => self.strike_block(view, &stop, movement, fx),
            None => {}
        }
    }

    // A rocket bursts on an entity it hit.
    pub(crate) fn rocket_meets(
        &mut self,
        view: &impl Level,
        d: &FireworkData,
        n: NearEntity,
        at: Vec3,
        fx: &mut Vec<Effect>,
    ) {
        let (owner, by_player) = self.owner_info();
        self.redirect_hit(&n, fx);
        self.explode_firework(view, d, owner, by_player, fx);
        self.game_event_at(GameEvent::ProjectileLand, at.to_array(), None, fx);
    }

    // What is in the way and the first entity in front of it with the place of the hit.
    fn rocket_hit(
        &self,
        view: &impl Level,
        to: Vec3,
        shooter: Option<i32>,
    ) -> (Option<Stop>, Option<(Vec3, NearEntity)>) {
        let (from, stop) = (self.pos, self.flight_stop(view, self.pos, to));
        let end = stop.map_or(to, |s| s.at);
        let mut near = Vec::new();
        let area = self.bbox().expand_towards(to - self.pos);
        view.entities_near(&area.inflate(1.0, 1.0, 1.0), &mut near);
        let margin = self.hit_margin();
        let mut struck: Option<(f64, NearEntity)> = None;
        for n in near {
            let shown = crate::fireball::hittable(n.kind) && (!n.is_player || n.attackable);
            if n.id == self.id || !n.alive || !shown || crate::fireball::skips(view, shooter, &n) {
                continue;
            }
            let b = n.bbox().inflate(margin, margin, margin);
            if let Some(t) = clip_entering(from, end, &b)
                && struck.as_ref().is_none_or(|(c, _)| t < *c)
            {
                struck = Some((t, n));
            }
        }
        let struck = struck.map(|(t, n)| (from + (end - from) * t, n));
        (stop, struck)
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
        let blast = crate::gameevent::Emission::new(
            crate::gameevent::GameEvent::Explode,
            self.pos.to_array(),
        );
        let by = owner.map(crate::gameevent::Source::by_id);
        fx.push(Effect::GameEvent(Box::new(blast.by(by))));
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
