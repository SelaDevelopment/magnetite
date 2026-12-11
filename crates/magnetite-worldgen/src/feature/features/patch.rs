// Vegetation patches and other small block scattering features.

use super::tree::JSet;
use super::{Feature, Pos, Region};
use crate::feature::behavior;
use crate::feature::block_states::{self, ids};
use crate::feature::manhattan::within_box_manhattan;
use crate::feature::placement::PlacedFeature;
use crate::feature::pos::{DIRS, Dir, between_closed};
use crate::feature::provider::{IntProvider, Pred, StateProvider, block_set, jf, jint, jstr};
use crate::feature::registry::parse_placed;
use crate::random::{RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

struct VegPatch {
    replaceable: Arc<Vec<bool>>,
    ground: StateProvider,
    vegetation: Arc<PlacedFeature>,
    inwards: Dir,
    depth: IntProvider,
    extra_bottom: f32,
    vertical: i32,
    veg_chance: f32,
    radius: IntProvider,
    extra_edge: f32,
    waterlogged: bool,
}

/// Parses a vegetation patch.
pub fn parse_patch(v: &Value, waterlogged: bool) -> Arc<dyn Feature> {
    Arc::new(VegPatch {
        replaceable: block_set(&v["replaceable"]),
        ground: StateProvider::parse(&v["ground_state"]),
        vegetation: parse_placed(&v["vegetation_feature"]),
        inwards: if jstr(v, "surface") == "ceiling" {
            Dir::Up
        } else {
            Dir::Down
        },
        depth: IntProvider::parse(&v["depth"]),
        extra_bottom: jf(v, "extra_bottom_block_chance", 0.0) as f32,
        vertical: jint(v, "vertical_range", 1),
        veg_chance: jf(v, "vegetation_chance", 0.0) as f32,
        radius: IntProvider::parse(&v["xz_radius"]),
        extra_edge: jf(v, "extra_edge_column_chance", 0.0) as f32,
        waterlogged,
    })
}

impl VegPatch {
    fn place_ground(&self, r: &mut Region, rng: &mut Rng, mut below: Pos, depth: i32) -> bool {
        for i in 0..depth {
            let to_place = self.ground.state(r, rng, below);
            let below_state = r.get(below);
            if block_states::info(to_place).name != block_states::info(below_state).name {
                if !self.replaceable[below_state as usize] {
                    return i != 0;
                }
                r.set(below, to_place);
                below = below.rel(self.inwards);
            }
        }
        true
    }

    fn ground_patch(&self, r: &mut Region, rng: &mut Rng, o: Pos, xr: i32, zr: i32) -> JSet {
        let outwards = self.inwards.opposite();
        let mut surface = JSet::new();
        for dx in -xr..=xr {
            let x_edge = dx == -xr || dx == xr;
            for dz in -zr..=zr {
                let z_edge = dz == -zr || dz == zr;
                let edge = x_edge || z_edge;
                let corner = x_edge && z_edge;
                let edge_not_corner = edge && !corner;
                if !corner
                    && (!edge_not_corner
                        || (self.extra_edge != 0.0 && !(rng.next_float() > self.extra_edge)))
                {
                    let mut pos = o.off(dx, 0, dz);
                    let mut offset = 0;
                    while r.is_air(pos) && offset < self.vertical {
                        pos = pos.rel(self.inwards);
                        offset += 1;
                    }
                    let mut k = 0;
                    while !r.is_air(pos) && k < self.vertical {
                        pos = pos.rel(outwards);
                        k += 1;
                    }
                    let below = pos.rel(self.inwards);
                    if r.is_air(pos) && behavior::is_face_sturdy(r, below, self.inwards.opposite())
                    {
                        let extra =
                            if self.extra_bottom > 0.0 && rng.next_float() < self.extra_bottom {
                                1
                            } else {
                                0
                            };
                        let depth = self.depth.sample(rng) + extra;
                        if self.place_ground(r, rng, below, depth) {
                            surface.insert(below);
                        }
                    }
                }
            }
        }
        surface
    }

    fn exposed_dir(r: &Region, pos: Pos, d: Dir) -> bool {
        let t = pos.rel(d);
        !behavior::is_face_sturdy(r, t, d.opposite())
    }

    fn place_vegetation(&self, r: &mut Region, rng: &mut Rng, surface_pos: Pos) -> bool {
        let up = self.inwards.opposite();
        if self.waterlogged {
            let placement = surface_pos;
            if self
                .vegetation
                .place(r, rng, placement.below().rel(up), false)
            {
                let placed = r.get(placement);
                if block_states::has_prop(placed, "waterlogged")
                    && !block_states::bool_prop(placed, "waterlogged")
                {
                    r.set(
                        placement,
                        block_states::with_bool(placed, "waterlogged", true),
                    );
                }
                return true;
            }
            return false;
        }
        self.vegetation.place(r, rng, surface_pos.rel(up), false)
    }
}

impl Feature for VegPatch {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let xr = self.radius.sample(rng) + 1;
        let zr = self.radius.sample(rng) + 1;
        let mut surface = self.ground_patch(r, rng, o, xr, zr);
        if self.waterlogged {
            let mut water = JSet::new();
            for sp in surface.to_vec() {
                let exposed = [Dir::North, Dir::East, Dir::South, Dir::West, Dir::Down]
                    .iter()
                    .any(|d| Self::exposed_dir(r, sp, *d));
                if !exposed {
                    water.insert(sp);
                }
            }
            for sp in water.to_vec() {
                r.set(sp, ids().water.def);
            }
            surface = water;
        }
        for sp in surface.to_vec() {
            if self.veg_chance > 0.0 && rng.next_float() < self.veg_chance {
                self.place_vegetation(r, rng, sp);
            }
        }
        !surface.is_empty()
    }
}

