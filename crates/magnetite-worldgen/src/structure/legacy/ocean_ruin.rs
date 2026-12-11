// Ocean ruins.

use super::template_piece::{Special, TemplatePiece};
use crate::generator::HeightmapKind;
use crate::random::RandomSource;
use crate::structure::geom::{BoundingBox, Mirror, Pos, Rotation, transform};
use crate::structure::{GenCtx, PiecesBuilder, Stub};

fn nint(r: &mut impl RandomSource, min: i32, max: i32) -> i32 {
    if min >= max {
        min
    } else {
        r.next_int_bound(max - min + 1) + min
    }
}

fn ruin(
    name: &str,
    pos: Pos,
    rot: Rotation,
    integrity: f32,
    warm: bool,
    large: bool,
) -> crate::structure::Piece {
    let mut tp = TemplatePiece::new(&format!("underwater_ruin/{name}"), pos, rot);
    tp.mirror = Mirror::None;
    tp.integrity = Some(integrity);
    tp.special = Special::OceanRuin { warm, large };
    tp.into_piece("orp")
}

fn add_piece(
    r: &mut impl RandomSource,
    b: &mut PiecesBuilder,
    pos: Pos,
    rot: Rotation,
    warm: bool,
    large: bool,
    integrity: f32,
) {
    if warm {
        let name = if large {
            format!("big_warm_{}", 4 + r.next_int_bound(4))
        } else {
            format!("warm_{}", 1 + r.next_int_bound(8))
        };
        b.add(ruin(&name, pos, rot, integrity, true, large));
    } else {
        let n = if large { 4 } else { 8 };
        let idx = r.next_int_bound(n);
        let pick = |kind: &str| -> String {
            let i = if large && idx == 3 { 8 } else { idx + 1 };
            if large {
                format!("big_{kind}_{i}")
            } else {
                format!("{kind}_{}", idx + 1)
            }
        };
        b.add(ruin(&pick("brick"), pos, rot, integrity, false, large));
        b.add(ruin(&pick("cracked"), pos, rot, 0.7, false, large));
        b.add(ruin(&pick("mossy"), pos, rot, 0.5, false, large));
    }
}

/// Finds the generation point of an ocean ruin.
pub fn find<'a>(ctx: &mut GenCtx<'a>, warm: bool, cluster: f32, large_p: f32) -> Option<Stub<'a>> {
    ctx.on_top_of_chunk_center(HeightmapKind::OceanFloorWg, move |ctx, b| {
        let pos = (ctx.min_block_x(), 90, ctx.min_block_z());
        let rot = Rotation::random(&mut ctx.random);
        let r = &mut ctx.random;
        let large = r.next_float() <= large_p;
        let base = if large { 0.9f32 } else { 0.8f32 };
        add_piece(r, b, pos, rot, warm, large, base);
        if large && r.next_float() <= cluster {
            add_cluster(r, b, pos, rot, warm);
        }
    })
}

fn add_cluster(
    r: &mut impl RandomSource,
    b: &mut PiecesBuilder,
    p: Pos,
    rot: Rotation,
    warm: bool,
) {
    let parent = (p.0, 90, p.2);
    let c = transform((15, 0, 15), Mirror::None, rot, (0, 0, 0));
    let corner = (c.0 + parent.0, c.1 + parent.1, c.2 + parent.2);
    let parent_bb = BoundingBox::from_corners(parent, corner);
    let origin = (parent.0.min(corner.0), parent.1, parent.2.min(corner.2));
    let mut all: Vec<Pos> = Vec::new();
    let o = |dx: i32, dz: i32| (origin.0 + dx, origin.1, origin.2 + dz);
    let a = nint(r, 1, 8);
    let z = nint(r, 1, 7);
    all.push(o(-16 + a, 16 + z));
    let a = nint(r, 1, 8);
    let z = nint(r, 1, 7);
    all.push(o(-16 + a, z));
    let a = nint(r, 1, 8);
    let z = nint(r, 4, 8);
    all.push(o(-16 + a, -16 + z));
    let a = nint(r, 1, 7);
    let z = nint(r, 1, 7);
    all.push(o(a, 16 + z));
    let a = nint(r, 1, 7);
    let z = nint(r, 4, 6);
    all.push(o(a, -16 + z));
    let a = nint(r, 1, 7);
    let z = nint(r, 3, 8);
    all.push(o(16 + a, 16 + z));
    let a = nint(r, 1, 7);
    let z = nint(r, 1, 7);
    all.push(o(16 + a, z));
    let a = nint(r, 1, 7);
    let z = nint(r, 4, 8);
    all.push(o(16 + a, -16 + z));
    let ruins = nint(r, 4, 8);
    for _ in 0..ruins {
        if !all.is_empty() {
            let idx = r.next_int_bound(all.len() as i32) as usize;
            let pos = all.remove(idx);
            let nrot = Rotation::random(r);
            let nc = transform((5, 0, 6), Mirror::None, nrot, (0, 0, 0));
            let next_corner = (nc.0 + pos.0, nc.1 + pos.1, nc.2 + pos.2);
            let next_bb = BoundingBox::from_corners(pos, next_corner);
            if !next_bb.intersects(&parent_bb) {
                add_piece(r, b, pos, nrot, warm, false, 0.8);
            }
        }
    }
}
