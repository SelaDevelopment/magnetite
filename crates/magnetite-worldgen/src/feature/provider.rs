// Value providers, height providers and block state providers.

use super::block_states;
use super::pos::{Pos, between, between_f, normal};
use super::region::Region;
use crate::density::load_normal_noise;
use crate::noise::{Noise, NoiseStack};
use crate::random::{LegacyRandomSource, Random, RandomSource, WorldgenRandom};
use serde_json::Value;
use std::sync::Arc;

fn short(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

/// Reads an integer field.
pub fn jint(v: &Value, k: &str, d: i32) -> i32 {
    v.get(k).and_then(Value::as_i64).map_or(d, |x| x as i32)
}

/// Reads a float field.
pub fn jf(v: &Value, k: &str, d: f64) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(d)
}

/// Reads a bool field.
pub fn jbool(v: &Value, k: &str, d: bool) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(d)
}

/// Reads a string field.
pub fn jstr<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

#[derive(Debug, Clone)]
pub enum IntProvider {
    /// Constant.
    Const(i32),
    /// Uniform inclusive.
    Uniform(i32, i32),
    /// Biased to the bottom.
    Biased(i32, i32),
    /// Very biased to the bottom.
    VeryBiased(i32, i32),
    /// Clamped source.
    Clamped(Box<IntProvider>, i32, i32),
    ClampedNormal(f32, f32, i32, i32),
    Trapezoid(i32, i32, i32),
    /// Weighted list.
    Weighted(Vec<(IntProvider, i32)>),
}

