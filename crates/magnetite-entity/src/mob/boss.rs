// The wither.

use super::flutter;
use super::goals::{chosen, go, halt, line_of_sight};
use super::targets;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearPlayer};
use crate::entity_events::{reason, regain};
use crate::math::{Aabb, Vec3, mth};
use magnetite_data::entity_data::wither_boss;
use magnetite_protocol::types::MetaValue;
use magnetite_text::Component;
use std::collections::BTreeSet;

/// Ticks a new wither charges before it explodes and wakes.
pub const WITHER_CHARGE: i32 = 220;
/// The level event of a wither that is done charging.
const SPAWN_EVENT: i32 = 1023;

/// Purple.
const PURPLE: i32 = 5;
/// The darken screen bit of the bar flags.
const DARKEN: u8 = 1;
/// Ticks from a hit until it breaks the blocks around it.
const BREAK_DELAY: i32 = 20;
/// Squared distance at which a side head loses its target.
const LOST: f64 = 900.0;
/// How far a side head looks for a target.
const SIGHT: f64 = 20.0;
/// Head updates without a target until a blue skull flies.
const BORED: i32 = 15;
/// The level event of a wither shot.
const WITHER_SHOOT: i32 = 1024;

/// The boss bar a wither keeps.
#[derive(Debug, Clone)]
pub struct BossBar {
    /// Bar id on the wire.
    pub id: uuid::Uuid,
    /// Title shown above the bar.
    pub name: Component,
    /// Color by its wire index.
    pub color: i32,
    /// Overlay by its wire index.
    pub overlay: i32,
    /// Darken, music and fog bits.
    pub flags: u8,
    /// Filled share from zero to one.
    pub progress: f32,
    /// Shown at all.
    pub visible: bool,
    /// Ids of the players that see the bar.
    pub players: BTreeSet<i32>,
}

impl BossBar {
    // A purple progress bar that darkens the sky.
    fn wither(progress: f32) -> Self {
        Self {
            id: uuid::Uuid::new_v4(),
            name: Component::translate("entity.minecraft.wither", Vec::new()),
            color: PURPLE,
            overlay: 0,
            flags: DARKEN,
            progress,
            visible: true,
            players: BTreeSet::new(),
        }
    }
}

/// State of a wither.
#[derive(Debug, Clone)]
pub struct Boss {
    /// Charge ticks left of a new wither.
    pub invul: i32,
    // Age at which each side head thinks again.
    next: [u32; 2],
    // Updates each side head spent without a shot.
    idle: [i32; 2],
    /// Ticks until a hurt wither breaks the blocks around it.
    pub break_ticks: i32,
    /// The boss bar of a wither.
    pub bar: BossBar,
}

impl Boss {
    pub(crate) fn new() -> Self {
        Self {
            invul: 0,
            next: [0; 2],
            idle: [0; 2],
            break_ticks: 0,
            bar: BossBar::wither(1.0),
        }
    }
}

/// What only a wither does.
#[derive(Debug)]
pub(crate) enum WitherGoal {
    /// Holds still while it charges.
    Wait,
    /// Flies to a random place.
    Roam { to: Vec3 },
}

impl WitherGoal {
    pub(crate) fn paper_key(&self) -> &'static str {
        match self {
            Self::Wait => "wither_do_nothing",
            Self::Roam { .. } => "water_avoiding_random_flying",
        }
    }

    pub(crate) fn debug_name(&self) -> &'static str {
        match self {
            Self::Wait => "WitherDoNothingGoal",
            Self::Roam { .. } => "WaterAvoidingRandomFlyingGoal",
        }
    }

    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Wait => e.wither_charging(),
            Self::Roam { to } => {
                if e.rng.next_int(super::goals::reduced(120)) != 0 {
                    return false;
                }
                let spot = flutter::open_spot(e, level);
                spot.inspect(|p| *to = *p).is_some()
            }
        }
    }

    pub(crate) fn can_continue<P>(&self, e: &mut Entity<P>) -> bool {
        match self {
            Self::Wait => e.wither_charging(),
            Self::Roam { .. } => e.m().x.fly_to.is_some(),
        }
    }

    pub(crate) fn start<P>(&self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            Self::Wait => halt(e),
            Self::Roam { to } => go(e, level, *to, 1.0),
        }
    }

    pub(crate) fn stop<P>(&self, e: &mut Entity<P>) {
        if matches!(self, Self::Roam { .. }) {
            halt(e);
        }
    }
}

