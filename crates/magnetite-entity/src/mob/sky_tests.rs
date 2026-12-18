// How ghasts, blazes, vexes and phantoms fight.

use super::*;
use crate::mob::meadow_tests::{HOME, Meadow, animal, live, near, sounds};

const FOE: i32 = 50;
const HIGH: Vec3 = Vec3::new(0.5, 20.0, 0.5);

// A mob in the air that goes for a player.
fn duel(name: &str, at: Vec3, foe: Vec3) -> (Entity<()>, Meadow) {
    let w = Meadow::default().with(vec![near(FOE, "player", foe)]);
    let mut e = animal(name, at, 3);
    e.on_ground = false;
    e.m().x.target = Some(FOE);
    (e, w)
}

fn balls(fx: &[Effect], kind: &str) -> usize {
    let shot = |f: &&Effect| matches!(f, Effect::Spawn(e) if e.kind.name == kind);
    fx.iter().filter(shot).count()
}

fn bites(fx: &[Effect]) -> usize {
    let hit = |f: &&Effect| matches!(f, Effect::Game(GameOp::Melee { target: FOE, .. }));
    fx.iter().filter(hit).count()
}

fn events(fx: &[Effect], wanted: i32) -> usize {
    let it = |f: &&Effect| matches!(f, Effect::Game(GameOp::LevelEvent { event, .. }) if *event == wanted);
    fx.iter().filter(it).count()
}

#[test]
fn a_ghast_warns_and_shoots_at_whom_it_sees() {
    let (mut ghast, w) = duel("ghast", HIGH, Vec3::new(30.5, 16.0, 0.5));
    let fx = live(&mut ghast, &w, 15);
    assert_eq!(
        (events(&fx, GHAST_WARNS), balls(&fx, "minecraft:fireball")),
        (1, 0)
    );
    assert!((ghast.yaw + 90.0).abs() < 20.0, "faces it, {}", ghast.yaw);
    let fx = live(&mut ghast, &w, 10);
    assert_eq!(
        (events(&fx, GHAST_SHOOTS), balls(&fx, "minecraft:fireball")),
        (1, 1)
    );
    let ball = fx.iter().find_map(|f| match f {
        Effect::Spawn(e) => Some(e),
        _ => None,
    });
    assert!(ball.is_some_and(|b| b.vel.x > 0.0 && b.pos.x > ghast.pos.x + 2.0));
    let fx = live(&mut ghast, &w, 50);
    assert_eq!(balls(&fx, "minecraft:fireball"), 0, "it rests");
}

#[test]
fn the_blast_of_a_ghast_follows_its_data() {
    let (mut ghast, w) = duel("ghast", HIGH, Vec3::new(30.5, 16.0, 0.5));
    ghast.set_kept("ExplosionPower", Some(magnetite_nbt::Tag::Byte(4)));
    let fx = live(&mut ghast, &w, 25);
    let power = fx.into_iter().find_map(|f| match f {
        Effect::Spawn(mut e) => e.thing_mut().and_then(|t| match t.kind {
            crate::thing::ThingKind::Fireball { power, .. } => Some(power),
            _ => None,
        }),
        _ => None,
    });
    assert_eq!(power, Some(4.0));
}

#[test]
fn a_calm_ghast_floats_around() {
    let w = Meadow::default();
    let mut ghast = animal("ghast", HIGH, 3);
    let mut far = 0.0f64;
    for _ in 0..200 {
        live(&mut ghast, &w, 1);
        far = far.max(ghast.pos.distance_sqr(HIGH));
    }
    assert!(far > 4.0, "it stays where it is");
}

