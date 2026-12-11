// Nether fossils.

use super::template_piece::{Special, TemplatePiece};
use crate::random::RandomSource;
use crate::structure::column::column;
use crate::structure::defs::HeightProvider;
use crate::structure::geom::Rotation;
use crate::structure::{GenCtx, Stub};

fn sturdy_up(state: u32) -> bool {
    let b = magnetite_data::blocks::collision_boxes(state);
    b.len() == 1 && b[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]
}

/// Finds the generation point of a nether fossil.
pub fn find<'a>(ctx: &mut GenCtx<'a>, height: &'a HeightProvider) -> Option<Stub<'a>> {
    let x = ctx.min_block_x() + ctx.random.next_int_bound(16);
    let z = ctx.min_block_z() + ctx.random.next_int_bound(16);
    let sea = ctx.sea_level();
    let (gmin, gdepth) = (ctx.gen_min_y(), ctx.gen_depth());
    let mut y = height.sample(&mut ctx.random, gmin, gdepth);
    let col = column(ctx.sg.generator(), x, z);
    let soul_sand = crate::structure::states::state("minecraft:soul_sand");
    while y > sea {
        let current = col.block(y);
        y -= 1;
        let below = col.block(y);
        if magnetite_data::blocks::is_air_state(current) && (below == soul_sand || sturdy_up(below))
        {
            break;
        }
    }
    if y <= sea {
        return None;
    }
    let pos = (x, y, z);
    Some(Stub {
        pos,
        build: Box::new(move |ctx, b| {
            let rot = Rotation::random(&mut ctx.random);
            let n = 1 + ctx.random.next_int_bound(14);
            let mut tp = TemplatePiece::new(&format!("nether_fossils/fossil_{n}"), pos, rot);
            tp.special = Special::NetherFossil;
            b.add(tp.into_piece("nefos"));
        }),
    })
}
