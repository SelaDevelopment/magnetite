#![doc = "Number providers of the compute command, every context int and float provider type."]

use crate::selector::Source;
use crate::server::Server;
use serde_json::Value;
use std::sync::OnceLock;

/// An evaluation failed, the text is what the arithmetic error said.
pub type NumResult<T> = Result<T, String>;

/// Small random source for providers.
pub struct Rng(u64);

impl Rng {
    /// A source seeded from the clock.
    pub fn from_clock() -> Self {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x2545_f491_4f6c_dd1d, |d| d.as_nanos() as u64);
        Self(t | 1)
    }

    /// A source with a fixed seed.
    pub fn from_seed(seed: u64) -> Self {
        Self(seed | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// Random float from zero up to one.
    pub fn float(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Random double from zero up to one.
    pub fn double(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// Random number below the bound.
    pub fn bounded(&mut self, bound: u64) -> u64 {
        self.next() % bound.max(1)
    }
}

/// What a provider can look at, the command source stands for the loot context.
pub struct Cx<'a> {
    /// The game.
    pub server: &'a dyn Server,
    /// Who runs the command.
    pub source: &'a Source,
    /// Random numbers.
    pub rng: Rng,
    /// Enchantment level of the context, none outside enchantments.
    pub enchant_level: Option<i32>,
    depth: u32,
}

impl<'a> Cx<'a> {
    /// A context for a command source.
    pub fn new(server: &'a dyn Server, source: &'a Source) -> Self {
        Self {
            server,
            source,
            rng: Rng::from_clock(),
            enchant_level: None,
            depth: 0,
        }
    }
}

const MAX_DEPTH: u32 = 64;

fn overflow() -> String {
    "integer overflow".into()
}

fn long_to_int(v: i64) -> NumResult<i32> {
    i32::try_from(v).map_err(|_| format!("Value {v} can't be safely converted to int"))
}

fn float_to_int(v: f32) -> NumResult<i32> {
    if !v.is_finite() {
        return Err(format!("Value {v} can't be safely converted to int"));
    }
    long_to_int(v as i64)
}

fn short(t: &str) -> &str {
    t.strip_prefix("minecraft:").unwrap_or(t)
}

// Sine like Mth.sin, with the table of the game.
fn sin_table() -> &'static [f32] {
    static T: OnceLock<Vec<f32>> = OnceLock::new();
    T.get_or_init(|| {
        (0..65536)
            .map(|i| (f64::from(i) * std::f64::consts::PI * 2.0 / 65536.0).sin() as f32)
            .collect()
    })
}

fn mth_sin(v: f32) -> f32 {
    sin_table()[((v * 10430.378_f32) as i32 & 65535) as usize]
}

fn mth_cos(v: f32) -> f32 {
    sin_table()[((v * 10430.378_f32 + 16384.0_f32) as i32 & 65535) as usize]
}

fn mth_ceil(v: f32) -> f32 {
    let i = v as i32;
    (if v > i as f32 { i + 1 } else { i }) as f32
}

fn java_round(v: f32) -> f32 {
    if v.is_nan() {
        0.0
    } else {
        (f64::from(v) + 0.5)
            .floor()
            .clamp(-2147483648.0, 2147483647.0) as i32 as f32
    }
}

// The type of a provider object, a bare number is a constant.
fn kind(v: &Value) -> Option<&str> {
    v.get("type").and_then(Value::as_str).map(short)
}

fn field<'a>(v: &'a Value, k: &str) -> NumResult<&'a Value> {
    v.get(k).ok_or_else(|| format!("missing {k}"))
}

fn list<'a>(v: &'a Value, k: &str) -> NumResult<&'a Vec<Value>> {
    match v.get(k) {
        Some(Value::Array(a)) if !a.is_empty() => Ok(a),
        _ => Err(format!("{k} needs at least one entry")),
    }
}

// A provider that is a reference to a data pack or vanilla provider by id.
fn resolve(cx: &Cx, v: &Value, dir: &str) -> NumResult<Value> {
    match v {
        Value::String(id) => {
            let id = crate::state::normalize(id);
            if let Some(j) = cx
                .server
                .cmd()
                .library
                .json
                .get(dir)
                .and_then(|m| m.get(&id))
            {
                return Ok(j.clone());
            }
            magnetite_data::files::data_json(&format!("{dir}/{}.json", short(&id)))
                .ok_or_else(|| format!("unknown provider {id}"))
        }
        other => Ok(other.clone()),
    }
}

fn cond(cx: &Cx, v: &Value) -> bool {
    crate::cond::eval_predicate(cx.server, cx.source, v, 0)
}

