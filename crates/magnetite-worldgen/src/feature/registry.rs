// Lookup of placed and configured features from the data pack.

use super::placement::{Modifier, PlacedFeature};
use super::pos::Pos;
use super::provider::jstr;
use super::region::Region;
use crate::random::WorldgenRandom;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// A configured feature.
pub trait Feature: Send + Sync {
    /// Places the feature and tells whether anything was placed.
    fn place(&self, r: &mut Region, rng: &mut WorldgenRandom, origin: Pos) -> bool;
}

fn short(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

static SKIPPED: AtomicU64 = AtomicU64::new(0);

fn skipped_types() -> &'static Mutex<BTreeMap<String, u64>> {
    static M: OnceLock<Mutex<BTreeMap<String, u64>>> = OnceLock::new();
    M.get_or_init(|| Mutex::new(BTreeMap::new()))
}

/// Number of placements skipped because the feature type is not ported.
pub fn skipped_count() -> u64 {
    SKIPPED.load(Ordering::Relaxed)
}

/// Skipped placement counts per feature type.
pub fn skipped_report() -> BTreeMap<String, u64> {
    skipped_types()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// A feature type without a port, it places nothing.
pub struct Unsupported(pub String);

impl Feature for Unsupported {
    fn place(&self, _r: &mut Region, _rng: &mut WorldgenRandom, _o: Pos) -> bool {
        SKIPPED.fetch_add(1, Ordering::Relaxed);
        *skipped_types()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(self.0.clone())
            .or_insert(0) += 1;
        false
    }
}

type FeatureMap = Mutex<HashMap<String, Arc<dyn Feature>>>;
type PlacedMap = Mutex<HashMap<String, Arc<PlacedFeature>>>;

fn configured_map() -> &'static FeatureMap {
    static M: OnceLock<FeatureMap> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

fn placed_map() -> &'static PlacedMap {
    static M: OnceLock<PlacedMap> = OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

/// A configured feature by registry name.
pub fn configured(name: &str) -> Arc<dyn Feature> {
    let key = short(name).to_owned();
    if let Some(f) = configured_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return f.clone();
    }
    let v = magnetite_data::files::data_json(&format!("worldgen/feature/{key}.json"))
        .unwrap_or_else(|| panic!("missing feature {key}"));
    let f = parse_feature(&v);
    configured_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, f.clone());
    f
}

/// A placed feature by registry name.
pub fn placed(name: &str) -> Arc<PlacedFeature> {
    let key = short(name).to_owned();
    if let Some(f) = placed_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
    {
        return f.clone();
    }
    let v = magnetite_data::files::data_json(&format!("worldgen/placed_feature/{key}.json"))
        .unwrap_or_else(|| panic!("missing placed feature {key}"));
    let mut pf = parse_placed_object(&v);
    pf.name = key.clone();
    let pf = Arc::new(pf);
    placed_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, pf.clone());
    pf
}

fn parse_placed_object(v: &Value) -> PlacedFeature {
    let feature = feature_ref(&v["feature"]);
    let placement = v["placement"]
        .as_array()
        .map(|a| a.iter().map(Modifier::parse).collect())
        .unwrap_or_default();
    PlacedFeature {
        name: String::new(),
        feature,
        placement,
    }
}

/// Parses a placed feature that is a name or an inline object.
pub fn parse_placed(v: &Value) -> Arc<PlacedFeature> {
    match v {
        Value::String(s) => placed(s),
        _ => Arc::new(parse_placed_object(v)),
    }
}

/// Parses a configured feature reference, a name or an inline feature.
pub fn feature_ref(v: &Value) -> Arc<dyn Feature> {
    match v {
        Value::String(s) => configured(s),
        _ => parse_feature(v),
    }
}

/// Parses a configured feature object.
pub fn parse_feature(v: &Value) -> Arc<dyn Feature> {
    let t = short(jstr(v, "type"));
    super::features::parse(t, v).unwrap_or_else(|| Arc::new(Unsupported(t.to_owned())))
}

