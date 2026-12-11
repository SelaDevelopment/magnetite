use crate::dispatch::CommandError;
use crate::lang::{text, tr};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::ScoreNumberFormat;
use magnetite_text::Component;
use serde_json::Value;

/// Lowest and highest build y of a dimension by key, the overworld for unknown keys.
pub fn y_range(dim: &str) -> (i32, i32) {
    use magnetite_data::dims;
    dims::y_range(dims::id_of(dim).unwrap_or(dims::OVERWORLD))
}

/// True when a block y is inside the build height of a dimension, by key.
pub fn in_world(dim: &str, y: i32) -> bool {
    let (min, max) = y_range(dim);
    (min..=max).contains(&y)
}

/// True when a block is inside the build height and the 30 million block border, like Level.isInWorldBounds.
pub fn in_bounds(dim: &str, p: [i32; 3]) -> bool {
    let flat = |v: i32| (-30_000_000..30_000_000).contains(&v);
    in_world(dim, p[1]) && flat(p[0]) && flat(p[2])
}

/// Checks a block like vanilla getLoadedBlockPos, an unloaded chunk fails before the world bounds.
pub fn loaded_pos(
    server: &dyn crate::server::Server,
    dim: &str,
    p: [i32; 3],
) -> Result<[i32; 3], crate::dispatch::CommandError> {
    if !server.is_loaded(p) {
        return Err(crate::lang::tr("argument.pos.unloaded", vec![]).into());
    }
    if !in_bounds(dim, p) {
        return Err(crate::lang::tr("argument.pos.outofworld", vec![]).into());
    }
    Ok(p)
}

/// JSON form of a tag, used to read saved components.
pub fn nbt_to_json(t: &Tag) -> Value {
    match t {
        Tag::Byte(v) => Value::Bool(*v != 0),
        Tag::Short(v) => Value::from(*v),
        Tag::Int(v) => Value::from(*v),
        Tag::Long(v) => Value::from(*v),
        Tag::Float(v) => Value::from(*v),
        Tag::Double(v) => Value::from(*v),
        Tag::String(s) => Value::String(s.clone()),
        Tag::List(l) => Value::Array(l.iter().map(nbt_to_json).collect()),
        Tag::Compound(c) => {
            Value::Object(c.iter().map(|(k, v)| (k.clone(), nbt_to_json(v))).collect())
        }
        Tag::ByteArray(a) => Value::Array(a.iter().map(|v| Value::from(*v)).collect()),
        Tag::IntArray(a) => Value::Array(a.iter().map(|v| Value::from(*v)).collect()),
        Tag::LongArray(a) => Value::Array(a.iter().map(|v| Value::from(*v)).collect()),
    }
}

/// Tag form of JSON, booleans become bytes.
pub fn json_to_nbt(v: &Value) -> Tag {
    match v {
        Value::Bool(b) => Tag::Byte(i8::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) => i32::try_from(i).map_or(Tag::Long(i), Tag::Int),
            None => Tag::Double(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => Tag::String(s.clone()),
        Value::Array(a) => Tag::List(a.iter().map(json_to_nbt).collect()),
        Value::Object(m) => {
            Tag::Compound(m.iter().map(|(k, v)| (k.clone(), json_to_nbt(v))).collect())
        }
        Value::Null => Tag::String(String::new()),
    }
}

/// Component from a saved tag.
pub fn component_from_nbt(t: &Tag) -> Component {
    match t {
        Tag::String(s) => text(s.clone()),
        other => Component::from_json(&nbt_to_json(other)),
    }
}

/// Saved form of a score number format.
pub fn format_to_nbt(f: &ScoreNumberFormat) -> Tag {
    let mut c = Compound::new();
    match f {
        ScoreNumberFormat::Blank => {
            c.insert("type".into(), Tag::String("minecraft:blank".into()));
        }
        ScoreNumberFormat::Fixed(v) => {
            c.insert("type".into(), Tag::String("minecraft:fixed".into()));
            c.insert("value".into(), v.to_nbt());
        }
        ScoreNumberFormat::Styled(s) => {
            c.insert("type".into(), Tag::String("minecraft:styled".into()));
            if let Tag::Compound(style) = s {
                for (k, v) in style {
                    c.insert(k.clone(), v.clone());
                }
            }
        }
    }
    Tag::Compound(c)
}

/// Score number format from its saved form.
pub fn format_from_nbt(t: &Tag) -> Option<ScoreNumberFormat> {
    let c = t.as_compound()?;
    match c.get("type")?.as_str()? {
        "minecraft:blank" | "blank" => Some(ScoreNumberFormat::Blank),
        "minecraft:fixed" | "fixed" => Some(ScoreNumberFormat::Fixed(component_from_nbt(
            c.get("value")?,
        ))),
        "minecraft:styled" | "styled" => {
            let mut style = c.clone();
            style.shift_remove("type");
            Some(ScoreNumberFormat::Styled(Tag::Compound(style)))
        }
        _ => None,
    }
}

/// Scoreboard name of an entity, the name for players and the UUID otherwise.
pub fn holder_name(t: &crate::selector::Target) -> String {
    if t.is_player() {
        t.name.clone()
    } else {
        t.uuid.to_string()
    }
}

/// Wraps a component in square brackets like vanilla does for formatted names.
pub fn bracketed(c: Component) -> Component {
    text("[").append(c).append(text("]"))
}

/// Joins components with a comma and a space.
pub fn join(list: Vec<Component>) -> Component {
    let mut out = text("");
    let n = list.len();
    for (i, c) in list.into_iter().enumerate() {
        out = out.append(c);
        if i + 1 < n {
            out = out.append(text(", "));
        }
    }
    out
}

/// Parses a style given as JSON or SNBT into the compound the number format packet carries.
pub fn parse_style(s: &str) -> Option<Tag> {
    let json: Result<Value, _> = serde_json::from_str(s);
    match json {
        Ok(v @ Value::Object(_)) => Some(json_to_nbt(&v)),
        _ => crate::snbt::parse(s)
            .ok()
            .filter(|t| t.as_compound().is_some()),
    }
}

pub(crate) fn num(n: impl std::fmt::Display) -> Component {
    text(n.to_string())
}

pub(crate) fn err(key: &str) -> CommandError {
    tr(key, vec![]).into()
}

pub(crate) fn component(raw: &str) -> Component {
    match serde_json::from_str::<serde_json::Value>(raw) {
        Ok(v) => Component::from_json(&v),
        Err(_) => match crate::snbt::parse(raw) {
            Ok(t) if !matches!(t, magnetite_nbt::Tag::String(_)) => {
                Component::from_json(&nbt_to_json(&t))
            }
            Ok(magnetite_nbt::Tag::String(s)) => text(s),
            _ => text(raw),
        },
    }
}

pub(crate) fn failed(key: &str, arg: Component) -> CommandError {
    tr(key, vec![arg]).into()
}
