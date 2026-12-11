use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{err, failed, num};

type R = Result<i32, CommandError>;

// Whether a registry entry exists in the data files, like a registry lookup of its id.
fn registry_has(dir: &str, id: &str) -> bool {
    let key = id.strip_prefix("minecraft:").unwrap_or(id);
    magnetite_data::files::data(&format!("{dir}/{key}.json")).is_some()
}

pub fn place(c: &mut Ctx) -> R {
    use crate::server::PlaceOp;
    let lits = c.lits();
    let kind = lits.get(1).copied().unwrap_or("feature");
    let origin = c.source.pos;
    let id_of = |c: &Ctx, a: &str| crate::state::normalize(c.arg(a).unwrap_or(""));
    // Features, structures and pools resolve before the position, templates after it, like vanilla.
    let known = match kind {
        "feature" => {
            let id = id_of(c, "feature");
            if !registry_has("worldgen/feature", &id) {
                let registry = text("minecraft:worldgen/feature");
                return Err(tr(
                    "argument.resource_or_id.no_such_element",
                    vec![text(&id), registry],
                )
                .into());
            }
            true
        }
        "structure" => registry_has("worldgen/structure", &id_of(c, "structure")),
        "jigsaw" => registry_has("worldgen/template_pool", &id_of(c, "pool")),
        _ => true,
    };
    if !known {
        let arg = if kind == "jigsaw" { "pool" } else { kind };
        return Err(failed(
            &format!("commands.place.{kind}.invalid"),
            text(id_of(c, arg)),
        ));
    }
    // A given position is checked like getLoadedBlockPos, the source position is taken as is.
    let given = ["pos", "position"].into_iter().find(|a| c.arg(a).is_some());
    let pos = match given {
        Some(a) => c.loaded_pos(a)?,
        None => [
            origin[0].floor() as i32,
            origin[1].floor() as i32,
            origin[2].floor() as i32,
        ],
    };
    let (op, name) = match kind {
        "feature" => {
            let id = id_of(c, "feature");
            (
                PlaceOp::Feature {
                    id: id.clone(),
                    pos,
                },
                id,
            )
        }
        "structure" => {
            let id = id_of(c, "structure");
            (
                PlaceOp::Structure {
                    id: id.clone(),
                    pos,
                },
                id,
            )
        }
        "template" => {
            let id = id_of(c, "template");
            let rotation = match c.arg("rotation").unwrap_or("none") {
                "clockwise_90" => 1,
                "180" => 2,
                "counterclockwise_90" => 3,
                _ => 0,
            };
            let mirror = match c.arg("mirror").unwrap_or("none") {
                "left_right" => 1,
                "front_back" => 2,
                _ => 0,
            };
            let integrity: f32 = c
                .arg("integrity")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1.0);
            (
                PlaceOp::Template {
                    id: id.clone(),
                    pos,
                    rotation,
                    mirror,
                    integrity,
                    seed: c.arg("seed").and_then(|v| v.parse().ok()),
                },
                id,
            )
        }
        _ => {
            let pool = id_of(c, "pool");
            let target = id_of(c, "target");
            let depth: i32 = c
                .arg("max_depth")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1)
                .clamp(1, 20);
            (
                PlaceOp::Jigsaw {
                    pool: pool.clone(),
                    target,
                    depth,
                    pos,
                },
                pool,
            )
        }
    };
    match c.server.place(&op) {
        Ok(()) => {
            let key = format!("commands.place.{kind}.success");
            let args = if kind == "structure" || kind == "feature" || kind == "template" {
                vec![text(&name), num(pos[0]), num(pos[1]), num(pos[2])]
            } else {
                vec![num(pos[0]), num(pos[1]), num(pos[2])]
            };
            c.ok(tr(&key, args), true);
            Ok(1)
        }
        Err(k) if k.ends_with("invalid") => Err(failed(k, text(&name))),
        Err(k) => Err(err(k)),
    }
}
