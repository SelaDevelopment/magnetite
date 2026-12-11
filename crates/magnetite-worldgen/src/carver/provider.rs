// Value providers used by the carver configuration.

use crate::random::RandomSource;
use crate::surface::GenContext;
use serde_json::Value;

type Res<T> = Result<T, String>;

fn num(v: &Value, k: &str) -> Res<f64> {
    v.get(k)
        .and_then(Value::as_f64)
        .ok_or_else(|| format!("missing {k}"))
}

fn kind(v: &Value) -> &str {
    let t = v.get("type").and_then(Value::as_str).unwrap_or("");
    t.strip_prefix("minecraft:").unwrap_or(t)
}

/// A float source.
pub(crate) enum FloatProvider {
    Constant(f32),
    Uniform(f32, f32),
    Trapezoid(f32, f32, f32),
}

impl FloatProvider {
    pub fn parse(v: &Value) -> Res<Self> {
        if let Some(f) = v.as_f64() {
            return Ok(Self::Constant(f as f32));
        }
        match kind(v) {
            "constant" => Ok(Self::Constant(num(v, "value")? as f32)),
            "uniform" => Ok(Self::Uniform(
                num(v, "min_inclusive")? as f32,
                num(v, "max_exclusive")? as f32,
            )),
            "trapezoid" => Ok(Self::Trapezoid(
                num(v, "min")? as f32,
                num(v, "max")? as f32,
                num(v, "plateau")? as f32,
            )),
            other => Err(format!("unsupported float provider {other}")),
        }
    }

    pub fn sample<R: RandomSource>(&self, random: &mut R) -> f32 {
        match *self {
            Self::Constant(v) => v,
            Self::Uniform(min, max) => random.next_float() * (max - min) + min,
            Self::Trapezoid(min, max, plateau) => {
                let range = max - min;
                let start = (range - plateau) / 2.0f32;
                let end = range - start;
                min + random.next_float() * end + random.next_float() * start
            }
        }
    }
}

/// An int source.
pub(crate) enum IntProvider {
    Constant(i32),
    Uniform(i32, i32),
    BiasedToBottom(i32, i32),
    VeryBiasedToBottom(i32, i32),
}

impl IntProvider {
    pub fn parse(v: &Value) -> Res<Self> {
        if let Some(i) = v.as_i64() {
            return Ok(Self::Constant(i as i32));
        }
        let min = || num(v, "min_inclusive").map(|n| n as i32);
        let max = || num(v, "max_inclusive").map(|n| n as i32);
        match kind(v) {
            "constant" => Ok(Self::Constant(num(v, "value")? as i32)),
            "uniform" => Ok(Self::Uniform(min()?, max()?)),
            "biased_to_bottom" => Ok(Self::BiasedToBottom(min()?, max()?)),
            "very_biased_to_bottom" => Ok(Self::VeryBiasedToBottom(min()?, max()?)),
            other => Err(format!("unsupported int provider {other}")),
        }
    }

    pub fn sample<R: RandomSource>(&self, random: &mut R) -> i32 {
        match *self {
            Self::Constant(v) => v,
            Self::Uniform(min, max) => random.next_int_bound(max - min + 1) + min,
            Self::BiasedToBottom(min, max) => {
                let n = random.next_int_bound(max - min + 1) + 1;
                min + random.next_int_bound(n)
            }
            Self::VeryBiasedToBottom(min, max) => {
                let a = random.next_int_bound(max - min + 1) + 1;
                let b = random.next_int_bound(a) + 1;
                min + random.next_int_bound(b)
            }
        }
    }
}

/// A height source resolved against vertical anchors.
pub(crate) enum HeightProvider {
    Constant(Value),
    Uniform(Value, Value),
}

impl HeightProvider {
    pub fn parse(v: &Value) -> Res<Self> {
        if v.get("type").is_none() {
            return Ok(Self::Constant(v.clone()));
        }
        match kind(v) {
            "constant" => Ok(Self::Constant(
                v.get("value").ok_or("missing value")?.clone(),
            )),
            "uniform" => Ok(Self::Uniform(
                v.get("min_inclusive").ok_or("missing min")?.clone(),
                v.get("max_inclusive").ok_or("missing max")?.clone(),
            )),
            other => Err(format!("unsupported height provider {other}")),
        }
    }

    pub fn sample<R: RandomSource>(&self, random: &mut R, gctx: &GenContext) -> i32 {
        match self {
            Self::Constant(a) => gctx.anchor(a).unwrap_or(0),
            Self::Uniform(a, b) => {
                let min = gctx.anchor(a).unwrap_or(0);
                let max = gctx.anchor(b).unwrap_or(0);
                if min > max {
                    min
                } else {
                    random.next_int_bound(max - min + 1) + min
                }
            }
        }
    }
}