#[test]
fn a_blaze_heats_up_and_shoots_three_times() {
    let (mut blaze, w) = duel("blaze", HOME, Vec3::new(10.5, 0.0, 0.5));
    let on_fire = |e: &Entity<()>| {
        let flag = magnetite_data::entity_data::blaze::DATA_FLAGS_ID.index;
        matches!(e.meta.get(flag), Some(magnetite_protocol::types::MetaValue::Byte(b)) if b & 1 != 0)
    };
    let fx = live(&mut blaze, &w, 30);
    assert!(on_fire(&blaze) && balls(&fx, "minecraft:small_fireball") == 0);
    let fx = live(&mut blaze, &w, 55);
    assert_eq!(balls(&fx, "minecraft:small_fireball"), 3);
    assert_eq!(events(&fx, BLAZE_SHOOTS), 3);
    assert!(!on_fire(&blaze), "it cools down");
}

#[test]
fn a_blaze_hits_whom_it_touches() {
    let (mut blaze, w) = duel("blaze", HOME, Vec3::new(1.5, 0.0, 0.5));
    let fx = live(&mut blaze, &w, 45);
    assert!((2..=3).contains(&bites(&fx)), "{} hits", bites(&fx));
    assert_eq!(balls(&fx, "minecraft:small_fireball"), 0);
}

#[test]
fn a_vex_charges_and_stays_near_its_block() {
    let (mut vex, w) = duel("vex", HOME, Vec3::new(5.5, 0.0, 0.5));
    let fx = live(&mut vex, &w, 200);
    assert!(bites(&fx) > 0);
    assert!(sounds(&fx, "minecraft:entity.vex.charge") > 0);
    let mut vex = animal("vex", HIGH, 3);
    vex.bind_vex([0, 20, 0]);
    let calm = Meadow::default();
    for _ in 0..600 {
        live(&mut vex, &calm, 1);
        assert!(
            vex.pos.distance_sqr(HIGH) < 400.0,
            "strayed to {:?}",
            vex.pos
        );
    }
}

#[test]
fn a_phantom_circles_then_dives_and_fears_cats() {
    let foe = Vec3::new(5.5, 0.0, 0.5);
    let run = |cats: bool| {
        let (mut phantom, mut w) = duel("phantom", HIGH, foe);
        phantom.set_phantom_anchor([0, 25, 0]);
        let mut fx = Vec::new();
        for _ in 0..900 {
            phantom.m().x.target = Some(FOE);
            if cats {
                let beside = phantom.pos + Vec3::new(2.0, 0.0, 0.0);
                w.crowd = vec![near(FOE, "player", foe), near(60, "cat", beside)];
            }
            fx.extend(live(&mut phantom, &w, 1));
        }
        fx
    };
    let fx = run(false);
    assert!(sounds(&fx, "minecraft:entity.phantom.swoop") > 0);
    assert!(bites(&fx) > 0 && events(&fx, PHANTOM_BITES) > 0);
    let fx = run(true);
    assert_eq!(bites(&fx), 0);
    let hissed = |f: &Effect| matches!(f, Effect::Game(GameOp::Hiss { cat: 60 }));
    assert!(fx.iter().any(hissed));
}

#[test]
fn phantoms_keep_their_anchor_in_the_save() {
    let mut phantom = animal("phantom", HIGH, 3);
    phantom.set_phantom_anchor([4, 70, -9]);
    let tag = crate::nbt::entity_to_nbt(&phantom).expect("a save");
    let back = crate::nbt::entity_from_tag(&tag, 4).expect("a phantom");
    assert_eq!(back.phantom_anchor(), Some([4, 70, -9]));
}

#[test]
fn the_way_of_a_ghast_is_checked_with_its_whole_box() {
    let mut w = Meadow::default();
    let ghast = animal("ghast", HIGH, 3);
    let way = Vec3::new(12.0, 0.0, 0.0);
    assert!(ghast.drifts_free(&w, way));
    w.put([8, 23, 2], "stone");
    assert!(!ghast.drifts_free(&w, way), "a corner touches the block");
    assert!(ghast.drifts_free(&w, way * -1.0));
    assert!(ghast.drifts_free(&w, Vec3::ZERO));
}