impl IntProvider {
    /// Parses an int provider.
    pub fn parse(v: &Value) -> IntProvider {
        if let Some(n) = v.as_i64() {
            return IntProvider::Const(n as i32);
        }
        let t = short(jstr(v, "type"));
        let mn = || jint(v, "min_inclusive", 0);
        let mx = || jint(v, "max_inclusive", 0);
        let t = if t.is_empty() && v.get("min_inclusive").is_some() {
            "uniform"
        } else {
            t
        };
        match t {
            "constant" => IntProvider::Const(jint(v, "value", 0)),
            "uniform" => IntProvider::Uniform(mn(), mx()),
            "biased_to_bottom" => IntProvider::Biased(mn(), mx()),
            "very_biased_to_bottom" => IntProvider::VeryBiased(mn(), mx()),
            "clamped" => {
                IntProvider::Clamped(Box::new(IntProvider::parse(&v["source"])), mn(), mx())
            }
            "clamped_normal" => IntProvider::ClampedNormal(
                jf(v, "mean", 0.0) as f32,
                jf(v, "deviation", 0.0) as f32,
                mn(),
                mx(),
            ),
            "trapezoid" => {
                IntProvider::Trapezoid(jint(v, "min", 0), jint(v, "max", 0), jint(v, "plateau", 0))
            }
            "weighted_list" => IntProvider::Weighted(
                v["distribution"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|e| (IntProvider::parse(&e["data"]), jint(e, "weight", 1)))
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            other => panic!("unknown int provider {other}"),
        }
    }

    /// Draws a value.
    pub fn sample<R: RandomSource>(&self, r: &mut R) -> i32 {
        match self {
            IntProvider::Const(c) => *c,
            IntProvider::Uniform(a, b) => between(r, *a, *b),
            IntProvider::Biased(a, b) => {
                let n = r.next_int_bound(b - a + 1) + 1;
                a + r.next_int_bound(n)
            }
            IntProvider::VeryBiased(a, b) => {
                let n = r.next_int_bound(b - a + 1) + 1;
                let n = r.next_int_bound(n) + 1;
                a + r.next_int_bound(n)
            }
            IntProvider::Clamped(s, a, b) => s.sample(r).clamp(*a, *b),
            IntProvider::ClampedNormal(m, d, a, b) => {
                (normal(r, *m, *d).clamp(*a as f32, *b as f32)) as i32
            }
            IntProvider::Trapezoid(min, max, plateau) => {
                if *plateau == 0 && *max == -*min {
                    return r.next_int_bound(max + 1) - r.next_int_bound(max + 1);
                }
                let range = max - min;
                if *plateau == range {
                    return between(r, *min, *max);
                }
                let ps = (range - plateau) / 2;
                let pe = range - ps;
                min + between(r, 0, pe) + between(r, 0, ps)
            }
            IntProvider::Weighted(list) => {
                let w: Vec<i32> = list.iter().map(|e| e.1).collect();
                let i = block_states::pick_weighted(&w, r);
                list[i].0.sample(r)
            }
        }
    }

    /// Smallest value.
    pub fn min(&self) -> i32 {
        match self {
            IntProvider::Const(c) => *c,
            IntProvider::Uniform(a, _)
            | IntProvider::Biased(a, _)
            | IntProvider::VeryBiased(a, _) => *a,
            IntProvider::Clamped(s, a, _) => (*a).max(s.min()),
            IntProvider::ClampedNormal(_, _, a, _) => *a,
            IntProvider::Trapezoid(a, _, _) => *a,
            IntProvider::Weighted(l) => l.iter().map(|e| e.0.min()).min().unwrap_or(0),
        }
    }

    /// Largest value.
    pub fn max(&self) -> i32 {
        match self {
            IntProvider::Const(c) => *c,
            IntProvider::Uniform(_, b)
            | IntProvider::Biased(_, b)
            | IntProvider::VeryBiased(_, b) => *b,
            IntProvider::Clamped(s, _, b) => (*b).min(s.max()),
            IntProvider::ClampedNormal(_, _, _, b) => *b,
            IntProvider::Trapezoid(_, b, _) => *b,
            IntProvider::Weighted(l) => l.iter().map(|e| e.0.max()).max().unwrap_or(0),
        }
    }
}

#[derive(Debug, Clone)]
pub enum FloatProvider {
    /// Constant.
    Const(f32),
    /// Uniform with an exclusive max.
    Uniform(f32, f32),
    ClampedNormal(f32, f32, f32, f32),
    Trapezoid(f32, f32, f32),
}

impl FloatProvider {
    /// Parses a float provider.
    pub fn parse(v: &Value) -> FloatProvider {
        if let Some(n) = v.as_f64() {
            return FloatProvider::Const(n as f32);
        }
        match short(jstr(v, "type")) {
            "constant" => FloatProvider::Const(jf(v, "value", 0.0) as f32),
            "uniform" => FloatProvider::Uniform(
                jf(v, "min_inclusive", 0.0) as f32,
                jf(v, "max_exclusive", 0.0) as f32,
            ),
            "clamped_normal" => FloatProvider::ClampedNormal(
                jf(v, "mean", 0.0) as f32,
                jf(v, "deviation", 0.0) as f32,
                jf(v, "min", 0.0) as f32,
                jf(v, "max", 0.0) as f32,
            ),
            "trapezoid" => FloatProvider::Trapezoid(
                jf(v, "min", 0.0) as f32,
                jf(v, "max", 0.0) as f32,
                jf(v, "plateau", 0.0) as f32,
            ),
            other => panic!("unknown float provider {other}"),
        }
    }

