// Incremental light updates on a flat world.

use magnetite_data::blocks::default_state;
use magnetite_light::{chunks_added, set_blocks};
use magnetite_world::{ChunkCell, ChunkPos, FlatGenerator};
use std::collections::HashMap;

type Map = HashMap<ChunkPos, Box<ChunkCell>>;

fn world() -> (Map, FlatGenerator) {
    let g = FlatGenerator::default();
    let mut map = Map::new();
    let mut added = Vec::new();
    for dz in -2..=2 {
        for dx in -2..=2 {
            let p = ChunkPos::new(dx, dz);
            map.insert(p, Box::new(ChunkCell::new(g.generate(p))));
            added.push(p);
        }
    }
    let changed = chunks_added(&mut map, &added, |p| Some(g.generate(p)));
    assert!(changed.is_empty(), "fresh chunks need no updates");
    (map, g)
}

fn block_light(map: &mut Map, x: i32, y: i32, z: i32) -> u8 {
    let c = map
        .get_mut(&ChunkPos::new(x >> 4, z >> 4))
        .unwrap()
        .inner_mut();
    c.light.block_at((x & 15) as usize, y, (z & 15) as usize)
}

fn sky_light(map: &mut Map, x: i32, y: i32, z: i32) -> u8 {
    let c = map
        .get_mut(&ChunkPos::new(x >> 4, z >> 4))
        .unwrap()
        .inner_mut();
    c.light.sky_at((x & 15) as usize, y, (z & 15) as usize)
}

#[test]
fn torch_lights_and_unlights() {
    let (mut map, g) = world();
    let y = g.surface_y();
    let torch = default_state("torch").unwrap();
    assert_eq!(block_light(&mut map, 14, y, 5), 0);

    let (olds, changed) = set_blocks(&mut map, &[([14, y, 5], torch)]);
    assert_eq!(olds, vec![Some(0)]);
    assert_eq!(block_light(&mut map, 14, y, 5), 14);
    assert_eq!(block_light(&mut map, 15, y, 5), 13);
    // Light crosses into the next chunk and fades out.
    assert_eq!(block_light(&mut map, 16, y, 5), 12);
    assert_eq!(block_light(&mut map, 14 + 13, y, 5), 1);
    assert_eq!(block_light(&mut map, 14 + 14, y, 5), 0);
    assert_eq!(block_light(&mut map, 14, y + 2, 5), 12);
    assert_eq!(sky_light(&mut map, 14, y, 5), 15);
    let touched: Vec<ChunkPos> = changed
        .iter()
        .filter(|c| !c.block.is_empty())
        .map(|c| c.pos)
        .collect();
    assert!(touched.contains(&ChunkPos::new(0, 0)) && touched.contains(&ChunkPos::new(1, 0)));

    let (olds, changed) = set_blocks(&mut map, &[([14, y, 5], 0)]);
    assert_eq!(olds, vec![Some(torch)]);
    for x in 0..32 {
        for dy in -1..3 {
            assert_eq!(block_light(&mut map, x, y + dy, 5), 0, "dark at {x}");
        }
    }
    assert!(
        changed
            .iter()
            .any(|c| c.pos == ChunkPos::new(1, 0) && !c.block.is_empty())
    );
}

#[test]
fn roof_shades_and_clears() {
    let (mut map, g) = world();
    let y = g.surface_y();
    let stone = default_state("stone").unwrap();
    let roof: Vec<([i32; 3], u32)> = (0..5)
        .flat_map(|x| (0..5).map(move |z| ([x, y + 3, z], stone)))
        .collect();
    set_blocks(&mut map, &roof);
    // Sky light reaches under the roof from the open sides only.
    assert_eq!(sky_light(&mut map, 2, y, 2), 12);
    assert_eq!(sky_light(&mut map, 0, y, 2), 14);
    assert_eq!(sky_light(&mut map, 2, y + 4, 2), 15);
    let open: Vec<([i32; 3], u32)> = roof.iter().map(|&(p, _)| (p, 0)).collect();
    set_blocks(&mut map, &open);
    assert_eq!(sky_light(&mut map, 2, y, 2), 15);
    assert_eq!(sky_light(&mut map, 2, y + 3, 2), 15);
}

#[test]
fn arriving_chunk_is_repaired_next_to_edits() {
    let (mut map, g) = world();
    let y = g.surface_y();
    let torch = default_state("torch").unwrap();
    let east = ChunkPos::new(1, 0);
    // A torch at the border while the east chunk is unloaded.
    let away = map.remove(&east).unwrap();
    set_blocks(&mut map, &[([15, y, 5], torch)]);
    assert_eq!(block_light(&mut map, 15, y, 5), 14);
    map.insert(east, away);
    assert_eq!(block_light(&mut map, 16, y, 5), 0, "stale before arrival");
    chunks_added(&mut map, &[east], |p| Some(g.generate(p)));
    assert_eq!(block_light(&mut map, 16, y, 5), 13);
    assert_eq!(block_light(&mut map, 28, y, 5), 1);
    // The torch goes while the east chunk is away, so it comes back with stale light.
    let away = map.remove(&east).unwrap();
    set_blocks(&mut map, &[([15, y, 5], 0)]);
    map.insert(east, away);
    assert_eq!(block_light(&mut map, 16, y, 5), 13, "stale before arrival");
    chunks_added(&mut map, &[east], |p| Some(g.generate(p)));
    for x in 16..32 {
        assert_eq!(block_light(&mut map, x, y, 5), 0, "dark at {x}");
    }
}
