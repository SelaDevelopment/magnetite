// Copied flat world light against a full relight.

use magnetite_data::blocks::default_state;
use magnetite_light::{Uniform, chunks_added, chunks_added_uniform, light_area, set_blocks};
use magnetite_world::{Chunk, ChunkCell, ChunkLight, ChunkPos, FlatGenerator};
use std::collections::HashMap;

type Map = HashMap<ChunkPos, Box<ChunkCell>>;

fn square(c: ChunkPos, r: i32) -> Vec<ChunkPos> {
    (-r..=r)
        .flat_map(|dz| (-r..=r).map(move |dx| ChunkPos::new(c.x + dx, c.z + dz)))
        .collect()
}

fn load(map: &mut Map, g: &FlatGenerator, list: &[ChunkPos]) {
    for &p in list {
        map.entry(p)
            .or_insert_with(|| Box::new(ChunkCell::new(g.generate(p))));
    }
}

fn light(map: &mut Map, p: ChunkPos) -> &ChunkLight {
    &map.get_mut(&p).unwrap().inner_mut().light
}

fn same_light(a: &ChunkLight, b: &ChunkLight, what: &str) {
    assert_eq!(a.sky, b.sky, "sky of {what}");
    assert_eq!(a.block, b.block, "block of {what}");
    assert_eq!(a.sources, b.sources, "sources of {what}");
    assert_eq!(a.lit, b.lit, "lit of {what}");
}

#[test]
fn copied_light_matches_full_relight() {
    let g = FlatGenerator::default();
    let uniform = Uniform::new(g.generate(ChunkPos::new(0, 0)).sections, g.min_y());
    for center in [ChunkPos::new(0, 0), ChunkPos::new(-37, 1000)] {
        // Every chunk of an eleven wide square lit at once, like vanilla with all loaded.
        let mut chunks: Vec<Chunk> = square(center, 5)
            .into_iter()
            .map(|p| g.generate(p))
            .collect();
        let all: Vec<ChunkPos> = chunks.iter().map(|c| c.pos).collect();
        let mut refs: Vec<&mut Chunk> = chunks.iter_mut().collect();
        light_area(&mut refs, &all);
        let full: HashMap<ChunkPos, ChunkLight> =
            chunks.into_iter().map(|c| (c.pos, c.light)).collect();
        let mut map = Map::new();
        let near = square(center, 3);
        load(&mut map, &g, &near);
        let changed = chunks_added_uniform(&mut map, &near, &uniform);
        assert!(changed.is_empty(), "fresh chunks need no updates");
        for p in near {
            same_light(light(&mut map, p), &full[&p], &format!("{p:?}"));
        }
    }
}

#[test]
fn edited_neighbours_light_like_generated_ones() {
    let g = FlatGenerator::default();
    let uniform = Uniform::new(g.generate(ChunkPos::new(0, 0)).sections, g.min_y());
    let y = g.surface_y();
    let torch = default_state("torch").unwrap();
    let stone = default_state("stone").unwrap();
    let edits = [
        ([15, y, 5], torch),
        ([31, y, 9], torch),
        ([14, y - 1, 6], 0),
        ([30, y - 1, 30], 0),
        ([14, y - 2, 6], 0),
        ([3, y + 3, 3], stone),
        ([4, y + 40, 4], stone),
    ];
    let start = square(ChunkPos::new(0, 0), 1);
    let later: Vec<ChunkPos> = square(ChunkPos::new(0, 0), 3)
        .into_iter()
        .filter(|p| !start.contains(p))
        .collect();
    let mut maps = Vec::new();
    for copy in [false, true] {
        let mut map = Map::new();
        let add = |map: &mut Map, list: &[ChunkPos]| {
            load(map, &g, list);
            if copy {
                chunks_added_uniform(map, list, &uniform)
            } else {
                chunks_added(map, list, |p| Some(g.generate(p)))
            }
        };
        add(&mut map, &start);
        set_blocks(&mut map, &edits);
        // A chunk saved with an edit arrives next to fresh ones.
        let mut saved = g.generate(ChunkPos::new(2, 2));
        saved.set_block(0, y + 1, 0, default_state("glowstone").unwrap());
        map.insert(ChunkPos::new(2, 2), Box::new(ChunkCell::new(saved)));
        let changed = add(&mut map, &later);
        maps.push((map, changed));
    }
    let (mut copied, copied_changed) = maps.pop().unwrap();
    let (mut made, made_changed) = maps.pop().unwrap();
    assert_eq!(copied_changed, made_changed);
    for p in square(ChunkPos::new(0, 0), 3) {
        let a = light(&mut copied, p).clone();
        same_light(&a, light(&mut made, p), &format!("{p:?}"));
    }
    let lit = light(&mut copied, ChunkPos::new(2, 0)).block_at(0, y, 9);
    assert_eq!(lit, 13, "torch light crosses into the new chunk");
}
