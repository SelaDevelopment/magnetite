// In process checks of data pack dimension types taller and shorter than the overworld, with no bots.

use super::*;
use crate::game::test_server::TestServer;
use magnetite_protocol::packets::play::LevelChunkWithLight;
use magnetite_protocol::{Decode, Encode};
use magnetite_world::{Chunk, ChunkCell, ChunkPos};
use std::collections::HashMap;

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).unwrap()
}

// A data pack dimension with its own build height, flat layers from its bottom.
fn pack_world(s: &mut TestServer, key: &str, min_y: i32, height: i32) -> u8 {
    let mut ty = dims::type_of(dims::OVERWORLD).json.clone();
    ty["min_y"] = json!(min_y);
    ty["height"] = json!(height);
    ty["logical_height"] = json!(height);
    let ty = load_type(&format!("{key}_type"), ty).expect("valid type");
    let id = dims::register(key, ty.key).unwrap();
    let mut def = s.game.worlds.get(dims::OVERWORLD).unwrap().clone();
    def.id = id;
    def.key = key.into();
    def.name = key.replace(':', "_");
    def.source = Source::Pack;
    def.generator = Gen::Flat {
        layers: vec![
            ("minecraft:bedrock".into(), 1),
            ("minecraft:stone".into(), 20),
        ],
        biome: "minecraft:plains".into(),
    };
    s.game.worlds.insert(def);
    id
}

fn load_square(g: &mut crate::game::Game, r: i32) {
    for z in -r..=r {
        for x in -r..=r {
            g.ensure_chunk(ChunkPos::new(x, z));
        }
    }
}

fn chunk(g: &crate::game::Game, pos: ChunkPos) -> &Chunk {
    // Safe because tests run outside the stages.
    unsafe { g.chunks.get(&pos).expect("loaded").get() }
}

// Light of the center chunk from a fresh vanilla relight of the five by five square around it.
fn relit(g: &crate::game::Game) -> Chunk {
    let mut copies: Vec<Chunk> = (-2..=2)
        .flat_map(|z| (-2..=2).map(move |x| ChunkPos::new(x, z)))
        .map(|p| {
            let c = chunk(g, p);
            let mut copy = Chunk::with_height(p, 0, c.min_y(), c.height());
            copy.sections = c.sections.clone();
            copy
        })
        .collect();
    let lit: Vec<ChunkPos> = (-1..=1)
        .flat_map(|z| (-1..=1).map(move |x| ChunkPos::new(x, z)))
        .collect();
    let mut refs: Vec<&mut Chunk> = copies.iter_mut().collect();
    magnetite_light::light_area(&mut refs, &lit);
    copies.swap_remove(12)
}

fn assert_same_light(got: &Chunk, want: &Chunk) {
    for y in got.min_y() - 16..=got.max_y() + 16 {
        for z in 0..16 {
            for x in 0..16 {
                assert_eq!(
                    got.light.sky_at(x, y, z),
                    want.light.sky_at(x, y, z),
                    "sky at {x} {y} {z}"
                );
                assert_eq!(
                    got.light.block_at(x, y, z),
                    want.light.block_at(x, y, z),
                    "block at {x} {y} {z}"
                );
            }
        }
    }
}

