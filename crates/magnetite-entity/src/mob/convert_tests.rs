// Unit tests of the conversion counters, saved counters, converted mobs and lightning reactions.

use super::Conversion;
use crate::entity::{Effect, Entity, GameOp, NearEntity, spawned};
use crate::math::{Rng, Vec3};
use crate::physics::tests::TestWorld;
use magnetite_data::entity_data::{abstract_piglin, mushroom_cow, zombie};
use magnetite_nbt::Tag;
use magnetite_protocol::types::{ItemStack, MetaValue};

fn mob(name: &str) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).unwrap();
    let pos = Vec3::new(0.5, 0.0, 0.5);
    let mut e = spawned(super::super::new_mob(1, kind, pos, Rng::new(3)).unwrap());
    e.on_ground = true;
    e
}

fn asked(fx: &[Effect]) -> Option<Conversion> {
    fx.iter().find_map(|f| match f {
        Effect::Game(GameOp::Convert { how, .. }) => Some(*how),
        _ => None,
    })
}

// Ticks the counters until the mob asks to convert, the tick it asked on.
fn ticks_to_convert(e: &mut Entity<()>, w: &TestWorld, max: u32) -> Option<u32> {
    (1..=max).find(|_| {
        let mut fx = Vec::new();
        e.tick_conversion(w, &mut fx);
        asked(&fx).is_some()
    })
}

// A column of a block at the origin, from the floor up.
fn column(name: &str, height: i32) -> TestWorld {
    let mut w = TestWorld::default();
    let s = magnetite_data::blocks::default_state(name).unwrap();
    for y in 0..height {
        w.blocks.insert([0, y, 0], s);
    }
    w
}

#[test]
fn a_zombie_under_water_drowns_after_nine_hundred_and_one_ticks() {
    let w = column("water", 3);
    let mut z = mob("zombie");
    z.in_water = true;
    assert_eq!(ticks_to_convert(&mut z, &w, 2000), Some(901));
    let shaking = zombie::DATA_DROWNED_CONVERSION_ID.index;
    assert_eq!(z.meta.get(shaking), Some(&MetaValue::Boolean(true)));
    // A husk soaks the same way and a drowned never converts.
    let mut h = mob("husk");
    h.in_water = true;
    assert_eq!(ticks_to_convert(&mut h, &w, 2000), Some(901));
    let mut d = mob("drowned");
    d.in_water = true;
    assert_eq!(ticks_to_convert(&mut d, &w, 2000), None);
    // Out of the water the count starts over from minus one.
    let mut z = mob("zombie");
    z.in_water = true;
    assert_eq!(ticks_to_convert(&mut z, &w, 700), None);
    z.in_water = false;
    assert_eq!(ticks_to_convert(&mut z, &w, 1), None);
    assert_eq!(z.meta.get(shaking), Some(&MetaValue::Boolean(false)));
    z.in_water = true;
    assert_eq!(ticks_to_convert(&mut z, &w, 2000), Some(902));
}

#[test]
fn a_skeleton_in_powder_snow_freezes_after_four_hundred_and_forty_one_ticks() {
    let w = column("powder_snow", 2);
    let mut s = mob("skeleton");
    assert_eq!(ticks_to_convert(&mut s, &w, 1000), Some(441));
    // No AI, no conversion.
    let mut s = mob("skeleton");
    s.m().x.no_ai = true;
    assert_eq!(ticks_to_convert(&mut s, &w, 1000), None);
    let mut s = mob("skeleton");
    assert_eq!(ticks_to_convert(&mut s, &TestWorld::default(), 1000), None);
}

