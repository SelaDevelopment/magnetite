// Unit tests of homes and of mobs on a lead.

use crate::entity::{Effect, Entity, Level, NearPlayer, spawned};
use crate::leash::Holder;
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::BlockView;
use crate::physics::tests::TestWorld;
use crate::plugin_hooks::{fake, ids};
use std::cell::Cell;

// A flat world with a clock.
#[derive(Default)]
struct Plain {
    blocks: TestWorld,
    now: Cell<u64>,
}

impl BlockView for Plain {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.blocks.block(x, y, z)
    }
}

impl Level for Plain {
    fn tick(&self) -> u64 {
        self.now.get()
    }
    fn nearest_player(&self, _: Vec3, _: f64) -> Option<NearPlayer> {
        None
    }
    fn player(&self, _: i32) -> Option<NearPlayer> {
        None
    }
}

fn mob(kind: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(kind).expect("a kind");
    spawned(new_mob(7, kind, Vec3::new(0.5, 0.0, 0.5), Rng::new(11)).expect("a mob"))
}

fn holder(x: f64) -> Holder {
    Holder {
        pos: Vec3::new(x, 0.0, 0.5),
        yaw: 0.0,
        width: 0.6,
        height: 1.8,
        knot: false,
        id: 60,
        quad: false,
        motion: Vec3::ZERO,
    }
}

// How far a led mob is from its holder after some ticks.
fn gap_after(kind: &str, x: f64, ticks: usize) -> f64 {
    let w = Plain::default();
    let mut e = mob(kind);
    let mut fx = Vec::new();
    e.leash_to(60, &mut fx);
    for _ in 0..ticks {
        w.now.set(w.now.get() + 1);
        e.tick_mob(&w, &mut fx);
        e.tick_leash(Some(holder(x)), &w, &mut fx);
        assert!(e.leash.is_some(), "still tied");
    }
    (e.pos - Vec3::new(x, 0.0, 0.5)).length()
}

#[test]
fn led_animals_walk_up_to_their_holder() {
    for kind in ["cow", "pig", "llama"] {
        let gap = gap_after(kind, 5.0, 100);
        assert!(gap < 3.0, "{kind} stayed {gap} away");
    }
    let start = Vec3::new(5.0, 0.0, 0.5) - Vec3::new(0.5, 0.0, 0.5);
    let moved = gap_after("llama", 5.0, 12);
    assert!(moved < start.length(), "llamas set off at once");
}

#[test]
fn allays_do_not_follow_their_lead() {
    let w = Plain::default();
    let mut e = mob("allay");
    let mut fx = Vec::new();
    e.on_ground = true;
    e.tick_leash(Some(holder(5.0)), &w, &mut fx);
    assert!(e.mob().expect("a mob").nav.is_done(), "it plans no way");
    let mut cow = mob("cow");
    cow.on_ground = true;
    cow.tick_leash(Some(holder(5.0)), &w, &mut fx);
    assert!(!cow.mob().expect("a mob").nav.is_done());
}

#[test]
fn a_lead_makes_the_holder_home_until_it_goes() {
    let w = Plain::default();
    let mut e = mob("sheep");
    let mut fx = Vec::new();
    e.leash_to(60, &mut fx);
    e.tick_leash(Some(holder(3.5)), &w, &mut fx);
    assert_eq!(e.mob_home(), Some(([3, 0, 0], 5)));
    assert!(e.within_home([7, 0, 0]));
    assert!(!e.within_home([8, 0, 0]));
    let tag = crate::nbt::entity_to_nbt(&e).expect("saved");
    let back = crate::nbt::entity_from_tag(&tag, 8).expect("loaded");
    assert_eq!(back.mob_home(), e.mob_home());
    e.unleash(false, &mut fx);
    assert_eq!(e.mob_home(), None);
}

