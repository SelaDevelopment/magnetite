// Spawn groups share their data.

use super::*;
use crate::spawning::rules::Facts;
use magnetite_entity::Aabb;
use std::cell::Cell;

/// A level of one biome with plain light and no blocks.
struct Biome {
    biome: u32,
    facts: Facts,
    // A chicken close to every spot.
    chicken: Option<i32>,
}

fn level(biome: &str) -> Biome {
    Biome {
        biome: magnetite_world::biome_id(biome),
        facts: Facts {
            dim: 0,
            sea: 63,
            seed: 0,
            difficulty: 2,
            monsters: true,
            thundering: false,
            day_time: 0,
            border: ([0.0, 0.0], 0.0),
        },
        chicken: None,
    }
}

impl SpawnLevel for Biome {
    fn state(&self, _p: [i32; 3]) -> u32 {
        0
    }
    fn sky(&self, _p: [i32; 3]) -> i32 {
        15
    }
    fn block_light(&self, _p: [i32; 3]) -> i32 {
        0
    }
    fn darken(&self) -> i32 {
        0
    }
    fn biome(&self, _p: [i32; 3]) -> Option<u32> {
        Some(self.biome)
    }
    fn surface(&self, _x: i32, _z: i32) -> i32 {
        64
    }
    fn facts(&self) -> &Facts {
        &self.facts
    }
    fn survival_player_near(&self, _at: Vec3, _range: f64) -> bool {
        false
    }
    fn occupied(&self, _b: &Aabb) -> bool {
        false
    }
    fn free_chicken(&self, _b: &Aabb) -> Option<i32> {
        self.chicken
    }
    fn collides(&self, _b: &Aabb) -> bool {
        false
    }
    fn in_structure(&self, _p: [i32; 3], _accept: &dyn Fn(&str) -> bool) -> bool {
        false
    }
    fn inhabited(&self, _p: [i32; 3]) -> i64 {
        3_600_000
    }
}

/// Finalizes a group of mobs of one type.
fn group_of(l: &Biome, name: &str, n: usize, seed: u64) -> (Vec<NewMob>, Group, Vec<Effect>) {
    let k = kind(name).unwrap_or_else(|| panic!("{name}"));
    let mut rng = Rng::xoroshiro(seed as i64);
    let next = Cell::new(1000);
    let reserve = || {
        next.set(next.get() + 1);
        next.get()
    };
    let mut group = Group::None;
    let mut mobs = Vec::new();
    let mut out = Vec::new();
    for i in 0..n {
        let at = Vec3::new(0.5 + i as f64, 64.0, 0.5);
        let mut mob = new_mob(0, k, at, Rng::new(seed ^ i as u64)).expect("a mob");
        let mut cx = Ctx {
            level: l,
            reason: Reason::Natural,
            rng: &mut rng,
            reserve: &reserve,
            out: Vec::new(),
        };
        finalize(&mut mob, &mut group, &mut cx);
        out.extend(cx.out);
        mobs.push(mob);
    }
    (mobs, group, out)
}

fn int(m: &NewMob, index: u8) -> Option<i32> {
    match m.meta.get(index) {
        Some(MetaValue::Int(v)) => Some(*v),
        _ => None,
    }
}

fn holder(m: &NewMob, index: u8) -> Option<i32> {
    match m.meta.get(index) {
        Some(
            MetaValue::WolfVariant(v)
            | MetaValue::CowVariant(v)
            | MetaValue::CatVariant(v)
            | MetaValue::FrogVariant(v),
        ) => Some(*v),
        _ => None,
    }
}

fn baby(m: &NewMob) -> bool {
    m.mob().is_some_and(|x| x.x.age < 0)
}

fn variant_id(registry: &str, name: &str) -> i32 {
    magnetite_data::network::registry(registry)
        .and_then(|r| r.id_of(name))
        .unwrap_or_else(|| panic!("{name}")) as i32
}

