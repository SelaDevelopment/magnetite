use super::*;
use crate::entity::{Body, DamageSource, NearEntity};
use crate::math::{Aabb, Rng};
use crate::mob::new_mob;
use crate::physics::BlockView;
use std::cell::Cell;
use std::convert::Infallible;
use uuid::Uuid;

const PREY: i32 = 9;

// An empty sky with one target in it.
struct Sky {
    now: Cell<u64>,
    target: Vec3,
    is_player: bool,
    kin: Vec<NearEntity>,
}

impl Sky {
    fn new(is_player: bool) -> Self {
        Self {
            now: Cell::new(100),
            target: Vec3::new(6.0, 70.0, 0.0),
            is_player,
            kin: Vec::new(),
        }
    }

    fn prey(&self, id: i32) -> Option<NearPlayer> {
        (id == PREY).then_some(NearPlayer {
            id: PREY,
            pos: self.target,
            eye_height: 1.62,
            attackable: true,
        })
    }
}

impl BlockView for Sky {
    fn block(&self, _x: i32, _y: i32, _z: i32) -> u32 {
        0
    }
}

impl Level for Sky {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn game_time(&self) -> i64 {
        self.now.get() as i64
    }
    fn nearest_player(&self, _pos: Vec3, _range: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        self.prey(id).filter(|_| self.is_player)
    }
    fn living(&self, id: i32) -> Option<NearPlayer> {
        self.prey(id).filter(|_| !self.is_player)
    }
    fn uuid_of(&self, id: i32) -> Option<Uuid> {
        (id == PREY).then(|| Uuid::from_u128(9))
    }
    fn kind_of(&self, id: i32) -> Option<u32> {
        let name = "minecraft:skeleton";
        (id == PREY).then(|| magnetite_data::entities::by_name(name).map(|k| k.id))?
    }
    fn difficulty(&self) -> u8 {
        2
    }
    fn entities_near(&self, _area: &Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.kin.iter().cloned());
    }
}

fn mob(name: &str) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name(&format!("minecraft:{name}")).expect("type");
    new_mob(1, kind, Vec3::new(0.0, 70.0, 0.0), Rng::new(5)).expect("a mob")
}

// Runs some ticks and returns every effect.
fn run(e: &mut Entity<Infallible>, sky: &Sky, ticks: u32) -> Vec<Effect> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        sky.now.set(sky.now.get() + 1);
        e.tick_mob(sky, &mut fx);
    }
    fx
}

fn blows(fx: &[Effect]) -> usize {
    let blow = |f: &&Effect| matches!(f, Effect::Game(GameOp::Melee { target: PREY, .. }));
    fx.iter().filter(blow).count()
}

fn hit(e: &mut Entity<Infallible>, sky: &Sky, src: DamageSource) {
    e.hurt(&src, 1.0, sky.now.get(), &mut Vec::new());
}

#[test]
fn a_hurt_bee_chases_and_stings() {
    let sky = Sky::new(true);
    let mut e = mob("bee");
    hit(&mut e, &sky, DamageSource::player_attack(PREY, sky.target));
    let fx = run(&mut e, &sky, 200);
    assert!(blows(&fx) > 0, "it reached the player at {:?}", e.pos);
}

#[test]
fn a_bee_stings_only_once() {
    let sky = Sky::new(true);
    let mut e = mob("bee");
    hit(&mut e, &sky, DamageSource::player_attack(PREY, sky.target));
    run(&mut e, &sky, 40);
    let mut fx = Vec::new();
    e.lose_sting(PREY, true, 2, &mut fx);
    let poison = fx
        .iter()
        .any(|f| matches!(f, Effect::MobEffect(m) if m.spec.duration == 200));
    assert!(poison);
    assert!(e.has_stung());
    assert_eq!(e.m().x.target, None);
    // This seed lets the bee live on for a while.
    e.rng = Rng::new(9);
    assert_eq!(blows(&run(&mut e, &sky, 100)), 0);
    let tag = crate::nbt::entity_to_nbt(&e).expect("saved");
    let back = crate::nbt::entity_from_tag(&tag, 2).expect("loaded");
    let back: Entity<()> = crate::spawned(back);
    assert!(back.has_stung(), "a saved bee has no new sting");
}

#[test]
fn a_bee_without_its_sting_dies_in_time() {
    let sky = Sky::new(true);
    let mut e = mob("bee");
    e.lose_sting(PREY, true, 2, &mut Vec::new());
    run(&mut e, &sky, 1300);
    assert!(!e.is_alive() || e.removed);
}

#[test]
fn a_skeleton_strikes_back_at_a_skeleton() {
    let sky = Sky::new(false);
    let mut e = mob("skeleton");
    hit(&mut e, &sky, DamageSource::mob_attack(PREY, sky.target));
    run(&mut e, &sky, 4);
    assert_eq!(e.m().x.target, Some(PREY));
    let mut raider = mob("pillager");
    hit(
        &mut raider,
        &sky,
        DamageSource::mob_attack(PREY, sky.target),
    );
    run(&mut raider, &sky, 4);
    assert_eq!(raider.m().x.target, Some(PREY), "a skeleton is no raider");
}

#[test]
fn darts_fall_out_one_by_one() {
    let sky = Sky::new(true);
    let mut e = mob("cow");
    let slot = magnetite_data::entity_data::living_entity::DATA_ARROW_COUNT_ID.index;
    e.meta.set(slot, MetaValue::Int(2));
    assert!(matches!(e.body, Body::Mob(_)));
    run(&mut e, &sky, 559);
    assert_eq!(e.meta.get(slot), Some(&MetaValue::Int(2)));
    run(&mut e, &sky, 1);
    assert_eq!(e.meta.get(slot), Some(&MetaValue::Int(1)));
}
