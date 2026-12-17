// Unit tests of calm bees.

use super::*;
use crate::entity::DamageSource;
use crate::mob::meadow_tests::{HOME, Meadow, animal, live, sounds, until};
use crate::plugin_hooks::{CANCELLED, fake, ids};

const POPPY: [i32; 3] = [3, 0, 0];
const HIVE: [i32; 3] = [8, 2, 0];

fn bee() -> Entity<()> {
    animal("bee", HOME, 3)
}

// A meadow with one poppy.
fn garden() -> Meadow {
    let mut w = Meadow::default();
    w.put(POPPY, "poppy");
    w
}

fn crop(name: &str, age: &str) -> u32 {
    let state = blocks::default_state(name).expect("a crop");
    with_prop(state, "age", age)
}

fn tended(fx: &[Effect]) -> Vec<(u32, u32)> {
    let op = |f: &Effect| match f {
        Effect::Game(GameOp::Grief(Grief::Tend { from, to, .. })) => Some((*from, *to)),
        _ => None,
    };
    fx.iter().filter_map(op).collect()
}

#[test]
fn a_bee_collects_nectar() {
    let w = garden();
    let mut e = bee();
    let mut fx = Vec::new();
    let full = |e: &Entity<()>, _: &[Effect]| {
        let st = e.mob().and_then(|m| m.x.bee.as_deref());
        st.is_some_and(|b| b.nectar())
    };
    let ticks = until(&mut e, &w, 1500, &mut fx, full).expect("nectar");
    assert!(ticks > 400, "it took only {ticks} ticks");
    assert_eq!(e.bee_state().places().1, Some(POPPY));
    assert_eq!(e.bee_state().dry(), 0);
    assert!(sounds(&fx, "minecraft:entity.bee.pollinate") > 0);
    assert!(!e.bee_pollinates());
}

#[test]
fn rain_keeps_bees_away_from_flowers() {
    let mut w = garden();
    w.storm = true;
    let mut e = bee();
    live(&mut e, &w, 300);
    assert_eq!(e.bee_state().places().1, None);
}

#[test]
fn a_hurt_bee_leaves_its_flower() {
    let w = garden();
    let mut e = bee();
    let sits = |e: &Entity<()>, _: &[Effect]| e.bee_pollinates();
    until(&mut e, &w, 300, &mut Vec::new(), sits).expect("a visit");
    e.hurt(
        &DamageSource::named("minecraft:cactus"),
        1.0,
        400,
        &mut Vec::new(),
    );
    assert!(!e.bee_pollinates());
}

#[test]
fn bees_like_open_flowers() {
    let state = |name: &str| blocks::default_state(name).expect("a block");
    let upper = with_prop(state("sunflower"), "half", "upper");
    let lower = with_prop(state("sunflower"), "half", "lower");
    assert!(attracts_bees(state("dandelion")));
    assert!(attracts_bees(upper));
    assert!(!attracts_bees(lower));
    assert!(!attracts_bees(state("short_grass")));
}

#[test]
fn a_bee_brings_its_nectar_home() {
    let mut w = Meadow::default();
    w.put(HIVE, "beehive");
    let mut e = bee();
    e.set_bee_nectar(true);
    let home = |_: &Entity<()>, fx: &[Effect]| {
        let into = |f: &Effect| matches!(f, Effect::HiveEnter { pos, nectar, .. } if *pos == HIVE && *nectar);
        fx.iter().any(into)
    };
    until(&mut e, &w, 600, &mut Vec::new(), home).expect("a way home");
    assert!(e.removed);
}

#[test]
fn a_bee_forgets_a_hive_that_is_gone() {
    let w = Meadow::default();
    let mut e = bee();
    e.bee_state().set_hive(Some(HIVE));
    live(&mut e, &w, 45);
    assert_eq!(e.bee_state().places().0, None);
}

