// The spawn rules of each type on a hand built level.

use super::*;
use std::cell::RefCell;

/// A level of a few blocks with even light, a biome and switches for the entity reads.
struct Mock {
    blocks: RefCell<HashMap<[i32; 3], u32>>,
    sky: i32,
    block: i32,
    darken: i32,
    biome: Option<u32>,
    surface: i32,
    facts: Facts,
    player_near: bool,
    occupied: bool,
}

impl Mock {
    fn new() -> Self {
        Self {
            blocks: RefCell::new(HashMap::new()),
            sky: 0,
            block: 0,
            darken: 0,
            biome: Some(magnetite_world::biome_id("minecraft:plains")),
            surface: 100,
            facts: Facts {
                dim: 0,
                sea: 63,
                seed: 0,
                difficulty: 2,
                thundering: false,
                day_time: 0,
                border: ([0.0, 0.0], 0.0),
            },
            player_near: false,
            occupied: false,
        }
    }

    fn set(&self, p: [i32; 3], name: &str) {
        let s = blocks::default_state(name).unwrap_or_else(|| panic!("{name}"));
        self.blocks.borrow_mut().insert(p, s);
    }

    // A floor block under the spot at y 64.
    fn floor(self, name: &str) -> Self {
        self.set([0, 63, 0], name);
        self
    }

    fn lit(mut self, sky: i32, block: i32) -> Self {
        self.sky = sky;
        self.block = block;
        self
    }

    fn biome(mut self, name: &str) -> Self {
        self.biome = Some(magnetite_world::biome_id(name));
        self
    }
}

impl SpawnLevel for Mock {
    fn state(&self, p: [i32; 3]) -> u32 {
        self.blocks.borrow().get(&p).copied().unwrap_or(0)
    }
    fn sky(&self, _p: [i32; 3]) -> i32 {
        self.sky
    }
    fn block_light(&self, _p: [i32; 3]) -> i32 {
        self.block
    }
    fn darken(&self) -> i32 {
        self.darken
    }
    fn biome(&self, _p: [i32; 3]) -> Option<u32> {
        self.biome
    }
    fn surface(&self, _x: i32, _z: i32) -> i32 {
        self.surface
    }
    fn facts(&self) -> &Facts {
        &self.facts
    }
    fn survival_player_near(&self, _at: Vec3, _range: f64) -> bool {
        self.player_near
    }
    fn occupied(&self, _b: &Aabb) -> bool {
        self.occupied
    }
    fn collides(&self, b: &Aabb) -> bool {
        let p = [
            mth::floor(b.min.x),
            mth::floor(b.min.y),
            mth::floor(b.min.z),
        ];
        !blocks::collision_boxes(self.state(p)).is_empty()
    }
    fn in_structure(&self, _p: [i32; 3], _accept: &dyn Fn(&str) -> bool) -> bool {
        false
    }
    fn inhabited(&self, _p: [i32; 3]) -> i64 {
        0
    }
}

const AT: [i32; 3] = [0, 64, 0];

fn kind(name: &str) -> &'static EntityTypeInfo {
    magnetite_data::entities::by_name(name).unwrap_or_else(|| panic!("{name}"))
}

// How often the rules of a type pass in a level over many random draws.
fn passes(l: &Mock, name: &str) -> usize {
    let k = kind(name);
    (0..400)
        .filter(|&s| rules_ok(l, k, AT, &mut Rng::xoroshiro(s)))
        .count()
}

fn always(l: &Mock, name: &str) -> bool {
    passes(l, name) == 400
}

fn never(l: &Mock, name: &str) -> bool {
    passes(l, name) == 0
}

