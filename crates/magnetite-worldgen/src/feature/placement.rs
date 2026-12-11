// Placement modifiers and placed features.

use super::block_states;
use super::pos::{Dir, Pos, p};
use super::provider::{HeightProvider, IntProvider, Pred, jbool, jf, jint, jstr};
use super::region::{Hm, Region};
use super::registry::{self, Feature};
use crate::random::{RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

/// A placement modifier.
#[derive(Debug, Clone)]
pub enum Modifier {
    /// Block predicate filter.
    Filter(Pred),
    /// One in n chance.
    Rarity(i32),
    /// Chance as a float.
    RandomChance(f32),
    /// Heightmap relative threshold.
    SurfaceRelative(Hm, i32, i32),
    /// Surface water depth filter.
    WaterDepth(i32),
    /// Biome filter.
    Biome,
    /// Repeat count.
    Count(IntProvider),
    NoiseBasedCount(i32, f64, f64),
    NoiseThresholdCount(f64, i32, i32),
    CountOnEveryLayer(IntProvider),
    /// Cuboid of positions.
    Cuboid(IntProvider, IntProvider, bool, bool),
    /// Environment scan.
    Scan(Dir, Pred, Pred, i32),
    /// Heightmap placement.
    Heightmap(Hm),
    HeightRange(HeightProvider),
    /// Spread in the chunk.
    InSquare,
    Offset(IntProvider, IntProvider, IntProvider),
    /// Randomly selected modifier.
    Randomly(Vec<Modifier>),
    /// Fixed positions.
    Fixed(Vec<Pos>),
}

fn short(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

impl Modifier {
    /// Parses a modifier.
    pub fn parse(v: &Value) -> Modifier {
        match short(jstr(v, "type")) {
            "block_predicate_filter" => Modifier::Filter(Pred::parse(&v["predicate"])),
            "rarity_filter" => Modifier::Rarity(jint(v, "chance", 1)),
            "random_chance" => Modifier::RandomChance(jf(v, "chance", 0.0) as f32),
            "surface_relative_threshold_filter" => Modifier::SurfaceRelative(
                Hm::parse(jstr(v, "heightmap")),
                jint(v, "min_inclusive", i32::MIN),
                jint(v, "max_inclusive", i32::MAX),
            ),
            "surface_water_depth_filter" => Modifier::WaterDepth(jint(v, "max_water_depth", 0)),
            "biome" => Modifier::Biome,
            "count" => Modifier::Count(IntProvider::parse(&v["count"])),
            "noise_based_count" => Modifier::NoiseBasedCount(
                jint(v, "noise_to_count_ratio", 0),
                jf(v, "noise_factor", 1.0),
                jf(v, "noise_offset", 0.0),
            ),
            "noise_threshold_count" => Modifier::NoiseThresholdCount(
                jf(v, "noise_level", 0.0),
                jint(v, "below_noise", 0),
                jint(v, "above_noise", 0),
            ),
            "count_on_every_layer" => Modifier::CountOnEveryLayer(IntProvider::parse(&v["count"])),
            "cuboid" => Modifier::Cuboid(
                IntProvider::parse(&v["xz_size"]),
                IntProvider::parse(&v["y_size"]),
                jbool(v, "include_edges", true),
                jbool(v, "include_interior", true),
            ),
            "environment_scan" => Modifier::Scan(
                Dir::parse(jstr(v, "direction_of_search")).unwrap_or(Dir::Down),
                Pred::parse(&v["target_condition"]),
                v.get("allowed_search_condition")
                    .map_or(Pred::True, Pred::parse),
                jint(v, "max_steps", 1),
            ),
            "heightmap" => Modifier::Heightmap(Hm::parse(jstr(v, "heightmap"))),
            "height_range" => Modifier::HeightRange(HeightProvider::parse(&v["height"])),
            "in_square" => Modifier::InSquare,
            "offset" => Modifier::Offset(
                IntProvider::parse(&v["x"]),
                IntProvider::parse(&v["y"]),
                IntProvider::parse(&v["z"]),
            ),
            "randomly_selected" => Modifier::Randomly(
                v["placements"]
                    .as_array()
                    .map(|a| a.iter().map(Modifier::parse).collect())
                    .unwrap_or_default(),
            ),
            "fixed_placement" => Modifier::Fixed(
                v["positions"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|e| {
                                let g = |i: usize| e[i].as_i64().unwrap_or(0) as i32;
                                p(g(0), g(1), g(2))
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            other => panic!("unknown placement modifier {other}"),
        }
    }

    fn modify(&self, ctx: &Ctx, r: &Region, rng: &mut Rng, o: Pos, out: &mut Vec<Pos>) {
        match self {
            Modifier::Filter(pred) => {
                if pred.test(r, o) {
                    out.push(o);
                }
            }
            Modifier::Rarity(c) => {
                if rng.next_float() < 1.0f32 / *c as f32 {
                    out.push(o);
                }
            }
            Modifier::RandomChance(c) => {
                if rng.next_float() < *c {
                    out.push(o);
                }
            }
            Modifier::SurfaceRelative(hm, min, max) => {
                let surface = r.height_at(*hm, o.x, o.z) as i64;
                let lo = surface + *min as i64;
                let hi = surface + *max as i64;
                if lo <= o.y as i64 && (o.y as i64) <= hi {
                    out.push(o);
                }
            }
            Modifier::WaterDepth(max) => {
                let floor = r.height_at(Hm::OceanFloor, o.x, o.z);
                let surf = r.height_at(Hm::WorldSurface, o.x, o.z);
                if surf - floor <= *max {
                    out.push(o);
                }
            }
            Modifier::Biome => {
                let id = r.biome_at(o.x, o.y, o.z);
                if let Some(top) = ctx.top {
                    if registry::biome_has_feature(id, top) {
                        out.push(o);
                    }
                }
            }
            Modifier::Count(c) => {
                for _ in 0..c.sample(rng) {
                    out.push(o);
                }
            }
            Modifier::NoiseBasedCount(ratio, factor, offset) => {
                let n =
                    crate::biome::biome_info_noise(o.x as f64 / factor, o.z as f64 / factor) as f64;
                let c = ((n + offset) * *ratio as f64).ceil() as i32;
                for _ in 0..c {
                    out.push(o);
                }
            }
            Modifier::NoiseThresholdCount(level, below, above) => {
                let n =
                    crate::biome::biome_info_noise(o.x as f64 / 200.0, o.z as f64 / 200.0) as f64;
                let c = if n < *level { *below } else { *above };
                for _ in 0..c {
                    out.push(o);
                }
            }
            Modifier::CountOnEveryLayer(count) => {
                let mut layer = 0;
                loop {
                    let mut found = false;
                    let mut i = 0;
                    while i < count.sample(rng) {
                        let x = rng.next_int_bound(16) + o.x;
                        let z = rng.next_int_bound(16) + o.z;
                        let start = r.height_at(Hm::MotionBlocking, x, z);
                        let y = find_on_ground(r, x, start, z, layer);
                        if y != i32::MAX {
                            out.push(p(x, y, z));
                            found = true;
                        }
                        i += 1;
                    }
                    layer += 1;
                    if !found {
                        break;
                    }
                }
            }
            Modifier::Cuboid(xz, ys, edges, interior) => {
                let height = ys.sample(rng);
                let width = xz.sample(rng);
                let length = xz.sample(rng);
                for x in 0..=width {
                    for y in 0..=height {
                        for z in 0..=length {
                            let ok = (*edges || (x != 0 && x != width) || (y != 0 && y != height))
                                && (*edges || (z != 0 && z != length) || (y != 0 && y != height))
                                && (*edges || (x != 0 && x != width) || (z != 0 && z != length))
                                && (*interior
                                    || x == 0
                                    || x == width
                                    || y == 0
                                    || y == height
                                    || z == 0
                                    || z == length);
                            if ok {
                                out.push(p(x + o.x, y + o.y, z + o.z));
                            }
                        }
                    }
                }
            }
            Modifier::Scan(dir, target, allowed, steps) => {
                let mut pos = o;
                if allowed.test(r, pos) {
                    for _ in 0..*steps {
                        if target.test(r, pos) {
                            out.push(pos);
                            return;
                        }
                        pos = pos.rel(*dir);
                        if !r.in_height(pos.y) {
                            return;
                        }
                        if !allowed.test(r, pos) {
                            break;
                        }
                    }
                    if target.test(r, pos) {
                        out.push(pos);
                    }
                }
            }
            Modifier::Heightmap(hm) => {
                let h = r.height_at(*hm, o.x, o.z);
                if h > r.min_y {
                    out.push(p(o.x, h, o.z));
                }
            }
            Modifier::HeightRange(h) => out.push(o.at_y(h.sample(rng, r))),
            Modifier::InSquare => {
                let x = rng.next_int_bound(16) + o.x;
                let z = rng.next_int_bound(16) + o.z;
                out.push(p(x, o.y, z));
            }
            Modifier::Offset(x, y, z) => {
                let dx = x.sample(rng);
                let dy = y.sample(rng);
                let dz = z.sample(rng);
                out.push(o.off(dx, dy, dz));
            }
            Modifier::Randomly(list) => {
                let i = rng.next_int_bound(list.len() as i32) as usize;
                list[i].modify(ctx, r, rng, o, out);
            }
            Modifier::Fixed(list) => {
                for q in list {
                    if q.chunk_x() == o.chunk_x() && q.chunk_z() == o.chunk_z() {
                        out.push(*q);
                    }
                }
            }
        }
    }
}

fn find_on_ground(r: &Region, x: i32, y_start: i32, z: i32, layer_to_place_on: i32) -> i32 {
    let empty = |s: u32| {
        block_states::is_air(s) || block_states::ids().water.is(s) || block_states::ids().lava.is(s)
    };
    let mut layer = 0;
    let mut current = r.get(p(x, y_start, z));
    let mut y = y_start;
    while y >= r.min_y + 1 {
        let below = r.get(p(x, y - 1, z));
        if !empty(below) && empty(current) && !block_states::ids().bedrock.is(below) {
            if layer == layer_to_place_on {
                return y;
            }
            layer += 1;
        }
        current = below;
        y -= 1;
    }
    i32::MAX
}

struct Ctx<'a> {
    top: Option<&'a PlacedFeature>,
}

/// A feature with its placement modifiers.
pub struct PlacedFeature {
    /// Registry name or empty for inline placed features.
    pub name: String,
    pub feature: Arc<dyn Feature>,
    /// Modifiers in order.
    pub placement: Vec<Modifier>,
}

impl std::fmt::Debug for PlacedFeature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PlacedFeature({})", self.name)
    }
}

impl PlacedFeature {
    /// Places with the vanilla modifier stack, optionally checking the biome.
    pub fn place(&self, r: &mut Region, rng: &mut Rng, origin: Pos, biome_check: bool) -> bool {
        let ctx = Ctx {
            top: if biome_check { Some(self) } else { None },
        };
        if self.placement.is_empty() {
            return self.feature.place(r, rng, origin);
        }
        let mut placed = false;
        let mut positions: Vec<Pos> = vec![origin];
        let mut indices: Vec<usize> = vec![0];
        let mut modified: Vec<Pos> = Vec::new();
        while let Some(pos) = positions.pop() {
            let idx = indices.pop().unwrap_or(0);
            modified.clear();
            self.placement[idx].modify(&ctx, r, rng, pos, &mut modified);
            let next = idx + 1;
            if next < self.placement.len() {
                for q in modified.iter().rev() {
                    positions.push(*q);
                    indices.push(next);
                }
            } else {
                for q in modified.iter() {
                    placed |= self.feature.place(r, rng, *q);
                }
            }
        }
        placed
    }
}
