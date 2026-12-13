// Single piece structures such as pyramids, huts, igloos and buried treasure.

use super::scattered_place::{BuriedTreasure, DesertPyramid, JungleTemple, SwampHut};
use super::template_piece::{Ignore, Special, TemplatePiece};
use crate::generator::HeightmapKind;
use crate::random::RandomSource;
use crate::structure::geom::{BoundingBox, Direction, Pos, Rotation};
use crate::structure::{GenCtx, Piece, PieceData, Stub};

fn scattered_piece(
    ctx: &mut GenCtx<'_>,
    kind: &'static str,
    size: (i32, i32, i32),
    data: fn(BoundingBox) -> PieceData,
) -> Piece {
    let (w, h, d) = size;
    let dir = Direction::random_horizontal(&mut ctx.random);
    let bbox = BoundingBox::make(ctx.min_block_x(), 64, ctx.min_block_z(), dir, w, h, d);
    let mut p = Piece::new(kind, bbox);
    p.orientation = Some(dir);
    p.data = data(bbox);
    p
}

fn single<'a>(
    ctx: &mut GenCtx<'a>,
    kind: &'static str,
    (w, h, d): (i32, i32, i32),
    data: fn(BoundingBox) -> PieceData,
) -> Option<Stub<'a>> {
    if !ctx.could_exist_on_top_of_chunk_center() {
        return None;
    }
    if ctx.lowest_y(w, d) < ctx.sea_level() {
        return None;
    }
    ctx.on_top_of_chunk_center_unchecked(HeightmapKind::WorldSurfaceWg, move |ctx, b| {
        b.add(scattered_piece(ctx, kind, (w, h, d), data));
    })
}

pub fn desert_pyramid<'a>(ctx: &mut GenCtx<'a>) -> Option<Stub<'a>> {
    single(ctx, "tedp", (21, 15, 21), DesertPyramid::data)
}

pub fn jungle_temple<'a>(ctx: &mut GenCtx<'a>) -> Option<Stub<'a>> {
    single(ctx, "tejp", (12, 10, 15), JungleTemple::data)
}

pub fn swamp_hut<'a>(ctx: &mut GenCtx<'a>) -> Option<Stub<'a>> {
    ctx.on_top_of_chunk_center(HeightmapKind::WorldSurfaceWg, |ctx, b| {
        b.add(scattered_piece(ctx, "tesh", (7, 7, 9), SwampHut::data));
    })
}

const IGLOO_TOP: &str = "igloo/top";
const IGLOO_MIDDLE: &str = "igloo/middle";
const IGLOO_BOTTOM: &str = "igloo/bottom";

/// Settings every igloo piece of a template has.
pub(in crate::structure) fn igloo_settings(t: &mut TemplatePiece) {
    t.pivot = match t.template.as_str() {
        IGLOO_TOP => (3, 5, 5),
        IGLOO_MIDDLE => (1, 3, 1),
        _ => (3, 6, 7),
    };
    t.ignore = Ignore::StructureBlock;
    t.liquid_ignore = true;
    t.special = Special::Igloo;
}

fn igloo_piece(name: &str, pos: Pos, rot: Rotation, depth: i32) -> Piece {
    let off = match name {
        IGLOO_TOP => (0, 0, 0),
        IGLOO_MIDDLE => (2, -3, 4),
        _ => (0, -3, -2),
    };
    let mut t = TemplatePiece::new(
        name,
        (pos.0 + off.0, pos.1 + off.1 - depth, pos.2 + off.2),
        rot,
    );
    igloo_settings(&mut t);
    t.into_piece("iglu")
}

pub fn igloo<'a>(ctx: &mut GenCtx<'a>) -> Option<Stub<'a>> {
    ctx.on_top_of_chunk_center(HeightmapKind::WorldSurfaceWg, |ctx, b| {
        let start = (ctx.min_block_x(), 90, ctx.min_block_z());
        let rot = Rotation::random(&mut ctx.random);
        if ctx.random.next_double() < 0.5 {
            let depth = ctx.random.next_int_bound(8) + 4;
            b.add(igloo_piece(IGLOO_BOTTOM, start, rot, depth * 3));
            for i in 0..depth - 1 {
                b.add(igloo_piece(IGLOO_MIDDLE, start, rot, i * 3));
            }
        }
        b.add(igloo_piece(IGLOO_TOP, start, rot, 0));
    })
}

pub fn buried_treasure<'a>(ctx: &mut GenCtx<'a>) -> Option<Stub<'a>> {
    ctx.on_top_of_chunk_center(HeightmapKind::OceanFloorWg, |ctx, b| {
        let pos = (ctx.min_block_x() + 9, 90, ctx.min_block_z() + 9);
        let mut p = Piece::new("btp", BoundingBox::of_pos(pos));
        p.data = BuriedTreasure::data();
        b.add(p);
    })
}
