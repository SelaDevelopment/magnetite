use super::upscale::{UpscaleAxis, UpscaleMode};
use crate::math::f32_of;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// A coordinate axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Axis {
    /// X axis.
    X,
    /// Y axis.
    Y,
    /// Z axis.
    Z,
}

impl Axis {
    /// Axis bit used in domain masks.
    pub fn bit(self) -> u8 {
        match self {
            Axis::X => 1,
            Axis::Y => 2,
            Axis::Z => 4,
        }
    }

    /// Picks the matching coordinate.
    pub fn choose(self, x: i32, y: i32, z: i32) -> i32 {
        match self {
            Axis::X => x,
            Axis::Y => y,
            Axis::Z => z,
        }
    }
}

/// Distance measure of the distance to point function.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Metric {
    /// Euclidean distance.
    Euclidean,
    /// Squared euclidean distance.
    EuclideanSquared,
    /// Manhattan distance.
    Manhattan,
    /// Chebyshev distance.
    Chebyshev,
}

impl Metric {
    /// Distance for a delta.
    pub fn compute(self, dx: f32, dy: f32, dz: f32) -> f32 {
        match self {
            Metric::Euclidean => (dx * dx + dy * dy + dz * dz).sqrt(),
            Metric::EuclideanSquared => dx * dx + dy * dy + dz * dz,
            Metric::Manhattan => dx.abs() + dy.abs() + dz.abs(),
            Metric::Chebyshev => crate::math::jmax(crate::math::jmax(dx.abs(), dy.abs()), dz.abs()),
        }
    }
}

/// How a gradient repeats outside its range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tiling {
    /// Clamp to the end values.
    ClampToEdge,
    Repeat,
    /// Repeat mirrored.
    MirroredRepeat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum UnaryKind {
    Abs,
    Square,
    Cube,
    Sqrt,
    HalfNegative,
    QuarterNegative,
    Reciprocal,
    Negate,
    Squeeze,
    Log,
    Sign,
}

pub(crate) use super::samplers::{Bin as BinaryKind, RoundKind};

/// A gradient end, either a plain coordinate or a vertical anchor resolved at compile time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Coord {
    Absolute(i32),
    AboveBottom(i32),
    BelowTop(i32),
    SeaLevel(i32),
}

impl Coord {
    /// The coordinate for a height range and sea level.
    pub fn resolve(self, min_y: i32, height: i32, sea_level: i32) -> i32 {
        match self {
            Coord::Absolute(v) => v,
            Coord::AboveBottom(v) => min_y.wrapping_add(v),
            Coord::BelowTop(v) => min_y.wrapping_add(height).wrapping_sub(1).wrapping_sub(v),
            Coord::SeaLevel(v) => sea_level.wrapping_add(v),
        }
    }
}

/// Index of a density function node in an arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DfId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Spline {
    Constant(u32),
    Multipoint {
        coordinate: DfId,
        locations: Vec<u32>,
        derivatives: Vec<u32>,
        values: Vec<Spline>,
    },
}

impl Spline {
    pub fn coordinates(&self, out: &mut Vec<DfId>) {
        if let Spline::Multipoint {
            coordinate, values, ..
        } = self
        {
            out.push(*coordinate);
            for v in values {
                v.coordinates(out);
            }
        }
    }

    pub fn map_coordinates(&self, it: &mut std::slice::Iter<'_, DfId>) -> Spline {
        match self {
            Spline::Constant(c) => Spline::Constant(*c),
            Spline::Multipoint {
                locations,
                derivatives,
                values,
                ..
            } => {
                let coordinate = *it.next().expect("coordinate");
                Spline::Multipoint {
                    coordinate,
                    locations: locations.clone(),
                    derivatives: derivatives.clone(),
                    values: values.iter().map(|v| v.map_coordinates(it)).collect(),
                }
            }
        }
    }
}

