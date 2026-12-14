// Ruined portal placement and the netherrack spread around it.

use super::geom::{BoundingBox, Direction, Pos};
use super::legacy::template_piece::{Special, TemplatePiece};
use super::level::Level;
use super::place::{Settings, block_tag, place_template, portal_processors};
use super::states;
use super::template::Template;
use crate::generator::HeightmapKind;
use crate::random::{RandomSource, WorldgenRandom};

const NETHERRACK_CHANCE: [f32; 14] = [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.9, 0.9, 0.8, 0.7, 0.6, 0.4, 0.2,
];

struct Portal<'a> {
    placement: &'a str,
    cold: bool,
    overgrown: bool,
    bbox: BoundingBox,
}

impl Portal<'_> {
    fn can_replace(&self, s: u32) -> bool {
        !states::is_block(s, "air")
            && !states::is_block(s, "obsidian")
            && !block_tag("features_cannot_replace").contains(states::block_name(s))
            && (self.placement == "in_nether" || !states::is_block(s, "lava"))
    }

    fn place_netherrack(&self, level: &mut Level<'_, '_>, r: &mut WorldgenRandom, p: Pos) {
        if self.can_replace(level.get(p.0, p.1, p.2)) {
            let name = if !self.cold && r.next_float() < 0.07 {
                "minecraft:magma_block"
            } else {
                "minecraft:netherrack"
            };
            level.set(p.0, p.1, p.2, states::state(name));
        }
    }

    fn leaves_above(&self, level: &mut Level<'_, '_>, r: &mut WorldgenRandom, p: Pos) {
        if r.next_float() < 0.5
            && states::is_block(level.get(p.0, p.1, p.2), "netherrack")
            && states::is_air(level.get(p.0, p.1 + 1, p.2))
        {
            let s = states::state_with("minecraft:jungle_leaves", &[("persistent", "true")]);
            level.set(p.0, p.1 + 1, p.2, s);
        }
    }

    fn drip(&self, level: &mut Level<'_, '_>, r: &mut WorldgenRandom, mut p: Pos) {
        self.place_netherrack(level, r, p);
        let mut cap = 8;
        while cap > 0 && r.next_float() < 0.5 {
            p.1 -= 1;
            cap -= 1;
            self.place_netherrack(level, r, p);
        }
    }

    fn surface_y(&self, level: &Level<'_, '_>, x: i32, z: i32) -> i32 {
        let kind = if self.placement == "on_ocean_floor" {
            HeightmapKind::OceanFloorWg
        } else {
            HeightmapKind::WorldSurfaceWg
        };
        level.height(kind, x, z) - 1
    }

    fn spread(&self, level: &mut Level<'_, '_>, r: &mut WorldgenRandom) {
        let follow = self.placement == "on_land_surface" || self.placement == "on_ocean_floor";
        let c = self.bbox.center();
        let max = NETHERRACK_CHANCE.len() as i32;
        let avg = (self.bbox.x_span() + self.bbox.z_span()) / 2;
        let adj = r.next_int_bound(1.max(8 - avg / 2));
        for x in c.0 - max..=c.0 + max {
            for z in c.2 - max..=c.2 + max {
                let d = ((x - c.0).abs() + (z - c.2).abs() + adj).max(0);
                if d < max && r.next_double() < f64::from(NETHERRACK_CHANCE[d as usize]) {
                    let sy = self.surface_y(level, x, z);
                    let y = if follow { sy } else { self.bbox.min_y.min(sy) };
                    if (y - self.bbox.min_y).abs() <= 3 && self.can_replace(level.get(x, y, z)) {
                        self.place_netherrack(level, r, (x, y, z));
                        if self.overgrown {
                            self.leaves_above(level, r, (x, y, z));
                        }
                        self.drip(level, r, (x, y - 1, z));
                    }
                }
            }
        }
    }

    fn vines(&self, level: &mut Level<'_, '_>, r: &mut WorldgenRandom, p: Pos) {
        let s = level.get(p.0, p.1, p.2);
        if states::is_air(s) || states::is_block(s, "vine") {
            return;
        }
        let d = Direction::HORIZONTAL[r.next_int_bound(4) as usize];
        let n = (p.0 + d.step_x(), p.1, p.2 + d.step_z());
        if states::is_air(level.get(n.0, n.1, n.2)) && face_full(s, d) {
            let v = states::state_with("minecraft:vine", &[(d.opposite().name(), "true")]);
            level.set(n.0, n.1, n.2, v);
        }
    }
}

// True when the collision shape of a state fills one face completely.
fn face_full(state: u32, d: Direction) -> bool {
    use Direction as D;
    let boxes = magnetite_data::blocks::collision_boxes(state);
    for i in 0..16 {
        for j in 0..16 {
            let (u, v) = ((f64::from(i) + 0.5) / 16.0, (f64::from(j) + 0.5) / 16.0);
            let hit = boxes.iter().any(|b| {
                let (lo, hi, a, c) = match d {
                    D::Up | D::Down => (b[1], b[4], (b[0], b[3]), (b[2], b[5])),
                    D::North | D::South => (b[2], b[5], (b[0], b[3]), (b[1], b[4])),
                    _ => (b[0], b[3], (b[2], b[5]), (b[1], b[4])),
                };
                let up = matches!(d, D::Up | D::South | D::East);
                let touches = if up { hi >= 1.0 } else { lo <= 0.0 };
                touches && u >= a.0 && u <= a.1 && v >= c.0 && v <= c.1
            });
            if !hit {
                return false;
            }
        }
    }
    true
}

/// Places a ruined portal when its center lies in the chunk box.
pub fn place_portal(
    level: &mut Level<'_, '_>,
    random: &mut WorldgenRandom,
    tp: &TemplatePiece,
    template: &Template,
    reference: Pos,
    chunk_box: &BoundingBox,
) {
    let Special::Portal {
        placement,
        cold,
        mossiness,
        air_pocket,
        overgrown,
        vines,
        blackstone,
    } = &tp.special
    else {
        return;
    };
    let bbox = template.bounding_box(tp.pos, tp.rotation, tp.pivot, tp.mirror);
    let c = bbox.center();
    if !chunk_box.is_inside(c.0, c.1, c.2) {
        return;
    }
    let mut cb = *chunk_box;
    cb.encapsulate(&bbox);
    let settings = Settings {
        rotation: tp.rotation,
        mirror: tp.mirror,
        pivot: tp.pivot,
        processors: portal_processors(
            *air_pocket,
            *cold,
            placement == "on_ocean_floor",
            *mossiness,
            *blackstone,
        ),
        waterlogging: true,
        known_shape: false,
        ignore_entities: false,
        finalize_entities: false,
    };
    place_template(level, random, template, tp.pos, reference, &settings, &cb);
    let p = Portal {
        placement,
        cold: *cold,
        overgrown: *overgrown,
        bbox,
    };
    p.spread(level, random);
    for x in bbox.min_x + 1..bbox.max_x {
        for z in bbox.min_z + 1..bbox.max_z {
            if states::is_block(level.get(x, bbox.min_y, z), "netherrack") {
                p.drip(level, random, (x, bbox.min_y - 1, z));
            }
        }
    }
    if *vines || *overgrown {
        for z in bbox.min_z..=bbox.max_z {
            for y in bbox.min_y..=bbox.max_y {
                for x in bbox.min_x..=bbox.max_x {
                    if *vines {
                        p.vines(level, random, (x, y, z));
                    }
                    if *overgrown {
                        p.leaves_above(level, random, (x, y, z));
                    }
                }
            }
        }
    }
}
