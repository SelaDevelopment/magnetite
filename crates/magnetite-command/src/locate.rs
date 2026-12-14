use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{failed, num};
use magnetite_text::{HoverEvent, NamedColor};

type R = Result<i32, CommandError>;

pub fn locate(c: &mut Ctx) -> R {
    let lits = c.lits();
    let kind = lits.get(1).copied().unwrap_or("structure");
    let arg = c.arg(kind).unwrap_or("");
    let id = if arg.starts_with('#') {
        arg.to_owned()
    } else {
        crate::state::normalize(arg)
    };
    let tag = id.strip_prefix('#').map(crate::state::normalize);
    let (data, tags) = match kind {
        "structure" => ("worldgen/structure", "worldgen/structure"),
        "biome" => ("worldgen/biome", "worldgen/biome"),
        _ => ("", "point_of_interest_type"),
    };
    let short = |s: &str| s.strip_prefix("minecraft:").unwrap_or(s).to_owned();
    let valid = match &tag {
        Some(t) => magnetite_data::files::data(&format!("tags/{tags}/{}.json", short(t))).is_some(),
        None if kind == "poi" => magnetite_data::poi::by_name(&id).is_some(),
        None if kind == "biome" => magnetite_data::biomes::id_of(&id).is_some(),
        None => magnetite_data::files::data(&format!("{data}/{}.json", short(&id))).is_some(),
    };
    if !valid && kind == "structure" {
        return Err(failed("commands.locate.structure.invalid", text(&id)));
    }
    if !valid && matches!(kind, "biome" | "poi") {
        return Err(failed("argument.resource_or_id.invalid", text(&id)));
    }
    let origin = [
        c.source.pos[0].floor() as i32,
        c.source.pos[1].floor() as i32,
        c.source.pos[2].floor() as i32,
    ];
    let Some((pos, found)) = c.server.locate(kind, &id, origin) else {
        return Err(failed(
            &format!("commands.locate.{kind}.not_found"),
            text(&id),
        ));
    };
    // Vanilla shows the height and a 3D distance for biomes only.
    let with_y = kind == "biome";
    let sq = |i: usize| i64::from(pos[i] - origin[i]).pow(2);
    let dist = if with_y {
        ((sq(0) + sq(1) + sq(2)) as f32).sqrt()
    } else {
        ((sq(0) + sq(2)) as f32).sqrt()
    }
    .floor() as i32;
    let found = match &tag {
        Some(t) => format!("#{t} ({found})"),
        None => found,
    };
    let y = if with_y {
        pos[1].to_string()
    } else {
        "~".into()
    };
    let mut coords = crate::util::bracketed(tr(
        "chat.coordinates",
        vec![num(pos[0]), text(y), num(pos[2])],
    ))
    .color(NamedColor::Green);
    coords.style.hover = Some(Box::new(HoverEvent::Text(tr(
        "chat.coordinates.tooltip",
        vec![],
    ))));
    c.ok(
        tr(
            &format!("commands.locate.{kind}.success"),
            vec![text(found), coords, num(dist)],
        ),
        false,
    );
    Ok(dist)
}
