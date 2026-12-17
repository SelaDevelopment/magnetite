// Data packs for the Paper DatapackManager. Changes reload the packs on the next tick.

use crate::game::Game;
use crate::host::GameHost;
use magnetite_command::datapack::{PackChoice, missing_features, plugin_packs, read_meta};
use magnetite_jvm::wire::{WireReader, WireWriter};
use serde_json::Value;
use std::path::Path;

/// Sub operations of the data pack host call.
pub(crate) mod sub {
    pub const LIST: i32 = 0;
    pub const SET_ENABLED: i32 = 1;
    pub const REFRESH: i32 = 2;
}

/// Pack sources in the order of the Paper DatapackSource constants.
mod source {
    pub const BUILT_IN: i32 = 1;
    pub const FEATURE: i32 = 2;
    pub const WORLD: i32 = 3;
    pub const PLUGIN: i32 = 5;
}

/// Pack compatibility in the order of the Paper Datapack Compatibility enum.
mod compat {
    pub const TOO_OLD: i32 = 0;
    pub const TOO_NEW: i32 = 1;
    pub const COMPATIBLE: i32 = 2;
}

/// The data pack format of this release.
const GAME_FORMAT: (i32, i32) = magnetite_data::version::DATA_PACK_FORMAT;
/// The last data pack format without minor versions.
const LAST_PRE_MINOR: i32 = 81;
const VANILLA: &str = "vanilla";
/// The experiments of the game. Magnetite cannot turn them on.
const EXPERIMENTS: [&str; 3] = [
    "minecart_improvements",
    "redstone_experiments",
    "trade_rebalance",
];

fn text(r: &mut WireReader<'_>) -> Result<String, i32> {
    r.str().map(str::to_owned).ok_or(-1)
}

// A pack format.
fn pack_format(v: &Value, default_minor: i32) -> Option<(i32, i32)> {
    let n = |v: &Value| {
        v.as_i64()
            .and_then(|x| i32::try_from(x).ok())
            .filter(|x| *x >= 0)
    };
    match v {
        Value::Array(a) if a.len() == 1 => Some((n(&a[0])?, default_minor)),
        Value::Array(a) if a.len() >= 2 => Some((n(&a[0])?, n(&a[1])?)),
        v => Some((n(v)?, default_minor)),
    }
}

// An inclusive integer range.
fn int_range(v: &Value) -> Option<(i32, i32)> {
    let n = |v: &Value| v.as_i64().and_then(|x| i32::try_from(x).ok());
    match v {
        Value::Array(a) if a.len() == 2 => Some((n(&a[0])?, n(&a[1])?)),
        Value::Object(o) => Some((n(o.get("min_inclusive")?)?, n(o.get("max_inclusive")?)?)),
        v => n(v).map(|x| (x, x)),
    }
}

// The main pack_format must sit in the declared range.
fn format_in_range(format: Option<i32>, min: i32, max: i32) -> bool {
    format.is_none_or(|f| f >= min && f <= max && f >= 15)
}

/// The formats a pack.mcmeta declares. None when it does not validate.
fn declared_formats(pack: &Value) -> Option<((i32, i32), (i32, i32))> {
    let min = pack.get("min_format").map(|v| pack_format(v, 0));
    let max = pack.get("max_format").map(|v| pack_format(v, i32::MAX));
    let format = match pack.get("pack_format") {
        Some(v) => Some(i32::try_from(v.as_i64()?).ok()?),
        None => None,
    };
    let supported = match pack.get("supported_formats") {
        Some(v) => Some(int_range(v)?),
        None => None,
    };
    match (min, max) {
        (Some(min), Some(max)) => {
            let (min, max) = (min?, max?);
            if min > max {
                return None;
            }
            if min.0 > LAST_PRE_MINOR {
                if supported.is_some() || !format_in_range(format, min.0, max.0) {
                    return None;
                }
            } else {
                let s = supported?;
                format?;
                if s.0 != min.0
                    || (s.1 != max.0 && s.1 != LAST_PRE_MINOR)
                    || !format_in_range(format, min.0, max.0)
                {
                    return None;
                }
            }
            Some((min, max))
        }
        (None, None) => {
            if let Some((lo, hi)) = supported {
                if hi > LAST_PRE_MINOR || format.is_none() || !format_in_range(format, lo, hi) {
                    return None;
                }
                Some(((lo, 0), (hi, 0)))
            } else {
                let f = format?;
                (f <= LAST_PRE_MINOR).then_some(((f, 0), (f, 0)))
            }
        }
        _ => None,
    }
}