// The synched target of a head.
fn head_slot(head: usize) -> u8 {
    let slot = match head {
        0 => wither_boss::DATA_TARGET_A,
        1 => wither_boss::DATA_TARGET_B,
        _ => wither_boss::DATA_TARGET_C,
    };
    slot.index
}

impl<P> Entity<P> {
    pub(super) fn boss(&mut self) -> &mut Boss {
        self.m().x.boss.as_deref_mut().expect("boss state")
    }

    /// Sets the ticks a wither still charges.
    pub fn set_wither_charge(&mut self, ticks: i32) {
        if let Some(b) = self.mob_mut().and_then(|m| m.x.boss.as_deref_mut()) {
            b.invul = ticks;
            self.meta
                .set(wither_boss::DATA_ID_INV.index, MetaValue::Int(ticks));
        }
    }

    /// Starts the charge of a wither somebody built.
    pub fn charge_wither(&mut self) {
        self.set_wither_charge(WITHER_CHARGE);
        if let Some(m) = self.mob_mut() {
            m.health = m.max_health / 3.0;
        }
        self.boss().bar.progress = 0.0;
    }

    /// Wither logic of one tick.
    pub(crate) fn wither_ai(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        let invul = self.boss().invul;
        if invul > 0 {
            let left = invul - 1;
            self.boss().invul = left;
            self.boss().bar.progress = 1.0 - left as f32 / WITHER_CHARGE as f32;
            self.meta
                .set(wither_boss::DATA_ID_INV.index, MetaValue::Int(left));
            if self.age.is_multiple_of(10) {
                self.heal_mob(10.0, regain::WITHER_SPAWN);
            }
            // A cancelled prime event skips the blast but not the sound.
            if left == 0
                && let Some((power, fire)) = crate::life_events::prime_entity(self, 7.0, false)
            {
                fx.push(Effect::Explode(crate::entity::Explosion {
                    pos: self.pos + Vec3::new(0.0, self.eye_height(), 0.0),
                    power,
                    fire,
                    breaks_blocks: true,
                    source: Some(self.id),
                    direct: None,
                    by_player: false,
                    damage_kind: DamageSource::kind_of("minecraft:explosion"),
                    interaction: crate::entity::ExplosionInteraction::Mob,
                    block: None,
                }));
            }
            if left == 0 && !self.is_silent() {
                fx.push(Effect::Game(GameOp::GlobalEvent {
                    event: SPAWN_EVENT,
                    pos: self.pos,
                }));
            }
            return;
        }
        for side in 0..2 {
            self.wither_head_thinks(side, level, fx);
        }
        let target = self.m().x.target.unwrap_or(0);
        self.set_head_target(0, target);
        self.wither_breaks(fx);
        if self.age.is_multiple_of(20) {
            self.heal_mob(1.0, regain::REGEN);
        }
        let m = self.m();
        let progress = m.health / m.max_health;
        self.boss().bar.progress = progress;
    }

    // Breaks the blocks it stands in some time after a hit.
    fn wither_breaks(&mut self, fx: &mut Vec<Effect>) {
        let ticks = &mut self.boss().break_ticks;
        if *ticks <= 0 {
            return;
        }
        *ticks -= 1;
        if *ticks != 0 {
            return;
        }
        let body = self.bbox();
        let wide = f64::from(mth::floor((body.max.x - body.min.x) / 2.0 + 1.0));
        let tall = f64::from(mth::floor(body.max.y - body.min.y));
        let [x, y, z] = self.block_pos().map(f64::from);
        fx.push(Effect::Game(GameOp::BreakBlocks {
            area: Aabb::new(
                Vec3::new(x - wide, y, z - wide),
                Vec3::new(x + wide, y + tall, z + wide),
            ),
            immune: "minecraft:wither_immune",
            drops: true,
            by: Some(self.id),
        }));
    }