/// Placed feature names of one biome per generation step.
pub struct BiomeFeatures {
    /// Names per step.
    pub steps: Vec<Vec<String>>,
    /// All names.
    pub set: HashSet<String>,
}

/// Feature lists of every biome by network id, data pack biomes included.
pub fn biome_features() -> &'static Vec<BiomeFeatures> {
    static T: magnetite_data::biomes::Table<Vec<BiomeFeatures>> =
        magnetite_data::biomes::Table::new();
    T.get(|| {
        (0..magnetite_data::biomes::count() as u32)
            .map(|id| {
                let v = magnetite_data::biomes::json(id).expect("biome");
                let mut steps = Vec::new();
                let mut set = HashSet::new();
                for (i, step) in v["features"].as_array().into_iter().flatten().enumerate() {
                    let mut names = Vec::new();
                    step_names(id, i, step, &mut names);
                    for n in &names {
                        set.insert(n.clone());
                    }
                    steps.push(names);
                }
                BiomeFeatures { steps, set }
            })
            .collect()
    })
}

// Placed feature names of one step like the holder set codec, a tag or a list of ids.
fn step_names(biome: u32, step: usize, v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => match s.strip_prefix('#') {
            Some(tag) => tag_names(tag, out, 0),
            None => out.push(short(s).to_owned()),
        },
        Value::Array(list) => {
            for (i, e) in list.iter().enumerate() {
                match e {
                    Value::String(s) => out.push(short(s).to_owned()),
                    Value::Object(_) => out.push(inline_placed(biome, step, i, e)),
                    _ => {}
                }
            }
        }
        Value::Object(_) => out.push(inline_placed(biome, step, 0, v)),
        _ => {}
    }
}

// An inline placed feature under a name only it has, each one is its own feature like vanilla.
fn inline_placed(biome: u32, step: usize, index: usize, v: &Value) -> String {
    let name = format!("#inline/{biome}/{step}/{index}");
    let mut pf = parse_placed_object(v);
    pf.name = name.clone();
    placed_map()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(name.clone(), Arc::new(pf));
    name
}

// Members of a placed feature tag in tag order, nested tags in place and each name once.
fn tag_names(tag: &str, out: &mut Vec<String>, depth: u32) {
    if depth > 16 {
        return;
    }
    let Some(t) = magnetite_data::files::data_json(&format!(
        "tags/worldgen/placed_feature/{}.json",
        short(tag)
    )) else {
        return;
    };
    for e in t["values"].as_array().into_iter().flatten() {
        let id = match e {
            Value::Object(o) => o.get("id").and_then(Value::as_str).unwrap_or(""),
            other => other.as_str().unwrap_or(""),
        };
        if let Some(nested) = id.strip_prefix('#') {
            tag_names(nested, out, depth + 1);
            continue;
        }
        // A missing optional entry is left out, a missing required one too rather than failing.
        let name = short(id).to_owned();
        let known = || {
            magnetite_data::files::data(&format!("worldgen/placed_feature/{name}.json")).is_some()
        };
        if !id.is_empty() && !out.contains(&name) && known() {
            out.push(name);
        }
    }
}

/// True when a biome lists the placed feature.
pub fn biome_has_feature(biome: u32, f: &PlacedFeature) -> bool {
    biome_features()
        .get(biome as usize)
        .is_some_and(|b| b.set.contains(&f.name))
}

/// Places the configured feature of a placed feature without modifiers.
pub fn place_configured(
    r: &mut Region,
    rng: &mut WorldgenRandom,
    placed_name: &str,
    origin: Pos,
) -> bool {
    placed(placed_name).feature.place(r, rng, origin)
}

/// Places a configured feature by its own name, none when the data has no such feature.
pub fn try_place_configured(
    r: &mut Region,
    rng: &mut WorldgenRandom,
    name: &str,
    origin: Pos,
) -> Option<bool> {
    magnetite_data::files::data_json(&format!("worldgen/feature/{}.json", short(name)))?;
    Some(configured(name).place(r, rng, origin))
}