/// Compatibility of a pack.mcmeta with this version. Unknown counts as too new.
pub(crate) fn compatibility(meta: Option<&Value>) -> i32 {
    let Some((min, max)) = meta.and_then(|m| m.get("pack")).and_then(declared_formats) else {
        return compat::TOO_NEW;
    };
    if max < GAME_FORMAT {
        compat::TOO_OLD
    } else if GAME_FORMAT < min {
        compat::TOO_NEW
    } else {
        compat::COMPATIBLE
    }
}

/// Ids of the packs of plugins and the datapacks folder.
fn scan_ids(dir: &Path) -> Vec<String> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = rd
        .flatten()
        .filter(|e| {
            let p = e.path();
            if p.is_dir() {
                p.join("pack.mcmeta").is_file()
            } else {
                e.file_name().to_string_lossy().ends_with(".zip")
            }
        })
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let plugins = plugin_packs(dir);
    let ids = |first: bool| {
        let packs = plugins.packs.iter().filter(move |p| p.first == first);
        packs.map(|p| p.pack.id.clone())
    };
    let mut out: Vec<String> = ids(true).collect();
    out.extend(names.into_iter().map(|n| format!("file/{n}")));
    out.extend(ids(false));
    out.retain(|id| !plugins.hidden.contains(id));
    out
}

// Packs of the folder the repository knows.
fn available(g: &Game) -> Vec<String> {
    let lib = &g.world.cmd.library;
    if g.world.cmd.loaded {
        lib.available.iter().map(|(id, _)| id.clone()).collect()
    } else {
        scan_ids(&g.store.root.join("datapacks"))
    }
}

/// Enabled packs in load order.
fn enabled(g: &Game) -> Vec<String> {
    let cmd = &g.world.cmd;
    if cmd.loaded {
        return cmd.library.packs.iter().map(|(id, _)| id.clone()).collect();
    }
    let all = available(g);
    let mut out = vec![VANILLA.to_owned()];
    match &cmd.pack_choice {
        Some(choice) => out.extend(choice.order(&all)),
        None => out.extend(all.iter().cloned()),
    }
    let dir = g.store.root.join("datapacks");
    for p in plugin_packs(&dir).packs {
        if p.pack.always && all.contains(&p.pack.id) && !out.contains(&p.pack.id) {
            out.push(p.pack.id);
        }
    }
    out.retain(|id| read_meta(&dir, id).is_none_or(|m| missing_features(&m).is_empty()));
    out
}