#[test]
fn a_horse_herd_shares_one_coat_with_own_markings_and_stats() {
    let l = level("minecraft:plains");
    let index = data::horse::DATA_ID_TYPE_VARIANT.index;
    for seed in 0..20 {
        let (horses, group, _) = group_of(&l, "minecraft:horse", 6, seed);
        let coats: Vec<i32> = horses
            .iter()
            .map(|h| int(h, index).unwrap() & 0xff)
            .collect();
        assert!(coats.iter().all(|c| *c == coats[0] && (0..7).contains(c)));
        assert!(matches!(group, Group::Horse(a, v) if a.size == 6 && v == coats[0]));
        assert!(!baby(&horses[0]), "the first one is grown");
        for h in &horses {
            let m = h.mob().unwrap();
            assert!((15.0..=30.0).contains(&m.max_health), "{}", m.max_health);
            assert_eq!(m.health, m.max_health);
            let markings = int(h, index).unwrap() >> 8;
            assert!((0..5).contains(&markings));
        }
    }
}

#[test]
fn rabbits_share_a_biome_type_and_the_rest_are_babies() {
    for (biome, want) in [
        ("minecraft:snowy_plains", &[1, 3][..]),
        ("minecraft:desert", &[4][..]),
        ("minecraft:plains", &[0, 5, 2][..]),
    ] {
        let l = level(biome);
        for seed in 0..10 {
            let (rabbits, _, _) = group_of(&l, "minecraft:rabbit", 4, seed);
            let types: Vec<i32> = rabbits
                .iter()
                .map(|r| int(r, data::rabbit::DATA_TYPE_ID.index).unwrap())
                .collect();
            assert!(want.contains(&types[0]), "{biome} {types:?}");
            assert!(types.iter().all(|t| *t == types[0]));
            assert!(!baby(&rabbits[0]));
            assert!(
                rabbits[1..].iter().all(baby),
                "a rabbit group has one adult"
            );
        }
    }
}

#[test]
fn foxes_wolves_and_llamas_keep_their_group() {
    let snow = level("minecraft:snowy_taiga");
    let (foxes, _, _) = group_of(&snow, "minecraft:fox", 4, 3);
    assert!(
        foxes
            .iter()
            .all(|f| int(f, data::fox::DATA_TYPE_ID.index) == Some(1))
    );
    // The third fox and later ones are babies.
    assert!(!baby(&foxes[0]) && !baby(&foxes[1]));
    assert!(baby(&foxes[2]) && baby(&foxes[3]));
    let forest = level("minecraft:forest");
    let woods = variant_id("minecraft:wolf_variant", "minecraft:woods");
    let (wolves, _, _) = group_of(&forest, "minecraft:wolf", 5, 9);
    for w in &wolves {
        assert_eq!(holder(w, data::wolf::DATA_VARIANT_ID.index), Some(woods));
        assert!(
            w.meta
                .get(data::wolf::DATA_SOUND_VARIANT_ID.index)
                .is_some()
        );
    }
    for seed in 0..10 {
        let (llamas, _, _) = group_of(&level("minecraft:savanna"), "minecraft:llama", 4, seed);
        let coat = int(&llamas[0], data::llama::DATA_VARIANT_ID.index);
        for l in &llamas {
            assert_eq!(int(l, data::llama::DATA_VARIANT_ID.index), coat);
            let s = int(l, data::llama::DATA_STRENGTH_ID.index).unwrap();
            assert!((1..=5).contains(&s));
        }
    }
}

#[test]
fn ocelots_axolotls_and_polar_bears_bring_babies() {
    let l = level("minecraft:jungle");
    for name in ["minecraft:ocelot", "minecraft:polar_bear"] {
        let (mobs, _, _) = group_of(&l, name, 3, 1);
        assert!(
            !baby(&mobs[0]) && baby(&mobs[1]) && baby(&mobs[2]),
            "{name}"
        );
    }
    for seed in 0..10 {
        let (ax, group, _) = group_of(&level("minecraft:lush_caves"), "minecraft:axolotl", 4, seed);
        let Group::Axolotl(_, two) = group else {
            panic!("axolotl group");
        };
        for a in &ax {
            let v = int(a, data::axolotl::DATA_VARIANT.index).unwrap();
            assert!(two.contains(&v) && (0..4).contains(&v), "{v} {two:?}");
        }
        assert!(!baby(&ax[1]) && baby(&ax[2]));
    }
}

