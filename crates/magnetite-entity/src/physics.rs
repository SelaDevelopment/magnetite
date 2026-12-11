use crate::math::{Aabb, Axis, Vec3, mth};
use magnetite_data::blocks::{self, Fluid};

/// Read access to block states for collision.
pub trait BlockView {
    /// Block state at a position. Unloaded positions should read as a solid block.
    fn block(&self, x: i32, y: i32, z: i32) -> u32;
}

const EPS: f64 = 1.0e-7;

/// One collision box with the block it came from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Collider {
    pub aabb: Aabb,
    pub block: [i32; 3],
}

/// Collision boxes of blocks that overlap an area, like vanilla BlockCollisions.
pub(crate) fn colliders(view: &impl BlockView, area: &Aabb) -> Vec<Collider> {
    let x0 = mth::floor(area.min.x - EPS) - 1;
    let x1 = mth::floor(area.max.x + EPS) + 1;
    let y0 = mth::floor(area.min.y - EPS) - 1;
    let y1 = mth::floor(area.max.y + EPS) + 1;
    let z0 = mth::floor(area.min.z - EPS) - 1;
    let z1 = mth::floor(area.max.z + EPS) + 1;
    let mut out = Vec::new();
    for x in x0..=x1 {
        for z in z0..=z1 {
            for y in y0..=y1 {
                let edge = (x == x0 || x == x1) as u8
                    + (y == y0 || y == y1) as u8
                    + (z == z0 || z == z1) as u8;
                if edge == 3 {
                    continue;
                }
                let state = view.block(x, y, z);
                if edge == 1 && !blocks::has_large_collision(state) {
                    continue;
                }
                let base = Vec3::new(x as f64, y as f64, z as f64);
                for b in blocks::collision_boxes(state) {
                    let aabb = Aabb::new(
                        base + Vec3::new(b[0], b[1], b[2]),
                        base + Vec3::new(b[3], b[4], b[5]),
                    );
                    if aabb.intersects(area) {
                        out.push(Collider {
                            aabb,
                            block: [x, y, z],
                        });
                    }
                }
            }
        }
    }
    out
}

/// Collision boxes of blocks that overlap an area.
pub fn collect_boxes(view: &impl BlockView, area: &Aabb) -> Vec<Aabb> {
    colliders(view, area).into_iter().map(|c| c.aabb).collect()
}

// Distance an axis move can travel before hitting one box, like VoxelShape collide.
fn collide_box(axis: Axis, s: &Aabb, moving: &Aabb, dist: f64) -> f64 {
    if dist.abs() < EPS {
        return 0.0;
    }
    let (b, c) = axis.others();
    let overlaps = |o: Axis| moving.max(o) - EPS >= s.min(o) && moving.min(o) + EPS < s.max(o);
    if !overlaps(b) || !overlaps(c) {
        return dist;
    }
    if dist > 0.0 {
        let max_a = moving.max(axis);
        if max_a - EPS < s.min(axis) {
            let nd = s.min(axis) - max_a;
            if nd >= -EPS {
                return dist.min(nd);
            }
        }
    } else {
        let min_a = moving.min(axis);
        if min_a + EPS >= s.max(axis) {
            let nd = s.max(axis) - min_a;
            if nd <= EPS {
                return dist.max(nd);
            }
        }
    }
    dist
}

fn collide_axis(axis: Axis, moving: &Aabb, boxes: &[Aabb], mut dist: f64) -> f64 {
    for s in boxes {
        if dist.abs() < EPS {
            return 0.0;
        }
        dist = collide_box(axis, s, moving, dist);
    }
    dist
}

/// Resolves a movement against boxes one axis at a time, Y first.
pub fn collide_with_shapes(movement: Vec3, bbox: Aabb, boxes: &[Aabb]) -> Vec3 {
    if boxes.is_empty() {
        return movement;
    }
    let mut resolved = Vec3::ZERO;
    for axis in Axis::step_order(movement) {
        let m = movement.axis(axis);
        if m != 0.0 {
            let c = collide_axis(axis, &bbox.move_by(resolved), boxes, m);
            resolved = resolved.with_axis(axis, c);
        }
    }
    resolved
}

