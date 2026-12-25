// In process checks of generated.

use super::Game;
use super::test_server::TestServer;
use magnetite_anvil::{
    ChunkStorage, Compression, DATA_VERSION, biomes_tag, block_states_tag, snapshot,
};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::{BlockEntity, Chunk, ChunkPos, ScheduledTick, biome_id};
use magnetite_worldgen::HeightmapKind;
use std::path::{Path, PathBuf};

// A world seed whose igloo at this chunk has its laboratory.
const SEED: i64 = 8;
const IGLOO: ChunkPos = ChunkPos { x: -42, z: -57 };

// The data version of 26.3.
const OLD_VERSION: i32 = 5023;
// The grass layer of the old chunks.
const OLD_TOP: i32 = 140;
// The chest of each old chunk.
const CHEST: [i32; 3] = [5, OLD_TOP + 1, 5];
// Corner of the square of old chunks.
const OLD: ChunkPos = ChunkPos { x: 10, z: 10 };
const NEW: ChunkPos = ChunkPos { x: 9, z: 11 };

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

    fn overworld(&self) -> PathBuf {
        self.0.join("world/dimensions/minecraft/overworld")
    }
}

impl Drop for WorldDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).expect("a vanilla block")
}

fn around(c: ChunkPos) -> impl Iterator<Item = ChunkPos> {
    (-1..=1)
        .flat_map(move |dz| (-1..=1).map(move |dx| ChunkPos::new(c.x + dx, c.z + dz)))
        .filter(move |p| *p != c)
}

fn chunk(g: &mut Game, pos: ChunkPos) -> &mut Chunk {
    g.chunks.get_mut(&pos).expect("a loaded chunk").inner_mut()
}

// Writes a block without telling anything about it.
fn put(g: &mut Game, [x, y, z]: [i32; 3], state: u32) {
    let c = chunk(g, ChunkPos::new(x >> 4, z >> 4));
    c.land_block((x & 15) as usize, y, (z & 15) as usize, state);
}

// What a chunk holds beside its blocks.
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

#[test]
fn marks_run_once_and_generated_fluid_ticks_run() {
    let dir = WorldDir::new("marks-world");
    let mut s = dir.open("marks");
    let g = &mut s.game;
    g.ensure_chunk(IGLOO);
    let ticks = chunk(g, IGLOO).fluid_ticks.clone();
    assert!(!ticks.is_empty(), "generation left fluid ticks");
    let time = g.world.game_time;
    assert!(ticks.iter().all(|t| t.due <= time), "they are due at once");
    let marks = chunk(g, IGLOO).meta.post_processing.clone();
    let mark = *marks
        .iter()
        .find(|m| (1..15).contains(&(m[0] & 15)))
        .expect("a mark away from the edge");
    // A fence that has not joined the stone beside it shows whether its mark ran.
    let fence = state("minecraft:oak_fence");
    let stone = [mark[0] + 1, mark[1], mark[2]];
    put(g, mark, fence);
    put(g, stone, state("minecraft:stone"));
    let ring: Vec<ChunkPos> = around(IGLOO).collect();
    for (i, &p) in ring.iter().enumerate() {
        let waiting = chunk(g, IGLOO).meta.post_processing.len();
        assert_eq!(waiting, marks.len(), "marks wait for neighbour {i}");
        assert_eq!(g.bs(mark), fence);
        g.ensure_chunk(p);
    }
    assert!(chunk(g, IGLOO).meta.post_processing.is_empty());
    assert_ne!(g.bs(mark), fence, "the mark joined the fence to the stone");

    put(g, mark, fence);
    chunk(g, IGLOO).unsaved = true;
    reload(g, IGLOO);
    assert!(chunk(g, IGLOO).meta.post_processing.is_empty());
    assert_eq!(g.bs(mark), fence, "the mark does not run again");
    let marked = |g: &mut Game, p| chunk(g, p).meta.post_processing.len();
    let edge = ring.into_iter().find(|&p| marked(g, p) > 0);
    let edge = edge.expect("a neighbour whose own neighbours are missing");
    let before = marked(g, edge);
    reload(g, edge);
    assert_eq!(marked(g, edge), before, "waiting marks survive a reload");

    let waiting = &chunk(g, IGLOO).fluid_ticks;
    let waits = |t: &ScheduledTick| waiting.iter().any(|w| (w.pos, w.kind) == (t.pos, t.kind));
    assert!(ticks.iter().all(waits), "fluid ticks survive a reload");
    let fluids = |g: &mut Game| {
        let c = chunk(g, IGLOO);
        let cells = (c.min_y()..=c.max_y()).flat_map(|y| (0..256).map(move |i| (i, y)));
        cells
            .filter(|&(i, y)| {
                let b = c.block(i & 15, y, i >> 4);
                magnetite_data::blocks::fluid(b) != magnetite_data::blocks::Fluid::None
            })
            .count()
    };
    let wet = fluids(g);
    g.dims.cur.forced.insert([IGLOO.x, IGLOO.z]);
    for _ in 0..30 {
        s.tick();
    }
    let g = &mut s.game;
    let time = g.world.game_time;
    let left = &chunk(g, IGLOO).fluid_ticks;
    assert!(left.iter().all(|t| t.due >= time), "every due tick ran");
    assert_ne!(fluids(g), wet, "the fluids flowed");
}

