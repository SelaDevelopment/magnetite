// Simple block placing features.

use super::{Feature, Pos, Region};
use crate::biome::BiomeTable;
use crate::feature::behavior;
use crate::feature::block_states::{self, ids};
use crate::feature::pos::{between_closed, p};
use crate::feature::provider::{IntProvider, Pred, StateProvider, jbool, jint, jstr};
use crate::feature::region::Hm;
use crate::random::{RandomSource, WorldgenRandom};
use crate::shape::GenTick;
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

/// The no op feature.
pub struct NoOp;

impl Feature for NoOp {
    fn place(&self, _r: &mut Region, _rng: &mut Rng, _o: Pos) -> bool {
        true
    }
}

struct SimpleBlock {
    to_place: StateProvider,
    schedule_tick: bool,
}

/// Parses simple block.
pub fn parse_simple_block(v: &Value) -> Arc<dyn Feature> {
    Arc::new(SimpleBlock {
        to_place: StateProvider::parse(&v["to_place"]),
        schedule_tick: jbool(v, "schedule_tick", false),
    })
}

fn copy_waterlogged(r: &Region, pos: Pos, state: u32) -> u32 {
    if block_states::has_prop(state, "waterlogged") {
        block_states::with_bool(
            state,
            "waterlogged",
            block_states::is_water_fluid(r.get(pos)),
        )
    } else {
        state
    }
}

impl Feature for SimpleBlock {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let Some(state) = self.to_place.optional(r, rng, o) else {
            return false;
        };
        if !behavior::can_survive(r, state, o) {
            return false;
        }
        let name = block_states::name(state);
        let double = block_states::has_prop(state, "half")
            && matches!(
                name,
                "minecraft:tall_grass"
                    | "minecraft:large_fern"
                    | "minecraft:sunflower"
                    | "minecraft:lilac"
                    | "minecraft:rose_bush"
                    | "minecraft:peony"
                    | "minecraft:tall_dry_grass"
                    | "minecraft:small_dripleaf"
                    | "minecraft:pitcher_plant"
                    | "minecraft:tall_seagrass"
            );
        if double {
            let above = r.get(o.above());
            if !block_states::is_air(above)
                && (behavior::fluid_key(above) != behavior::fluid_key(state)
                    || !magnetite_data::blocks::is_replaceable(above))
            {
                return false;
            }
            let lower = copy_waterlogged(r, o, block_states::with(state, "half", "lower"));
            r.set(o, lower);
            let upper = copy_waterlogged(r, o.above(), block_states::with(state, "half", "upper"));
            r.set(o.above(), upper);
        } else if block_states::name(state) == "minecraft:pale_moss_carpet" {
            super::moss::place_pale_moss_carpet(r, o);
        } else {
            r.set(o, state);
        }
        if self.schedule_tick {
            r.schedule(GenTick::block([o.x, o.y, o.z], r.get(o)).after(1));
        }
        true
    }
}

struct Spring {
    fluid: u32,
    requires_below: bool,
    rock_count: i32,
    hole_count: i32,
    valid: Arc<Vec<bool>>,
}

/// Parses the spring feature.
pub fn parse_spring(v: &Value) -> Arc<dyn Feature> {
    let name = v["state"]["id"]
        .as_str()
        .or_else(|| v["state"]["Name"].as_str())
        .unwrap_or("minecraft:water");
    Arc::new(Spring {
        fluid: block_states::default_of(name),
        requires_below: jbool(v, "requires_block_below", true),
        rock_count: jint(v, "rock_count", 4),
        hole_count: jint(v, "hole_count", 1),
        valid: crate::feature::provider::block_set(&v["valid_blocks"]),
    })
}

impl Feature for Spring {
    fn place(&self, r: &mut Region, _rng: &mut Rng, o: Pos) -> bool {
        let valid = |r: &Region, q: Pos| self.valid[r.get(q) as usize];
        if !valid(r, o.above()) {
            return false;
        }
        if self.requires_below && !valid(r, o.below()) {
            return false;
        }
        let cur = r.get(o);
        if !block_states::is_air(cur) && !self.valid[cur as usize] {
            return false;
        }
        let rocks = [
            o.off(-1, 0, 0),
            o.off(1, 0, 0),
            o.off(0, 0, -1),
            o.off(0, 0, 1),
            o.below(),
        ]
        .iter()
        .filter(|q| valid(r, **q))
        .count() as i32;
        let holes = [
            o.off(-1, 0, 0),
            o.off(1, 0, 0),
            o.off(0, 0, -1),
            o.off(0, 0, 1),
            o.below(),
        ]
        .iter()
        .filter(|q| r.is_air(**q))
        .count() as i32;
        if rocks == self.rock_count && holes == self.hole_count {
            r.set(o, self.fluid);
            // The spring flows even where the write was refused, like vanilla.
            if let Some(tick) = GenTick::fluid([o.x, o.y, o.z], self.fluid) {
                r.schedule(tick);
            }
            return true;
        }
        false
    }
}

