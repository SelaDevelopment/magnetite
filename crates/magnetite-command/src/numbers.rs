#![doc = "Number providers of the compute command, every context int and float provider type."]

use crate::selector::{Source, Target};
use crate::server::{Scene, Server};
use crate::util::holder_name;
use magnetite_nbt::Tag;
use serde_json::Value;

/// Why a provider gave no number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumError {
    /// The provider itself is wrong.
    Broken(String),
    /// The numbers have no result.
    Math(String),
}

impl From<String> for NumError {
    fn from(why: String) -> Self {
        Self::Broken(why)
    }
}

impl From<&str> for NumError {
    fn from(why: &str) -> Self {
        Self::Broken(why.to_owned())
    }
}

impl NumError {
    /// The reason as text.
    pub fn text(&self) -> &str {
        match self {
            Self::Broken(why) | Self::Math(why) => why,
        }
    }
}

/// A number or why there is none.
pub type NumResult<T> = Result<T, NumError>;

fn math(why: impl Into<String>) -> NumError {
    NumError::Math(why.into())
}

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

/// What a provider can look at.
pub struct Cx<'a> {
    /// The game.
    pub server: &'a dyn Server,
    /// Who runs the command.
    pub source: &'a Source,
    /// Random numbers.
    pub rng: Rng,
    /// Enchantment level of the context.
    pub enchant_level: Option<i32>,
    /// Entity the context names.
    pub target: Option<Target>,
    /// Block the context names.
    pub block: Option<[i32; 3]>,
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
            target: None,
            block: None,
            depth: 0,
        }
    }
}

const MAX_DEPTH: u32 = 64;

fn overflow() -> NumError {
    math("integer overflow")
}

fn by_zero() -> NumError {
    math("/ by zero")
}

fn long_to_int(v: i64) -> NumResult<i32> {
    i32::try_from(v).map_err(|_| math(format!("Value {v} can't be safely converted to int")))
}

fn float_to_int(v: f32) -> NumResult<i32> {
    if !v.is_finite() {
        return Err(math(format!("Value {v} can't be safely converted to int")));
    }
    long_to_int(v as i64)
}

fn short(t: &str) -> &str {
    t.strip_prefix("minecraft:").unwrap_or(t)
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

// The type of a provider object.
fn kind(v: &Value) -> Option<&str> {
    v.get("type").and_then(Value::as_str).map(short)
}

fn field<'a>(v: &'a Value, k: &str) -> NumResult<&'a Value> {
    v.get(k).ok_or_else(|| format!("missing {k}").into())
}

fn list<'a>(v: &'a Value, k: &str) -> NumResult<&'a Vec<Value>> {
    match v.get(k) {
        Some(Value::Array(a)) if !a.is_empty() => Ok(a),
        _ => Err(format!("{k} needs at least one entry").into()),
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
                .ok_or_else(|| format!("unknown provider {id}").into())
        }
        other => Ok(other.clone()),
    }
}