// Writes a square of grown chunks like 26.3 saved them.
fn write_old_chunks(dir: &Path, scratch: &Path, list: &[ChunkPos]) {
    let world = ChunkStorage::open(dir, Compression::Zlib);
    // Entity files share the region format.
    let entities = ChunkStorage::open(scratch, Compression::Zlib);
    let (stone, grass) = (state("minecraft:stone"), state("minecraft:grass_block"));
    let chest_at = (CHEST[2] * 16 + CHEST[0], CHEST[1]);
    let (plains, desert) = (biome_id("minecraft:plains"), biome_id("minecraft:desert"));
    let quarts: Vec<u32> = (0..64)
        .map(|i| if i & 3 < 2 { plains } else { desert })
        .collect();
    let int = Tag::Int;
    for &pos in list {
        let sections = (-4..20)
            .map(|y| {
                let blocks: Vec<u32> = (0..4096)
                    .map(|i| match (i & 255, y * 16 + (i >> 8)) {
                        at if at == chest_at => state("minecraft:chest"),
                        (_, ..OLD_TOP) => stone,
                        (_, OLD_TOP) => grass,
                        _ => 0,
                    })
                    .collect();
                Tag::Compound(Compound::from_iter([
                    ("Y".into(), Tag::Byte(y as i8)),
                    (
                        "block_states".into(),
                        Tag::Compound(block_states_tag(&blocks)),
                    ),
                    ("biomes".into(), Tag::Compound(biomes_tag(&quarts))),
                ]))
            })
            .collect();
        let (x, z) = (pos.x * 16, pos.z * 16);
        let chest = Compound::from_iter([
            ("id".into(), Tag::from("minecraft:chest")),
            ("x".into(), int(x + CHEST[0])),
            ("y".into(), int(CHEST[1])),
            ("z".into(), int(z + CHEST[2])),
            (
                "LootTable".into(),
                Tag::from("minecraft:chests/igloo_chest"),
            ),
        ]);
        let tag = Compound::from_iter([
            ("DataVersion".into(), int(OLD_VERSION)),
            ("xPos".into(), int(pos.x)),
            ("yPos".into(), int(-4)),
            ("zPos".into(), int(pos.z)),
            ("Status".into(), Tag::from("minecraft:full")),
            ("LastUpdate".into(), Tag::Long(1)),
            ("InhabitedTime".into(), Tag::Long(77)),
            ("sections".into(), Tag::List(sections)),
            (
                "block_entities".into(),
                Tag::List(vec![Tag::Compound(chest)]),
            ),
        ]);
        world.save_raw(pos, tag);
        let at = [
            f64::from(x) + 8.5,
            f64::from(OLD_TOP + 1),
            f64::from(z) + 8.5,
        ];
        let cow = Compound::from_iter([
            ("id".into(), Tag::from("minecraft:cow")),
            ("UUID".into(), Tag::IntArray(vec![1, 2, pos.x, pos.z])),
            ("Pos".into(), Tag::List(at.map(Tag::Double).to_vec())),
        ]);
        entities.save_raw(
            pos,
            Compound::from_iter([
                ("DataVersion".into(), int(OLD_VERSION)),
                ("Position".into(), Tag::IntArray(vec![pos.x, pos.z])),
                ("Entities".into(), Tag::List(vec![Tag::Compound(cow)])),
            ]),
        );
    }
    world.close();
    entities.close();
    std::fs::create_dir_all(dir.join("entities")).expect("entity folder");
    for f in std::fs::read_dir(scratch.join("region")).expect("regions") {
        let f = f.expect("a region");
        std::fs::copy(f.path(), dir.join("entities").join(f.file_name())).expect("copied");
    }
}

fn old_square() -> Vec<ChunkPos> {
    (0..4)
        .flat_map(|dz| (0..4).map(move |dx| ChunkPos::new(OLD.x + dx, OLD.z + dz)))
        .collect()
}