// The entry of a weighted list picked by weight.
fn weighted<'a>(cx: &mut Cx, v: &'a Value) -> NumResult<&'a Value> {
    let entries = match v.get("distribution") {
        Some(Value::Array(a)) if !a.is_empty() => a,
        _ => return Err("distribution needs at least one entry".into()),
    };
    let weight = |e: &Value| e.get("weight").and_then(Value::as_i64).unwrap_or(1).max(0);
    let total: i64 = entries.iter().map(weight).sum();
    if total <= 0 {
        return Err("distribution has no weight".into());
    }
    let mut pick = cx.rng.bounded(total as u64) as i64;
    for e in entries {
        pick -= weight(e);
        if pick < 0 {
            return field(e, "data");
        }
    }
    field(&entries[entries.len() - 1], "data")
}

// A scoreboard holder name from a name provider.
fn holder(cx: &Cx, v: &Value) -> NumResult<String> {
    match v {
        Value::String(t) => context_name(cx, t),
        Value::Object(o) => match o.get("type").and_then(Value::as_str).map(short) {
            Some("fixed") => Ok(o
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned()),
            _ => context_name(
                cx,
                o.get("target").and_then(Value::as_str).unwrap_or("this"),
            ),
        },
        _ => Err("bad score target".into()),
    }
}

fn context_name(cx: &Cx, target: &str) -> NumResult<String> {
    match target {
        "this" | "attacking_player" | "target_entity" | "interacting_entity" => {
            Ok(cx.source.name.clone())
        }
        other => Err(format!("no {other} in this context")),
    }
}

fn stored(cx: &Cx, v: &Value) -> Option<f64> {
    let id = v.get("storage").and_then(Value::as_str)?;
    let path = crate::nbtpath::NbtPath::parse(v.get("path").and_then(Value::as_str)?).ok()?;
    let root = magnetite_nbt::Tag::Compound(cx.server.cmd().storage_get(id));
    match path.get(&root).ok()?.as_slice() {
        [magnetite_nbt::Tag::Byte(n)] => Some(f64::from(*n)),
        [magnetite_nbt::Tag::Short(n)] => Some(f64::from(*n)),
        [magnetite_nbt::Tag::Int(n)] => Some(f64::from(*n)),
        [magnetite_nbt::Tag::Long(n)] => Some(*n as f64),
        [magnetite_nbt::Tag::Float(n)] => Some(f64::from(*n)),
        [magnetite_nbt::Tag::Double(n)] => Some(*n),
        _ => None,
    }
}

// Numbers an environment attribute of the dimension type holds.
fn attribute(cx: &Cx, v: &Value) -> NumResult<f64> {
    let name = crate::state::normalize(field(v, "attribute")?.as_str().unwrap_or(""));
    let dim = cx.server.current_dimension();
    let t = &magnetite_data::dims::type_of(magnetite_data::dims::id_of(&dim).unwrap_or(0)).json;
    match t.get("attributes").and_then(|a| a.get(&name)) {
        Some(Value::Number(n)) => Ok(n.as_f64().unwrap_or(0.0)),
        Some(Value::Bool(b)) => Ok(f64::from(u8::from(*b))),
        _ => Err(format!("attribute {name} has no number")),
    }
}

// A level based value of an enchantment.
fn level_based(v: &Value, level: i32) -> f32 {
    let num = |x: Option<&Value>| x.and_then(Value::as_f64).unwrap_or(0.0) as f32;
    let lvl = level as f32;
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0) as f32,
        Value::Object(o) => match kind(v).unwrap_or("") {
            "linear" => num(o.get("base")) + num(o.get("per_level_above_first")) * (lvl - 1.0),
            "levels_squared" => lvl * lvl + num(o.get("added")),
            "fraction" => {
                let n = level_based(o.get("numerator").unwrap_or(&Value::Null), level);
                let d = level_based(o.get("denominator").unwrap_or(&Value::Null), level);
                if d == 0.0 { 0.0 } else { n / d }
            }
            "clamped" => level_based(o.get("value").unwrap_or(&Value::Null), level)
                .clamp(num(o.get("min")), num(o.get("max"))),
            "exponent" => num(o.get("base")) * num(o.get("power")).powf(lvl - 1.0),
            "lookup" => match o
                .get("values")
                .and_then(Value::as_array)
                .and_then(|a| a.get((level - 1).max(0) as usize))
            {
                Some(x) if level >= 1 => x.as_f64().unwrap_or(0.0) as f32,
                _ => level_based(o.get("fallback").unwrap_or(&Value::Null), level),
            },
            _ => num(o.get("value")),
        },
        _ => 0.0,
    }
}

/// Evaluates a context int provider.
pub fn int(cx: &mut Cx, v: &Value) -> NumResult<i32> {
    if cx.depth > MAX_DEPTH {
        return Err("provider nests too deep".into());
    }
    cx.depth += 1;
    let r = int_inner(cx, v);
    cx.depth -= 1;
    r
}

