use super::function::{Arena, Axis, BinaryKind, Df, DfId, Spline, UnaryKind, full_name};
use super::sampler::{ContextKey, SamplerRef};
use super::samplers::*;
use super::spline::{CSpline, SplineSampler};
use super::upscale::upscale_sampler;
use super::warp::{ConstWarpSampler, WarpSampler};
use crate::math::clamp_f32;
use crate::noise::{Noise, NoiseStack, NormalNoise, Normalization, SimplexNoise, blended_fbm_set};
use crate::random::{LegacyRandomSource, PositionalRandomFactory, Random, RandomSource};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

type Res<T> = Result<T, String>;

const NETHER_TEMPERATURE: &str = "minecraft:nether/temperature";
const NETHER_VEGETATION: &str = "minecraft:nether/vegetation";

/// Turns density function graphs into samplers with vanilla optimisation rules.
pub struct Compiler {
    arena: Arena,
    seed: i64,
    legacy: bool,
    anchors: [i32; 3],
    factory: PositionalRandomFactory,
    refs: HashMap<String, DfId>,
    r1_memo: HashMap<DfId, DfId>,
    slice_memo: HashMap<(u8, DfId), DfId>,
    axes_memo: HashMap<DfId, u8>,
    prepared: HashMap<DfId, u32>,
    prepared_info: Vec<Option<(u8, SamplerRef)>>,
    samplers: HashMap<DfId, SamplerRef>,
    compiled: HashMap<DfId, SamplerRef>,
    noise_params: HashMap<String, Arc<NormalNoise>>,
    noises: HashMap<String, Arc<NoiseStack>>,
}

/// Loads normal noise parameters from the data pack.
pub fn load_normal_noise(name: &str) -> Res<NormalNoise> {
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let v = magnetite_data::files::data_json(&format!("worldgen/noise/{short}.json"))
        .ok_or_else(|| format!("unknown noise {name}"))?;
    let o = v.as_object().ok_or("noise must be an object")?;
    let base_amplitude = o
        .get("base_amplitude")
        .and_then(Value::as_f64)
        .unwrap_or(1.0);
    let base_octave = o
        .get("base_octave")
        .and_then(Value::as_i64)
        .ok_or("missing base_octave")? as i32;
    let octave_count = o.get("octave_count").and_then(Value::as_i64).unwrap_or(1) as i32;
    let normalize = match o.get("normalize") {
        None => Normalization::Enabled,
        Some(Value::Bool(true)) => Normalization::Enabled,
        Some(Value::Bool(false)) => Normalization::Disabled,
        Some(Value::String(s)) if s == "legacy" => Normalization::Legacy,
        Some(other) => return Err(format!("bad normalize {other}")),
    };
    let mods = match o.get("amplitude_modifiers") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_f64).collect(),
        _ => Vec::new(),
    };
    Ok(NormalNoise::new(
        base_amplitude,
        base_octave,
        octave_count,
        normalize,
        mods,
    ))
}

impl Compiler {
    /// New compiler for a seed, random algorithm and the min y, height and sea level that vertical anchors resolve against.
    pub fn new(seed: i64, legacy: bool, anchors: [i32; 3]) -> Self {
        let factory = Random::new(legacy, seed).fork_positional();
        Self {
            arena: Arena::default(),
            seed,
            legacy,
            anchors,
            factory,
            refs: HashMap::new(),
            r1_memo: HashMap::new(),
            slice_memo: HashMap::new(),
            axes_memo: HashMap::new(),
            prepared: HashMap::new(),
            prepared_info: Vec::new(),
            samplers: HashMap::new(),
            compiled: HashMap::new(),
            noise_params: HashMap::new(),
            noises: HashMap::new(),
        }
    }

    /// The positional random factory of the random state.
    pub fn factory(&self) -> PositionalRandomFactory {
        self.factory
    }

    /// Parses an inline or referenced function.
    pub fn parse(&mut self, v: &Value) -> Res<DfId> {
        self.arena.parse(v)
    }

    /// A registered density function by name.
    pub fn named(&mut self, name: &str) -> Res<DfId> {
        let n = full_name(name);
        Ok(self.arena.mk(Df::Ref(n)))
    }

