// Unit tests of guardians and elder guardians.

use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearPlayer, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::BlockView;
use magnetite_data::blocks::default_state;
use magnetite_data::entity_data::guardian::{DATA_ID_ATTACK_TARGET, DATA_ID_MOVING};
use magnetite_nbt::Compound;
use magnetite_protocol::types::MetaValue;
use std::cell::Cell;

const PLAYER: i32 = 30;

// Water everywhere.
struct Sea {
    water: u32,
    now: Cell<u64>,
    player: Option<Vec3>,
}

impl Sea {
    fn new(player: Option<Vec3>) -> Self {
        Self {
            water: default_state("water").expect("water"),
            now: Cell::new(0),
            player,
        }
    }
}

impl BlockView for Sea {
    fn block(&self, _x: i32, _y: i32, _z: i32) -> u32 {
        self.water
    }
}

impl Level for Sea {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, pos: Vec3, range: f64) -> Option<NearPlayer> {
        self.player(PLAYER)
            .filter(|p| p.pos.distance_sqr(pos) <= range * range)
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.player.filter(|_| id == PLAYER).map(|pos| NearPlayer {
            id,
            pos,
            eye_height: 1.62,
            attackable: true,
        })
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.player(id)
    }
}

fn swimmer(name: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).expect("a type");
    let at = Vec3::new(0.5, 40.0, 0.5);
    let mut e = spawned(new_mob(7, kind, at, Rng::new(5)).expect("a mob"));
    e.in_water = true;
    e
}

fn step(e: &mut Entity<()>, w: &Sea, fx: &mut Vec<Effect>) {
    w.now.set(w.now.get() + 1);
    e.tick_mob(w, fx);
}

fn beam(e: &Entity<()>) -> Option<i32> {
    match e.meta.get(DATA_ID_ATTACK_TARGET.index) {
        Some(MetaValue::Int(id)) if *id != 0 => Some(*id),
        _ => None,
    }
}

// Ticks until the beam starts and until it hits.
fn laser(name: &str) -> (u32, u32, Vec<Effect>) {
    let w = Sea::new(Some(Vec3::new(8.5, 40.0, 0.5)));
    let mut e = swimmer(name);
    e.m().x.target = Some(PLAYER);
    let (mut starts, mut hits) = (0, 0);
    let mut fx = Vec::new();
    for t in 1..=120 {
        if e.m().x.target.is_none() {
            break;
        }
        fx.clear();
        step(&mut e, &w, &mut fx);
        if starts == 0 && beam(&e) == Some(PLAYER) {
            starts = t;
        }
        if fx.iter().any(|f| matches!(f, Effect::Hurt { .. })) {
            hits = t;
            break;
        }
    }
    (starts, hits, fx)
}

#[test]
fn a_guardian_charges_its_beam_before_it_hits() {
    let (starts, hits, fx) = laser("minecraft:guardian");
    assert!(starts > 0);
    assert_eq!(hits - starts, 80);
    let magic = fx.iter().find_map(|f| match f {
        Effect::Hurt {
            target: PLAYER,
            src,
            amount,
        } => Some((src.kind, *amount)),
        _ => None,
    });
    let kind = DamageSource::kind_of("minecraft:indirect_magic");
    assert_eq!(magic, Some((kind, 1.0)));
    let bite = fx.iter().any(|f| {
        matches!(f, Effect::Game(GameOp::Melee { target: PLAYER, damage, .. }) if *damage == 6.0)
    });
    assert!(bite, "the strike itself follows");
}

#[test]
fn an_elder_charges_faster_and_hits_harder() {
    let (starts, hits, fx) = laser("minecraft:elder_guardian");
    assert_eq!(hits - starts, 60);
    let magic = fx
        .iter()
        .any(|f| matches!(f, Effect::Hurt { amount, .. } if *amount == 3.0));
    assert!(magic);
}

#[test]
fn a_guardian_lets_a_close_target_go() {
    let w = Sea::new(Some(Vec3::new(2.5, 40.0, 0.5)));
    let mut e = swimmer("minecraft:guardian");
    e.m().x.target = Some(PLAYER);
    let mut fx = Vec::new();
    for _ in 0..4 {
        step(&mut e, &w, &mut fx);
    }
    assert_eq!(e.m().x.target, None, "the spikes are enough");
    assert_eq!(beam(&e), None);
    // An elder fires at any distance.
    let mut e = swimmer("minecraft:elder_guardian");
    e.m().x.target = Some(PLAYER);
    for _ in 0..4 {
        step(&mut e, &w, &mut fx);
    }
    assert_eq!(e.m().x.target, Some(PLAYER));
}

#[test]
fn an_elder_returns_to_its_home() {
    let w = Sea::new(None);
    let mut e = swimmer("minecraft:elder_guardian");
    let mut fx = Vec::new();
    step(&mut e, &w, &mut fx);
    assert_eq!(e.lair_home(), Some(([0, 40, 0], 16)));
    let mut tag = Compound::default();
    e.save_lair(&mut tag);
    let mut other = swimmer("minecraft:elder_guardian");
    other.load_lair(&tag);
    assert_eq!(other.lair_home(), e.lair_home());
    e.pos = Vec3::new(40.5, 40.0, 0.5);
    let mut moved = false;
    for _ in 0..600 {
        step(&mut e, &w, &mut fx);
        moved |= e.meta.get(DATA_ID_MOVING.index) == Some(&MetaValue::Boolean(true));
    }
    assert!(moved, "it shows that it swims");
    assert!(e.pos.x < 24.0, "it is at {}", e.pos.x);
}

#[test]
fn the_spikes_prick_only_what_touches_them() {
    let mut e = swimmer("minecraft:guardian");
    let pricks = |fx: &[Effect]| {
        fx.iter()
            .any(|f| matches!(f, Effect::Hurt { target: 9, amount, .. } if *amount == 2.0))
    };
    let mut fx = Vec::new();
    e.hurt(&DamageSource::mob_attack(9, e.pos), 1.0, 1, &mut fx);
    assert!(pricks(&fx));
    fx.clear();
    let arrow = DamageSource::projectile("minecraft:arrow", Some(9), false, e.pos).dealt_by(12);
    e.hurt(&arrow, 1.0, 40, &mut fx);
    assert!(!pricks(&fx), "an arrow feels nothing");
    e.meta.set(DATA_ID_MOVING.index, MetaValue::Boolean(true));
    e.hurt(&DamageSource::mob_attack(9, e.pos), 1.0, 80, &mut fx);
    assert!(!pricks(&fx), "it draws the spikes in to swim");
}
