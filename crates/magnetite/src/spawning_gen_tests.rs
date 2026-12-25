// The first animals of new chunks on hand built chunks.

use super::*;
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

#[test]
fn a_new_chunk_of_a_noise_world_gets_its_animals_by_the_rules() {
    use crate::game::test_server::TestServer;
    use crate::plugin_events::fake;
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
    // The flat test world spawns nothing.
    s.game.spawn_original_mobs(pos);
    assert_eq!(mobs(&mut s), start);
    let def = s.game.worlds.get_mut(dim).expect("world");
    def.generator = noise(json!("minecraft:overworld"));
    let heard = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = std::rc::Rc::clone(&heard);
    fake::answer(magnetite_jvm::events::ENTITY_SPAWN, move |_| {
        count.set(count.get() + 1);
        vec![0]
    });
    let mut spawned = 0;
    for seed in 0..60 {
        let def = s.game.worlds.get_mut(dim).expect("world");
        def.seed = seed;
        let before = mobs(&mut s);
        s.game.spawn_original_mobs(pos);
        spawned += mobs(&mut s) - before;
    }
    assert!(spawned > 0, "no animals in sixty seeds");
    assert_eq!(heard.get(), 0);
    fake::forget();
    for id in s.game.entities.ids() {
        let e = s.game.entities.get(id).expect("an entity");
        if e.mob().is_some() {
            assert_eq!(e.birth.reason, SpawnReason::ChunkGen);
            assert!(e.birth.asked);
        }
    }
    // The end settings turn it off.
    let def = s.game.worlds.get_mut(dim).expect("world");
    def.generator = noise(json!("minecraft:end"));
    let before = mobs(&mut s);
    s.game.spawn_original_mobs(pos);
    assert_eq!(mobs(&mut s), before);
}