fn step_heights(bbox: &Aabb, boxes: &[Aabb], max_step: f32, skip: f32) -> Vec<f32> {
    let mut out: Vec<f32> = Vec::new();
    for b in boxes {
        for coord in [b.min.y, b.max.y] {
            let rel = (coord - bbox.min.y) as f32;
            if rel < 0.0 || rel == skip {
                continue;
            }
            if rel > max_step {
                break;
            }
            if !out.contains(&rel) {
                out.push(rel);
            }
        }
    }
    out.sort_by(f32::total_cmp);
    out
}

/// Movement of a box after collision with blocks, with step up, like vanilla Entity collide.
pub fn move_box(
    view: &impl BlockView,
    aabb: Aabb,
    movement: Vec3,
    on_ground: bool,
    max_up_step: f32,
) -> Vec3 {
    let step = if movement.length_sqr() == 0.0 {
        movement
    } else {
        let boxes = collect_boxes(view, &aabb.expand_towards(movement));
        collide_with_shapes(movement, aabb, &boxes)
    };
    let x_col = movement.x != step.x;
    let y_col = movement.y != step.y;
    let z_col = movement.z != step.z;
    let ground_after = y_col && movement.y < 0.0;
    if max_up_step > 0.0 && (ground_after || on_ground) && (x_col || z_col) {
        let grounded = if ground_after {
            aabb.move_by(Vec3::new(0.0, step.y, 0.0))
        } else {
            aabb
        };
        let mut area =
            grounded.expand_towards(Vec3::new(movement.x, max_up_step as f64, movement.z));
        if !ground_after {
            area = area.expand_towards(Vec3::new(0.0, -9.999999747378752e-6, 0.0));
        }
        let boxes = collect_boxes(view, &area);
        for h in step_heights(&grounded, &boxes, max_up_step, step.y as f32) {
            let up = collide_with_shapes(
                Vec3::new(movement.x, h as f64, movement.z),
                grounded,
                &boxes,
            );
            if up.horizontal_distance_sqr() > step.horizontal_distance_sqr() {
                let to_ground = aabb.min.y - grounded.min.y;
                return up - Vec3::new(0.0, to_ground, 0.0);
            }
        }
    }
    step
}

/// Block supporting an entity, the one closest to its position, like vanilla.
pub(crate) fn supporting_block(view: &impl BlockView, area: &Aabb, pos: Vec3) -> Option<[i32; 3]> {
    let mut best: Option<([i32; 3], f64)> = None;
    let mut seen: Vec<[i32; 3]> = Vec::new();
    for c in colliders(view, area) {
        if seen.contains(&c.block) {
            continue;
        }
        seen.push(c.block);
        let b = c.block;
        let d =
            Vec3::new(b[0] as f64 + 0.5, b[1] as f64 + 0.5, b[2] as f64 + 0.5).distance_sqr(pos);
        // Ties go to the larger position in y, z, x order.
        let better = match best {
            None => true,
            Some((bb, bd)) => d < bd || (d == bd && (bb[1], bb[2], bb[0]) < (b[1], b[2], b[0])),
        };
        if better {
            best = Some((b, d));
        }
    }
    best.map(|(b, _)| b)
}

/// Height of fluid above the bottom of a box, or None when not touching it.
pub(crate) fn fluid_height(view: &impl BlockView, aabb: &Aabb, kind: Fluid) -> Option<f64> {
    let b = aabb.deflate(0.001);
    let (x0, x1) = (mth::floor(b.min.x), b.max.x.ceil() as i32);
    let (y0, y1) = (mth::floor(b.min.y), b.max.y.ceil() as i32);
    let (z0, z1) = (mth::floor(b.min.z), b.max.z.ceil() as i32);
    let mut touching = false;
    let mut max = 0.0f64;
    for x in x0..x1 {
        for y in y0..y1 {
            for z in z0..z1 {
                let state = view.block(x, y, z);
                if blocks::fluid(state) != kind {
                    continue;
                }
                let own = if blocks::fluid(view.block(x, y + 1, z)) == kind {
                    1.0
                } else {
                    blocks::fluid_own_height(state)
                };
                let h = y as f64 + own as f64;
                if h >= b.min.y {
                    touching = true;
                    max = max.max(h - b.min.y);
                }
            }
        }
    }
    touching.then_some(max)
}