#[test]
fn farm_animals_take_the_climate_variant() {
    let warm = variant_id("minecraft:cow_variant", "minecraft:warm");
    let temperate = variant_id("minecraft:cow_variant", "minecraft:temperate");
    let (cows, _, _) = group_of(&level("minecraft:desert"), "minecraft:cow", 3, 2);
    assert!(
        cows.iter()
            .all(|c| holder(c, data::cow::DATA_VARIANT_ID.index) == Some(warm))
    );
    let (cows, _, _) = group_of(&level("minecraft:plains"), "minecraft:cow", 3, 2);
    assert!(
        cows.iter()
            .all(|c| holder(c, data::cow::DATA_VARIANT_ID.index) == Some(temperate))
    );
    let cold = variant_id("minecraft:frog_variant", "minecraft:cold");
    let (frogs, _, _) = group_of(&level("minecraft:snowy_plains"), "minecraft:frog", 2, 2);
    assert!(
        frogs
            .iter()
            .all(|f| holder(f, data::frog::DATA_VARIANT_ID.index) == Some(cold))
    );
    // Sheep of warm biomes are mostly brown.
    let (sheep, _, _) = group_of(&level("minecraft:savanna"), "minecraft:sheep", 60, 5);
    let brown = sheep
        .iter()
        .filter(|s| s.mob().unwrap().sheep_color == 12)
        .count();
    assert!(brown > 40, "{brown}");
}

#[test]
fn variants_pick_the_highest_priority_that_holds() {
    // A cat outside a swamp hut at full moon may be all black.
    let mut l = level("minecraft:plains");
    let black = variant_id("minecraft:cat_variant", "minecraft:all_black") as u32;
    let picks: Vec<u32> = (0..200)
        .filter_map(|s| {
            select_variant(
                &l,
                "minecraft:cat_variant",
                [0, 64, 0],
                &mut Rng::xoroshiro(s),
            )
        })
        .collect();
    assert!(picks.contains(&black));
    // At new moon the all black cat needs its structure.
    l.facts.day_time = 4 * 24000;
    let picks: Vec<u32> = (0..200)
        .filter_map(|s| {
            select_variant(
                &l,
                "minecraft:cat_variant",
                [0, 64, 0],
                &mut Rng::xoroshiro(s),
            )
        })
        .collect();
    assert!(!picks.is_empty() && !picks.contains(&black));
}

#[test]
fn zombie_groups_are_all_babies_or_all_grown() {
    let l = level("minecraft:plains");
    let index = data::zombie::DATA_BABY_ID.index;
    let mut baby_groups = 0;
    for seed in 0..400 {
        let (zombies, group, _) = group_of(&l, "minecraft:zombie", 4, seed);
        let flags: Vec<bool> = zombies
            .iter()
            .map(|z| matches!(z.meta.get(index), Some(MetaValue::Boolean(true))))
            .collect();
        assert!(flags.iter().all(|f| *f == flags[0]), "seed {seed}");
        assert!(matches!(group, Group::Zombie(z) if z.baby == flags[0]));
        baby_groups += usize::from(flags[0]);
    }
    // One group in twenty is babies.
    assert!((5..50).contains(&baby_groups), "{baby_groups}");
}

#[test]
fn hard_spider_groups_share_an_effect_and_jockeys_ride() {
    let mut l = level("minecraft:plains");
    l.facts.difficulty = 3;
    l.facts.day_time = 3_000_000;
    let mut with_effect = 0;
    let mut jockeys = 0;
    for seed in 0..400 {
        let (_, group, out) = group_of(&l, "minecraft:spider", 3, seed);
        let effects = out
            .iter()
            .filter(|e| matches!(e, Effect::MobEffect(a) if a.spec.duration == -1))
            .count();
        if let Group::Spider(Some(_)) = group {
            with_effect += 1;
            assert_eq!(effects, 3, "every spider of the group gets it");
        } else {
            assert_eq!(effects, 0);
        }
        jockeys += out
            .iter()
            .filter(|e| matches!(e, Effect::Vehicle(VehicleOp::Seat { .. })))
            .count();
    }
    assert!(with_effect > 10, "{with_effect}");
    assert!(jockeys > 0 && jockeys < 40, "{jockeys}");
    // Normal difficulty brings no effects.
    l.facts.difficulty = 2;
    let (_, group, _) = group_of(&l, "minecraft:spider", 3, 1);
    assert_eq!(group, Group::Spider(None));
}

