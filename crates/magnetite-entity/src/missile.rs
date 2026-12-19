// Wind charges, llama spit, shulker bullets, evoker fangs and cushions.

use crate::Gone;
use crate::body_hooks::{BreakCause, breaks};
use crate::drop_rules::{entity_drops, mob_griefing};
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearEntity};
use crate::entity_events::Who;
use crate::ext::{Ext, in_entity_tag, make};
use crate::gameevent::GameEvent;
use crate::item_info::DYES;
use crate::math::{Aabb, Axis, Rng, Vec3, mth};
use crate::physics::{BlockView, Shaper, clip_box, collect_boxes_for};
use crate::sound::sound_packet;
use magnetite_data::blocks;
use magnetite_data::entities;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{EntityEvent, LevelParticles};
use magnetite_protocol::types::{Particle, ParticleOptions};
use std::convert::Infallible;
use std::sync::Arc;

/// Sound source of hostile mobs.
const HOSTILE: i32 = 5;
/// Speed a shulker bullet steers with.
const BULLET_SPEED: f64 = 0.15;
/// Damage of a fang bite.
const FANG_DAMAGE: f32 = 6.0;
/// Ticks the drop of a struck cushion stays safe.
const LIGHTNING_SHIELD: i32 = 20;

/// Kind specific state of the entities in this module.
#[derive(Debug, Clone)]
pub enum Missile {
    /// Wind charge of a player, a dispenser or a breeze.
    Wind(WindData),
    /// Llama spit.
    Spit(ShotData),
    /// Shulker bullet homing on its target.
    Bullet(Box<BulletData>),
    /// Evoker fangs that bite after a warmup.
    Fangs(FangsData),
    /// Cushion resting on a block.
    Cushion(u8),
}

/// Flight state every projectile here shares.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ShotData {
    /// Left the collision range of its owner.
    pub left_owner: bool,
}

/// State of a wind charge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindData {
    /// Fired by a breeze.
    pub breeze: bool,
    /// Ticks before a player can knock it back.
    pub no_deflect: i32,
    /// Acceleration along the flight.
    pub accel: f64,
    /// Shared flight state.
    pub shot: ShotData,
}

/// State of a shulker bullet.
#[derive(Debug, Clone, PartialEq)]
pub struct BulletData {
    /// Entity it homes on.
    pub target: Option<i32>,
    /// Uuid of the target.
    pub target_uuid: Option<uuid::Uuid>,
    /// Current move direction as a vanilla direction id.
    pub dir: Option<u8>,
    /// Ticks until it picks the next direction.
    pub steps: i32,
    /// Wanted velocity.
    pub target_delta: Vec3,
    /// Shared flight state.
    pub shot: ShotData,
}

/// State of evoker fangs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FangsData {
    /// Ticks before the bite starts.
    pub warmup: i32,
    /// Ticks left after the bite started.
    pub life: i32,
    /// The bite animation event went out.
    pub sent_spike: bool,
}

impl Missile {
    /// Gravity of the entity kind.
    pub fn gravity(&self) -> f64 {
        match self {
            Missile::Spit(_) => 0.06,
            Missile::Bullet(_) => 0.04,
            Missile::Wind(_) | Missile::Fangs(_) | Missile::Cushion(_) => 0.0,
        }
    }

    /// True for the kinds that are projectiles and save the shot flag.
    pub fn is_projectile(&self) -> bool {
        !matches!(self, Missile::Fangs(_) | Missile::Cushion(_))
    }
}

/// Velocity of a vanilla shoot.
pub(crate) fn shoot_velocity(rng: &mut Rng, dir: Vec3, power: f32, uncertainty: f32) -> Vec3 {
    let d = dir.normalize();
    let spread = 0.0172275 * uncertainty as f64;
    Vec3::new(
        d.x + rng.triangle(0.0, spread),
        d.y + rng.triangle(0.0, spread),
        d.z + rng.triangle(0.0, spread),
    ) * power as f64
}

fn face_rotation(e: &mut Entity<Infallible>, v: Vec3) {
    let h = v.horizontal_distance_sqr().sqrt();
    e.yaw = (v.x.atan2(v.z) * 57.2957763671875) as f32;
    e.pitch = (v.y.atan2(h) * 57.2957763671875) as f32;
    e.head_yaw = e.yaw;
}

fn with_owner(
    mut e: Entity<Infallible>,
    owner: Option<i32>,
    by_player: bool,
) -> Entity<Infallible> {
    if let Some(t) = e.thing_mut() {
        t.owner = owner;
        t.owner_is_player = by_player;
    }
    e
}

/// Wind charge of a player or breeze with a velocity already set.
pub fn new_wind_charge(
    id: i32,
    pos: Vec3,
    vel: Vec3,
    owner: Option<i32>,
    by_player: bool,
    breeze: bool,
    rng: Rng,
) -> Entity<Infallible> {
    let name = if breeze {
        "minecraft:breeze_wind_charge"
    } else {
        "minecraft:wind_charge"
    };
    let data = WindData {
        breeze,
        no_deflect: 5,
        accel: 0.0,
        shot: ShotData::default(),
    };
    let mut e = make(
        name,
        id,
        pos,
        rng,
        Ext::Missile(Box::new(Missile::Wind(data))),
    );
    e.no_gravity = true;
    e.vel = vel;
    face_rotation(&mut e, vel);
    e.sync_velocity = true;
    with_owner(e, owner, by_player)
}

/// Wind charge a player throws along the view.
pub fn throw_wind_charge(
    id: i32,
    feet: Vec3,
    eye_y: f64,
    yaw: f32,
    pitch: f32,
    owner: i32,
    mut rng: Rng,
) -> Entity<Infallible> {
    let dir = mth::throw_vector(yaw, pitch, 0.0);
    let vel = shoot_velocity(&mut rng, dir, 1.5, 1.0);
    let pos = Vec3::new(feet.x, eye_y, feet.z);
    new_wind_charge(id, pos, vel, Some(owner), true, false, rng)
}

/// Llama spit at the mouth of a llama.
pub fn new_llama_spit(
    id: i32,
    llama: &Entity<impl Sized>,
    target: Vec3,
    target_height: f64,
    mut rng: Rng,
) -> Entity<Infallible> {
    let w = (llama.size().width + 1.0) as f64 * 0.5;
    let r = (llama.body_yaw * mth::DEG_TO_RAD) as f64;
    let pos = Vec3::new(
        llama.pos.x - w * mth::sin(r) as f64,
        llama.pos.y + llama.eye_height() - 0.10000000149011612,
        llama.pos.z + w * mth::cos(r) as f64,
    );
    let dx = target.x - llama.pos.x;
    let dy = target.y + target_height / 3.0 - pos.y;
    let dz = target.z - llama.pos.z;
    let lift = (dx * dx + dz * dz).sqrt() * 0.2f32 as f64;
    let vel = shoot_velocity(&mut rng, Vec3::new(dx, dy + lift, dz), 1.5, 10.0);
    let mut e = make(
        "minecraft:llama_spit",
        id,
        pos,
        rng,
        Ext::Missile(Box::new(Missile::Spit(ShotData::default()))),
    );
    e.no_gravity = false;
    e.vel = vel;
    face_rotation(&mut e, vel);
    e.sync_velocity = true;
    with_owner(e, Some(llama.id), false)
}