/// A density function node. Children are arena ids so structurally equal nodes share an id.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Df {
    Constant(u32),
    Ref(Arc<str>),
    Noise {
        noise: Arc<str>,
        xz: u64,
        y: u64,
        shift_x: DfId,
        shift_y: DfId,
        shift_z: DfId,
    },
    EndIslands,
    DistanceToPoint([i32; 3], Metric),
    Gradient {
        axis: Axis,
        tiling: Tiling,
        from: Coord,
        to: Coord,
        from_value: u32,
        to_value: u32,
    },
    ShiftA(Arc<str>),
    ShiftB(Arc<str>),
    Shift(Arc<str>),
    Unary(UnaryKind, DfId),
    Round(RoundKind, DfId, DfId),
    Binary(BinaryKind, DfId, DfId),
    Pow(DfId, DfId),
    Spline(Spline),
    Lerp(DfId, DfId, DfId),
    Clamp(DfId, u32, u32),
    RangeChoice {
        input: DfId,
        min: u32,
        max: u32,
        in_range: DfId,
        out_range: DfId,
    },
    IntervalSelect {
        input: DfId,
        thresholds: Vec<u32>,
        functions: Vec<DfId>,
    },
    Cache(DfId),
    BlendDensity(DfId),
    Upscale(DfId, [UpscaleAxis; 3]),
    DomainWarp(DfId, DfId, DfId, DfId),
    Slice(Axis, i32, DfId),
    FindTopSurface {
        density: DfId,
        upper: DfId,
        lower: i32,
        cell_height: i32,
    },
    OldBlendedNoise([u64; 5]),
    BlendAlpha,
    BlendOffset,
    Beardifier,
    Prepared(u32),
}

/// Hash consing store of density function nodes.
#[derive(Default)]
pub(crate) struct Arena {
    nodes: Vec<Df>,
    index: HashMap<Df, DfId>,
}

type Res<T> = Result<T, String>;

fn field<'a>(o: &'a serde_json::Map<String, Value>, name: &str) -> Res<&'a Value> {
    o.get(name).ok_or_else(|| format!("missing field {name}"))
}

fn num_f32(v: &Value) -> Res<f32> {
    v.as_f64()
        .map(f32_of)
        .ok_or_else(|| format!("expected number, got {v}"))
}

fn num_f64(v: &Value) -> Res<f64> {
    v.as_f64()
        .ok_or_else(|| format!("expected number, got {v}"))
}

fn num_i32(v: &Value) -> Res<i32> {
    v.as_i64()
        .map(|x| x as i32)
        .ok_or_else(|| format!("expected int, got {v}"))
}

fn parse_coord(v: &Value) -> Res<Coord> {
    if let Some(n) = v.as_i64() {
        return Ok(Coord::Absolute(n as i32));
    }
    let o = v
        .as_object()
        .ok_or_else(|| format!("bad gradient coordinate {v}"))?;
    let get = |k: &str| o.get(k).and_then(Value::as_i64).map(|n| n as i32);
    if let Some(n) = get("absolute") {
        Ok(Coord::Absolute(n))
    } else if let Some(n) = get("above_bottom") {
        Ok(Coord::AboveBottom(n))
    } else if let Some(n) = get("below_top") {
        Ok(Coord::BelowTop(n))
    } else if let Some(n) = get("relative_to_sea_level") {
        Ok(Coord::SeaLevel(n))
    } else {
        Err(format!("bad vertical anchor {v}"))
    }
}

fn parse_upscale_axis(v: &Value) -> Res<UpscaleAxis> {
    let o = v.as_object().ok_or("upscale axis must be an object")?;
    let mode = field(o, "mode")?
        .as_str()
        .and_then(|m| UpscaleMode::parse(m.strip_prefix("minecraft:").unwrap_or(m)))
        .ok_or("bad upscale mode")?;
    let cell = num_i32(field(o, "cell_size")?)?;
    if !(1..=64).contains(&cell) {
        return Err(format!("upscale cell_size {cell} outside 1 to 64"));
    }
    Ok(UpscaleAxis { mode, cell })
}

fn parse_axis(v: &Value) -> Res<Axis> {
    match v.as_str() {
        Some("x") => Ok(Axis::X),
        Some("y") => Ok(Axis::Y),
        Some("z") => Ok(Axis::Z),
        _ => Err(format!("bad axis {v}")),
    }
}

/// Normalizes an identifier to carry the default namespace.
pub(crate) fn full_name(s: &str) -> Arc<str> {
    if s.contains(':') {
        Arc::from(s)
    } else {
        Arc::from(format!("minecraft:{s}"))
    }
}

impl Arena {
    pub fn get(&self, id: DfId) -> &Df {
        &self.nodes[id.0 as usize]
    }

    pub fn mk(&mut self, df: Df) -> DfId {
        if let Some(id) = self.index.get(&df) {
            return *id;
        }
        let id = DfId(self.nodes.len() as u32);
        self.nodes.push(df.clone());
        self.index.insert(df, id);
        id
    }

    pub fn constant(&mut self, v: f32) -> DfId {
        self.mk(Df::Constant(v.to_bits()))
    }

