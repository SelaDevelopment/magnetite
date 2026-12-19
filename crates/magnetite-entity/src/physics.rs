use crate::edge::Edges;
use crate::math::{Aabb, Axis, Vec3, mth};
use magnetite_data::blocks::{self, Fluid};
use std::ops::Range;
use std::sync::OnceLock;

/// Read access to block states for collision.
pub trait BlockView {
    /// Block state at a position. Unloaded positions should read as a solid block.
    fn block(&self, x: i32, y: i32, z: i32) -> u32;
    /// Adds the boxes of other entities that stop a move.
    fn solids(&self, _area: &Aabb, _who: &Shaper, _out: &mut Vec<Aabb>) {}
    /// The sides of the world border.
    fn border(&self) -> Option<Edges> {
        None
    }
}

const EPS: f64 = 1.0e-7;

/// One collision box with the block it came from.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Collider {
    pub aabb: Aabb,
    pub block: [i32; 3],
}

/// What a colliding entity changes about block shapes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shaper {
    /// An entity stands behind the shapes.
    pub entity: bool,
    /// Entity type id.
    pub kind: u32,
    /// Bottom of the entity.
    pub bottom: f64,
    /// Sneaking.
    pub descending: bool,
    /// Placement checks pass through scaffolding and powder snow.
    pub placement: bool,
    /// Distance fallen so far.
    pub fall_distance: f64,
    /// Leather boots on the feet.
    pub boots: bool,
    /// Falling blocks always land on powder snow.
    pub falling_block: bool,
    /// Lava sources hold it up.
    pub lava_walker: bool,
    /// Network id.
    pub id: i32,
    /// The entity it rides.
    pub vehicle: Option<i32>,
    /// Boats and minecarts stop at all they can push.
    pub vessel: bool,
}

impl Shaper {
    /// The empty context of collisions without an entity.
    pub const NONE: Shaper = Shaper {
        entity: false,
        kind: u32::MAX,
        bottom: f64::MIN,
        descending: false,
        placement: false,
        fall_distance: 0.0,
        boots: false,
        falling_block: false,
        lava_walker: false,
        id: -1,
        vehicle: None,
        vessel: false,
    };

    // True when the feet are above a shape top in a block.
    fn above(&self, y: i32, top: f64) -> bool {
        self.bottom > f64::from(y) + top - 9.999999747378752e-6
    }

    /// True when powder snow holds the entity up.
    pub fn snow_walker(&self) -> bool {
        self.boots || crate::ext::in_entity_tag(self.kind, "minecraft:powder_snow_walkable_mobs")
    }
}

// State ranges of the blocks whose collision depends on the entity.
struct Special {
    snow: Range<u32>,
    scaffolding: Range<u32>,
    lava_source: u32,
}

fn special() -> &'static Special {
    static S: OnceLock<Special> = OnceLock::new();
    S.get_or_init(|| {
        let range = |name: &str| {
            blocks::by_name(name).map_or(0..0, |b| b.first_state..b.first_state + b.state_count)
        };
        Special {
            snow: range("minecraft:powder_snow"),
            scaffolding: range("minecraft:scaffolding"),
            lava_source: blocks::by_name("minecraft:lava")
                .and_then(|b| b.state_with(&[("level", "0")]))
                .unwrap_or(u32::MAX),
        }
    })
}

