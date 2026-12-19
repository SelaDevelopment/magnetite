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

fn feet(who: &LootEntity) -> Wearer<'_> {
    Wearer {
        slot: "feet",
        who,
        pos: Vec3::ZERO,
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
fn knockback_breach_and_density_values() {
    let zombie = mob("zombie");
    let kb = enchanted_stack("iron_sword", &[("knockback", 2)]);
    assert_eq!(damage_on("knockback", &kb, &zombie, 0.0), 2.0);
    let breach = enchanted_stack("mace", &[("breach", 4)]);
    let frac = 0.8f32;
    let want = frac + (-0.15f32 + -0.15f32 * 3.0);
    assert_eq!(
        damage_on("armor_effectiveness", &breach, &zombie, frac),
        want
    );
    let density = enchanted_stack("mace", &[("density", 5)]);
    let per = damage_on("smash_damage_per_fallen_block", &density, &zombie, 0.0);
    assert_eq!(per, 0.5 + 0.5 * 4.0);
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

#[test]
fn fire_aspect_and_bane_fire_after_a_direct_hit() {
    let attacker = player();
    let mut spider = mob("spider");
    spider.equipment = Vec::new();
    let attack = melee(&attacker);
    let hit = HitParties {
        victim: &spider,
        victim_pos: Vec3::new(1.0, 0.0, 0.0),
        attack: &attack,
        attacker: Some((1, Vec3::ZERO)),
        direct: Some((1, Vec3::ZERO)),
        lone: false,
        world: None,
    };
    let sword = enchanted_stack(
        "iron_sword",
        &[("fire_aspect", 2), ("bane_of_arthropods", 2)],
    );
    let fired = post_attack(&hit, Some(&sword), &mut Rng::new(5));
    assert_eq!(fired.len(), 2, "{fired:?}");
    let ignite = fired
        .iter()
        .find(|f| f.effect["type"] == "minecraft:ignite")
        .expect("fire aspect");
    assert_eq!(ignite.target, 2);
    assert_eq!(level_field(&ignite.effect, "duration", ignite.level), 8.0);
    let slow = fired
        .iter()
        .find(|f| f.effect["type"] == "minecraft:apply_mob_effect")
        .expect("bane slowness");
    assert_eq!(level_field(&slow.effect, "max_duration", slow.level), 2.0);
    // An arrow is not a direct hit.
    let arrow = LootAttack {
        direct: Some(LootEntity {
            id: 9,
            kind: "minecraft:arrow".into(),
            ..Default::default()
        }),
        ..attack.clone()
    };
    let shot = HitParties {
        attack: &arrow,
        ..hit
    };
    assert!(post_attack(&shot, Some(&sword), &mut Rng::new(5)).is_empty());
}

#[test]
fn wind_burst_needs_a_fall() {
    let mut attacker = player();
    let victim = mob("zombie");
    let mace = enchanted_stack("mace", &[("wind_burst", 1)]);
    let fire = |a: &LootEntity| {
        let attack = melee(a);
        let hit = HitParties {
            victim: &victim,
            victim_pos: Vec3::ZERO,
            attack: &attack,
            attacker: Some((1, Vec3::ZERO)),
            direct: Some((1, Vec3::ZERO)),
            lone: false,
            world: None,
        };
        post_attack(&hit, Some(&mace), &mut Rng::new(2))
    };
    attacker.fall_distance = 1.0;
    assert!(fire(&attacker).is_empty());
    attacker.fall_distance = 3.0;
    let f = fire(&attacker);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].target, 1, "the burst lands on the attacker");
    let kb = level_field(&f[0].effect, "knockback_multiplier", f[0].level);
    assert_eq!(kb, 1.2);
}

#[test]
fn attribute_enchantments_give_vanilla_modifiers() {
    let sword = enchanted_stack("diamond_sword", &[("sweeping_edge", 3)]);
    let m = attribute_mods(&sword, "mainhand");
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].attribute, "sweeping_damage_ratio");
    assert_eq!(m[0].id, "minecraft:enchantment.sweeping_edge/mainhand");
    assert_eq!(m[0].amount, 0.75);
    assert!(attribute_mods(&sword, "offhand").is_empty());
    let boots = enchanted_stack("diamond_boots", &[("depth_strider", 3)]);
    let d = attribute_mods(&boots, "feet");
    assert_eq!(d[0].attribute, "water_movement_efficiency");
    assert_eq!(d[0].amount, f64::from(0.33333334f32 + 0.33333334f32 * 2.0));
    let legs = enchanted_stack("diamond_leggings", &[("swift_sneak", 3)]);
    let s = attribute_mods(&legs, "legs");
    assert_eq!(s[0].attribute, "sneaking_speed");
    assert_eq!(s[0].amount, f64::from(0.15f32 + 0.15f32 * 2.0));
}

