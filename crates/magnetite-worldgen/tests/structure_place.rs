use magnetite_world::{Chunk, ChunkPos};
use magnetite_worldgen::structure::StructureGenerator;
use magnetite_worldgen::{Dimension, WorldGenerator};

// A village start must place blocks in the chunks it covers.
#[test]
fn village_places_blocks() {
    let g = WorldGenerator::new(Dimension::Overworld, 12345).unwrap();
    let sg = StructureGenerator::new(&g);
    let ([bx, _, bz], _) = sg
        .locate(
            &["minecraft:village_plains".into()],
            [0; 3],
            3,
            |_, _, _| true,
        )
        .expect("village");
    let start = sg
        .starts_in_chunk(ChunkPos::new(bx >> 4, bz >> 4))
        .into_iter()
        .find(|s| s.structure == "minecraft:village_plains")
        .expect("start");
    let mut solid = 0usize;
    let mut chunks = 0;
    for cx in (start.bbox.min_x >> 4)..=(start.bbox.max_x >> 4) {
        for cz in (start.bbox.min_z >> 4)..=(start.bbox.max_z >> 4) {
            let mut chunk = Chunk::new(ChunkPos::new(cx, cz), 0);
            if sg.place_in_chunk(&start, &mut chunk) == 0 {
                continue;
            }
            chunks += 1;
            for x in 0..16 {
                for z in 0..16 {
                    for y in (start.bbox.min_y - 16)..=(start.bbox.max_y + 8) {
                        if chunk.block(x, y, z) != 0 {
                            solid += 1;
                        }
                    }
                }
            }
        }
    }
    eprintln!(
        "village placed {solid} blocks in {chunks} chunks, {} pieces",
        start.pieces.len()
    );
    assert!(solid > 500 && chunks > 0);
}

// Igloo pieces place through the plain template path.
#[test]
fn igloo_places_blocks() {
    let g = WorldGenerator::new(Dimension::Overworld, -7242911342975122821).unwrap();
    let sg = StructureGenerator::new(&g);
    let ([bx, _, bz], _) = sg
        .locate(&["minecraft:igloo".into()], [0; 3], 3, |_, _, _| true)
        .expect("an igloo near the origin");
    let start = sg
        .starts_in_chunk(ChunkPos::new(bx >> 4, bz >> 4))
        .into_iter()
        .find(|s| s.structure == "minecraft:igloo")
        .expect("start");
    let mut total = 0;
    for cx in (start.bbox.min_x >> 4)..=(start.bbox.max_x >> 4) {
        for cz in (start.bbox.min_z >> 4)..=(start.bbox.max_z >> 4) {
            let mut chunk = Chunk::new(ChunkPos::new(cx, cz), 0);
            sg.place_in_chunk(&start, &mut chunk);
            for x in 0..16 {
                for z in 0..16 {
                    for y in 0..120 {
                        if chunk.block(x, y, z) != 0 {
                            total += 1;
                        }
                    }
                }
            }
        }
    }
    eprintln!("igloo placed {total} blocks");
    assert!(total > 50);
}