    fn resolve(&mut self, name: &str) -> Res<DfId> {
        if let Some(id) = self.refs.get(name) {
            return Ok(*id);
        }
        let short = name.strip_prefix("minecraft:").unwrap_or(name);
        let json =
            magnetite_data::files::data_json(&format!("worldgen/density_function/{short}.json"))
                .ok_or_else(|| format!("unknown density function {name}"))?;
        let id = self.arena.parse(&json)?;
        self.refs.insert(name.to_owned(), id);
        Ok(id)
    }

    /// Optimises and compiles a function into a sampler.
    pub fn sampler(&mut self, id: DfId) -> Res<SamplerRef> {
        if let Some(s) = self.samplers.get(&id) {
            return Ok(s.clone());
        }
        let s = self.optimize_and_compile(id)?;
        self.samplers.insert(id, s.clone());
        Ok(s)
    }

    fn optimize_and_compile(&mut self, id: DfId) -> Res<SamplerRef> {
        let o = self.optimize(id)?;
        self.compile(o)
    }

    fn optimize(&mut self, id: DfId) -> Res<DfId> {
        let r = self.r1(id)?;
        self.slice_rule(7, r)
    }

    fn r1(&mut self, id: DfId) -> Res<DfId> {
        if let Some(r) = self.r1_memo.get(&id) {
            return Ok(*r);
        }
        let mut cur = id;
        while let Df::Ref(name) = self.arena.get(cur).clone() {
            cur = self.resolve(&name)?;
        }
        let out = if let Df::Cache(input) = self.arena.get(cur).clone() {
            let pid = self.prepare_cache(input)?;
            self.arena.mk(Df::Prepared(pid))
        } else {
            let kids = self.arena.children(cur);
            let mut mapped = Vec::with_capacity(kids.len());
            for k in kids {
                mapped.push(self.r1(k)?);
            }
            self.arena.with_children(cur, &mapped)
        };
        self.r1_memo.insert(id, out);
        Ok(out)
    }

    fn prepare_cache(&mut self, input: DfId) -> Res<u32> {
        if let Some(p) = self.prepared.get(&input) {
            return Ok(*p);
        }
        let pid = self.prepared_info.len() as u32;
        self.prepared_info.push(None);
        let optimized = self.optimize(input)?;
        let inner = self.compile(optimized)?;
        let axes = self.domain_axes(optimized)?;
        let sampler: SamplerRef = Arc::new(CachingSampler {
            id: pid as usize,
            input: inner,
        });
        self.prepared_info[pid as usize] = Some((axes, sampler));
        self.prepared.insert(input, pid);
        Ok(pid)
    }

    fn slice_rule(&mut self, parent: u8, id: DfId) -> Res<DfId> {
        if let Some(r) = self.slice_memo.get(&(parent, id)) {
            return Ok(*r);
        }
        let out = match self.arena.get(id) {
            Df::Constant(_) => id,
            _ => {
                let axes = self.domain_axes(id)?;
                let kids = self.arena.children(id);
                let child_parent = if parent == axes { parent } else { axes };
                let mut mapped = Vec::with_capacity(kids.len());
                for k in kids {
                    mapped.push(self.slice_rule(child_parent, k)?);
                }
                let new = self.arena.with_children(id, &mapped);
                if parent == axes {
                    new
                } else {
                    self.remove_axes(new, parent & !axes)
                }
            }
        };
        self.slice_memo.insert((parent, id), out);
        Ok(out)
    }

    fn remove_axes(&mut self, mut f: DfId, axes: u8) -> DfId {
        let mut existing = 0u8;
        let mut cur = f;
        while let Df::Slice(a, _, i) = self.arena.get(cur) {
            existing |= a.bit();
            cur = *i;
        }
        let filtered = axes & !existing;
        if filtered & 1 != 0 {
            f = self.arena.mk(Df::Slice(Axis::X, 0, f));
        }
        if filtered & 4 != 0 {
            f = self.arena.mk(Df::Slice(Axis::Z, 0, f));
        }
        if filtered & 2 != 0 {
            f = self.arena.mk(Df::Slice(Axis::Y, 0, f));
        }
        f
    }