/// Shulker bullet leaving the center of its owner toward a target.
pub fn new_shulker_bullet(
    id: i32,
    owner: i32,
    center: Vec3,
    target: (i32, Vec3, f64),
    avoid: Option<Axis>,
    level: &impl BlockView,
    rng: Rng,
) -> Entity<Infallible> {
    let data = BulletData {
        target: Some(target.0),
        target_uuid: None,
        dir: Some(1),
        steps: 0,
        target_delta: Vec3::ZERO,
        shot: ShotData::default(),
    };
    let mut e = make(
        "minecraft:shulker_bullet",
        id,
        center,
        rng,
        Ext::Missile(Box::new(Missile::Bullet(Box::new(data)))),
    );
    e.no_gravity = false;
    let mut b = match e.missile_mut() {
        Some(Missile::Bullet(b)) => (**b).clone(),
        _ => unreachable!("bullet state"),
    };
    e.next_bullet_dir(&mut b, avoid, Some((target.1, target.2)), level);
    if let Some(Missile::Bullet(slot)) = e.missile_mut() {
        **slot = b;
    }
    with_owner(e, Some(owner), false)
}

/// Evoker fangs at a point with a warmup.
pub fn new_fangs(
    id: i32,
    pos: Vec3,
    yaw_radians: f32,
    warmup: i32,
    owner: i32,
    rng: Rng,
) -> Entity<Infallible> {
    let data = FangsData {
        warmup,
        life: 22,
        sent_spike: false,
    };
    let mut e = make(
        "minecraft:evoker_fangs",
        id,
        pos,
        rng,
        Ext::Missile(Box::new(Missile::Fangs(data))),
    );
    e.no_gravity = true;
    e.yaw = yaw_radians * 57.295776;
    e.head_yaw = e.yaw;
    with_owner(e, Some(owner), false)
}

/// Outcome of a projectile hit test along its movement.
enum Hit {
    Block {
        at: Vec3,
        normal: Vec3,
        cell: [i32; 3],
    },
    Entity {
        at: Vec3,
        who: NearEntity,
    },
}

/// First block box a segment enters.
pub(crate) fn clip_face(
    view: &impl BlockView,
    from: Vec3,
    to: Vec3,
    s: &Shaper,
) -> Option<(f64, Vec3, [i32; 3])> {
    let area = Aabb::new(
        Vec3::new(from.x.min(to.x), from.y.min(to.y), from.z.min(to.z)),
        Vec3::new(from.x.max(to.x), from.y.max(to.y), from.z.max(to.z)),
    )
    .inflate(1.0e-3, 1.0e-3, 1.0e-3);
    let d = to - from;
    let mut best: Option<(f64, Vec3, [i32; 3])> = None;
    for b in collect_boxes_for(view, &area, s) {
        let Some(t) = clip_box(from, to, &b) else {
            continue;
        };
        if best.is_some_and(|(bt, _, _)| bt <= t) {
            continue;
        }
        let mut normal = Vec3::ZERO;
        let mut enter = f64::MIN;
        for a in [Axis::X, Axis::Y, Axis::Z] {
            let dv = d.axis(a);
            if dv.abs() < 1.0e-12 {
                continue;
            }
            let near = if dv > 0.0 { b.min(a) } else { b.max(a) };
            let ta = (near - from.axis(a)) / dv;
            if ta > enter {
                enter = ta;
                normal = Vec3::ZERO.with_axis(a, if dv > 0.0 { -1.0 } else { 1.0 });
            }
        }
        let hit = from + d * t;
        let inside = hit - normal * 1.0e-4;
        let cell = [
            mth::floor(inside.x),
            mth::floor(inside.y),
            mth::floor(inside.z),
        ];
        best = Some((t, normal, cell));
    }
    best
}

/// Shows particles at a point.
pub(crate) fn particles(
    name: &str,
    at: Vec3,
    count: i32,
    spread: f32,
    speed: f32,
    fx: &mut Vec<Effect>,
) {
    spread_particles(name, at, count, [spread; 3], speed, fx);
}

/// Shows one particle that may rise.
pub(crate) fn rising_particles(name: &str, at: Vec3, rise: f32, speed: f32, fx: &mut Vec<Effect>) {
    spread_particles(name, at, 1, [0.0, rise, 0.0], speed, fx);
}

fn spread_particles(
    name: &str,
    at: Vec3,
    count: i32,
    spread: [f32; 3],
    speed: f32,
    fx: &mut Vec<Effect>,
) {
    let packet = LevelParticles {
        particle: Particle::named(name, ParticleOptions::None),
        override_limiter: false,
        always_show: false,
        x: at.x,
        y: at.y,
        z: at.z,
        x_dist: spread[0],
        y_dist: spread[1],
        z_dist: spread[2],
        x_max_speed: speed,
        y_max_speed: speed,
        z_max_speed: speed,
        count,
        randomization: 0,
    };
    fx.push(Effect::Sound {
        pos: at,
        packet: Arc::new(packet.to_bytes()),
    });
}

// Box of a projectile.
fn shot_box<P>(e: &Entity<P>, at: Vec3) -> Aabb {
    let b = Aabb::of_entity(at, e.kind.width, e.kind.height);
    if matches!(
        e.kind.name,
        "minecraft:wind_charge" | "minecraft:breeze_wind_charge"
    ) {
        b.move_by(Vec3::new(0.0, -0.15000000596046448, 0.0))
    } else {
        b
    }
}

impl<P> Entity<P> {
    /// State of this module.
    pub fn missile(&self) -> Option<&Missile> {
        match self.ext()? {
            Ext::Missile(m) => Some(m),
            _ => None,
        }
    }

    /// Mutable state of this module.
    pub fn missile_mut(&mut self) -> Option<&mut Missile> {
        match self.ext_mut()? {
            Ext::Missile(m) => Some(m),
            _ => None,
        }
    }

    fn missile_sound(
        &mut self,
        name: &str,
        source: i32,
        volume: f32,
        pitch: f32,
        fx: &mut Vec<Effect>,
    ) {
        let seed = self.rng.next_long();
        if let Some(packet) = sound_packet(name, source, self.pos, volume, pitch, seed) {
            fx.push(Effect::Sound {
                pos: self.pos,
                packet,
            });
        }
    }

    pub(crate) fn owner_info(&self) -> (Option<i32>, bool) {
        self.thing()
            .map_or((None, false), |t| (t.owner, t.owner_is_player))
    }

    // Owner box check.
    fn check_left_owner(&self, level: &impl Level, shot: &mut ShotData) {
        if shot.left_owner {
            return;
        }
        let (owner, _) = self.owner_info();
        let Some(o) = owner else {
            shot.left_owner = true;
            return;
        };
        let near = level.player(o).or_else(|| level.living(o));
        let Some(p) = near else {
            shot.left_owner = true;
            return;
        };
        let kind = level.kind_of(o).and_then(entities::by_id);
        let (w, h) = kind.map_or((0.6, 1.8), |k| (k.width, k.height));
        let mine = shot_box(self, self.pos)
            .expand_towards(self.vel)
            .inflate(1.0, 1.0, 1.0);
        shot.left_owner = !mine.intersects(&Aabb::of_entity(p.pos, w, h));
    }