#[test]
fn striders_and_zombie_horses_bring_riders() {
    let l = level("minecraft:soul_sand_valley");
    let mut riders = 0;
    for seed in 0..200 {
        let (_, _, out) = group_of(&l, "minecraft:strider", 1, seed);
        let spawns = out.iter().filter(|e| matches!(e, Effect::Spawn(_))).count();
        let mounts = out
            .iter()
            .filter(|e| matches!(e, Effect::Vehicle(VehicleOp::Seat { .. })))
            .count();
        assert!(spawns >= mounts);
        riders += mounts;
    }
    assert!(riders > 5, "{riders}");
    let (horse, _, out) = group_of(&level("minecraft:plains"), "minecraft:zombie_horse", 1, 4);
    let Some(Effect::Vehicle(VehicleOp::Seat { vehicle, .. })) = out.last() else {
        panic!("a zombie rides the horse");
    };
    assert_eq!(*vehicle, horse[0].id);
    // Peaceful keeps the horse and refuses the zombie.
    let mut calm = level("minecraft:plains");
    calm.facts.difficulty = 0;
    let (_, _, out) = group_of(&calm, "minecraft:zombie_horse", 1, 4);
    assert!(!out.iter().any(|e| matches!(e, Effect::Spawn(_))));
}

#[test]
fn tropical_schools_share_a_pattern_unless_one_swims_alone() {
    let l = level("minecraft:warm_ocean");
    let index = data::tropical_fish::DATA_ID_TYPE_VARIANT.index;
    let mut lone = 0;
    for seed in 0..100 {
        let (fish, group, _) = group_of(&l, "minecraft:tropical_fish", 1, seed);
        let k = kind("minecraft:tropical_fish").unwrap();
        if groups_lone(k, &group) {
            lone += 1;
            continue;
        }
        let (school, _, _) = group_of(&l, "minecraft:tropical_fish", 5, seed);
        let first = int(&school[0], index);
        assert_eq!(int(&fish[0], index), first);
        assert!(school.iter().all(|f| int(f, index) == first));
    }
    assert!((2..30).contains(&lone), "{lone}");
}

fn groups_lone(k: &EntityTypeInfo, g: &Group) -> bool {
    lone_fish(k, g)
}

#[test]
fn baby_zombies_climb_on_a_chicken_that_is_there() {
    let mut l = level("minecraft:plains");
    l.chicken = Some(77);
    let index = data::zombie::DATA_BABY_ID.index;
    let (mut old, mut new) = (0, 0);
    for seed in 0..2500 {
        let (mobs, _, out) = group_of(&l, "minecraft:zombie", 1, seed * 7919);
        let baby = matches!(mobs[0].meta.get(index), Some(MetaValue::Boolean(true)));
        for f in &out {
            match f {
                Effect::Vehicle(VehicleOp::Jockey { passenger, chicken }) => {
                    assert_eq!((*passenger, *chicken, baby), (mobs[0].id, 77, true));
                    old += 1;
                }
                Effect::Spawn(c) if c.kind.name == "minecraft:chicken" => {
                    let mark = c.kept("IsChickenJockey").cloned();
                    assert_eq!(mark, Some(magnetite_nbt::Tag::Byte(1)));
                    new += 1;
                }
                _ => {}
            }
        }
    }
    assert!(old > 0 && new > 0, "{old} {new}");
}

#[test]
fn a_drowned_with_a_trident_may_ride_a_zombie_nautilus() {
    let l = level("minecraft:ocean");
    let mut rides = 0;
    for seed in 0..2500 {
        let (mobs, _, out) = group_of(&l, "minecraft:drowned", 1, seed * 7919);
        let item = mobs[0].equipment(magnetite_entity::mob::equip::MAINHAND);
        let trident = magnetite_entity::item_info::item_name(item.item) == "trident";
        let mount = |f: &&Effect| matches!(f, Effect::Spawn(e) if e.kind.name == "minecraft:zombie_nautilus");
        let mounts = out.iter().filter(mount).count();
        assert!(mounts == 0 || trident, "seed {seed}");
        rides += mounts;
    }
    assert!(rides > 0);
}

#[test]
fn a_school_follows_the_fish_that_chose_its_look() {
    let l = level("minecraft:warm_ocean");
    let k = kind("minecraft:tropical_fish").unwrap();
    let school = (0..100).find_map(|seed| {
        let (fish, group, _) = group_of(&l, "minecraft:tropical_fish", 4, seed);
        (!groups_lone(k, &group)).then_some((fish, group))
    });
    let (fish, group) = school.expect("a school");
    assert!(matches!(group, Group::Tropical(leader, _) if leader == fish[0].id));
}