    /// Draws a value.
    pub fn sample<R: RandomSource>(&self, r: &mut R) -> f32 {
        match self {
            FloatProvider::Const(c) => *c,
            FloatProvider::Uniform(a, b) => between_f(r, *a, *b),
            FloatProvider::ClampedNormal(m, d, a, b) => normal(r, *m, *d).clamp(*a, *b),
            FloatProvider::Trapezoid(min, max, plateau) => {
                let range = max - min;
                let ps = (range - plateau) / 2.0;
                let pe = range - ps;
                min + r.next_float() * pe + r.next_float() * ps
            }
        }
    }
}

/// A vertical anchor.
#[derive(Debug, Clone, Copy)]
pub enum Anchor {
    /// Absolute y.
    Absolute(i32),
    /// Above the bottom.
    AboveBottom(i32),
    /// Below the top.
    BelowTop(i32),
    /// Relative to sea level.
    Sea(i32),
}

impl Anchor {
    /// Parses an anchor.
    pub fn parse(v: &Value) -> Anchor {
        if let Some(n) = v.get("absolute").and_then(Value::as_i64) {
            Anchor::Absolute(n as i32)
        } else if let Some(n) = v.get("above_bottom").and_then(Value::as_i64) {
            Anchor::AboveBottom(n as i32)
        } else if let Some(n) = v.get("below_top").and_then(Value::as_i64) {
            Anchor::BelowTop(n as i32)
        } else if let Some(n) = v.get("relative_to_sea_level").and_then(Value::as_i64) {
            Anchor::Sea(n as i32)
        } else {
            panic!("bad anchor {v}")
        }
    }