fn int_inner(cx: &mut Cx, v: &Value) -> NumResult<i32> {
    let v = &resolve(cx, v, "context_int_provider")?;
    if let Some(n) = v.as_i64() {
        return long_to_int(n);
    }
    let sum_of = |cx: &mut Cx, v: &Value| -> NumResult<Vec<i32>> {
        list(v, "inputs")?.iter().map(|i| int(cx, i)).collect()
    };
    let one = |cx: &mut Cx, k: &str| int(cx, field(v, k)?);
    match kind(v).ok_or("not an int provider")? {
        "constant" => long_to_int(field(v, "value")?.as_i64().ok_or("value is not an int")?),
        "abs" => one(cx, "input")?
            .checked_abs()
            .ok_or_else(|| "Overflow to represent absolute value of Integer.MIN_VALUE".into()),
        "add" => long_to_int(sum_of(cx, v)?.iter().map(|x| i64::from(*x)).sum()),
        "avg" => {
            let a = sum_of(cx, v)?;
            long_to_int(a.iter().map(|x| i64::from(*x)).sum::<i64>() / a.len() as i64)
        }
        "binomial" => {
            let n = one(cx, "n")?;
            let p = float(cx, field(v, "p")?)?;
            Ok((0..n).filter(|_| cx.rng.float() < p).count() as i32)
        }
        "conditional" => {
            let c = cond(cx, field(v, "condition")?);
            match v.get(if c { "on_true" } else { "on_false" }) {
                Some(x) => int(cx, x),
                None if c => Err("missing on_true".into()),
                None => Ok(0),
            }
        }
        "number_dispatcher" => {
            for case in field(v, "cases")?.as_array().into_iter().flatten() {
                if cond(cx, field(case, "condition")?) {
                    return int(cx, field(case, "value")?);
                }
            }
            v.get("default").map_or(Ok(0), |d| int(cx, d))
        }
        "div" => {
            let (a, b) = (one(cx, "left")?, one(cx, "right")?);
            a.checked_div(b).ok_or_else(|| {
                if b == 0 {
                    "/ by zero".into()
                } else {
                    overflow()
                }
            })
        }
        "floor_div" => {
            let (a, b) = (i64::from(one(cx, "left")?), i64::from(one(cx, "right")?));
            if b == 0 {
                return Err("/ by zero".into());
            }
            let q = a / b;
            long_to_int(if a % b != 0 && ((a < 0) != (b < 0)) {
                q - 1
            } else {
                q
            })
            .map_err(|_| overflow())
        }
        "floor_mod" => {
            let (a, b) = (i64::from(one(cx, "left")?), i64::from(one(cx, "right")?));
            if b == 0 {
                return Err("/ by zero".into());
            }
            let m = a % b;
            long_to_int(if m != 0 && ((m < 0) != (b < 0)) {
                m + b
            } else {
                m
            })
        }
        "from_float" => float_to_int(float(cx, field(v, "input")?)?),
        "max" => Ok(sum_of(cx, v)?.into_iter().max().unwrap_or(i32::MIN)),
        "min" => Ok(sum_of(cx, v)?.into_iter().min().unwrap_or(i32::MAX)),
        "mod" => {
            let (a, b) = (one(cx, "left")?, one(cx, "right")?);
            a.checked_rem(b).ok_or_else(|| {
                if b == 0 {
                    "/ by zero".into()
                } else {
                    overflow()
                }
            })
        }
        "mul" => long_to_int(
            sum_of(cx, v)?
                .iter()
                .fold(1i64, |a, x| a.wrapping_mul(i64::from(*x))),
        ),
        "negate" => one(cx, "input")?.checked_neg().ok_or_else(overflow),
        "pow" => {
            let (b, e) = (one(cx, "base")?, one(cx, "exponent")?);
            if b == 0 && e == 0 {
                return Err("Result of 0 to the power of 0 is undefined".into());
            }
            if e < 0 {
                return Err("Negative exponent".into());
            }
            b.checked_pow(e as u32).ok_or_else(overflow)
        }
        "score" => {
            let name = holder(cx, field(v, "target")?)?;
            let objective = field(v, "score")?.as_str().unwrap_or("");
            match cx.server.cmd().scoreboard.get(&name, objective) {
                Some(s) => Ok(s.value),
                None => v.get("fallback").map_or(Ok(0), |f| int(cx, f)),
            }
        }
        "storage" => match stored(cx, v) {
            Some(n) => Ok(n as i32),
            None => v.get("fallback").map_or(Ok(0), |f| int(cx, f)),
        },
        "sub" => one(cx, "left")?
            .checked_sub(one(cx, "right")?)
            .ok_or_else(overflow),
        "uniform" => {
            let (lo, hi) = (one(cx, "min")?, one(cx, "max")?);
            if lo >= hi {
                Ok(lo)
            } else {
                Ok(lo + cx.rng.bounded((i64::from(hi) - i64::from(lo) + 1) as u64) as i32)
            }
        }
        "weighted_list" => {
            let pick = weighted(cx, v)?.clone();
            int(cx, &pick)
        }
        "environment_attribute" => float_to_int(attribute(cx, v)? as f32),
        other => Err(format!("unknown int provider {other}")),
    }
}

