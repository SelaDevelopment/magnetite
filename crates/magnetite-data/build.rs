#[path = "build_block_data.rs"]
mod build_block_data;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let gen_dir = env::var("MAGNETITE_GENERATED_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| manifest.join("../../generated"));
    let reports = gen_dir.join("vanilla/reports");
    let extracted = gen_dir.join("extracted");
    for f in [
        reports.join("packets.json"),
        extracted.join("version.json"),
        extracted.join("entity_types.json"),
        extracted.join("block_physics.json"),
        extracted.join("block_light.json"),
        extracted.join("items.json"),
        extracted.join("block_data.json"),
    ] {
        if !f.exists() {
            panic!(
                "\n\nmissing {}\nRun `cargo xtask extract --jar <path-to-server.jar>` first.\n\n",
                f.display()
            );
        }
    }
    println!("cargo:rerun-if-env-changed=MAGNETITE_GENERATED_DIR");
    println!("cargo:rerun-if-changed={}", reports.display());
    println!("cargo:rerun-if-changed={}", extracted.display());

    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let version = read(&extracted.join("version.json"));
    check_minecraft_version(&manifest, &version);
    fs::write(out.join("version.rs"), gen_version(&version)).unwrap();
    fs::write(
        out.join("packets.rs"),
        gen_packets(&read(&reports.join("packets.json"))),
    )
    .unwrap();
    fs::write(
        out.join("registries.rs"),
        gen_registries(&read(&reports.join("registries.json"))),
    )
    .unwrap();
    let blocks = read(&reports.join("blocks.json"));
    fs::write(out.join("blocks.rs"), gen_blocks(&blocks)).unwrap();
    fs::write(
        out.join("entity_data.rs"),
        gen_entity_data(&read(&extracted.join("entity_data.json"))),
    )
    .unwrap();
    fs::write(
        out.join("entity_types.rs"),
        gen_entity_types(&read(&extracted.join("entity_types.json"))),
    )
    .unwrap();
    fs::write(
        out.join("block_physics.rs"),
        gen_block_physics(&blocks, &read(&extracted.join("block_physics.json"))),
    )
    .unwrap();
    fs::write(
        out.join("block_data.rs"),
        build_block_data::gen_block_data(&blocks, &read(&extracted.join("block_data.json"))),
    )
    .unwrap();
    fs::write(
        out.join("block_light.rs"),
        gen_block_light(&read(&extracted.join("block_light.json"))),
    )
    .unwrap();
    fs::write(
        out.join("items.rs"),
        gen_items(&read(&extracted.join("items.json"))),
    )
    .unwrap();
    for f in [
        "network_registries.json",
        "network_tags.json",
        "item_components.json",
        "item_info.json",
        "block_xp.json",
        "map_colors.json",
        "poi_types.json",
        "api_facts.json",
    ] {
        fs::copy(extracted.join(f), out.join(f)).unwrap();
    }
    // Tables newer than some extracted folders.
    for f in [
        "legacy_blocks.json",
        "block_shapes.json",
        "loot_param_sets.json",
    ] {
        let src = extracted.join(f);
        if src.exists() {
            fs::copy(src, out.join(f)).unwrap();
        } else {
            fs::write(out.join(f), "{}").unwrap();
        }
    }
    pack_data(&gen_dir.join("vanilla"), &out.join("vanilla_data.zip"));
}