    /// Resolves the anchor in a region.
    pub fn resolve(&self, r: &Region) -> i32 {
        match self {
            Anchor::Absolute(y) => *y,
            Anchor::AboveBottom(o) => r.gen_min_y + o,
            Anchor::BelowTop(o) => r.gen_depth - 1 + r.gen_min_y - o,
            Anchor::Sea(o) => r.sea_level + o,
        }
    }
}

#[derive(Debug, Clone)]
pub enum HeightProvider {
    /// Constant anchor.
    Const(Anchor),
    Uniform(Anchor, Anchor),
    Trapezoid(Anchor, Anchor, i32),
    /// Biased to bottom.
    Biased(Anchor, Anchor, i32),
    /// Very biased to bottom.
    VeryBiased(Anchor, Anchor, i32),
    /// Weighted list.
    Weighted(Vec<(HeightProvider, i32)>),
}

impl HeightProvider {
    /// Parses a height provider.
    pub fn parse(v: &Value) -> HeightProvider {
        if v.get("type").is_none() {
            return HeightProvider::Const(Anchor::parse(v));
        }
        let a = || Anchor::parse(&v["min_inclusive"]);
        let b = || Anchor::parse(&v["max_inclusive"]);
        match short(jstr(v, "type")) {
            "constant" => HeightProvider::Const(Anchor::parse(&v["value"])),
            "uniform" => HeightProvider::Uniform(a(), b()),
            "trapezoid" => HeightProvider::Trapezoid(a(), b(), jint(v, "plateau", 0)),
            "biased_to_bottom" => HeightProvider::Biased(a(), b(), jint(v, "inner", 1)),
            "very_biased_to_bottom" => HeightProvider::VeryBiased(a(), b(), jint(v, "inner", 1)),
            "weighted_list" => HeightProvider::Weighted(
                v["distribution"]
                    .as_array()
                    .map(|l| {
                        l.iter()
                            .map(|e| (HeightProvider::parse(&e["data"]), jint(e, "weight", 1)))
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            other => panic!("unknown height provider {other}"),
        }
    }

    /// Draws a height.
    pub fn sample<R: RandomSource>(&self, r: &mut R, reg: &Region) -> i32 {
        match self {
            HeightProvider::Const(a) => a.resolve(reg),
            HeightProvider::Uniform(a, b) => {
                let (min, max) = (a.resolve(reg), b.resolve(reg));
                if min > max { min } else { between(r, min, max) }
            }
            HeightProvider::Trapezoid(a, b, plateau) => {
                let (min, max) = (a.resolve(reg), b.resolve(reg));
                if min > max {
                    return min;
                }
                let range = max - min;
                if *plateau >= range {
                    return between(r, min, max);
                }
                let ps = (range - plateau) / 2;
                let pe = range - ps;
                min + between(r, 0, pe) + between(r, 0, ps)
            }
            HeightProvider::Biased(a, b, inner) => {
                let (min, max) = (a.resolve(reg), b.resolve(reg));
                if max - min - inner + 1 <= 0 {
                    return min;
                }
                let limit = r.next_int_bound(max - min - inner + 1);
                r.next_int_bound(limit + inner) + min
            }
            HeightProvider::VeryBiased(a, b, inner) => {
                let (min, max) = (a.resolve(reg), b.resolve(reg));
                if max - min - inner + 1 <= 0 {
                    return min;
                }
                let upper = super::pos::next_int(r, min + inner, max);
                let biased = super::pos::next_int(r, min, upper - 1);
                super::pos::next_int(r, min, biased - 1 + inner)
            }
            HeightProvider::Weighted(l) => {
                let w: Vec<i32> = l.iter().map(|e| e.1).collect();
                let i = block_states::pick_weighted(&w, r);
                l[i].0.sample(r, reg)
            }
        }
    }
}

/// Names of a block set, a single block, a list or a tag.
pub fn block_names(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

/// Block states of a holder set as a flag table.
pub fn block_set(v: &Value) -> Arc<Vec<bool>> {
    Arc::new(block_states::state_set(&block_names(v)))
}

fn offset3(v: &Value) -> Pos {
    match v.get("offset") {
        Some(Value::Array(a)) if a.len() == 3 => {
            let g = |i: usize| a[i].as_i64().unwrap_or(0) as i32;
            Pos {
                x: g(0),
                y: g(1),
                z: g(2),
            }
        }
        _ => Pos::default(),
    }
}

/// A block predicate.
#[derive(Debug, Clone)]
pub enum Pred {
    /// Always true.
    True,
    /// All of.
    All(Vec<Pred>),
    /// Any of.
    Any(Vec<Pred>),
    /// Negation.
    Not(Box<Pred>),
    /// Matches blocks.
    Blocks(Pos, Arc<Vec<bool>>),
    /// Matches fluids, water lava or empty.
    Fluids(
        Pos,
        Vec<magnetite_data::blocks::Fluid>,
        Vec<(String, block_states::FluidWant)>,
    ),
    /// Replaceable block.
    Replaceable(Pos),
    /// Solid block.
    Solid(Pos),
    WouldSurvive(Pos, u32),
    /// Sturdy face.
    Sturdy(Pos, super::pos::Dir),
    HeightRange(Anchor, Anchor),
    /// Inside world bounds.
    InsideWorld(Pos),
    /// Matching biomes.
    Biomes(Arc<Vec<bool>>),
    /// Volume match.
    Volume(Pos, Pos, Box<Pred>),
    /// Unobstructed, no entities so always true.
    Unobstructed,
    /// Below the first free y of a heightmap.
    BelowHeightmap(super::region::Hm),
}

impl Pred {
    /// Parses a predicate.
    pub fn parse(v: &Value) -> Pred {
        let list = |k: &str| -> Vec<Pred> {
            v[k].as_array()
                .map(|a| a.iter().map(Pred::parse).collect())
                .unwrap_or_default()
        };
        match short(jstr(v, "type")) {
            "true" => Pred::True,
            "all_of" => Pred::All(list("predicates")),
            "any_of" => Pred::Any(list("predicates")),
            "not" => Pred::Not(Box::new(Pred::parse(&v["predicate"]))),
            "matching_blocks" => Pred::Blocks(offset3(v), block_set(&v["blocks"])),
            "matching_block_tag" => Pred::Blocks(
                offset3(v),
                Arc::new(block_states::tag(jstr(v, "tag")).to_vec()),
            ),
            "matching_fluids" => {
                let names = block_names(&v["fluids"]);
                let mut fl = Vec::new();
                for n in names {
                    fl.push(match short(&n) {
                        "water" => magnetite_data::blocks::Fluid::Water,
                        "lava" => magnetite_data::blocks::Fluid::Lava,
                        _ => magnetite_data::blocks::Fluid::None,
                    });
                }
                Pred::Fluids(offset3(v), fl, block_states::fluid_wants(&v["state"]))
            }
            "replaceable" => Pred::Replaceable(offset3(v)),
            "solid" => Pred::Solid(offset3(v)),
            "would_survive" => {
                Pred::WouldSurvive(offset3(v), block_states::state_from_json(&v["state"]))
            }
            "has_sturdy_face" => Pred::Sturdy(
                offset3(v),
                super::pos::Dir::parse(jstr(v, "direction")).unwrap_or(super::pos::Dir::Up),
            ),
            "height_range" => Pred::HeightRange(
                Anchor::parse(&v["min_inclusive"]),
                Anchor::parse(&v["max_inclusive"]),
            ),
            "inside_world_bounds" => Pred::InsideWorld(offset3(v)),
            "matching_biomes" => Pred::Biomes(Arc::new(biome_flags(&v["biomes"]))),
            "volume_match" => {
                let a = |k: &str| match v.get(k) {
                    Some(Value::Array(a)) if a.len() == 3 => Pos {
                        x: a[0].as_i64().unwrap_or(0) as i32,
                        y: a[1].as_i64().unwrap_or(0) as i32,
                        z: a[2].as_i64().unwrap_or(0) as i32,
                    },
                    _ => Pos::default(),
                };
                Pred::Volume(a("min"), a("max"), Box::new(Pred::parse(&v["match"])))
            }
            "unobstructed" => Pred::Unobstructed,
            "below_heightmap" => {
                Pred::BelowHeightmap(super::region::Hm::parse(jstr(v, "heightmap")))
            }
            other => panic!("unknown block predicate {other}"),
        }
    }

    /// Tests the predicate at a position.
    pub fn test(&self, r: &Region, p: Pos) -> bool {
        match self {
            Pred::True => true,
            Pred::All(l) => l.iter().all(|x| x.test(r, p)),
            Pred::Any(l) => l.iter().any(|x| x.test(r, p)),
            Pred::Not(x) => !x.test(r, p),
            Pred::Blocks(o, set) => set[r.get(p.plus(*o)) as usize],
            Pred::Fluids(o, fl, wants) => {
                let state = r.get(p.plus(*o));
                fl.contains(&block_states::fluid(state))
                    && block_states::fluid_matches(state, wants)
            }
            Pred::Replaceable(o) => magnetite_data::blocks::is_replaceable(r.get(p.plus(*o))),
            Pred::Solid(o) => magnetite_data::blocks::is_solid(r.get(p.plus(*o))),
            Pred::WouldSurvive(o, st) => super::behavior::can_survive(r, *st, p.plus(*o)),
            Pred::Sturdy(o, d) => super::behavior::is_face_sturdy(r, p.plus(*o), *d),
            Pred::HeightRange(a, b) => {
                let (min, max) = (a.resolve(r), b.resolve(r));
                p.y >= min && p.y <= max
            }
            Pred::InsideWorld(o) => r.in_height(p.plus(*o).y),
            Pred::Biomes(set) => set
                .get(r.biome_at(p.x, p.y, p.z) as usize)
                .copied()
                .unwrap_or(false),
            Pred::Volume(a, b, m) => {
                for ox in a.x..=b.x {
                    for oz in a.z..=b.z {
                        for oy in a.y..=b.y {
                            if !m.test(r, p.off(ox, oy, oz)) {
                                return false;
                            }
                        }
                    }
                }
                true
            }
            Pred::Unobstructed => true,
            Pred::BelowHeightmap(h) => p.y < r.height_at(*h, p.x, p.z),
        }
    }
}

/// Biome ids of a holder set as a flag table.
pub fn biome_flags(v: &Value) -> Vec<bool> {
    let mut out = vec![false; magnetite_world::biome_count()];
    for n in block_names(v) {
        if let Some(t) = n.strip_prefix('#') {
            if let Some(tv) =
                magnetite_data::files::data_json(&format!("tags/worldgen/biome/{}.json", short(t)))
            {
                for e in tv["values"].as_array().into_iter().flatten() {
                    let id = e.as_str().unwrap_or("");
                    if id.starts_with('#') {
                        continue;
                    }
                    if let Some(f) = biome_index(id).and_then(|i| out.get_mut(i)) {
                        *f = true;
                    }
                }
            }
        } else if let Some(f) = biome_index(&n).and_then(|i| out.get_mut(i)) {
            *f = true;
        }
    }
    out
}

fn biome_index(name: &str) -> Option<usize> {
    let full = if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    };
    magnetite_data::biomes::id_of(&full).map(|i| i as usize)
}

fn parse_noise(v: &Value) -> crate::noise::NormalNoise {
    if let Some(s) = v.as_str() {
        return load_normal_noise(s).expect("noise");
    }
    let o = v.as_object().expect("noise params");
    let base_amplitude = o
        .get("base_amplitude")
        .and_then(Value::as_f64)
        .unwrap_or(1.0);
    let base_octave = o.get("base_octave").and_then(Value::as_i64).unwrap_or(0) as i32;
    let octave_count = o.get("octave_count").and_then(Value::as_i64).unwrap_or(1) as i32;
    let mods = match o.get("amplitude_modifiers") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_f64).collect(),
        _ => Vec::new(),
    };
    crate::noise::NormalNoise::new(
        base_amplitude,
        base_octave,
        octave_count,
        crate::noise::Normalization::Enabled,
        mods,
    )
}

/// A noise based provider core.
#[derive(Clone)]
pub struct NoiseCore {
    noise: Arc<NoiseStack>,
    scale: f32,
}

impl std::fmt::Debug for NoiseCore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "NoiseCore({})", self.scale)
    }
}