    /// The entity a head goes for.
    pub(crate) fn head_target(&self, head: usize) -> Option<i32> {
        match self.meta.get(head_slot(head)) {
            Some(MetaValue::Int(id)) if *id > 0 => Some(*id),
            _ => None,
        }
    }

    fn set_head_target(&mut self, head: usize, id: i32) {
        self.meta.set(head_slot(head), MetaValue::Int(id));
    }

    // A side head looks for a target or shoots at it.
    fn wither_head_thinks(&mut self, side: usize, level: &impl Level, fx: &mut Vec<Effect>) {
        let age = self.age;
        if age < self.boss().next[side] {
            return;
        }
        let pause = 10 + self.rng.next_int(10) as u32;
        self.boss().next[side] = age + pause;
        let (head, muzzle) = (side + 1, side + 2);
        if level.difficulty() >= 2 {
            let idle = &mut self.boss().idle[side];
            *idle += 1;
            if *idle > BORED + 1 {
                *idle = 0;
                let mut near = |at: f64, r: f64| at + (self.rng.next_double() * 2.0 - 1.0) * r;
                let (x, y, z) = (self.pos.x, self.pos.y, self.pos.z);
                let at = Vec3::new(near(x, 10.0), near(y, 5.0), near(z, 10.0));
                self.wither_shoot(muzzle, at, true, fx);
            }
        }
        let Some(id) = self.head_target(head) else {
            let found = targets::head_prey(self, level, SIGHT);
            if found.is_empty() {
                return;
            }
            let id = found[self.rng.next_int(found.len() as i32) as usize];
            if chosen(self, level, id, reason::CLOSEST_ENTITY).is_some() {
                self.set_head_target(head, id);
            }
            return;
        };
        let prey = level.player(id).or_else(|| level.living(id)).filter(|t| {
            t.attackable
                && t.pos.distance_sqr(self.pos) <= LOST
                && line_of_sight(self, level, t)
                && targets::may_fight(self, level, id)
        });
        let Some(t) = prey else {
            self.set_head_target(head, 0);
            return;
        };
        self.wither_shoot(muzzle, chest(&t), false, fx);
        let pause = 40 + self.rng.next_int(20) as u32;
        self.boss().next[side] = age + pause;
        self.boss().idle[side] = 0;
    }

    /// Moves a wither for a tick. It hovers over the target of its middle head.
    pub(crate) fn wither_travel(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        let mut v = self.vel.multiply(1.0, 0.6, 1.0);
        let prey = self.head_target(0);
        if let Some(t) = prey.and_then(|id| level.player(id).or_else(|| level.living(id))) {
            let low = self.pos.y < t.pos.y + 5.0 && !self.wither_armored();
            if self.pos.y < t.pos.y || low {
                v.y = v.y.max(0.0);
                v.y += 0.3 - v.y * 0.6;
            }
            let way = Vec3::new(t.pos.x - self.pos.x, 0.0, t.pos.z - self.pos.z);
            if way.length_sqr() > 9.0 {
                let d = way.normalize();
                v.x += d.x * 0.3 - v.x * 0.6;
                v.z += d.z * 0.3 - v.z * 0.6;
            }
        }
        self.vel = v;
        if v.horizontal_distance_sqr() > 0.05 {
            self.yaw = (v.z.atan2(v.x) * 57.2957763671875) as f32 - 90.0;
        }
        // Its own way to a place adds only little.
        let mut falls = true;
        if let Some(to) = self.m().x.fly_to {
            let d = to - self.pos;
            if d.length() < 0.6 {
                self.m().x.fly_to = None;
            } else {
                falls = false;
                let push = if self.on_ground { 0.36 } else { 0.012 };
                self.vel = self.vel + d * (push / d.length());
            }
        }
        self.update_fluids(level);
        let step = self.m().step_height;
        let (moved, landed) = self.move_self(level, self.vel, step, true);
        let landed = self.count_landing(landed, tick);
        self.landing_events(level, landed, fx);
        self.movement_events(level, moved.movement, fx);
        let drag = if self.on_ground { 0.546 } else { 0.91 };
        if falls {
            self.vel.y -= self.gravity();
        }
        self.vel = self.vel.multiply(drag, 0.98, drag);
        self.needs_sync = self.needs_sync || moved.movement.length_sqr() > 0.0025;
    }