    fn domain_axes(&mut self, id: DfId) -> Res<u8> {
        if let Some(a) = self.axes_memo.get(&id) {
            return Ok(*a);
        }
        let df = self.arena.get(id).clone();
        let kids_axes = |s: &mut Self, ids: &[DfId]| -> Res<u8> {
            let mut a = 0;
            for k in ids {
                a |= s.domain_axes(*k)?;
            }
            Ok(a)
        };
        let axes = match df {
            Df::Constant(_) | Df::Spline(Spline::Constant(_)) => 0,
            Df::Ref(name) => {
                let r = self.resolve(&name)?;
                self.domain_axes(r)?
            }
            Df::Noise {
                xz,
                y,
                shift_x,
                shift_y,
                shift_z,
                ..
            } => {
                let mut a = 7u8;
                if f64::from_bits(y) == 0.0 {
                    a &= !2;
                }
                if f64::from_bits(xz) == 0.0 {
                    a &= !5;
                }
                a | kids_axes(self, &[shift_x, shift_y, shift_z])?
            }
            Df::EndIslands => 5,
            Df::DistanceToPoint(..) => 7,
            Df::Gradient { axis, .. } => axis.bit(),
            Df::ShiftA(_) | Df::ShiftB(_) => 5,
            Df::Shift(_) => 7,
            Df::Slice(a, _, i) => self.domain_axes(i)? & !a.bit(),
            Df::FindTopSurface { density, upper, .. } => kids_axes(self, &[density, upper])? & !2,
            Df::OldBlendedNoise(_) | Df::Beardifier => 7,
            Df::BlendAlpha | Df::BlendOffset => 5,
            Df::Prepared(p) => self.prepared_info[p as usize]
                .as_ref()
                .map(|x| x.0)
                .ok_or("prepared cache not ready")?,
            _ => {
                let kids = self.arena.children(id);
                kids_axes(self, &kids)?
            }
        };
        self.axes_memo.insert(id, axes);
        Ok(axes)
    }

    fn is_const(&self, id: DfId) -> Option<f32> {
        match self.arena.get(id) {
            Df::Constant(b) => Some(f32::from_bits(*b)),
            _ => None,
        }
    }

    fn noise_instance(&mut self, name: &str) -> Res<Arc<dyn Noise>> {
        let stack = self.noise_stack(name)?;
        Ok(stack)
    }

    fn noise_stack(&mut self, name: &str) -> Res<Arc<NoiseStack>> {
        let name = full_name(name);
        if let Some(n) = self.noises.get(&*name) {
            return Ok(n.clone());
        }
        let params = match self.noise_params.get(&*name) {
            Some(p) => p.clone(),
            None => {
                let p = Arc::new(load_normal_noise(&name)?);
                self.noise_params.insert(name.to_string(), p.clone());
                p
            }
        };
        let stack = if &*name == NETHER_TEMPERATURE {
            params.create_for_legacy_nether_biome(&mut LegacyRandomSource::new(self.seed))
        } else if &*name == NETHER_VEGETATION {
            params.create_for_legacy_nether_biome(&mut LegacyRandomSource::new(self.seed + 1))
        } else {
            let mut r = self.factory.from_hash_of(&name);
            params.create(&mut r)
        };
        let stack = Arc::new(stack);
        self.noises.insert(name.to_string(), stack.clone());
        Ok(stack)
    }

    /// The named noise instance of this random state without the legacy nether special cases.
    pub fn noise(&mut self, name: &str) -> Res<Arc<NoiseStack>> {
        let name = full_name(name);
        let params = match self.noise_params.get(&*name) {
            Some(p) => p.clone(),
            None => {
                let p = Arc::new(load_normal_noise(&name)?);
                self.noise_params.insert(name.to_string(), p.clone());
                p
            }
        };
        let mut r = self.factory.from_hash_of(&name);
        Ok(Arc::new(params.create(&mut r)))
    }

    fn compile(&mut self, id: DfId) -> Res<SamplerRef> {
        if let Some(s) = self.compiled.get(&id) {
            return Ok(s.clone());
        }
        let s = self.compile_uncached(id)?;
        self.compiled.insert(id, s.clone());
        Ok(s)
    }