#[test]
fn a_bee_without_a_way_gives_up_its_hive() {
    let mut w = Meadow::default();
    w.put(HIVE, "beehive");
    for i in 0..27 {
        let step = [i % 3 - 1, i / 3 % 3 - 1, i / 9 - 1];
        if step != [0; 3] {
            w.put(
                [HIVE[0] + step[0], HIVE[1] + step[1], HIVE[2] + step[2]],
                "stone",
            );
        }
    }
    let mut e = bee();
    e.set_bee_nectar(true);
    e.bee_state().set_hive(Some(HIVE));
    let left = |e: &Entity<()>, _: &[Effect]| {
        let st = e.mob().and_then(|m| m.x.bee.as_deref());
        st.is_some_and(|b| b.shunned.contains(&HIVE))
    };
    until(&mut e, &w, 200, &mut Vec::new(), left).expect("no way");
    assert_eq!(e.bee_state().places().0, None);
}

#[test]
fn crops_grow_one_step() {
    assert_eq!(grown(crop("wheat", "2")), Some(crop("wheat", "3")));
    assert_eq!(grown(crop("wheat", "7")), None);
    assert_eq!(grown(crop("beetroots", "3")), None);
    let bush = crop("sweet_berry_bush", "2");
    assert_eq!(grown(bush), Some(crop("sweet_berry_bush", "3")));
    let flower = blocks::default_state("torchflower");
    assert_eq!(grown(crop("torchflower_crop", "1")), flower);
    let vine = blocks::default_state("cave_vines").expect("a vine");
    let full = with_prop(vine, "berries", "true");
    assert_eq!(grown(vine), Some(full));
    assert_eq!(grown(full), None);
    assert_eq!(
        grown(blocks::default_state("oak_log").expect("a log")),
        None
    );
}

#[test]
fn bees_grow_the_crops_below_them() {
    let mut w = Meadow::default();
    let young = crop("wheat", "0");
    w.blocks.blocks.insert([0, 1, 0], young);
    let mut e = bee();
    e.pos = Vec3::new(0.5, 2.5, 0.5);
    let mut fx = Vec::new();
    grow_crops(&mut e, &w, &mut fx);
    assert_eq!(tended(&fx), [(young, crop("wheat", "1"))]);
    assert_eq!(e.bee_state().crops(), 1);
}

#[test]
fn plugins_keep_bees_from_growing_crops() {
    fake::listen();
    fake::answer(ids::ENTITY_CHANGE_BLOCK, vec![CANCELLED]);
    let mut w = Meadow::default();
    w.blocks.blocks.insert([0, 1, 0], crop("wheat", "0"));
    let mut e = bee();
    e.pos = Vec3::new(0.5, 2.5, 0.5);
    let mut fx = Vec::new();
    grow_crops(&mut e, &w, &mut fx);
    fake::clear_answers();
    let asked = fake::fired()
        .iter()
        .any(|f| f.0 == ids::ENTITY_CHANGE_BLOCK);
    assert!(asked && tended(&fx).is_empty());
    assert_eq!(e.bee_state().crops(), 0);
}

#[test]
fn a_bee_saves_its_crops() {
    let mut e = bee();
    e.bee_state().set_crops(4);
    let tag = crate::nbt::entity_to_nbt(&e).expect("saved");
    let back = crate::nbt::entity_from_tag(&tag, 2).expect("loaded");
    let mut back: Entity<()> = crate::spawned(back);
    assert_eq!(back.bee_state().crops(), 4);
}

#[test]
fn a_flying_bee_stays_in_the_air() {
    let w = Meadow::default();
    let mut e = bee();
    let flies = |e: &Entity<()>, _: &[Effect]| e.no_gravity;
    until(&mut e, &w, 300, &mut Vec::new(), flies).expect("a flight");
    e.m().goals = Default::default();
    e.m().nav.stop();
    e.pos.y = 12.0;
    e.vel = Vec3::ZERO;
    live(&mut e, &w, 40);
    assert!(e.pos.y > 11.5, "it fell to {}", e.pos.y);
}

#[test]
fn mobs_without_gravity_do_not_fall() {
    let w = Meadow::default();
    for name in ["cow", "zombie", "squid"] {
        let mut e = animal(name, Vec3::new(0.5, 20.0, 0.5), 3);
        e.on_ground = false;
        e.no_gravity = true;
        e.m().goals = Default::default();
        live(&mut e, &w, 40);
        assert!(e.pos.y > 19.9, "a {name} fell to {}", e.pos.y);
    }
}