#[test]
fn every_registered_type_has_its_placement() {
    assert_eq!(placement(kind("minecraft:zombie")), Placement::Ground);
    assert_eq!(placement(kind("minecraft:cod")), Placement::Water);
    assert_eq!(placement(kind("minecraft:drowned")), Placement::Water);
    assert_eq!(placement(kind("minecraft:axolotl")), Placement::Water);
    assert_eq!(placement(kind("minecraft:strider")), Placement::Lava);
    assert_eq!(placement(kind("minecraft:fox")), Placement::Anywhere);
    assert_eq!(placement(kind("minecraft:bat")), Placement::Ground);
    // Types SpawnPlacements leaves out have no restrictions.
    assert_eq!(
        placement(kind("minecraft:zombie_nautilus")),
        Placement::Anywhere
    );
    assert!(leaves_heightmap(kind("minecraft:ocelot")));
    assert!(leaves_heightmap(kind("minecraft:parrot")));
    assert!(!leaves_heightmap(kind("minecraft:cow")));
}

#[test]
fn floors_follow_the_block_exceptions() {
    let state = |n: &str| blocks::default_state(n).unwrap();
    let zombie = kind("minecraft:zombie");
    assert!(valid_spawn(state("stone"), zombie));
    assert!(!valid_spawn(state("glass"), zombie));
    assert!(!valid_spawn(state("bedrock"), zombie));
    assert!(!valid_spawn(state("oak_trapdoor"), zombie));
    assert!(!valid_spawn(state("oak_leaves"), zombie));
    assert!(valid_spawn(state("oak_leaves"), kind("minecraft:ocelot")));
    assert!(!valid_spawn(state("ice"), zombie));
    assert!(valid_spawn(state("ice"), kind("minecraft:polar_bear")));
    assert!(!valid_spawn(state("magma_block"), zombie));
    assert!(valid_spawn(
        state("magma_block"),
        kind("minecraft:zombified_piglin")
    ));
    assert!(valid_spawn(state("soul_sand"), zombie));
    // Glowing blocks and half slabs are no floor.
    assert!(!valid_spawn(state("glowstone"), zombie));
    assert!(!valid_spawn(state("stone_slab"), zombie));
    // Spots inside blocks.
    assert!(empty_spawn_block(0, zombie));
    assert!(!empty_spawn_block(state("water"), zombie));
    assert!(!empty_spawn_block(state("stone"), zombie));
    assert!(!empty_spawn_block(state("lever"), zombie));
    assert!(!empty_spawn_block(state("sweet_berry_bush"), zombie));
    assert!(empty_spawn_block(
        state("sweet_berry_bush"),
        kind("minecraft:fox")
    ));
    assert!(!empty_spawn_block(state("fire"), zombie));
    assert!(empty_spawn_block(state("fire"), kind("minecraft:blaze")));
    // Walkers stand inside short blocks but not fences.
    assert!(pathfindable_land(state("short_grass")));
    assert!(!pathfindable_land(state("oak_fence")));
    assert!(!pathfindable_land(state("stone")));
}

#[test]
fn ground_water_and_lava_spots() {
    let l = Mock::new().floor("stone");
    let zombie = kind("minecraft:zombie");
    assert!(position_ok(&l, zombie, AT));
    l.set([0, 65, 0], "stone");
    assert!(!position_ok(&l, zombie, AT), "no head room");
    let w = Mock::new();
    w.set(AT, "water");
    assert!(position_ok(&w, kind("minecraft:cod"), AT));
    assert!(!position_ok(&w, zombie, AT));
    w.set([0, 65, 0], "stone");
    assert!(
        !position_ok(&w, kind("minecraft:cod"), AT),
        "a full block above"
    );
    let lava = Mock::new();
    lava.set(AT, "lava");
    assert!(position_ok(&lava, kind("minecraft:strider"), AT));
    // Outside the world border nothing stands.
    let mut b = Mock::new().floor("stone");
    b.facts.border = ([100.0, 100.0], 10.0);
    assert!(!position_ok(&b, zombie, AT));
}