    fn compile_uncached(&mut self, id: DfId) -> Res<SamplerRef> {
        let df = self.arena.get(id).clone();
        Ok(match df {
            Df::Constant(b) => Arc::new(ConstantSampler(f32::from_bits(b))),
            Df::Ref(name) => {
                let r = self.resolve(&name)?;
                self.compile(r)?
            }
            Df::Noise {
                noise,
                xz,
                y,
                shift_x,
                shift_y,
                shift_z,
            } => {
                let n = self.noise_instance(&noise)?;
                let xz = f64::from_bits(xz);
                let y = f64::from_bits(y);
                let zero = |s: &Self, i: DfId| matches!(s.arena.get(i), Df::Constant(0));
                if zero(self, shift_x) && zero(self, shift_y) && zero(self, shift_z) {
                    Arc::new(NoiseSampler { noise: n, xz, y })
                } else {
                    let sx = self.compile(shift_x)?;
                    let sz = self.compile(shift_z)?;
                    let sy = if zero(self, shift_y) {
                        None
                    } else {
                        Some(self.compile(shift_y)?)
                    };
                    Arc::new(ShiftedNoiseSampler {
                        shift_x: sx,
                        shift_y: sy,
                        shift_z: sz,
                        noise: n,
                        xz,
                        y,
                    })
                }
            }
            Df::EndIslands => {
                let mut r = LegacyRandomSource::new(self.seed);
                r.consume_count(17292);
                Arc::new(EndIslandSampler {
                    noise: SimplexNoise::with_offset(&mut r, true),
                })
            }
            Df::DistanceToPoint(p, metric) => Arc::new(DistanceSampler { p, metric }),
            Df::Gradient {
                axis,
                tiling,
                from,
                to,
                from_value,
                to_value,
            } => {
                let [min_y, height, sea_level] = self.anchors;
                let from = from.resolve(min_y, height, sea_level);
                let mut to = to.resolve(min_y, height, sea_level);
                if from == to {
                    to = from.wrapping_add(1);
                }
                let range = to.wrapping_sub(from);
                let from_value = f32::from_bits(from_value);
                let to_value = f32::from_bits(to_value);
                Arc::new(GradientSampler {
                    axis,
                    tiling,
                    from,
                    min: from.min(to),
                    max: from.max(to),
                    range,
                    from_value,
                    factor: (to_value - from_value) / range as f32,
                })
            }
            Df::ShiftA(n) => {
                let noise = self.noise_instance(&n)?;
                Arc::new(ConstBinarySampler {
                    op: ConstBin::Mul,
                    input: Arc::new(NoiseSampler {
                        noise,
                        xz: 0.25,
                        y: 0.0,
                    }),
                    c: 4.0,
                })
            }
            Df::Shift(n) => {
                let noise = self.noise_instance(&n)?;
                Arc::new(ConstBinarySampler {
                    op: ConstBin::Mul,
                    input: Arc::new(NoiseSampler {
                        noise,
                        xz: 0.25,
                        y: 0.25,
                    }),
                    c: 4.0,
                })
            }
            Df::ShiftB(n) => Arc::new(ShiftBSampler {
                noise: self.noise_instance(&n)?,
            }),
            Df::Unary(kind, input) => {
                let i = self.compile(input)?;
                unary_sampler(kind, i)
            }
            Df::Round(kind, input, multiple) => {
                let i = self.compile(input)?;
                let multiple = if self.is_const(multiple) == Some(1.0) {
                    None
                } else {
                    Some(self.compile(multiple)?)
                };
                Arc::new(RoundSampler {
                    kind,
                    input: i,
                    multiple,
                })
            }
            Df::Binary(op, l, r) => self.compile_binary(op, l, r)?,
            Df::Pow(base, exponent) => {
                let b = self.compile(base)?;
                let e = self.compile(exponent)?;
                if let Some(bv) = self.is_const(base) {
                    let bd = bv as f64;
                    map_unary(e, move |x| bd.powf(x as f64) as f32)
                } else if let Some(ev) = self.is_const(exponent) {
                    compile_const_exponent(b, ev)
                } else {
                    Arc::new(PowSampler {
                        base: b,
                        exponent: e,
                    })
                }
            }
            Df::Spline(s) => self.compile_spline(&s)?,
            Df::Lerp(a, f, s) => {
                let alpha = self.compile(a)?;
                let first = self.compile(f)?;
                let second = self.compile(s)?;
                if let Some(c) = self.is_const(f) {
                    Arc::new(LerpSampler {
                        alpha,
                        first: None,
                        first_c: c,
                        second: Some(second),
                        second_c: 0.0,
                    })
                } else if let Some(c) = self.is_const(s) {
                    Arc::new(LerpSampler {
                        alpha,
                        first: Some(first),
                        first_c: 0.0,
                        second: None,
                        second_c: c,
                    })
                } else {
                    Arc::new(LerpSampler {
                        alpha,
                        first: Some(first),
                        first_c: 0.0,
                        second: Some(second),
                        second_c: 0.0,
                    })
                }
            }
            Df::Clamp(input, min, max) => Arc::new(ClampSampler {
                input: self.compile(input)?,
                min: f32::from_bits(min),
                max: f32::from_bits(max),
            }),
            Df::RangeChoice {
                input,
                min,
                max,
                in_range,
                out_range,
            } => {
                let i = self.compile(input)?;
                let (min, max) = (f32::from_bits(min), f32::from_bits(max));
                match (self.is_const(in_range), self.is_const(out_range)) {
                    (Some(a), Some(b)) => Arc::new(RangeChoiceSampler {
                        input: i,
                        min,
                        max,
                        in_range: None,
                        in_c: a,
                        out_range: None,
                        out_c: b,
                    }),
                    _ => Arc::new(RangeChoiceSampler {
                        input: i,
                        min,
                        max,
                        in_range: Some(self.compile(in_range)?),
                        in_c: 0.0,
                        out_range: Some(self.compile(out_range)?),
                        out_c: 0.0,
                    }),
                }
            }
            Df::IntervalSelect {
                input,
                thresholds,
                functions,
            } => {
                let i = self.compile(input)?;
                let mut samplers = Vec::new();
                for f in functions {
                    samplers.push(self.compile(f)?);
                }
                Arc::new(IntervalSelectSampler {
                    input: i,
                    thresholds: thresholds.into_iter().map(f32::from_bits).collect(),
                    samplers,
                })
            }
            Df::Cache(_) => {
                return Err("Cannot compile cache before it has been deduplicated".into());
            }
            Df::Prepared(p) => self.prepared_info[p as usize]
                .as_ref()
                .map(|x| x.1.clone())
                .ok_or("prepared cache not ready")?,
            Df::BlendDensity(input) => Arc::new(crate::blending::BlendDensitySampler {
                input: self.compile(input)?,
            }),
            Df::Upscale(input, axes) => upscale_sampler(self.compile(input)?, axes),
            Df::DomainWarp(input, x, y, z) => {
                let inner = self.compile(input)?;
                match (self.is_const(x), self.is_const(y), self.is_const(z)) {
                    (Some(a), Some(b), Some(c)) => Arc::new(ConstWarpSampler {
                        input: inner,
                        offset: [a as i32, b as i32, c as i32],
                    }),
                    _ => {
                        let offset_x = self.compile(x)?;
                        let offset_z = self.compile(z)?;
                        let offset_y = if self.domain_axes(input)? & 2 == 0 {
                            None
                        } else {
                            Some(self.compile(y)?)
                        };
                        Arc::new(WarpSampler {
                            input: inner,
                            offset_x,
                            offset_y,
                            offset_z,
                        })
                    }
                }
            }
            Df::Slice(axis, coordinate, input) => {
                let nested = match self.arena.get(input).clone() {
                    Df::Slice(ia, ic, inner)
                        if (axis == Axis::X && ia == Axis::Z)
                            || (axis == Axis::Z && ia == Axis::X) =>
                    {
                        Some((ia, ic, inner))
                    }
                    _ => None,
                };
                if let Some((_, ic, inner)) = nested {
                    let (x, z) = if axis == Axis::X {
                        (coordinate, ic)
                    } else {
                        (ic, coordinate)
                    };
                    Arc::new(SliceXz {
                        input: self.compile(inner)?,
                        x,
                        z,
                    })
                } else {
                    let i = self.compile(input)?;
                    match axis {
                        Axis::X => Arc::new(SliceX {
                            input: i,
                            x: coordinate,
                        }),
                        Axis::Y => Arc::new(SliceY {
                            input: i,
                            y: coordinate,
                        }),
                        Axis::Z => Arc::new(SliceZ {
                            input: i,
                            z: coordinate,
                        }),
                    }
                }
            }
            Df::FindTopSurface {
                density,
                upper,
                lower,
                cell_height,
            } => {
                let inner: SamplerRef = Arc::new(FindTopSurfaceSampler {
                    density: self.compile(density)?,
                    upper: self.compile(upper)?,
                    lower,
                    cell_height,
                });
                Arc::new(SliceY { input: inner, y: 0 })
            }
            Df::OldBlendedNoise(p) => self.compile_blended(p.map(f64::from_bits))?,
            Df::BlendAlpha => Arc::new(ContextBound {
                key: ContextKey::BlendAlpha,
                fallback: 1.0,
            }),
            Df::BlendOffset => Arc::new(ContextBound {
                key: ContextKey::BlendOffset,
                fallback: 0.0,
            }),
            Df::Beardifier => Arc::new(ContextBound {
                key: ContextKey::Beardifier,
                fallback: 0.0,
            }),
        })
    }