#[test]
fn zombies_freeze_in_powder_snow_and_frostbites_soak_back() {
    let snow = column("powder_snow", 2);
    let shaking = zombie::DATA_FROSTBITE_CONVERSION_ID.index;
    for name in ["zombie", "husk", "drowned"] {
        let mut z = mob(name);
        assert_eq!(ticks_to_convert(&mut z, &snow, 1000), Some(441), "{name}");
        assert_eq!(z.meta.get(shaking), Some(&MetaValue::Boolean(true)));
        let mut fx = Vec::new();
        z.tick_conversion(&snow, &mut fx);
        assert_eq!(asked(&fx), Some(Conversion::Frozen));
    }
    // A frostbite never freezes but turns back into a zombie under water.
    let mut f = mob("frostbite");
    assert_eq!(ticks_to_convert(&mut f, &snow, 1000), None);
    let water = column("water", 3);
    let mut f = mob("frostbite");
    f.in_water = true;
    assert_eq!(ticks_to_convert(&mut f, &water, 2000), Some(901));
    // Leather boots keep the cold out.
    let mut z = mob("zombie");
    let boots = ItemStack::new(
        magnetite_data::registries::ITEM
            .id("leather_boots")
            .unwrap() as i32,
        1,
    );
    z.set_equipment(super::super::equip::FEET, boots);
    assert_eq!(ticks_to_convert(&mut z, &snow, 1000), None);
}

#[test]
fn freezing_and_drowning_turn_each_zombie_into_its_vanilla_target() {
    use super::{level_event, target_of};
    let cases = [
        (
            "minecraft:zombie",
            Conversion::Frozen,
            "minecraft:frostbite",
            1056,
        ),
        (
            "minecraft:husk",
            Conversion::Frozen,
            "minecraft:zombie",
            1041,
        ),
        (
            "minecraft:drowned",
            Conversion::Frozen,
            "minecraft:zombie",
            1058,
        ),
        (
            "minecraft:frostbite",
            Conversion::Drowned,
            "minecraft:zombie",
            1057,
        ),
        (
            "minecraft:zombie",
            Conversion::Drowned,
            "minecraft:drowned",
            1040,
        ),
        (
            "minecraft:skeleton",
            Conversion::Frozen,
            "minecraft:stray",
            1048,
        ),
    ];
    for (from, how, into, event) in cases {
        assert_eq!(target_of(from, how), Some(into), "{from}");
        assert_eq!(level_event(from, how), Some(event), "{from}");
    }
    assert_eq!(target_of("minecraft:frostbite", Conversion::Frozen), None);
    assert_eq!(target_of("minecraft:drowned", Conversion::Drowned), None);
    let f = mob("zombie").conversion_of(Conversion::Frozen, 3).unwrap();
    assert_eq!(f.kind.name, "minecraft:frostbite");
}

#[test]
fn each_zombie_saves_only_the_trackers_it_runs() {
    let snow = column("powder_snow", 2);
    let mut z = mob("zombie");
    assert_eq!(ticks_to_convert(&mut z, &snow, 200), None);
    let tag = crate::nbt::entity_to_nbt(&z).unwrap();
    assert_eq!(tag.get("FreezingTime").and_then(Tag::as_i64), Some(140));
    assert_eq!(
        tag.get("FrostbiteConversionTime").and_then(Tag::as_i64),
        Some(240)
    );
    assert_eq!(tag.get("InWaterTime").and_then(Tag::as_i64), Some(-1));
    let mut back: Entity<()> = spawned(
        crate::nbt::entity_from_nbt("minecraft:zombie", Vec3::new(0.5, 0.0, 0.5), &tag, 2).unwrap(),
    );
    assert_eq!(back.frost_conversion(), Some(240));
    assert_eq!(ticks_to_convert(&mut back, &snow, 400), Some(241));
    let drowned = crate::nbt::entity_to_nbt(&mob("drowned")).unwrap();
    assert!(drowned.get("InWaterTime").is_none());
    assert!(drowned.get("FreezingTime").is_some());
    let frostbite = crate::nbt::entity_to_nbt(&mob("frostbite")).unwrap();
    assert!(frostbite.get("InWaterTime").is_some());
    assert!(frostbite.get("FrostbiteConversionTime").is_none());
    let villager = crate::nbt::entity_to_nbt(&mob("zombie_villager")).unwrap();
    assert!(villager.get("InWaterTime").is_none() && villager.get("FreezingTime").is_none());
    // The plugin setters start and stop the zombie freezing conversion.
    let mut z = mob("zombie");
    assert!(z.start_frost_conversion(90));
    assert_eq!(z.frost_conversion(), Some(90));
    assert!(z.start_frost_conversion(-1));
    assert_eq!(z.frost_conversion(), Some(-1));
    assert!(!mob("frostbite").start_frost_conversion(5));
}

