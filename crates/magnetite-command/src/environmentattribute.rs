use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::server::AttributeLayers;

type R = Result<i32, CommandError>;

/// Registry the attribute argument reads, like Registries.ENVIRONMENT_ATTRIBUTE.
const REGISTRY: &str = "minecraft:environment_attribute";

/// Prints an environment attribute and each of its layers, like EnvironmentAttributeCommand.
pub fn environmentattribute(c: &mut Ctx) -> R {
    let raw = c.arg("attribute").unwrap_or("");
    if !crate::complete::valid_identifier(raw) {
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
    // Vec3Argument centers whole block coordinates, the source position stands in without one.
    let pos = crate::playsound::vec3(c, "pos")?;
    let Some(found) = c.server.environment_attribute(&id, pos) else {
        return Err(text("Magnetite cannot read environment attributes here").into());
    };
    for line in lines(&id, &found) {
        c.ok(text(line), false);
    }
    Ok(1)
}

/// The lines the command sends, the value first and then one per layer.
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
mod tests {
    use super::*;
    use crate::server::AttributeLayer;

    fn layer(
        index: Option<usize>,
        kind: &str,
        modifier: Option<&str>,
        value: &str,
    ) -> AttributeLayer {
        AttributeLayer {
            index,
            kind: kind.into(),
            modifier: modifier.map(str::to_owned),
            value: value.into(),
            disabled: false,
        }
    }

    #[test]
    fn lines_follow_the_vanilla_layout() {
        let mut timeline = layer(Some(1), "Timeline", Some("multiply(0.2667)"), "4.0000");
        timeline.disabled = true;
        let found = AttributeLayers {
            value: "15.0000".into(),
            layers: vec![
                layer(None, "Base value", None, "15.0000"),
                layer(Some(0), "Biome", Some("minecraft:plains"), "15.0000"),
                timeline,
                layer(Some(2), "Time-based", None, "15.0000"),
            ],
        };
        assert_eq!(
            lines("minecraft:gameplay/sky_light_level", &found),
            [
                "minecraft:gameplay/sky_light_level = 15.0000",
                "  Base value -> 15.0000",
                "  0. Biome minecraft:plains -> 15.0000",
                "  [disabled] 1. Timeline multiply(0.2667) -> 4.0000",
                "  2. Time-based -> 15.0000",
            ]
        );
    }
}
