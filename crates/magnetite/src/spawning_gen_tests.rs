// The first animals of new chunks on hand built chunks, and which generators make them.

use super::*;
use magnetite_worldgen::random::{Random, RandomSource, WorldgenRandom};
use serde_json::json;

fn noise(settings: serde_json::Value) -> Gen {
    Gen::Noise {
        settings,
        biomes: json!("minecraft:overworld"),
    }
}

// A chunk of one biome with a floor block at y 64 and open sky above.
fn floor_chunk(pos: ChunkPos, biome: &str, floor: &str) -> Chunk {
    let mut c = Chunk::new(pos, magnetite_world::biome_id(biome));
    let state = blocks::default_state(floor).expect("a block");
    for x in 0..16 {
        for z in 0..16 {
            for y in 60..=64 {
                c.set_block(x, y, z, state);
            }
        }
    }
    c
}

fn facts() -> Facts {
    Facts {
        dim: 0,
        sea: 63,
        seed: 0,
        difficulty: 2,
        thundering: false,
        day_time: 0,
        border: ([0.0, 0.0], 0.0),
    }
}

fn no_structures(_: [i32; 3], _: &dyn Fn(&str) -> bool) -> bool {
    false
}

// The spawn step of a chunk with its stored biomes and a seeded region random.
fn place(c: &Chunk, biome: &str, seed: i64) -> Vec<Placed> {
    let b = magnetite_world::biome_id(biome);
    let stored = |p: [i32; 3]| chunk_biome(c, p);
    let level = GenLevel {
        chunk: c,
        facts: facts(),
        ceiling: false,
        biome: &stored,
        structures: &no_structures,
    };
    let mut region = Rng::xoroshiro(seed);
    let next = std::cell::Cell::new(100);
    let reserve = || {
        next.set(next.get() + 1);
        next.get()
    };
    plan(&level, seed, b, b, &mut region, &reserve)
}

fn meta_int(m: &NewMob, index: u8) -> Option<i32> {
    match m.meta.get(index) {
        Some(magnetite_protocol::types::MetaValue::Int(v)) => Some(*v),
        _ => None,
    }
}

#[test]
fn the_seeded_random_is_the_decoration_seed_of_the_chunk() {
    let (seed, x, z) = (-7_242_911_342_975_122_821_i64, 48, -160);
    let mut want = WorldgenRandom::new(Random::new(true, 0));
    want.set_decoration_seed(seed, x, z);
    let mut got = decoration_random(seed, x, z);
    for bound in [16, 5, 100, 7] {
        assert_eq!(got.next_int(bound), want.next_int_bound(bound));
    }
    assert_eq!(got.next_float(), want.next_float());
}

#[test]
fn the_rules_run_on_the_worldgen_region_random() {
    use magnetite_worldgen::random::PositionalRandomFactory as F;
    let factories = [
        F::Xoroshiro {
            lo: 0x1234_5678_9abc_def0,
            hi: -0x0fed_cba9_8765_4321,
        },
        F::Legacy { seed: 918_273_645 },
    ];
    for factory in factories {
        for pos in [ChunkPos::new(0, 0), ChunkPos::new(-31, 77)] {
            let mut want = factory.at(pos.x * 16, 0, pos.z * 16);
            let mut got = region_random(factory, pos);
            for bound in [3, 100, 16, 2] {
                assert_eq!(got.next_int(bound), want.next_int_bound(bound));
            }
            assert_eq!(got.next_float(), want.next_float());
        }
    }
}

#[test]
fn only_vanilla_noise_generators_spawn_the_first_mobs() {
    assert!(generator_spawns(&noise(json!("minecraft:overworld"))));
    assert!(generator_spawns(&noise(json!("minecraft:nether"))));
    // The end settings disable mob generation.
    assert!(!generator_spawns(&noise(json!("minecraft:end"))));
    let inline = noise(json!({"disable_mob_generation": true}));
    assert!(!generator_spawns(&inline));
    let flat = Gen::Flat {
        layers: vec![("minecraft:grass_block".into(), 1)],
        biome: "minecraft:plains".into(),
    };
    assert!(!generator_spawns(&flat));
    assert!(!generator_spawns(&Gen::Debug));
    // A plugin world asks its base generator, a plugin generator decides per chunk on top.
    let over = |base: Gen| Gen::Plugin {
        base: Box::new(base),
        flags: crate::plugin_gen::GENERATOR,
    };
    assert!(generator_spawns(&over(noise(json!("minecraft:overworld")))));
    assert!(!generator_spawns(&over(flat)));
}

#[test]
fn grassy_plains_start_with_animals_on_the_grass() {
    let c = floor_chunk(
        ChunkPos::new(3, -2),
        "minecraft:plains",
        "minecraft:grass_block",
    );
    let creatures: Vec<&str> = biome_spawns(magnetite_world::biome_id("minecraft:plains")).lists
        [CREATURE]
        .iter()
        .map(|e| e.kind.name)
        .collect();
    let mut total = 0;
    for seed in 0..40 {
        let placed = place(&c, "minecraft:plains", seed);
        // The same seed places the same mobs, like the decoration seed.
        let again = place(&c, "minecraft:plains", seed);
        assert_eq!(placed.len(), again.len());
        for p in &placed {
            let m = &p.mob;
            assert!(creatures.contains(&m.kind.name), "{}", m.kind.name);
            assert_eq!(m.pos.y, 65.0, "on top of the grass");
            let (bx, bz) = (m.pos.x.floor() as i32, m.pos.z.floor() as i32);
            assert!(
                (48..64).contains(&bx) && (-32..-16).contains(&bz),
                "{:?}",
                m.pos
            );
            assert!((0.0..360.0).contains(&m.yaw));
        }
        total += placed.len();
    }
    // One group in ten chunks on average, each a few animals.
    assert!(total > 0, "no animals in forty chunks");
}