/// Fraction along a segment where it enters a box, or None when it misses.
pub fn clip_box(from: Vec3, to: Vec3, b: &Aabb) -> Option<f64> {
    let d = to - from;
    let (mut lo_t, mut hi_t) = (0.0f64, 1.0f64);
    for a in [Axis::X, Axis::Y, Axis::Z] {
        let (o, dv) = (from.axis(a), d.axis(a));
        if dv.abs() < 1.0e-12 {
            if o < b.min(a) || o > b.max(a) {
                return None;
            }
            continue;
        }
        let (mut t1, mut t2) = ((b.min(a) - o) / dv, (b.max(a) - o) / dv);
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
        }
        lo_t = lo_t.max(t1);
        hi_t = hi_t.min(t2);
        if lo_t > hi_t {
            return None;
        }
    }
    Some(lo_t)
}

/// Fraction along a segment where it enters a box through a face. None if it starts inside.
pub fn clip_entering(from: Vec3, to: Vec3, b: &Aabb) -> Option<f64> {
    let d = to - from;
    let axes = [Axis::X, Axis::Y, Axis::Z];
    let mut scale = 1.0;
    let mut hit = None;
    for a in axes {
        let dv = d.axis(a);
        let plane = if dv > 1.0e-7 {
            b.min(a)
        } else if dv < -1.0e-7 {
            b.max(a)
        } else {
            continue;
        };
        let s = (plane - from.axis(a)) / dv;
        if !(0.0 < s && s < scale) {
            continue;
        }
        let within = axes.iter().filter(|&&o| o != a).all(|&o| {
            let p = from.axis(o) + s * d.axis(o);
            b.min(o) - 1.0e-7 < p && p < b.max(o) + 1.0e-7
        });
        if within {
            scale = s;
            hit = Some(s);
        }
    }
    hit
}

/// Fraction along a segment where it first hits a block collision box.
pub fn clip_blocks(view: &impl BlockView, from: Vec3, to: Vec3) -> Option<f64> {
    let area = Aabb::new(
        Vec3::new(from.x.min(to.x), from.y.min(to.y), from.z.min(to.z)),
        Vec3::new(from.x.max(to.x), from.y.max(to.y), from.z.max(to.z)),
    )
    .inflate(1.0e-3, 1.0e-3, 1.0e-3);
    collect_boxes(view, &area)
        .iter()
        .filter_map(|b| clip_box(from, to, b))
        .min_by(f64::total_cmp)
}

/// Outcome of one move.
#[derive(Debug, Clone, Copy, Default)]
pub struct MoveResult {
    /// Movement actually applied.
    pub movement: Vec3,
    /// Hit something on X.
    pub x_collision: bool,
    /// Hit something on Z.
    pub z_collision: bool,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::collections::HashMap;

    /// One of the named item, for tests.
    pub fn item(name: &str) -> magnetite_protocol::types::ItemStack {
        magnetite_protocol::types::ItemStack::new(
            magnetite_data::registries::ITEM.id(name).unwrap() as i32,
            1,
        )
    }

    /// A sparse test world with stone below y zero.
    #[derive(Default)]
    pub struct TestWorld {
        pub blocks: HashMap<[i32; 3], u32>,
        pub floor: i32,
    }

    impl BlockView for TestWorld {
        fn block(&self, x: i32, y: i32, z: i32) -> u32 {
            if let Some(&s) = self.blocks.get(&[x, y, z]) {
                return s;
            }
            if y < self.floor {
                blocks::default_state("stone").unwrap()
            } else {
                0
            }
        }
    }