// A normal world whose folder holds a square of chunks from 26.3 and nothing else.
fn old_world(name: &str) -> WorldDir {
    let dir = WorldDir::new(name);
    write_old_chunks(&dir.overworld(), &dir.0.join("entity-files"), &old_square());
    dir
}

#[test]
fn chunks_of_26_3_load_upgrade_and_blend_with_new_land() {
    let dir = old_world("old-world");
    let mut s = dir.open("old-chunks");
    let g = &mut s.game;
    let natural = {
        let generator = g.chunkgen.as_ref().expect("noise terrain").generator();
        generator.base_height(
            NEW.x * 16 + 15,
            NEW.z * 16 + 8,
            HeightmapKind::WorldSurfaceWg,
        )
    };
    assert!(
        natural < OLD_TOP - 40,
        "the new land is low by itself, {natural}"
    );
    let (plains, desert) = (biome_id("minecraft:plains"), biome_id("minecraft:desert"));
    for p in old_square() {
        g.ensure_chunk(p);
        let c = chunk(g, p);
        assert!(!c.generated, "a saved chunk is not new");
        assert_eq!(c.meta.inhabited_time, 77);
        for z in 2..14 {
            assert_eq!(c.biome(3, 70, z), plains);
            assert_eq!(c.biome(12, 70, z), desert);
        }
    }
    g.ensure_chunk(NEW);
    let high = (0..16).filter(|&z| chunk(g, NEW).block(15, OLD_TOP - 25, z) != 0);
    assert!(high.count() >= 12, "new land rises to the old chunks");

    let mut held: Vec<(ChunkPos, Content)> = Vec::new();
    for p in old_square() {
        let c = Content::of(g, p);
        assert_eq!(c.entities.len(), 1, "one saved cow and no first animals");
        assert_eq!(c.entities[0].0, "minecraft:cow");
        // A dungeon of the new land may reach in with a chest of its own.
        let saved = Tag::from("minecraft:chests/igloo_chest");
        let chests = c.data_of("minecraft:chest").into_iter();
        let saved = chests.filter(|d| d.get("LootTable") == Some(&saved));
        assert_eq!(saved.count(), 1, "the saved chest stays once");
        // Veins of the neighbours end before the middle.
        let (coal, old) = (state("minecraft:coal_ore"), chunk(g, p));
        let middle = (0..OLD_TOP).flat_map(|y| (6..10).map(move |i| (y, i)));
        let ores = middle.filter(|&(y, i)| (6..10).any(|z| old.block(i, y, z) == coal));
        assert_eq!(ores.count(), 0, "features of {p:?} placed again");
        held.push((p, c));
    }
    held.push((NEW, Content::of(g, NEW)));
    let biomes = chunk(g, OLD).column_biomes();
    for (p, c) in &held {
        reload(g, *p);
        assert_eq!(&Content::of(g, *p), c, "a reload keeps everything once");
    }
    let saved = g
        .store
        .chunks
        .load_raw(OLD)
        .unwrap()
        .expect("a saved chunk");
    assert_eq!(saved.get("DataVersion"), Some(&Tag::Int(DATA_VERSION)));
    assert!(
        chunk(g, OLD).column_biomes() == biomes,
        "biomes upgrade once"
    );
    s.game.save_on_stop();
    drop(s);

    let mut s = dir.open("old-chunks-again");
    let g = &mut s.game;
    for (p, c) in &held {
        g.ensure_chunk(*p);
        assert_eq!(&Content::of(g, *p), c, "a restart keeps everything once");
    }
    assert!(chunk(g, OLD).column_biomes() == biomes);
    // The same chunks would get animals as new ones.
    let count = |g: &mut Game| -> usize {
        let all = old_square();
        all.iter().map(|&p| chunk(g, p).entities.len()).sum()
    };
    let before = count(g);
    for p in old_square() {
        g.spawn_original_mobs(p);
    }
    assert!(count(g) > before, "fresh chunks here get first animals");
}

// Writes a complete chunk of this version.
fn write_complete_chunk(dir: &Path, pos: ChunkPos) {
    let mut c = Chunk::new(pos, biome_id("minecraft:plains"));
    let stone = state("minecraft:stone");
    for (y, i) in (c.min_y()..CHEST[1]).flat_map(|y| (0..256).map(move |i| (y, i))) {
        c.set_block(i & 15, y, i >> 4, stone);
    }
    let [x, y, z] = CHEST;
    c.set_block(x as usize, y, z as usize, state("minecraft:chest"));
    c.set_block_entity(x, y, z, BlockEntity::new("minecraft:chest"));
    let world = ChunkStorage::open(dir, Compression::Zlib);
    world.save_chunk(snapshot(&c, 0));
    world.close();
}