    fn compile_blended(&mut self, p: [f64; 5]) -> Res<SamplerRef> {
        let mut random: Random = if self.legacy {
            Random::Legacy(LegacyRandomSource::new(self.seed))
        } else {
            self.factory.from_hash_of("minecraft:terrain")
        };
        Ok(blended_noise_sampler(&mut random, p))
    }

    fn compile_binary(&mut self, op: BinaryKind, l: DfId, r: DfId) -> Res<SamplerRef> {
        let left = self.compile(l)?;
        let right = self.compile(r)?;
        let lc = self.is_const(l);
        let rc = self.is_const(r);
        let cb = |op: ConstBin, input: SamplerRef, c: f32| -> SamplerRef {
            Arc::new(ConstBinarySampler { op, input, c })
        };
        Ok(match op {
            BinaryKind::Add => match (lc, rc) {
                (Some(c), _) => cb(ConstBin::Add, right, c),
                (_, Some(c)) => cb(ConstBin::Add, left, c),
                _ => bin(Bin::Add, left, right),
            },
            BinaryKind::Sub => match (lc, rc) {
                (Some(c), _) => cb(ConstBin::SubFrom, right, c),
                (_, Some(c)) => cb(ConstBin::Add, left, -c),
                _ => bin(Bin::Sub, left, right),
            },
            BinaryKind::Mul => match (lc, rc) {
                (Some(c), _) => cb(ConstBin::Mul, right, c),
                (_, Some(c)) => cb(ConstBin::Mul, left, c),
                _ => bin(Bin::Mul, left, right),
            },
            BinaryKind::Div => match (lc, rc) {
                (Some(c), _) => cb(ConstBin::DivFrom, right, c),
                (_, Some(c)) => cb(ConstBin::Mul, left, 1.0 / c),
                _ => bin(Bin::Div, left, right),
            },
            BinaryKind::Min => match (lc, rc) {
                (Some(c), _) => cb(ConstBin::Min, right, c),
                (_, Some(c)) => cb(ConstBin::Min, left, c),
                _ => bin(Bin::Min, left, right),
            },
            BinaryKind::Max => match (lc, rc) {
                (Some(c), _) => cb(ConstBin::Max, right, c),
                (_, Some(c)) => cb(ConstBin::Max, left, c),
                _ => bin(Bin::Max, left, right),
            },
        })
    }