    // Hit along this tick's movement.
    fn missile_hit(
        &self,
        level: &impl Level,
        shot: &ShotData,
        skip: impl Fn(&NearEntity) -> bool,
    ) -> Option<Hit> {
        let from = self.pos;
        if let Some(who) = self.thing().and_then(|t| t.api.forced_hit) {
            return Some(Hit::Entity { at: from, who });
        }
        let mut to = from + self.vel;
        let mut block = clip_face(level, from, to, &self.shaper());
        if let Some((t, _, _)) = block {
            to = from + self.vel * t;
        }
        let border = crate::edge::border_stop(level, from, to);
        if let Some(stop) = border {
            (block, to) = (None, stop.at);
        }
        let margin = self.hit_margin();
        let area = shot_box(self, from)
            .expand_towards(self.vel)
            .inflate(1.0, 1.0, 1.0);
        let mut near = Vec::new();
        level.entities_near(&area, &mut near);
        level.parts_near(&area, &mut near);
        let (owner, _) = self.owner_info();
        let mut best: Option<(f64, NearEntity)> = None;
        for n in near {
            if n.id == self.id || !n.alive || !crate::fireball::hittable(n.kind) || skip(&n) {
                continue;
            }
            if n.is_player && !n.attackable {
                continue;
            }
            if crate::fireball::skips(level, owner.filter(|_| !shot.left_owner), &n)
                || crate::fireball::flies_through(level, self.kind.name, &n)
            {
                continue;
            }
            let b = n.bbox().inflate(margin, margin, margin);
            if let Some(t) = crate::physics::clip_entering(from, to, &b) {
                let d = (to - from) * t;
                let dist = d.length_sqr();
                if best.is_none_or(|(bd, _)| dist < bd) {
                    best = Some((dist, n));
                }
            }
        }
        if let Some((dist, who)) = best {
            let dir = (to - from).normalize();
            return Some(Hit::Entity {
                at: from + dir * dist.sqrt(),
                who,
            });
        }
        if let Some(stop) = border
            && let Some((cell, normal)) = stop.border
        {
            let at = stop.at;
            return Some(Hit::Block { at, normal, cell });
        }
        block.map(|(t, normal, cell)| Hit::Block {
            at: from + self.vel * t,
            normal,
            cell,
        })
    }

    // Asks plugins about a hit.
    fn hit_cancelled(&self, h: &Hit) -> bool {
        match h {
            Hit::Entity { who, .. } => crate::projectile_hooks::hit(self, Some(who.id), || None),
            Hit::Block { normal, cell, .. } => {
                let block = Some((*cell, crate::projectile_hooks::face_id(*normal)));
                crate::projectile_hooks::hit(self, None, || block)
            }
        }
    }

    fn rotate_towards_movement(&mut self, weight: f32) {
        let v = self.vel;
        if v.length_sqr() == 0.0 {
            return;
        }
        let h = v.horizontal_distance_sqr().sqrt();
        let ty = (v.x.atan2(v.z) * 57.2957763671875) as f32;
        let tp = (v.y.atan2(h) * 57.2957763671875) as f32;
        self.pitch = lerp_rotation(self.pitch, tp, weight);
        self.yaw = lerp_rotation(self.yaw, ty, weight);
        self.head_yaw = self.yaw;
    }

    // Block reaction and the landing game event of a block hit.
    fn missile_block_event(
        &self,
        level: &impl Level,
        at: Vec3,
        cell: [i32; 3],
        fx: &mut Vec<Effect>,
    ) {
        let state = level.block(cell[0], cell[1], cell[2]);
        // Only the world border stops it in the air.
        if !magnetite_data::blocks::is_air_state(state) {
            let (owner, _) = self.owner_info();
            fx.push(Effect::BlockHit {
                hit: at,
                dir: self.vel.normalize(),
                speed: self.vel.length(),
                kind: self.kind.name,
                owner,
                projectile: self.id,
            });
        }
        self.game_event_at(
            GameEvent::ProjectileLand,
            crate::gameevent::center(cell),
            Some(state),
            fx,
        );
    }

    /// One tick of an entity of this module.
    pub(crate) fn tick_missile(
        &mut self,
        level: &impl Level,
        m: &mut Missile,
        fx: &mut Vec<Effect>,
    ) {
        match m {
            Missile::Wind(w) => self.tick_wind(level, w, fx),
            Missile::Spit(s) => self.tick_spit(level, s, fx),
            Missile::Bullet(b) => self.tick_bullet(level, b, fx),
            Missile::Fangs(f) => self.tick_fangs(level, f, fx),
            Missile::Cushion(c) => self.tick_cushion(level, *c, fx),
        }
        // A hit a plugin forced counts for this move only.
        if let Some(t) = self.thing_mut() {
            t.api.forced_hit = None;
        }
    }

    /// Damage to an entity of this module.
    pub(crate) fn hurt_missile(
        &mut self,
        m: &Missile,
        src: &DamageSource,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if let Missile::Cushion(c) = m {
            return self.hurt_cushion(*c, src, fx);
        }
        if !matches!(m, Missile::Bullet(_)) || self.removed {
            return false;
        }
        self.missile_sound(
            "minecraft:entity.shulker_bullet.hurt",
            HOSTILE,
            1.0,
            1.0,
            fx,
        );
        particles("minecraft:crit", self.pos, 15, 0.2, 0.0, fx);
        self.destroy_bullet(Gone::Death, fx);
        true
    }

    /// A hit turns a wind charge along the hitter view and gives ownership. False for a fresh one.
    pub fn deflect_wind_charge(&mut self, hitter: i32, by_player: bool, look: Vec3) -> bool {
        if self.removed {
            return false;
        }
        let Some(Missile::Wind(w)) = self.missile_mut() else {
            return false;
        };
        // Only the player wind charge waits its noDeflectTicks.
        if !w.breeze && w.no_deflect > 0 {
            return false;
        }
        // A deflection by an attack restores the acceleration.
        w.accel = 0.1;
        self.vel = look;
        self.needs_sync = true;
        self.sync_velocity = true;
        if let Some(t) = self.thing_mut() {
            t.owner = Some(hitter);
            t.owner_is_player = by_player;
            t.owner_uuid = None;
        }
        true
    }

    fn wind_burst(&self, at: Vec3, breeze: bool, fx: &mut Vec<Effect>) {
        let (owner, by_player) = self.owner_info();
        fx.push(Effect::Game(GameOp::WindBurst {
            pos: at,
            source: self.id,
            owner,
            by_player,
            breeze,
        }));
    }

    fn tick_wind(&mut self, level: &impl Level, w: &mut WindData, fx: &mut Vec<Effect>) {
        let top = magnetite_data::dims::y_range(self.dim).1;
        if mth::floor(self.pos.y) > top + 30 {
            self.wind_burst(self.pos, w.breeze, fx);
            self.remove(Gone::OutOfWorld, fx);
            return;
        }
        self.base_fluids(level);
        if w.accel != 0.0 && self.vel.length_sqr() > 0.0 {
            self.vel = self.vel + self.vel.normalize() * w.accel;
        }
        let (owner, _) = self.owner_info();
        if owner.is_some_and(|o| level.kind_of(o).is_none()) {
            self.remove(Gone::Despawn, fx);
            return;
        }
        self.check_left_owner(level, &mut w.shot);
        let hit = self.missile_hit(level, &w.shot, |n| {
            matches!(
                entities::by_id(n.kind).map_or("", |k| k.name),
                "minecraft:wind_charge" | "minecraft:breeze_wind_charge" | "minecraft:end_crystal"
            )
        });
        let next = match &hit {
            Some(Hit::Block { at, .. } | Hit::Entity { at, .. }) => *at,
            None => self.pos + self.vel,
        };
        self.rotate_towards_movement(0.2);
        self.pos = next;
        self.needs_sync = true;
        let hit = hit.filter(|h| !self.hit_cancelled(h));
        if let Some(h) = hit {
            match h {
                Hit::Entity { at, who } => {
                    self.redirect_hit(&who, fx);
                    let (owner, by_player) = self.owner_info();
                    let src = DamageSource::projectile(
                        "minecraft:wind_charge",
                        owner,
                        by_player,
                        self.pos,
                    )
                    .dealt_by(self.id)
                    .flying(self.vel);
                    fx.push(Effect::Hurt {
                        target: who.id,
                        src,
                        amount: 1.0,
                    });
                    self.wind_burst(at, w.breeze, fx);
                    self.game_event_at(GameEvent::ProjectileLand, at.to_array(), None, fx);
                }
                Hit::Block { at, normal, cell } => {
                    self.missile_block_event(level, at, cell, fx);
                    self.wind_burst(at + normal * 0.25, w.breeze, fx);
                }
            }
            self.remove(Gone::Hit, fx);
        }
        if w.no_deflect > 0 {
            w.no_deflect -= 1;
        }
    }

