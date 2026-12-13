use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::num;

type R = Result<i32, CommandError>;

pub fn compute(c: &mut Ctx) -> R {
    use crate::numbers::{Cx, float, int};
    let lits = c.lits();
    let is_float = lits.contains(&"float");
    let raw = c.arg("provider").unwrap_or("").trim().to_owned();
    // A provider is a number, an inline object or the id of a data pack or vanilla provider.
    let (name, json) = if raw.starts_with('{') || raw.starts_with('[') {
        (
            None,
            crate::snbt::parse(&raw)
                .ok()
                .map(|t| crate::util::definition_json(&t)),
        )
    } else if let Ok(n) = raw.parse::<f64>() {
        (
            None,
            serde_json::Number::from_f64(n).map(serde_json::Value::Number),
        )
    } else {
        (
            Some(crate::state::normalize(&raw)),
            Some(serde_json::Value::String(raw.clone())),
        )
    };
    let invalid = |name: &Option<String>, v: &str| match name {
        Some(n) => tr(
            "command.compute.result.named.invalid",
            vec![text(n), text(v)],
        ),
        None => tr("command.compute.result.unnamed.invalid", vec![text(v)]),
    };
    let Some(json) = json else {
        return Err(invalid(&name, "unreadable").into());
    };
    let mut cx = Cx::new(&*c.server, c.source);
    let (result, original) = if is_float {
        let scale: f32 = c.arg("scale").and_then(|v| v.parse().ok()).unwrap_or(1.0);
        match float(&mut cx, &json) {
            Ok(v) if v.is_finite() => ((v * scale).floor() as i32, Some(v)),
            Ok(v) => return Err(invalid(&name, &v.to_string()).into()),
            Err(e) => return Err(invalid(&name, &e).into()),
        }
    } else {
        match int(&mut cx, &json) {
            Ok(v) => (v, None),
            Err(e) => return Err(invalid(&name, &e).into()),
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