#[test]
fn monsters_need_the_dark_and_any_light_ones_do_not() {
    let dark = Mock::new().floor("stone");
    assert!(passes(&dark, "minecraft:zombie") > 0);
    // A torch lights the spot, the overworld allows no block light at all.
    let torch = Mock::new().floor("stone").lit(0, 1);
    assert!(never(&torch, "minecraft:zombie"));
    assert!(always(&torch, "minecraft:blaze"));
    assert!(always(&torch, "minecraft:zoglin"));
    // Daylight keeps them away, the night darkens the sky.
    let day = Mock::new().floor("stone").lit(15, 0);
    assert!(never(&day, "minecraft:skeleton"));
    let mut night = Mock::new().floor("stone").lit(15, 0);
    night.darken = 11;
    assert!(passes(&night, "minecraft:skeleton") > 0);
    // The nether tolerates block light up to its limit.
    let mut nether = Mock::new().floor("netherrack").lit(0, 7);
    nether.facts.dim = 1;
    assert!(passes(&nether, "minecraft:skeleton") > 0);
    // Glass is no floor for any of them.
    let glass = Mock::new().floor("glass");
    assert!(never(&glass, "minecraft:zombie"));
    assert!(never(&glass, "minecraft:blaze"));
}

#[test]
fn husks_and_strays_need_the_sky() {
    let cave = Mock::new().floor("sand");
    assert!(never(&cave, "minecraft:husk"));
    assert!(never(&cave, "minecraft:stray"));
    assert!(passes(&cave, "minecraft:zombie") > 0);
    let mut open = Mock::new().floor("sand").lit(15, 0);
    open.darken = 11;
    assert!(passes(&open, "minecraft:husk") > 0);
    assert!(passes(&open, "minecraft:stray") > 0);
    assert!(passes(&open, "minecraft:parched") > 0);
}

#[test]
fn frostbites_and_strays_skip_the_sky_in_cold_caves() {
    assert_eq!(placement(kind("minecraft:frostbite")), Placement::Ground);
    let cave = Mock::new().floor("stone");
    assert!(never(&cave, "minecraft:frostbite"));
    let mut open = Mock::new().floor("stone").lit(15, 0);
    open.darken = 11;
    assert!(passes(&open, "minecraft:frostbite") > 0);
    // Like checkColdVariantSpawnRules, the cold underground biomes need no sky.
    let ice_cave = Mock::new().floor("stone").biome("minecraft:ice_caves");
    assert!(passes(&ice_cave, "minecraft:frostbite") > 0);
    assert!(passes(&ice_cave, "minecraft:stray") > 0);
    // Brittle ice takes only polar bears, like ice.
    assert!(never(&Mock::new().floor("brittle_ice"), "minecraft:zombie"));
}

#[test]
fn slimes_come_from_slime_chunks_and_moonlit_swamps() {
    // Slime chunks match the vanilla formula for seed 0.
    for (x, z) in [(-8, 0), (-8, 1), (-8, 4), (-7, 1), (-5, 5), (-4, -8)] {
        assert!(slime_chunk(0, x, z), "{x} {z}");
    }
    assert!(!slime_chunk(0, -8, 2));
    assert_eq!(
        (-8..8)
            .flat_map(|x| (-8..8).map(move |z| (x, z)))
            .filter(|&(x, z)| slime_chunk(0, x, z))
            .count(),
        20
    );
    let k = kind("minecraft:slime");
    let at = |x: i32, y: i32| [x * 16 + 3, y, 5];
    let level = Mock::new();
    for y in [10, 64] {
        level.set([at(-8, y)[0], y - 1, 5], "stone");
        level.set([at(-9, y)[0], y - 1, 5], "stone");
    }
    let count = |p: [i32; 3]| {
        (0..400)
            .filter(|&s| rules_ok(&level, k, p, &mut Rng::xoroshiro(s)))
            .count()
    };
    // Deep in a slime chunk about one try in ten passes, elsewhere none.
    let deep = count([at(-8, 10)[0], 10, 5]);
    assert!((15..80).contains(&deep), "{deep}");
    assert_eq!(count([at(-9, 10)[0], 10, 5]), 0);
    assert_eq!(
        count([at(-8, 64)[0], 64, 5]),
        0,
        "too high for the slime chunk"
    );
    // A swamp brings them up at full moon, never at new moon.
    let mut swamp = Mock::new().biome("minecraft:swamp");
    swamp.set([at(-9, 64)[0], 63, 5], "grass_block");
    let p = [at(-9, 64)[0], 64, 5];
    let full = (0..400)
        .filter(|&s| rules_ok(&swamp, k, p, &mut Rng::xoroshiro(s)))
        .count();
    assert!(full > 0);
    swamp.facts.day_time = 4 * 24000;
    let new = (0..400)
        .filter(|&s| rules_ok(&swamp, k, p, &mut Rng::xoroshiro(s)))
        .count();
    assert_eq!(new, 0);
    // Peaceful has none.
    swamp.facts.day_time = 0;
    swamp.facts.difficulty = 0;
    assert_eq!(
        (0..400)
            .filter(|&s| rules_ok(&swamp, k, p, &mut Rng::xoroshiro(s)))
            .count(),
        0
    );
}

