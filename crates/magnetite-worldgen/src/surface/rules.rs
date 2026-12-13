// Material rules and conditions of the surface stage.

use crate::biome::BiomeTable;
use crate::density::{DensityVolume, SamplerContext, SamplerRef};
use crate::math::{floor_f32, map64};
use crate::noise::{Noise, NoiseStack};
use crate::random::{PositionalRandomFactory, RandomSource};
use crate::settings::block_state;
use crate::state::RandomState;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

type Res<T> = Result<T, String>;

pub(crate) const NO_WATER: i32 = i32::MIN;

/// Supplies zoomed biomes by block position.
pub(crate) trait BiomeGetter {
    fn biome(&mut self, x: i32, y: i32, z: i32) -> u32;

    /// False only when none of the biomes can occur around the chunk.
    fn may_contain(&mut self, _ids: &[u32]) -> bool {
        true
    }
}

/// Height range and sea level used to resolve vertical anchors.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GenContext {
    pub min_y: i32,
    pub height: i32,
    pub sea_level: i32,
}

impl GenContext {
    pub fn anchor(&self, v: &Value) -> Res<i32> {
        let o = v.as_object().ok_or("anchor must be an object")?;
        let get = |k: &str| o.get(k).and_then(Value::as_i64).map(|v| v as i32);
        if let Some(a) = get("absolute") {
            Ok(a)
        } else if let Some(a) = get("above_bottom") {
            Ok(self.min_y + a)
        } else if let Some(a) = get("below_top") {
            Ok(self.height - 1 + self.min_y - a)
        } else if let Some(a) = get("relative_to_sea_level") {
            Ok(self.sea_level + a)
        } else {
            Err("bad vertical anchor".into())
        }
    }
}

pub(crate) struct OreVein {
    ore: u32,
    raw: u32,
    filler: u32,
    raw_chance: f32,
    density: SamplerRef,
    richness: SamplerRef,
    gap: SamplerRef,
    index: usize,
    factory: PositionalRandomFactory,
}

pub(crate) enum Cond {
    Biome {
        ids: Vec<u32>,
        slot: usize,
    },
    Noise {
        noise: Arc<NoiseStack>,
        min: f64,
        max: f64,
        is_3d: bool,
        slot: usize,
    },
    Gradient {
        factory: PositionalRandomFactory,
        true_at: i32,
        false_at: i32,
        slot: usize,
    },
    YAbove {
        y: i32,
        mult: i32,
        stone: bool,
        slot: usize,
    },
    Water {
        offset: i32,
        mult: i32,
        stone: bool,
        slot: usize,
    },
    Temperature,
    Steep {
        slot: usize,
    },
    Hole {
        slot: usize,
    },
    Not(Arc<Cond>),
    AbovePreliminary,
    StoneDepth {
        offset: i32,
        add_surface: bool,
        secondary: i32,
        ceiling: bool,
        slot: usize,
    },
}

pub(crate) enum Rule {
    Block(u32),
    Bandlands,
    Sequence(Vec<Arc<Rule>>),
    Condition(Arc<Cond>, Arc<Rule>),
    OreVein(Box<OreVein>),
}

/// Stone depth condition values that decide how deep a block must lie to skip them.
#[derive(Clone, Copy)]
pub(crate) struct DepthLimit {
    offset: i32,
    add_surface: bool,
    secondary: i32,
}

/// A compiled rule tree and its cache sizes.
pub(crate) struct RuleSet {
    // The tree simplified for blocks far below the surface, indexed by deep stone and below the preliminary surface bits.
    pub variants: [Option<Arc<Rule>>; 4],
    pub uses_prelim: bool,
    floor_limits: Vec<DepthLimit>,
    ceiling_limits: Vec<DepthLimit>,
    pub slots: usize,
    pub noise_slots: usize,
    ores: Vec<SamplerRef>,
}

enum Folded {
    Always,
    Never,
    Unknown,
}

// Which conditions are assumed false while simplifying.
#[derive(Clone, Copy)]
struct Assume {
    stone: bool,
    prelim: bool,
}

fn fold_cond(c: &Cond, a: Assume) -> Folded {
    match c {
        Cond::StoneDepth { .. } if a.stone => Folded::Never,
        Cond::AbovePreliminary if a.prelim => Folded::Never,
        Cond::Not(t) => match fold_cond(t, a) {
            Folded::Always => Folded::Never,
            Folded::Never => Folded::Always,
            Folded::Unknown => Folded::Unknown,
        },
        _ => Folded::Unknown,
    }
}

