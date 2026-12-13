// Environment attributes of a world and their layers, like the vanilla environment attribute system.

#[path = "environment_values.rs"]
mod values;

use magnetite_command::server::{AttributeLayer, AttributeLayers};
use magnetite_entity::mth;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use values::{ATTRS, Entry, Kind, Op, Step, Val};

/// Index of the sky light level attribute.
const SKY_LIGHT: usize = 29;
/// Index of the sun angle attribute.
const SUN_ANGLE: usize = 12;

/// The clock and weather a world shows its attributes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Moment {
    /// Total ticks of the world clock.
    pub(crate) ticks: i64,
    /// Rain level and the thunder level weighed by it, none where the world has no weather.
    pub(crate) weather: Option<(f32, f32)>,
}

/// Biome network id at a block position, none where no biome is known.
pub(crate) type BiomeAt<'a> = &'a dyn Fn([i32; 3]) -> Option<u32>;

/// Sky light lost to time and weather, like Level.skyDarken. Rain and thunder if weather exists.
pub(crate) fn sky_darken(dim: u8, day_time: i64, rain_level: f32, thunder_level: f32) -> i32 {
    // Thunder is weighed by the rain, like Level.getThunderLevel.
    let at = Moment {
        ticks: day_time,
        weather: Some((rain_level, thunder_level * rain_level)),
    };
    match dimension_value(dim, SKY_LIGHT, at) {
        Val::Float(v) => (15.0 - v) as i32,
        _ => 0,
    }
}

/// The sun angle in radians, zero at noon, like the vanilla sun_angle attribute.
pub(crate) fn sun_angle(dim: u8, day_time: i64) -> f32 {
    let at = Moment {
        ticks: day_time,
        weather: None,
    };
    match dimension_value(dim, SUN_ANGLE, at) {
        Val::Float(v) => v * mth::DEG_TO_RAD,
        _ => 0.0,
    }
}

/// Index of an attribute by id, the minecraft namespace assumed when missing.
pub(crate) fn attribute_index(id: &str) -> Option<usize> {
    values::index_of(id)
}

/// The value of an attribute without positional layers, like getDimensionValue.
pub(crate) fn dimension_value(dim: u8, attr: usize, at: Moment) -> Val {
    let dl = dim_layers(dim);
    let mut v = dl.base[attr].clone();
    for t in &dl.tracks[attr] {
        v = values::apply(t.op, &v, &t.sample(at.ticks));
    }
    if let Some((rain, thunder)) = at.weather {
        v = weather(attr, v, rain, thunder);
    }
    values::sanitize(attr, v)
}

/// A true or false attribute at a position without weather, like EnvironmentAttributeSystem.getValue.
pub(crate) fn flag_at(
    dim: u8,
    attr: usize,
    pos: [f64; 3],
    ticks: i64,
    biome_at: BiomeAt<'_>,
) -> bool {
    let at = Moment {
        ticks,
        weather: None,
    };
    matches!(value_at(dim, attr, pos, at, biome_at), Val::Bool(true))
}

/// The value of an attribute at a position, like EnvironmentAttributeSystem.getValue.
fn value_at(dim: u8, attr: usize, pos: [f64; 3], at: Moment, biome_at: BiomeAt<'_>) -> Val {
    let dl = dim_layers(dim);
    let bl = biome_layers();
    let mut v = dl.base[attr].clone();
    if bl.provided[attr] && ATTRS[attr].positional {
        if ATTRS[attr].blended {
            v = blend_biomes(attr, &v, &sample_biomes(pos, biome_at), bl);
        } else if let Some(e) =
            biome_at(pos.map(|c| c.floor() as i32)).and_then(|b| bl.entry(b, attr))
        {
            v = e.apply(&v);
        }
    }
    for t in &dl.tracks[attr] {
        v = values::apply(t.op, &v, &t.sample(at.ticks));
    }
    if let Some((rain, thunder)) = at.weather {
        v = weather(attr, v, rain, thunder);
    }
    values::sanitize(attr, v)
}

/// Tests an environment attribute check, like EnvironmentAttributeCheck, with the default value where no place is known.
pub(crate) fn check_holds(
    check: &Value,
    pos: Option<[f64; 3]>,
    world: Option<(u8, Moment)>,
    biome_at: BiomeAt<'_>,
) -> bool {
    let Some(attr) = check["attribute"].as_str().and_then(attribute_index) else {
        return false;
    };
    let Some(want) = values::parse(ATTRS[attr].kind, &check["value"]) else {
        return false;
    };
    let have = match (world, pos) {
        (Some((dim, at)), _) if !ATTRS[attr].positional => dimension_value(dim, attr, at),
        (Some((dim, at)), Some(pos)) => value_at(dim, attr, pos, at, biome_at),
        _ => values::default_value(attr),
    };
    want == have
}