    /// Parses a density function from JSON.
    pub fn parse(&mut self, v: &Value) -> Res<DfId> {
        match v {
            Value::Number(_) => Ok(self.constant(num_f32(v)?)),
            Value::String(s) => Ok(self.mk(Df::Ref(full_name(s)))),
            Value::Object(o) => self.parse_object(o),
            _ => Err(format!("bad density function {v}")),
        }
    }

    fn opt(&mut self, o: &serde_json::Map<String, Value>, name: &str, default: f32) -> Res<DfId> {
        match o.get(name) {
            Some(v) => self.parse(v),
            None => Ok(self.constant(default)),
        }
    }

    fn parse_object(&mut self, o: &serde_json::Map<String, Value>) -> Res<DfId> {
        let ty = field(o, "type")?.as_str().ok_or("type must be a string")?;
        let ty = ty.strip_prefix("minecraft:").unwrap_or(ty);
        let noise_name = |o: &serde_json::Map<String, Value>| -> Res<Arc<str>> {
            Ok(full_name(
                field(o, "noise")?.as_str().ok_or("noise must be a name")?,
            ))
        };
        let unary = |k: UnaryKind, s: &mut Self| -> Res<DfId> {
            let i = s.parse(field(o, "input")?)?;
            Ok(s.mk(Df::Unary(k, i)))
        };
        let round = |k: RoundKind, s: &mut Self| -> Res<DfId> {
            let i = s.parse(field(o, "input")?)?;
            let m = s.opt(o, "multiple", 1.0)?;
            Ok(s.mk(Df::Round(k, i, m)))
        };
        let binary = |k: BinaryKind, s: &mut Self| -> Res<DfId> {
            let l = s.parse(field(o, "left")?)?;
            let r = s.parse(field(o, "right")?)?;
            Ok(s.mk(Df::Binary(k, l, r)))
        };
        let df = match ty {
            "constant" => Df::Constant(num_f32(field(o, "value")?)?.to_bits()),
            "noise" => {
                let noise = noise_name(o)?;
                let xz = num_f64(field(o, "xz_scale")?)?.to_bits();
                let y = num_f64(field(o, "y_scale")?)?.to_bits();
                let shift_x = self.opt(o, "shift_x", 0.0)?;
                let shift_y = self.opt(o, "shift_y", 0.0)?;
                let shift_z = self.opt(o, "shift_z", 0.0)?;
                Df::Noise {
                    noise,
                    xz,
                    y,
                    shift_x,
                    shift_y,
                    shift_z,
                }
            }
            "end_outer_islands" => Df::EndIslands,
            "distance_to_point" => {
                let p = field(o, "point")?
                    .as_array()
                    .ok_or("point must be an array")?;
                if p.len() != 3 {
                    return Err("point needs three ints".into());
                }
                let metric = match field(o, "metric")?.as_str() {
                    Some("euclidean") => Metric::Euclidean,
                    Some("euclidean_squared") => Metric::EuclideanSquared,
                    Some("manhattan") => Metric::Manhattan,
                    Some("chebyshev") => Metric::Chebyshev,
                    m => return Err(format!("bad metric {m:?}")),
                };
                Df::DistanceToPoint([num_i32(&p[0])?, num_i32(&p[1])?, num_i32(&p[2])?], metric)
            }
            "gradient" => {
                let tiling = match o.get("tiling").and_then(|t| t.as_str()) {
                    None | Some("clamp_to_edge") => Tiling::ClampToEdge,
                    Some("repeat") => Tiling::Repeat,
                    Some("mirrored_repeat") => Tiling::MirroredRepeat,
                    t => return Err(format!("bad tiling {t:?}")),
                };
                Df::Gradient {
                    axis: parse_axis(field(o, "axis")?)?,
                    tiling,
                    from: parse_coord(field(o, "from_coordinate")?)?,
                    to: parse_coord(field(o, "to_coordinate")?)?,
                    from_value: num_f32(field(o, "from_value")?)?.to_bits(),
                    to_value: num_f32(field(o, "to_value")?)?.to_bits(),
                }
            }
            "shift_a" => Df::ShiftA(noise_name(o)?),
            "shift_b" => Df::ShiftB(noise_name(o)?),
            "shift" => Df::Shift(noise_name(o)?),
            "abs" => return unary(UnaryKind::Abs, self),
            "square" => return unary(UnaryKind::Square, self),
            "cube" => return unary(UnaryKind::Cube, self),
            "sqrt" => return unary(UnaryKind::Sqrt, self),
            "half_negative" => return unary(UnaryKind::HalfNegative, self),
            "quarter_negative" => return unary(UnaryKind::QuarterNegative, self),
            "reciprocal" => return unary(UnaryKind::Reciprocal, self),
            "negate" => return unary(UnaryKind::Negate, self),
            "squeeze" => return unary(UnaryKind::Squeeze, self),
            "log" => return unary(UnaryKind::Log, self),
            "sign" => return unary(UnaryKind::Sign, self),
            "floor" => return round(RoundKind::Floor, self),
            "round" => return round(RoundKind::Round, self),
            "ceil" => return round(RoundKind::Ceil, self),
            "truncate" => return round(RoundKind::Truncate, self),
            "add" => return binary(BinaryKind::Add, self),
            "sub" => return binary(BinaryKind::Sub, self),
            "mul" => return binary(BinaryKind::Mul, self),
            "div" => return binary(BinaryKind::Div, self),
            "min" => return binary(BinaryKind::Min, self),
            "max" => return binary(BinaryKind::Max, self),
            "pow" => {
                let b = self.parse(field(o, "base")?)?;
                let e = self.parse(field(o, "exponent")?)?;
                Df::Pow(b, e)
            }
            "spline" => Df::Spline(self.parse_spline(field(o, "spline")?)?),
            "lerp" => {
                let a = self.parse(field(o, "alpha")?)?;
                let f = self.parse(field(o, "first")?)?;
                let s = self.parse(field(o, "second")?)?;
                Df::Lerp(a, f, s)
            }
            "clamp" => {
                let i = self.parse(field(o, "input")?)?;
                Df::Clamp(
                    i,
                    num_f32(field(o, "min")?)?.to_bits(),
                    num_f32(field(o, "max")?)?.to_bits(),
                )
            }
            "range_choice" => {
                let input = self.parse(field(o, "input")?)?;
                let in_range = self.parse(field(o, "when_in_range")?)?;
                let out_range = self.parse(field(o, "when_out_of_range")?)?;
                Df::RangeChoice {
                    input,
                    min: num_f32(field(o, "min_inclusive")?)?.to_bits(),
                    max: num_f32(field(o, "max_exclusive")?)?.to_bits(),
                    in_range,
                    out_range,
                }
            }
            "interval_select" => {
                let input = self.parse(field(o, "input")?)?;
                let thresholds = field(o, "thresholds")?
                    .as_array()
                    .ok_or("thresholds must be an array")?
                    .iter()
                    .map(|t| num_f32(t).map(f32::to_bits))
                    .collect::<Res<Vec<_>>>()?;
                let mut functions = Vec::new();
                for f in field(o, "functions")?
                    .as_array()
                    .ok_or("functions must be an array")?
                {
                    functions.push(self.parse(f)?);
                }
                Df::IntervalSelect {
                    input,
                    thresholds,
                    functions,
                }
            }
            "cache" => Df::Cache(self.parse(field(o, "input")?)?),
            "blend_density" => Df::BlendDensity(self.parse(field(o, "input")?)?),
            "upscale" => {
                let i = self.parse(field(o, "input")?)?;
                Df::Upscale(
                    i,
                    [
                        parse_upscale_axis(field(o, "x")?)?,
                        parse_upscale_axis(field(o, "y")?)?,
                        parse_upscale_axis(field(o, "z")?)?,
                    ],
                )
            }
            "domain_warp" => {
                let i = self.parse(field(o, "input")?)?;
                let x = self.opt(o, "offset_x", 0.0)?;
                let y = self.opt(o, "offset_y", 0.0)?;
                let z = self.opt(o, "offset_z", 0.0)?;
                let zero = self.constant(0.0);
                if x == zero && y == zero && z == zero {
                    return Err("domain_warp needs at least one offset".into());
                }
                Df::DomainWarp(i, x, y, z)
            }
            "slice" => {
                let i = self.parse(field(o, "input")?)?;
                Df::Slice(
                    parse_axis(field(o, "axis")?)?,
                    num_i32(field(o, "coordinate")?)?,
                    i,
                )
            }
            "find_top_surface" => {
                let density = self.parse(field(o, "density")?)?;
                let upper = self.parse(field(o, "upper_bound")?)?;
                Df::FindTopSurface {
                    density,
                    upper,
                    lower: num_i32(field(o, "lower_bound")?)?,
                    cell_height: num_i32(field(o, "cell_height")?)?,
                }
            }
            "old_blended_noise" => Df::OldBlendedNoise([
                num_f64(field(o, "xz_scale")?)?.to_bits(),
                num_f64(field(o, "y_scale")?)?.to_bits(),
                num_f64(field(o, "xz_factor")?)?.to_bits(),
                num_f64(field(o, "y_factor")?)?.to_bits(),
                num_f64(field(o, "smear_scale_multiplier")?)?.to_bits(),
            ]),
            "blend_alpha" => Df::BlendAlpha,
            "blend_offset" => Df::BlendOffset,
            "beardifier" => Df::Beardifier,
            other => return Err(format!("unknown density function type {other}")),
        };
        Ok(self.mk(df))
    }