#[test]
fn piglins_and_hoglins_zombify_outside_the_nether_only() {
    let w = TestWorld::default();
    for name in ["piglin", "piglin_brute", "hoglin"] {
        let mut e = mob(name);
        assert_eq!(ticks_to_convert(&mut e, &w, 400), Some(301), "{name}");
        let mut e = mob(name);
        e.dim = magnetite_data::dims::NETHER;
        assert_eq!(
            ticks_to_convert(&mut e, &w, 400),
            None,
            "{name} in the nether"
        );
    }
    let mut p = mob("piglin");
    p.meta.set(
        abstract_piglin::DATA_IMMUNE_TO_ZOMBIFICATION.index,
        MetaValue::Boolean(true),
    );
    assert_eq!(ticks_to_convert(&mut p, &w, 400), None, "immune");
}

#[test]
fn a_tadpole_grows_and_frog_food_speeds_it_up() {
    let w = TestWorld::default();
    let mut t = mob("tadpole");
    let mut fx = Vec::new();
    t.set_tadpole_age(23990, &mut fx);
    assert!(fx.is_empty());
    assert_eq!(ticks_to_convert(&mut t, &w, 100), Some(10));
    let mut t = mob("tadpole");
    let slime = ItemStack::new(
        magnetite_data::registries::ITEM.id("slime_ball").unwrap() as i32,
        1,
    );
    let wheat = ItemStack::new(
        magnetite_data::registries::ITEM.id("wheat").unwrap() as i32,
        1,
    );
    assert!(!t.feed_tadpole(&wheat, &mut fx));
    assert!(t.feed_tadpole(&slime, &mut fx));
    // A tenth of twelve hundred seconds left.
    assert_eq!(t.tadpole_age(), Some(2400));
    let tag = crate::nbt::entity_to_nbt(&t).unwrap();
    assert_eq!(tag.get("Age").and_then(Tag::as_i64), Some(2400));
    let back = crate::nbt::entity_from_nbt("minecraft:tadpole", Vec3::ZERO, &tag, 2).unwrap();
    assert_eq!(back.tadpole_age(), Some(2400));
}

#[test]
fn the_counters_survive_a_save() {
    let w = column("water", 3);
    let mut z = mob("zombie");
    z.in_water = true;
    assert_eq!(ticks_to_convert(&mut z, &w, 650), None);
    let tag = crate::nbt::entity_to_nbt(&z).unwrap();
    assert_eq!(tag.get("InWaterTime").and_then(Tag::as_i64), Some(600));
    assert_eq!(
        tag.get("DrownedConversionTime").and_then(Tag::as_i64),
        Some(250)
    );
    let mut back: Entity<()> = spawned(
        crate::nbt::entity_from_nbt("minecraft:zombie", Vec3::new(0.5, 0.0, 0.5), &tag, 2).unwrap(),
    );
    back.in_water = true;
    assert_eq!(ticks_to_convert(&mut back, &w, 400), Some(251));
    let mut p = mob("piglin");
    assert_eq!(ticks_to_convert(&mut p, &TestWorld::default(), 100), None);
    let tag = crate::nbt::entity_to_nbt(&p).unwrap();
    assert_eq!(tag.get("TimeInOverworld").and_then(Tag::as_i64), Some(100));
}

