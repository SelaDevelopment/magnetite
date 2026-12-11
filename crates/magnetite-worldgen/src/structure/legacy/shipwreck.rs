// Shipwrecks.

use super::template_piece::{Special, TemplatePiece};
use crate::generator::HeightmapKind;
use crate::random::RandomSource;
use crate::structure::geom::Rotation;
use crate::structure::template::Template;
use crate::structure::{GenCtx, Stub};

const BEACHED: [&str; 11] = [
    "with_mast",
    "sideways_full",
    "sideways_fronthalf",
    "sideways_backhalf",
    "rightsideup_full",
    "rightsideup_fronthalf",
    "rightsideup_backhalf",
    "with_mast_degraded",
    "rightsideup_full_degraded",
    "rightsideup_fronthalf_degraded",
    "rightsideup_backhalf_degraded",
];

const OCEAN: [&str; 20] = [
    "with_mast",
    "upsidedown_full",
    "upsidedown_fronthalf",
    "upsidedown_backhalf",
    "sideways_full",
    "sideways_fronthalf",
    "sideways_backhalf",
    "rightsideup_full",
    "rightsideup_fronthalf",
    "rightsideup_backhalf",
    "with_mast_degraded",
    "upsidedown_full_degraded",
    "upsidedown_fronthalf_degraded",
    "upsidedown_backhalf_degraded",
    "sideways_full_degraded",
    "sideways_fronthalf_degraded",
    "sideways_backhalf_degraded",
    "rightsideup_full_degraded",
    "rightsideup_fronthalf_degraded",
    "rightsideup_backhalf_degraded",
];

/// Finds the generation point of a shipwreck.
pub fn find<'a>(ctx: &mut GenCtx<'a>, beached: bool) -> Option<Stub<'a>> {
    let kind = if beached {
        HeightmapKind::WorldSurfaceWg
    } else {
        HeightmapKind::OceanFloorWg
    };
    ctx.on_top_of_chunk_center(kind, move |ctx, b| {
        let rot = Rotation::random(&mut ctx.random);
        let pos = (ctx.min_block_x(), 90, ctx.min_block_z());
        let list: &[&str] = if beached { &BEACHED } else { &OCEAN };
        let name = list[ctx.random.next_int_bound(list.len() as i32) as usize];
        let mut tp = TemplatePiece::new(&format!("shipwreck/{name}"), pos, rot);
        tp.pivot = (4, 0, 15);
        tp.special = Special::Shipwreck { beached };
        let size = Template::load(&tp.template).map_or((0, 0, 0), |t| t.size);
        let bb = tp.bounding_box();
        if size.0 > 32 || size.1 > 32 {
            // vanilla passes the span and the z in swapped order here
            let height = if beached {
                let min_y = ctx.lowest_y_at(bb.min_x, bb.x_span(), bb.min_z, bb.z_span());
                min_y - size.1 / 2 - ctx.random.next_int_bound(3)
            } else {
                ctx.mean_first_occupied_height(bb.min_x, bb.x_span(), bb.min_z, bb.z_span())
            };
            tp.pos.1 = height;
        }
        let mut piece = tp.into_piece("shipwreck");
        piece.bbox = bb;
        b.add(piece);
    })
}