    impl crate::entity::Level for TestWorld {
        fn tick(&self) -> u64 {
            0
        }
        fn nearest_player(&self, _: Vec3, _: f64) -> Option<crate::entity::NearPlayer> {
            None
        }
        fn player(&self, _: i32) -> Option<crate::entity::NearPlayer> {
            None
        }
    }

    #[test]
    fn lands_on_floor() {
        let w = TestWorld::default();
        let b = Aabb::of_entity(Vec3::new(0.5, 0.25, 0.5), 0.6, 1.8);
        let m = move_box(&w, b, Vec3::new(0.0, -1.0, 0.0), false, 0.6);
        assert_eq!(m.y, -0.25);
    }

    #[test]
    fn steps_up_half_slab_not_full_block() {
        let mut w = TestWorld::default();
        let slab = blocks::by_name("stone_slab")
            .unwrap()
            .state_with(&[("type", "bottom")])
            .unwrap();
        w.blocks.insert([1, 0, 0], slab);
        let b = Aabb::of_entity(Vec3::new(0.5, 0.0, 0.5), 0.6, 1.8);
        let m = move_box(&w, b, Vec3::new(0.5, 0.0, 0.0), true, 0.6);
        assert_eq!(m.y, 0.5);
        assert!((m.x - 0.5).abs() < 1e-9);
        let stone = blocks::default_state("stone").unwrap();
        w.blocks.insert([1, 0, 0], stone);
        let m = move_box(&w, b, Vec3::new(0.5, 0.0, 0.0), true, 0.6);
        assert_eq!(m.y, 0.0);
        assert!((m.x - 0.2).abs() < 1e-6, "stopped at the wall, got {}", m.x);
    }

    #[test]
    fn sliding_along_wall() {
        let mut w = TestWorld::default();
        let stone = blocks::default_state("stone").unwrap();
        for z in -3..3 {
            w.blocks.insert([1, 0, z], stone);
            w.blocks.insert([1, 1, z], stone);
        }
        let b = Aabb::of_entity(Vec3::new(0.5, 0.0, 0.5), 0.6, 1.8);
        let m = move_box(&w, b, Vec3::new(0.5, 0.0, 0.3), true, 0.6);
        assert!((m.x - 0.2).abs() < 1e-6 && (m.z - 0.3).abs() < 1e-9);
    }

    #[test]
    fn rays_hit_boxes_and_blocks() {
        let b = Aabb::new(Vec3::new(1.0, 0.0, -0.5), Vec3::new(2.0, 1.0, 0.5));
        let t = clip_box(Vec3::new(0.0, 0.5, 0.0), Vec3::new(4.0, 0.5, 0.0), &b).unwrap();
        assert!((t - 0.25).abs() < 1e-9);
        assert!(clip_box(Vec3::new(0.0, 2.0, 0.0), Vec3::new(4.0, 2.0, 0.0), &b).is_none());
        let mut w = TestWorld::default();
        w.blocks
            .insert([2, 1, 0], blocks::default_state("stone").unwrap());
        let t = clip_blocks(&w, Vec3::new(0.5, 1.5, 0.5), Vec3::new(4.5, 1.5, 0.5)).unwrap();
        assert!((t - 0.375).abs() < 1e-9);
    }

    #[test]
    fn water_height() {
        let mut w = TestWorld::default();
        let water = blocks::default_state("water").unwrap();
        w.blocks.insert([0, 0, 0], water);
        let b = Aabb::of_entity(Vec3::new(0.5, 0.0, 0.5), 0.6, 1.8);
        let h = fluid_height(&w, &b, Fluid::Water).unwrap();
        assert!((h - (8.0f32 / 9.0) as f64 + 0.001).abs() < 1e-6);
        assert!(fluid_height(&w, &b, Fluid::Lava).is_none());
    }
}
