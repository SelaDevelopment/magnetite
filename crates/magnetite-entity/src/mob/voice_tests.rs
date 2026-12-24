// Unit tests of the sounds of mobs and of the experience they give.

use super::Voice;
use crate::entity::{DamageSource, Effect, Entity, spawned};
use crate::math::{Rng, Vec3};
use crate::mob::new_mob;
use crate::physics::tests::{TestWorld, item};
use crate::sound::sound_id;
use magnetite_data::entity_data::{entity, zombie};
use magnetite_data::registries::SOUND_EVENT;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::Sound;
use magnetite_protocol::types::{Holder, MetaValue};
use std::convert::Infallible;

const HOSTILE: i32 = 5;
const NEUTRAL: i32 = 6;

fn mob(name: &str) -> Entity<Infallible> {
    let kind = magnetite_data::entities::by_name(name).expect("kind");
    let at = Vec3::new(0.5, 0.0, 0.5);
    let mut e = spawned(new_mob(7, kind, at, Rng::new(5)).expect("mob"));
    e.on_ground = true;
    e
}

// Name, category, volume and pitch of every sound.
fn played(fx: &[Effect]) -> Vec<(&'static str, i32, f32, f32)> {
    let read = |fx: &Effect| {
        let Effect::Sound { packet, .. } = fx else {
            return None;
        };
        let mut body = &packet[1..];
        let s = Sound::decode(&mut body).ok()?;
        let Holder::Reference(id) = s.sound else {
            return None;
        };
        Some((SOUND_EVENT.name(id as u32)?, s.source, s.volume, s.pitch))
    };
    fx.iter().filter_map(read).collect()
}

fn walk(e: &mut Entity<Infallible>, world: &TestWorld, steps: i32) -> Vec<&'static str> {
    let mut fx = Vec::new();
    for _ in 0..steps {
        e.movement_events(world, Vec3::new(2.0, 0.0, 0.0), &mut fx);
    }
    played(&fx).into_iter().map(|s| s.0).collect()
}

#[test]
fn every_sound_of_a_mob_exists() {
    let world = TestWorld::default();
    for kind in (0..).map_while(magnetite_data::entities::by_id) {
        for (baby, wet) in [(false, false), (true, false), (false, true), (true, true)] {
            let at = Vec3::new(0.5, 0.0, 0.5);
            let Some(e) = new_mob(7, kind, at, Rng::new(9)) else {
                continue;
            };
            let mut e: Entity<Infallible> = spawned(e);
            if baby {
                e.make_baby();
            }
            e.in_water = wet;
            e.water_height = if wet { 9.0 } else { 0.0 };
            for target in [None, Some(3)] {
                e.m().x.target = target;
                let mut names = vec![e.voice(Voice::Hurt), e.voice(Voice::Death)];
                names.extend(e.voices().map(Some).map(|n| n.filter(|n| !n.is_empty())));
                let said: Vec<_> = (0..40).filter_map(|_| e.ambient_voice(&world)).collect();
                for n in names
                    .into_iter()
                    .flatten()
                    .chain(said.iter().map(String::as_str))
                {
                    assert!(sound_id(n).is_some(), "{} says {n}", kind.name);
                }
            }
            assert!(e.voice_volume() > 0.0);
        }
    }
}

#[test]
fn babies_have_their_own_voice() {
    let mut horse = mob("minecraft:horse");
    assert_eq!(
        horse.voice(Voice::Hurt),
        Some("minecraft:entity.horse.hurt")
    );
    horse.make_baby();
    assert_eq!(
        horse.voice(Voice::Hurt),
        Some("minecraft:entity.baby_horse.hurt")
    );
    let mut ghast = mob("minecraft:happy_ghast");
    assert_eq!((ghast.voice_volume(), ghast.voice_pitch()), (4.0, 1.0));
    ghast.make_baby();
    assert_eq!((ghast.voice_volume(), ghast.voice_pitch()), (1.0, 1.0));
    assert_eq!(
        ghast.voice(Voice::Death),
        Some("minecraft:entity.ghastling.death")
    );
    let mut cow = mob("minecraft:cow");
    assert!((0.8..=1.2).contains(&cow.voice_pitch()));
    cow.make_baby();
    assert!((1.3..=1.7).contains(&cow.voice_pitch()));
}

#[test]
fn water_changes_a_voice() {
    let world = TestWorld::default();
    let mut d = mob("minecraft:drowned");
    assert_eq!(
        d.ambient_voice(&world).as_deref(),
        Some("minecraft:entity.drowned.ambient")
    );
    d.in_water = true;
    assert_eq!(
        d.ambient_voice(&world).as_deref(),
        Some("minecraft:entity.drowned.ambient_water")
    );
    assert_eq!(
        d.voice(Voice::Death),
        Some("minecraft:entity.drowned.death_water")
    );
}