// Simplifies a rule under assumptions about which conditions are false.
fn fold_rule(r: &Arc<Rule>, a: Assume) -> Option<Arc<Rule>> {
    match &**r {
        Rule::Block(_) | Rule::Bandlands | Rule::OreVein(_) => Some(r.clone()),
        Rule::Sequence(list) => {
            let mut kept: Vec<Arc<Rule>> = list.iter().filter_map(|r| fold_rule(r, a)).collect();
            match kept.len() {
                0 => None,
                1 => kept.pop(),
                _ => Some(Arc::new(Rule::Sequence(kept))),
            }
        }
        Rule::Condition(c, then) => match fold_cond(c, a) {
            Folded::Never => None,
            Folded::Always => fold_rule(then, a),
            Folded::Unknown => {
                let t = fold_rule(then, a)?;
                Some(Arc::new(Rule::Condition(c.clone(), t)))
            }
        },
    }
}

struct Parser<'a> {
    state: &'a RandomState,
    gctx: GenContext,
    slots: usize,
    noise_slots: usize,
    ores: Vec<SamplerRef>,
    floor_limits: Vec<DepthLimit>,
    ceiling_limits: Vec<DepthLimit>,
    uses_prelim: bool,
    rule_refs: HashMap<String, Arc<Rule>>,
    cond_refs: HashMap<String, Arc<Cond>>,
}

fn short(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn int(o: &serde_json::Map<String, Value>, k: &str) -> Res<i32> {
    o.get(k)
        .and_then(Value::as_i64)
        .map(|v| v as i32)
        .ok_or_else(|| format!("missing {k}"))
}

fn flag(o: &serde_json::Map<String, Value>, k: &str) -> Res<bool> {
    o.get(k)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("missing {k}"))
}

impl RuleSet {
    /// Compiles the named material rule of a noise settings file.
    pub fn compile(state: &RandomState, gctx: GenContext, name: &str) -> Res<Self> {
        let mut p = Parser {
            state,
            gctx,
            slots: 0,
            noise_slots: 0,
            ores: Vec::new(),
            floor_limits: Vec::new(),
            ceiling_limits: Vec::new(),
            uses_prelim: false,
            rule_refs: HashMap::new(),
            cond_refs: HashMap::new(),
        };
        let root = p.rule(&Value::String(name.to_owned()))?;
        let variant = |bits: usize| {
            fold_rule(
                &root,
                Assume {
                    stone: bits & 1 != 0,
                    prelim: bits & 2 != 0,
                },
            )
        };
        Ok(Self {
            variants: [Some(root.clone()), variant(1), variant(2), variant(3)],
            uses_prelim: p.uses_prelim,
            floor_limits: p.floor_limits,
            ceiling_limits: p.ceiling_limits,
            slots: p.slots,
            noise_slots: p.noise_slots,
            ores: p.ores,
        })
    }
}