impl NoiseCore {
    fn parse(v: &Value) -> NoiseCore {
        let seed = v.get("seed").and_then(Value::as_i64).unwrap_or(0);
        let params = parse_noise(&v["noise"]);
        let mut r = WorldgenRandom::new(Random::Legacy(LegacyRandomSource::new(seed)));
        NoiseCore {
            noise: Arc::new(params.create(&mut r)),
            scale: jf(v, "scale", 1.0) as f32,
        }
    }
    fn value(&self, p: Pos, scale: f64) -> f32 {
        self.noise
            .get(p.x as f64 * scale, p.y as f64 * scale, p.z as f64 * scale)
    }
}

fn pick_noise_state(states: &[u32], noise: f32) -> u32 {
    let placement = ((1.0f32 + noise) / 2.0f32).clamp(0.0, 0.9999f32);
    states[(placement * states.len() as f32) as usize]
}

/// A block state provider.
#[derive(Debug, Clone)]
pub enum StateProvider {
    /// One state.
    Simple(u32),
    /// Weighted states.
    Weighted(Vec<(u32, i32)>),
    /// Noise picked state.
    Noise(NoiseCore, Vec<u32>),
    /// Dual noise state.
    DualNoise {
        /// Fast noise.
        core: NoiseCore,
        /// Slow noise.
        slow: NoiseCore,
        /// Variety range.
        variety: (i32, i32),
        states: Vec<u32>,
    },
    /// Noise threshold.
    Threshold {
        /// Noise.
        core: NoiseCore,
        threshold: f32,
        high_chance: f32,
        /// Default state.
        default: u32,
        /// Low states.
        low: Vec<u32>,
        /// High states.
        high: Vec<u32>,
    },
    /// Random block of a set.
    RandomBlock(Vec<u32>),
    /// Randomized int property.
    RandomInt(Box<StateProvider>, String, IntProvider),
    /// Rotated state.
    Rotated(Box<StateProvider>, Option<super::pos::Dir>),
    /// Rule based.
    Rules(Option<Box<StateProvider>>, Vec<(Pred, StateProvider)>),
    /// Copies properties of the world block.
    Copy(Box<StateProvider>),
}

