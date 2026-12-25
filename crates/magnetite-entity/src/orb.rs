// Experience orbs.

use crate::Gone;
use crate::entity::{Body, Effect, Entity, Level, NearPlayer};
use crate::entity_events::{Who, listening_target, reason, target_who};
use crate::math::{Rng, Vec3, mth};
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entities::{self, EntityTypeInfo};
use magnetite_data::entity_data::experience_orb::DATA_VALUE;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::MetaValue;
use std::convert::Infallible;
use std::sync::OnceLock;
use uuid::Uuid;

// How far an orb sees players.
const REACH: f64 = 8.0;

/// Ticks before an orb vanishes.
pub const ORB_LIFETIME: i32 = 6000;

/// Why an experience orb exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrbReason {
    PlayerDeath,
    EntityDeath,
    Furnace,
    Breed,
    VillagerTrade,
    Fishing,
    BlockBreak,
    Custom,
    ExpBottle,
    Grindstone,
    #[default]
    Unknown,
}

impl OrbReason {
    const ALL: [(OrbReason, &'static str); 11] = [
        (OrbReason::PlayerDeath, "PLAYER_DEATH"),
        (OrbReason::EntityDeath, "ENTITY_DEATH"),
        (OrbReason::Furnace, "FURNACE"),
        (OrbReason::Breed, "BREED"),
        (OrbReason::VillagerTrade, "VILLAGER_TRADE"),
        (OrbReason::Fishing, "FISHING"),
        (OrbReason::BlockBreak, "BLOCK_BREAK"),
        (OrbReason::Custom, "CUSTOM"),
        (OrbReason::ExpBottle, "EXP_BOTTLE"),
        (OrbReason::Grindstone, "GRINDSTONE"),
        (OrbReason::Unknown, "UNKNOWN"),
    ];

    /// Name plugins and saves use.
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(r, _)| *r == self)
            .map_or("UNKNOWN", |(_, n)| n)
    }

    fn of(name: &str) -> Self {
        Self::ALL
            .iter()
            .find(|(_, n)| *n == name)
            .map_or(OrbReason::Unknown, |(r, _)| *r)
    }
}

/// Where an experience orb comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OrbOrigin {
    /// What made it.
    pub reason: OrbReason,
    /// Who caused it.
    pub trigger: Option<Uuid>,
    /// Entity it came out of.
    pub source: Option<Uuid>,
}

const ORIGIN_KEY: &str = "Paper.ExpData";

impl OrbOrigin {
    pub(crate) fn save(&self, tag: &mut Compound) {
        let mut t = Compound::new();
        for (key, id) in [("source", self.source), ("trigger", self.trigger)] {
            if let Some(id) = id {
                t.insert(key.into(), crate::item_nbt::uuid_tag(&id));
            }
        }
        t.insert("reason".into(), Tag::from(self.reason.name()));
        tag.insert(ORIGIN_KEY.into(), Tag::Compound(t));
    }

    pub(crate) fn load(tag: &Compound) -> Self {
        let Some(t) = tag.get(ORIGIN_KEY).and_then(Tag::as_compound) else {
            return Self::default();
        };
        let id = |key| t.get(key).and_then(crate::item_nbt::uuid_from_tag);
        Self {
            reason: t
                .get("reason")
                .and_then(Tag::as_str)
                .map_or(OrbReason::Unknown, OrbReason::of),
            trigger: id("trigger"),
            source: id("source"),
        }
    }
}

/// Experience that becomes orbs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Award {
    /// Where the orbs appear.
    pub pos: Vec3,
    /// Rough direction they fly in.
    pub way: Vec3,
    /// Experience points.
    pub amount: i32,
    /// One orb holds everything.
    pub whole: bool,
    /// What it is for.
    pub reason: OrbReason,
    /// Entity that caused it.
    pub trigger: Option<i32>,
    /// Entity it comes out of.
    pub source: Option<Uuid>,
}

impl Award {
    /// Experience at a point without a known cause.
    pub fn new(pos: Vec3, amount: i32, reason: OrbReason) -> Self {
        Self {
            pos,
            way: Vec3::ZERO,
            amount,
            whole: false,
            reason,
            trigger: None,
            source: None,
        }
    }