impl Parser<'_> {
    fn slot(&mut self) -> usize {
        self.slots += 1;
        self.slots - 1
    }

    fn rule(&mut self, v: &Value) -> Res<Arc<Rule>> {
        if let Value::String(name) = v {
            if let Some(r) = self.rule_refs.get(name) {
                return Ok(r.clone());
            }
            let j = magnetite_data::files::data_json(&format!(
                "worldgen/material_rule/{}.json",
                short(name)
            ))
            .ok_or_else(|| format!("unknown material rule {name}"))?;
            let r = self.rule(&j)?;
            self.rule_refs.insert(name.clone(), r.clone());
            return Ok(r);
        }
        let o = v.as_object().ok_or("rule must be an object")?;
        let ty = o
            .get("type")
            .and_then(Value::as_str)
            .map(short)
            .ok_or("rule without type")?;
        Ok(Arc::new(match ty {
            "block" => Rule::Block(block_state(
                o.get("result_state").ok_or("missing result_state")?,
            )?),
            "bandlands" => Rule::Bandlands,
            "sequence" => {
                let list = o
                    .get("sequence")
                    .and_then(Value::as_array)
                    .ok_or("missing sequence")?;
                let mut rules = Vec::new();
                for r in list {
                    rules.push(self.rule(r)?);
                }
                if rules.len() == 1 {
                    return Ok(rules.pop().unwrap());
                }
                Rule::Sequence(rules)
            }
            "condition" => {
                let c = self.cond(o.get("if_true").ok_or("missing if_true")?)?;
                let r = self.rule(o.get("then_run").ok_or("missing then_run")?)?;
                Rule::Condition(c, r)
            }
            "ore_vein" => {
                let sampler = |me: &Self, k: &str| -> Res<SamplerRef> {
                    me.state
                        .sampler_from_json(o.get(k).ok_or("missing ore sampler")?)
                };
                let density = sampler(self, "density")?;
                let richness = sampler(self, "richness")?;
                let gap = sampler(self, "filler_gap")?;
                let index = self.ores.len();
                self.ores.push(density.clone());
                self.ores.push(richness.clone());
                let rs = |k: &str| block_state(o.get(k).ok_or("missing ore block")?);
                Rule::OreVein(Box::new(OreVein {
                    ore: rs("ore_block")?,
                    raw: rs("raw_ore_block")?,
                    filler: rs("filler_block")?,
                    raw_chance: o
                        .get("raw_ore_chance")
                        .and_then(Value::as_f64)
                        .ok_or("missing raw_ore_chance")? as f32,
                    density,
                    richness,
                    gap,
                    index,
                    factory: self.state.positional_for("minecraft:ore"),
                }))
            }
            other => return Err(format!("unknown material rule type {other}")),
        }))
    }

    fn cond(&mut self, v: &Value) -> Res<Arc<Cond>> {
        if let Value::String(name) = v {
            if let Some(c) = self.cond_refs.get(name) {
                return Ok(c.clone());
            }
            let j = magnetite_data::files::data_json(&format!(
                "worldgen/material_condition/{}.json",
                short(name)
            ))
            .ok_or_else(|| format!("unknown material condition {name}"))?;
            let c = self.cond(&j)?;
            self.cond_refs.insert(name.clone(), c.clone());
            return Ok(c);
        }
        let o = v.as_object().ok_or("condition must be an object")?;
        let ty = o
            .get("type")
            .and_then(Value::as_str)
            .map(short)
            .ok_or("condition without type")?;
        Ok(Arc::new(match ty {
            "biome" => {
                let mut ids = Vec::new();
                let mut add = |n: &str| -> Res<()> {
                    let id = magnetite_data::biomes::id_of(n);
                    ids.push(id.ok_or_else(|| format!("unknown biome {n}"))?);
                    Ok(())
                };
                match o.get("biome_is").ok_or("missing biome_is")? {
                    Value::String(s) => add(s)?,
                    Value::Array(a) => {
                        for e in a {
                            add(e.as_str().ok_or("bad biome")?)?;
                        }
                    }
                    _ => return Err("bad biome_is".into()),
                }
                Cond::Biome {
                    ids,
                    slot: self.slot(),
                }
            }
            "noise_threshold" => {
                let name = o
                    .get("noise")
                    .and_then(Value::as_str)
                    .ok_or("missing noise")?;
                let is_3d = o.get("is_3d").and_then(Value::as_bool).unwrap_or(false);
                self.noise_slots += 1;
                Cond::Noise {
                    noise: self.state.noise(name)?,
                    min: o
                        .get("min_threshold")
                        .and_then(Value::as_f64)
                        .ok_or("missing min")?,
                    max: o
                        .get("max_threshold")
                        .and_then(Value::as_f64)
                        .ok_or("missing max")?,
                    is_3d,
                    slot: self.noise_slots - 1,
                }
            }
            "vertical_gradient" => {
                let name = o
                    .get("random_name")
                    .and_then(Value::as_str)
                    .ok_or("missing random_name")?;
                Cond::Gradient {
                    factory: self.state.positional_for(name),
                    true_at: self
                        .gctx
                        .anchor(o.get("true_at_and_below").ok_or("missing anchor")?)?,
                    false_at: self
                        .gctx
                        .anchor(o.get("false_at_and_above").ok_or("missing anchor")?)?,
                    slot: self.slot(),
                }
            }
            "y_above" => Cond::YAbove {
                y: self.gctx.anchor(o.get("anchor").ok_or("missing anchor")?)?,
                mult: int(o, "surface_depth_multiplier")?,
                stone: flag(o, "add_stone_depth")?,
                slot: self.slot(),
            },
            "water" => Cond::Water {
                offset: int(o, "offset")?,
                mult: int(o, "surface_depth_multiplier")?,
                stone: flag(o, "add_stone_depth")?,
                slot: self.slot(),
            },
            "temperature" => Cond::Temperature,
            "steep" => Cond::Steep { slot: self.slot() },
            "hole" => Cond::Hole { slot: self.slot() },
            "not" => Cond::Not(self.cond(o.get("invert").ok_or("missing invert")?)?),
            "above_preliminary_surface" => {
                self.uses_prelim = true;
                Cond::AbovePreliminary
            }
            "stone_depth" => {
                let offset = int(o, "offset")?;
                let add_surface = flag(o, "add_surface_depth")?;
                let secondary = int(o, "secondary_depth_range")?;
                let ceiling = o.get("surface_type").and_then(Value::as_str) == Some("ceiling");
                let limit = DepthLimit {
                    offset,
                    add_surface,
                    secondary,
                };
                if ceiling {
                    self.ceiling_limits.push(limit);
                } else {
                    self.floor_limits.push(limit);
                }
                Cond::StoneDepth {
                    offset,
                    add_surface,
                    secondary,
                    ceiling,
                    slot: self.slot(),
                }
            }
            other => return Err(format!("unknown material condition type {other}")),
        }))
    }
}

