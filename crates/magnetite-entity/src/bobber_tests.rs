// Unit tests of the fishing bobber.

use super::*;
use crate::entity::{NearEntity, NearPlayer, spawned};
use crate::math::Aabb;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::fake;
use crate::size::Size;
use magnetite_data::blocks::default_state;
use magnetite_data::registries::PARTICLE_TYPE;
use magnetite_protocol::{Decode, read_varint};
use std::cell::Cell;

const ANGLER: i32 = 1;

// A world with an angler and maybe something to catch.
struct Pond {
    blocks: TestWorld,
    rod: Cell<bool>,
    near: Cell<Option<NearEntity>>,
}

impl BlockView for Pond {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Pond {
    fn tick(&self) -> u64 {
        0
    }
    fn nearest_player(&self, _pos: Vec3, _range: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, id: i32) -> Option<NearPlayer> {
        (id == ANGLER).then_some(NearPlayer {
            id,
            pos: Vec3::new(0.5, 66.0, 0.5),
            eye_height: 1.62,
            attackable: true,
        })
    }
    fn holds(&self, _id: i32, test: &dyn Fn(i32) -> bool) -> bool {
        self.rod.get() && test(ITEM.id("fishing_rod").expect("a rod") as i32)
    }
    fn entity(&self, id: i32) -> Option<NearEntity> {
        self.near.get().filter(|n| n.id == id)
    }
    fn entities_near(&self, area: &Aabb, out: &mut Vec<NearEntity>) {
        out.extend(self.near.get().filter(|n| n.bbox().intersects(area)));
    }
}

// A lake with water at heights 60 to 63 within a distance of the center.
fn lake(reach: i32) -> Pond {
    let mut blocks = TestWorld::default();
    let (water, stone) = (default_state("water"), default_state("stone"));
    for (x, z) in (-20..=20i32).flat_map(|x| (-20..=20i32).map(move |z| (x, z))) {
        let wet = x.abs() <= reach && z.abs() <= reach;
        for y in 59..=63 {
            let state = if wet && y > 59 { water } else { stone };
            blocks.blocks.insert([x, y, z], state.expect("a block"));
        }
    }
    Pond {
        blocks,
        rod: Cell::new(true),
        near: Cell::new(None),
    }
}

fn cast(at: Vec3) -> Entity<()> {
    let mut e: Entity<()> = spawned(new_bobber(12, ANGLER, at, 0.0, 90.0, 0, 0));
    e.pos = at;
    e.vel = Vec3::new(0.0, -0.1, 0.0);
    e
}

fn run(e: &mut Entity<()>, pond: &Pond, ticks: i32) -> Vec<Effect> {
    let mut fx = Vec::new();
    for _ in 0..ticks {
        e.tick_thing(pond, &mut fx);
    }
    fx
}

fn state(e: &Entity<()>) -> BobberState {
    e.bobber_data().expect("a bobber").state
}

fn near(id: i32, kind: &str, at: Vec3) -> NearEntity {
    let kind = magnetite_data::entities::by_name(kind).expect("an entity type");
    NearEntity {
        id,
        kind: kind.id,
        size: Size::of(kind),
        pos: at,
        alive: true,
        attackable: true,
        is_player: false,
        love: false,
        adult: true,
    }
}

fn reel(e: &mut Entity<()>, fx: &mut Vec<Effect>) -> Reel {
    let by = Angler {
        id: ANGLER,
        pos: Vec3::new(0.5, 66.0, 0.5),
        hand: 0,
        rod: ItemStack::empty(),
        luck: 0.0,
    };
    e.reel_in(&by, fx)
}

// How often a kind of particle was shown.
fn shown(fx: &[Effect], name: &str) -> usize {
    let want = PARTICLE_TYPE.id(name).expect("a particle") as i32;
    let particle = |f: &&Effect| {
        let Effect::Sound { packet, .. } = f else {
            return false;
        };
        let mut r = packet.as_slice();
        read_varint(&mut r).is_ok_and(|id| id == LevelParticles::ID)
            && LevelParticles::decode(&mut r).is_ok_and(|p| p.particle.kind == want)
    };
    fx.iter().filter(particle).count()
}

#[test]
fn a_fish_comes_with_a_trail_and_bites() {
    fake::clear_answers();
    let pond = lake(8);
    let mut e = cast(Vec3::new(0.5, 64.2, 0.5));
    run(&mut e, &pond, 20);
    assert_eq!(state(&e), BobberState::Bobbing);
    let b = e.bobber_data_mut().expect("a bobber");
    b.set_wait_time(70);
    b.api.lure_time = (40, 40);
    let mut fx = Vec::new();
    while e.bobber_data().is_some_and(|b| b.nibble <= 0) {
        e.tick_thing(&pond, &mut fx);
        assert!(e.thing().is_some_and(|t| t.age < 2000), "no bite");
    }
    assert!(shown(&fx, "minecraft:splash") > 0, "fish show up first");
    assert!(shown(&fx, "minecraft:fishing") > 20, "then one swims up");
    assert!(e.vel.y < -0.1, "the bite pulls the bobber down");
    let caught = reel(&mut e, &mut fx);
    assert_eq!(caught.wear, 1);
    assert!(!caught.catch.expect("a catch").is_empty());
    let left = fx.len();
    let again = reel(&mut e, &mut fx);
    assert!(again.catch.is_none() && again.wear == 0, "one catch a bite");
    assert_eq!(fx.len(), left);
}

#[test]
fn only_open_water_holds_treasure() {
    for (reach, open) in [(8, true), (1, false)] {
        let pond = lake(reach);
        let mut e = cast(Vec3::new(0.5, 64.2, 0.5));
        run(&mut e, &pond, 20);
        let b = e.bobber_data_mut().expect("a bobber");
        assert!(b.open_water, "nothing is lured yet");
        b.set_bite_time(90);
        run(&mut e, &pond, 5);
        assert_eq!(e.bobber_data().map(|b| b.open_water), Some(open));
        assert_eq!(e.loot_entity().open_water, Some(open));
    }
}

#[test]
fn a_bobber_holds_on_to_items_and_mobs() {
    for (kind, wear) in [("minecraft:item", 3), ("minecraft:cow", 5)] {
        let pond = lake(8);
        pond.near
            .set(Some(near(40, kind, Vec3::new(0.5, 67.0, 0.5))));
        let mut e = cast(Vec3::new(0.5, 69.0, 0.5));
        e.vel = Vec3::new(0.0, -0.4, 0.0);
        if let Some(t) = e.thing_mut() {
            t.age = 30;
        }
        run(&mut e, &pond, 8);
        assert_eq!(state(&e), BobberState::Hooked, "{kind}");
        let mut fx = Vec::new();
        assert_eq!(reel(&mut e, &mut fx).wear, wear, "{kind}");
        let pulled = |f: &Effect| matches!(f, Effect::Push { target: 40, .. });
        assert!(fx.iter().any(pulled));
        assert!(e.removed);
    }
}

#[test]
fn a_bobber_lets_go_of_what_is_gone() {
    let pond = lake(8);
    let cow = near(40, "minecraft:cow", Vec3::new(0.5, 66.0, 0.5));
    pond.near.set(Some(cow));
    let mut e = cast(Vec3::new(0.5, 70.0, 0.5));
    e.hook_entity(Some(Hooked {
        id: 40,
        item: false,
    }));
    run(&mut e, &pond, 2);
    assert_eq!(state(&e), BobberState::Hooked);
    let top = cow.pos.y + f64::from(cow.size.height) * 0.8;
    assert!((e.pos.y - top).abs() < 1.0e-6);
    pond.near.set(None);
    run(&mut e, &pond, 1);
    assert_eq!(state(&e), BobberState::Flying);
}

#[test]
fn a_bobber_on_the_ground_wears_the_rod_more() {
    let pond = lake(0);
    let mut e = cast(Vec3::new(5.5, 64.5, 5.5));
    let mut fx = Vec::new();
    while !e.on_ground {
        e.tick_thing(&pond, &mut fx);
        assert!(e.thing().is_some_and(|t| t.age < 60), "it never landed");
    }
    let landed =
        |f: &&Effect| matches!(f, Effect::GameEvent(g) if g.event == GameEvent::ProjectileLand);
    assert!(fx.iter().any(|f| landed(&f)));
    assert!(fx.iter().any(|f| matches!(f, Effect::BlockHit { .. })));
    assert_eq!(reel(&mut e, &mut fx).wear, 2);
}

#[test]
fn a_bobber_needs_a_rod() {
    let pond = lake(8);
    let mut e = cast(Vec3::new(0.5, 70.0, 0.5));
    run(&mut e, &pond, 1);
    assert!(!e.removed);
    pond.rod.set(false);
    run(&mut e, &pond, 1);
    assert!(e.removed);
}

#[test]
fn a_cast_rod_is_heard_once() {
    let pond = lake(3);
    let mut e = cast(Vec3::new(0.5, 66.0, 0.5));
    let fx = run(&mut e, &pond, 6);
    let shots = fx.iter().filter(
        |f| matches!(f, Effect::GameEvent(g) if g.event == crate::gameevent::GameEvent::ProjectileShoot),
    );
    assert_eq!(shots.count(), 1);
}