    /// Names who caused it and what it comes out of.
    pub fn by(mut self, trigger: Option<i32>, source: Option<Uuid>) -> Self {
        self.trigger = trigger;
        self.source = source;
        self
    }

    /// Keeps everything in one orb.
    pub fn whole(mut self) -> Self {
        self.whole = true;
        self
    }

    /// Takes the value and count of the next orb.
    pub fn next_orb(&mut self) -> Option<(i32, i32)> {
        // A huge amount comes in orbs that count many times.
        const MANY: i32 = 256;
        if self.amount <= 0 {
            return None;
        }
        let value = if self.whole {
            self.amount
        } else {
            orb_value(self.amount)
        };
        let count = (self.amount / value / MANY).max(1);
        self.amount -= value * count;
        Some((value, count))
    }
}

/// State of an experience orb.
#[derive(Debug, Clone)]
pub struct OrbData {
    /// Experience points of one orb.
    pub value: i32,
    /// Merged orbs.
    pub count: i32,
    /// Ticks lived.
    pub age: i32,
    /// Hit points.
    pub health: i32,
    /// Where it comes from.
    pub origin: OrbOrigin,
    /// The player it flies to.
    pub follows: Option<i32>,
}

fn orb_type() -> &'static EntityTypeInfo {
    static T: OnceLock<&'static EntityTypeInfo> = OnceLock::new();
    T.get_or_init(|| entities::by_name("minecraft:experience_orb").expect("orb type"))
}

/// Orb size for an amount.
pub fn orb_value(max: i32) -> i32 {
    for v in [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3] {
        if max >= v {
            return v;
        }
    }
    1
}

/// New orb at a position with the vanilla random toss.
pub fn new_orb(id: i32, pos: Vec3, roughly: Vec3, value: i32, mut rng: Rng) -> Entity<Infallible> {
    let yaw = rng.next_float() * 360.0;
    let mut vel = Vec3::new(
        (rng.next_double() * 0.2 - 0.1) * 2.0,
        rng.next_double() * 0.2 * 2.0,
        (rng.next_double() * 0.2 - 0.1) * 2.0,
    );
    let dot = roughly.x * vel.x + roughly.y * vel.y + roughly.z * vel.z;
    let start = if roughly.length_sqr() > 0.0 {
        if dot < 0.0 {
            vel = vel * -1.0;
        }
        pos + roughly.normalize() * 0.25
    } else {
        pos
    };
    let mut e = Entity::new(
        orb_type(),
        id,
        start,
        rng,
        Body::Orb(OrbData {
            value,
            count: 1,
            age: 0,
            health: 5,
            origin: OrbOrigin::default(),
            follows: None,
        }),
    );
    e.yaw = yaw;
    e.vel = vel;
    e.meta.init(DATA_VALUE.index, MetaValue::Int(value));
    e
}

impl<P> Entity<P> {
    /// Orb data.
    pub fn orb(&self) -> Option<&OrbData> {
        match &self.body {
            Body::Orb(o) => Some(o),
            _ => None,
        }
    }

    /// Mutable orb data.
    pub fn orb_mut(&mut self) -> Option<&mut OrbData> {
        match &mut self.body {
            Body::Orb(o) => Some(o),
            _ => None,
        }
    }

    // The player to fly to after plugins saw a new one.
    fn followed(&mut self, level: &impl Level) -> Option<NearPlayer> {
        let old = self.orb().and_then(|o| o.follows);
        let kept = old
            .and_then(|id| level.player(id))
            .filter(|p| !level.spectator(p.id))
            .filter(|p| p.pos.distance_sqr(self.pos) <= REACH * REACH);
        let next = kept.or_else(|| level.nearest_player(self.pos, REACH));
        let new = next.as_ref().map(|p| p.id);
        if new == old {
            return next;
        }
        let mut to = new;
        if listening_target() {
            let why = match new {
                Some(_) => reason::CLOSEST_PLAYER,
                None => reason::FORGOT_TARGET,
            };
            let who = new.and_then(|id| Who::at(level, id));
            // A cancelled choice leaves the orb where it is.
            to = target_who(Who::of(self), who, why)?;
        }
        if let Some(o) = self.orb_mut() {
            o.follows = to;
        }
        to.and_then(|id| level.player(id))
    }