#[test]
fn the_moon_and_the_regional_difficulty() {
    assert_eq!(moon_phase(0, 0), 0);
    assert_eq!(moon_phase(0, 24000 * 4 + 5), 4);
    assert_eq!(moon_phase(0, 192_000 + 24000), 1);
    // The nether runs no moon, it stays full.
    assert_eq!(moon_phase(1, 24000 * 4), 0);
    assert_eq!(surface_slime_chance(0, 0), 0.5);
    assert_eq!(surface_slime_chance(0, 24000 * 4), 0.0);
    assert_eq!(surface_slime_chance(1, 0), 0.0);
    // Like DifficultyInstance, a fresh normal world is 1.5 and a hard old full moon one 6.75.
    assert_eq!(effective_difficulty(2, 0, 0, 1.0), 1.5);
    assert_eq!(effective_difficulty(3, 3_000_000, 3_600_000, 1.0), 6.75);
    assert_eq!(effective_difficulty(0, 3_000_000, 0, 1.0), 0.0);
}

#[test]
fn nether_mobs_keep_off_wart_blocks() {
    let wart = Mock::new().floor("nether_wart_block").lit(15, 15);
    let nylium = Mock::new().floor("crimson_nylium").lit(15, 15);
    for name in [
        "minecraft:piglin",
        "minecraft:hoglin",
        "minecraft:zombified_piglin",
    ] {
        assert!(never(&wart, name), "{name}");
        assert!(always(&nylium, name), "{name}");
    }
    let mut peaceful = Mock::new().floor("crimson_nylium");
    peaceful.facts.difficulty = 0;
    assert!(never(&peaceful, "minecraft:zombified_piglin"));
    assert!(never(&peaceful, "minecraft:magma_cube"));
    assert!(always(&Mock::new().lit(15, 15), "minecraft:magma_cube"));
    // Striders need air above the lava.
    let lava = Mock::new();
    lava.set(AT, "lava");
    lava.set([0, 65, 0], "lava");
    assert!(always(&lava, "minecraft:strider"));
    lava.set([0, 66, 0], "netherrack");
    assert!(never(&lava, "minecraft:strider"));
    // Ghasts one try in twenty.
    let g = passes(&Mock::new().floor("netherrack"), "minecraft:ghast");
    assert!((5..50).contains(&g), "{g}");
}