    fn tick_spit(&mut self, level: &impl Level, s: &mut ShotData, fx: &mut Vec<Effect>) {
        self.base_fluids(level);
        self.check_left_owner(level, s);
        let movement = self.vel;
        let hit = self
            .missile_hit(level, s, |_| false)
            .filter(|h| !self.hit_cancelled(h));
        match hit {
            Some(Hit::Entity { at, who }) => {
                self.redirect_hit(&who, fx);
                let (owner, _) = self.owner_info();
                if let Some(o) = owner.filter(|o| level.kind_of(*o).is_some()) {
                    let src = DamageSource::projectile("minecraft:spit", Some(o), false, self.pos)
                        .dealt_by(self.id)
                        .flying(self.vel);
                    fx.push(Effect::Hurt {
                        target: who.id,
                        src,
                        amount: 1.0,
                    });
                }
                self.game_event_at(GameEvent::ProjectileLand, at.to_array(), None, fx);
            }
            Some(Hit::Block { at, cell, .. }) => {
                self.missile_block_event(level, at, cell, fx);
                self.remove(Gone::Hit, fx);
            }
            None => {}
        }
        let next = self.pos + movement;
        self.update_rotation();
        let b = self.bbox();
        let mut any_air = false;
        for x in mth::floor(b.min.x)..=mth::floor(b.max.x) {
            for y in mth::floor(b.min.y)..=mth::floor(b.max.y) {
                for z in mth::floor(b.min.z)..=mth::floor(b.max.z) {
                    if blocks::is_air_state(level.block(x, y, z)) {
                        any_air = true;
                    }
                }
            }
        }
        if !any_air || self.in_water {
            self.remove(Gone::Despawn, fx);
            return;
        }
        self.vel = movement * 0.99f32 as f64;
        self.vel.y -= 0.06;
        self.pos = next;
    }

    fn update_rotation(&mut self) {
        let v = self.vel;
        let h = v.horizontal_distance_sqr().sqrt();
        let tp = (v.y.atan2(h) * 57.2957763671875) as f32;
        let ty = (v.x.atan2(v.z) * 57.2957763671875) as f32;
        self.pitch = lerp_rotation(self.pitch, tp, 0.2);
        self.yaw = lerp_rotation(self.yaw, ty, 0.2);
        self.head_yaw = self.yaw;
    }

    // Target position and half height.
    fn bullet_target(&mut self, level: &impl Level, b: &mut BulletData) -> Option<(Vec3, f64)> {
        if b.target.is_none()
            && let Some(u) = b.target_uuid
            && self.age.is_multiple_of(20)
        {
            b.target = level.find_uuid(self.pos, u);
        }
        let id = b.target?;
        let found = level.player(id).or_else(|| level.living(id));
        let Some(p) = found else {
            if level.kind_of(id).is_none() {
                b.target = None;
                b.target_uuid = None;
            }
            return None;
        };
        if b.target_uuid.is_none() {
            b.target_uuid = level.uuid_of(id);
        }
        let h = level
            .kind_of(id)
            .and_then(entities::by_id)
            .map_or(1.8, |k| k.height as f64);
        Some((p.pos, h))
    }

    // Picks the next axis step toward the target.
    fn next_bullet_dir(
        &mut self,
        b: &mut BulletData,
        avoid: Option<Axis>,
        target: Option<(Vec3, f64)>,
        level: &impl BlockView,
    ) {
        let here = [
            mth::floor(self.pos.x),
            mth::floor(self.pos.y),
            mth::floor(self.pos.z),
        ];
        let (mut y_off, tp) = (0.5, [here[0], here[1] - 1, here[2]]);
        let tp = match target {
            Some((p, h)) => {
                y_off = h * 0.5;
                [mth::floor(p.x), mth::floor(p.y + y_off), mth::floor(p.z)]
            }
            None => tp,
        };
        let mut want = Vec3::new(tp[0] as f64 + 0.5, tp[1] as f64 + y_off, tp[2] as f64 + 0.5);
        let mut pick = None;
        let center = Vec3::new(tp[0] as f64 + 0.5, tp[1] as f64 + 0.5, tp[2] as f64 + 0.5);
        if center.distance_sqr(self.pos) >= 4.0 {
            let empty = |p: [i32; 3]| blocks::is_air_state(level.block(p[0], p[1], p[2]));
            let mut options = Vec::new();
            if avoid != Some(Axis::X) {
                if here[0] < tp[0] && empty([here[0] + 1, here[1], here[2]]) {
                    options.push(5u8);
                } else if here[0] > tp[0] && empty([here[0] - 1, here[1], here[2]]) {
                    options.push(4);
                }
            }
            if avoid != Some(Axis::Y) {
                if here[1] < tp[1] && empty([here[0], here[1] + 1, here[2]]) {
                    options.push(1);
                } else if here[1] > tp[1] && empty([here[0], here[1] - 1, here[2]]) {
                    options.push(0);
                }
            }
            if avoid != Some(Axis::Z) {
                if here[2] < tp[2] && empty([here[0], here[1], here[2] + 1]) {
                    options.push(3);
                } else if here[2] > tp[2] && empty([here[0], here[1], here[2] - 1]) {
                    options.push(2);
                }
            }
            let mut sel = self.rng.next_int(6) as u8;
            if options.is_empty() {
                let mut attempts = 5;
                while !empty(step(here, sel)) && attempts > 0 {
                    sel = self.rng.next_int(6) as u8;
                    attempts -= 1;
                }
            } else {
                sel = options[self.rng.next_int(options.len() as i32) as usize];
            }
            let s = dir_step(sel);
            want = self.pos + Vec3::new(s[0] as f64, s[1] as f64, s[2] as f64);
            pick = Some(sel);
        }
        b.dir = pick;
        let d = want - self.pos;
        let dist = d.length();
        b.target_delta = if dist == 0.0 {
            Vec3::ZERO
        } else {
            d * (BULLET_SPEED / dist)
        };
        self.needs_sync = true;
        b.steps = 10 + self.rng.next_int(5) * 10;
    }

    fn destroy_bullet(&mut self, why: Gone, fx: &mut Vec<Effect>) {
        self.remove(why, fx);
        self.game_event(GameEvent::EntityDamage, fx);
    }