struct NeighborSpread {
    block: StateProvider,
    accepted: Arc<Vec<bool>>,
    can_replace: Pred,
    attempts: IntProvider,
    xz: IntProvider,
    y: IntProvider,
}

/// Parses random neighbor spread.
pub fn parse_spread(v: &Value) -> Arc<dyn Feature> {
    Arc::new(NeighborSpread {
        block: StateProvider::parse(&v["block"]),
        accepted: block_set(&v["accepted_neighbors"]),
        can_replace: Pred::parse(&v["can_replace"]),
        attempts: IntProvider::parse(&v["attempts"]),
        xz: IntProvider::parse(&v["xz_offset"]),
        y: IntProvider::parse(&v["y_offset"]),
    })
}

impl Feature for NeighborSpread {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let s = self.block.state(r, rng, o);
        r.set(o, s);
        let attempts = self.attempts.sample(rng);
        for _ in 0..attempts {
            let dx = self.xz.sample(rng);
            let dy = self.y.sample(rng);
            let dz = self.xz.sample(rng);
            let pp = o.off(dx, dy, dz);
            if self.can_replace.test(r, pp) {
                let mut n = 0;
                for d in DIRS {
                    if self.accepted[r.get(pp.rel(d)) as usize] {
                        n += 1;
                    }
                    if n > 1 {
                        break;
                    }
                }
                if n == 1 {
                    let s = self.block.state(r, rng, pp);
                    r.set(pp, s);
                }
            }
        }
        true
    }
}

struct Overlay {
    features: Vec<Arc<PlacedFeature>>,
}

/// Parses the overlay feature.
pub fn parse_overlay(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Overlay {
        features: v["features"]
            .as_array()
            .map(|a| a.iter().map(parse_placed).collect())
            .unwrap_or_default(),
    })
}

impl Feature for Overlay {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let mut any = false;
        for f in &self.features {
            any |= f.place(r, rng, o, false);
        }
        any
    }
}

struct ReplaceBlobs {
    target: block_states::StateRange,
    replace: u32,
    radius: IntProvider,
}

/// Parses netherrack replace blobs.
pub fn parse_replace_blobs(v: &Value) -> Arc<dyn Feature> {
    let target = &v["target"];
    let name = target
        .as_str()
        .or_else(|| target["Name"].as_str())
        .or_else(|| target["id"].as_str())
        .unwrap_or("minecraft:netherrack");
    Arc::new(ReplaceBlobs {
        target: block_states::block(name),
        replace: block_states::state_from_json(&v["state"]),
        radius: IntProvider::parse(&v["radius"]),
    })
}