    fn compile_spline(&mut self, s: &Spline) -> Res<SamplerRef> {
        let mut index: HashMap<DfId, usize> = HashMap::new();
        let mut samplers: Vec<SamplerRef> = Vec::new();
        let spline = self.compile_spline_node(s, &mut index, &mut samplers)?;
        Ok(Arc::new(SplineSampler { samplers, spline }))
    }

    fn compile_spline_node(
        &mut self,
        s: &Spline,
        index: &mut HashMap<DfId, usize>,
        samplers: &mut Vec<SamplerRef>,
    ) -> Res<CSpline> {
        Ok(match s {
            Spline::Constant(b) => CSpline::Constant(f32::from_bits(*b)),
            Spline::Multipoint {
                coordinate,
                locations,
                derivatives,
                values,
            } => {
                let idx = match index.get(coordinate) {
                    Some(i) => *i,
                    None => {
                        let i = samplers.len();
                        samplers.push(self.compile(*coordinate)?);
                        index.insert(*coordinate, i);
                        i
                    }
                };
                let mut vals = Vec::new();
                for v in values {
                    vals.push(self.compile_spline_node(v, index, samplers)?);
                }
                CSpline::Multipoint {
                    coordinate: idx,
                    locations: locations.iter().map(|b| f32::from_bits(*b)).collect(),
                    derivatives: derivatives.iter().map(|b| f32::from_bits(*b)).collect(),
                    values: vals,
                }
            }
        })
    }
}

