// A small world for the tests of animals.

use super::herd::{HerdOp, Links, Traveller};
use super::new_mob;
use crate::entity::{Effect, Entity, GameOp, Level, NearEntity, NearPlayer, kind_name, spawned};
use crate::math::{Aabb, Rng, Vec3};
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use magnetite_data::blocks;
use magnetite_protocol::types::MetaValue;
use std::cell::Cell;
use std::collections::HashMap;

/// The animal under test.
pub(super) const ME: i32 = 7;
/// Where it starts.
pub(super) const HOME: Vec3 = Vec3::new(0.5, 0.0, 0.5);

/// A flat meadow with others on it.
#[derive(Default)]
pub(super) struct Meadow {
    pub blocks: TestWorld,
    pub now: Cell<u64>,
    pub crowd: Vec<NearEntity>,
    pub herd: HashMap<i32, Traveller>,
    pub hosts: Vec<i32>,
    pub storm: bool,
    // Water up to this height.
    pub sea: i32,
    pub wet: bool,
    /// Squared distance to the closest player.
    pub player_at: Option<f64>,
    /// Sizes of slimes.
    pub sizes: HashMap<i32, i32>,
}

impl BlockView for Meadow {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        match self.blocks.block(x, y, z) {
            0 if self.wet && y < self.sea => blocks::default_state("water").expect("water"),
            s => s,
        }
    }
}

impl Level for Meadow {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        let close = |n: &&NearEntity| n.is_player && n.pos.distance_sqr(pos) <= range * range;
        self.crowd.iter().find(close).map(seen)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        let it = self.crowd.iter().find(|n| n.id == id && n.is_player);
        it.map(seen)
    }
    fn entity(&self, id: i32) -> Option<NearEntity> {
        self.crowd.iter().find(|n| n.id == id).copied()
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.entity(id).filter(|n| n.alive).as_ref().map(seen)
    }
    fn entities_near(&self, area: &Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.crowd.iter().filter(|n| n.bbox().intersects(area)));
    }
    fn kind_of(&self, id: i32) -> Option<u32> {
        self.entity(id).map(|n| n.kind)
    }
    fn meta_of(&self, id: i32, _: u8) -> Option<MetaValue> {
        self.sizes.get(&id).map(|n| MetaValue::Int(*n))
    }
    fn traveller(&self, id: i32) -> Option<Traveller> {
        self.entity(id)?;
        Some(self.herd.get(&id).copied().unwrap_or_default())
    }
    fn carries_parrots(&self, id: i32) -> bool {
        self.hosts.contains(&id)
    }
    fn in_water(&self, id: i32) -> bool {
        let sea = f64::from(self.sea);
        self.wet && self.entity(id).is_some_and(|n| n.pos.y < sea)
    }
    fn nearest_spawner(&self, _: Vec3) -> Option<f64> {
        self.player_at
    }
    fn thundering(&self) -> bool {
        self.storm
    }
    fn raining(&self) -> bool {
        self.storm
    }
    fn mob_drops(&self) -> bool {
        true
    }
    fn mob_griefing(&self) -> bool {
        true
    }
    fn light_at(&self, _: i32, _: i32, _: i32) -> i32 {
        15
    }
}

fn seen(n: &NearEntity) -> NearPlayer {
    NearPlayer {
        id: n.id,
        pos: n.pos,
        eye_height: f64::from(n.size.eye),
        attackable: n.attackable,
    }
}

impl Meadow {
    /// Deep water everywhere.
    pub(super) fn sea() -> Self {
        Self {
            sea: 20,
            wet: true,
            ..Self::default()
        }
    }

    pub(super) fn with(mut self, crowd: Vec<NearEntity>) -> Self {
        self.crowd = crowd;
        self
    }

    pub(super) fn put(&mut self, p: [i32; 3], block: &str) {
        let state = blocks::default_state(block).expect("a block");
        self.blocks.blocks.insert(p, state);
    }

    pub(super) fn links(&mut self, id: i32, links: Links, leash: Option<i32>) {
        self.herd.insert(id, Traveller { links, leash });
    }
}

pub(super) fn near(id: i32, kind: &str, pos: Vec3) -> NearEntity {
    let kind = magnetite_data::entities::by_name(kind).expect("a type").id;
    NearEntity {
        id,
        kind,
        size: crate::Size::of_id(kind),
        pos,
        alive: true,
        attackable: true,
        is_player: kind_name(kind) == "minecraft:player",
        love: false,
        adult: true,
    }
}

pub(super) fn animal(name: &str, at: Vec3, seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).expect("a type");
    let mut e = spawned(new_mob(ME, kind, at, Rng::new(seed)).expect("a mob"));
    e.m().x.persistent = true;
    e.on_ground = true;
    e
}

pub(super) fn set(e: &mut Entity<()>, index: u8, value: MetaValue) {
    e.meta.set(index, value);
}

/// Runs an animal and returns what it did.
pub(super) fn live(e: &mut Entity<()>, w: &Meadow, ticks: u32) -> Vec<Effect> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        w.now.set(w.now.get() + 1);
        e.tick_mob(w, &mut fx);
    }
    fx
}

/// Runs an animal until something holds and returns the ticks it took.
pub(super) fn until(
    e: &mut Entity<()>,
    w: &Meadow,
    most: u32,
    fx: &mut Vec<Effect>,
    mut done: impl FnMut(&Entity<()>, &[Effect]) -> bool,
) -> Option<u32> {
    (1..=most).find(|_| {
        fx.extend(live(e, w, 1));
        done(e, fx)
    })
}

pub(super) fn herd_ops(fx: &[Effect]) -> Vec<HerdOp> {
    let op = |f: &Effect| match f {
        Effect::Game(GameOp::Herd(op)) => Some(*op),
        _ => None,
    };
    fx.iter().filter_map(op).collect()
}

/// How often a sound was heard.
pub(super) fn sounds(fx: &[Effect], name: &str) -> usize {
    let wanted = crate::sound::sound_packet(name, 0, Vec3::ZERO, 1.0, 1.0, 0);
    let wanted = wanted.unwrap_or_else(|| panic!("no sound {name}"));
    // Source, place, volume, pitch and seed follow the sound.
    let head = wanted.len() - 29;
    let same = |p: &[u8]| p.len() == wanted.len() && p[..head] == wanted[..head];
    fx.iter()
        .filter(|f| matches!(f, Effect::Sound { packet, .. } if same(packet)))
        .count()
}

pub(super) fn events(fx: &[Effect], event: i8) -> usize {
    let is = |f: &&Effect| match f {
        Effect::Tracking { packet, .. } => packet.last() == Some(&(event as u8)),
        _ => false,
    };
    fx.iter().filter(is).count()
}