#[test]
fn ores_of_new_neighbours_change_only_the_sections_of_a_held_chunk() {
    let dir = WorldDir::new("ore-world");
    let held = ChunkPos::new(NEW.x + 1, NEW.z);
    write_complete_chunk(&dir.overworld(), held);
    let mut s = dir.open("ores");
    let g = &mut s.game;
    g.ensure_chunk(held);
    let at = [held.x * 16 + 8, CHEST[1], held.z * 16 + 8].map(f64::from);
    g.summon("minecraft:cow", at).expect("a cow");
    g.ensure_chunk(NEW);
    g.save_everything(true);
    let blocks = |g: &mut Game, p: ChunkPos| -> Vec<u32> {
        let c = chunk(g, p);
        let cells = (c.min_y()..=c.max_y()).flat_map(|y| (0..256).map(move |i| (i, y)));
        cells.map(|(i, y)| c.block(i & 15, y, i >> 4)).collect()
    };
    let rest = |g: &mut Game, p: ChunkPos| {
        let content = Content::of(g, p);
        let c = chunk(g, p);
        let ticks = (c.block_ticks.to_vec(), c.fluid_ticks.to_vec());
        let marks = c.meta.post_processing.clone();
        (content, ticks, marks, format!("{:?}", c.light), c.unsaved)
    };
    let (old, others) = (blocks(g, held), rest(g, held));
    assert_eq!((others.0.entities.len(), others.4), (1, false));
    g.outbox.clear();
    g.land_ores();
    assert!(g.outbox.is_empty(), "nobody is told about the ores");
    let now = blocks(g, held);
    let changed: Vec<_> = old.iter().zip(&now).filter(|(a, b)| a != b).collect();
    assert!(changed.len() > 10, "ores crossed into the held chunk");
    let stone = state("minecraft:stone");
    assert!(changed.iter().all(|(a, b)| **a == stone && **b != 0));
    assert_eq!(rest(g, held), others, "all beside the sections stays");
    reload(g, held);
    assert_eq!(blocks(g, held), old, "unsaved ores go with the chunk");
    assert_eq!(rest(g, held).0, others.0);
}

#[test]
fn new_neighbours_see_the_blocks_a_held_chunk_has_now() {
    let dir = WorldDir::new("edge-world");
    let held = ChunkPos::new(NEW.x + 1, NEW.z);
    write_complete_chunk(&dir.overworld(), held);
    let mut s = dir.open("edge");
    let g = &mut s.game;
    g.ensure_chunk(held);
    let (stone, obsidian) = (state("minecraft:stone"), state("minecraft:obsidian"));
    let c = chunk(g, held);
    let cells: Vec<_> = (c.min_y()..=c.max_y())
        .flat_map(|y| (0..256).map(move |i| (i & 15, y, i >> 4)))
        .collect();
    for &(x, y, z) in &cells {
        if c.block(x, y, z) == stone {
            c.set_block(x, y, z, obsidian);
        }
    }
    c.unsaved = true;
    g.ensure_chunk(NEW);
    assert!(
        !chunk(g, held).unsaved,
        "it was saved for its new neighbour"
    );
    g.land_ores();
    let c = chunk(g, held);
    let ores = cells
        .iter()
        .filter(|&&(x, y, z)| y < CHEST[1] && c.block(x, y, z) != obsidian)
        .count();
    assert_eq!(ores, 0, "ores only replace stone");
}

// A flat world with one forced chunk.
fn rock(name: &str) -> TestServer {
    let mut s = TestServer::new(name);
    let g = &mut s.game;
    let home = ChunkPos::new(0, 0);
    g.ensure_chunk(home);
    around(home).for_each(|p| g.ensure_chunk(p));
    g.dims.cur.forced.insert([0, 0]);
    let stone = state("minecraft:stone");
    for (x, y, z) in
        (4..=8).flat_map(|x| (70..=74).flat_map(move |y| (4..=8).map(move |z| (x, y, z))))
    {
        put(g, [x, y, z], stone);
    }
    put(g, [7, 72, 6], 0);
    put(g, [8, 72, 6], 0);
    s
}

