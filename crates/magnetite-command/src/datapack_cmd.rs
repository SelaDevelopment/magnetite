use crate::datapack::{PackChoice, missing_features, read_meta};
use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{failed, num};

type R = Result<i32, CommandError>;

fn pack_ids(c: &Ctx) -> (Vec<String>, Vec<String>) {
    let lib = &c.server.cmd().library;
    let enabled: Vec<String> = lib.packs.iter().map(|(id, _)| id.clone()).collect();
    let available: Vec<String> = lib
        .available
        .iter()
        .map(|(id, _)| id.clone())
        .filter(|id| !enabled.contains(id))
        .collect();
    (enabled, available)
}

// Features a pack needs that this world lacks.
fn missing(c: &Ctx, id: &str) -> Vec<String> {
    let meta = c
        .server
        .world_dir()
        .and_then(|dir| read_meta(&dir.join("datapacks"), id));
    meta.as_ref().map(missing_features).unwrap_or_default()
}

fn pack_list(c: &mut Ctx, what: &str, ids: &[String]) -> R {
    if ids.is_empty() {
        c.ok(
            tr(&format!("commands.datapack.list.{what}.none"), vec![]),
            false,
        );
        return Ok(0);
    }
    let shown: Vec<_> = ids
        .iter()
        .map(|i| crate::util::bracketed(text(i)))
        .collect();
    c.ok(
        tr(
            &format!("commands.datapack.list.{what}.success"),
            vec![num(shown.len()), crate::util::join(shown)],
        ),
        false,
    );
    Ok(ids.len() as i32)
}

// Packs whose features this world has.
fn fitting(c: &Ctx, ids: &[String]) -> Vec<String> {
    let fits = |id: &&String| missing(c, id).is_empty();
    ids.iter().filter(fits).cloned().collect()
}

pub fn datapack(c: &mut Ctx) -> R {
    let lits = c.lits();
    let (enabled, available) = pack_ids(c);
    match lits.get(1).copied().unwrap_or("") {
        "list" => match lits.get(2).copied() {
            Some("available") => {
                let fits: Vec<String> = fitting(c, &available);
                pack_list(c, "available", &fits)
            }
            Some("enabled") => pack_list(c, "enabled", &enabled),
            _ => {
                let available = fitting(c, &available);
                let n = enabled.len() + available.len();
                let en: Vec<_> = enabled
                    .iter()
                    .map(|i| crate::util::bracketed(text(i)))
                    .collect();
                let av: Vec<_> = available
                    .iter()
                    .map(|i| crate::util::bracketed(text(i)))
                    .collect();
                if n == 0 {
                    c.ok(tr("commands.datapack.list.available.none", vec![]), false);
                } else {
                    c.ok(
                        tr(
                            "commands.datapack.list.enabled.success",
                            vec![num(en.len()), crate::util::join(en)],
                        ),
                        false,
                    );
                    if av.is_empty() {
                        c.ok(tr("commands.datapack.list.available.none", vec![]), false);
                    } else {
                        c.ok(
                            tr(
                                "commands.datapack.list.available.success",
                                vec![num(av.len()), crate::util::join(av)],
                            ),
                            false,
                        );
                    }
                }
                Ok(n as i32)
            }
        },
        "enable" => {
            let name = c.arg("name").unwrap_or("").trim_matches('"').to_owned();
            if enabled.contains(&name) {
                return Err(failed("commands.datapack.enable.failed", text(&name)));
            }
            if !available.contains(&name) {
                return Err(failed("commands.datapack.unknown", text(&name)));
            }
            let missing = missing(c, &name);
            if !missing.is_empty() {
                let args = vec![text(&name), text(missing.join(", "))];
                return Err(tr("commands.datapack.enable.failed.no_flags", args).into());
            }
            let mut list = enabled.clone();
            let existing = c.arg("existing").map(|s| s.trim_matches('"').to_owned());
            let at = if let Some(e) = existing {
                let i = list
                    .iter()
                    .position(|x| *x == e)
                    .ok_or_else(|| failed("commands.datapack.unknown", text(&e)))?;
                if c.has("after") { i + 1 } else { i }
            } else if c.has("first") {
                1.min(list.len())
            } else {
                list.len()
            };
            list.insert(at, name.clone());
            set_packs(c, list);
            c.ok(
                tr(
                    "commands.datapack.modify.enable",
                    vec![crate::util::bracketed(text(&name))],
                ),
                true,
            );
            Ok(1)
        }
        "disable" => {
            let name = c.arg("name").unwrap_or("").trim_matches('"').to_owned();
            if name == "vanilla" {
                return Err(failed(
                    "commands.datapack.disable.failed.feature",
                    text(&name),
                ));
            }
            if !enabled.contains(&name) {
                if available.contains(&name) {
                    return Err(failed("commands.datapack.disable.failed", text(&name)));
                }
                return Err(failed("commands.datapack.unknown", text(&name)));
            }
            let list: Vec<String> = enabled.into_iter().filter(|x| *x != name).collect();
            set_packs(c, list);
            c.ok(
                tr(
                    "commands.datapack.modify.disable",
                    vec![crate::util::bracketed(text(&name))],
                ),
                true,
            );
            Ok(1)
        }
        _ => create_pack(c),
    }
}

fn set_packs(c: &mut Ctx, list: Vec<String>) {
    let list: Vec<String> = list.into_iter().filter(|x| x != "vanilla").collect();
    let cmd = c.server.cmd_mut();
    let known: Vec<String> = cmd.library.available.iter().map(|p| p.0.clone()).collect();
    cmd.pack_choice = Some(PackChoice::new(list, &known));
    cmd.dirty = true;
    c.server.reload_datapacks();
}

fn create_pack(c: &mut Ctx) -> R {
    let id = c.arg("id").unwrap_or("").trim_matches('"').to_owned();
    let valid = !id.is_empty()
        && id != "."
        && id != ".."
        && !id.contains(['/', '\u{5c}', ':', '*', '?', '"', '<', '>', '|']);
    if !valid {
        return Err(failed("commands.datapack.create.invalid_name", text(&id)));
    }
    let Some(dir) = c.server.world_dir() else {
        return Err(failed("commands.datapack.create.io_failure", text(&id)));
    };
    let pack = dir.join("datapacks").join(&id);
    if pack.exists() {
        return Err(failed("commands.datapack.create.already_exists", text(&id)));
    }
    let desc = crate::util::component(c.arg("description").unwrap_or(""));
    let format = magnetite_data::version::DATA_PACK_FORMAT.0;
    let meta = serde_json::json!({"pack": {"description": desc.to_json(), "min_format": format, "max_format": format}});
    let ok = std::fs::create_dir_all(pack.join("data")).is_ok()
        && std::fs::write(
            pack.join("pack.mcmeta"),
            serde_json::to_string_pretty(&meta).unwrap_or_default(),
        )
        .is_ok();
    if !ok {
        return Err(failed("commands.datapack.create.io_failure", text(&id)));
    }
    c.ok(
        tr("commands.datapack.create.success", vec![text(&id)]),
        true,
    );
    Ok(1)
}