struct Disk {
    provider: StateProvider,
    target: Pred,
    radius: IntProvider,
    half_height: i32,
}

/// Parses the disk feature.
pub fn parse_disk(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Disk {
        provider: StateProvider::parse(&v["state_provider"]),
        target: Pred::parse(&v["target"]),
        radius: IntProvider::parse(&v["radius"]),
        half_height: jint(v, "half_height", 0),
    })
}

impl Feature for Disk {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let mut any = false;
        let top = o.y + self.half_height;
        let bottom = o.y - self.half_height - 1;
        let rad = self.radius.sample(rng);
        for col in between_closed(o.off(-rad, 0, -rad), o.off(rad, 0, rad)) {
            let xd = col.x - o.x;
            let zd = col.z - o.z;
            if xd * xd + zd * zd <= rad * rad {
                any |= self.place_column(r, rng, top, bottom, col);
            }
        }
        any
    }
}

impl Disk {
    fn place_column(&self, r: &mut Region, rng: &mut Rng, top: i32, bottom: i32, col: Pos) -> bool {
        let mut any = false;
        let mut placed_above = false;
        let mut y = top;
        while y > bottom {
            let pos = col.at_y(y);
            if self.target.test(r, pos) {
                if let Some(state) = self.provider.optional(r, rng, pos) {
                    r.set(pos, state);
                    if !placed_above {
                        r.mark_above(pos);
                    }
                    any = true;
                    placed_above = true;
                }
            } else {
                placed_above = false;
            }
            y -= 1;
        }
        any
    }
}

struct Layer {
    height: IntProvider,
    state: StateProvider,
}

struct BlockColumn {
    layers: Vec<Layer>,
    dir: crate::feature::pos::Dir,
    allowed: Pred,
    prioritize_tip: bool,
}

/// Parses block column.
pub fn parse_block_column(v: &Value) -> Arc<dyn Feature> {
    Arc::new(BlockColumn {
        layers: v["layers"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|l| Layer {
                        height: IntProvider::parse(&l["height"]),
                        state: StateProvider::parse(&l["provider"]),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        dir: crate::feature::pos::Dir::parse(jstr(v, "direction"))
            .unwrap_or(crate::feature::pos::Dir::Up),
        allowed: Pred::parse(&v["allowed_placement"]),
        prioritize_tip: jbool(v, "prioritize_tip", false),
    })
}

impl Feature for BlockColumn {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let n = self.layers.len();
        let mut heights = vec![0i32; n];
        let mut total = 0;
        for i in 0..n {
            heights[i] = self.layers[i].height.sample(rng);
            total += heights[i];
        }
        if total == 0 {
            return false;
        }
        let mut place = o;
        let mut next = o.rel(self.dir);
        for y in 0..total {
            if !self.allowed.test(r, next) {
                truncate(&mut heights, total, y, self.prioritize_tip);
                break;
            }
            next = next.rel(self.dir);
        }
        for i in 0..n {
            for _ in 0..heights[i] {
                let s = self.layers[i].state.state(r, rng, place);
                r.set(place, s);
                place = place.rel(self.dir);
            }
        }
        true
    }
}

fn truncate(heights: &mut [i32], total: i32, new_height: i32, prioritize_tip: bool) {
    let mut remove = total - new_height;
    let n = heights.len() as i32;
    let (dir, start, end) = if prioritize_tip {
        (1, 0, n)
    } else {
        (-1, n - 1, -1)
    };
    let mut i = start;
    while i != end && remove > 0 {
        let this = heights[i as usize];
        let take = this.min(remove);
        remove -= take;
        heights[i as usize] -= take;
        i += dir;
    }
}

struct BlockPile {
    provider: StateProvider,
}

/// Parses block pile.
pub fn parse_block_pile(v: &Value) -> Arc<dyn Feature> {
    Arc::new(BlockPile {
        provider: StateProvider::parse(&v["state_provider"]),
    })
}

impl Feature for BlockPile {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if o.y < r.min_y + 5 {
            return false;
        }
        let xr = 2 + rng.next_int_bound(2);
        let zr = 2 + rng.next_int_bound(2);
        for q in between_closed(o.off(-xr, 0, -zr), o.off(xr, 1, zr)) {
            let xd = o.x - q.x;
            let zd = o.z - q.z;
            if (xd * xd + zd * zd) as f32 <= rng.next_float() * 10.0f32 - rng.next_float() * 6.0f32
            {
                self.try_place(r, rng, q);
            } else if (rng.next_float() as f64) < 0.031 {
                self.try_place(r, rng, q);
            }
        }
        true
    }
}

