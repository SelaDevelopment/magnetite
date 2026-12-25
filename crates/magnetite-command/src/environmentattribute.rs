use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::server::AttributeLayers;

type R = Result<i32, CommandError>;

/// Registry the attribute argument reads.
const REGISTRY: &str = "minecraft:environment_attribute";

/// Prints an environment attribute and each of its layers.
pub fn environmentattribute(c: &mut Ctx) -> R {
    let raw = c.arg("attribute").unwrap_or("");
    if !crate::reader::valid_identifier(raw) {
        return Err(tr("argument.id.invalid", vec![]).into());
    }
    let id = crate::state::normalize(raw);
    // An unknown id fails like the resource argument parser.
    if !magnetite_data::registries::ENVIRONMENT_ATTRIBUTE
        .names
        .contains(&id.as_str())
    {
        return Err(tr(
            "argument.resource.not_found",
            vec![text(&id), text(REGISTRY)],
        )
        .into());
    }
    // Vec3Argument centers whole block coordinates.
    let pos = crate::playsound::vec3(c, "pos")?;
    let Some(found) = c.server.environment_attribute(&id, pos) else {
        return Err(text("Magnetite cannot read environment attributes here").into());
    };
    for line in lines(&id, &found) {
        c.ok(text(line), false);
    }
    Ok(1)
}

/// The lines the command sends.
pub fn lines(id: &str, found: &AttributeLayers) -> Vec<String> {
    let mut out = vec![format!("{id} = {}", found.value)];
    for l in &found.layers {
        let prefix = if l.disabled { "  [disabled] " } else { "  " };
        let index = l.index.map(|i| format!("{i}. ")).unwrap_or_default();
        let modifier = l
            .modifier
            .as_ref()
            .map(|m| format!(" {m}"))
            .unwrap_or_default();
        out.push(format!(
            "{prefix}{index}{}{modifier} -> {}",
            l.kind, l.value
        ));
    }
    out
}

#[cfg(test)]
mod tests {}