impl Feature for ReplaceBlobs {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let mut cursor = Pos {
            x: o.x,
            y: o.y.clamp(r.min_y + 1, r.min_y + r.height - 1),
            z: o.z,
        };
        let center = loop {
            if cursor.y <= r.min_y + 1 {
                return false;
            }
            if self.target.is(r.get(cursor)) {
                break cursor;
            }
            cursor = cursor.below();
        };
        let rx = self.radius.sample(rng);
        let ry = self.radius.sample(rng);
        let rz = self.radius.sample(rng);
        let max_r = rx.max(ry.max(rz));
        let mut any = false;
        for pos in within_box_manhattan(center, rx, ry, rz) {
            if pos.manhattan(center) > max_r {
                break;
            }
            if self.target.is(r.get(pos)) {
                r.set(pos, self.replace);
                any = true;
            }
        }
        any
    }
}

struct Pillar {
    block: StateProvider,
    can_replace: Pred,
    dir: Dir,
    chance: f32,
    cap: Option<Arc<PlacedFeature>>,
}

/// Parses the single block pillar.
pub fn parse_pillar(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Pillar {
        block: StateProvider::parse(&v["block"]),
        can_replace: Pred::parse(&v["can_replace"]),
        dir: Dir::parse(jstr(v, "direction")).unwrap_or(Dir::Up),
        chance: jf(v, "chance_to_continue", 1.0) as f32,
        cap: v.get("cap_feature").map(parse_placed),
    })
}

impl Feature for Pillar {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let mut pos = o;
        while self.can_replace.test(r, pos) && rng.next_float() < self.chance && r.in_height(pos.y)
        {
            let s = self.block.state(r, rng, pos);
            r.set(pos, s);
            pos = pos.rel(self.dir);
        }
        pos = pos.rel(self.dir.opposite());
        if let Some(c) = &self.cap {
            c.place(r, rng, pos, false);
        }
        true
    }
}

struct Patchy {
    block: StateProvider,
    through: Pred,
    size: IntProvider,
    max_h: i32,
}

/// Parses the projected random patchy square.
pub fn parse_patchy(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Patchy {
        block: StateProvider::parse(&v["block"]),
        through: Pred::parse(&v["project_through"]),
        size: IntProvider::parse(&v["size"]),
        max_h: jint(v, "max_projection_height", 0),
    })
}

impl Feature for Patchy {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let size = self.size.sample(rng);
        let bound = size * size + 1;
        for dx in -size..=size {
            for dz in -size..=size {
                let prob = dx.abs() * dz.abs();
                if rng.next_int_bound(bound) < bound - prob {
                    let mut base = o.off(dx, 0, dz);
                    let mut drop = self.max_h;
                    while self.through.test(r, base.below()) {
                        base = base.below();
                        drop -= 1;
                        if drop <= 0 {
                            break;
                        }
                    }
                    if let Some(s) = self.block.optional(r, rng, base) {
                        r.set(base, s);
                    }
                }
            }
        }
        true
    }
}

struct Stepped {
    block: StateProvider,
    continue_through: Pred,
    can_replace: Pred,
    cannot_on: Arc<Vec<bool>>,
    cluster_reach: IntProvider,
    count: IntProvider,
    column_reach: IntProvider,
    height: IntProvider,
}

/// Parses stepped column cluster.
pub fn parse_stepped(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Stepped {
        block: StateProvider::parse(&v["block"]),
        continue_through: Pred::parse(&v["continue_through"]),
        can_replace: Pred::parse(&v["can_replace"]),
        cannot_on: block_set(&v["cannot_place_on"]),
        cluster_reach: IntProvider::parse(&v["cluster_reach"]),
        count: IntProvider::parse(&v["column_count"]),
        column_reach: IntProvider::parse(&v["column_reach"]),
        height: IntProvider::parse(&v["height"]),
    })
}

impl Stepped {
    fn can_place_at(&self, r: &Region, c: Pos) -> bool {
        if !self.can_replace.test(r, c) {
            return false;
        }
        let below = r.get(c.below());
        !block_states::is_air(below) && !self.cannot_on[below as usize]
    }

    fn find_surface(&self, r: &Region, mut cursor: Pos, mut limit: i32) -> Option<Pos> {
        while cursor.y > r.min_y + 1 && limit > 0 {
            limit -= 1;
            if self.can_place_at(r, cursor) {
                return Some(cursor);
            }
            cursor = cursor.below();
        }
        None
    }