fn cond(cx: &Cx, v: &Value) -> bool {
    let scene = Scene {
        this: cx.source.player,
        pos: cx.source.pos,
        target: cx.target.as_ref().map(|t| t.id),
        block: cx.block,
    };
    cx.server.test_condition(v, &scene)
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
fn holder(cx: &Cx, v: &Value) -> NumResult<Option<String>> {
    match v {
        Value::String(t) => context_name(cx, t),
        Value::Object(o) => match o.get("type").and_then(Value::as_str).map(short) {
            Some("fixed") => Ok(o.get("name").and_then(Value::as_str).map(str::to_owned)),
            _ => context_name(
                cx,
                o.get("target").and_then(Value::as_str).unwrap_or("this"),
            ),
        },
        _ => Err("bad score target".into()),
    }
}

fn context_name(cx: &Cx, target: &str) -> NumResult<Option<String>> {
    match (target, &cx.target) {
        ("this", _) => {
            let own = cx.source.player.and_then(|id| cx.server.entity(id));
            Ok(own.as_ref().map(holder_name))
        }
        ("target_entity", Some(t)) => Ok(Some(holder_name(t))),
        (other, _) => Err(format!("no {other} in this context").into()),
    }
}

fn stored(cx: &Cx, v: &Value) -> Option<Tag> {
    let id = v.get("storage").and_then(Value::as_str)?;
    let path = crate::nbtpath::NbtPath::parse(v.get("path").and_then(Value::as_str)?).ok()?;
    let root = Tag::Compound(cx.server.cmd().storage_get(id));
    let mut found = path.get(&root).ok()?;
    found.pop().filter(|_| found.is_empty())
}

// A stored number as a whole one.
fn whole(tag: &Tag) -> Option<i32> {
    Some(match tag {
        Tag::Byte(n) => i32::from(*n),
        Tag::Short(n) => i32::from(*n),
        Tag::Int(n) => *n,
        Tag::Long(n) => *n as i32,
        Tag::Float(n) => *n as i32,
        Tag::Double(n) => *n as i32,
        _ => return None,
    })
}

// A stored number with its fraction.
fn real(tag: &Tag) -> Option<f32> {
    Some(match tag {
        Tag::Byte(n) => f32::from(*n),
        Tag::Short(n) => f32::from(*n),
        Tag::Int(n) => *n as f32,
        Tag::Long(n) => *n as f32,
        Tag::Float(n) => *n,
        Tag::Double(n) => *n as f32,
        _ => return None,
    })
}

// The number an environment attribute has where the command runs.
fn attribute(cx: &Cx, v: &Value) -> NumResult<f32> {
    let name = crate::state::normalize(field(v, "attribute")?.as_str().unwrap_or(""));
    let found = cx.server.attribute_number(&name, cx.source.pos);
    found.ok_or_else(|| format!("{name} cannot be converted to a float").into())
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
            .ok_or_else(|| math("Overflow to represent absolute value of Integer.MIN_VALUE")),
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
            a.checked_div(b)
                .ok_or_else(|| if b == 0 { by_zero() } else { overflow() })
        }
        "floor_div" => {
            let (a, b) = (i64::from(one(cx, "left")?), i64::from(one(cx, "right")?));
            if b == 0 {
                return Err(by_zero());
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
                return Err(by_zero());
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
            a.checked_rem(b)
                .ok_or_else(|| if b == 0 { by_zero() } else { overflow() })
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
                return Err(math("Result of 0 to the power of 0 is undefined"));
            }
            if e < 0 {
                return Err(math("Negative exponent"));
            }
            b.checked_pow(e as u32).ok_or_else(overflow)
        }
        "score" => {
            let name = holder(cx, field(v, "target")?)?;
            let objective = field(v, "score")?.as_str().unwrap_or("");
            let board = &cx.server.cmd().scoreboard;
            match name.and_then(|n| board.get(&n, objective)) {
                Some(s) => Ok(s.value),
                None => v.get("fallback").map_or(Ok(0), |f| int(cx, f)),
            }
        }
        "storage" => match stored(cx, v).as_ref().and_then(whole) {
            Some(n) => Ok(n),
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
        other => Err(format!("unknown int provider {other}").into()),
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
        "cos" => Ok(magnetite_entity::mth::cos(f64::from(one(cx, "input")?))),
        "sin" => Ok(magnetite_entity::mth::sin(f64::from(one(cx, "input")?))),
        "div" => Ok(one(cx, "left")? / one(cx, "right")?),
        "enchantment_level" => Ok(level_based(
            field(v, "amount")?,
            cx.enchant_level.unwrap_or(0),
        )),
        "environment_attribute" => attribute(cx, v),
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
        "storage" => match stored(cx, v).as_ref().and_then(real) {
            Some(n) => Ok(n),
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
        other => Err(format!("unknown float provider {other}").into()),
    }
}
