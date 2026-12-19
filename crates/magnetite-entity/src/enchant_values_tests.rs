// Unit tests of the numbers enchantments change.

use super::*;
use crate::enchant_fx::enchanted_stack;

fn rng() -> Rng {
    Rng::new(3)
}

fn someone() -> LootEntity {
    LootEntity {
        id: 1,
        kind: "minecraft:player".into(),
        living: true,
        ..Default::default()
    }
}

#[test]
fn multishot_adds_arrows_and_spread() {
    let who = someone();
    let of = |level: i32| {
        let bow = enchanted_stack("crossbow", &[("multishot", level)]);
        let count = projectile_count(&bow, &who, Vec3::ZERO, &mut rng());
        (count, projectile_spread(&bow, &who, Vec3::ZERO, &mut rng()))
    };
    assert_eq!(of(1), (3, 10.0));
    assert_eq!(of(2), (5, 20.0));
    let plain = enchanted_stack("crossbow", &[]);
    assert_eq!(projectile_count(&plain, &who, Vec3::ZERO, &mut rng()), 1);
}

#[test]
fn infinity_spares_plain_arrows_only() {
    let bow = enchanted_stack("bow", &[("infinity", 1)]);
    let cost = |ammo: &str| ammo_use(&bow, &enchanted_stack(ammo, &[]), &mut rng());
    assert_eq!(cost("arrow"), 0);
    assert_eq!(cost("spectral_arrow"), 1);
    let arrow = enchanted_stack("arrow", &[]);
    assert_eq!(
        ammo_use(&enchanted_stack("bow", &[]), &arrow, &mut rng()),
        1
    );
}

#[test]
fn quick_charge_loads_faster_with_its_own_sound() {
    let bow = |level: i32| enchanted_stack("crossbow", &[("quick_charge", level)]);
    assert_eq!(
        load_ticks(&enchanted_stack("crossbow", &[]), &mut rng()),
        25
    );
    let ticks: Vec<i32> = (1..=6).map(|l| load_ticks(&bow(l), &mut rng())).collect();
    assert_eq!(ticks, [20, 15, 10, 5, 0, 0]);
    let sounds = load_sounds(&bow(5));
    let start = sounds.start.as_deref();
    assert_eq!(start, Some("minecraft:item.crossbow.quick_charge_3"));
    assert_eq!(sounds.mid, None);
    let plain = load_sounds(&enchanted_stack("crossbow", &[]));
    let mid = plain.mid.as_deref();
    assert_eq!(mid, Some("minecraft:item.crossbow.loading_middle"));
}

#[test]
fn tridents_read_their_strength_and_sound() {
    let trident = |name: &str, level: i32| enchanted_stack("trident", &[(name, level)]);
    let strength = |level: i32| spin_strength(&trident("riptide", level), &mut rng());
    assert_eq!([1, 2, 3].map(strength), [1.5, 2.25, 3.0]);
    let sound = trident_sound(&trident("riptide", 2));
    assert_eq!(sound, "minecraft:item.trident.riptide_2");
    let loyal = trident("loyalty", 3);
    assert_eq!(trident_sound(&loyal), "minecraft:item.trident.throw");
    assert_eq!(return_speed(&loyal, &someone(), Vec3::ZERO, &mut rng()), 3);
}

#[test]
fn mending_and_silk_touch_change_experience() {
    let sword = enchanted_stack("iron_sword", &[("mending", 1)]);
    assert_eq!(repaired(&sword, 7, &mut rng()), 14);
    let silk = enchanted_stack("iron_pickaxe", &[("silk_touch", 1)]);
    assert_eq!(block_experience(&silk, 5, &mut rng()), 0);
    let plain = enchanted_stack("iron_pickaxe", &[]);
    assert_eq!(block_experience(&plain, 5, &mut rng()), 5);
}