/// What the rules need from the surface system.
pub(crate) struct SystemView<'a> {
    pub sea_level: i32,
    pub bands: &'a [u32],
    pub band_noise: &'a NoiseStack,
    pub depth_noise: &'a NoiseStack,
    pub secondary_noise: &'a NoiseStack,
    pub random: PositionalRandomFactory,
    pub prelim: &'a SamplerRef,
    pub biomes: &'static BiomeTable,
}

impl SystemView<'_> {
    pub fn surface_depth(&self, x: i32, z: i32) -> i32 {
        let n = self.depth_noise.get(x as f64, 0.0, z as f64);
        let r = self.random.at(x, 0, z).next_double();
        (n as f64 * 2.75 + 3.0 + r * 0.25) as i32
    }

    fn band(&self, x: i32, y: i32, z: i32) -> u32 {
        let v = self.band_noise.get(x as f64, 0.0, z as f64) * 4.0f32;
        let offset = (v as f64 + 0.5).floor() as i32;
        let len = self.bands.len() as i32;
        self.bands[((y + offset + len) % len) as usize]
    }
}

struct OreBuffers {
    volume: DensityVolume,
    density: Vec<f32>,
}

/// Mutable evaluation state of a chunk.
pub(crate) struct SurfaceCtx<'a> {
    sys: SystemView<'a>,
    sampler: &'a mut SamplerContext,
    getter: &'a mut dyn BiomeGetter,
    x: i32,
    y: i32,
    z: i32,
    gradient_x: i32,
    gradient_z: i32,
    pub surface_depth: i32,
    water_height: i32,
    stone_below: i32,
    stone_above: i32,
    xz_stamp: u64,
    y_stamp: u64,
    secondary: (u64, f64),
    min_surface: (u64, i32),
    biome: Option<u32>,
    cache: Vec<(u64, bool)>,
    noise_cache: Vec<(u64, f32)>,
    prelim_volume: DensityVolume,
    prelim_buffer: Option<Vec<f32>>,
    ores: Vec<OreBuffers>,
}

impl Drop for SurfaceCtx<'_> {
    fn drop(&mut self) {
        for o in self.ores.drain(..) {
            self.sampler.release(o.density);
        }
        if let Some(b) = self.prelim_buffer.take() {
            self.sampler.release(b);
        }
    }
}

impl<'a> SurfaceCtx<'a> {
    pub fn new(
        sys: SystemView<'a>,
        rules: &RuleSet,
        sampler: &'a mut SamplerContext,
        getter: &'a mut dyn BiomeGetter,
        expected: DensityVolume,
    ) -> Self {
        let mut ores = Vec::new();
        for d in &rules.ores {
            let mut density = sampler.acquire(expected.size());
            d.sample_volume(sampler, &mut density, &expected);
            ores.push(OreBuffers {
                volume: expected,
                density,
            });
        }
        Self {
            sys,
            sampler,
            getter,
            x: 0,
            y: 0,
            z: 0,
            gradient_x: 0,
            gradient_z: 0,
            surface_depth: 0,
            water_height: NO_WATER,
            stone_below: 0,
            stone_above: 0,
            xz_stamp: 1,
            y_stamp: 1,
            secondary: (0, 0.0),
            min_surface: (0, 0),
            biome: None,
            cache: vec![(0, false); rules.slots],
            noise_cache: vec![(0, 0.0); rules.noise_slots],
            prelim_volume: DensityVolume::unit(
                expected.size_x,
                1,
                expected.size_z,
                expected.min_x,
                0,
                expected.min_z,
            ),
            prelim_buffer: None,
            ores,
        }
    }