/// One layer of an attribute value, like EnvironmentAttributeLayerValues.LayerValue.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LayerValue {
    /// Position among the layers, none for the base value.
    pub(crate) index: Option<usize>,
    /// Kind of layer the way vanilla names it.
    pub(crate) kind: &'static str,
    /// The modifier with its argument, when the layer describes one.
    pub(crate) modifier: Option<String>,
    /// The value once this layer applied.
    pub(crate) value: Val,
}

/// Every layer of an attribute and the value they make, like EnvironmentAttributeLayerValues.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LayerValues {
    /// The base value first, then each layer in order.
    pub(crate) layers: Vec<LayerValue>,
    /// The final value inside the attribute range.
    pub(crate) value: Val,
}

impl LayerValues {
    /// Debug text of every layer, what the environmentattribute command prints.
    pub(crate) fn describe(&self) -> AttributeLayers {
        AttributeLayers {
            value: values::describe(&self.value),
            layers: self
                .layers
                .iter()
                .map(|l| AttributeLayer {
                    index: l.index,
                    kind: l.kind.to_owned(),
                    modifier: l.modifier.clone(),
                    value: values::describe(&l.value),
                    // Nothing on a server switches layers off.
                    disabled: false,
                })
                .collect(),
        }
    }
}

/// Every layer of an attribute at a position, like EnvironmentAttributeDebugger.getValuePerLayer.
pub(crate) fn value_per_layer(
    dim: u8,
    attr: usize,
    pos: [f64; 3],
    at: Moment,
    biome_at: BiomeAt<'_>,
) -> LayerValues {
    let a = &ATTRS[attr];
    let dl = dim_layers(dim);
    let bl = biome_layers();
    // Constant dimension layers are folded into the base value, like a release build.
    let mut v = dl.base[attr].clone();
    let mut layers = vec![LayerValue {
        index: None,
        kind: "Base value",
        modifier: None,
        value: v.clone(),
    }];
    let mut push = |kind: &'static str, modifier: Option<String>, value: &Val| {
        layers.push(LayerValue {
            index: Some(layers.len() - 1),
            kind,
            modifier,
            value: value.clone(),
        });
    };
    if bl.provided[attr] {
        let mut modifier = None;
        // Attributes that ignore position skip the biome, like getValuePerLayer without a position.
        if a.positional {
            let here = biome_at(pos.map(|c| c.floor() as i32));
            if a.blended {
                v = blend_biomes(attr, &v, &sample_biomes(pos, biome_at), bl);
            } else if let Some(e) = here.and_then(|b| bl.entry(b, attr)) {
                v = e.apply(&v);
            }
            modifier = here.map(|b| {
                let name = magnetite_data::biomes::name_of(b).unwrap_or("[unregistered]");
                match bl.entry(b, attr) {
                    Some(e) => format!("{name} {}", e.describe()),
                    None => name.to_owned(),
                }
            });
        }
        push("Biome", modifier, &v);
    }
    for t in &dl.tracks[attr] {
        let arg = t.sample(at.ticks);
        v = values::apply(t.op, &v, &arg);
        push("Timeline", Some(values::describe_modifier(t.op, &arg)), &v);
    }
    if let Some((rain, thunder)) = at.weather
        && weather_entries(attr).is_some()
    {
        v = weather(attr, v, rain, thunder);
        push("Time-based", None, &v);
    }
    LayerValues {
        value: values::sanitize(attr, v),
        layers,
    }
}

// The layers a dimension type gives every attribute, read once.
struct DimLayers {
    // Defaults with the dimension entries applied, like the folded constant layers.
    base: Vec<Val>,
    // Timeline tracks of each attribute in timeline order.
    tracks: Vec<Vec<Track>>,
}

fn dim_layers(dim: u8) -> Arc<DimLayers> {
    static CACHE: OnceLock<parking_lot::RwLock<HashMap<&'static str, Arc<DimLayers>>>> =
        OnceLock::new();
    let ty = magnetite_data::dims::type_of(dim);
    let cache = CACHE.get_or_init(Default::default);
    if let Some(t) = cache.read().get(ty.key) {
        return t.clone();
    }
    let mut names = Vec::new();
    crate::spawning::rules::timelines(&ty.json["timelines"], &mut names, 0);
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| seen.insert(n.clone()));
    let mut tracks: Vec<Vec<Track>> = (0..ATTRS.len()).map(|_| Vec::new()).collect();
    for n in &names {
        let path = n.strip_prefix("minecraft:").unwrap_or(n);
        let Some(t) = magnetite_data::files::data_json(&format!("timeline/{path}.json")) else {
            continue;
        };
        let period = t["period_ticks"].as_i64();
        for (id, json) in t["tracks"].as_object().into_iter().flatten() {
            let Some(i) = attribute_index(id) else {
                continue;
            };
            if let Some(track) = Track::parse(ATTRS[i].kind, json, period) {
                tracks[i].push(track);
            }
        }
    }
    let mut base: Vec<Val> = (0..ATTRS.len()).map(values::default_value).collect();
    for (id, json) in ty.json["attributes"].as_object().into_iter().flatten() {
        let Some(i) = attribute_index(id) else {
            continue;
        };
        if let Some(e) = Entry::parse(ATTRS[i].kind, json) {
            base[i] = e.apply(&base[i]);
        }
    }
    let t = Arc::new(DimLayers { base, tracks });
    cache.write().insert(ty.key, t.clone());
    t
}