    fn parse_spline(&mut self, v: &Value) -> Res<Spline> {
        if v.is_number() {
            return Ok(Spline::Constant(num_f32(v)?.to_bits()));
        }
        let o = v.as_object().ok_or("spline must be a number or object")?;
        let coordinate = self.parse(field(o, "coordinate")?)?;
        let mut locations = Vec::new();
        let mut derivatives = Vec::new();
        let mut values = Vec::new();
        for p in field(o, "points")?
            .as_array()
            .ok_or("points must be an array")?
        {
            let po = p.as_object().ok_or("point must be an object")?;
            locations.push(num_f32(field(po, "location")?)?.to_bits());
            derivatives.push(num_f32(field(po, "derivative")?)?.to_bits());
            values.push(self.parse_spline(field(po, "value")?)?);
        }
        if locations.is_empty() {
            return Err("spline without points".into());
        }
        Ok(Spline::Multipoint {
            coordinate,
            locations,
            derivatives,
            values,
        })
    }

    /// Child functions in a fixed order.
    pub fn children(&self, id: DfId) -> Vec<DfId> {
        match self.get(id) {
            Df::Noise {
                shift_x,
                shift_y,
                shift_z,
                ..
            } => vec![*shift_x, *shift_y, *shift_z],
            Df::Unary(_, i)
            | Df::Clamp(i, _, _)
            | Df::Cache(i)
            | Df::BlendDensity(i)
            | Df::Upscale(i, _)
            | Df::Slice(_, _, i) => vec![*i],
            Df::DomainWarp(i, x, y, z) => vec![*i, *x, *y, *z],
            Df::Round(_, a, b) | Df::Binary(_, a, b) | Df::Pow(a, b) => vec![*a, *b],
            Df::Spline(s) => {
                let mut out = Vec::new();
                s.coordinates(&mut out);
                out
            }
            Df::Lerp(a, b, c) => vec![*a, *b, *c],
            Df::RangeChoice {
                input,
                in_range,
                out_range,
                ..
            } => vec![*input, *in_range, *out_range],
            Df::IntervalSelect {
                input, functions, ..
            } => {
                let mut v = vec![*input];
                v.extend(functions);
                v
            }
            Df::FindTopSurface { density, upper, .. } => vec![*density, *upper],
            _ => Vec::new(),
        }
    }