// Packs vanilla data files and reports into one compressed archive embedded in the crate.
fn pack_data(vanilla: &Path, out: &Path) {
    let mut files = Vec::new();
    collect(&vanilla.join("data/minecraft"), &mut files);
    collect(&vanilla.join("reports/biome_parameters"), &mut files);
    collect(&vanilla.join("reports/minecraft/components"), &mut files);
    files.sort();
    let mut zip = zip::ZipWriter::new(fs::File::create(out).unwrap());
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .compression_level(Some(6));
    for path in files {
        let rel = path
            .strip_prefix(vanilla)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let name = rel
            .strip_prefix("data/minecraft/")
            .map_or_else(|| rel.clone(), |r| format!("data/{r}"));
        zip.start_file(name, opts).unwrap();
        std::io::Write::write_all(&mut zip, &fs::read(&path).unwrap()).unwrap();
    }
    zip.finish().unwrap();
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn read(p: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
        .unwrap()
}

/// Turns a namespaced id into an upper case constant name.
fn const_name(id: &str) -> String {
    let path = id.strip_prefix("minecraft:").unwrap_or(id);
    let mut s: String = path
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    if s.starts_with(|c: char| c.is_ascii_digit()) {
        s.insert(0, '_');
    }
    s
}

/// Id without its namespace.
fn short(id: &str) -> &str {
    id.split_once(':').map_or(id, |(_, p)| p)
}

// Stops the build when generated holds another Minecraft release than the workspace metadata names.
fn check_minecraft_version(manifest: &Path, v: &Value) {
    let root = manifest.join("../../Cargo.toml");
    println!("cargo:rerun-if-changed={}", root.display());
    let text = fs::read_to_string(&root).expect("reading the workspace Cargo.toml");
    let table = text
        .split("[workspace.metadata.minecraft]")
        .nth(1)
        .expect("the workspace Cargo.toml has no workspace.metadata.minecraft table");
    let field = |key: &str| -> String {
        table
            .lines()
            .skip(1)
            .take_while(|l| !l.trim_start().starts_with('['))
            .find_map(|l| {
                let (k, value) = l.split_once('=')?;
                (k.trim() == key).then(|| value.trim().trim_matches('"').to_owned())
            })
            .unwrap_or_else(|| panic!("workspace.metadata.minecraft has no {key}"))
    };
    let wanted = [field("version"), field("protocol"), field("data-version")];
    let found = [
        v["name"].as_str().unwrap_or_default().to_owned(),
        v["protocol_version"].to_string(),
        v["data_version"].to_string(),
    ];
    if wanted != found {
        panic!(
            "\n\nThe workspace targets Minecraft {} with protocol {} and data version {}, but generated holds {} with protocol {} and data version {}.\nRun `cargo xtask extract --jar <path-to-{}-server.jar>` again.\n\n",
            wanted[0], wanted[1], wanted[2], found[0], found[1], found[2], wanted[0]
        );
    }
}

fn gen_version(v: &Value) -> String {
    format!(
        "/// Game version name.\npub const VERSION_NAME: &str = {:?};\n\
         /// Protocol version.\npub const PROTOCOL_VERSION: i32 = {};\n\
         /// World data version.\npub const DATA_VERSION: i32 = {};\n\
         /// Version of the core known pack.\npub const CORE_PACK_VERSION: &str = {:?};\n\
         /// Data pack format, major and minor.\npub const DATA_PACK_FORMAT: (i32, i32) = ({}, {});\n",
        v["name"].as_str().unwrap(),
        v["protocol_version"],
        v["data_version"],
        v["known_pack_core_version"].as_str().unwrap(),
        v["data_pack_major"]
            .as_i64()
            .expect("version.json has no data pack format, run cargo xtask extract again"),
        v["data_pack_minor"].as_i64().unwrap_or(0)
    )
}

fn gen_packets(v: &Value) -> String {
    let mut s = String::new();
    // Arms of the lookup by name, state and direction.
    let mut arms = String::new();
    for (state, flows) in v.as_object().unwrap() {
        for (flow, packets) in flows.as_object().unwrap() {
            for (name, p) in packets.as_object().unwrap() {
                writeln!(
                    arms,
                    "        ({state:?}, {flow:?}, {:?}) => Some({}),",
                    short(name),
                    p["protocol_id"].as_i64().unwrap()
                )
                .unwrap();
            }
        }
    }
    writeln!(
        s,
        "/// Packet id by state, direction and name without the namespace.
pub fn id_of(state: &str, flow: &str, name: &str) -> Option<i32> {{
    match (state, flow, name) {{
{arms}        _ => None,
    }}
}}
"
    )
    .unwrap();
    writeln!(
        s,
        "/// State, direction and packet names by id.\npub static ALL: &[(&str, &str, &[&str])] = &["
    )
    .unwrap();
    for (state, flows) in v.as_object().unwrap() {
        for (flow, packets) in flows.as_object().unwrap() {
            let mut names: Vec<(i64, &str)> = packets
                .as_object()
                .unwrap()
                .iter()
                .map(|(name, p)| (p["protocol_id"].as_i64().unwrap(), short(name)))
                .collect();
            names.sort_unstable();
            for (i, (id, name)) in names.iter().enumerate() {
                assert_eq!(*id, i as i64, "{state} {flow} {name}");
            }
            let names: Vec<&str> = names.into_iter().map(|(_, name)| name).collect();
            writeln!(s, "    ({state:?}, {flow:?}, &{names:?}),").unwrap();
        }
    }
    writeln!(s, "];").unwrap();
    for (state, flows) in v.as_object().unwrap() {
        writeln!(s, "/// {state} state packet ids.\npub mod {state} {{").unwrap();
        for (flow, packets) in flows.as_object().unwrap() {
            writeln!(s, "    /// {flow} packet ids.\n    pub mod {flow} {{").unwrap();
            let mut list: Vec<(&String, i64)> = packets
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, p)| (k, p["protocol_id"].as_i64().unwrap()))
                .collect();
            list.sort_by_key(|(_, id)| *id);
            writeln!(
                s,
                "        /// How many packets there are, ids run from zero.\n        pub const COUNT: i32 = {};",
                list.len()
            )
            .unwrap();
            for (name, id) in list {
                writeln!(
                    s,
                    "        /// {}\n        pub const {}: i32 = {id};",
                    short(name),
                    const_name(name)
                )
                .unwrap();
            }
            writeln!(s, "    }}").unwrap();
        }
        writeln!(s, "}}").unwrap();
    }
    s
}