// Attribute entries of every biome, read again when biomes change.
struct BiomeLayers {
    // Entries of each biome by network id, then by attribute.
    biomes: Vec<Vec<Option<Entry>>>,
    // Whether any biome sets each attribute, so the biome layer exists.
    provided: Vec<bool>,
}

impl BiomeLayers {
    fn entry(&self, biome: u32, attr: usize) -> Option<&Entry> {
        self.biomes.get(biome as usize)?.get(attr)?.as_ref()
    }
}

fn biome_layers() -> &'static BiomeLayers {
    static T: magnetite_data::biomes::Table<BiomeLayers> = magnetite_data::biomes::Table::new();
    T.get(|| {
        let table = magnetite_worldgen::biome::BiomeTable::get();
        let mut provided = vec![false; ATTRS.len()];
        let biomes = (0..magnetite_data::biomes::count() as u32)
            .map(|id| {
                let mut out: Vec<Option<Entry>> = vec![None; ATTRS.len()];
                for (k, json) in table.info(id).attributes.as_object().into_iter().flatten() {
                    // Biomes only hold positional attributes, like CODEC_ONLY_POSITIONAL.
                    let Some(i) = attribute_index(k).filter(|i| ATTRS[*i].positional) else {
                        continue;
                    };
                    out[i] = Entry::parse(ATTRS[i].kind, json);
                    provided[i] |= out[i].is_some();
                }
                out
            })
            .collect();
        BiomeLayers { biomes, provided }
    })
}

// Biome weights around a position in first seen order, like SpatialAttributeInterpolator.sampleBiomes.
fn sample_biomes(pos: [f64; 3], biome_at: BiomeAt<'_>) -> Vec<(u32, f64)> {
    const KERNEL: [f64; 7] = [0.0, 1.0, 4.0, 6.0, 4.0, 1.0, 0.0];
    let p = pos.map(|c| c * 0.25 - 0.5);
    let cell = p.map(|c| c.floor() as i32);
    let rel: [f64; 3] = std::array::from_fn(|i| p[i] - f64::from(cell[i]));
    let weight = |r: f64, i: usize| KERNEL[i + 1] + r * (KERNEL[i] - KERNEL[i + 1]);
    let mut out: Vec<(u32, f64)> = Vec::new();
    for z in 0..6 {
        let wz = weight(rel[2], z);
        let qz = cell[2] - 2 + z as i32;
        for x in 0..6 {
            let wx = weight(rel[0], x);
            let qx = cell[0] - 2 + x as i32;
            for y in 0..6 {
                let wy = weight(rel[1], y);
                let qy = cell[1] - 2 + y as i32;
                let w = wx * wy * wz;
                let Some(b) = biome_at([(qx << 2) + 2, (qy << 2) + 2, (qz << 2) + 2]) else {
                    continue;
                };
                match out.iter_mut().find(|e| e.0 == b) {
                    Some(e) => e.1 += w,
                    None => out.push((b, w)),
                }
            }
        }
    }
    out
}

// The biome values blended by weight, like SpatialAttributeInterpolator.applyAttributeLayer.
fn blend_biomes(attr: usize, base: &Val, weights: &[(u32, f64)], bl: &BiomeLayers) -> Val {
    let source = |b: u32| match bl.entry(b, attr) {
        Some(e) => e.apply(base),
        None => base.clone(),
    };
    match weights {
        [] => base.clone(),
        [(b, _)] => source(*b),
        _ => {
            let mut result: Option<Val> = None;
            let mut total = 0.0;
            for &(b, w) in weights {
                let v = source(b);
                total += w;
                result = Some(match result {
                    None => v,
                    Some(r) => values::blend((w / total) as f32, &r, &v, Step::Spatial),
                });
            }
            result.unwrap_or_else(|| base.clone())
        }
    }
}

