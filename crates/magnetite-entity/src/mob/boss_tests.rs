// Unit tests of the heads, the flight and the armour of withers.

use super::{BREAK_DELAY, WITHER_CHARGE, bounces_off};
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level, NearEntity, NearPlayer, spawned};
use crate::math::{Aabb, Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::size::Size;
use magnetite_data::entity_data::wither_skull::DATA_DANGEROUS;
use magnetite_protocol::types::MetaValue;
use std::cell::Cell;

const COW: i32 = 30;
const PIG: i32 = 31;

// Open air over a floor with animals at some places.
struct Sky {
    now: Cell<u64>,
    prey: Vec<(i32, &'static str, Vec3)>,
}

impl Sky {
    fn new(prey: Vec<(i32, &'static str, Vec3)>) -> Self {
        Self {
            now: Cell::new(0),
            prey,
        }
    }
}

impl BlockView for Sky {
    fn block(&self, _x: i32, y: i32, _z: i32) -> u32 {
        u32::from(y < 0)
    }
}

impl Level for Sky {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn difficulty(&self) -> u8 {
        2
    }
    fn nearest_player(&self, _pos: Vec3, _range: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _id: i32) -> Option<NearPlayer> {
        None
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.entity(id).map(|n| NearPlayer {
            id,
            pos: n.pos,
            eye_height: 1.0,
            attackable: true,
        })
    }
    fn entity(&self, id: i32) -> Option<NearEntity> {
        let (id, name, pos) = *self.prey.iter().find(|p| p.0 == id)?;
        let kind = magnetite_data::entities::by_name(name)?;
        Some(NearEntity {
            id,
            kind: kind.id,
            size: Size::of(kind),
            pos,
            alive: true,
            attackable: true,
            is_player: false,
            love: false,
            adult: true,
        })
    }
    fn entities_near(&self, area: &Aabb, out: &mut Vec<NearEntity>) {
        let all = self.prey.iter().filter_map(|p| self.entity(p.0));
        out.extend(all.filter(|n| n.bbox().intersects(area)));
    }
}

fn wither(y: f64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name("minecraft:wither").expect("a type");
    let at = Vec3::new(0.5, y, 0.5);
    spawned(new_mob(7, kind, at, Rng::new(5)).expect("a wither"))
}

fn step(e: &mut Entity<()>, w: &Sky, fx: &mut Vec<Effect>) {
    w.now.set(w.now.get() + 1);
    e.tick_mob(w, fx);
}

// The skulls that flew and how many of them were blue.
fn skulls(fx: &[Effect]) -> (usize, usize) {
    let skull =
        |f: &&Effect| matches!(f, Effect::Spawn(s) if s.kind.name == "minecraft:wither_skull");
    let blue = |f: &&Effect| match f {
        Effect::Spawn(s) => s.meta.get(DATA_DANGEROUS.index) == Some(&MetaValue::Boolean(true)),
        _ => false,
    };
    let all = fx.iter().filter(skull);
    (all.clone().count(), all.filter(blue).count())
}

#[test]
fn every_head_finds_prey_and_leaves_its_friends_alone() {
    let w = Sky::new(vec![
        (COW, "minecraft:cow", Vec3::new(8.5, 0.0, 0.5)),
        (PIG, "minecraft:wither_skeleton", Vec3::new(3.5, 0.0, 0.5)),
    ]);
    let mut e = wither(5.0);
    let mut fx = Vec::new();
    for _ in 0..100 {
        step(&mut e, &w, &mut fx);
    }
    assert_eq!(e.m().x.target, Some(COW));
    for head in 0..3 {
        assert_eq!(e.head_target(head), Some(COW), "head {head}");
    }
    let (all, _) = skulls(&fx);
    assert!((4..=9).contains(&all), "{all} skulls");
    assert!(e.pos.x > 2.0, "it flies at its prey");
}

#[test]
fn side_heads_have_their_own_targets_and_lose_them() {
    let mut w = Sky::new(vec![
        (COW, "minecraft:cow", Vec3::new(8.5, 0.0, 0.5)),
        (PIG, "minecraft:pig", Vec3::new(0.5, 0.0, 9.5)),
    ]);
    let mut seen = [false; 2];
    for seed in 0..12 {
        let mut e = wither(5.0);
        e.rng = Rng::new(seed);
        let mut fx = Vec::new();
        for _ in 0..40 {
            step(&mut e, &w, &mut fx);
        }
        let (a, b) = (e.head_target(1), e.head_target(2));
        seen[usize::from(a != b)] = true;
    }
    assert!(seen[1], "two heads pick for themselves");
    let mut e = wither(5.0);
    let mut fx = Vec::new();
    for _ in 0..30 {
        step(&mut e, &w, &mut fx);
    }
    w.prey.clear();
    for _ in 0..70 {
        step(&mut e, &w, &mut fx);
    }
    assert_eq!((0..3).find_map(|h| e.head_target(h)), None);
}

#[test]
fn bored_heads_shoot_blue_skulls() {
    let w = Sky::new(Vec::new());
    let mut e = wither(5.0);
    let mut fx = Vec::new();
    for _ in 0..600 {
        step(&mut e, &w, &mut fx);
    }
    let (all, blue) = skulls(&fx);
    assert!(all >= 2 && all == blue, "{blue} of {all} are blue");
}

#[test]
fn it_hovers_high_until_it_is_half_dead() {
    let w = Sky::new(vec![(COW, "minecraft:cow", Vec3::new(1.5, 0.0, 0.5))]);
    let mut e = wither(1.0);
    let mut fx = Vec::new();
    for _ in 0..80 {
        step(&mut e, &w, &mut fx);
    }
    assert!(e.pos.y > 4.0, "it is at {}", e.pos.y);
    e.set_health(100.0);
    for _ in 0..200 {
        step(&mut e, &w, &mut fx);
    }
    assert!(e.pos.y < 2.0, "it is at {}", e.pos.y);
}

#[test]
fn it_charges_before_it_moves() {
    let w = Sky::new(vec![(COW, "minecraft:cow", Vec3::new(8.5, 0.0, 0.5))]);
    let mut e = wither(0.0);
    e.charge_wither();
    let mut fx = Vec::new();
    for _ in 0..WITHER_CHARGE - 1 {
        step(&mut e, &w, &mut fx);
    }
    assert!(e.wither_charging());
    assert_eq!(skulls(&fx).0, 0);
    assert!((e.pos.x - 0.5).abs() < 0.01);
    let blast = |fx: &[Effect]| fx.iter().any(|f| matches!(f, Effect::Explode(_)));
    assert!(!blast(&fx));
    step(&mut e, &w, &mut fx);
    assert!(blast(&fx) && !e.wither_charging());
    let m = e.m();
    assert_eq!(m.health, m.max_health);
}

#[test]
fn a_hit_breaks_blocks_once_after_a_while() {
    let w = Sky::new(Vec::new());
    let mut e = wither(0.0);
    let mut fx = Vec::new();
    let breaks = |fx: &[Effect]| {
        fx.iter()
            .filter_map(|f| match f {
                Effect::Game(GameOp::BreakBlocks { area, .. }) => Some(*area),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for t in 1..=BREAK_DELAY {
        // More hits do not put it off.
        e.hurt(&DamageSource::mob_attack(9, e.pos), 1.0, t as u64, &mut fx);
        assert!(breaks(&fx).is_empty());
        step(&mut e, &w, &mut fx);
    }
    let found = breaks(&fx);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].max.y - found[0].min.y, 3.0);
    assert_eq!(found[0].min.y, e.pos.y.floor(), "the ground stays");
}

#[test]
fn only_some_projectiles_bounce_off() {
    let of = |name: &str| DamageSource::projectile(name, Some(9), false, Vec3::ZERO);
    for name in [
        "minecraft:arrow",
        "minecraft:trident",
        "minecraft:wind_charge",
    ] {
        assert!(bounces_off(&of(name)), "{name}");
    }
    assert!(!bounces_off(&of("minecraft:fireball")));
    let hurts = |src: DamageSource, health: f32| {
        let mut e = wither(5.0);
        e.set_health(health);
        e.hurt(&src, 1.0, 60, &mut Vec::new())
    };
    let me = wither(5.0).id;
    let bite = |id: i32| DamageSource::mob_attack(id, Vec3::ZERO);
    assert!(hurts(of("minecraft:arrow"), 200.0));
    assert!(!hurts(of("minecraft:arrow"), 100.0), "half dead");
    assert!(!hurts(bite(me), 100.0), "its own hit");
    assert!(hurts(bite(9), 100.0));
}