    /// The sampler context, for the aquifer between rule evaluations.
    pub fn sampler(&mut self) -> &mut SamplerContext {
        self.sampler
    }

    pub fn update_xz(&mut self, x: i32, z: i32, gx: i32, gz: i32) {
        self.xz_stamp += 1;
        self.y_stamp += 1;
        self.x = x;
        self.z = z;
        self.gradient_x = gx;
        self.gradient_z = gz;
        self.surface_depth = self.sys.surface_depth(x, z);
    }

    pub fn update_y(&mut self, above: i32, below: i32, water: i32, y: i32) {
        self.y_stamp += 1;
        self.biome = None;
        self.y = y;
        self.water_height = water;
        self.stone_below = below;
        self.stone_above = above;
    }

    fn biome(&mut self) -> u32 {
        if let Some(b) = self.biome {
            return b;
        }
        let b = self.getter.biome(self.x, self.y, self.z);
        self.biome = Some(b);
        b
    }

    fn secondary(&mut self) -> f64 {
        if self.secondary.0 != self.xz_stamp {
            let v = self
                .sys
                .secondary_noise
                .get(self.x as f64, 0.0, self.z as f64);
            self.secondary = (self.xz_stamp, v as f64);
        }
        self.secondary.1
    }

    /// Lowest y the surface rules can reach below the preliminary surface.
    pub fn min_surface_level(&mut self) -> i32 {
        if self.min_surface.0 != self.xz_stamp {
            let level = match self.prelim_volume.index_of_block(self.x, 0, self.z) {
                Some(i) => {
                    if self.prelim_buffer.is_none() {
                        let mut b = self.sampler.acquire(self.prelim_volume.size());
                        self.sys
                            .prelim
                            .sample_volume(self.sampler, &mut b, &self.prelim_volume);
                        self.prelim_buffer = Some(b);
                    }
                    self.prelim_buffer.as_ref().unwrap()[i]
                }
                None => self
                    .sys
                    .prelim
                    .sample_value(self.sampler, self.x, 0, self.z),
            };
            self.min_surface = (self.xz_stamp, floor_f32(level) + self.surface_depth - 8);
        }
        self.min_surface.1
    }

    fn lazy_xz(&mut self, slot: usize, f: impl FnOnce(&mut Self) -> bool) -> bool {
        let e = self.cache[slot];
        if e.0 == self.xz_stamp {
            return e.1;
        }
        let v = f(self);
        self.cache[slot] = (self.xz_stamp, v);
        v
    }

    fn lazy_y(&mut self, slot: usize, f: impl FnOnce(&mut Self) -> bool) -> bool {
        let e = self.cache[slot];
        if e.0 == self.y_stamp {
            return e.1;
        }
        let v = f(self);
        self.cache[slot] = (self.y_stamp, v);
        v
    }

    fn noise_value(&mut self, slot: usize, noise: &NoiseStack, is_3d: bool) -> f64 {
        let stamp = if is_3d { self.y_stamp } else { self.xz_stamp };
        let e = self.noise_cache[slot];
        if e.0 == stamp {
            return e.1 as f64;
        }
        let y = if is_3d { self.y as f64 } else { 0.0 };
        let v = noise.get(self.x as f64, y, self.z as f64);
        self.noise_cache[slot] = (stamp, v);
        v as f64
    }

    /// Depth below which no floor and no ceiling stone depth condition can hold in this column.
    pub fn depth_limits(&mut self, rules: &RuleSet) -> (i32, i32) {
        let mut limit = |list: &[DepthLimit]| {
            let mut max = i32::MIN;
            for l in list {
                let surface = if l.add_surface { self.surface_depth } else { 0 };
                let second = if l.secondary == 0 {
                    0
                } else {
                    map64(self.secondary(), -1.0, 1.0, 0.0, f64::from(l.secondary)) as i32
                };
                max = max.max(1 + l.offset + surface + second);
            }
            max
        };
        (limit(&rules.floor_limits), limit(&rules.ceiling_limits))
    }