// Rain and thunder entries of each attribute, like WeatherAttributes RAIN and THUNDER.
fn weather_entries(attr: usize) -> Option<&'static (Entry, Entry)> {
    static W: OnceLock<Vec<Option<(Entry, Entry)>>> = OnceLock::new();
    W.get_or_init(|| {
        let e = |op: Op, arg: Val| Entry { op, arg };
        let rain_tint = values::color_from_float(1.0, 0.5, 0.5, 0.6);
        let storm_tint = values::color_from_float(1.0, 0.25, 0.25, 0.3);
        let night = values::color_from_float(1.0, 0.48, 0.48, 1.0);
        let light = |alpha: f32| {
            e(
                Op::AlphaBlend,
                Val::Vec4(values::argb32(values::with_alpha(alpha, night))),
            )
        };
        let list = [
            (
                "visual/sky_color",
                e(Op::BlendToGray, Val::Gray(0.6, 0.75)),
                e(Op::BlendToGray, Val::Gray(0.24, 0.94)),
            ),
            (
                "visual/fog_color",
                e(Op::Multiply, Val::Vec3(values::rgb24(rain_tint))),
                e(Op::Multiply, Val::Vec3(values::rgb24(storm_tint))),
            ),
            (
                "visual/cloud_color",
                e(Op::BlendToGray, Val::Gray(0.24, 0.5)),
                e(Op::BlendToGray, Val::Gray(0.095, 0.94)),
            ),
            (
                "gameplay/sky_light_level",
                e(Op::AlphaBlend, Val::Alpha(4.0, 0.3125)),
                e(Op::AlphaBlend, Val::Alpha(4.0, 0.527_343_75)),
            ),
            ("visual/sky_light_color", light(0.3125), light(0.527_343_75)),
            (
                "visual/sky_light_factor",
                e(Op::AlphaBlend, Val::Alpha(0.24, 0.3125)),
                e(Op::AlphaBlend, Val::Alpha(0.24, 0.527_343_75)),
            ),
            (
                "visual/star_brightness",
                e(Op::Override, Val::Float(0.0)),
                e(Op::Override, Val::Float(0.0)),
            ),
            (
                "visual/sunrise_sunset_color",
                e(Op::Multiply, Val::Vec4(values::argb32(rain_tint))),
                e(Op::Multiply, Val::Vec4(values::argb32(storm_tint))),
            ),
            (
                "gameplay/bees_stay_in_hive",
                e(Op::Override, Val::Bool(true)),
                e(Op::Override, Val::Bool(true)),
            ),
        ];
        let mut out: Vec<Option<(Entry, Entry)>> = vec![None; ATTRS.len()];
        for (id, rain, thunder) in list {
            if let Some(i) = attribute_index(id) {
                out[i] = Some((rain, thunder));
            }
        }
        out
    })
    .get(attr)?
    .as_ref()
}

// Rain and then thunder blended in by their levels, like WeatherAttributes.addLayer.
fn weather(attr: usize, mut v: Val, rain: f32, thunder: f32) -> Val {
    let Some((wet, storm)) = weather_entries(attr) else {
        return v;
    };
    let rain = rain - thunder;
    if rain > 0.0 {
        let to = wet.apply(&v);
        v = values::blend(rain, &v, &to, Step::StateChange);
    }
    if thunder > 0.0 {
        let to = storm.apply(&v);
        v = values::blend(thunder, &v, &to, Step::StateChange);
    }
    v
}

// One track of a timeline, sampled like AttributeTrackSampler.
struct Track {
    op: Op,
    period: Option<i64>,
    segments: Vec<Segment>,
    ease: Ease,
}

// Two keyframes a track moves between.
struct Segment {
    from: i64,
    a: Val,
    to: i64,
    b: Val,
}

impl Track {
    fn parse(kind: Kind, json: &Value, period: Option<i64>) -> Option<Track> {
        let op = match json.get("modifier") {
            None => Op::Override,
            Some(m) => Op::parse(m.as_str()?)?,
        };
        let keys: Vec<(i64, Val)> = json["keyframes"]
            .as_array()?
            .iter()
            .map(|k| {
                Some((
                    k["ticks"].as_i64()?,
                    values::parse_arg(kind, op, &k["value"])?,
                ))
            })
            .collect::<Option<_>>()?;
        let (first, last) = (keys.first()?.clone(), keys.last()?.clone());
        let period = period.filter(|p| *p > 0);
        let segment = |from: i64, a: &Val, to: i64, b: &Val| Segment {
            from,
            a: a.clone(),
            to,
            b: b.clone(),
        };
        let mut segments = Vec::new();
        if keys.len() == 1 {
            segments.push(segment(0, &first.1, 0, &first.1));
        } else {
            if let Some(p) = period {
                segments.push(segment(last.0 - p, &last.1, first.0, &first.1));
            }
            segments.extend(
                keys.windows(2)
                    .map(|w| segment(w[0].0, &w[0].1, w[1].0, &w[1].1)),
            );
            if let Some(p) = period {
                segments.push(segment(last.0, &last.1, first.0 + p, &first.1));
            }
        }
        let ease = if keys.len() == 1 {
            Ease::Constant
        } else {
            Ease::parse(&json["ease"])
        };
        Some(Track {
            op,
            period,
            segments,
            ease,
        })
    }

    // The argument at a clock time, like KeyframeTrackSampler.sample.
    fn sample(&self, ticks: i64) -> Val {
        let t = self.period.map_or(ticks, |p| ticks.rem_euclid(p));
        let last = self.segments.len() - 1;
        let s = self
            .segments
            .iter()
            .find(|s| t < s.to)
            .unwrap_or(&self.segments[last]);
        if t <= s.from {
            return s.a.clone();
        }
        if t >= s.to {
            return s.b.clone();
        }
        let alpha = (t - s.from) as f32 / (s.to - s.from) as f32;
        values::blend(self.ease.apply(alpha), &s.a, &s.b, Step::Keyframe)
    }
}

