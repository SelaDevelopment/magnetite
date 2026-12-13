// Ore and scattered ore features with the vanilla rule tests.

use super::{Feature, Pos, Region};
use crate::feature::block_states;
use crate::feature::pos::DIRS;
use crate::feature::provider::{jf, jint, jstr};
use crate::feature::region::Hm;
use crate::random::{RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

/// A rule test over block states.
#[derive(Debug, Clone)]
pub enum Rule {
    /// Always true.
    True,
    Block(block_states::StateRange),
    /// An exact state.
    State(u32),
    Tag(Arc<Vec<bool>>),
    /// A block with a probability.
    RandomBlock(block_states::StateRange, f32),
    /// A state with a probability.
    RandomState(u32, f32),
    /// Height range.
    Height(i32, i32),
    /// All of.
    All(Vec<Rule>),
    /// Any of.
    Any(Vec<Rule>),
    Not(Box<Rule>),
}

impl Rule {
    /// Parses a rule test.
    pub fn parse(v: &Value) -> Rule {
        let t = jstr(v, "predicate_type");
        let t = t.strip_prefix("minecraft:").unwrap_or(t);
        let list = |k: &str| -> Vec<Rule> {
            v[k].as_array()
                .map(|a| a.iter().map(Rule::parse).collect())
                .unwrap_or_default()
        };
        match t {
            "always_true" => Rule::True,
            "block_match" => Rule::Block(block_states::block(jstr(v, "block"))),
            "blockstate_match" => Rule::State(block_states::state_from_json(&v["block_state"])),
            "tag_match" => Rule::Tag(Arc::new(block_states::tag(jstr(v, "tag")).to_vec())),
            "random_block_match" => Rule::RandomBlock(
                block_states::block(jstr(v, "block")),
                jf(v, "probability", 0.0) as f32,
            ),
            "random_blockstate_match" => Rule::RandomState(
                block_states::state_from_json(&v["block_state"]),
                jf(v, "probability", 0.0) as f32,
            ),
            "height_match" => Rule::Height(
                jint(v, "min_inclusive", i32::MIN),
                jint(v, "max_inclusive", i32::MAX),
            ),
            "all_of" => Rule::All(list("rules")),
            "any_of" => Rule::Any(list("rules")),
            "not" => Rule::Not(Box::new(Rule::parse(&v["rule"]))),
            other => panic!("unknown rule test {other}"),
        }
    }

    /// Tests a state at a position.
    pub fn test(&self, state: u32, pos: Pos, rng: &mut Rng) -> bool {
        match self {
            Rule::True => true,
            Rule::Block(b) => b.is(state),
            Rule::State(s) => *s == state,
            Rule::Tag(t) => t[state as usize],
            Rule::RandomBlock(b, pr) => b.is(state) && rng.next_float() < *pr,
            Rule::RandomState(s, pr) => *s == state && rng.next_float() < *pr,
            Rule::Height(a, b) => *a <= pos.y && pos.y <= *b,
            Rule::All(l) => l.iter().all(|r| r.test(state, pos, rng)),
            Rule::Any(l) => l.iter().any(|r| r.test(state, pos, rng)),
            Rule::Not(r) => !r.test(state, pos, rng),
        }
    }
}

/// A target and the state that replaces it.
#[derive(Debug, Clone)]
pub struct Target {
    rule: Rule,
    state: u32,
}

fn targets(v: &Value) -> Vec<Target> {
    v["targets"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|e| Target {
                    rule: Rule::parse(&e["target"]),
                    state: block_states::state_from_json(&e["state"]),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn adjacent_to_air(r: &Region, pos: Pos) -> bool {
    DIRS.iter()
        .any(|d| block_states::is_air(r.get(pos.rel(*d))))
}

fn air_check(r: &Region, rng: &mut Rng, pos: Pos, discard: f32) -> bool {
    let skip = if discard <= 0.0 {
        true
    } else if discard >= 1.0 {
        false
    } else {
        rng.next_float() >= discard
    };
    skip || !adjacent_to_air(r, pos)
}

/// The ore feature.
pub struct Ore {
    targets: Vec<Target>,
    size: i32,
    discard: f32,
}

/// The scattered ore feature.
pub struct ScatteredOre {
    targets: Vec<Target>,
    size: i32,
    discard: f32,
}

/// Parses an ore feature.
pub fn parse_ore(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Ore {
        targets: targets(v),
        size: jint(v, "size", 0),
        discard: jf(v, "discard_chance_on_air_exposure", 0.0) as f32,
    })
}

/// Parses a scattered ore feature.
pub fn parse_scattered(v: &Value) -> Arc<dyn Feature> {
    Arc::new(ScatteredOre {
        targets: targets(v),
        size: jint(v, "size", 0),
        discard: jf(v, "discard_chance_on_air_exposure", 0.0) as f32,
    })
}

fn ceil_f(v: f32) -> i32 {
    v.ceil() as i32
}

impl Feature for Ore {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let dir = rng.next_float() * 3.1415927f32;
        let spread_xy = self.size as f32 / 8.0f32;
        let max_radius = ceil_f((self.size as f32 / 16.0f32 * 2.0f32 + 1.0f32) / 2.0f32);
        let sin = (dir as f64).sin();
        let cos = (dir as f64).cos();
        let x0 = o.x as f64 + sin * spread_xy as f64;
        let x1 = o.x as f64 - sin * spread_xy as f64;
        let z0 = o.z as f64 + cos * spread_xy as f64;
        let z1 = o.z as f64 - cos * spread_xy as f64;
        let y0 = (o.y + rng.next_int_bound(3) - 2) as f64;
        let y1 = (o.y + rng.next_int_bound(3) - 2) as f64;
        let x_start = o.x - ceil_f(spread_xy) - max_radius;
        let y_start = o.y - 2 - max_radius;
        let z_start = o.z - ceil_f(spread_xy) - max_radius;
        let size_xz = 2 * (ceil_f(spread_xy) + max_radius);
        for xp in x_start..x_start + size_xz {
            for zp in z_start..z_start + size_xz {
                if y_start <= r.height_at(Hm::OceanFloorWg, xp, zp) {
                    return self.do_place(
                        r,
                        rng,
                        [x0, x1, z0, z1, y0, y1],
                        [x_start, z_start],
                        size_xz,
                    );
                }
            }
        }
        false
    }
}

impl Ore {
    fn do_place(
        &self,
        r: &mut Region,
        rng: &mut Rng,
        f: [f64; 6],
        s: [i32; 2],
        size_xz: i32,
    ) -> bool {
        let [x0, x1, z0, z1, y0, y1] = f;
        let [x_start, z_start] = s;
        let size = self.size as usize;
        let mut placed = 0;
        let mut data = vec![0.0f64; size * 4];
        let mut max_r = 0.0f64;
        for i in 0..size {
            let step = i as f32 / self.size as f32;
            let lerp = |a: f64, b: f64| a + step as f64 * (b - a);
            let xx = lerp(x0, x1);
            let yy = lerp(y0, y1);
            let zz = lerp(z0, z1);
            let ss = rng.next_double() * self.size as f64 / 16.0;
            let rr = ((sin_f(3.1415927f32 * step) + 1.0f32) as f64 * ss + 1.0) / 2.0;
            data[i * 4] = xx;
            data[i * 4 + 1] = yy;
            data[i * 4 + 2] = zz;
            data[i * 4 + 3] = rr;
            max_r = max_r.max(rr);
        }
        let step_dist =
            ((x1 - x0).powi(2) + (y1 - y0).powi(2) + (z1 - z0).powi(2)).sqrt() / self.size as f64;
        for i in 0..size.saturating_sub(1) {
            let radius = data[i * 4 + 3];
            if radius <= 0.0 {
                continue;
            }
            for j in i + 1..size {
                let other = data[j * 4 + 3];
                if other <= 0.0 {
                    continue;
                }
                let dist = (j - i) as f64 * step_dist;
                let dr = radius - other;
                if dr * dr > dist * dist {
                    if dr <= 0.0 {
                        data[i * 4 + 3] = -1.0;
                        break;
                    }
                    data[j * 4 + 3] = -1.0;
                }
                if dist > max_r {
                    break;
                }
            }
        }
        let (low_y, high_y) = (r.min_y, r.min_y + r.height - 1);
        let (grid_max_x, grid_max_z) = (x_start + size_xz - 1, z_start + size_xz - 1);
        let cells = (size_xz * size_xz) as usize;
        let (mut col_min, mut col_max) = (vec![i32::MAX; cells], vec![i32::MIN; cells]);
        let (mut touched_min_x, mut touched_max_x) = (size_xz, -1);
        let (mut touched_min_z, mut touched_max_z) = (size_xz, -1);
        for i in 0..size {
            let rr = data[i * 4 + 3];
            if rr < 0.0 {
                continue;
            }
            let r_sq = rr * rr;
            let (xx, yy, zz) = (data[i * 4], data[i * 4 + 1], data[i * 4 + 2]);
            let x_min = ((xx - rr).floor() as i32).max(x_start);
            let z_min = ((zz - rr).floor() as i32).max(z_start);
            let x_max = ((xx + rr).floor() as i32).max(x_min).min(grid_max_x);
            let z_max = ((zz + rr).floor() as i32).max(z_min).min(grid_max_z);
            touched_min_x = touched_min_x.min(x_min - x_start);
            touched_max_x = touched_max_x.max(x_max - x_start);
            touched_min_z = touched_min_z.min(z_min - z_start);
            touched_max_z = touched_max_z.max(z_max - z_start);
            for x in x_min..=x_max {
                let dx = x as f64 + 0.5 - xx;
                let after_x = r_sq - dx * dx;
                if after_x <= 0.0 {
                    continue;
                }
                for z in z_min..=z_max {
                    let dz = z as f64 + 0.5 - zz;
                    let rem = after_x - dz * dz;
                    if rem <= 0.0 {
                        continue;
                    }
                    let half = rem.sqrt();
                    let y_low = ((yy - 0.5 - half).floor() as i32 + 1).max(low_y);
                    let y_high = ((yy - 0.5 + half).ceil() as i32 - 1).min(high_y);
                    if y_low <= y_high {
                        let idx = ((x - x_start) * size_xz + z - z_start) as usize;
                        col_min[idx] = col_min[idx].min(y_low);
                        col_max[idx] = col_max[idx].max(y_high);
                    }
                }
            }
        }
        for gx in touched_min_x..=touched_max_x {
            for gz in touched_min_z..=touched_max_z {
                let idx = (gx * size_xz + gz) as usize;
                if col_min[idx] == i32::MAX {
                    continue;
                }
                let (x, z) = (x_start + gx, z_start + gz);
                for y in col_min[idx]..=col_max[idx] {
                    let pos = Pos { x, y, z };
                    if !r.contains(pos) {
                        continue;
                    }
                    let state = r.get(pos);
                    for t in &self.targets {
                        if t.rule.test(state, pos, rng) {
                            if air_check(r, rng, pos, self.discard) {
                                r.set_raw(pos, t.state);
                                placed += 1;
                            }
                            break;
                        }
                    }
                }
            }
        }
        placed > 0
    }
}

fn sin_f(x: f32) -> f32 {
    crate::feature::pos::sin(x as f64)
}

fn round_f(v: f32) -> i32 {
    (v + 0.5f32).floor() as i32
}

impl Feature for ScatteredOre {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let tries = rng.next_int_bound(self.size + 1);
        for i in 0..tries {
            let m = i.min(7);
            let mut d = [0i32; 3];
            for v in d.iter_mut() {
                *v = round_f((rng.next_float() - rng.next_float()) * m as f32);
            }
            let pos = o.off(d[0], d[1], d[2]);
            let state = r.get(pos);
            for t in &self.targets {
                if t.rule.test(state, pos, rng) {
                    if air_check(r, rng, pos, self.discard) {
                        r.set(pos, t.state);
                    }
                    break;
                }
            }
        }
        true
    }
}