// Generation, block limits, light, packets, saving and loading for one build height.
fn check_height(key: &str, min_y: i32, height: i32) {
    let mut s = TestServer::new(&key.replace(':', "-"));
    let dim = pack_world(&mut s, key, min_y, height);
    let max_y = min_y + height - 1;
    let (glow, stone, bedrock) = (
        state("minecraft:glowstone"),
        state("minecraft:stone"),
        state("minecraft:bedrock"),
    );
    let sections = (height / 16) as usize;
    s.game
        .with_dim(dim, |g| {
            load_square(g, 3);
            let c = chunk(g, ChunkPos::new(0, 0));
            assert_eq!(
                (c.min_y(), c.height(), c.sections.len()),
                (min_y, height, sections)
            );
            assert_eq!(c.light.sections(), sections + 2);
            assert_eq!(
                (c.block(0, min_y, 0), c.block(0, min_y + 20, 0)),
                (bedrock, stone)
            );
            assert!(c.light.lit && c.light.sources.len() == 256);
            // Blocks go in at both limits and nowhere past them.
            let writes = [
                ([1, min_y, 1], glow),
                ([2, max_y, 2], glow),
                ([3, min_y + 40, 3], glow),
                ([4, min_y + 10, 4], 0),
                ([5, max_y - 1, 5], stone),
                ([1, min_y - 1, 1], stone),
                ([2, max_y + 1, 2], stone),
            ];
            assert_eq!(
                g.set_blocks_with_light(&writes),
                vec![true, true, true, true, true, false, false]
            );
            assert!(crate::dimension::in_build_height(dim, max_y));
            assert!(!crate::dimension::in_build_height(dim, max_y + 1));
            assert!(!crate::dimension::in_build_height(dim, min_y - 1));
            assert_eq!((g.bs([1, min_y, 1]), g.bs([2, max_y, 2])), (glow, glow));
            assert_eq!(g.bs([2, max_y + 1, 2]), 0);
            // Light after the edits matches a full relight.
            let want = relit(g);
            let c = chunk(g, ChunkPos::new(0, 0));
            assert_same_light(c, &want);
            assert_eq!(c.light.block_at(2, max_y, 2), 15);
            assert_eq!(c.light.block_at(1, min_y, 1), 15);
            // The chunk packet carries every section, heightmaps by height and all light bits.
            let packet = c.to_packet();
            let bits = (u32::BITS - (height as u32).leading_zeros()) as usize;
            assert_eq!(
                packet.heightmaps[0].data.len(),
                256usize.div_ceil(64 / bits)
            );
            let light = &packet.light;
            let n = sections + 2;
            for m in [light.sky_mask, light.block_mask, light.empty_sky_mask] {
                assert!(m.ones().all(|i| i < n));
            }
            assert_eq!(light.sky.len() as u32, light.sky_mask.count_ones());
            assert_eq!(light.block.len() as u32, light.block_mask.count_ones());
            assert!(light.block_mask.get(sections), "top section block light");
            let mut bytes = Vec::new();
            packet.encode(&mut bytes);
            let back = LevelChunkWithLight::decode(&mut bytes.as_slice()).unwrap();
            assert_eq!(back, packet);
            let mut expect = Vec::new();
            c.sections.iter().for_each(|s| s.write(&mut expect));
            assert_eq!(back.sections.0, expect, "one entry per section");
            // Light updates only name light sections of this height.
            let (_, changed) = magnetite_light::set_blocks(&mut g.chunks, &[([6, max_y, 6], glow)]);
            let ch = changed
                .iter()
                .find(|c| c.pos == ChunkPos::new(0, 0))
                .expect("changed");
            assert!(ch.block.get(sections + 1) && ch.block.ones().all(|i| i < n));
            let data = chunk(g, ChunkPos::new(0, 0)).light_data(ch.sky, ch.block);
            assert_eq!(data.block.len() as u32, data.block_mask.count_ones());
            // Commands place blocks at the limits and refuse positions past them.
            g.run_command(None, &format!("setblock 7 {max_y} 7 minecraft:stone"));
            g.run_command(None, &format!("setblock 9 {} 9 minecraft:stone", max_y + 1));
            g.run_command(
                None,
                &format!("fill 8 {min_y} 8 9 {min_y} 9 minecraft:stone"),
            );
            assert_eq!((g.bs([7, max_y, 7]), g.bs([8, min_y, 8])), (stone, stone));
        })
        .unwrap();
    // Saved and loaded again over the same height.
    let before: Vec<u8> = s
        .game
        .with_dim(dim, |g| {
            let c = chunk(g, ChunkPos::new(0, 0));
            (min_y..=max_y).map(|y| c.light.block_at(1, y, 1)).collect()
        })
        .unwrap();
    s.game.unload_dim(dim);
    assert!(!s.game.loaded_dims().contains(&dim));
    s.game
        .with_dim(dim, |g| {
            load_square(g, 1);
            let c = chunk(g, ChunkPos::new(0, 0));
            assert_eq!((c.min_y(), c.sections.len()), (min_y, sections));
            assert_eq!((g.bs([1, min_y, 1]), g.bs([2, max_y, 2])), (glow, glow));
            assert_eq!(
                (g.bs([6, max_y, 6]), g.bs([5, max_y - 1, 5])),
                (glow, stone)
            );
            assert_eq!(g.bs([4, min_y + 10, 4]), 0);
            let after: Vec<u8> = (min_y..=max_y).map(|y| c.light.block_at(1, y, 1)).collect();
            assert_eq!(after, before, "saved light");
        })
        .unwrap();
}