fn bin(op: Bin, left: SamplerRef, right: SamplerRef) -> SamplerRef {
    Arc::new(BinarySampler { op, left, right })
}

fn unary_sampler(kind: UnaryKind, i: SamplerRef) -> SamplerRef {
    match kind {
        UnaryKind::Abs => map_unary(i, f32::abs),
        UnaryKind::Square => map_unary(i, |x| x * x),
        UnaryKind::Cube => map_unary(i, |x| x * x * x),
        UnaryKind::Sqrt => map_unary(i, |x| x.sqrt()),
        UnaryKind::HalfNegative => map_unary(i, |x| if x > 0.0 { x } else { x * 0.5 }),
        UnaryKind::QuarterNegative => map_unary(i, |x| if x > 0.0 { x } else { x * 0.25 }),
        UnaryKind::Reciprocal => map_unary(i, |x| 1.0 / x),
        UnaryKind::Negate => map_unary(i, |x| -x),
        UnaryKind::Squeeze => map_unary(i, |x| {
            let c = clamp_f32(x, -1.0, 1.0);
            c / 2.0 - c * c * c / 24.0
        }),
        UnaryKind::Log => map_unary(i, |x| (x as f64).ln() as f32),
        UnaryKind::Sign => map_unary(i, signum_f),
    }
}

fn compile_const_exponent(base: SamplerRef, exponent: f32) -> SamplerRef {
    let abs = exponent.abs();
    let special: SamplerRef = if abs == 0.5 {
        map_unary(base, |x| x.sqrt())
    } else if abs == 1.0 {
        base
    } else if abs == 2.0 {
        map_unary(base, |x| x * x)
    } else if abs == 3.0 {
        map_unary(base, |x| x * x * x)
    } else {
        let e = exponent as f64;
        return map_unary(base, move |x| (x as f64).powf(e) as f32);
    };
    if exponent >= 0.0 {
        special
    } else {
        map_unary(special, |x| 1.0 / x)
    }
}

/// Sampler of the old blended terrain noise. Parameters are xz scale, y scale, xz factor, y factor and smear multiplier.
pub fn blended_noise_sampler<R: RandomSource>(random: &mut R, p: [f64; 5]) -> SamplerRef {
    let [xz_scale, y_scale, xz_factor, y_factor, smear] = p;
    let (min_l, max_l, main) = blended_fbm_set(random, y_scale, y_factor, smear);
    let xz_mult = 684.412 * xz_scale;
    let y_mult = 684.412 * y_scale;
    let min_s: SamplerRef = Arc::new(NoiseSampler {
        noise: Arc::new(min_l),
        xz: xz_mult,
        y: y_mult,
    });
    let max_s: SamplerRef = Arc::new(NoiseSampler {
        noise: Arc::new(max_l),
        xz: xz_mult,
        y: y_mult,
    });
    let main_s: SamplerRef = Arc::new(NoiseSampler {
        noise: Arc::new(main),
        xz: xz_mult / xz_factor,
        y: y_mult / y_factor,
    });
    let choice: SamplerRef = Arc::new(ClampSampler {
        input: Arc::new(ConstBinarySampler {
            op: ConstBin::Add,
            input: main_s,
            c: 0.5,
        }),
        min: 0.0,
        max: 1.0,
    });
    Arc::new(LerpSampler {
        alpha: choice,
        first: Some(min_s),
        first_c: 0.0,
        second: Some(max_s),
        second_c: 0.0,
    })
}