    // Where a head of the wither sits.
    fn wither_head(&self, head: usize) -> Vec3 {
        let scale = self.mob_attribute("scale").map_or(1.0, |(_, v)| v);
        let height = if head == 0 { 3.0 } else { 2.2 };
        let y = self.pos.y + height * scale;
        if head == 0 {
            return Vec3::new(self.pos.x, y, self.pos.z);
        }
        let angle = (self.body_yaw + 180.0 * (head as f32 - 1.0)) * mth::DEG_TO_RAD;
        Vec3::new(
            self.pos.x + f64::from(mth::cos(f64::from(angle))) * 1.3 * scale,
            y,
            self.pos.z + f64::from(mth::sin(f64::from(angle))) * 1.3 * scale,
        )
    }

    /// Fires a wither skull from one head at a point.
    pub(crate) fn wither_shoot(
        &mut self,
        head: usize,
        at: Vec3,
        dangerous: bool,
        fx: &mut Vec<Effect>,
    ) {
        if !self.is_silent() {
            fx.push(Effect::Game(GameOp::LevelEvent {
                event: WITHER_SHOOT,
                pos: [
                    mth::floor(self.pos.x),
                    mth::floor(self.pos.y),
                    mth::floor(self.pos.z),
                ],
                data: 0,
            }));
        }
        let from = self.wither_head(head);
        let mut skull = crate::thing::new_fireball(
            0,
            "minecraft:wither_skull",
            from,
            at - from,
            Some(self.id),
            false,
            crate::entity::entity_rng(),
        );
        // The skull takes the rotation of the wither.
        skull.yaw = self.yaw;
        skull.pitch = self.pitch;
        if dangerous {
            skull.meta.set(
                magnetite_data::entity_data::wither_skull::DATA_DANGEROUS.index,
                MetaValue::Boolean(true),
            );
        }
        fx.push(Effect::Spawn(Box::new(skull)));
    }

    /// The ranged attack plugins start.
    pub(crate) fn wither_ranged(&mut self, t: &NearPlayer, fx: &mut Vec<Effect>) {
        let dangerous = self.rng.next_float() < 0.001;
        self.wither_shoot(0, chest(t), dangerous, fx);
    }

    /// Tells a wither that it was hurt.
    pub(crate) fn wither_hurt(&mut self) {
        if self.mob().is_some_and(|m| m.x.name == "wither") {
            let b = self.boss();
            if b.break_ticks <= 0 {
                b.break_ticks = BREAK_DELAY;
            }
            // Pain makes the side heads restless.
            b.idle = b.idle.map(|i| i + 3);
        }
    }

    /// True while a wither is under half health and ignores arrows.
    pub(crate) fn wither_armored(&self) -> bool {
        self.mob()
            .is_some_and(|m| m.x.name == "wither" && m.health <= m.max_health / 2.0)
    }

    /// True while a new wither charges and takes no damage.
    pub(crate) fn wither_charging(&self) -> bool {
        self.mob()
            .and_then(|m| m.x.boss.as_ref())
            .is_some_and(|b| b.invul > 0)
    }
}

// The middle of a target.
fn chest(t: &NearPlayer) -> Vec3 {
    Vec3::new(t.pos.x, t.pos.y + t.eye_height * 0.5, t.pos.z)
}

/// Projectiles that bounce off a wither under half health.
pub(crate) fn bounces_off(src: &DamageSource) -> bool {
    let name = src.type_name();
    let arrow = matches!(
        name,
        "minecraft:arrow" | "minecraft:trident" | "minecraft:wind_charge"
    );
    // Ice balls hurt and snowballs only push.
    arrow || name == "minecraft:thrown" && !src.note.pushes
}

#[cfg(test)]
#[path = "boss_tests.rs"]
mod tests;