impl BlockPile {
    fn try_place(&self, r: &mut Region, rng: &mut Rng, q: Pos) {
        if !r.is_air(q) {
            return;
        }
        let below = q.below();
        let bs = r.get(below);
        let ok = if block_states::name(bs) == "minecraft:dirt_path" {
            rng.next_bool()
        } else {
            behavior::is_face_sturdy(r, below, crate::feature::pos::Dir::Up)
        };
        if ok {
            let s = self.provider.state(r, rng, q);
            r.set(q, s);
        }
    }
}

struct BlockBlob {
    state: u32,
    can_place_on: Pred,
}

/// Parses block blob.
pub fn parse_block_blob(v: &Value) -> Arc<dyn Feature> {
    Arc::new(BlockBlob {
        state: block_states::state_from_json(&v["state"]),
        can_place_on: Pred::parse(&v["can_place_on"]),
    })
}

impl Feature for BlockBlob {
    fn place(&self, r: &mut Region, rng: &mut Rng, mut o: Pos) -> bool {
        while o.y > r.min_y + 3 && !self.can_place_on.test(r, o.below()) {
            o = o.below();
        }
        if o.y <= r.min_y + 3 {
            return false;
        }
        for _ in 0..3 {
            let xr = rng.next_int_bound(2);
            let yr = rng.next_int_bound(2);
            let zr = rng.next_int_bound(2);
            let tr = (xr + yr + zr) as f32 * 0.333f32 + 0.5f32;
            for q in between_closed(o.off(-xr, -yr, -zr), o.off(xr, yr, zr)) {
                if q.dist_sqr(o) <= (tr * tr) as f64 {
                    r.set(q, self.state);
                }
            }
            let a = -1 + rng.next_int_bound(2);
            let b = -rng.next_int_bound(2);
            let c = -1 + rng.next_int_bound(2);
            o = o.off(a, b, c);
        }
        true
    }
}

/// Freezes water and snows over the top layer of a chunk.
pub struct FreezeTopLayer;

impl Feature for FreezeTopLayer {
    fn place(&self, r: &mut Region, _rng: &mut Rng, o: Pos) -> bool {
        let table = BiomeTable::get();
        for dx in 0..16 {
            for dz in 0..16 {
                let x = o.x + dx;
                let z = o.z + dz;
                let y = r.height_at(Hm::MotionBlocking, x, z);
                let top = p(x, y, z);
                let below = top.below();
                let biome = table.info(r.biome_at(top.x, top.y, top.z));
                if should_freeze(r, biome, below) {
                    r.set(below, ids().ice.def);
                }
                if should_snow(r, biome, top) {
                    r.set(top, ids().snow.def);
                    let bs = r.get(below);
                    if block_states::has_prop(bs, "snowy") {
                        r.set(below, block_states::with_bool(bs, "snowy", true));
                    }
                }
            }
        }
        true
    }
}

fn should_freeze(r: &Region, biome: &crate::biome::BiomeInfo, pos: Pos) -> bool {
    if biome.warm_enough_to_rain(pos.x, pos.y, pos.z, r.sea_level) {
        return false;
    }
    if r.in_height(pos.y) {
        let s = r.get(pos);
        if ids().water.is(s) && behavior::fluid_is_source(s) {
            return true;
        }
    }
    false
}

fn should_snow(r: &Region, biome: &crate::biome::BiomeInfo, pos: Pos) -> bool {
    if !biome.has_precipitation || !biome.cold_enough_to_snow(pos.x, pos.y, pos.z, r.sea_level) {
        return false;
    }
    if r.in_height(pos.y) {
        let s = r.get(pos);
        if (block_states::is_air(s) || ids().snow.is(s)) && snow_can_survive(r, pos) {
            return true;
        }
    }
    false
}

fn snow_can_survive(r: &Region, pos: Pos) -> bool {
    behavior::can_survive(r, ids().snow.def, pos)
}