    /// Rebuilds a node with replaced children, in the order of children.
    pub fn with_children(&mut self, id: DfId, c: &[DfId]) -> DfId {
        let df = match self.get(id).clone() {
            Df::Noise { noise, xz, y, .. } => Df::Noise {
                noise,
                xz,
                y,
                shift_x: c[0],
                shift_y: c[1],
                shift_z: c[2],
            },
            Df::Unary(k, _) => Df::Unary(k, c[0]),
            Df::Clamp(_, a, b) => Df::Clamp(c[0], a, b),
            Df::Cache(_) => Df::Cache(c[0]),
            Df::BlendDensity(_) => Df::BlendDensity(c[0]),
            Df::Upscale(_, a) => Df::Upscale(c[0], a),
            Df::DomainWarp(..) => Df::DomainWarp(c[0], c[1], c[2], c[3]),
            Df::Slice(a, k, _) => Df::Slice(a, k, c[0]),
            Df::Round(k, _, _) => Df::Round(k, c[0], c[1]),
            Df::Binary(k, _, _) => Df::Binary(k, c[0], c[1]),
            Df::Pow(_, _) => Df::Pow(c[0], c[1]),
            Df::Spline(s) => Df::Spline(s.map_coordinates(&mut c.iter())),
            Df::Lerp(..) => Df::Lerp(c[0], c[1], c[2]),
            Df::RangeChoice { min, max, .. } => Df::RangeChoice {
                input: c[0],
                min,
                max,
                in_range: c[1],
                out_range: c[2],
            },
            Df::IntervalSelect { thresholds, .. } => Df::IntervalSelect {
                input: c[0],
                thresholds,
                functions: c[1..].to_vec(),
            },
            Df::FindTopSurface {
                lower, cell_height, ..
            } => Df::FindTopSurface {
                density: c[0],
                upper: c[1],
                lower,
                cell_height,
            },
            other => other,
        };
        self.mk(df)
    }
}