    /// One orb tick, movement and aging. Merging and pickup are done by the game.
    pub fn tick_orb(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.age += 1;
        self.tick_burn(level, fx);
        if self.removed {
            return;
        }
        self.base_fluids(level);
        self.start_way();
        let b = self.bbox();
        let colliding = !self.no_collision(level, &b);
        if self.eyes_in_water(level) {
            let v = self.vel;
            self.vel = Vec3::new(
                v.x * 0.99f32 as f64,
                (v.y + 5.0e-4f32 as f64).min(0.06f32 as f64),
                v.z * 0.99f32 as f64,
            );
        } else if !colliding {
            self.apply_gravity();
        }
        let [x, y, z] = self.pos.to_array().map(mth::floor);
        if blocks::fluid(level.block(x, y, z)) == Fluid::Lava {
            self.needs_sync = true;
            let (a, b) = (self.rng.next_float(), self.rng.next_float());
            let (c, d) = (self.rng.next_float(), self.rng.next_float());
            self.vel = Vec3::new(
                ((a - b) * 0.2f32) as f64,
                0.2f32 as f64,
                ((c - d) * 0.2f32) as f64,
            );
        }
        let mut following = false;
        if let Some(p) = self.followed(level) {
            following = true;
            let delta = Vec3::new(
                p.pos.x - self.pos.x,
                p.pos.y + p.eye_height / 2.0 - self.pos.y,
                p.pos.z - self.pos.z,
            );
            let power = 1.0 - delta.length() / 8.0;
            self.vel = self.vel + delta.normalize() * (power * power * 0.1);
        }
        if !following && colliding {
            let next = self.bbox().move_by(self.vel);
            if !self.no_collision(level, &next) {
                let mid = (b.min.y + b.max.y) / 2.0;
                self.move_towards_closest_space(level, self.pos.x, mid, self.pos.z);
                self.needs_sync = true;
            }
        }
        let fall_speed = self.vel.y;
        let (_, landed) = self.move_self(level, self.vel, 0.0, false);
        let landed = self.count_landing(landed, level.tick());
        self.landing_events(level, landed, fx);
        let mut friction = 0.98f32;
        if self.on_ground {
            let p = self.on_pos(0.999999);
            friction *= blocks::movement(level.block(p[0], p[1], p[2])).friction;
        }
        self.vel = self.vel * friction as f64;
        if self.vertical_collision && self.on_ground && fall_speed < -0.03 {
            self.vel.y = -fall_speed * 0.4;
        }
        if self.moved_block() {
            self.needs_sync = true;
        }
        let expired = match self.orb_mut() {
            Some(o) => {
                o.age += 1;
                o.age >= ORB_LIFETIME
            }
            None => false,
        };
        if crate::void_damage::below_world(self.dim, self.pos.y) {
            self.remove(Gone::OutOfWorld, fx);
        } else if expired {
            self.remove(Gone::Despawn, fx);
        }
    }

    fn moved_block(&self) -> bool {
        mth::floor(self.old_pos.x) != mth::floor(self.pos.x)
            || mth::floor(self.old_pos.y) != mth::floor(self.pos.y)
            || mth::floor(self.old_pos.z) != mth::floor(self.pos.z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_huge_amount_comes_in_few_orbs_that_keep_every_point() {
        for amount in [1, 77, 5000, 1_000_000, i32::MAX] {
            let mut award = Award::new(Vec3::ZERO, amount, OrbReason::Unknown);
            let orbs: Vec<_> = std::iter::from_fn(|| award.next_orb()).collect();
            let points = |o: &(i32, i32)| i64::from(o.0) * i64::from(o.1);
            assert_eq!(orbs.iter().map(points).sum::<i64>(), i64::from(amount));
            assert!(orbs.len() < 3000, "{} orbs", orbs.len());
            assert!(amount > 5000 || orbs.iter().all(|o| o.1 == 1));
        }
    }

    #[test]
    fn orb_sizes() {
        assert_eq!(orb_value(1), 1);
        assert_eq!(orb_value(5), 3);
        assert_eq!(orb_value(100), 73);
        assert_eq!(orb_value(100000), 2477);
    }
}