    fn tick_bullet(&mut self, level: &impl Level, b: &mut BulletData, fx: &mut Vec<Effect>) {
        if level.difficulty() == 0 {
            self.remove(Gone::Despawn, fx);
            return;
        }
        self.base_fluids(level);
        self.check_left_owner(level, &mut b.shot);
        let target = self.bullet_target(level, b);
        match target {
            None => self.vel.y -= 0.04,
            Some(_) => {
                let t = &mut b.target_delta;
                t.x = (t.x * 1.025).clamp(-1.0, 1.0);
                t.y = (t.y * 1.025).clamp(-1.0, 1.0);
                t.z = (t.z * 1.025).clamp(-1.0, 1.0);
                let v = self.vel;
                self.vel = v + (*t - v) * 0.2;
            }
        }
        let hit = self.missile_hit(level, &b.shot, |_| false);
        let moved = self.vel;
        self.pos = self.pos + moved;
        self.needs_sync = true;
        let hit = hit.filter(|h| !self.hit_cancelled(h));
        if let Some(h) = hit {
            match h {
                Hit::Entity { at, who } => {
                    self.redirect_hit(&who, fx);
                    let (owner, _) = self.owner_info();
                    let mut src = DamageSource::projectile(
                        "minecraft:mob_projectile",
                        owner,
                        false,
                        self.pos,
                    )
                    .dealt_by(self.id)
                    .flying(self.vel);
                    src.note.bullet = true;
                    fx.push(Effect::Hurt {
                        target: who.id,
                        src,
                        amount: 4.0,
                    });
                    if let Some(lev) = magnetite_data::registries::MOB_EFFECT.id("levitation") {
                        fx.push(Effect::MobEffect(crate::potion::EffectApply {
                            target: who.id,
                            spec: crate::potion::EffectSpec {
                                effect: lev as i32,
                                amplifier: 0,
                                duration: 200,
                                ambient: false,
                                visible: true,
                                icon: true,
                                hidden: None,
                            },
                            scale: 1.0,
                            source: owner.or(Some(self.id)),
                            origin: Some(self.id),
                            cause: crate::entity_events::cause::ARROW,
                        }));
                    }
                    self.game_event_at(GameEvent::ProjectileLand, at.to_array(), None, fx);
                }
                Hit::Block { at, cell, .. } => {
                    self.missile_block_event(level, at, cell, fx);
                    particles("minecraft:explosion", self.pos, 2, 0.2, 0.0, fx);
                    self.missile_sound(
                        "minecraft:entity.shulker_bullet.hit",
                        HOSTILE,
                        1.0,
                        1.0,
                        fx,
                    );
                }
            }
            self.destroy_bullet(Gone::Hit, fx);
            return;
        }
        self.rotate_towards_movement(0.5);
        let Some(tgt) = target else {
            return;
        };
        if b.steps > 0 {
            b.steps -= 1;
            if b.steps == 0 {
                let axis = b.dir.map(dir_axis);
                self.next_bullet_dir(b, axis, Some(tgt), level);
            }
        }
        if let Some(d) = b.dir {
            let here = [
                mth::floor(self.pos.x),
                mth::floor(self.pos.y),
                mth::floor(self.pos.z),
            ];
            let axis = dir_axis(d);
            let ahead = step(here, d);
            if stand_on(level.block(ahead[0], ahead[1], ahead[2])) {
                self.next_bullet_dir(b, Some(axis), Some(tgt), level);
            } else {
                let tb = [
                    mth::floor(tgt.0.x),
                    mth::floor(tgt.0.y),
                    mth::floor(tgt.0.z),
                ];
                let same = match axis {
                    Axis::X => here[0] == tb[0],
                    Axis::Y => here[1] == tb[1],
                    Axis::Z => here[2] == tb[2],
                };
                if same {
                    self.next_bullet_dir(b, Some(axis), Some(tgt), level);
                }
            }
        }
    }

    fn tick_fangs(&mut self, level: &impl Level, f: &mut FangsData, fx: &mut Vec<Effect>) {
        f.warmup -= 1;
        if f.warmup >= 0 {
            return;
        }
        if f.warmup == -8 {
            let area = self.bbox().inflate(0.2, 0.0, 0.2);
            let mut near = Vec::new();
            level.entities_near(&area, &mut near);
            let (owner, _) = self.owner_info();
            let owner = owner.filter(|o| level.kind_of(*o).is_some());
            for n in near {
                let Some(info) = entities::by_id(n.kind) else {
                    continue;
                };
                if !info.is_living()
                    || !n.alive
                    || Some(n.id) == owner
                    || !n.bbox().intersects(&area)
                {
                    continue;
                }
                if n.is_player && !n.attackable {
                    continue;
                }
                let src = match owner {
                    None => DamageSource::plain("minecraft:magic").shown_as(self.id),
                    Some(o) => {
                        if in_entity_tag(n.kind, "minecraft:illager_friends") {
                            continue;
                        }
                        DamageSource::projectile(
                            "minecraft:indirect_magic",
                            Some(o),
                            false,
                            self.pos,
                        )
                        .dealt_by(self.id)
                    }
                };
                fx.push(Effect::Hurt {
                    target: n.id,
                    src,
                    amount: FANG_DAMAGE,
                });
            }
        }
        if !f.sent_spike {
            fx.push(Effect::Tracking {
                id: self.id,
                packet: Arc::new(
                    EntityEvent {
                        entity_id: self.id,
                        event: 4,
                    }
                    .to_bytes(),
                ),
            });
            f.sent_spike = true;
        }
        f.life -= 1;
        if f.life < 0 {
            self.remove(Gone::Despawn, fx);
        }
    }
}

// The old angle moved toward the new one by a share.
fn lerp_rotation(old: f32, new: f32, weight: f32) -> f32 {
    let mut o = old;
    while new - o < -180.0 {
        o -= 360.0;
    }
    while new - o >= 180.0 {
        o += 360.0;
    }
    o + (new - o) * weight
}

// Step of a direction id in the vanilla order down.
fn dir_step(d: u8) -> [i32; 3] {
    match d {
        0 => [0, -1, 0],
        1 => [0, 1, 0],
        2 => [0, 0, -1],
        3 => [0, 0, 1],
        4 => [-1, 0, 0],
        _ => [1, 0, 0],
    }
}

fn dir_axis(d: u8) -> Axis {
    match d {
        0 | 1 => Axis::Y,
        2 | 3 => Axis::Z,
        _ => Axis::X,
    }
}

fn step(p: [i32; 3], d: u8) -> [i32; 3] {
    let s = dir_step(d);
    [p[0] + s[0], p[1] + s[1], p[2] + s[2]]
}

// A block whose collision top is a full face.
fn stand_on(state: u32) -> bool {
    blocks::collision_boxes(state)
        .iter()
        .any(|b| b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[4] >= 1.0 && b[5] >= 1.0)
}

/// Saved fields of an entity of this module.
pub(crate) fn save(m: &Missile, tag: &mut Compound) {
    match m {
        Missile::Wind(w) => {
            tag.insert("acceleration_power".into(), Tag::Double(w.accel));
            if w.shot.left_owner {
                tag.insert("LeftOwner".into(), Tag::from(true));
            }
        }
        Missile::Spit(s) => {
            if s.left_owner {
                tag.insert("LeftOwner".into(), Tag::from(true));
            }
        }
        Missile::Bullet(b) => {
            if let Some(u) = b.target_uuid {
                tag.insert("Target".into(), crate::item_nbt::uuid_tag(&u));
            }
            if let Some(d) = b.dir {
                tag.insert("Dir".into(), Tag::Int(d as i32));
            }
            tag.insert("Steps".into(), Tag::Int(b.steps));
            tag.insert("TXD".into(), Tag::Double(b.target_delta.x));
            tag.insert("TYD".into(), Tag::Double(b.target_delta.y));
            tag.insert("TZD".into(), Tag::Double(b.target_delta.z));
            if b.shot.left_owner {
                tag.insert("LeftOwner".into(), Tag::from(true));
            }
        }
        Missile::Fangs(f) => {
            tag.insert("Warmup".into(), Tag::Int(f.warmup));
        }
        Missile::Cushion(c) => {
            let name = DYES.get(*c as usize).copied().unwrap_or("white");
            tag.insert("color".into(), Tag::from(name));
        }
    }
}

