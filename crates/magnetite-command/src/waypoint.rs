use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{failed, num};
use magnetite_text::{Component, HoverEvent};

type R = Result<i32, CommandError>;

pub fn waypoint(c: &mut Ctx) -> R {
    let lits = c.lits();
    let dim = c
        .server
        .players()
        .iter()
        .find(|p| Some(p.id) == c.source.player)
        .map_or_else(
            || "minecraft:overworld".to_owned(),
            |p| c.server.dimension_of(p.id),
        );
    if lits.get(1) == Some(&"list") {
        let list: Vec<_> = c
            .server
            .players()
            .into_iter()
            .filter(|p| c.server.dimension_of(p.id) == dim)
            .collect();
        if list.is_empty() {
            c.ok(tr("commands.waypoint.list.empty", vec![text(&dim)]), false);
            return Ok(0);
        }
        let names: Vec<Component> = list
            .iter()
            .map(|p| {
                let mut n = text(&p.name);
                if let Some((Some(rgb), _)) = c.server.cmd().waypoint_icons.get(&p.uuid) {
                    n = n.color(magnetite_text::Color::Rgb(*rgb as u32 & 0xff_ffff));
                }
                n.style.hover = Some(Box::new(HoverEvent::Text(tr(
                    "chat.coordinates.tooltip",
                    vec![],
                ))));
                n
            })
            .collect();
        c.ok(
            tr(
                "commands.waypoint.list.success",
                vec![num(list.len()), text(&dim), crate::util::join(names)],
            ),
            false,
        );
        return Ok(list.len() as i32);
    }
    let t = c.targets("waypoint", false, true)?.remove(0);
    c.server
        .cmd_mut()
        .waypoint_icons
        .entry(t.uuid)
        .or_insert((None, None));
    if c.has("color") {
        if c.has("reset") {
            c.server
                .cmd_mut()
                .waypoint_icons
                .entry(t.uuid)
                .or_insert((None, None))
                .0 = None;
            c.ok(tr("commands.waypoint.modify.color.reset", vec![]), false);
        } else {
            let name = c.arg("color").unwrap_or("").to_owned();
            let rgb = if c.has("hex") {
                i32::from_str_radix(name.trim_start_matches('#'), 16).ok()
            } else {
                magnetite_text::NamedColor::from_name(&name).map(|n| n.rgb() as i32)
            };
            let Some(rgb) = rgb else {
                return Err(failed("argument.color.invalid", text(&name)));
            };
            c.server
                .cmd_mut()
                .waypoint_icons
                .entry(t.uuid)
                .or_insert((None, None))
                .0 = Some(rgb);
            let shown = if c.has("hex") {
                format!("{:06X}", rgb & 0xff_ffff)
            } else {
                name
            };
            c.ok(
                tr(
                    "commands.waypoint.modify.color",
                    vec![text(shown).color(magnetite_text::Color::Rgb(rgb as u32 & 0xff_ffff))],
                ),
                false,
            );
        }
    } else {
        let style = if c.has("reset") {
            None
        } else {
            Some(crate::state::normalize(c.arg("style").unwrap_or("")))
        };
        c.server
            .cmd_mut()
            .waypoint_icons
            .entry(t.uuid)
            .or_insert((None, None))
            .1 = style;
        c.ok(tr("commands.waypoint.modify.style", vec![]), false);
    }
    Ok(0)
}