// The vanilla easing types.
#[derive(Clone, Copy)]
enum Ease {
    Constant,
    Linear,
    Simple(fn(f32) -> f32),
    Bezier([f32; 4]),
}

impl Ease {
    fn parse(json: &Value) -> Ease {
        if let Some(c) = json["cubic_bezier"].as_array() {
            let v: Vec<f32> = c
                .iter()
                .filter_map(|x| x.as_f64().map(|x| x as f32))
                .collect();
            if let [x1, y1, x2, y2] = v[..] {
                return Ease::Bezier([x1, y1, x2, y2]);
            }
        }
        match json.as_str().unwrap_or("linear") {
            "constant" => Ease::Constant,
            name => ease::by_name(name).map_or(Ease::Linear, Ease::Simple),
        }
    }

    fn apply(self, x: f32) -> f32 {
        match self {
            Ease::Constant => 0.0,
            Ease::Linear => x,
            Ease::Simple(f) => f(x),
            Ease::Bezier([x1, y1, x2, y2]) => {
                let xc = curve(x1, x2);
                let yc = curve(y1, y2);
                sample(yc, solve_t(xc, x))
            }
        }
    }
}

// Cubic curve coefficients through zero and one from two control values.
fn curve(v1: f32, v2: f32) -> [f32; 3] {
    [3.0 * v1 - 3.0 * v2 + 1.0, -6.0 * v1 + 3.0 * v2, 3.0 * v1]
}

fn sample(c: [f32; 3], t: f32) -> f32 {
    ((c[0] * t + c[1]) * t + c[2]) * t
}

fn gradient(c: [f32; 3], t: f32) -> f32 {
    (3.0 * c[0] * t + 2.0 * c[1]) * t + c[2]
}

// Newton steps first, then bisection, like the vanilla bezier easing.
fn solve_t(c: [f32; 3], x: f32) -> f32 {
    let mut t = x;
    for _ in 0..4 {
        let error = sample(c, t) - x;
        if error.abs() < 1.0e-5 {
            return t;
        }
        let g = gradient(c, t);
        if g < 1.0e-5 {
            break;
        }
        t -= (error / g).clamp(-0.25, 0.25);
    }
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    // Bisection reaches float precision long before the cap.
    for _ in 0..64 {
        if t0 >= t1 {
            break;
        }
        let error = sample(c, t) - x;
        if error.abs() < 1.0e-5 {
            return t;
        }
        if error < 0.0 {
            t0 = t;
        } else {
            t1 = t;
        }
        t = (t1 + t0) / 2.0;
    }
    t
}

// The named easing curves of vanilla Ease.
mod ease {
    use magnetite_entity::mth;

    fn sq(x: f32) -> f32 {
        x * x
    }

    fn cube(x: f32) -> f32 {
        x * x * x
    }

    fn out_bounce(x: f32) -> f32 {
        if x < 0.363_636_37 {
            7.5625 * sq(x)
        } else if x < 0.727_272_75 {
            7.5625 * sq(x - 0.545_454_56) + 0.75
        } else if f64::from(x) < 0.909_090_909_090_909_1 {
            7.5625 * sq(x - 0.818_181_8) + 0.9375
        } else {
            7.5625 * sq(x - 0.954_545_44) + 0.984_375
        }
    }

    fn pow2(e: f64) -> f64 {
        2f64.powf(e)
    }