#[test]
fn tall_data_pack_dimensions_keep_their_build_height() {
    check_height("tall_test:deep", -128, 512);
}

#[test]
fn short_data_pack_dimensions_keep_their_build_height() {
    check_height("tall_test:low", 0, 256);
}

#[test]
fn the_void_floor_follows_the_dimension() {
    let mut s = TestServer::new("tall-void");
    let dim = pack_world(&mut s, "tall_test:void", -256, 512);
    s.join(0, 1, false);
    s.ingest();
    s.drain();
    let id = *s.game.views.keys().next().expect("player");
    struct Air;
    impl magnetite_entity::BlockView for Air {
        fn block(&self, _: i32, _: i32, _: i32) -> u32 {
            0
        }
    }
    let mut fx = Vec::new();
    let e = s.game.entities.get_mut(id).expect("player");
    e.dim = dim;
    // Below the overworld floor but above the floor of this dimension.
    e.pos.y = -200.0;
    crate::survival::hazards::environment(e, &Air, 100, false, &mut fx);
    let health = |e: &mut crate::game::GameEntity| crate::survival::state(e).unwrap().health;
    assert_eq!(health(e), 20.0, "no void damage above min_y minus 64");
    e.pos.y = -321.0;
    crate::survival::hazards::environment(e, &Air, 101, false, &mut fx);
    assert!(health(e) < 20.0, "void damage below min_y minus 64");
    e.dim = dims::OVERWORLD;
}

#[test]
fn chunk_maps_of_tall_worlds_light_from_their_own_bottom() {
    // A neighbourhood lit chunk by chunk matches the whole area lit at once.
    let stone = state("minecraft:stone");
    let make = |p: ChunkPos| {
        let mut c = Chunk::with_height(p, 0, -128, 512);
        for x in 0..16 {
            for z in 0..16 {
                c.set_block(x, -128, z, stone);
                c.set_block(x, 300, z, stone);
            }
        }
        c.set_block(8, -100, 8, state("minecraft:glowstone"));
        c
    };
    let mut store: HashMap<ChunkPos, Box<ChunkCell>> = HashMap::new();
    let all: Vec<ChunkPos> = (-2..=2)
        .flat_map(|z| (-2..=2).map(move |x| ChunkPos::new(x, z)))
        .collect();
    for &p in &all {
        store.insert(p, Box::new(ChunkCell::new(make(p))));
    }
    magnetite_light::chunks_added(&mut store, &all, |p| Some(make(p)));
    let mut copies: Vec<Chunk> = all.iter().map(|&p| make(p)).collect();
    let mut refs: Vec<&mut Chunk> = copies.iter_mut().collect();
    magnetite_light::light_area(&mut refs, &all);
    let got = store.get_mut(&ChunkPos::new(0, 0)).unwrap().inner_mut();
    assert_same_light(got, &copies[12]);
    assert_eq!(got.light.sky_at(3, 301, 3), 15);
    assert_eq!(got.light.sky_at(3, 200, 3), 0);
    assert_eq!(got.light.block_at(8, -99, 8), 14);
}