#[test]
fn a_converted_mob_keeps_what_vanilla_keeps() {
    let mut z = mob("zombie");
    let sword = ItemStack::new(
        magnetite_data::registries::ITEM.id("iron_sword").unwrap() as i32,
        1,
    );
    z.set_equipment(super::super::equip::MAINHAND, sword.clone());
    z.m().x.equip.drop[0] = 2.0;
    z.m().x.persistent = true;
    z.meta
        .set(zombie::DATA_BABY_ID.index, MetaValue::Boolean(true));
    z.yaw = 33.0;
    let d = z.conversion_of(Conversion::Drowned, 3).unwrap();
    assert_eq!(d.kind.name, "minecraft:drowned");
    assert_eq!(d.equipment(super::super::equip::MAINHAND), sword);
    let m = d.mob().unwrap();
    assert!(m.x.persistent && m.x.equip.done);
    assert!((m.x.equip.drop[0] - 2.0).abs() < 1e-6);
    assert!(d.is_young() && (d.yaw - 33.0).abs() < 1e-6);
    // A sheared mooshroom keeps its age but not its health, a hoglin wakes as a nauseous zoglin.
    let mut cow = mob("mooshroom");
    cow.apply_age(-100);
    cow.m().health = 1.0;
    let c = cow.conversion_of(Conversion::Sheared, 3).unwrap();
    assert_eq!(c.kind.name, "minecraft:cow");
    assert_eq!(c.mob().unwrap().x.age, -100);
    assert_eq!(c.mob().unwrap().health, c.mob().unwrap().max_health);
    let z = mob("hoglin")
        .conversion_of(Conversion::Zombified, 3)
        .unwrap();
    assert_eq!(z.kind.name, "minecraft:zoglin");
    assert!(z.has_mob_effect("minecraft:nausea"));
    assert!(mob("cow").conversion_of(Conversion::Sheared, 3).is_none());
}

#[test]
fn lightning_changes_mooshrooms_once_per_bolt_and_charges_creepers() {
    let mut cow = mob("mooshroom");
    let bolt = uuid::Uuid::from_u64_pair(7, 9);
    let mut fx = Vec::new();
    cow.mooshroom_struck(bolt, &mut fx);
    let color = mushroom_cow::DATA_TYPE.index;
    assert_eq!(cow.meta.get(color), Some(&MetaValue::Int(1)));
    cow.mooshroom_struck(bolt, &mut fx);
    assert_eq!(cow.meta.get(color), Some(&MetaValue::Int(1)), "same bolt");
    cow.mooshroom_struck(uuid::Uuid::from_u64_pair(7, 10), &mut fx);
    assert_eq!(cow.meta.get(color), Some(&MetaValue::Int(0)));
    let mut creeper = mob("creeper");
    creeper.charge_creeper();
    assert!(creeper.mob().unwrap().x.powered);
    // The bolt asks the game for the reactions, pigs only outside peaceful.
    let bolt =
        crate::thing::new_static(5, "minecraft:lightning_bolt", Vec3::ZERO, Rng::new(1)).unwrap();
    let near = |name: &str| NearEntity {
        id: 9,
        kind: magnetite_data::entities::by_name(name).unwrap().id,
        size: crate::Size::of_id(magnetite_data::entities::by_name(name).unwrap().id),
        pos: Vec3::ZERO,
        alive: true,
        attackable: true,
        is_player: false,
        love: false,
        adult: true,
    };
    let w = TestWorld::default();
    let mut fx = Vec::new();
    assert!(bolt.lightning_reacts(&near("minecraft:pig"), &w, &mut fx));
    assert!(!bolt.lightning_reacts(&near("minecraft:creeper"), &w, &mut fx));
    assert!(!bolt.lightning_reacts(&near("minecraft:cow"), &w, &mut fx));
    assert_eq!(fx.len(), 2);
}
