// Enchantment effect values checked against the vanilla numbers.

use super::*;

fn mob(kind: &str) -> LootEntity {
    LootEntity {
        id: 2,
        kind: format!("minecraft:{kind}"),
        living: true,
        ..Default::default()
    }
}

fn player() -> LootEntity {
    LootEntity {
        id: 1,
        kind: "minecraft:player".into(),
        living: true,
        ..Default::default()
    }
}

fn melee(attacker: &LootEntity) -> LootAttack {
    LootAttack {
        damage: "minecraft:player_attack".into(),
        source: Some(attacker.clone()),
        direct: Some(attacker.clone()),
        attacker: Some(attacker.clone()),
        direct_attacker: Some(attacker.clone()),
        player: Some(attacker.clone()),
    }
}

fn damage_on(component: &str, weapon: &ItemStack, victim: &LootEntity, base: f32) -> f32 {
    let p = player();
    let attack = melee(&p);
    let ctx = EnchantContext {
        this: Some(victim),
        attack: Some(&attack),
        origin: Some([0.0; 3]),
        ..Default::default()
    };
    modify_value(component, weapon, ctx, base, &mut Rng::new(1))
}

#[test]
fn sharpness_smite_and_bane_add_vanilla_damage() {
    let zombie = mob("zombie");
    let cow = mob("cow");
    let spider = mob("spider");
    let sharp = enchanted_stack("diamond_sword", &[("sharpness", 5)]);
    // A diamond sword hits for seven.
    assert_eq!(damage_on("damage", &sharp, &zombie, 7.0), 10.0);
    assert_eq!(damage_on("damage", &sharp, &cow, 7.0), 10.0);
    let smite = enchanted_stack("diamond_sword", &[("smite", 5)]);
    assert_eq!(damage_on("damage", &smite, &zombie, 7.0), 19.5);
    assert_eq!(damage_on("damage", &smite, &cow, 7.0), 7.0);
    let bane = enchanted_stack("diamond_sword", &[("bane_of_arthropods", 3)]);
    assert_eq!(damage_on("damage", &bane, &spider, 7.0), 14.5);
    assert_eq!(damage_on("damage", &bane, &zombie, 7.0), 7.0);
    let impaling = enchanted_stack("trident", &[("impaling", 2)]);
    assert_eq!(damage_on("damage", &impaling, &mob("cod"), 9.0), 14.0);
    assert_eq!(damage_on("damage", &impaling, &cow, 9.0), 9.0);
    let plain = enchanted_stack("diamond_sword", &[]);
    assert_eq!(damage_on("damage", &plain, &zombie, 7.0), 7.0);
}

#[test]
fn protection_counts_worn_slots_only() {
    let mut victim = player();
    victim.equipment = vec![
        (
            "chest",
            enchanted_stack("diamond_chestplate", &[("protection", 4)]),
        ),
        (
            "feet",
            enchanted_stack("diamond_boots", &[("fire_protection", 4)]),
        ),
        (
            "mainhand",
            enchanted_stack("diamond_helmet", &[("protection", 4)]),
        ),
    ];
    let hit = |kind: &str| LootAttack {
        damage: kind.into(),
        ..Default::default()
    };
    let total = |a: &LootAttack| {
        let ctx = EnchantContext {
            this: Some(&victim),
            attack: Some(a),
            origin: Some([0.0; 3]),
            ..Default::default()
        };
        let worn = victim.equipment.clone();
        modify_worn_value("damage_protection", &worn, ctx, 0.0, &mut Rng::new(3))
    };
    // A helmet held in the hand protects nothing.
    assert_eq!(total(&hit("minecraft:mob_attack")), 4.0);
    assert_eq!(total(&hit("minecraft:in_fire")), 4.0 + 8.0);
    assert_eq!(total(&hit("minecraft:out_of_world")), 0.0);
}