fn write_pack(g: &Game, id: &str, on: bool, w: &mut WireWriter) {
    w.str(id);
    if id == VANILLA {
        w.str(r#"{"translate":"dataPack.vanilla.name"}"#)
            .str(r#"{"translate":"dataPack.vanilla.description"}"#)
            .int(source::BUILT_IN)
            .int(0)
            .int(compat::COMPATIBLE)
            .int(1)
            .str("minecraft:vanilla");
    } else if EXPERIMENTS.contains(&id) {
        let text = |part: &str| serde_json::json!({ "translate": format!("dataPack.{id}.{part}") });
        w.str(&text("name").to_string())
            .str(&text("description").to_string())
            .int(source::FEATURE)
            .int(0)
            .int(compat::COMPATIBLE)
            .int(1)
            .str(&format!("minecraft:{id}"));
    } else {
        let dir = g.store.root.join("datapacks");
        let meta = read_meta(&dir, id);
        let name = id.strip_prefix("file/").unwrap_or(id);
        let ours = plugin_packs(&dir).packs.into_iter();
        let ours = ours.map(|p| (p.pack, p.title)).find(|(p, _)| p.id == id);
        let title = match &ours {
            Some((_, title)) => title.clone(),
            None => serde_json::json!({ "text": name }).to_string(),
        };
        let description = meta
            .as_ref()
            .and_then(|m| m.pointer("/pack/description"))
            .cloned()
            .unwrap_or_else(|| Value::String(String::new()));
        let features: Vec<&str> = meta
            .as_ref()
            .and_then(|m| m.pointer("/features/enabled"))
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let from = ours.as_ref().map_or(source::WORLD, |_| source::PLUGIN);
        w.str(&title)
            .str(&description.to_string())
            .int(from)
            .int(i32::from(ours.is_some_and(|(p, _)| p.always)))
            .int(compatibility(meta.as_ref()))
            .int(features.len() as i32);
        for f in features {
            w.str(f);
        }
    }
    w.int(i32::from(on));
}

impl GameHost {
    /// Handles the data pack host call. It needs the main window.
    pub(crate) fn plugin_datapacks(
        &self,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        match r.int().ok_or(-1)? {
            sub::LIST => crate::world_access::game(|g| {
                let on = enabled(g);
                let mut all = available(g);
                all.push(VANILLA.to_owned());
                all.extend(EXPERIMENTS.map(str::to_owned));
                // The repository lists its packs by id.
                all.sort();
                w.int(all.len() as i32);
                for id in &all {
                    write_pack(g, id, on.contains(id), w);
                }
                w.int(on.len() as i32);
                for id in &on {
                    w.str(id);
                }
            })
            .ok_or(-2)?,
            sub::SET_ENABLED => {
                let id = text(r)?;
                let want = r.int().ok_or(-1)? != 0;
                let changed =
                    crate::world_access::game_mut(|g| set_enabled(g, &id, want)).ok_or(-2)??;
                w.int(i32::from(changed));
            }
            sub::REFRESH => crate::world_access::game_mut(|g| {
                let ids = scan_ids(&g.store.root.join("datapacks"));
                let dir = g.store.root.join("datapacks");
                g.world.cmd.library.available = ids
                    .into_iter()
                    .map(|id| {
                        let d = magnetite_command::datapack::read_meta(&dir, &id)
                            .and_then(|m| m.pointer("/pack/description").cloned())
                            .map(|v| magnetite_text::Component::from_json(&v).plain_text())
                            .unwrap_or_default();
                        (id, d)
                    })
                    .collect();
            })
            .ok_or(-2)?,
            _ => return Err(-1),
        }
        Ok(())
    }
}

/// Enables or disables a pack. Enabled packs go on top.
fn set_enabled(g: &mut Game, id: &str, want: bool) -> Result<bool, i32> {
    if id == VANILLA {
        return Ok(false);
    }
    if !available(g).iter().any(|a| a == id) {
        return Err(-1);
    }
    let mut list: Vec<String> = enabled(g).into_iter().filter(|x| x != VANILLA).collect();
    if list.iter().any(|x| x == id) == want {
        return Ok(false);
    }
    if want {
        list.push(id.to_owned());
    } else {
        list.retain(|x| x != id);
    }
    let known = available(g);
    let cmd = &mut g.world.cmd;
    cmd.pack_choice = Some(PackChoice::new(list, &known));
    cmd.dirty = true;
    // The packs load again on the next tick.
    cmd.loaded = false;
    magnetite_worldgen::structure::template::Template::clear_cache();
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pack_formats_decide_the_compatibility() {
        let c = |pack: Value| compatibility(Some(&json!({ "pack": pack })));
        let g = GAME_FORMAT.0;
        assert_eq!(
            c(json!({"description": "x", "min_format": g, "max_format": g})),
            compat::COMPATIBLE
        );
        assert_eq!(
            c(json!({"description": "x", "min_format": [100, 0], "max_format": 110})),
            compat::TOO_OLD
        );
        assert_eq!(
            c(json!({"description": "x", "min_format": g + 1, "max_format": g + 10})),
            compat::TOO_NEW
        );
        // Old packs declare a single pack_format below the minor version era.
        assert_eq!(
            c(json!({"description": "x", "pack_format": 48})),
            compat::TOO_OLD
        );
        // A format past the old era needs min_format and max_format.
        assert_eq!(
            c(json!({"description": "x", "pack_format": g})),
            compat::TOO_NEW
        );
        assert_eq!(
            c(json!({"description": "x", "min_format": 80, "max_format": g})),
            compat::TOO_NEW
        );
        assert_eq!(
            c(json!({
                "description": "x",
                "min_format": 80,
                "max_format": g,
                "pack_format": 80,
                "supported_formats": [80, 81]
            })),
            compat::COMPATIBLE
        );
        assert_eq!(compatibility(None), compat::TOO_NEW);
    }

    #[test]
    fn the_server_lists_and_toggles_packs_like_datapack() {
        let mut s = crate::game::test_server::TestServer::new("plugin-datapacks");
        let dir = s.game.store.root.join("datapacks/demo");
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(
            dir.join("pack.mcmeta"),
            format!(
                r#"{{"pack":{{"description":{{"text":"Demo"}},"min_format":{g},"max_format":{g}}},"features":{{"enabled":["minecraft:vanilla"]}}}}"#,
                g = GAME_FORMAT.0
            ),
        )
        .unwrap();
        s.tick();
        crate::world_access::bind(&s.game);
        let host = s.game.host.clone();
        let call = |op: i32, body: &dyn Fn(&mut WireWriter)| {
            let mut req = WireWriter::new();
            req.int(op);
            body(&mut req);
            let req = req.finish();
            let mut out = WireWriter::new();
            host.plugin_datapacks(&mut WireReader::new(&req), &mut out)
                .expect("datapack call");
            out.finish()
        };
        call(sub::REFRESH, &|_| {});
        let out = call(sub::LIST, &|_| {});
        let mut r = WireReader::new(&out);
        assert_eq!(r.int(), Some(5));
        assert_eq!(r.str(), Some("file/demo"));
        assert_eq!(r.str(), Some(r#"{"text":"demo"}"#));
        assert!(r.str().unwrap().contains("Demo"));
        assert_eq!(r.int(), Some(source::WORLD));
        r.int();
        assert_eq!(r.int(), Some(compat::COMPATIBLE));
        assert_eq!(r.int(), Some(1));
        assert_eq!(r.str(), Some("minecraft:vanilla"));
        // A fresh world enables every pack it finds.
        assert_eq!(r.int(), Some(1));
        let off = call(sub::SET_ENABLED, &|w| {
            w.str("file/demo").int(0);
        });
        assert_eq!(WireReader::new(&off).int(), Some(1));
        let choice = s.game.world.cmd.pack_choice.clone().expect("a choice");
        assert!(choice.on.is_empty());
        assert_eq!(choice.off, Some(vec!["file/demo".to_owned()]));
        let out = call(sub::LIST, &|_| {});
        let mut r = WireReader::new(&out);
        let n = r.int().unwrap();
        for _ in 0..n {
            r.str();
            r.str();
            r.str();
            r.int();
            r.int();
            r.int();
            for _ in 0..r.int().unwrap() {
                r.str();
            }
            r.int();
        }
        assert_eq!(r.int(), Some(1));
        assert_eq!(r.str(), Some("vanilla"));
        crate::world_access::unbind();
        // The reload runs on the next tick and keeps the pack off.
        s.tick();
        assert!(
            !s.game
                .world
                .cmd
                .library
                .packs
                .iter()
                .any(|(id, _)| id == "file/demo")
        );
    }
}