impl StateProvider {
    /// Parses a provider from a name, a state or a typed object.
    pub fn parse(v: &Value) -> StateProvider {
        match v {
            Value::String(s) => {
                // A registered provider name wins over a plain block name.
                if let Some(f) = magnetite_data::files::data_json(&format!(
                    "worldgen/block_state_provider/{}.json",
                    short(s)
                )) {
                    return StateProvider::parse(&f);
                }
                if blocks_has(s) {
                    return StateProvider::Simple(block_states::default_of(s));
                }
                panic!("unknown state provider {s}")
            }
            Value::Object(o) => {
                if let Some(t) = o.get("type").and_then(Value::as_str) {
                    Self::parse_typed(short(t), v)
                } else {
                    StateProvider::Simple(block_states::state_from_json(v))
                }
            }
            _ => panic!("bad state provider"),
        }
    }

    fn states(v: &Value) -> Vec<u32> {
        v.as_array()
            .map(|a| a.iter().map(block_states::state_from_json).collect())
            .unwrap_or_default()
    }

    fn parse_typed(t: &str, v: &Value) -> StateProvider {
        match t {
            "simple" => StateProvider::Simple(block_states::state_from_json(&v["state"])),
            "weighted" => StateProvider::Weighted(
                v["entries"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|e| {
                                (
                                    block_states::state_from_json(&e["data"]),
                                    jint(e, "weight", 1),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            "noise" => StateProvider::Noise(NoiseCore::parse(v), Self::states(&v["states"])),
            "dual_noise" => StateProvider::DualNoise {
                core: NoiseCore::parse(v),
                slow: NoiseCore {
                    noise: {
                        let seed = v.get("seed").and_then(Value::as_i64).unwrap_or(0);
                        let params = parse_noise(&v["slow_noise"]);
                        let mut r =
                            WorldgenRandom::new(Random::Legacy(LegacyRandomSource::new(seed)));
                        Arc::new(params.create(&mut r))
                    },
                    scale: jf(v, "slow_scale", 1.0) as f32,
                },
                variety: (
                    jint(&v["variety"], "min_inclusive", 1),
                    jint(&v["variety"], "max_inclusive", 1),
                ),
                states: Self::states(&v["states"]),
            },
            "noise_threshold" => StateProvider::Threshold {
                core: NoiseCore::parse(v),
                threshold: jf(v, "threshold", 0.0) as f32,
                high_chance: jf(v, "high_chance", 0.0) as f32,
                default: block_states::state_from_json(&v["default_state"]),
                low: Self::states(&v["low_states"]),
                high: Self::states(&v["high_states"]),
            },
            "random_block" => {
                let mut out = Vec::new();
                for n in block_names(&v["blocks"]) {
                    if let Some(tg) = n.strip_prefix('#') {
                        for b in block_states::tag_blocks_ordered(tg) {
                            out.push(block_states::default_of(&b));
                        }
                    } else {
                        out.push(block_states::default_of(&n));
                    }
                }
                StateProvider::RandomBlock(out)
            }
            "randomized_int" => StateProvider::RandomInt(
                Box::new(StateProvider::parse(&v["source"])),
                jstr(v, "property").to_owned(),
                IntProvider::parse(&v["values"]),
            ),
            "rotated" => StateProvider::Rotated(
                Box::new(StateProvider::parse(&v["state"])),
                v.get("direction")
                    .and_then(Value::as_str)
                    .and_then(super::pos::Dir::parse),
            ),
            "rule_based" => StateProvider::Rules(
                v.get("fallback").map(|f| Box::new(StateProvider::parse(f))),
                v["rules"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|e| (Pred::parse(&e["if_true"]), StateProvider::parse(&e["then"])))
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            "copy_properties" => StateProvider::Copy(Box::new(StateProvider::parse(&v["source"]))),
            other => panic!("unknown state provider {other}"),
        }
    }

    /// State or none when no rule applies.
    pub fn optional<R: RandomSource>(&self, reg: &Region, r: &mut R, p: Pos) -> Option<u32> {
        match self {
            StateProvider::Rules(fallback, rules) => {
                for (pred, then) in rules {
                    if pred.test(reg, p) {
                        if let Some(s) = then.optional(reg, r, p) {
                            return Some(s);
                        }
                    }
                }
                fallback.as_ref().and_then(|f| f.optional(reg, r, p))
            }
            StateProvider::RandomBlock(list) => {
                if list.is_empty() {
                    None
                } else {
                    Some(list[r.next_int_bound(list.len() as i32) as usize])
                }
            }
            _ => Some(self.state(reg, r, p)),
        }
    }

    /// State at a position.
    pub fn state<R: RandomSource>(&self, reg: &Region, r: &mut R, p: Pos) -> u32 {
        match self {
            StateProvider::Simple(s) => *s,
            StateProvider::Weighted(l) => {
                let w: Vec<i32> = l.iter().map(|e| e.1).collect();
                l[block_states::pick_weighted(&w, r)].0
            }
            StateProvider::Noise(core, states) => {
                pick_noise_state(states, core.value(p, core.scale as f64))
            }
            StateProvider::DualNoise {
                core,
                slow,
                variety,
                states,
            } => {
                let sv = |q: Pos| {
                    slow.noise.get(
                        q.x as f64 * slow.scale as f64,
                        q.y as f64 * slow.scale as f64,
                        q.z as f64 * slow.scale as f64,
                    )
                };
                let vn = sv(p) as f64;
                let t = (vn + 1.0) / 2.0;
                let lv = (variety.0 as f64
                    + t.clamp(0.0, 1.0) * ((variety.1 + 1) - variety.0) as f64)
                    as i32;
                let mut possible = Vec::with_capacity(lv.max(0) as usize);
                for i in 0..lv {
                    possible.push(pick_noise_state(states, sv(p.off(i * 54545, 0, i * 34234))));
                }
                pick_noise_state(&possible, core.value(p, core.scale as f64))
            }
            StateProvider::Threshold {
                core,
                threshold,
                high_chance,
                default,
                low,
                high,
            } => {
                let v = core.value(p, core.scale as f64);
                if v < *threshold {
                    low[r.next_int_bound(low.len() as i32) as usize]
                } else if r.next_float() < *high_chance {
                    high[r.next_int_bound(high.len() as i32) as usize]
                } else {
                    *default
                }
            }
            StateProvider::RandomBlock(_) => self.optional(reg, r, p).unwrap_or_else(|| reg.get(p)),
            StateProvider::RandomInt(src, prop, values) => {
                let s = src.state(reg, r, p);
                if block_states::int_prop(s, prop).is_none() {
                    return s;
                }
                block_states::with_int(s, prop, values.sample(r))
            }
            StateProvider::Rotated(src, dir) => {
                let d = dir.unwrap_or_else(|| super::pos::Dir::random(r));
                let s = src.state(reg, r, p);
                let mut s = block_states::with(s, "axis", d.axis());
                s = block_states::with(s, "facing", d.name());
                if d.is_horizontal() {
                    s = block_states::with(s, "horizontal_facing", d.name());
                }
                s
            }
            StateProvider::Rules(..) => self.optional(reg, r, p).unwrap_or_else(|| reg.get(p)),
            StateProvider::Copy(src) => {
                let s = src.state(reg, r, p);
                block_states::with_props_of(s, reg.get(p))
            }
        }
    }
}

fn blocks_has(name: &str) -> bool {
    magnetite_data::blocks::by_name(name).is_some()
}