#[test]
fn sounds_have_the_category_of_the_mob_and_silent_ones_make_none() {
    let mut fx = Vec::new();
    let mut z = mob("minecraft:zombie");
    z.cry(
        Voice::Hurt,
        &DamageSource::plain("minecraft:generic"),
        &mut fx,
    );
    mob("minecraft:pig").cry(
        Voice::Hurt,
        &DamageSource::plain("minecraft:generic"),
        &mut fx,
    );
    let heard: Vec<_> = played(&fx).iter().map(|s| s.1).collect();
    assert_eq!(heard, [HOSTILE, NEUTRAL]);
    fx.clear();
    z.meta
        .set(entity::DATA_SILENT.index, MetaValue::Boolean(true));
    z.cry(
        Voice::Hurt,
        &DamageSource::plain("minecraft:generic"),
        &mut fx,
    );
    assert!(walk(&mut z, &TestWorld::default(), 4).is_empty());
    assert!(played(&fx).is_empty());
}

#[test]
fn a_piglin_speaks_when_its_mood_changes() {
    let world = TestWorld::default();
    let mut h = mob("minecraft:hoglin");
    h.meta.set(
        magnetite_data::entity_data::hoglin::DATA_IMMUNE_TO_ZOMBIFICATION.index,
        MetaValue::Boolean(true),
    );
    let mut fx = Vec::new();
    h.mood_sound(&world, &mut fx);
    assert!(played(&fx).is_empty());
    h.m().x.target = Some(3);
    h.mood_sound(&world, &mut fx);
    h.mood_sound(&world, &mut fx);
    h.m().x.target = None;
    h.mood_sound(&world, &mut fx);
    let names: Vec<_> = played(&fx).iter().map(|s| s.0).collect();
    assert_eq!(
        names,
        [
            "minecraft:entity.hoglin.angry",
            "minecraft:entity.hoglin.ambient"
        ]
    );
}

#[test]
fn steps_sound_like_the_mob_or_the_ground() {
    let world = TestWorld::default();
    let first = |name: &str| walk(&mut mob(name), &world, 1).first().copied();
    assert_eq!(first("minecraft:cow"), Some("minecraft:entity.cow.step"));
    assert_eq!(
        first("minecraft:donkey"),
        Some("minecraft:entity.horse.step")
    );
    assert_eq!(
        first("minecraft:villager"),
        Some("minecraft:block.stone.step")
    );
    assert_eq!(first("minecraft:allay"), None);
}

#[test]
fn a_ridden_horse_gallops() {
    let mut world = TestWorld::default();
    let mut h = mob("minecraft:horse");
    h.passengers.push(3);
    let heard = walk(&mut h, &world, 6);
    assert_eq!(heard[..5], ["minecraft:entity.horse.step_wood"; 5]);
    assert_eq!(heard[5], "minecraft:entity.horse.gallop");
    h.passengers.clear();
    let wood = magnetite_data::blocks::default_state("oak_planks").expect("planks");
    for (x, z) in (-1..2).flat_map(|x| (-1..2).map(move |z| (x, z))) {
        world.blocks.insert([x, -1, z], wood);
    }
    assert_eq!(
        walk(&mut h, &world, 1),
        ["minecraft:entity.horse.step_wood"]
    );
}

#[test]
fn a_fast_fall_into_water_splashes_loudly() {
    let mut z = mob("minecraft:zombie");
    z.age = 5;
    z.in_water = true;
    z.vel = Vec3::new(0.0, -3.0, 0.0);
    let mut fx = Vec::new();
    z.splash_events(&mut fx);
    z.splash_events(&mut fx);
    let facts = magnetite_data::entity_facts::of(z.kind.id);
    let heard = played(&fx);
    assert_eq!(heard.len(), 1);
    assert_eq!(heard[0].0, facts.fast_splash);
    assert!((heard[0].2 - 0.6).abs() < 1.0e-5);
}

#[test]
fn experience_follows_the_type_the_age_and_the_gear() {
    assert_eq!(mob("minecraft:enderman").base_xp(), 5);
    assert_eq!(mob("minecraft:blaze").base_xp(), 10);
    assert_eq!(mob("minecraft:ravager").base_xp(), 20);
    assert_eq!(mob("minecraft:bat").base_xp(), 0);
    assert!((1..=3).contains(&mob("minecraft:cod").base_xp()));
    let mut z = mob("minecraft:zombie");
    z.set_equipment(0, item("iron_sword"));
    assert!((6..=8).contains(&z.base_xp()));
    z.set_equipment(0, magnetite_protocol::types::ItemStack::empty());
    z.meta
        .set(zombie::DATA_BABY_ID.index, MetaValue::Boolean(true));
    assert_eq!(z.base_xp(), 12);
    assert!(z.gives_xp());
    let mut cow = mob("minecraft:cow");
    assert!(cow.gives_xp());
    cow.make_baby();
    assert!(!cow.gives_xp());
    let mut hoglin = mob("minecraft:hoglin");
    hoglin.make_baby();
    assert_eq!((hoglin.gives_xp(), hoglin.base_xp()), (true, 3));
}