#[test]
fn bats_get_no_home_from_a_lead() {
    let mut e = mob("bat");
    e.tick_leash(Some(holder(3.5)), &Plain::default(), &mut Vec::new());
    assert_eq!(e.mob_home(), None);
}

#[test]
fn random_walks_stay_inside_the_home() {
    let w = Plain::default();
    let mut e = mob("cow");
    e.set_mob_home(Some(([0, 0, 0], 4)));
    let mut found = 0;
    for _ in 0..200 {
        if let Some(p) = super::super::nav::random_pos(&mut e, &w, 10, 7, true) {
            found += 1;
            let p = crate::gameevent::containing(p.to_array());
            assert!(e.within_home(p), "strolls to {p:?}");
        }
    }
    assert!(found > 20, "only {found} walks");
    // Far from its home the mob may go anywhere.
    e.pos.x = 40.5;
    assert!(!e.home_limits(10.0));
}

#[test]
fn a_lead_that_snaps_stops_the_mob_for_a_moment() {
    let w = Plain::default();
    let mut e = mob("cow");
    let mut fx = Vec::new();
    e.leash_to(60, &mut fx);
    e.tick_leash(Some(holder(20.0)), &w, &mut fx);
    assert_eq!(e.leash, None);
    assert!(e.mob().expect("a mob").goals.stunned);
    for _ in 0..6 {
        e.tick_mob(&w, &mut fx);
    }
    assert!(!e.mob().expect("a mob").goals.stunned);
    let dropped = fx.iter().any(|f| matches!(f, Effect::Spawn(_)));
    assert!(dropped, "the lead falls");
}

#[test]
fn the_spin_of_a_lead_fades_by_the_ground() {
    let mut w = Plain::default();
    let spin = |w: &Plain, ground: bool, water: bool| {
        let mut e = mob("cow");
        e.on_ground = ground;
        e.in_water = water;
        e.leash_spin = 1.0;
        e.tick_leash(Some(holder(1.5)), w, &mut Vec::new());
        e.leash_spin
    };
    assert!((spin(&w, true, false) - 0.6 * 0.91).abs() < 1e-6);
    assert!((spin(&w, false, false) - 0.91).abs() < 1e-6);
    assert!((spin(&w, false, true) - 0.8).abs() < 1e-6);
    let ice = magnetite_data::blocks::default_state("ice").expect("ice");
    w.blocks.blocks.insert([0, -1, 0], ice);
    assert!((spin(&w, true, false) - 0.98 * 0.91).abs() < 1e-6);
}

#[test]
fn a_passenger_that_gets_a_lead_stops_riding() {
    use crate::VehicleOp;
    let mut e = mob("cow");
    let mut fx = Vec::new();
    e.leash_to(60, &mut fx);
    let off = |f: &Effect| matches!(f, Effect::Vehicle(VehicleOp::Dismount { passenger: 7 }));
    assert!(!fx.iter().any(off));
    e.vehicle = Some(90);
    fx.clear();
    e.leash_to(61, &mut fx);
    assert!(fx.iter().any(off));
    // The old knot checks whether it still holds something.
    let left = |f: &Effect| matches!(f, Effect::Vehicle(VehicleOp::KnotCheck { knot: 60 }));
    assert!(fx.iter().any(left));
}

#[test]
fn a_lead_tells_plugins_when_its_mob_is_gone() {
    fake::listen();
    let w = Plain::default();
    let mut e = mob("cow");
    let mut fx = Vec::new();
    e.leash_to(60, &mut fx);
    e.m().health = 0.0;
    fake::fired();
    e.tick_leash(Some(holder(1.0)), &w, &mut fx);
    assert!(e.leash.is_none());
    let fired = fake::fired().into_iter();
    let all: Vec<_> = fired.filter(|f| f.0 == ids::UNLEASH).collect();
    assert_eq!(all.len(), 1);
    let named = |why: &str| all[0].1.windows(why.len()).any(|w| w == why.as_bytes());
    assert!(named("LEASHED_GONE"));
}
