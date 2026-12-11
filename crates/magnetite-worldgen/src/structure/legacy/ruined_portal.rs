// Ruined portals.

use super::template_piece::{Special, TemplatePiece};
use crate::biome::BiomeTable;
use crate::generator::HeightmapKind;
use crate::random::RandomSource;
use crate::structure::column::column;
use crate::structure::defs::PortalSetup;
use crate::structure::geom::{Mirror, Pos, Rotation};
use crate::structure::template::Template;
use crate::structure::{BoundingBox, GenCtx, Stub};

const GIANT: [&str; 3] = [
    "ruined_portal/giant_portal_1",
    "ruined_portal/giant_portal_2",
    "ruined_portal/giant_portal_3",
];

fn sample(r: &mut impl RandomSource, limit: f32) -> bool {
    if limit == 0.0 {
        false
    } else if limit == 1.0 {
        true
    } else {
        r.next_float() < limit
    }
}

fn between(r: &mut impl RandomSource, a: i32, b: i32) -> i32 {
    r.next_int_bound(b - a + 1) + a
}

fn within(r: &mut impl RandomSource, min_preferred: i32, max: i32) -> i32 {
    if min_preferred < max {
        between(r, min_preferred, max)
    } else {
        max
    }
}

#[allow(clippy::too_many_arguments)]
fn find_suitable_y(
    ctx: &mut GenCtx<'_>,
    placement: &str,
    air_pocket: bool,
    surface_y: i32,
    y_span: i32,
    bb: &BoundingBox,
) -> i32 {
    let min_y = ctx.min_y() + 15;
    let r = &mut ctx.random;
    let new_y = match placement {
        "in_nether" => {
            if air_pocket {
                between(r, 32, 100)
            } else if r.next_float() < 0.5 {
                between(r, 27, 29)
            } else {
                between(r, 29, 100)
            }
        }
        "in_mountain" => within(r, 70, surface_y - y_span),
        "underground" => within(r, min_y, surface_y - y_span),
        "partly_buried" => surface_y - y_span + between(r, 2, 8),
        _ => surface_y,
    };
    let g = ctx.sg.generator();
    let columns: Vec<_> = [
        (bb.min_x, bb.min_z),
        (bb.max_x, bb.min_z),
        (bb.min_x, bb.max_z),
        (bb.max_x, bb.max_z),
    ]
    .iter()
    .map(|&(x, z)| column(g, x, z))
    .collect();
    let ocean = placement == "on_ocean_floor";
    let mut y = new_y;
    while y > min_y {
        let mut solid = 0;
        for c in &columns {
            let s = c.block(y);
            let opaque = if ocean {
                s == c.default_block
            } else {
                !magnetite_data::blocks::is_air_state(s)
            };
            if opaque {
                solid += 1;
                if solid == 3 {
                    return y;
                }
            }
        }
        y -= 1;
    }
    y
}

/// Finds the generation point of a ruined portal.
pub fn find<'a>(ctx: &mut GenCtx<'a>, setups: &'a [PortalSetup]) -> Option<Stub<'a>> {
    let r = &mut ctx.random;
    let setup = if setups.len() > 1 {
        let total: f32 = setups.iter().map(|s| s.weight).sum();
        let mut pick = r.next_float();
        let mut chosen = None;
        for s in setups {
            pick -= s.weight / total;
            if pick < 0.0 {
                chosen = Some(s);
                break;
            }
        }
        chosen?
    } else {
        &setups[0]
    };
    let air_pocket = sample(r, setup.air_pocket_probability);
    let name = if r.next_float() < 0.05 {
        GIANT[r.next_int_bound(3) as usize].to_owned()
    } else {
        format!("ruined_portal/portal_{}", 1 + r.next_int_bound(10))
    };
    let template = Template::load(&name)?;
    let rotation = Rotation::random(r);
    let mirror = if r.next_float() < 0.5 {
        Mirror::None
    } else {
        Mirror::FrontBack
    };
    let pivot: Pos = (template.size.0 / 2, 0, template.size.2 / 2);
    let base = (ctx.min_block_x(), 0, ctx.min_block_z());
    let bb = template.bounding_box(base, rotation, pivot, mirror);
    let center = bb.center();
    let kind = if setup.placement == "on_ocean_floor" {
        HeightmapKind::OceanFloorWg
    } else {
        HeightmapKind::WorldSurfaceWg
    };
    let surface_y = ctx.sg.generator().base_height(center.0, center.2, kind) - 1;
    let y = find_suitable_y(
        ctx,
        &setup.placement,
        air_pocket,
        surface_y,
        bb.y_span(),
        &bb,
    );
    let origin = (base.0, y, base.2);
    Some(Stub {
        pos: origin,
        build: Box::new(move |ctx, b| {
            let biome = ctx.biome_at_block(origin.0, origin.1, origin.2);
            let cold = setup.can_be_cold
                && BiomeTable::get().info(biome.id).cold_enough_to_snow(
                    origin.0,
                    origin.1,
                    origin.2,
                    ctx.sea_level(),
                );
            let mut tp = TemplatePiece::new(&name, origin, rotation);
            tp.mirror = mirror;
            tp.pivot = pivot;
            tp.special = Special::Portal {
                placement: setup.placement.clone(),
                cold,
                mossiness: setup.mossiness,
                air_pocket,
                overgrown: setup.overgrown,
                vines: setup.vines,
                blackstone: setup.replace_with_blackstone,
            };
            b.add(tp.into_piece("rupo"));
        }),
    })
}