fn gen_registries(v: &Value) -> String {
    let mut s = String::new();
    for (reg, data) in v.as_object().unwrap() {
        let mut entries: Vec<(&String, i64)> = data["entries"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, e)| (k, e["protocol_id"].as_i64().unwrap()))
            .collect();
        entries.sort_by_key(|(_, id)| *id);
        for (i, (_, id)) in entries.iter().enumerate() {
            assert_eq!(*id as usize, i, "{reg}: protocol ids not dense");
        }
        writeln!(s, "/// {} entries indexed by protocol id.", short(reg)).unwrap();
        write!(
            s,
            "pub static {}: crate::registry::Registry = crate::registry::Registry::new({reg:?}, &[",
            const_name(reg)
        )
        .unwrap();
        for (name, _) in entries {
            write!(s, "{name:?},").unwrap();
        }
        writeln!(s, "]);").unwrap();
    }
    s
}

fn gen_blocks(v: &Value) -> String {
    // Order blocks by first state id.
    let mut blocks: Vec<(&String, &Value)> = v.as_object().unwrap().iter().collect();
    blocks.sort_by_key(|(_, b)| b["states"][0]["id"].as_i64().unwrap());
    let mut s = String::from(
        "/// All blocks in registry order.\npub static BLOCKS: &[crate::blocks::BlockInfo] = &[\n",
    );
    let mut total = 0;
    for (name, b) in &blocks {
        let states = b["states"].as_array().unwrap();
        let first = states[0]["id"].as_u64().unwrap();
        let default = states.iter().find(|st| st["default"] == true).unwrap()["id"]
            .as_u64()
            .unwrap();
        let props: Vec<(String, Vec<String>)> = b
            .get("properties")
            .and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .map(|(k, vals)| {
                        (
                            k.clone(),
                            vals.as_array()
                                .unwrap()
                                .iter()
                                .map(|x| x.as_str().unwrap().to_owned())
                                .collect(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        // Verify that state ids follow property order with the last property fastest.
        for (i, st) in states.iter().enumerate() {
            assert_eq!(
                st["id"].as_u64().unwrap(),
                first + i as u64,
                "{name}: non-contiguous states"
            );
            let mut idx = 0usize;
            for (pname, vals) in &props {
                let val = st["properties"][pname].as_str().unwrap();
                idx = idx * vals.len() + vals.iter().position(|x| x == val).unwrap();
            }
            assert_eq!(idx, i, "{name}: unexpected state ordering");
        }
        total += states.len();
        write!(s, "    crate::blocks::BlockInfo {{ name: {name:?}, first_state: {first}, default_state: {default}, state_count: {}, properties: &[", states.len()).unwrap();
        for (pname, vals) in &props {
            write!(s, "({pname:?}, &{vals:?}),").unwrap();
        }
        writeln!(s, "] }},").unwrap();
    }
    writeln!(
        s,
        "];\n/// Total block state count.\npub const STATE_COUNT: u32 = {total};"
    )
    .unwrap();
    s
}

fn snake(class: &str) -> String {
    let simple = class.rsplit('.').next().unwrap();
    let mut out = String::new();
    for (i, c) in simple.chars().enumerate() {
        if c == '$' {
            out.push('_');
        } else if c.is_ascii_uppercase() {
            if i > 0 && !out.ends_with('_') {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

fn gen_entity_data(v: &Value) -> String {
    let classes = v.as_object().unwrap();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for class in classes.keys() {
        *counts.entry(snake(class)).or_default() += 1;
    }
    let mut mods: BTreeMap<String, String> = BTreeMap::new();
    for (class, data) in classes {
        let mut m = snake(class);
        if counts[&m] > 1 {
            // Disambiguate with the parent package name.
            let pkg = class.rsplit('.').nth(1).unwrap();
            m = format!("{pkg}_{m}");
        }
        let mut body = format!(
            "/// Accessors of {class}.\npub mod {m} {{\n    use crate::entity_data::DataSlot;\n"
        );
        let mut acc: Vec<(&String, &Value)> =
            data["accessors"].as_object().unwrap().iter().collect();
        acc.sort_by_key(|(_, a)| a["index"].as_u64());
        for (field, a) in acc {
            writeln!(
                body,
                "    /// {field}\n    pub const {field}: DataSlot = DataSlot {{ index: {}, serializer: {} }};",
                a["index"], a["serializer"]
            )
            .unwrap();
        }
        body.push_str("}\n");
        mods.insert(m, body);
    }
    mods.into_values().collect()
}

fn gen_entity_types(v: &Value) -> String {
    let mut types: Vec<(&String, &Value)> = v.as_object().unwrap().iter().collect();
    types.sort_by_key(|(_, t)| t["id"].as_u64().unwrap());
    let mut s = String::from(
        "/// Entity types indexed by registry id.
pub static ENTITY_TYPES: &[crate::entities::EntityTypeInfo] = &[
",
    );
    for (i, (name, t)) in types.iter().enumerate() {
        assert_eq!(
            t["id"].as_u64().unwrap() as usize,
            i,
            "{name}: entity ids not dense"
        );
        let mut attrs: Vec<(&String, f64)> = t
            .get("attributes")
            .and_then(Value::as_object)
            .map(|o| o.iter().map(|(k, v)| (k, v.as_f64().unwrap())).collect())
            .unwrap_or_default();
        attrs.sort_by(|a, b| a.0.cmp(b.0));
        write!(
            s,
            "    crate::entities::EntityTypeInfo {{ name: {name:?}, id: {i}, width: {:?}f32, height: {:?}f32, eye_height: {:?}f32,              client_tracking_range: {}, update_interval: {}, track_deltas: {}, category: {:?}, fire_immune: {}, summonable: {}, attributes: &[",
            t["width"].as_f64().unwrap() as f32,
            t["height"].as_f64().unwrap() as f32,
            t["eye_height"].as_f64().unwrap() as f32,
            t["client_tracking_range"],
            t["update_interval"],
            t["track_deltas"],
            t["category"].as_str().unwrap(),
            t["fire_immune"],
            t["summonable"],
        )
        .unwrap();
        for (k, v) in attrs {
            write!(s, "({k:?}, {v:?}),").unwrap();
        }
        writeln!(s, "] }},").unwrap();
    }
    s.push_str(
        "];
",
    );
    s
}

fn gen_block_physics(blocks: &Value, v: &Value) -> String {
    let mut s = String::new();
    let shapes = v["shapes"].as_array().unwrap();
    s.push_str(
        "/// Distinct collision shapes as boxes in block space.
pub static SHAPES: &[&[[f64; 6]]] = &[
",
    );
    for shape in shapes {
        s.push_str("    &[");
        for b in shape.as_array().unwrap() {
            let c: Vec<String> = b
                .as_array()
                .unwrap()
                .iter()
                .map(|x| format!("{:?}", x.as_f64().unwrap()))
                .collect();
            write!(s, "[{}],", c.join(", ")).unwrap();
        }
        s.push_str(
            "],
",
        );
    }
    s.push_str(
        "];
",
    );
    let states = v["states"].as_array().unwrap();
    let col = |i: usize| -> Vec<String> {
        states
            .iter()
            .map(|st| {
                let x = &st[i];
                if i == 4 {
                    ((x.as_f64().unwrap() * 9.0).round() as u8).to_string()
                } else {
                    x.as_u64().unwrap().to_string()
                }
            })
            .collect()
    };
    let n = states.len();
    for (i, name, ty, doc) in [
        (0, "STATE_SHAPE", "u16", "Shape index per state."),
        (1, "STATE_FLAGS", "u8", "Physics flag bits per state."),
        (2, "STATE_LIGHT", "u8", "Light emission per state."),
        (3, "STATE_FLUID", "u8", "Fluid kind per state."),
        (4, "STATE_FLUID_AMOUNT", "u8", "Fluid amount per state."),
    ] {
        writeln!(
            s,
            "/// {doc}
pub static {name}: [{ty}; {n}] = [{}];",
            col(i).join(",")
        )
        .unwrap();
    }
    // Per block values in the same order as BLOCKS.
    let mut order: Vec<(&String, u64)> = blocks
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, b)| (k, b["states"][0]["id"].as_u64().unwrap()))
        .collect();
    order.sort_by_key(|(_, id)| *id);
    let per = v["blocks"].as_object().unwrap();
    s.push_str(
        "/// Movement values per block in BLOCKS order.
pub static BLOCK_MOVEMENT: &[crate::blocks::BlockMovement] = &[
",
    );
    for (name, _) in order {
        let b = &per[name.as_str()];
        writeln!(
            s,
            "    crate::blocks::BlockMovement {{ friction: {:?}f32, speed_factor: {:?}f32, jump_factor: {:?}f32, bounce: {:?}f32 }},",
            b["friction"].as_f64().unwrap() as f32,
            b["speed_factor"].as_f64().unwrap() as f32,
            b["jump_factor"].as_f64().unwrap() as f32,
            b["bounce"].as_f64().unwrap() as f32,
        )
        .unwrap();
    }
    s.push_str(
        "];
",
    );
    s
}

fn gen_block_light(v: &Value) -> String {
    let mut s = String::new();
    let states = v["states"].as_array().unwrap();
    let n = states.len();
    let mut props = Vec::with_capacity(n);
    let mut sets: Vec<[u64; 6]> = Vec::new();
    let mut set_ids = Vec::with_capacity(n);
    for st in states {
        let a = st.as_array().unwrap();
        let num = |i: usize| a[i].as_u64().unwrap();
        props.push((num(0) | (num(1) << 4) | (num(2) << 8)).to_string());
        let faces: [u64; 6] = std::array::from_fn(|i| num(3 + i));
        let id = sets.iter().position(|f| *f == faces).unwrap_or_else(|| {
            sets.push(faces);
            sets.len() - 1
        });
        set_ids.push(id.to_string());
    }
    writeln!(
        s,
        "/// Dampening, emission and flag bits per state.
pub static STATE_LIGHT_PROPS: [u16; {n}] = [{}];",
        props.join(",")
    )
    .unwrap();
    writeln!(
        s,
        "/// Light face set per state.
pub static STATE_LIGHT_FACESET: [u16; {n}] = [{}];",
        set_ids.join(",")
    )
    .unwrap();
    s.push_str(
        "/// Face ids per face set in direction order.
pub static LIGHT_FACESETS: &[[u16; 6]] = &[
",
    );
    for f in &sets {
        let c: Vec<String> = f.iter().map(u64::to_string).collect();
        writeln!(s, "    [{}],", c.join(", ")).unwrap();
    }
    s.push_str(
        "];
/// Axis and boxes in the face plane per face id.
pub static LIGHT_FACES: &[(u8, &[[f64; 4]])] = &[
",
    );
    for f in v["faces"].as_array().unwrap() {
        let axis = match f["axis"].as_str() {
            Some("x") => 0,
            Some("y") => 1,
            Some("z") => 2,
            _ => 3,
        };
        let boxes: Vec<String> = f["boxes"]
            .as_array()
            .map(|b| {
                b.iter()
                    .map(|bx| {
                        let c: Vec<String> = bx
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|x| format!("{:?}", x.as_f64().unwrap()))
                            .collect();
                        format!("[{}]", c.join(", "))
                    })
                    .collect()
            })
            .unwrap_or_default();
        writeln!(s, "    ({axis}, &[{}]),", boxes.join(", ")).unwrap();
    }
    s.push_str(
        "];
/// Partial face pairs whose union covers a whole face.
pub static LIGHT_FACE_PAIRS: &[(u16, u16)] = &[",
    );
    for p in v["occluding_pairs"].as_array().unwrap() {
        write!(s, "({}, {}),", p[0], p[1]).unwrap();
    }
    s.push_str(
        "];
",
    );
    s
}

fn gen_items(v: &Value) -> String {
    let mut items: Vec<(&String, &Value)> = v.as_object().unwrap().iter().collect();
    items.sort_by_key(|(_, i)| i["id"].as_u64().unwrap());
    let sizes: Vec<String> = items
        .iter()
        .enumerate()
        .map(|(i, (name, it))| {
            assert_eq!(
                it["id"].as_u64().unwrap() as usize,
                i,
                "{name}: item ids not dense"
            );
            it["max_stack_size"].as_u64().unwrap().to_string()
        })
        .collect();
    format!(
        "/// Max stack size per item registry id.
pub static MAX_STACK_SIZE: [u8; {}] = [{}];
",
        sizes.len(),
        sizes.join(",")
    )
}