/// Evaluates a context float provider.
pub fn float(cx: &mut Cx, v: &Value) -> NumResult<f32> {
    if cx.depth > MAX_DEPTH {
        return Err("provider nests too deep".into());
    }
    cx.depth += 1;
    let r = float_inner(cx, v);
    cx.depth -= 1;
    r
}

fn float_inner(cx: &mut Cx, v: &Value) -> NumResult<f32> {
    let v = &resolve(cx, v, "context_float_provider")?;
    if let Some(n) = v.as_f64() {
        return Ok(n as f32);
    }
    let all = |cx: &mut Cx, v: &Value| -> NumResult<Vec<f32>> {
        list(v, "inputs")?.iter().map(|i| float(cx, i)).collect()
    };
    let one = |cx: &mut Cx, k: &str| float(cx, field(v, k)?);
    match kind(v).ok_or("not a float provider")? {
        "constant" => Ok(field(v, "value")?.as_f64().ok_or("value is not a number")? as f32),
        "abs" => Ok(one(cx, "input")?.abs()),
        "add" => Ok(all(cx, v)?.iter().sum()),
        "avg" => {
            let a = all(cx, v)?;
            Ok(a.iter().sum::<f32>() / a.len() as f32)
        }
        "ceil" => Ok(mth_ceil(one(cx, "input")?)),
        "conditional" => {
            let c = cond(cx, field(v, "condition")?);
            match v.get(if c { "on_true" } else { "on_false" }) {
                Some(x) => float(cx, x),
                None if c => Err("missing on_true".into()),
                None => Ok(0.0),
            }
        }
        "number_dispatcher" => {
            for case in field(v, "cases")?.as_array().into_iter().flatten() {
                if cond(cx, field(case, "condition")?) {
                    return float(cx, field(case, "value")?);
                }
            }
            v.get("default").map_or(Ok(0.0), |d| float(cx, d))
        }
        "cos" => Ok(mth_cos(one(cx, "input")?)),
        "sin" => Ok(mth_sin(one(cx, "input")?)),
        "div" => Ok(one(cx, "left")? / one(cx, "right")?),
        "enchantment_level" => Ok(level_based(
            field(v, "amount")?,
            cx.enchant_level.unwrap_or(0),
        )),
        "environment_attribute" => Ok(attribute(cx, v)? as f32),
        "floor" => Ok(one(cx, "input")?.floor()),
        "from_int" => Ok(int(cx, field(v, "input")?)? as f32),
        "length" => Ok(all(cx, v)?.iter().map(|x| x * x).sum::<f32>().sqrt()),
        "max" => Ok(all(cx, v)?.into_iter().fold(f32::NEG_INFINITY, f32::max)),
        "min" => Ok(all(cx, v)?.into_iter().fold(f32::INFINITY, f32::min)),
        "mod" => {
            let (a, b) = (one(cx, "left")?, one(cx, "right")?);
            Ok(if b == 0.0 { f32::NAN } else { a % b })
        }
        "mul" => Ok(all(cx, v)?.iter().product()),
        "negate" => Ok(-one(cx, "input")?),
        "pow" => {
            let (b, e) = (one(cx, "base")?, one(cx, "exponent")?);
            Ok(if b == 0.0 && e == 0.0 {
                f32::NAN
            } else {
                f64::from(b).powf(f64::from(e)) as f32
            })
        }
        "round" => Ok(java_round(one(cx, "input")?)),
        "sqrt" => Ok(f64::from(one(cx, "input")?).sqrt() as f32),
        "storage" => match stored(cx, v) {
            Some(n) => Ok(n as f32),
            None => v.get("fallback").map_or(Ok(0.0), |f| float(cx, f)),
        },
        "sub" => Ok(one(cx, "left")? - one(cx, "right")?),
        "truncate" => {
            let x = one(cx, "input")?;
            Ok(if x > 0.0 { x.floor() } else { x.ceil() })
        }
        "uniform" => {
            let (lo, hi) = (one(cx, "min")?, one(cx, "max")?);
            Ok(if lo >= hi {
                lo
            } else {
                cx.rng.float() * (hi - lo) + lo
            })
        }
        "weighted_list" => {
            let pick = weighted(cx, v)?.clone();
            float(cx, &pick)
        }
        other => Err(format!("unknown float provider {other}")),
    }
}