#[test]
fn soul_speed_turns_on_over_soul_sand_and_off_again() {
    let boots = enchanted_stack("diamond_boots", &[("soul_speed", 3)]);
    let soul = magnetite_data::blocks::default_state("minecraft:soul_sand").unwrap();
    let stone = magnetite_data::blocks::default_state("minecraft:stone").unwrap();
    // In the air over soul sand.
    let mut who = player();
    who.below = Some(soul);
    let mut active = Vec::new();
    let mut out = Vec::new();
    let w = feet(&who);
    location_changed(&boots, w, &mut active, &mut Rng::new(4), &mut out);
    let adds: Vec<&AttrMod> = out
        .iter()
        .filter_map(|o| match o {
            LocationOut::AddAttr(m) => Some(m),
            _ => None,
        })
        .collect();
    assert_eq!(adds.len(), 2, "{out:?}");
    assert_eq!(adds[0].attribute, "movement_speed");
    assert_eq!(adds[0].amount, f64::from(0.0405f32 + 0.0105f32 * 2.0));
    assert_eq!(adds[0].id, "minecraft:enchantment.soul_speed/feet");
    assert_eq!(adds[1].attribute, "movement_efficiency");
    assert_eq!(active.len(), 1);
    // Still in the air over stone it stays on without adding the modifiers again.
    who.below = Some(stone);
    out.clear();
    let w = feet(&who);
    location_changed(&boots, w, &mut active, &mut Rng::new(4), &mut out);
    assert!(out.is_empty(), "{out:?}");
    assert_eq!(active.len(), 1);
    // Landing on stone turns it off.
    who.moving.on_ground = true;
    let w = feet(&who);
    location_changed(&boots, w, &mut active, &mut Rng::new(4), &mut out);
    let removed = out
        .iter()
        .filter(|o| matches!(o, LocationOut::RemoveAttr(_)))
        .count();
    assert_eq!(removed, 2);
    assert!(active.is_empty());
}

#[test]
fn frost_walker_fires_on_the_ground_only() {
    let boots = enchanted_stack("diamond_boots", &[("frost_walker", 2)]);
    let mut who = player();
    let mut active = Vec::new();
    let mut out = Vec::new();
    let w = feet(&who);
    location_changed(&boots, w, &mut active, &mut Rng::new(4), &mut out);
    assert!(out.is_empty());
    who.moving.on_ground = true;
    let w = feet(&who);
    location_changed(&boots, w, &mut active, &mut Rng::new(4), &mut out);
    let LocationOut::Fire(f) = &out[0] else {
        panic!("{out:?}");
    };
    assert_eq!(f.effect["type"], "minecraft:replace_disk");
    assert_eq!(level_field(&f.effect, "radius", f.level), 4.0);
    // Boots of frost walker make magma blocks harmless.
    let hot = LootAttack {
        damage: "minecraft:hot_floor".into(),
        ..Default::default()
    };
    let ctx = EnchantContext {
        this: Some(&who),
        attack: Some(&hot),
        origin: Some([0.0; 3]),
        ..Default::default()
    };
    let worn = vec![("feet", boots)];
    assert!(immune(&worn, ctx, &mut Rng::new(1)));
}

#[test]
fn unbreaking_spares_wear_like_vanilla_odds() {
    let mut rng = Rng::new(11);
    let pick = enchanted_stack("diamond_pickaxe", &[("unbreaking", 3)]);
    let kept: i32 = (0..4000)
        .map(|_| durability_change(&pick, 1, &mut rng))
        .sum();
    // A tool keeps one point of wear in four with unbreaking three.
    assert!((900..1100).contains(&kept), "{kept}");
    let mut sword = enchanted_stack("diamond_sword", &[]);
    assert!(!wear(&mut sword, 1, &mut rng));
    assert_eq!(item_info::damage(&sword), 1);
    set_damage(&mut sword, 1560);
    assert!(wear(&mut sword, 1, &mut rng));
    assert!(sword.is_empty());
}

#[test]
fn looting_of_a_player_makes_gear_drop_more_often() {
    let victim = mob("zombie");
    let chance = |mut killer: LootEntity, slot: &'static str| {
        let sword = enchanted_stack("diamond_sword", &[("looting", 3)]);
        killer.equipment = vec![(slot, sword)];
        let attack = melee(&killer);
        let ctx = EnchantContext {
            this: Some(&victim),
            attack: Some(&attack),
            origin: Some([0.0; 3]),
            ..Default::default()
        };
        equipment_drop_chance(ctx, 0.085, &mut Rng::new(1))
    };
    assert!((chance(player(), "mainhand") - 0.115).abs() < 1.0e-6);
    assert_eq!(chance(player(), "offhand"), 0.085);
    assert_eq!(chance(mob("skeleton"), "mainhand"), 0.085);
}
