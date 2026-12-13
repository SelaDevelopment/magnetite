// Ocean monuments.

use super::monument_place::MonumentPlacer;
use super::monument_rooms;
use crate::generator::HeightmapKind;
use crate::random::RandomSource;
use crate::structure::geom::Direction;
use crate::structure::{BoundingBox, GenCtx, Piece, PieceData, Stub};
use std::sync::Arc;

const SURROUNDING: [&str; 11] = [
    "minecraft:deep_frozen_ocean",
    "minecraft:deep_cold_ocean",
    "minecraft:deep_ocean",
    "minecraft:deep_lukewarm_ocean",
    "minecraft:frozen_ocean",
    "minecraft:ocean",
    "minecraft:cold_ocean",
    "minecraft:lukewarm_ocean",
    "minecraft:warm_ocean",
    "minecraft:river",
    "minecraft:frozen_river",
];

/// True when all biomes around the monument are ocean or river.
fn surrounded(ctx: &GenCtx<'_>) -> bool {
    let x = ctx.min_block_x() + 9;
    let z = ctx.min_block_z() + 9;
    let y = ctx.sea_level();
    for qx in (x - 29) >> 2..=(x + 29) >> 2 {
        for qy in (y - 29) >> 2..=(y + 29) >> 2 {
            for qz in (z - 29) >> 2..=(z + 29) >> 2 {
                let b = ctx.sg.generator().biome_at(qx, qy, qz);
                if !SURROUNDING.contains(&&*b.name) {
                    return false;
                }
            }
        }
    }
    true
}

/// Finds the generation point of an ocean monument.
pub fn find<'a>(ctx: &mut GenCtx<'a>) -> Option<Stub<'a>> {
    if !surrounded(ctx) {
        return None;
    }
    ctx.on_top_of_chunk_center(HeightmapKind::OceanFloorWg, |ctx, b| {
        let west = ctx.min_block_x() - 29;
        let north = ctx.min_block_z() - 29;
        b.add(building(&mut ctx.random, west, north, None));
    })
}

/// The monument piece, a saved one keeps its direction and builds the rooms again.
pub fn building(
    random: &mut impl RandomSource,
    west: i32,
    north: i32,
    saved: Option<Direction>,
) -> Piece {
    let rolled = Direction::random_horizontal(random);
    let dir = saved.unwrap_or(rolled);
    let mut p = Piece::new("omb", BoundingBox::make(west, 39, north, dir, 58, 23, 58));
    p.orientation = Some(dir);
    let layout = monument_rooms::generate(random, west, north, dir);
    p.data = PieceData::Custom(Arc::new(MonumentPlacer { layout }));
    p
}
