// Unit tests of the gear mobs spawn with.

use super::*;
use crate::entity::{Entity, spawned};
use crate::math::{Rng, Vec3};

fn fresh(name: &str, seed: u64) -> Entity<()> {
    let kind = magnetite_data::entities::by_name(name).expect("a type");
    spawned(crate::mob::new_mob(1, kind, Vec3::ZERO, Rng::new(seed)).expect("a mob"))
}

#[test]
fn a_bare_head_gets_a_pumpkin_one_time_in_four() {
    let (mut carved, mut lit) = (0, 0);
    for seed in 0..4000 {
        let mut e = fresh("zombie", seed);
        e.wear_pumpkin();
        let hat = e.equipment(HEAD);
        if hat.is_empty() {
            continue;
        }
        match item_info::item_name(hat.item) {
            "carved_pumpkin" => carved += 1,
            "jack_o_lantern" => lit += 1,
            other => panic!("{other}"),
        }
        assert_eq!(e.m().x.equip.drop[HEAD], 0.0);
    }
    assert!((900..1100).contains(&(carved + lit)), "{carved} {lit}");
    assert!((60..140).contains(&lit), "{lit}");
    let mut e = fresh("skeleton", 1);
    e.set_equipment(HEAD, stack("iron_helmet"));
    (0..50).for_each(|_| e.wear_pumpkin());
    assert_eq!(item_info::item_name(e.equipment(HEAD).item), "iron_helmet");
}

#[test]
fn every_skeleton_spawns_with_its_weapon() {
    for (name, held) in [
        ("skeleton", "bow"),
        ("stray", "bow"),
        ("bogged", "bow"),
        ("parched", "bow"),
        ("wither_skeleton", "stone_sword"),
    ] {
        let mut e = fresh(name, 5);
        e.finalize_equipment(2, 0.0);
        assert_eq!(item_info::item_name(e.equipment(MAINHAND).item), held);
    }
}

#[test]
fn hard_places_enchant_the_gear_mobs_spawn_with() {
    let enchanted = |name: &str, special: f32| {
        let has = |seed: &u64| {
            let mut e = fresh(name, *seed * 7919);
            e.finalize_equipment(3, special);
            !item_info::enchantments(&e.equipment(MAINHAND)).is_empty()
        };
        (0..2000).filter(has).count()
    };
    let bows = enchanted("skeleton", 1.0);
    assert!((400..600).contains(&bows), "{bows}");
    assert_eq!(enchanted("skeleton", 0.0), 0);
    assert_eq!(enchanted("wither_skeleton", 1.0), 0);
    let easy = enchanted("pillager", 0.0);
    assert!((1..20).contains(&easy), "{easy}");
}

#[test]
fn gear_drops_worn_out_unless_the_mob_picked_it_up() {
    let blow = crate::DamageSource::player_attack(40, Vec3::ZERO);
    let drop = |seed: u64, chance: f32, item: ItemStack, by_player: bool| {
        let mut e = fresh("zombie", seed);
        e.set_equipment(HEAD, item);
        e.m().x.equip.drop[HEAD] = chance;
        let mut out = Vec::new();
        e.drop_equipment(by_player, &blow, &mut out);
        out.first().map(item_info::damage)
    };
    let mut wear = Vec::new();
    for seed in 0..200 {
        let worn = drop(seed, 1.0, stack("iron_helmet"), true);
        wear.push(worn.expect("a helmet"));
        assert_eq!(drop(seed, 1.0, stack("iron_helmet"), false), None);
        assert_eq!(drop(seed, 2.0, stack("iron_helmet"), false), Some(0));
        let cursed = enchant_fx::enchanted_stack("iron_helmet", &[("vanishing_curse", 1)]);
        assert_eq!(drop(seed, 2.0, cursed, true), None);
    }
    assert!(wear.iter().all(|d| (4..=165).contains(d)));
    wear.sort_unstable();
    wear.dedup();
    assert!(wear.len() > 50);
}

#[test]
fn saddles_always_drop_once_a_player_put_them_on() {
    let blow = crate::DamageSource::player_attack(40, Vec3::ZERO);
    let pig = |seed: u64, put: bool| {
        let mut e = fresh("pig", seed * 7919);
        match put {
            true => e.hold(SADDLE, stack("saddle")),
            false => e.set_equipment(SADDLE, stack("saddle")),
        }
        e
    };
    let drops = |put: bool, by_player: bool| {
        let falls = |seed: &u64| {
            let mut out = Vec::new();
            pig(*seed, put).drop_equipment(by_player, &blow, &mut out);
            !out.is_empty()
        };
        (0..400).filter(falls).count()
    };
    assert_eq!((drops(true, false), drops(false, false)), (400, 0));
    let some = drops(false, true);
    assert!((10..70).contains(&some), "{some}");
    let mut tag = Compound::new();
    pig(1, true).m().save_equipment(&mut tag);
    let mut back = fresh("pig", 2);
    back.m().load_equipment(&tag);
    assert_eq!(back.m().x.equip.drop[SADDLE], 2.0);
    assert!(!back.equipment(SADDLE).is_empty());
}

#[test]
fn some_monsters_get_their_own_gear_and_strength() {
    let of = |name: &str, seed: u64| {
        let mut e = fresh(name, seed);
        e.finalize_equipment(3, 1.0);
        e
    };
    for seed in 0..200 {
        let d = of("drowned", seed);
        assert!(
            [FEET, LEGS, CHEST, HEAD]
                .iter()
                .all(|s| d.equipment(*s).is_empty())
        );
    }
    let bow = of("illusioner", 1).equipment(MAINHAND);
    assert_eq!(item_info::item_name(bow.item), "bow");
    let hit = of("wither_skeleton", 1).mob_attribute("attack_damage");
    assert_eq!(hit.map(|(a, _)| a.base), Some(4.0));
}

#[test]
fn bastion_piglins_wear_enchanted_gear_on_hard_worlds() {
    let enchanted = |special: f32| {
        let worn = |seed| {
            let mut e = fresh("piglin", seed);
            e.set_equipment(MAINHAND, stack("golden_sword"));
            e.finalize_bastion_piglin(special);
            e.equipment(MAINHAND) != stack("golden_sword")
        };
        (0..200).filter(|s| worn(s * 7919)).count()
    };
    assert_eq!(enchanted(0.0), 0);
    assert!((25..80).contains(&enchanted(1.0)), "{}", enchanted(1.0));
}
