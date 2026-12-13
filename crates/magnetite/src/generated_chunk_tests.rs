// In process checks that generated structures keep their contents in the running game, with no bots.

use super::Game;
use super::test_server::TestServer;
use magnetite_nbt::{Compound, Tag};
use magnetite_world::{Chunk, ChunkPos};
use std::path::PathBuf;

// A world seed whose igloo at this chunk has its laboratory, with a loot chest and two captives.
const SEED: i64 = 8;
const IGLOO: ChunkPos = ChunkPos { x: -42, z: -57 };

// A world folder that outlives the servers opened on it.
struct WorldDir(PathBuf);

impl WorldDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("magnetite-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp folder");
        Self(dir)
    }

    fn open(&self, name: &str) -> TestServer {
        TestServer::with_config(name, |c| {
            c.level_type = "minecraft:normal".into();
            c.level_seed = SEED.to_string();
            c.worldgen_threads = 3;
            c.server_dir = self.0.clone();
        })
    }
}

impl Drop for WorldDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn chunk(g: &mut Game, pos: ChunkPos) -> &mut Chunk {
    g.chunks.get_mut(&pos).expect("a loaded chunk").inner_mut()
}

// What a chunk holds beside its blocks, in an order that compares.
#[derive(Debug, Clone, PartialEq)]
struct Content {
    block_entities: Vec<([i32; 3], String, Compound)>,
    entities: Vec<(String, uuid::Uuid, String)>,
}

impl Content {
    fn of(g: &mut Game, pos: ChunkPos) -> Self {
        let c = chunk(g, pos);
        let block_entities = c
            .block_entities
            .iter()
            .map(|(k, b)| (c.key_pos(*k), b.kind.clone(), b.data.clone()))
            .collect();
        let ids = c.entities.clone();
        let mut entities: Vec<_> = ids
            .iter()
            .map(|&id| {
                let e = g.entities.get(id).expect("an entity of the game");
                (e.kind.name.to_string(), e.uuid, format!("{:?}", e.pos))
            })
            .collect();
        entities.sort();
        Self {
            block_entities,
            entities,
        }
    }

    fn entities_of(&self, kind: &str) -> usize {
        self.entities.iter().filter(|e| e.0 == kind).count()
    }

    fn data_of(&self, kind: &str) -> Vec<&Compound> {
        let of_kind = self.block_entities.iter().filter(|b| b.1 == kind);
        of_kind.map(|b| &b.2).collect()
    }
}

// Saves the world, drops the chunk and reads it from the disk again.
fn reload(g: &mut Game, pos: ChunkPos) {
    g.save_everything(true);
    let ids = chunk(g, pos).entities.clone();
    g.unload_chunk(pos);
    assert!(!g.chunks.contains_key(&pos), "the chunk unloads");
    for id in ids {
        assert!(g.entities.get(id).is_none(), "its entities leave with it");
    }
    g.store.chunks.flush();
    g.ensure_chunk(pos);
}

#[test]
fn structure_containers_and_mobs_reach_the_game_and_survive_reloads() {
    let dir = WorldDir::new("structure-world");
    let mut s = dir.open("structure-chunk");
    s.game.ensure_chunk(IGLOO);
    let made = Content::of(&mut s.game, IGLOO);
    let chests = made.data_of("minecraft:chest");
    let loot = chests[0].get("LootTable").and_then(Tag::as_str);
    assert_eq!(chests.len(), 1);
    assert_eq!(loot, Some("minecraft:chests/igloo_chest"));
    assert_eq!(made.data_of("minecraft:brewing_stand").len(), 1);
    assert_eq!(made.entities_of("minecraft:villager"), 1);
    assert_eq!(made.entities_of("minecraft:zombie_villager"), 1);
    for round in 0..2 {
        reload(&mut s.game, IGLOO);
        let back = Content::of(&mut s.game, IGLOO);
        assert_eq!(back, made, "reload {round} keeps everything once");
    }
    s.game.save_on_stop();
    drop(s);
    let mut s = dir.open("structure-chunk-again");
    s.game.ensure_chunk(IGLOO);
    let back = Content::of(&mut s.game, IGLOO);
    assert_eq!(back, made, "a restart keeps everything once");
}
