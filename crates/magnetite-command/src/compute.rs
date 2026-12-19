use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::numbers::{Cx, NumError, float, int};
use crate::util::{failed, num};
use magnetite_nbt::Tag;
use serde_json::{Number, Value};

type R = Result<i32, CommandError>;

// The provider argument with its id when it names one.
fn provider(c: &Ctx) -> Result<(Option<String>, Value), CommandError> {
    let raw = c.arg("provider").unwrap_or("").trim();
    let unread = |why: &str| failed("argument.resource_or_id.failed_to_parse", text(why));
    if raw.starts_with('{') || raw.starts_with('[') {
        let tag = crate::snbt::parse(raw).map_err(|_| unread(raw))?;
        return Ok((None, crate::util::definition_json(&tag)));
    }
    if let Ok(n) = raw.parse::<f64>() {
        let whole = raw.parse::<i64>().map(Number::from).ok();
        let n = whole.or_else(|| Number::from_f64(n));
        return Ok((None, Value::Number(n.ok_or_else(|| unread(raw))?)));
    }
    let id = crate::state::normalize(raw);
    Ok((Some(id), Value::String(raw.to_owned())))
}

// What the block or entity before the provider adds.
fn scene<'s>(c: &'s Ctx) -> Result<Cx<'s>, CommandError> {
    let mut cx = Cx::new(&*c.server, c.source);
    if c.arg("computePos").is_some() {
        cx.block = Some(c.loaded_pos("computePos")?);
    }
    if c.arg("computeTarget").is_some() {
        cx.target = Some(c.targets("computeTarget", false, true)?.remove(0));
    }
    Ok(cx)
}

fn broken(why: &str) -> CommandError {
    failed("argument.resource_or_id.failed_to_parse", text(why))
}

/// The number data modify stores. A number without a result is zero.
pub(crate) fn tag(c: &Ctx) -> Result<Tag, CommandError> {
    let (_, json) = provider(c)?;
    let mut cx = scene(c)?;
    Ok(if c.has("float") {
        Tag::Float(match float(&mut cx, &json) {
            Ok(v) if v.is_finite() => v,
            Err(NumError::Broken(why)) => return Err(broken(&why)),
            _ => 0.0,
        })
    } else {
        Tag::Int(match int(&mut cx, &json) {
            Ok(v) => v,
            Err(NumError::Broken(why)) => return Err(broken(&why)),
            Err(NumError::Math(_)) => 0,
        })
    })
}

/// The compute command.
pub fn compute(c: &mut Ctx) -> R {
    let is_float = c.has("float");
    let (name, json) = provider(c)?;
    let invalid = |name: &Option<String>, v: &str| match name {
        Some(n) => tr(
            "command.compute.result.named.invalid",
            vec![text(n), text(v)],
        ),
        None => tr("command.compute.result.unnamed.invalid", vec![text(v)]),
    };
    let wrong = |e: NumError| match e {
        NumError::Broken(why) => broken(&why),
        NumError::Math(why) => invalid(&name, &why).into(),
    };
    let mut cx = scene(c)?;
    let (result, original) = if is_float {
        let scale: f32 = c.arg("scale").and_then(|v| v.parse().ok()).unwrap_or(1.0);
        match float(&mut cx, &json) {
            Ok(v) if v.is_finite() => ((v * scale).floor() as i32, Some(v)),
            Ok(v) => {
                let shown = crate::snbt::java_float(f64::from(v), true);
                return Err(invalid(&name, &shown).into());
            }
            Err(e) => return Err(wrong(e)),
        }
    } else {
        match int(&mut cx, &json) {
            Ok(v) => (v, None),
            Err(e) => return Err(wrong(e)),
        }
    };
    let rounded = original.filter(|o| (result as f32) != *o);
    let msg = match (&name, rounded) {
        (Some(n), None) => tr(
            "command.compute.result.named.exact",
            vec![text(n), num(result)],
        ),
        (Some(n), Some(o)) => tr(
            "command.compute.result.named.rounded",
            vec![
                text(n),
                text(crate::snbt::java_float(f64::from(o), true)),
                num(result),
            ],
        ),
        (None, None) => tr("command.compute.result.unnamed.exact", vec![num(result)]),
        (None, Some(o)) => tr(
            "command.compute.result.unnamed.rounded",
            vec![
                text(crate::snbt::java_float(f64::from(o), true)),
                num(result),
            ],
        ),
    };
    c.ok(msg, false);
    Ok(result)
}
