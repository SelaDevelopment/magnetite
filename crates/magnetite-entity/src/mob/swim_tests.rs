// How axolotls and nautiluses swim and fight.

use super::*;
use crate::mob::herd::HerdOp;
use crate::mob::meadow_tests::{HOME, Meadow, animal, herd_ops, live, near, sounds, until};

const DEEP: Vec3 = Vec3::new(0.5, 8.0, 0.5);
const PREY: i32 = 50;

fn with_prey(kind: &str, at: Vec3) -> Meadow {
    Meadow::sea().with(vec![near(PREY, kind, at)])
}

#[test]
fn swimmers_stroll_through_the_water() {
    for name in ["axolotl", "nautilus", "tadpole", "dolphin", "cod"] {
        let w = Meadow::sea();
        let mut e = animal(name, DEEP, 3);
        let mut far = 0.0f64;
        for _ in 0..600 {
            live(&mut e, &w, 1);
            far = far.max(e.pos.distance_sqr(DEEP));
        }
        assert!(far > 4.0, "{name} only swam {far}");
    }
}

#[test]
fn an_axolotl_hunts_fish_and_rests_after_the_kill() {
    let mut w = with_prey("cod", DEEP + Vec3::new(4.0, 0.0, 0.0));
    let mut e = animal("axolotl", DEEP, 3);
    let bite = |f: &Effect| matches!(f, Effect::Game(GameOp::Melee { target: PREY, .. }));
    let mut fx = Vec::new();
    let took = until(&mut e, &w, 200, &mut fx, |_, fx| fx.iter().any(bite));
    assert!(took.is_some(), "never reached it from {:?}", e.pos);
    assert_eq!(e.m().x.target, Some(PREY));
    w.crowd[0].alive = false;
    let fx = live(&mut e, &w, 4);
    let saved = |f: &Effect| matches!(f, Effect::Game(GameOp::AxolotlSaves { prey: PREY, .. }));
    assert!(fx.iter().any(saved));
    w.crowd[0].alive = true;
    live(&mut e, &w, 100);
    assert_eq!(e.m().x.target, None, "fish are left alone for a while");
    w.crowd = vec![near(PREY, "drowned", e.pos + Vec3::new(3.0, 0.0, 0.0))];
    live(&mut e, &w, 40);
    assert_eq!(e.m().x.target, Some(PREY), "a drowned is always prey");
}

#[test]
fn an_axolotl_leaves_prey_on_land_alone() {
    let mut w = with_prey("cod", Vec3::new(3.5, 22.0, 0.5));
    w.sea = 20;
    let mut e = animal("axolotl", Vec3::new(0.5, 19.0, 0.5), 3);
    live(&mut e, &w, 60);
    assert_eq!(e.m().x.target, None);
}

#[test]
fn an_axolotl_on_land_goes_to_water() {
    let mut w = Meadow::default();
    for (x, z) in (4..7).flat_map(|x| (-1..2).map(move |z| (x, z))) {
        w.put([x, -1, z], "water");
    }
    let mut e = animal("axolotl", HOME, 3);
    let uids: Vec<u32> = e.m().goals.infos("axolotl").iter().map(|g| g.uid).collect();
    e.m().goals.remove(&uids);
    let (to, next) = (Vec3::ZERO, 0);
    let mut g = SwimGoal::Shore { to, next };
    assert!(g.can_use(&mut e, &w));
    g.start(&mut e, &w, &mut Vec::new());
    let mut fx = Vec::new();
    let took = until(&mut e, &w, 600, &mut fx, |e, _| e.in_water);
    assert!(took.is_some(), "still at {:?}", e.pos);
    assert!(!g.can_use(&mut e, &w), "it found water");
}

#[test]
fn a_nautilus_charges_who_hurt_it_once() {
    let foe = DEEP + Vec3::new(5.0, 0.0, 0.0);
    let w = with_prey("drowned", foe);
    let mut e = animal("nautilus", DEEP, 3);
    e.calm_nautilus();
    live(&mut e, &w, 2);
    e.m().last_hurt_by = Some((PREY, w.now.get()));
    let mut fx = Vec::new();
    let hit = |fx: &[Effect]| {
        herd_ops(fx)
            .into_iter()
            .find(|op| matches!(op, HerdOp::Charge { .. }))
    };
    let took = until(&mut e, &w, 100, &mut fx, |_, fx| hit(fx).is_some());
    assert!(took.is_some(), "never hit it from {:?}", e.pos);
    assert_eq!(sounds(&fx, "minecraft:entity.nautilus.dash"), 1);
    let Some(HerdOp::Charge {
        victim,
        damage,
        power,
        ..
    }) = hit(&fx)
    else {
        unreachable!("a hit")
    };
    assert_eq!(victim, PREY);
    assert!(damage > 0.0 && power >= 0.4);
    assert_eq!((e.charge_rest(), e.m().x.target), (CHARGE_REST, None));
    let fx = live(&mut e, &w, 60);
    assert_eq!(sounds(&fx, "minecraft:entity.nautilus.dash"), 0, "it rests");
}

#[test]
fn a_calm_nautilus_hunts_only_once_in_a_while() {
    let w = with_prey("pufferfish", DEEP + Vec3::new(5.0, 0.0, 0.0));
    let mut e = animal("nautilus", DEEP, 3);
    e.calm_nautilus();
    live(&mut e, &w, 100);
    assert_eq!(e.m().x.target, None);
    let tries = (0..40).filter(|seed| {
        let mut e = animal("nautilus", DEEP, seed * 104_729_000_003);
        e.in_water = true;
        let chosen = e.nautilus_prey(&w) == Some(PREY);
        assert_eq!(e.nautilus_prey(&w), None, "then it waits");
        chosen
    });
    assert!((8..=32).contains(&tries.count()), "half of them");
}

#[test]
fn tame_and_young_nautiluses_leave_others_alone() {
    let w = with_prey("pufferfish", DEEP + Vec3::new(5.0, 0.0, 0.0));
    let mut young = animal("nautilus", DEEP, 3);
    young.in_water = true;
    young.apply_age(-2000);
    assert!((0..20).all(|_| young.nautilus_prey(&w).is_none()));
    let mut tame = animal("nautilus", DEEP, 3);
    tame.in_water = true;
    tame.tame(9);
    assert!((0..20).all(|_| tame.nautilus_prey(&w).is_none()));
}

#[test]
fn an_allay_flies_on_or_rests() {
    let w = Meadow::default();
    let mut e = animal("allay", Vec3::new(0.5, 5.0, 0.5), 3);
    let (mut flights, mut rests) = (0, 0);
    for _ in 0..100 {
        match e.allay_whim(&w) {
            (Some(_), _) => flights += 1,
            (None, ticks) if ticks > 0 => rests += 1,
            _ => {}
        }
    }
    assert!(
        flights > 20 && rests > 10,
        "{flights} flights, {rests} rests"
    );
    let mut far = 0.0f64;
    let start = e.pos;
    for _ in 0..600 {
        live(&mut e, &w, 1);
        far = far.max(e.pos.distance_sqr(start));
    }
    assert!(far > 4.0);
}