const FULL: [f64; 6] = [0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
const SNOW_FALLING: [f64; 6] = [0.0, 0.0, 0.0, 1.0, 0.8999999761581421, 1.0];
const SCAFFOLD_BOTTOM: [f64; 6] = [0.0, 0.0, 0.0, 1.0, 0.125, 1.0];
const LAVA_STAND: [f64; 6] = [0.0, 0.0, 0.0, 1.0, 0.5, 1.0];

/// Collision boxes of a state for an entity.
pub fn shaped_boxes(
    view: &impl BlockView,
    state: u32,
    pos: [i32; 3],
    s: &Shaper,
) -> &'static [[f64; 6]] {
    if !s.entity {
        return blocks::collision_boxes(state);
    }
    let sp = special();
    if sp.snow.contains(&state) {
        // Powder snow.
        if s.placement {
            return &[];
        }
        if s.fall_distance > 2.5 {
            return std::slice::from_ref(&SNOW_FALLING);
        }
        let walks = || s.snow_walker() && s.above(pos[1], 1.0) && !s.descending;
        return if s.falling_block || walks() {
            std::slice::from_ref(&FULL)
        } else {
            &[]
        };
    }
    if sp.scaffolding.contains(&state) {
        // Scaffolding holds what stands on top and its bottom rim.
        if s.placement {
            return &[];
        }
        if s.above(pos[1], 1.0) && !s.descending {
            return blocks::collision_boxes(state);
        }
        let hangs = crate::ext::prop(state, "distance") != Some("0")
            && crate::ext::prop(state, "bottom") == Some("true");
        return if hangs && s.above(pos[1], 0.0) {
            std::slice::from_ref(&SCAFFOLD_BOTTOM)
        } else {
            &[]
        };
    }
    if state == sp.lava_source && s.lava_walker && s.above(pos[1], 0.5) {
        // A lava source holds a strider when no lava sits above.
        let above = view.block(pos[0], pos[1] + 1, pos[2]);
        if blocks::fluid(above) != Fluid::Lava {
            return std::slice::from_ref(&LAVA_STAND);
        }
    }
    blocks::collision_boxes(state)
}

// True when an entity may change the shape of a state.
fn may_change(state: u32) -> bool {
    let sp = special();
    sp.snow.contains(&state) || sp.scaffolding.contains(&state) || state == sp.lava_source
}

/// Collision boxes of the block in a cell for an entity.
pub(crate) fn cell_boxes(
    view: &impl BlockView,
    cell: [i32; 3],
    s: &Shaper,
) -> impl Iterator<Item = Aabb> + Clone {
    let [x, y, z] = cell;
    let state = view.block(x, y, z);
    let shape = shaped_boxes(view, state, cell, s);
    let mut base = Vec3::from_array(cell.map(f64::from));
    if !shape.is_empty() && shape != [FULL] {
        base = base + crate::shift::collision_shift(state, x, z);
    }
    shape.iter().map(move |b| {
        Aabb::new(
            base + Vec3::new(b[0], b[1], b[2]),
            base + Vec3::new(b[3], b[4], b[5]),
        )
    })
}

// True when two boxes share more than a sliver.
fn overlaps(a: &Aabb, b: &Aabb) -> bool {
    [Axis::X, Axis::Y, Axis::Z]
        .into_iter()
        .all(|i| a.max(i).min(b.max(i)) - a.min(i).max(b.min(i)) > EPS)
}