#[test]
fn a_horse_herd_shares_one_coat_and_babies_come_later() {
    let c = floor_chunk(
        ChunkPos::new(3, -2),
        "minecraft:plains",
        "minecraft:grass_block",
    );
    let index = magnetite_data::entity_data::horse::DATA_ID_TYPE_VARIANT.index;
    let mut herds = 0;
    for seed in 0..600 {
        let placed = place(&c, "minecraft:plains", seed);
        let horses: Vec<&NewMob> = placed
            .iter()
            .map(|p| &p.mob)
            .filter(|m| m.kind.name == "minecraft:horse")
            .collect();
        if horses.len() < 2 {
            continue;
        }
        herds += 1;
        // Coats come in groups, markings per horse, the first one is never a baby.
        let coat = |m: &NewMob| meta_int(m, index).map(|v| v & 0xff);
        let coats: std::collections::HashSet<_> = horses.iter().map(|m| coat(m)).collect();
        let groups = placed
            .windows(2)
            .filter(|w| w[0].mob.kind.name != w[1].mob.kind.name)
            .count()
            + 1;
        assert!(coats.len() <= groups, "seed {seed}: {coats:?}");
        assert!(horses[0].mob().is_some_and(|m| m.x.age >= 0));
        for h in &horses {
            let hp = h.mob().map_or(0.0, |m| m.max_health);
            assert!((15.0..=30.0).contains(&hp), "horse health {hp}");
        }
    }
    assert!(herds > 0, "no horse herd in six hundred chunks");
}

#[test]
fn animals_need_their_floor_and_a_biome_that_has_them() {
    let stone = floor_chunk(ChunkPos::new(0, 0), "minecraft:plains", "minecraft:stone");
    assert!((0..40).all(|s| place(&stone, "minecraft:plains", s).is_empty()));
    let ocean = floor_chunk(
        ChunkPos::new(0, 0),
        "minecraft:ocean",
        "minecraft:grass_block",
    );
    assert!(biome_spawns(magnetite_world::biome_id("minecraft:ocean")).lists[CREATURE].is_empty());
    assert!((0..40).all(|s| place(&ocean, "minecraft:ocean", s).is_empty()));
}

#[test]
fn biomes_set_how_often_groups_come() {
    let snowy = magnetite_world::biome_id("minecraft:snowy_plains");
    assert_eq!(probability(snowy), 0.07);
    assert_eq!(
        probability(magnetite_world::biome_id("minecraft:plains")),
        0.1
    );
}

#[test]
fn a_new_chunk_of_a_noise_world_gets_its_animals_by_the_rules() {
    use crate::game::test_server::TestServer;
    let mut s = TestServer::new("original-mobs");
    let pos = ChunkPos::new(40, 40);
    let dim = s.game.dims.active;
    let c = floor_chunk(pos, "minecraft:plains", "minecraft:grass_block");
    s.game
        .chunks
        .insert(pos, Box::new(magnetite_world::ChunkCell::new(c)));
    let mobs = |s: &mut TestServer| {
        s.game
            .entities
            .ids()
            .into_iter()
            .filter(|&id| s.game.entities.get(id).is_some_and(|e| e.mob().is_some()))
            .count()
    };
    let start = mobs(&mut s);
    // The flat test world spawns nothing, like the flat generator.
    s.game.spawn_original_mobs(pos);
    assert_eq!(mobs(&mut s), start);
    let def = s.game.worlds.get_mut(dim).expect("world");
    def.generator = noise(json!("minecraft:overworld"));
    let mut spawned = 0;
    for seed in 0..60 {
        let def = s.game.worlds.get_mut(dim).expect("world");
        def.seed = seed;
        let before = mobs(&mut s);
        s.game.spawn_original_mobs(pos);
        spawned += mobs(&mut s) - before;
    }
    assert!(spawned > 0, "no animals in sixty seeds");
    // The end settings turn it off.
    let def = s.game.worlds.get_mut(dim).expect("world");
    def.generator = noise(json!("minecraft:end"));
    let before = mobs(&mut s);
    s.game.spawn_original_mobs(pos);
    assert_eq!(mobs(&mut s), before);
}

#[test]
fn chunk_generation_spawns_reach_plugins_as_chunk_gen() {
    use crate::plugin_events::reason;
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../java/magnetite-bridge/src/main/java/dev/magnetite/bridge/server/GameEvents.java"
    );
    let java = std::fs::read_to_string(path).expect("bridge source");
    // Each reason code the server fires maps to the Bukkit reason of the same name.
    for (code, name) in [
        (reason::NATURAL, "NATURAL"),
        (reason::SPAWNER_EGG, "SPAWNER_EGG"),
        (reason::BREEDING, "BREEDING"),
        (reason::COMMAND, "COMMAND"),
        (reason::SPAWNER, "SPAWNER"),
        (reason::CHUNK_GEN, "CHUNK_GEN"),
    ] {
        let case = format!(
            "case {code} -> org.bukkit.event.entity.CreatureSpawnEvent.SpawnReason.{name};"
        );
        assert!(java.contains(&case), "{case}");
    }
}