#[test]
fn animals_want_their_floor_and_the_light() {
    let bright = |floor: &str| Mock::new().floor(floor).lit(15, 0);
    assert!(always(&bright("grass_block"), "minecraft:cow"));
    assert!(never(&bright("stone"), "minecraft:cow"));
    assert!(never(&Mock::new().floor("grass_block"), "minecraft:cow"));
    assert!(always(&bright("mycelium"), "minecraft:mooshroom"));
    assert!(never(&bright("grass_block"), "minecraft:mooshroom"));
    assert!(always(&bright("sand"), "minecraft:rabbit"));
    assert!(always(&bright("podzol"), "minecraft:fox"));
    assert!(always(&bright("podzol"), "minecraft:wolf"));
    assert!(never(&bright("sand"), "minecraft:wolf"));
    assert!(always(&bright("stone"), "minecraft:goat"));
    assert!(always(&bright("mud"), "minecraft:frog"));
    assert!(always(&bright("red_sand"), "minecraft:armadillo"));
    assert!(always(&bright("oak_leaves"), "minecraft:parrot"));
    // Ocelots pass two tries in three wherever they stand.
    let o = passes(&Mock::new(), "minecraft:ocelot");
    assert!((200..330).contains(&o), "{o}");
    // Polar bears in frozen oceans want ice, elsewhere grass.
    let ice = bright("ice").biome("minecraft:frozen_ocean");
    assert!(always(&ice, "minecraft:polar_bear"));
    assert!(never(&bright("ice"), "minecraft:polar_bear"));
    assert!(always(&bright("grass_block"), "minecraft:polar_bear"));
    // Turtles on sand near the sea.
    assert!(always(&bright("sand"), "minecraft:turtle"));
    let mut high = bright("sand");
    high.facts.sea = 50;
    assert!(never(&high, "minecraft:turtle"));
    // Peaceful keeps animals.
    let mut peaceful = bright("grass_block");
    peaceful.facts.difficulty = 0;
    assert!(always(&peaceful, "minecraft:cow"));
    assert!(never(&peaceful, "minecraft:zombie"));
}

#[test]
fn water_mobs_by_depth_light_and_floor() {
    let water = |y: i32| {
        let l = Mock::new();
        for dy in -1..=1 {
            l.set([0, y + dy, 0], "water");
        }
        (l, [0, y, 0])
    };
    let ok = |l: &Mock, name: &str, p: [i32; 3]| rules_ok(l, kind(name), p, &mut Rng::xoroshiro(1));
    let (l, p) = water(60);
    assert!(ok(&l, "minecraft:cod", p));
    assert!(ok(&l, "minecraft:squid", p));
    let (deep, dp) = water(40);
    assert!(!ok(&deep, "minecraft:cod", dp));
    assert!(ok(&deep, "minecraft:nautilus", dp));
    assert!(
        !ok(&l, "minecraft:nautilus", p),
        "too shallow for a nautilus"
    );
    // Tropical fish swim at any height in warm biomes.
    assert!(!ok(&deep, "minecraft:tropical_fish", dp));
    let (mut lush, lp) = water(40);
    lush.biome = Some(magnetite_world::biome_id("minecraft:lush_caves"));
    assert!(ok(&lush, "minecraft:tropical_fish", lp));
    // Glow squid deep down in the dark only.
    let (gs, gp) = water(20);
    assert!(ok(&gs, "minecraft:glow_squid", gp));
    let (mut lit, lp2) = water(20);
    lit.block = 1;
    assert!(!ok(&lit, "minecraft:glow_squid", lp2));
    assert!(!ok(&l, "minecraft:glow_squid", p));
    // Axolotls over clay.
    let ax = Mock::new().floor("clay");
    assert!(ok(&ax, "minecraft:axolotl", AT));
    assert!(!ok(&Mock::new().floor("stone"), "minecraft:axolotl", AT));
}

#[test]
fn bats_endermites_and_pillagers() {
    // Bats under the surface in the dark on stone, about half the tries.
    let cave = Mock::new().floor("stone");
    let b = passes(&cave, "minecraft:bat");
    assert!((100..300).contains(&b), "{b}");
    let mut open = Mock::new().floor("stone");
    open.surface = 64;
    assert!(never(&open, "minecraft:bat"));
    assert!(never(&Mock::new().floor("dirt"), "minecraft:bat"));
    // Endermites and silverfish never next to a survival player.
    let mut near = Mock::new().floor("stone").lit(15, 15);
    assert!(always(&near, "minecraft:endermite"));
    near.player_near = true;
    assert!(never(&near, "minecraft:endermite"));
    assert!(never(&near, "minecraft:silverfish"));
    // Pillagers keep out of block light above eight.
    assert!(always(
        &Mock::new().floor("stone").lit(15, 8),
        "minecraft:pillager"
    ));
    assert!(never(
        &Mock::new().floor("stone").lit(15, 9),
        "minecraft:pillager"
    ));
}