    /// Evaluates a rule at the current position.
    pub fn eval(&mut self, rule: &Rule) -> Option<u32> {
        match rule {
            Rule::Block(s) => Some(*s),
            Rule::Bandlands => Some(self.sys.band(self.x, self.y, self.z)),
            Rule::Sequence(list) => {
                for r in list {
                    if let Some(s) = self.eval(r) {
                        return Some(s);
                    }
                }
                None
            }
            Rule::Condition(c, r) => {
                if self.test(c) {
                    self.eval(r)
                } else {
                    None
                }
            }
            Rule::OreVein(o) => self.ore(o),
        }
    }

    fn ore(&mut self, o: &OreVein) -> Option<u32> {
        let (x, y, z) = (self.x, self.y, self.z);
        let b = &self.ores[o.index];
        let at = b.volume.index_of_block(x, y, z);
        let density = match at {
            Some(i) => b.density[i],
            None => o.density.sample_value(self.sampler, x, y, z),
        };
        let richness = match at {
            Some(i) => self.ores[o.index + 1].density[i],
            None => o.richness.sample_value(self.sampler, x, y, z),
        };
        if density <= 0.0 {
            return None;
        }
        let mut random = o.factory.at(x, y, z);
        if random.next_float() > density {
            return None;
        }
        if random.next_float() < richness && o.gap.sample_value(self.sampler, x, y, z) < 0.0 {
            if random.next_float() < o.raw_chance {
                Some(o.raw)
            } else {
                Some(o.ore)
            }
        } else {
            Some(o.filler)
        }
    }

    fn test(&mut self, c: &Cond) -> bool {
        match c {
            Cond::Biome { ids, slot } => self.lazy_y(*slot, |s| {
                if !s.getter.may_contain(ids) {
                    return false;
                }
                let b = s.biome();
                ids.contains(&b)
            }),
            Cond::Noise {
                noise,
                min,
                max,
                is_3d,
                slot,
            } => {
                let v = self.noise_value(*slot, noise, *is_3d);
                v >= *min && v <= *max
            }
            Cond::Gradient {
                factory,
                true_at,
                false_at,
                slot,
            } => self.lazy_y(*slot, |s| {
                if s.y <= *true_at {
                    return true;
                }
                if s.y >= *false_at {
                    return false;
                }
                let p = map64(s.y as f64, *true_at as f64, *false_at as f64, 1.0, 0.0);
                let mut r = factory.at(s.x, s.y, s.z);
                (r.next_float() as f64) < p
            }),
            Cond::YAbove {
                y,
                mult,
                stone,
                slot,
            } => self.lazy_y(*slot, |s| {
                let above = if *stone { s.stone_above } else { 0 };
                s.y + above >= *y + s.surface_depth * *mult
            }),
            Cond::Water {
                offset,
                mult,
                stone,
                slot,
            } => self.lazy_y(*slot, |s| {
                if s.water_height == NO_WATER {
                    return true;
                }
                let above = if *stone { s.stone_above } else { 0 };
                s.y + above >= s.water_height + *offset + s.surface_depth * *mult
            }),
            Cond::Temperature => {
                let b = self.biome();
                self.sys.biomes.info(b).cold_enough_to_snow(
                    self.x,
                    self.y,
                    self.z,
                    self.sys.sea_level,
                )
            }
            Cond::Steep { slot } => {
                self.lazy_xz(*slot, |s| s.gradient_x <= -4 || s.gradient_z >= 4)
            }
            Cond::Hole { slot } => self.lazy_xz(*slot, |s| s.surface_depth <= 0),
            Cond::Not(t) => !self.test(t),
            Cond::AbovePreliminary => self.y >= self.min_surface_level(),
            Cond::StoneDepth {
                offset,
                add_surface,
                secondary,
                ceiling,
                slot,
            } => self.lazy_y(*slot, |s| {
                let depth = if *ceiling {
                    s.stone_below
                } else {
                    s.stone_above
                };
                let surface = if *add_surface { s.surface_depth } else { 0 };
                let second = if *secondary == 0 {
                    0
                } else {
                    map64(s.secondary(), -1.0, 1.0, 0.0, *secondary as f64) as i32
                };
                depth <= 1 + *offset + surface + second
            }),
        }
    }
}