    fn find_air(&self, r: &Region, mut cursor: Pos, mut limit: i32) -> Option<Pos> {
        while cursor.y <= r.min_y + r.height - 1 && limit > 0 {
            limit -= 1;
            let s = r.get(cursor);
            if self.cannot_on[s as usize] {
                return None;
            }
            if block_states::is_air(s) {
                return Some(cursor);
            }
            cursor = cursor.above();
        }
        None
    }

    fn place_column(
        &self,
        r: &mut Region,
        rng: &mut Rng,
        origin: Pos,
        column_height: i32,
        reach: i32,
    ) -> bool {
        let mut any = false;
        for pos in between_closed(origin.off(-reach, 0, -reach), origin.off(reach, 0, reach)) {
            let step_limit = pos.manhattan(origin);
            let column_pos = if self.can_replace.test(r, pos) {
                self.find_surface(r, pos, step_limit)
            } else {
                self.find_air(r, pos, step_limit)
            };
            if let Some(cp) = column_pos {
                let mut blocks_y = column_height - step_limit / 2;
                let mut cursor = cp;
                while blocks_y >= 0 {
                    if self.can_replace.test(r, cursor) {
                        let s = self.block.state(r, rng, cursor);
                        r.set(cursor, s);
                        cursor = cursor.above();
                        any = true;
                    } else {
                        if !self.continue_through.test(r, cursor) {
                            break;
                        }
                        cursor = cursor.above();
                    }
                    blocks_y -= 1;
                }
            }
        }
        any
    }
}

impl Feature for Stepped {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if !self.can_place_at(r, o) {
            return false;
        }
        let column_height = self.height.sample(rng);
        let cluster_reach = column_height.min(self.cluster_reach.sample(rng));
        let count = self.count.sample(rng);
        let mut placed = false;
        let w = 2 * cluster_reach + 1;
        for _ in 0..count {
            let x = o.x - cluster_reach + rng.next_int_bound(w);
            let y = o.y + rng.next_int_bound(1);
            let z = o.z - cluster_reach + rng.next_int_bound(w);
            let pos = Pos { x, y, z };
            let blocks_y = column_height - pos.manhattan(o);
            if blocks_y >= 0 {
                let reach = self.column_reach.sample(rng);
                placed |= self.place_column(r, rng, pos, blocks_y, reach);
            }
        }
        placed
    }
}

struct Delta {
    contents: u32,
    rim: u32,
    size: IntProvider,
    rim_size: IntProvider,
}

/// Parses the delta feature.
pub fn parse_delta(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Delta {
        contents: block_states::state_from_json(&v["contents"]),
        rim: block_states::state_from_json(&v["rim"]),
        size: IntProvider::parse(&v["size"]),
        rim_size: IntProvider::parse(&v["rim_size"]),
    })
}

impl Delta {
    fn clear(&self, r: &Region, pos: Pos) -> bool {
        let s = r.get(pos);
        if block_states::info(s).name == block_states::info(self.contents).name {
            return false;
        }
        if matches!(
            block_states::name(s),
            "minecraft:bedrock"
                | "minecraft:nether_bricks"
                | "minecraft:nether_brick_fence"
                | "minecraft:nether_brick_stairs"
                | "minecraft:nether_wart"
                | "minecraft:chest"
                | "minecraft:spawner"
        ) {
            return false;
        }
        for d in DIRS {
            let air = block_states::is_air(r.get(pos.rel(d)));
            if (air && d != Dir::Up) || (!air && d == Dir::Up) {
                return false;
            }
        }
        true
    }
}

impl Feature for Delta {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let mut any = false;
        let spawn_rim = rng.next_double() < 0.9;
        let rim_x = if spawn_rim {
            self.rim_size.sample(rng)
        } else {
            0
        };
        let rim_z = if spawn_rim {
            self.rim_size.sample(rng)
        } else {
            0
        };
        let has_rim = spawn_rim && rim_x != 0 && rim_z != 0;
        let rx = self.size.sample(rng);
        let rz = self.size.sample(rng);
        let limit = rx.max(rz);
        for pos in within_box_manhattan(o, rx, 0, rz) {
            if pos.manhattan(o) > limit {
                break;
            }
            if self.clear(r, pos) {
                if has_rim {
                    any = true;
                    r.set(pos, self.rim);
                }
                let off = pos.off(rim_x, 0, rim_z);
                if self.clear(r, off) {
                    any = true;
                    r.set(off, self.contents);
                }
            }
        }
        any
    }
}