/// Cushion of a dye color id resting at a point and facing a yaw.
pub fn new_cushion(id: i32, pos: Vec3, yaw: f32, color: u8, rng: Rng) -> Entity<Infallible> {
    let mut e = make(
        "minecraft:cushion",
        id,
        pos,
        rng,
        Ext::Missile(Box::new(Missile::Cushion(color & 15))),
    );
    e.no_gravity = true;
    e.yaw = yaw;
    e.head_yaw = yaw;
    if color != 0 {
        e.meta.init(
            magnetite_data::entity_data::cushion::DATA_COLOR.index,
            magnetite_protocol::types::MetaValue::DyeColor(color as i32 & 15),
        );
    }
    e
}

/// Dye color id of a cushion item name.
pub fn cushion_color(item: &str) -> Option<u8> {
    let short = item.strip_prefix("minecraft:").unwrap_or(item);
    let dye = short.strip_suffix("_cushion")?;
    DYES.iter().position(|d| *d == dye).map(|i| i as u8)
}

// True when full blocks fill every cell of a box.
fn covered(level: &impl BlockView, b: &Aabb, fills: &dyn Fn(u32) -> bool) -> bool {
    let cells = |lo: f64, hi: f64| mth::floor(lo + 1.0e-7)..=mth::floor(hi - 1.0e-7);
    cells(b.min.x, b.max.x).all(|x| {
        cells(b.min.y, b.max.y)
            .all(|y| cells(b.min.z, b.max.z).all(|z| fills(level.block(x, y, z))))
    })
}

// True when shapes hide the whole surface a cushion rests on.
fn buried(level: &impl BlockView, b: &Aabb) -> bool {
    let top = b.min.y + 0.015625;
    let slice = Aabb::new(
        Vec3::new(b.min.x + 1.0e-7, b.min.y + 1.0e-7, b.min.z + 1.0e-7),
        Vec3::new(b.max.x - 1.0e-7, top - 1.0e-7, b.max.z - 1.0e-7),
    );
    let boxes = crate::physics::collect_boxes(level, &slice);
    let cuts = |lo: f64, hi: f64, edges: &dyn Fn(&Aabb) -> [f64; 2]| {
        let mut v = vec![lo, hi];
        v.extend(boxes.iter().flat_map(edges).filter(|e| *e > lo && *e < hi));
        v.sort_by(f64::total_cmp);
        v.windows(2)
            .filter(|w| w[1] - w[0] > 1.0e-9)
            .map(|w| (w[0] + w[1]) / 2.0)
            .collect::<Vec<_>>()
    };
    let xs = cuts(slice.min.x, slice.max.x, &|a| [a.min.x, a.max.x]);
    let ys = cuts(slice.min.y, slice.max.y, &|a| [a.min.y, a.max.y]);
    let zs = cuts(slice.min.z, slice.max.z, &|a| [a.min.z, a.max.z]);
    let hidden = |x: f64, y: f64, z: f64| {
        boxes.iter().any(|a| {
            (a.min.x..a.max.x).contains(&x)
                && (a.min.y..a.max.y).contains(&y)
                && (a.min.z..a.max.z).contains(&z)
        })
    };
    xs.iter()
        .all(|&x| ys.iter().all(|&y| zs.iter().all(|&z| hidden(x, y, z))))
}

// A cushion rests on a shape right below it.
fn cushion_anchored(level: &impl BlockView, b: &Aabb) -> bool {
    let anchor = Aabb::new(
        Vec3::new(b.min.x, b.min.y - 0.015625 - 0.125, b.min.z),
        Vec3::new(b.max.x - 1.0e-9, b.min.y, b.max.z - 1.0e-9),
    );
    let top = Aabb::new(
        Vec3::new(b.min.x, b.min.y - 0.015625, b.min.z),
        Vec3::new(b.max.x - 1.0e-9, b.min.y, b.max.z - 1.0e-9),
    );
    for x in mth::floor(anchor.min.x)..=mth::floor(anchor.max.x) {
        for y in mth::floor(anchor.min.y)..=mth::floor(anchor.max.y) {
            for z in mth::floor(anchor.min.z)..=mth::floor(anchor.max.z) {
                let s = level.block(x, y, z);
                let shape = blocks::collision_boxes(s);
                let o = Vec3::new(x as f64, y as f64, z as f64);
                if shape.iter().any(|c| {
                    Aabb::new(
                        o + Vec3::new(c[0], c[1], c[2]),
                        o + Vec3::new(c[3], c[4], c[5]),
                    )
                    .intersects(&top)
                }) {
                    return true;
                }
            }
        }
    }
    false
}

/// True when a cushion fits at a point. The test tells which states suffocate.
pub fn cushion_fits(level: &impl BlockView, at: Vec3, fills: &dyn Fn(u32) -> bool) -> bool {
    let b = Aabb::of_entity(at, 1.0, 0.25);
    cushion_anchored(level, &b) && !covered(level, &b, fills) && !buried(level, &b)
}

impl<P> Entity<P> {
    fn tick_cushion(&mut self, level: &impl Level, color: u8, fx: &mut Vec<Effect>) {
        let age = self.thing().map_or(0, |t| t.age);
        if age % 100 != 0 {
            return;
        }
        let b = self.bbox();
        let fire = (mth::floor(b.min.x)..=mth::floor(b.max.x)).any(|x| {
            (mth::floor(b.min.z)..=mth::floor(b.max.z)).any(|z| {
                let s = level.block(x, mth::floor(b.min.y), z);
                magnetite_data::blocks::block_of_state(s)
                    .is_some_and(|k| matches!(k.name, "minecraft:fire" | "minecraft:soul_fire"))
            })
        });
        if fire && self.hurt_cushion(color, &DamageSource::named("in_fire"), fx) && self.removed {
            return;
        }
        if cushion_anchored(level, &b) && !covered(level, &b, &|s| level.suffocates(s)) {
            return;
        }
        let at = [self.pos.x, self.pos.y, self.pos.z].map(mth::floor);
        let cause = if blocks::is_air_state(level.block(at[0], at[1], at[2])) {
            BreakCause::Physics
        } else {
            BreakCause::Obstruction
        };
        if !breaks(self, cause, None) {
            self.break_cushion(color, entity_drops(), Gone::Drop, fx);
        }
    }

    // Any hit breaks a cushion unless plugins keep it.
    fn hurt_cushion(&mut self, color: u8, src: &DamageSource, fx: &mut Vec<Effect>) -> bool {
        let by = crate::vehicle_events::attacker(src);
        if self.removed || by.is_some() && !src.by_player && !mob_griefing() {
            return false;
        }
        let cause = match (src.is("minecraft:is_explosion"), by.is_some()) {
            (true, _) => BreakCause::Explosion,
            (false, true) => BreakCause::Entity,
            (false, false) => BreakCause::Default,
        };
        let by = by.map(|r| Who {
            id: r.id,
            kind: r.kind,
            pos: r.pos,
        });
        if !breaks(self, cause, by.map(|w| (w, src.type_name()))) {
            let from = fx.len();
            self.break_cushion(color, entity_drops() && !src.creative, Gone::Death, fx);
            // The drop outlives the rest of the strike.
            if src.kind == DamageSource::kind_of("minecraft:lightning_bolt") {
                for e in &mut fx[from..] {
                    if let Effect::Spawn(item) = e {
                        item.shield(LIGHTNING_SHIELD);
                    }
                }
            }
        }
        true
    }