    pub(super) fn by_name(name: &str) -> Option<fn(f32) -> f32> {
        let f: fn(f32) -> f32 = match name {
            "in_back" => |x| sq(x) * (2.701_58 * x - 1.701_58),
            "in_bounce" => |x| 1.0 - out_bounce(1.0 - x),
            "in_circ" => |x| -(1.0 - x * x).sqrt() + 1.0,
            "in_cubic" => cube,
            "in_elastic" => |x| match x {
                0.0 => 0.0,
                1.0 => 1.0,
                _ => {
                    let x = f64::from(x);
                    (-pow2(10.0 * x - 10.0) * ((x * 10.0 - 10.75) * 2.094_395_160_675_049).sin())
                        as f32
                }
            },
            "in_expo" => |x| {
                if x == 0.0 {
                    0.0
                } else {
                    pow2(10.0 * f64::from(x) - 10.0) as f32
                }
            },
            "in_quad" => sq,
            "in_quart" => |x| sq(sq(x)),
            "in_quint" => |x| sq(sq(x)) * x,
            "in_sine" => |x| 1.0 - mth::cos(f64::from(x * 1.570_796_4)),
            "in_out_back" => |x| {
                if x < 0.5 {
                    4.0 * x * x * (7.189_819 * x - 2.594_909_4) / 2.0
                } else {
                    let dt = 2.0 * x - 2.0;
                    (dt * dt * (3.594_909_4 * dt + 2.594_909_4) + 2.0) / 2.0
                }
            },
            "in_out_bounce" => |x| {
                if x < 0.5 {
                    (1.0 - out_bounce(1.0 - 2.0 * x)) / 2.0
                } else {
                    (1.0 + out_bounce(2.0 * x - 1.0)) / 2.0
                }
            },
            "in_out_circ" => |x| {
                let x = f64::from(x);
                if x < 0.5 {
                    ((1.0 - (1.0 - (2.0 * x).powi(2)).sqrt()) / 2.0) as f32
                } else {
                    (((1.0 - (-2.0 * x + 2.0).powi(2)).sqrt() + 1.0) / 2.0) as f32
                }
            },
            "in_out_cubic" => |x| {
                if x < 0.5 {
                    4.0 * cube(x)
                } else {
                    (1.0 - (-2.0 * f64::from(x) + 2.0).powi(3) / 2.0) as f32
                }
            },
            "in_out_elastic" => |x| match x {
                0.0 => 0.0,
                1.0 => 1.0,
                _ => {
                    let xd = f64::from(x);
                    let s = ((20.0 * xd - 11.125) * 1.396_263_480_186_462_4).sin();
                    if x < 0.5 {
                        (-(pow2(20.0 * xd - 10.0) * s) / 2.0) as f32
                    } else {
                        (pow2(-20.0 * xd + 10.0) * s / 2.0 + 1.0) as f32
                    }
                }
            },
            "in_out_expo" => |x| {
                let xd = f64::from(x);
                if x < 0.5 {
                    if x == 0.0 {
                        0.0
                    } else {
                        (pow2(20.0 * xd - 10.0) / 2.0) as f32
                    }
                } else if x == 1.0 {
                    1.0
                } else {
                    ((2.0 - pow2(-20.0 * xd + 10.0)) / 2.0) as f32
                }
            },
            "in_out_quad" => |x| {
                if x < 0.5 {
                    2.0 * sq(x)
                } else {
                    (1.0 - (-2.0 * f64::from(x) + 2.0).powi(2) / 2.0) as f32
                }
            },
            "in_out_quart" => |x| {
                if x < 0.5 {
                    8.0 * sq(sq(x))
                } else {
                    (1.0 - (-2.0 * f64::from(x) + 2.0).powi(4) / 2.0) as f32
                }
            },
            "in_out_quint" => |x| {
                if x < 0.5 {
                    16.0 * x * x * x * x * x
                } else {
                    (1.0 - (-2.0 * f64::from(x) + 2.0).powi(5) / 2.0) as f32
                }
            },
            "in_out_sine" => |x| -(mth::cos(f64::from(std::f32::consts::PI * x)) - 1.0) / 2.0,
            "out_back" => |x| 1.0 + 2.701_58 * cube(x - 1.0) + 1.701_58 * sq(x - 1.0),
            "out_bounce" => out_bounce,
            "out_circ" => |x| (1.0 - sq(x - 1.0)).sqrt(),
            "out_cubic" => |x| 1.0 - cube(1.0 - x),
            "out_elastic" => |x| match x {
                0.0 => 0.0,
                1.0 => 1.0,
                _ => {
                    let x = f64::from(x);
                    (pow2(-10.0 * x) * ((x * 10.0 - 0.75) * 2.094_395_160_675_049).sin() + 1.0)
                        as f32
                }
            },
            "out_expo" => |x| {
                if x == 1.0 {
                    1.0
                } else {
                    1.0 - pow2(-10.0 * f64::from(x)) as f32
                }
            },
            "out_quad" => |x| 1.0 - sq(1.0 - x),
            "out_quart" => |x| 1.0 - sq(sq(1.0 - x)),
            "out_quint" => |x| 1.0 - (1.0 - f64::from(x)).powi(5) as f32,
            "out_sine" => |x| mth::sin(f64::from(x * 1.570_796_4)),
            _ => return None,
        };
        Some(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overworld_darkens_at_night_and_in_storms_like_vanilla() {
        // Noon is full daylight, midnight drops the level to four.
        assert_eq!(sky_darken(0, 6000, 0.0, 0.0), 0);
        assert_eq!(sky_darken(0, 18000, 0.0, 0.0), 11);
        // Rain blends toward four by 0.3125, thunder by 0.52734375.
        assert_eq!(sky_darken(0, 6000, 1.0, 0.0), 3);
        assert_eq!(sky_darken(0, 6000, 1.0, 1.0), 5);
        // Levels on their way blend part of it, thunder counts only with rain.
        assert_eq!(sky_darken(0, 6000, 0.5, 0.0), 1);
        assert_eq!(sky_darken(0, 6000, 0.0, 1.0), 0);
        assert_eq!(sky_darken(0, 6000, 1.0, 0.5), 4);
        // Days repeat and a large clock wraps.
        assert_eq!(sky_darken(0, 24000 * 50 + 18000, 0.0, 0.0), 11);
        // Halfway through dusk the level is between the two.
        let dusk = sky_darken(0, 12768, 0.0, 0.0);
        assert!((1..11).contains(&dusk), "{dusk}");
    }

    #[test]
    fn the_nether_keeps_its_fixed_sky_level() {
        assert_eq!(sky_darken(1, 6000, 0.0, 0.0), 11);
        assert_eq!(sky_darken(1, 18000, 0.0, 0.0), 11);
    }

    #[test]
    fn the_sun_angle_follows_the_day_curve() {
        // Zero at noon, half a turn at midnight, a quarter turn near sunset.
        assert!(sun_angle(0, 6000).abs() < 1.0e-4);
        let midnight = sun_angle(0, 18000);
        assert!(
            (midnight - std::f32::consts::PI).abs() < 1.0e-3,
            "{midnight}"
        );
        let sunset = sun_angle(0, 12000);
        assert!(
            sunset > 0.5 && sunset < std::f32::consts::FRAC_PI_2,
            "{sunset}"
        );
    }

    fn biome(name: &str) -> u32 {
        magnetite_data::biomes::id_of(name).unwrap()
    }

    // The command lines of an attribute in a world of one biome.
    fn listing(dim: u8, id: &str, at: Moment, only: &str) -> Vec<String> {
        let b = biome(only);
        let found = value_per_layer(
            dim,
            attribute_index(id).unwrap(),
            [0.5, 64.0, 0.5],
            at,
            &|_| Some(b),
        );
        magnetite_command::environmentattribute::lines(id, &found.describe())
    }

    #[test]
    fn sky_light_lists_the_timeline_and_the_weather() {
        let at = Moment {
            ticks: 18000,
            weather: Some((1.0, 0.0)),
        };
        assert_eq!(
            listing(
                0,
                "minecraft:gameplay/sky_light_level",
                at,
                "minecraft:plains"
            ),
            [
                "minecraft:gameplay/sky_light_level = 4.0000",
                "  Base value -> 15.0000",
                "  0. Timeline multiply(0.2667) -> 4.0000",
                "  1. Time-based -> 4.0000",
            ]
        );
        // Without weather the layer is gone, and the nether folds its own level into the base.
        let still = Moment {
            ticks: 6000,
            weather: None,
        };
        assert_eq!(
            listing(
                1,
                "gameplay/sky_light_level",
                still,
                "minecraft:nether_wastes"
            ),
            [
                "gameplay/sky_light_level = 4.0000",
                "  Base value -> 4.0000"
            ]
        );
    }

    #[test]
    fn sky_color_lists_the_biome_then_the_day() {
        let at = Moment {
            ticks: 6000,
            weather: None,
        };
        assert_eq!(
            listing(0, "minecraft:visual/sky_color", at, "minecraft:desert"),
            [
                "minecraft:visual/sky_color = (0.4314, 0.6941, 1.0000)",
                "  Base value -> (0.4706, 0.6549, 1.0000)",
                "  0. Biome minecraft:desert override((0.4314, 0.6941, 1.0000)) -> (0.4314, 0.6941, 1.0000)",
                "  1. Timeline multiply((1.0000, 1.0000, 1.0000)) -> (0.4314, 0.6941, 1.0000)",
            ]
        );
        // Rain blends toward gray in a world with weather.
        let wet = Moment {
            ticks: 6000,
            weather: Some((1.0, 0.0)),
        };
        let lines = listing(0, "minecraft:visual/sky_color", wet, "minecraft:desert");
        assert_eq!(lines.len(), 5);
        assert!(lines[4].starts_with("  2. Time-based -> ("), "{}", lines[4]);
        assert_ne!(
            lines[0],
            "minecraft:visual/sky_color = (0.4314, 0.6941, 1.0000)"
        );
    }

    #[test]
    fn a_biome_without_the_attribute_still_lists_its_layer() {
        let at = Moment {
            ticks: 6000,
            weather: None,
        };
        let lines = listing(
            0,
            "minecraft:gameplay/snow_golem_melts",
            at,
            "minecraft:plains",
        );
        assert_eq!(
            lines,
            [
                "minecraft:gameplay/snow_golem_melts = false",
                "  Base value -> false",
                "  0. Biome minecraft:plains -> false",
            ]
        );
        let lines = listing(
            0,
            "minecraft:gameplay/snow_golem_melts",
            at,
            "minecraft:desert",
        );
        assert_eq!(
            lines[2],
            "  0. Biome minecraft:desert override(true) -> true"
        );
    }

    #[test]
    fn blended_biomes_mix_and_others_take_the_biome_at_the_position() {
        let (plains, desert) = (biome("minecraft:plains"), biome("minecraft:desert"));
        let split = |p: [i32; 3]| Some(if p[0] < 0 { plains } else { desert });
        let at = Moment {
            ticks: 6000,
            weather: None,
        };
        let sky = attribute_index("visual/sky_color").unwrap();
        let Val::Vec3(mixed) = value_per_layer(0, sky, [0.0, 64.0, 0.0], at, &split).value else {
            panic!("not a color");
        };
        let (p, d) = (values::rgb24(0x78a7ff), values::rgb24(0x6eb1ff));
        for i in 0..3 {
            let (lo, hi) = (p[i].min(d[i]), p[i].max(d[i]));
            assert!(
                lo == hi || (mixed[i] > lo && mixed[i] < hi),
                "{i} {mixed:?}"
            );
        }
        // Far inside one biome the blend is that biome alone.
        let Val::Vec3(pure) = value_per_layer(0, sky, [100.0, 64.0, 0.0], at, &split).value else {
            panic!("not a color");
        };
        assert_eq!(pure, d);
        let melts = attribute_index("gameplay/snow_golem_melts").unwrap();
        assert_eq!(
            value_per_layer(0, melts, [0.5, 64.0, 0.0], at, &split).value,
            Val::Bool(true)
        );
        assert_eq!(
            value_per_layer(0, melts, [-0.5, 64.0, 0.0], at, &split).value,
            Val::Bool(false)
        );
        // The weights cover the whole kernel.
        let total: f64 = sample_biomes([0.0, 64.0, 0.0], &split)
            .iter()
            .map(|e| e.1)
            .sum();
        assert!((total - 4096.0).abs() < 1e-6, "{total}");
    }

    #[test]
    fn timelines_of_other_types_sample_their_keyframes() {
        let at = |ticks: i64| Moment {
            ticks,
            weather: None,
        };
        assert_eq!(
            listing(
                0,
                "minecraft:gameplay/villager_activity",
                at(3000),
                "minecraft:plains"
            ),
            [
                "minecraft:gameplay/villager_activity = work",
                "  Base value -> idle",
                "  0. Timeline override(work) -> work",
            ]
        );
        let moon = listing(
            0,
            "minecraft:visual/moon_phase",
            at(4 * 24000 + 100),
            "minecraft:plains",
        );
        assert_eq!(moon[0], "minecraft:visual/moon_phase = NEW_MOON");
        assert_eq!(moon[2], "  0. Timeline override(NEW_MOON) -> NEW_MOON");
        let patrol = listing(
            0,
            "minecraft:gameplay/can_pillager_patrol_spawn",
            at(100),
            "minecraft:plains",
        );
        assert_eq!(patrol.last().unwrap(), "  1. Timeline and(false) -> false");
        let late = listing(
            0,
            "minecraft:gameplay/can_pillager_patrol_spawn",
            at(200_000),
            "minecraft:plains",
        );
        assert_eq!(
            late[0],
            "minecraft:gameplay/can_pillager_patrol_spawn = true"
        );
    }

    #[test]
    fn dimension_values_fill_the_base() {
        let at = Moment {
            ticks: 6000,
            weather: None,
        };
        let bed = listing(0, "minecraft:gameplay/bed_rule", at, "minecraft:plains");
        assert_eq!(
            bed,
            [
                "minecraft:gameplay/bed_rule = sleep: when_dark, set spawn: always, destroy on use: false, destroy on leave: false, error: You can sleep only at night or during thunderstorms",
                "  Base value -> sleep: when_dark, set spawn: always, destroy on use: false, destroy on leave: false, error: You can sleep only at night or during thunderstorms",
            ]
        );
        let lava = listing(
            1,
            "minecraft:gameplay/fast_lava",
            at,
            "minecraft:nether_wastes",
        );
        assert_eq!(
            lava,
            [
                "minecraft:gameplay/fast_lava = true",
                "  Base value -> true"
            ]
        );
        let drip = listing(
            1,
            "minecraft:visual/default_dripstone_particle",
            at,
            "minecraft:nether_wastes",
        );
        assert_eq!(
            drip[0],
            "minecraft:visual/default_dripstone_particle = minecraft:dripping_dripstone_lava"
        );
        let spawns = listing(
            0,
            "minecraft:gameplay/natural_mob_spawns",
            at,
            "minecraft:plains",
        );
        assert_eq!(spawns[1], "  Base value -> no spawns");
        assert!(spawns[2].starts_with("  0. Biome minecraft:plains overlay(ambient: [minecraft:bat*(8-8) (minecraft:constant) x10 (100%)]"), "{}", spawns[2]);
    }

    #[test]
    fn named_easings_start_at_zero_and_end_at_one() {
        for name in [
            "in_back",
            "in_bounce",
            "in_circ",
            "in_cubic",
            "in_elastic",
            "in_expo",
            "in_quad",
            "in_quart",
            "in_quint",
            "in_sine",
            "in_out_back",
            "in_out_bounce",
            "in_out_circ",
            "in_out_cubic",
            "in_out_elastic",
            "in_out_expo",
            "in_out_quad",
            "in_out_quart",
            "in_out_quint",
            "in_out_sine",
            "out_back",
            "out_bounce",
            "out_circ",
            "out_cubic",
            "out_elastic",
            "out_expo",
            "out_quad",
            "out_quart",
            "out_quint",
            "out_sine",
        ] {
            let f = ease::by_name(name).expect(name);
            assert!(f(0.0).abs() < 1.0e-3, "{name} at zero");
            assert!((f(1.0) - 1.0).abs() < 1.0e-3, "{name} at one");
        }
    }
}