/// Collision boxes of blocks that overlap an area for an entity.
pub(crate) fn colliders_for(view: &impl BlockView, area: &Aabb, s: &Shaper) -> Vec<Collider> {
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
                let shape = if s.entity && may_change(state) {
                    shaped_boxes(view, state, [x, y, z], s)
                } else {
                    blocks::collision_boxes(state)
                };
                let mut base = Vec3::new(x as f64, y as f64, z as f64);
                let full = shape == [FULL];
                if !shape.is_empty() && !full {
                    base = base + crate::shift::collision_shift(state, x, z);
                }
                for b in shape {
                    let aabb = Aabb::new(
                        base + Vec3::new(b[0], b[1], b[2]),
                        base + Vec3::new(b[3], b[4], b[5]),
                    );
                    if aabb.intersects(area) && (full || overlaps(&aabb, area)) {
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
    collect_boxes_for(view, area, &Shaper::NONE)
}

/// Collision boxes of blocks that overlap an area.
pub fn collect_boxes_for(view: &impl BlockView, area: &Aabb, s: &Shaper) -> Vec<Aabb> {
    colliders_for(view, area, s)
        .into_iter()
        .map(|c| c.aabb)
        .collect()
}

// Distance an axis move can travel before hitting one box.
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

/// Resolves a movement against boxes one axis at a time.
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

/// Movement of a box after collision with blocks.
pub fn move_box(
    view: &impl BlockView,
    aabb: Aabb,
    movement: Vec3,
    on_ground: bool,
    max_up_step: f32,
) -> Vec3 {
    move_box_for(view, aabb, movement, on_ground, max_up_step, &Shaper::NONE)
}

/// Movement of a box after collision with blocks shaped for the moving entity.
pub fn move_box_for(
    view: &impl BlockView,
    aabb: Aabb,
    movement: Vec3,
    on_ground: bool,
    max_up_step: f32,
    s: &Shaper,
) -> Vec3 {
    let mut others = Vec::new();
    let reach = Vec3::new(0.0, f64::from(max_up_step), 0.0);
    let around = aabb.expand_towards(movement).expand_towards(reach);
    view.solids(&around, s, &mut others);
    if s.entity
        && let Some(edges) = view.border()
    {
        let (x, z) = (
            (aabb.min.x + aabb.max.x) / 2.0,
            (aabb.min.z + aabb.max.z) / 2.0,
        );
        edges.walls(x, z, &aabb.expand_towards(movement), &mut others);
    }
    let step = if movement.length_sqr() == 0.0 {
        movement
    } else {
        let mut boxes = collect_boxes_for(view, &aabb.expand_towards(movement), s);
        boxes.extend_from_slice(&others);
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
        let mut boxes = collect_boxes_for(view, &area, s);
        boxes.append(&mut others);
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

/// Block supporting an entity.
pub(crate) fn supporting_block(
    view: &impl BlockView,
    area: &Aabb,
    pos: Vec3,
    s: &Shaper,
) -> Option<[i32; 3]> {
    let mut best: Option<([i32; 3], f64)> = None;
    let mut seen: Vec<[i32; 3]> = Vec::new();
    for c in colliders_for(view, area, s) {
        if seen.contains(&c.block) {
            continue;
        }
        seen.push(c.block);
        let b = c.block;
        let d =
            Vec3::new(b[0] as f64 + 0.5, b[1] as f64 + 0.5, b[2] as f64 + 0.5).distance_sqr(pos);
        // Ties go to the larger position in y.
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

/// Height above some feet of the fluid a box touches.
pub(crate) fn fluid_height(view: &impl BlockView, b: &Aabb, feet: f64, kind: Fluid) -> Option<f64> {
    let (x0, x1) = (mth::floor(b.min.x), b.max.x.ceil() as i32);
    let (y0, y1) = (mth::floor(b.min.y), b.max.y.ceil() as i32);
    let (z0, z1) = (mth::floor(b.min.z), b.max.z.ceil() as i32);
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
                    max = max.max(h - feet);
                }
            }
        }
    }
    (max > 0.0).then_some(max)
}

/// Fraction along a segment where it enters a box.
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
    clip_blocks_for(view, from, to, &Shaper::NONE)
}

/// Fraction along a segment where it first hits a block shaped for an entity.
pub fn clip_blocks_for(view: &impl BlockView, from: Vec3, to: Vec3, s: &Shaper) -> Option<f64> {
    crate::ray::first_block(view, from, to, s).map(|(hit, _)| hit.at)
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

    /// One of the named item.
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
        pub solids: Vec<Aabb>,
        pub border: Option<Edges>,
    }

    impl BlockView for TestWorld {
        fn solids(&self, area: &Aabb, _: &Shaper, out: &mut Vec<Aabb>) {
            out.extend(self.solids.iter().filter(|b| b.intersects(area)));
        }
        fn border(&self) -> Option<Edges> {
            self.border
        }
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

    fn shaper(bottom: f64) -> Shaper {
        Shaper {
            entity: true,
            kind: magnetite_data::entities::by_name("zombie").unwrap().id,
            bottom,
            ..Shaper::NONE
        }
    }

    // How far a body at a height falls in one move of a block down.
    fn fall(w: &TestWorld, y: f64, s: &Shaper) -> f64 {
        let b = Aabb::of_entity(Vec3::new(0.5, y, 0.5), 0.6, 1.8);
        move_box_for(w, b, Vec3::new(0.0, -1.0, 0.0), false, 0.6, s).y
    }

    #[test]
    fn powder_snow_holds_leather_boots_until_a_long_fall_or_sneaking() {
        let mut w = TestWorld::default();
        w.blocks
            .insert([0, 0, 0], blocks::default_state("powder_snow").unwrap());
        let bare = shaper(1.0);
        assert_eq!(fall(&w, 1.0, &bare), -1.0, "without boots it sinks in");
        let boots = Shaper {
            boots: true,
            ..shaper(1.0)
        };
        assert_eq!(fall(&w, 1.0, &boots), 0.0);
        let sneaking = Shaper {
            descending: true,
            ..boots
        };
        assert_eq!(fall(&w, 1.0, &sneaking), -1.0);
        let falling = Shaper {
            fall_distance: 3.0,
            ..shaper(1.0)
        };
        assert!(
            (fall(&w, 1.0, &falling) + 0.1).abs() < 1e-6,
            "a long fall lands on the lower shape"
        );
        assert!(
            collect_boxes_for(
                &w,
                &Aabb::new(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0)),
                &Shaper::NONE
            )
            .is_empty()
        );
    }

    #[test]
    fn scaffolding_holds_from_above_and_lets_sneakers_through() {
        let mut w = TestWorld::default();
        let scaffold = blocks::by_name("scaffolding")
            .unwrap()
            .state_with(&[("distance", "0"), ("bottom", "false")])
            .unwrap();
        w.blocks.insert([0, 0, 0], scaffold);
        assert_eq!(fall(&w, 1.0, &shaper(1.0)), 0.0);
        let sneaking = Shaper {
            descending: true,
            ..shaper(1.0)
        };
        assert_eq!(fall(&w, 1.0, &sneaking), -1.0);
        assert_eq!(
            fall(&w, 0.5, &shaper(0.5)),
            -0.5,
            "inside it climbs, nothing holds"
        );
    }

    #[test]
    fn a_zombie_in_leather_boots_walks_on_powder_snow() {
        let mut w = TestWorld::default();
        for x in -2..=2 {
            for z in -2..=2 {
                w.blocks
                    .insert([x, 0, z], blocks::default_state("powder_snow").unwrap());
            }
        }
        let feet = |boots: bool| {
            let kind = magnetite_data::entities::by_name("zombie").unwrap();
            let pos = Vec3::new(0.5, 1.0, 0.5);
            let mut e: crate::entity::Entity<()> = crate::entity::spawned(
                crate::mob::new_mob(1, kind, pos, crate::Rng::new(2)).unwrap(),
            );
            if boots {
                e.set_equipment(crate::mob::equip::FEET, item("leather_boots"));
            }
            let mut fx = Vec::new();
            for _ in 0..10 {
                e.tick_mob(&w, &mut fx);
            }
            e.pos.y
        };
        assert!(feet(true) >= 1.0, "boots keep it on top");
        assert!(feet(false) < 1.0, "bare feet sink in");
    }

    #[test]
    fn striders_stand_on_lava_sources_with_open_air_above() {
        let mut w = TestWorld::default();
        let lava = blocks::by_name("lava")
            .unwrap()
            .state_with(&[("level", "0")])
            .unwrap();
        w.blocks.insert([0, 0, 0], lava);
        let strider = Shaper {
            lava_walker: true,
            ..shaper(0.5)
        };
        assert_eq!(fall(&w, 0.5, &strider), 0.0);
        assert_eq!(fall(&w, 0.5, &shaper(0.5)), -0.5);
        w.blocks.insert([0, 1, 0], lava);
        assert_eq!(
            fall(&w, 0.5, &strider),
            -0.5,
            "lava above takes the hold away"
        );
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
        let h = fluid_height(&w, &b, b.min.y, Fluid::Water).unwrap();
        assert!((h - f64::from(8.0f32 / 9.0)).abs() < 1e-6);
        assert!(fluid_height(&w, &b, b.min.y, Fluid::Lava).is_none());
    }
}