    /// Breaks a cushion that something moves. True for a cushion.
    pub(crate) fn jolt_cushion(&mut self, fx: &mut Vec<Effect>) -> bool {
        self.with_ext(|e, x| {
            let Ext::Missile(m) = x else { return false };
            let Missile::Cushion(color) = **m else {
                return false;
            };
            if !e.removed && !breaks(e, BreakCause::Physics, None) {
                e.break_cushion(color, entity_drops(), Gone::Death, fx);
            }
            true
        })
        .unwrap_or(false)
    }

    // Wool bits fly off a broken cushion.
    fn cushion_bits(&self, dye: &str, fx: &mut Vec<Effect>) {
        let Some(wool) = blocks::by_name(&format!("minecraft:{dye}_wool")) else {
            return;
        };
        let size = self.size();
        let (wide, high) = (size.width / 4.0, size.height / 4.0);
        let at = self.pos + Vec3::new(0.0, f64::from(size.height) * 2.0 / 3.0, 0.0);
        let packet = LevelParticles {
            particle: Particle::named(
                "minecraft:block",
                ParticleOptions::BlockState(wool.default_state as i32),
            ),
            override_limiter: false,
            always_show: false,
            x: at.x,
            y: at.y,
            z: at.z,
            x_dist: wide,
            y_dist: high,
            z_dist: wide,
            x_max_speed: 0.05,
            y_max_speed: 0.05,
            z_max_speed: 0.05,
            count: 10,
            randomization: 0,
        };
        fx.push(Effect::Sound {
            pos: at,
            packet: Arc::new(packet.to_bytes()),
        });
    }

    // Breaks with a puff of wool and may drop its item.
    fn break_cushion(&mut self, color: u8, drops: bool, why: Gone, fx: &mut Vec<Effect>) {
        self.missile_sound(
            "minecraft:entity.cushion.break",
            crate::sound::NEUTRAL,
            1.0,
            1.0,
            fx,
        );
        let dye = DYES.get(color as usize).copied().unwrap_or("white");
        self.cushion_bits(dye, fx);
        if drops && let Some(item) = self.own_item(&format!("{dye}_cushion")) {
            let it =
                crate::item::new_item(0, self.pos, item, None, 10, crate::entity::entity_rng());
            self.drop_by(it, fx);
        }
        self.end_by(why, fx);
    }
}