#[test]
fn drowned_and_guardians_in_their_water() {
    let l = Mock::new();
    l.set([0, 40, 0], "water");
    l.set([0, 39, 0], "water");
    let p = [0, 40, 0];
    let count = |l: &Mock, name: &str| {
        (0..2000)
            .filter(|&s| rules_ok(l, kind(name), p, &mut Rng::xoroshiro(s)))
            .count()
    };
    // One drowned try in forty in deep ocean water.
    let d = count(&l, "minecraft:drowned");
    assert!((10..120).contains(&d), "{d}");
    // Guardians under a roof always pass.
    assert_eq!(count(&l, "minecraft:guardian"), 2000);
    let dry = Mock::new().floor("stone");
    assert!(never(&dry, "minecraft:drowned"));
}

#[test]
fn created_mobs_check_their_walk_target_and_the_space() {
    let at = Vec3::new(0.5, 64.0, 0.5);
    // Monsters want dark spots, animals grass or light.
    let lit = Mock::new().floor("stone").lit(15, 0);
    assert!(!mob_ok(&lit, kind("minecraft:zombie"), AT));
    assert!(mob_ok(
        &Mock::new().floor("stone"),
        kind("minecraft:zombie"),
        AT
    ));
    assert!(mob_ok(&lit, kind("minecraft:cow"), AT));
    assert!(!mob_ok(
        &Mock::new().floor("stone"),
        kind("minecraft:cow"),
        AT
    ));
    assert!(mob_ok(
        &Mock::new().floor("grass_block"),
        kind("minecraft:cow"),
        AT
    ));
    assert!(mob_ok(&lit, kind("minecraft:enderman"), AT));
    // Mobs that never path always pass.
    assert!(mob_ok(&lit, kind("minecraft:slime"), AT));
    // A spot in water or taken by an entity blocks land mobs.
    let l = Mock::new().floor("grass_block");
    assert!(obstruction_ok(&l, kind("minecraft:cow"), at));
    l.set(AT, "water");
    assert!(!obstruction_ok(&l, kind("minecraft:cow"), at));
    assert!(obstruction_ok(&l, kind("minecraft:cod"), at));
    let mut taken = Mock::new().floor("grass_block");
    taken.occupied = true;
    assert!(!obstruction_ok(&taken, kind("minecraft:cow"), at));
    // Ocelots on grass or leaves above the sea only.
    assert!(obstruction_ok(
        &Mock::new().floor("grass_block"),
        kind("minecraft:ocelot"),
        at
    ));
    assert!(!obstruction_ok(
        &Mock::new().floor("stone"),
        kind("minecraft:ocelot"),
        at
    ));
    let mut low = Mock::new().floor("grass_block");
    low.facts.sea = 70;
    assert!(!obstruction_ok(&low, kind("minecraft:ocelot"), at));
    // Despawn rules at spawn time.
    assert!(!removed_far(kind("minecraft:cow")));
    assert!(removed_far(kind("minecraft:zombie")));
    assert!(removed_far(kind("minecraft:cod")));
    assert!(removed_far(kind("minecraft:axolotl")));
    assert!(spawns_far(kind("minecraft:cow")));
    assert!(spawns_far(kind("minecraft:pillager")));
    assert!(!spawns_far(kind("minecraft:zombie")));
    assert_eq!(despawn_distance("water_ambient"), 64.0);
    // Cube mobs check a bigger box.
    let slime = spawn_box(kind("minecraft:slime"), at);
    assert!(slime.max.x - slime.min.x > 2.0);
}