#[test]
fn an_iron_golem_clanks_when_it_cracks_further() {
    let mut golem = mob("minecraft:iron_golem");
    let src = DamageSource::plain("minecraft:cactus");
    for (tick, (amount, clanks)) in [
        (20.0, false),
        (10.0, true),
        (10.0, false),
        (15.0, true),
        (30.0, true),
    ]
    .into_iter()
    .enumerate()
    {
        golem.m().damage_cooldown = 0;
        let mut fx = Vec::new();
        assert!(golem.hurt(&src, amount, tick as u64, &mut fx));
        let heard = played(&fx);
        let clank = |s: &(&str, i32, f32, f32)| s.0 == "minecraft:entity.iron_golem.damage";
        assert_eq!(heard.iter().any(clank), clanks, "hit {tick}");
    }
}

#[test]
fn each_mount_jumps_with_its_own_sound() {
    for (kind, wet, sound) in [
        ("horse", false, "horse.jump"),
        ("donkey", false, "donkey.jump"),
        ("mule", true, "mule.jump"),
        ("skeleton_horse", false, "horse.jump"),
        ("skeleton_horse", true, "skeleton_horse.jump_water"),
    ] {
        let mut m = mob(&format!("minecraft:{kind}"));
        m.in_water = wet;
        let mut fx = Vec::new();
        m.horse_start_jump(100, &mut fx);
        let heard = played(&fx);
        let names: Vec<&str> = heard.iter().map(|s| s.0).collect();
        assert_eq!(names, [format!("minecraft:entity.{sound}")]);
        assert_eq!((heard[0].2, heard[0].3), (0.4, 1.0));
    }
}

#[test]
fn a_skeleton_horse_walks_on_the_ground_of_a_lake() {
    let mut h = mob("minecraft:skeleton_horse");
    let sound = |name: &str| format!("minecraft:entity.skeleton_horse.{name}");
    assert_eq!(h.bone_swim(0.2).0, sound("step_water"));
    h.passengers.push(3);
    let heard: Vec<_> = (0..7).map(|_| h.bone_swim(0.2)).collect();
    assert!(heard.iter().all(|s| s.1 == 0.3));
    assert!(heard[..5].iter().all(|s| s.0 == sound("step_water")));
    assert_eq!(heard[5].0, sound("gallop_water"));
    assert_eq!(heard[6].0, sound("swim"));
    h.on_ground = false;
    assert_eq!(h.bone_swim(0.2), (&*sound("swim"), 0.1));
    assert_eq!(h.bone_swim(0.0).1, 0.0);
}

#[test]
fn a_lava_block_hisses_when_it_hurts() {
    let hisses = |fx: &[Effect]| {
        let burn = |s: &(&str, i32, f32, f32)| {
            s.0 == "minecraft:entity.generic.burn" && s.2 == 0.4 && (2.0..2.4).contains(&s.3)
        };
        played(fx).iter().filter(|s| burn(s)).count()
    };
    let lava = DamageSource::plain("minecraft:lava");
    let block = lava.by_block([0; 3]);
    for (src, count) in [(lava, 0), (block, 1)] {
        let mut fx = Vec::new();
        assert!(mob("minecraft:cow").hurt(&src, 4.0, 1, &mut fx));
        assert_eq!(hisses(&fx), count);
    }
    // An item hisses every half second and when it is gone.
    for (age, lasting) in [(1, 0), (10, 1)] {
        let stone = item("stone");
        let mut i: Entity<Infallible> =
            crate::new_item(8, Vec3::ZERO, stone, None, 10, Rng::new(1));
        i.age = age;
        for count in [lasting, 1] {
            let mut fx = Vec::new();
            i.hurt(&block, 4.0, 1, &mut fx);
            assert_eq!(hisses(&fx), count);
        }
    }
}

#[test]
fn merchants_answer_a_trade_result_once_in_a_while() {
    for (kind, yes, no) in [
        (
            "minecraft:villager",
            "minecraft:entity.villager.yes",
            "minecraft:entity.villager.no",
        ),
        (
            "minecraft:wandering_trader",
            "minecraft:entity.wandering_trader.yes",
            "minecraft:entity.wandering_trader.no",
        ),
    ] {
        let mut e = mob(kind);
        let heard = |e: &mut Entity<Infallible>, valid: bool| {
            let mut fx = Vec::new();
            e.trade_nod(valid, &mut fx);
            played(&fx).first().map(|s| s.0)
        };
        assert_eq!(heard(&mut e, true), Some(yes));
        assert_eq!(heard(&mut e, false), None, "it just spoke");
        e.mob_mut().expect("a mob").ambient_sound_time = 0;
        assert_eq!(heard(&mut e, false), Some(no));
        e.mob_mut().expect("a mob").ambient_sound_time = 0;
        e.use_offer(0);
        assert_eq!(heard(&mut e, true), None, "a trade keeps it quiet");
    }
}