/// Entity of this module from saved data.
pub(crate) fn load(short: &str, pos: Vec3, tag: &Compound, id: i32) -> Option<Entity<Infallible>> {
    let num = |k: &str| tag.get(k).and_then(Tag::as_i64);
    let dbl = |k: &str| match tag.get(k) {
        Some(Tag::Double(d)) => Some(*d),
        Some(Tag::Float(f)) => Some(*f as f64),
        _ => None,
    };
    let left = num("LeftOwner").is_some_and(|v| v != 0);
    let rng = crate::entity_rng();
    let mut e = match short {
        "wind_charge" | "breeze_wind_charge" => {
            let mut e = new_wind_charge(
                id,
                pos,
                Vec3::ZERO,
                None,
                false,
                short == "breeze_wind_charge",
                rng,
            );
            if let Some(Missile::Wind(w)) = e.missile_mut() {
                w.accel = dbl("acceleration_power").unwrap_or(0.1);
                w.shot.left_owner = left;
            }
            e
        }
        "llama_spit" => {
            let mut e = make(
                "minecraft:llama_spit",
                id,
                pos,
                rng,
                Ext::Missile(Box::new(Missile::Spit(ShotData { left_owner: left }))),
            );
            e.no_gravity = false;
            e
        }
        "shulker_bullet" => {
            let data = BulletData {
                target: None,
                target_uuid: tag.get("Target").and_then(crate::item_nbt::uuid_from_tag),
                dir: num("Dir").filter(|d| (0..6).contains(d)).map(|d| d as u8),
                steps: num("Steps").unwrap_or(0) as i32,
                target_delta: Vec3::new(
                    dbl("TXD").unwrap_or(0.0),
                    dbl("TYD").unwrap_or(0.0),
                    dbl("TZD").unwrap_or(0.0),
                ),
                shot: ShotData { left_owner: left },
            };
            let mut e = make(
                "minecraft:shulker_bullet",
                id,
                pos,
                rng,
                Ext::Missile(Box::new(Missile::Bullet(Box::new(data)))),
            );
            e.no_gravity = false;
            e
        }
        "cushion" => {
            let color = tag
                .get("color")
                .and_then(Tag::as_str)
                .and_then(|c| DYES.iter().position(|d| *d == c))
                .unwrap_or(0) as u8;
            new_cushion(id, pos, 0.0, color, rng)
        }
        "evoker_fangs" => {
            let data = FangsData {
                warmup: num("Warmup").unwrap_or(0) as i32,
                life: 22,
                sent_spike: false,
            };
            let mut e = make(
                "minecraft:evoker_fangs",
                id,
                pos,
                rng,
                Ext::Missile(Box::new(Missile::Fangs(data))),
            );
            e.no_gravity = true;
            e
        }
        _ => return None,
    };
    e.old_pos = pos;
    Some(e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{NearPlayer, spawned};
    use crate::physics::tests::TestWorld;

    struct World(TestWorld, Vec<NearEntity>);

    impl BlockView for World {
        fn block(&self, x: i32, y: i32, z: i32) -> u32 {
            self.0.block(x, y, z)
        }
    }

    impl Level for World {
        fn tick(&self) -> u64 {
            0
        }
        fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
            None
        }
        fn player(&self, _: i32) -> Option<NearPlayer> {
            None
        }
        fn living(&self, id: i32) -> Option<NearPlayer> {
            self.1.iter().find(|n| n.id == id).map(|n| NearPlayer {
                id,
                pos: n.pos,
                eye_height: 1.62,
                attackable: true,
            })
        }
        fn kind_of(&self, id: i32) -> Option<u32> {
            self.1.iter().find(|n| n.id == id).map(|n| n.kind)
        }
        fn entities_near(&self, _: &Aabb, out: &mut Vec<NearEntity>) {
            out.extend(self.1.iter().copied());
        }
    }

    fn cow_at(id: i32, pos: Vec3) -> NearEntity {
        NearEntity {
            id,
            kind: entities::by_name("minecraft:cow").unwrap().id,
            size: crate::Size::of_id(entities::by_name("minecraft:cow").unwrap().id),
            pos,
            alive: true,
            attackable: true,
            is_player: false,
            love: false,
            adult: true,
        }
    }

    #[test]
    fn wind_charge_bursts_on_a_wall_in_front_of_it() {
        let mut w = TestWorld::default();
        let stone = blocks::default_state("stone").unwrap();
        for y in -1..4 {
            for z in -2..3 {
                w.blocks.insert([6, y, z], stone);
            }
        }
        let w = World(w, Vec::new());
        let mut e: Entity<()> = spawned(new_wind_charge(
            1,
            Vec3::new(0.5, 1.5, 0.5),
            Vec3::new(1.5, 0.0, 0.0),
            None,
            true,
            false,
            Rng::new(1),
        ));
        let mut fx = Vec::new();
        for _ in 0..10 {
            e.tick_thing(&w, &mut fx);
            if e.removed {
                break;
            }
        }
        assert!(e.removed);
        let burst = fx.iter().find_map(|f| match f {
            Effect::Game(GameOp::WindBurst { pos, breeze, .. }) => Some((*pos, *breeze)),
            _ => None,
        });
        let (pos, breeze) = burst.expect("a wind burst");
        assert!(!breeze);
        assert!((pos.x - 5.75).abs() < 1.0e-6, "burst at {pos:?}");
    }

    #[test]
    fn wind_charge_hits_a_cow_for_one_damage() {
        let w = World(
            TestWorld::default(),
            vec![cow_at(7, Vec3::new(4.5, 0.0, 0.5))],
        );
        let mut e: Entity<()> = spawned(new_wind_charge(
            1,
            Vec3::new(0.5, 0.8, 0.5),
            Vec3::new(1.0, 0.0, 0.0),
            None,
            false,
            true,
            Rng::new(1),
        ));
        let mut fx = Vec::new();
        for _ in 0..10 {
            e.tick_thing(&w, &mut fx);
            if e.removed {
                break;
            }
        }
        let hurt = fx.iter().find_map(|f| match f {
            Effect::Hurt { target, amount, .. } => Some((*target, *amount)),
            _ => None,
        });
        assert_eq!(hurt, Some((7, 1.0)));
        assert!(
            fx.iter()
                .any(|f| matches!(f, Effect::Game(GameOp::WindBurst { breeze: true, .. })))
        );
    }

    #[test]
    fn a_hit_turns_a_wind_charge_along_the_view_with_a_new_owner() {
        // The thrower stands far away so the charge keeps flying.
        let w = World(
            TestWorld::default(),
            vec![cow_at(5, Vec3::new(0.5, 40.0, 30.5))],
        );
        let mut e: Entity<()> = spawned(new_wind_charge(
            1,
            Vec3::new(0.5, 10.5, 0.5),
            Vec3::new(1.5, 0.0, 0.0),
            Some(5),
            true,
            false,
            Rng::new(1),
        ));
        let look = mth::view_vector(90.0, 0.0);
        assert!(!e.deflect_wind_charge(9, true, look), "too fresh to turn");
        let mut fx = Vec::new();
        for _ in 0..5 {
            e.tick_thing(&w, &mut fx);
        }
        assert!(e.deflect_wind_charge(9, true, look));
        assert_eq!(e.vel, look, "it flies where the hitter looks");
        assert_eq!(e.thing().and_then(|t| t.owner), Some(9));
        assert!(e.thing().is_some_and(|t| t.owner_is_player));
        e.tick_thing(&w, &mut fx);
        assert!((e.vel.length() - 1.1).abs() < 1.0e-9, "and speeds up");
        assert!(e.vel.x < 0.0, "toward minus x");
        let mut b: Entity<()> = spawned(new_wind_charge(
            2,
            Vec3::new(0.5, 10.5, 0.5),
            Vec3::new(0.7, 0.0, 0.0),
            Some(6),
            false,
            true,
            Rng::new(2),
        ));
        assert!(
            b.deflect_wind_charge(9, true, look),
            "a breeze charge turns at once"
        );
    }

    #[test]
    fn llama_spit_hurts_and_flies_on() {
        let llama = entities::by_name("minecraft:llama").unwrap();
        let w = World(
            TestWorld::default(),
            vec![
                cow_at(7, Vec3::new(3.5, 0.0, 0.5)),
                NearEntity {
                    kind: llama.id,
                    size: crate::Size::of_id(llama.id),
                    ..cow_at(2, Vec3::new(-20.0, 0.0, 0.0))
                },
            ],
        );
        let mut e: Entity<()> = spawned(make(
            "minecraft:llama_spit",
            1,
            Vec3::new(0.5, 0.9, 0.5),
            Rng::new(3),
            Ext::Missile(Box::new(Missile::Spit(ShotData { left_owner: true }))),
        ));
        e.vel = Vec3::new(1.0, 0.0, 0.0);
        if let Some(t) = e.thing_mut() {
            t.owner = Some(2);
        }
        let mut fx = Vec::new();
        for _ in 0..4 {
            e.tick_thing(&w, &mut fx);
        }
        assert!(fx.iter().any(|f| matches!(
            f,
            Effect::Hurt { target: 7, amount, .. } if *amount == 1.0
        )));
    }

    #[test]
    fn fangs_bite_after_the_warmup_and_vanish() {
        let w = World(
            TestWorld::default(),
            vec![cow_at(7, Vec3::new(0.5, 0.0, 0.5))],
        );
        let mut e: Entity<()> = spawned(new_fangs(
            1,
            Vec3::new(0.5, 0.0, 0.5),
            0.0,
            3,
            50,
            Rng::new(1),
        ));
        let mut fx = Vec::new();
        let mut bite_tick = None;
        for t in 0..40 {
            e.tick_thing(&w, &mut fx);
            if bite_tick.is_none() && fx.iter().any(|f| matches!(f, Effect::Hurt { .. })) {
                bite_tick = Some(t);
            }
            if e.removed {
                break;
            }
        }
        assert_eq!(bite_tick, Some(10));
        assert!(e.removed);
    }

    #[test]
    fn a_cushion_struck_by_lightning_leaves_its_item() {
        let mut cushion = new_cushion(1, Vec3::ZERO, 0.0, 14, Rng::new(1));
        let bolt = DamageSource::plain("minecraft:lightning_bolt");
        let mut fx = Vec::new();
        assert!(cushion.hurt(&bolt, 5.0, 1, &mut fx));
        assert!(cushion.removed);
        let drop = fx.iter_mut().find_map(|e| match e {
            Effect::Spawn(e) if e.item().is_some() => Some(e),
            _ => None,
        });
        let drop = drop.expect("a red cushion");
        assert!(drop.shrugs_off(&bolt));
        let w = TestWorld::default();
        for _ in 0..20 {
            drop.tick_burn(&w, &mut Vec::new());
        }
        assert!(!drop.shrugs_off(&bolt));
    }

    #[test]
    fn shulker_bullet_homes_and_levitates() {
        let w = World(
            TestWorld::default(),
            vec![cow_at(7, Vec3::new(6.5, 0.0, 0.5))],
        );
        let mut e: Entity<()> = spawned(new_shulker_bullet(
            1,
            50,
            Vec3::new(0.5, 0.5, 0.5),
            (7, Vec3::new(6.5, 0.0, 0.5), 1.4),
            None,
            &w,
            Rng::new(5),
        ));
        let mut fx = Vec::new();
        for _ in 0..200 {
            e.tick_thing(&w, &mut fx);
            if e.removed {
                break;
            }
        }
        assert!(e.removed, "bullet at {:?}", e.pos);
        assert!(
            fx.iter()
                .any(|f| matches!(f, Effect::MobEffect(a) if a.target == 7))
        );
    }

    #[test]
    fn a_raised_throw_only_turns_its_height() {
        let flat = mth::view_vector(0.0, 45.0);
        let raised = mth::throw_vector(0.0, 45.0, -20.0);
        assert!((raised.z - flat.z).abs() < 1.0e-6);
        assert!((raised.y + f64::from(mth::sin(25.0_f64.to_radians()))).abs() < 1.0e-4);
    }

    #[test]
    fn a_shot_never_spreads_further_than_its_bound() {
        let mut rng = Rng::new(7);
        let ahead = Vec3::new(0.0, 0.0, 1.0);
        for _ in 0..2000 {
            let v = shoot_velocity(&mut rng, ahead, 2.0, 1.0) - ahead * 2.0;
            let most = v
                .to_array()
                .into_iter()
                .fold(0.0, |a: f64, b| a.max(b.abs()));
            assert!(most <= 2.0 * 0.0172275, "{v:?}");
        }
    }
}