#[test]
fn grown_features_schedule_their_ticks_in_the_game() {
    let mut s = rock("feature-ticks");
    let spring = [6, 72, 6];
    assert!(s.game.place_feature("minecraft:spring_water", spring));
    let water = state("minecraft:water");
    assert_eq!(s.game.bs(spring), water);
    let ticks = &chunk(&mut s.game, ChunkPos::new(0, 0)).fluid_ticks;
    assert!(
        ticks.iter().any(|t| t.pos == spring),
        "the spring waits for its tick"
    );
    assert_eq!(s.game.bs([7, 72, 6]), 0);
    for _ in 0..8 {
        s.tick();
    }
    assert_ne!(s.game.bs([7, 72, 6]), 0, "the spring flows out of the hole");
}

#[test]
fn grown_nests_hold_their_bees() {
    let mut s = rock("feature-bees");
    let g = &mut s.game;
    let root = [2, 80, 2];
    put(g, [2, 79, 2], state("minecraft:dirt"));
    assert!(g.place_feature("minecraft:super_birch_bees", root));
    let made = Content::of(g, ChunkPos::new(0, 0));
    let nests = made.data_of("minecraft:beehive");
    assert_eq!(nests.len(), 1, "every tree of this feature has a nest");
    let Some(Tag::List(bees)) = nests[0].get("bees") else {
        panic!("a nest with bees");
    };
    assert!((2..=3).contains(&bees.len()));
}

#[test]
fn placed_gateways_know_their_exit() {
    let mut s = rock("feature-end");
    let g = &mut s.game;
    let home = ChunkPos::new(0, 0);
    assert!(g.place_feature("minecraft:end_gateway_return", [6, 90, 6]));
    let made = Content::of(g, home);
    let gates = made.data_of("minecraft:end_gateway");
    assert_eq!(gates.len(), 1);
    let exit = Tag::IntArray(vec![100, 50, 0]);
    assert_eq!(gates[0].get("exit_portal"), Some(&exit));
    assert_eq!(gates[0].get("ExactTeleport"), Some(&Tag::from(true)));
}

#[test]
fn spikes_of_a_new_end_carry_their_crystal_once() {
    let dir = WorldDir::new("end-world");
    let mut s = dir.open("end-spike");
    let checked = s.game.with_dim(2, |g| {
        let seed = g.world_seed(2);
        let (x, z, _, height, _) = magnetite_worldgen::feature::end_spikes(seed)[0];
        let pos = ChunkPos::new(x >> 4, z >> 4);
        g.ensure_chunk(pos);
        let made = Content::of(g, pos);
        assert_eq!(made.entities_of("minecraft:end_crystal"), 1);
        let id = *g.spike_crystals().first().expect("the fight finds it");
        let at = g.entities.get(id).expect("a crystal").pos;
        let want = [x, height + 1, z].map(f64::from);
        assert_eq!([at.x - 0.5, at.y, at.z - 0.5], want);
        reload(g, pos);
        assert_eq!(Content::of(g, pos), made, "a reload keeps it once");
    });
    assert!(checked.is_some(), "the End is there");
}

#[test]
fn desert_wells_hide_their_finds() {
    let mut s = rock("feature-well");
    let g = &mut s.game;
    let well = magnetite_command::server::PlaceOp::Feature {
        id: "minecraft:desert_well".into(),
        pos: [6, 90, 6],
    };
    assert_eq!(g.cmd_place(&well), Ok(()));
    let home = ChunkPos::new(0, 0);
    let made = Content::of(g, home);
    let finds = made.data_of("minecraft:brushable_block");
    assert_eq!(finds.len(), 2, "two spots hide something");
    for f in finds {
        let loot = f.get("LootTable").and_then(Tag::as_str);
        assert_eq!(loot, Some("minecraft:archaeology/desert_well"));
    }
}

#[test]
fn claimed_points_of_other_worlds_survive_a_restart() {
    const NETHER: u8 = 1;
    const WORK: [i32; 3] = [40, 100, 40];
    let dir = WorldDir::new("points-world");
    let mut s = dir.open("points");
    let g = &mut s.game;
    assert!(g.enter(NETHER), "the nether loads");
    g.ensure_chunk(ChunkPos::new(2, 2));
    let composter = state("minecraft:composter");
    put(g, WORK, composter);
    g.dims.cur.pois.changed(WORK, 0, composter);
    assert!(g.dims.cur.pois.take(WORK), "someone claims it");
    g.enter(0);
    g.save_on_stop();
    drop(s);
    let mut s = dir.open("points-again");
    let g = &mut s.game;
    assert!(g.enter(NETHER), "the nether loads");
    g.ensure_chunk(ChunkPos::new(2, 2));
    let back = g.dims.cur.pois.at(WORK).expect("the point is back");
    assert_eq!(back.free_tickets, 0, "it is still claimed");
}
