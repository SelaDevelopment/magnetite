// The worlds of a server, the vanilla three, data pack dimensions and plugin worlds.

use magnetite_data::dims;
use magnetite_nbt::{Compound, Tag};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// Table with one slot per dimension id.
pub(crate) struct PerDim<T>(Box<[T]>);

impl<T: Default> Default for PerDim<T> {
    fn default() -> Self {
        Self((0..dims::MAX).map(|_| T::default()).collect())
    }
}

impl<T> std::ops::Index<u8> for PerDim<T> {
    type Output = T;
    fn index(&self, dim: u8) -> &T {
        &self.0[dim as usize]
    }
}

impl<T> std::ops::IndexMut<u8> for PerDim<T> {
    fn index_mut(&mut self, dim: u8) -> &mut T {
        &mut self.0[dim as usize]
    }
}

/// Dimension ids as a set any thread reads without a lock.
pub(crate) struct DimSet([AtomicU64; 4]);

impl DimSet {
    /// A set holding only the overworld.
    pub fn overworld() -> Self {
        let s = Self(Default::default());
        s.0[0].store(1, Ordering::Relaxed);
        s
    }

    /// True when the set holds a dimension.
    pub fn contains(&self, dim: u8) -> bool {
        self.0[dim as usize >> 6].load(Ordering::Relaxed) & (1 << (dim & 63)) != 0
    }

    /// Replaces the set.
    pub fn set(&self, list: &[u8]) {
        let mut words = [0u64; 4];
        for &d in list {
            words[d as usize >> 6] |= 1 << (d & 63);
        }
        for (w, v) in self.0.iter().zip(words) {
            w.store(v, Ordering::Relaxed);
        }
    }

    /// Every dimension in the set, in id order.
    pub fn list(&self) -> Vec<u8> {
        (0..dims::MAX)
            .map(|d| d as u8)
            .filter(|&d| self.contains(d))
            .collect()
    }
}

/// Bukkit environment of a world.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Env {
    Normal,
    Nether,
    End,
    Custom,
}

impl Env {
    /// Number in the world records Java reads.
    pub fn code(self) -> i32 {
        match self {
            Env::Normal => 0,
            Env::Nether => 1,
            Env::End => 2,
            Env::Custom => 3,
        }
    }

    /// Environment from its record number.
    pub fn from_code(code: i32) -> Option<Self> {
        Some(match code {
            0 => Env::Normal,
            1 => Env::Nether,
            2 => Env::End,
            3 => Env::Custom,
            _ => return None,
        })
    }

    /// Vanilla dimension key whose type and generator the environment uses.
    pub fn stem(self) -> &'static str {
        match self {
            Env::Nether => "minecraft:the_nether",
            Env::End => "minecraft:the_end",
            _ => "minecraft:overworld",
        }
    }

    // Environment of a data pack dimension, by its type.
    fn of_type(ty: &str) -> Self {
        match ty {
            "minecraft:overworld" | "minecraft:overworld_caves" => Env::Normal,
            "minecraft:the_nether" => Env::Nether,
            "minecraft:the_end" => Env::End,
            _ => Env::Custom,
        }
    }
}

/// How a world makes new chunks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Gen {
    /// Vanilla noise terrain with settings by name or inline, and a biome source.
    Noise { settings: Value, biomes: Value },
    /// Superflat layers from the bottom up in one biome.
    Flat {
        layers: Vec<(String, i32)>,
        biome: String,
    },
    /// Every block state on a grid.
    Debug,
    /// A plugin chunk generator or biome provider over a vanilla one, saved as the vanilla one.
    Plugin { base: Box<Gen>, flags: u32 },
}

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn full(id: &str) -> String {
    if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    }
}

impl Gen {
    /// Noise terrain of a vanilla settings preset.
    pub fn noise(settings: &str, biomes: Value) -> Self {
        Gen::Noise {
            settings: Value::String(full(settings)),
            biomes,
        }
    }

    /// The default generator of a vanilla dimension.
    pub fn vanilla(stem: &str) -> Self {
        match stem {
            "minecraft:the_nether" => Gen::noise(
                "nether",
                json!({"type": "minecraft:multi_noise", "preset": "minecraft:nether"}),
            ),
            "minecraft:the_end" => Gen::noise("end", json!({"type": "minecraft:the_end"})),
            _ => Gen::noise(
                "overworld",
                json!({"type": "minecraft:multi_noise", "preset": "minecraft:overworld"}),
            ),
        }
    }

    /// The default superflat layers.
    pub fn flat_default() -> Self {
        Gen::Flat {
            layers: vec![
                ("minecraft:bedrock".into(), 1),
                ("minecraft:dirt".into(), 2),
                ("minecraft:grass_block".into(), 1),
            ],
            biome: "minecraft:plains".into(),
        }
    }

    /// Generator of a world type, like the server level-type property and Bukkit WorldType.
    pub fn of_level_type(kind: &str, flat_settings: &str) -> Self {
        let preset = json!({"type": "minecraft:multi_noise", "preset": "minecraft:overworld"});
        match short(&kind.to_ascii_lowercase()) {
            "flat" => serde_json::from_str::<Value>(flat_settings)
                .ok()
                .and_then(|v| Self::flat_from(&v))
                .unwrap_or_else(Self::flat_default),
            "amplified" => Gen::noise("amplified", preset),
            "large_biomes" | "largebiomes" => Gen::noise("large_biomes", preset),
            "debug_all_block_states" => Gen::Debug,
            _ => Gen::noise("overworld", preset),
        }
    }

    fn flat_from(settings: &Value) -> Option<Self> {
        let layers = settings
            .get("layers")?
            .as_array()?
            .iter()
            .filter_map(|l| {
                let block = l.get("block")?.as_str()?;
                let height = l.get("height")?.as_i64()?;
                Some((full(block), height.clamp(0, 4064) as i32))
            })
            .collect();
        let biome = settings
            .get("biome")
            .and_then(Value::as_str)
            .map_or_else(|| "minecraft:plains".into(), full);
        Some(Gen::Flat { layers, biome })
    }

    /// Parses the generator field of a data pack dimension.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
        match short(kind) {
            "noise" => Ok(Gen::Noise {
                settings: match v.get("settings") {
                    Some(Value::String(s)) => Value::String(full(s)),
                    Some(o @ Value::Object(_)) => o.clone(),
                    _ => return Err("noise generator without settings".into()),
                },
                biomes: v
                    .get("biome_source")
                    .cloned()
                    .ok_or("noise generator without a biome source")?,
            }),
            "flat" => {
                let s = v.get("settings").cloned().unwrap_or(Value::Null);
                Ok(Self::flat_from(&s).unwrap_or_else(Self::flat_default))
            }
            "debug" => Ok(Gen::Debug),
            other => Err(format!("unknown generator type {other}")),
        }
    }

    /// The generator as data pack JSON.
    pub fn to_json(&self) -> Value {
        match self {
            Gen::Noise { settings, biomes } => json!({
                "type": "minecraft:noise",
                "settings": settings,
                "biome_source": biomes,
            }),
            Gen::Flat { layers, biome } => json!({
                "type": "minecraft:flat",
                "settings": {
                    "biome": biome,
                    "features": false,
                    "lakes": false,
                    "layers": layers
                        .iter()
                        .map(|(b, h)| json!({"block": b, "height": h}))
                        .collect::<Vec<_>>(),
                    "structure_overrides": [],
                },
            }),
            Gen::Debug => json!({"type": "minecraft:debug"}),
            Gen::Plugin { base, .. } => base.to_json(),
        }
    }

    /// Bukkit world type name.
    pub fn world_type(&self) -> &'static str {
        match self {
            Gen::Flat { .. } => "FLAT",
            Gen::Noise {
                settings: Value::String(s),
                ..
            } if s == "minecraft:amplified" => "AMPLIFIED",
            Gen::Noise {
                settings: Value::String(s),
                ..
            } if s == "minecraft:large_biomes" => "LARGE_BIOMES",
            Gen::Plugin { base, .. } => base.world_type(),
            _ => "NORMAL",
        }
    }
}

/// Where a world comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Source {
    Vanilla,
    Pack,
    Plugin,
}

/// One world of the server.
#[derive(Clone, Debug)]
pub(crate) struct WorldDef {
    pub id: u8,
    /// Dimension key such as minecraft:the_nether.
    pub key: String,
    /// Bukkit world name.
    pub name: String,
    pub generator: Gen,
    pub seed: i64,
    pub structures: bool,
    pub hardcore: bool,
    pub env: Env,
    pub source: Source,
    /// Own spawn block and yaw like Paper gives every world, none until first asked for.
    pub spawn: Option<([i32; 3], f32)>,
}

/// Folder of a dimension key under the level folder.
pub(crate) fn folder_of_key(key: &str) -> String {
    let (ns, path) = key.split_once(':').unwrap_or(("minecraft", key));
    format!("dimensions/{ns}/{path}")
}

/// Folder of a dimension id under the level folder.
pub(crate) fn folder(dim: u8) -> String {
    folder_of_key(dims::key_of(dim))
}

/// File name part for per world files of a dimension, overworld for the overworld.
pub(crate) fn file_part(dim: u8) -> String {
    let key = dims::key_of(dim);
    let (ns, path) = key.split_once(':').unwrap_or(("minecraft", key));
    let path = path.replace('/', "_");
    if ns == "minecraft" {
        path
    } else {
        format!("{ns}_{path}")
    }
}

/// Bukkit name of a dimension key, like Paper 26.x names its worlds.
pub(crate) fn bukkit_name(key: &str, level: &str) -> String {
    match key {
        "minecraft:overworld" => level.to_owned(),
        "minecraft:the_nether" => format!("{level}_nether"),
        "minecraft:the_end" => format!("{level}_the_end"),
        _ => match key.split_once(':') {
            Some(("minecraft", p)) => p.to_owned(),
            Some((ns, p)) => format!("{ns}_{p}"),
            None => key.to_owned(),
        },
    }
}

/// True for a key vanilla accepts, a namespace and a path of the allowed characters.
pub(crate) fn valid_key(key: &str) -> bool {
    let Some((ns, path)) = key.split_once(':') else {
        return false;
    };
    let ok = |s: &str, extra: &str| {
        !s.is_empty()
            && s.chars().all(|c| {
                c.is_ascii_lowercase()
                    || c.is_ascii_digit()
                    || "_-.".contains(c)
                    || extra.contains(c)
            })
    };
    ok(ns, "") && ok(path, "/")
}

/// The worlds of one server by id.
#[derive(Default)]
pub(crate) struct Worlds {
    pub defs: BTreeMap<u8, WorldDef>,
    /// Bumped on every change, so mirrors know to rebuild.
    pub generation: u64,
}

impl Worlds {
    pub fn get(&self, dim: u8) -> Option<&WorldDef> {
        self.defs.get(&dim)
    }

    pub fn get_mut(&mut self, dim: u8) -> Option<&mut WorldDef> {
        self.defs.get_mut(&dim)
    }

    pub fn contains(&self, dim: u8) -> bool {
        self.defs.contains_key(&dim)
    }

    /// Adds or replaces a world.
    pub fn insert(&mut self, def: WorldDef) {
        self.defs.insert(def.id, def);
        self.generation += 1;
    }

    /// Takes a world out.
    pub fn remove(&mut self, dim: u8) -> Option<WorldDef> {
        let d = self.defs.remove(&dim);
        self.generation += 1;
        d
    }

    /// Keys of every world, the overworld first.
    pub fn keys(&self) -> Vec<String> {
        self.defs.values().map(|d| d.key.clone()).collect()
    }
}

/// The vanilla three worlds for the server settings.
pub(crate) fn vanilla(config: &crate::Config, seed: i64, hardcore: bool) -> Vec<WorldDef> {
    let structures = config.generate_structures;
    [
        "minecraft:overworld",
        "minecraft:the_nether",
        "minecraft:the_end",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, key)| WorldDef {
        id: i as u8,
        key: key.into(),
        name: bukkit_name(key, &config.level_name),
        generator: if i == 0 {
            Gen::of_level_type(&config.level_type, &config.generator_settings)
        } else {
            Gen::vanilla(key)
        },
        seed,
        structures,
        hardcore,
        env: [Env::Normal, Env::Nether, Env::End][i],
        source: Source::Vanilla,
        spawn: None,
    })
    .collect()
}

// Overlay key of a pack file, the namespace moved onto the entry name outside minecraft.
fn overlay_key(ns: &str, rest: &str) -> Option<String> {
    let segments = if rest.starts_with("tags/worldgen/") {
        3
    } else if rest.starts_with("worldgen/") || rest.starts_with("tags/") {
        2
    } else if rest.starts_with("dimension_type/")
        || rest.starts_with("dimension/")
        || rest.starts_with("enchantment/")
        || rest.starts_with("dispense_behavior/")
        || rest.starts_with("block_transformer/")
    {
        1
    } else {
        return None;
    };
    if ns == "minecraft" {
        return Some(rest.to_owned());
    }
    let cut = rest.match_indices('/').nth(segments - 1)?.0;
    Some(format!("{}/{ns}:{}", &rest[..cut], &rest[cut + 1..]))
}

// Network NBT of a dimension type for clients that do not know it.
fn type_nbt(json: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    magnetite_nbt::write_network(&mut out, Some(&magnetite_command::util::json_to_nbt(json)));
    out
}

// The build height fields of a dimension type, refused like vanilla when out of its limits.
fn check_type(json: &Value) -> Result<(), String> {
    let get = |k: &str| {
        json.get(k)
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("missing {k}"))
            .and_then(|v| i32::try_from(v).map_err(|_| format!("{k} out of range")))
    };
    dims::check_height(get("min_y")?, get("height")?, get("logical_height")?)
}

/// Registers a dimension type from data pack JSON.
pub(crate) fn add_type(key: &str, json: Value) -> &'static dims::DimType {
    let nbt = type_nbt(&json);
    dims::add_type(key, json, nbt)
}

/// Registers a dimension type from a data pack after checking its build height like vanilla.
pub(crate) fn load_type(key: &str, json: Value) -> Result<&'static dims::DimType, String> {
    check_type(&json)?;
    Ok(add_type(key, json))
}

// Environment attributes clients get with a biome, the vanilla syncable ones.
const SYNCED_ATTRIBUTES: [&str; 34] = [
    "visual/fog_color",
    "visual/fog_start_distance",
    "visual/fog_end_distance",
    "visual/sky_fog_end_distance",
    "visual/cloud_fog_end_distance",
    "visual/water_fog_color",
    "visual/water_fog_start_distance",
    "visual/water_fog_end_distance",
    "visual/sky_color",
    "visual/sunrise_sunset_color",
    "visual/cloud_color",
    "visual/cloud_height",
    "visual/sun_angle",
    "visual/moon_angle",
    "visual/star_angle",
    "visual/moon_phase",
    "visual/star_brightness",
    "visual/has_sky_occluder",
    "visual/block_light_tint",
    "visual/sky_light_color",
    "visual/sky_light_factor",
    "visual/night_vision_color",
    "visual/ambient_light_color",
    "visual/default_dripstone_particle",
    "visual/ambient_particles",
    "audio/background_music",
    "audio/music_volume",
    "audio/ambient_sounds",
    "audio/firefly_bush_sounds",
    "gameplay/sky_light_level",
    "gameplay/water_evaporates",
    "gameplay/fast_lava",
    "gameplay/piglins_zombify",
    "gameplay/creaking_active",
];

// Attributes that never depend on the position, which biomes may not set.
const WORLD_ATTRIBUTES: [&str; 2] = ["gameplay/sky_light_level", "gameplay/fast_lava"];

fn attribute_path(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

// Network NBT of a biome, its climate, effects and syncable attributes like the vanilla codec.
fn biome_nbt(json: &Value) -> Vec<u8> {
    let mut net = serde_json::Map::new();
    for k in [
        "has_precipitation",
        "temperature",
        "temperature_modifier",
        "downfall",
        "effects",
    ] {
        if let Some(v) = json.get(k) {
            net.insert(k.into(), v.clone());
        }
    }
    let synced: serde_json::Map<String, Value> = json
        .get("attributes")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(k, _)| SYNCED_ATTRIBUTES.contains(&attribute_path(k)))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if !synced.is_empty() {
        net.insert("attributes".into(), Value::Object(synced));
    }
    type_nbt(&Value::Object(net))
}

// Checks a data pack biome like the vanilla codec, with every feature and carver it names.
fn check_biome(json: &Value, exists: &dyn Fn(&str) -> bool) -> Result<(), String> {
    let num = |k: &str| {
        json.get(k)
            .and_then(Value::as_f64)
            .ok_or(format!("missing {k}"))
    };
    num("temperature")?;
    num("downfall")?;
    json.get("has_precipitation")
        .and_then(Value::as_bool)
        .ok_or("missing has_precipitation")?;
    json.get("effects")
        .and_then(|e| e.get("water_color"))
        .ok_or("missing effects water_color")?;
    let mut refs: Vec<(&str, &str)> = Vec::new();
    for step in json
        .get("features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let names: Vec<&str> = match step {
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            Value::String(s) => vec![s.as_str()],
            _ => Vec::new(),
        };
        refs.extend(names.into_iter().map(|n| ("placed_feature", n)));
    }
    match json.get("carvers") {
        Some(Value::String(s)) => refs.push(("carver", s)),
        Some(Value::Array(a)) => {
            refs.extend(a.iter().filter_map(Value::as_str).map(|n| ("carver", n)));
        }
        _ => {}
    }
    for (dir, name) in refs {
        if !name.starts_with('#') && !exists(&format!("worldgen/{dir}/{}.json", short(name))) {
            return Err(format!("unknown {dir} {name}"));
        }
    }
    let attributes = json.get("attributes").and_then(Value::as_object);
    if let Some(k) = attributes
        .into_iter()
        .flatten()
        .map(|(k, _)| k)
        .find(|k| WORLD_ATTRIBUTES.contains(&attribute_path(k)))
    {
        return Err(format!("attribute {k} cannot be set by a biome"));
    }
    Ok(())
}

// A tag file of a pack laid over the one below like the vanilla tag loader, replace drops it.
fn merge_tag(below: Option<&[u8]>, file: &[u8]) -> Vec<u8> {
    let parse = |b: &[u8]| serde_json::from_slice::<Value>(b).ok();
    let Some(top) = parse(file) else {
        return file.to_vec();
    };
    let list = |v: &Value| v.get("values").and_then(Value::as_array).cloned();
    let replace = top.get("replace").and_then(Value::as_bool).unwrap_or(false);
    let mut values = if replace {
        Vec::new()
    } else {
        below
            .and_then(parse)
            .as_ref()
            .and_then(list)
            .unwrap_or_default()
    };
    values.extend(list(&top).unwrap_or_default());
    serde_json::to_vec(&json!({ "values": values })).unwrap_or_else(|_| file.to_vec())
}

// What the enabled data packs add to the worlds.
#[derive(Default)]
struct PackWorlds {
    overlay: HashMap<String, Vec<u8>>,
    types: BTreeMap<String, Vec<u8>>,
    stems: BTreeMap<String, Vec<u8>>,
    biomes: BTreeMap<String, Value>,
    enchantments: BTreeMap<String, Value>,
}

// Reads the worldgen files of the packs, later over earlier. Failing biomes leave the overlay.
fn read_packs(packs: &[magnetite_command::datapack::Pack]) -> PackWorlds {
    let mut out = PackWorlds::default();
    let mut biome_files = BTreeMap::new();
    let mut enchant_files = BTreeMap::new();
    for pack in packs {
        for (path, bytes) in &pack.files {
            let Some((ns, rest)) = path.split_once('/') else {
                continue;
            };
            let Some(key) = overlay_key(ns, rest) else {
                continue;
            };
            let name = |dir: &str| {
                rest.strip_prefix(dir)
                    .and_then(|n| n.strip_suffix(".json"))
                    .map(|n| format!("{ns}:{n}"))
            };
            if let Some(id) = name("dimension_type/") {
                out.types.insert(id, bytes.clone());
            } else if let Some(id) = name("dimension/") {
                out.stems.insert(id, bytes.clone());
            } else if let Some(id) = name("worldgen/biome/") {
                biome_files.insert(id, key.clone());
            } else if let Some(id) = name("enchantment/") {
                enchant_files.insert(id, key.clone());
            }
            let bytes = if key.starts_with("tags/") {
                let below = out
                    .overlay
                    .get(&key)
                    .cloned()
                    .or_else(|| magnetite_data::files::vanilla_data(&key));
                merge_tag(below.as_deref(), bytes)
            } else {
                bytes.clone()
            };
            out.overlay.insert(key, bytes);
        }
    }
    for (id, key) in enchant_files {
        let checked = out
            .overlay
            .get(&key)
            .ok_or_else(|| "missing file".to_owned())
            .and_then(|b| serde_json::from_slice::<Value>(b).map_err(|e| e.to_string()))
            .and_then(|v| check_enchantment(&v).map(|_| v));
        match checked {
            Ok(v) => {
                out.enchantments.insert(id, v);
            }
            Err(e) => {
                tracing::error!("enchantment {id} cannot load: {e}");
                out.overlay.remove(&key);
            }
        }
    }
    for (id, key) in biome_files {
        let overlay = &out.overlay;
        let exists =
            |p: &str| overlay.contains_key(p) || magnetite_data::files::vanilla_data(p).is_some();
        let checked = overlay
            .get(&key)
            .ok_or_else(|| "missing file".to_owned())
            .and_then(|b| serde_json::from_slice::<Value>(b).map_err(|e| e.to_string()))
            .and_then(|v| check_biome(&v, &exists).map(|_| v));
        match checked {
            Ok(v) => {
                out.biomes.insert(id, v);
            }
            Err(e) => {
                tracing::error!("biome {id} cannot load: {e}");
                out.overlay.remove(&key);
            }
        }
    }
    out
}

// Puts data pack biomes in the registry after vanilla ones, a vanilla key replaces that biome.
fn register_biomes(biomes: BTreeMap<String, Value>) {
    for (key, json) in biomes {
        let nbt = biome_nbt(&json);
        if magnetite_data::biomes::replace_vanilla(&key, nbt.clone()).is_some() {
            tracing::warn!("data pack biome {key} replaces a vanilla biome");
            continue;
        }
        let id = magnetite_data::biomes::add(&key, json, nbt);
        tracing::info!("data pack biome {key} has id {id}");
    }
}

// The fields every enchantment needs, like the codec of Enchantment EnchantmentDefinition.
fn check_enchantment(json: &Value) -> Result<(), String> {
    let o = json.as_object().ok_or("not an object")?;
    for k in [
        "description",
        "supported_items",
        "weight",
        "max_level",
        "min_cost",
        "max_cost",
        "anvil_cost",
        "slots",
    ] {
        if !o.contains_key(k) {
            return Err(format!("missing {k}"));
        }
    }
    let int = |k: &str| o.get(k).and_then(Value::as_i64).ok_or(format!("bad {k}"));
    if !(1..=1024).contains(&int("weight")?) || !(1..=255).contains(&int("max_level")?) {
        return Err("weight or max_level out of range".into());
    }
    Ok(())
}

// Puts data pack enchantments in the registry after vanilla ones, a vanilla key replaces it.
fn register_enchantments(list: BTreeMap<String, Value>) {
    for (key, json) in list {
        let nbt = type_nbt(&json);
        match magnetite_data::network::add_pack_entry("minecraft:enchantment", &key, json, &nbt) {
            Some(id) => tracing::info!("data pack enchantment {key} has id {id}"),
            None => tracing::error!("enchantment {key} has no registry"),
        }
    }
}

/// Reads the dimensions, dimension types and biomes of the enabled packs over vanilla data.
pub(crate) fn load_packs(
    root: &Path,
    enabled: Option<&[String]>,
    level: &str,
    seed: i64,
    structures: bool,
) -> Vec<WorldDef> {
    let all = magnetite_command::datapack::load_packs(&root.join("datapacks"));
    let packs: Vec<_> = match enabled {
        None => all,
        Some(list) => list
            .iter()
            .filter_map(|id| all.iter().find(|p| &p.id == id).cloned())
            .collect(),
    };
    let PackWorlds {
        overlay,
        types,
        stems,
        biomes,
        enchantments,
    } = read_packs(&packs);
    magnetite_data::files::set_overlay(overlay);
    // Templates saved by structure blocks come before the data packs, like vanilla.
    magnetite_worldgen::structure::template::Template::set_world_dir(Some(root.join("generated")));
    register_biomes(biomes);
    register_enchantments(enchantments);
    for (id, bytes) in types {
        if id.starts_with("minecraft:") && dims::dim_type(&id).is_some() {
            tracing::warn!(
                "data pack dimension type {id} replaces a vanilla one, Magnetite keeps vanilla"
            );
            continue;
        }
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(v) => {
                if let Err(e) = load_type(&id, v) {
                    tracing::error!("dimension type {id} cannot load: {e}");
                }
            }
            Err(e) => tracing::error!("dimension type {id} does not parse: {e}"),
        }
    }
    let mut out = Vec::new();
    for (key, bytes) in stems {
        match stem_def(&key, &bytes, level, seed, structures) {
            Ok(d) => out.push(d),
            Err(e) => tracing::error!("dimension {key} cannot load: {e}"),
        }
    }
    out
}

// A data pack dimension, registered under the next free id.
fn stem_def(
    key: &str,
    bytes: &[u8],
    level: &str,
    seed: i64,
    structures: bool,
) -> Result<WorldDef, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let ty = match v.get("type") {
        Some(Value::String(t)) => full(t),
        Some(o @ Value::Object(_)) => {
            load_type(key, o.clone())?;
            key.to_owned()
        }
        _ => return Err("missing type".into()),
    };
    let generator = Gen::from_json(v.get("generator").ok_or("missing generator")?)?;
    let vanilla = matches!(
        key,
        "minecraft:overworld" | "minecraft:the_nether" | "minecraft:the_end"
    );
    if vanilla {
        return Err("Magnetite keeps the vanilla dimension definitions".into());
    }
    let id = dims::register(key, &ty)?;
    Ok(WorldDef {
        id,
        key: key.into(),
        name: bukkit_name(key, level),
        generator,
        seed,
        structures,
        hardcore: false,
        env: Env::of_type(&ty),
        source: Source::Pack,
        spawn: None,
    })
}

/// Settings a plugin creates a world with, like the Bukkit WorldCreator.
pub(crate) struct Creator {
    pub key: String,
    pub name: String,
    pub env: Env,
    pub seed: i64,
    pub kind: String,
    pub settings: String,
    pub structures: bool,
    pub hardcore: bool,
    /// Plugin generator flag bits from plugin_gen, zero for a vanilla world.
    pub plugin: u32,
}

fn data_file(root: &Path, key: &str, name: &str) -> std::path::PathBuf {
    root.join(folder_of_key(key)).join("data").join(name)
}

fn wrap(data: Compound) -> Compound {
    let mut c = Compound::new();
    c.insert("data".into(), Tag::Compound(data));
    c.insert(
        "DataVersion".into(),
        Tag::Int(magnetite_anvil::DATA_VERSION),
    );
    c
}

fn unwrap(tag: Option<Compound>) -> Option<Compound> {
    tag?.get("data")?.as_compound().cloned()
}

/// A plugin world from its creator, using the saved settings when the world exists, like Paper.
pub(crate) fn plugin_def(
    root: &Path,
    files: &crate::storage::FileWriter,
    c: &Creator,
    id: u8,
) -> WorldDef {
    let saved = unwrap(files.read(&data_file(root, &c.key, "minecraft/world_gen_settings.dat")));
    let overrides = unwrap(files.read(&data_file(root, &c.key, "paper/level_overrides.dat")));
    let stem_gen = |s: &Compound| {
        let dims = s.get("dimensions")?.as_compound()?;
        let stem = dims.get(c.env.stem()).or_else(|| dims.values().next())?;
        let v = magnetite_command::util::nbt_to_json(stem);
        Gen::from_json(v.get("generator")?).ok()
    };
    let generator = saved
        .as_ref()
        .and_then(stem_gen)
        .unwrap_or_else(|| match c.env {
            Env::Normal | Env::Custom => Gen::of_level_type(&c.kind, &c.settings),
            e => Gen::vanilla(e.stem()),
        });
    let seed = saved
        .as_ref()
        .and_then(|s| s.get("seed")?.as_i64())
        .unwrap_or(c.seed);
    let structures = saved
        .as_ref()
        .and_then(|s| s.get("generate_structures")?.as_i64())
        .map_or(c.structures, |v| v != 0);
    let hardcore = overrides
        .as_ref()
        .and_then(|o| {
            o.get("difficulty_settings")?
                .as_compound()?
                .get("hardcore")?
                .as_i64()
        })
        .map_or(c.hardcore, |v| v != 0);
    let spawn = overrides.as_ref().and_then(spawn_of);
    WorldDef {
        id,
        key: c.key.clone(),
        name: c.name.clone(),
        generator,
        seed,
        structures,
        hardcore,
        env: c.env,
        source: Source::Plugin,
        spawn,
    }
}

fn spawn_of(o: &Compound) -> Option<([i32; 3], f32)> {
    let s = o.get("spawn")?.as_compound()?;
    let p = match s.get("pos")? {
        Tag::IntArray(a) if a.len() == 3 => [a[0], a[1], a[2]],
        _ => return None,
    };
    let yaw = match s.get("yaw") {
        Some(Tag::Float(f)) => *f,
        _ => 0.0,
    };
    Some((p, yaw))
}

/// The own spawn a world saved in its Paper level overrides.
pub(crate) fn saved_spawn(
    root: &Path,
    files: &crate::storage::FileWriter,
    key: &str,
) -> Option<([i32; 3], f32)> {
    unwrap(files.read(&data_file(root, key, "paper/level_overrides.dat")))
        .as_ref()
        .and_then(spawn_of)
}

/// Queues saved world data, plugin generator settings and Paper overrides with the own spawn.
pub(crate) fn save_world_data(
    root: &Path,
    files: &crate::storage::FileWriter,
    d: &WorldDef,
    game_time: i64,
    difficulty: &str,
) {
    if d.id == dims::OVERWORLD {
        return;
    }
    if d.source != Source::Plugin {
        if d.spawn.is_some() {
            save_overrides(root, files, d, game_time, difficulty);
        }
        return;
    }
    let stem = json!({"type": d.env.stem(), "generator": d.generator.to_json()});
    let mut dimensions = Compound::new();
    dimensions.insert(
        d.env.stem().into(),
        magnetite_command::util::json_to_nbt(&stem),
    );
    let mut settings = Compound::new();
    settings.insert("seed".into(), Tag::Long(d.seed));
    settings.insert("generate_structures".into(), Tag::from(d.structures));
    settings.insert("bonus_chest".into(), Tag::from(false));
    settings.insert("dimensions".into(), Tag::Compound(dimensions));
    files.write(
        data_file(root, &d.key, "minecraft/world_gen_settings.dat"),
        wrap(settings),
        false,
    );
    save_overrides(root, files, d, game_time, difficulty);
}

// The Paper level overrides and metadata of a world.
fn save_overrides(
    root: &Path,
    files: &crate::storage::FileWriter,
    d: &WorldDef,
    game_time: i64,
    difficulty: &str,
) {
    let mut o = Compound::new();
    if let Some((p, yaw)) = d.spawn {
        let mut s = Compound::new();
        s.insert("pos".into(), Tag::IntArray(p.to_vec()));
        s.insert("yaw".into(), Tag::Float(yaw));
        s.insert("pitch".into(), Tag::Float(0.0));
        o.insert("spawn".into(), Tag::Compound(s));
    }
    o.insert("game_time".into(), Tag::Long(game_time));
    o.insert("initialized".into(), Tag::from(true));
    o.insert("game_type".into(), Tag::Int(0));
    let mut diff = Compound::new();
    diff.insert("difficulty".into(), Tag::String(difficulty.into()));
    diff.insert("hardcore".into(), Tag::from(d.hardcore));
    diff.insert("locked".into(), Tag::from(false));
    o.insert("difficulty_settings".into(), Tag::Compound(diff));
    files.write(
        data_file(root, &d.key, "paper/level_overrides.dat"),
        wrap(o),
        false,
    );
    let meta = data_file(root, &d.key, "paper/metadata.dat");
    if files.read(&meta).is_none() {
        let mut m = Compound::new();
        let u = uuid::Uuid::new_v4().as_u128();
        let words = (0..4).map(|i| (u >> (96 - i * 32)) as u32 as i32).collect();
        m.insert("uuid".into(), Tag::IntArray(words));
        files.write(meta, wrap(m), false);
    }
}

/// Host call code of a world that could not be created.
const FAILED: i32 = -4;
/// Host call code of a world that still has players.
const OCCUPIED: i32 = -5;

/// A world as plugins see it, published for the host calls.
#[derive(Clone, Debug)]
pub(crate) struct HostWorld {
    pub id: u8,
    pub key: String,
    pub name: String,
    pub env: Env,
    pub seed: i64,
    pub structures: bool,
    pub hardcore: bool,
    pub kind: &'static str,
    pub sea_level: i32,
    pub spawn: Option<([i32; 3], f32)>,
}

impl HostWorld {
    fn of(d: &WorldDef) -> Self {
        Self {
            id: d.id,
            key: d.key.clone(),
            name: d.name.clone(),
            env: d.env,
            seed: d.seed,
            structures: d.structures,
            hardcore: d.hardcore,
            kind: d.generator.world_type(),
            sea_level: sea_level(&d.generator),
            spawn: d.spawn,
        }
    }

    /// Writes the world record of the world list host call.
    pub fn write(&self, w: &mut magnetite_jvm::wire::WireWriter, loaded: bool) {
        let ty = dims::type_of(self.id);
        let flag = |b: bool, bit: i32| if b { 1 << bit } else { 0 };
        let flags = flag(ty.has_skylight, 0)
            | flag(ty.has_ceiling, 1)
            | flag(
                ty.attribute_flag("minecraft:gameplay/water_evaporates", false),
                2,
            )
            | flag(self.env == Env::Normal, 3)
            | flag(
                ty.attribute_flag("minecraft:gameplay/respawn_anchor_works", false),
                4,
            )
            | flag(ty.fixed_time, 5)
            | flag(
                !ty.attribute_flag("minecraft:gameplay/piglins_zombify", true),
                6,
            )
            | flag(
                ty.attribute_flag("minecraft:gameplay/can_start_raid", true),
                7,
            );
        let (min_y, max_y) = dims::y_range(self.id);
        w.int(i32::from(self.id))
            .str(&self.name)
            .str(&self.key)
            .int(self.env.code())
            .int(i32::from(loaded))
            .int(min_y)
            .int(max_y - min_y + 1)
            .int(ty.logical_height)
            .int(self.sea_level)
            .long(self.seed)
            .int(i32::from(self.structures))
            .int(i32::from(self.hardcore))
            .str(self.kind)
            .str(&folder_of_key(&self.key))
            .int(flags);
    }
}

// Sea level of a generator, like ChunkGenerator.getSeaLevel.
pub(crate) fn sea_level(g: &Gen) -> i32 {
    match g {
        Gen::Noise { settings, .. } => {
            let v = match settings {
                Value::String(n) => magnetite_data::files::data_json(&format!(
                    "worldgen/noise_settings/{}.json",
                    short(n)
                )),
                o => Some(o.clone()),
            };
            v.and_then(|v| v.get("sea_level")?.as_i64())
                .map_or(63, |s| s as i32)
        }
        Gen::Flat { .. } => -63,
        Gen::Debug => 63,
        Gen::Plugin { base, .. } => sea_level(base),
    }
}

/// Reads a world creator from the create host call.
pub(crate) fn read_creator(r: &mut magnetite_jvm::wire::WireReader<'_>) -> Option<Creator> {
    Some(Creator {
        key: r.str()?.to_owned(),
        name: r.str()?.to_owned(),
        env: Env::from_code(r.int()?)?,
        seed: r.long()?,
        kind: r.str()?.to_owned(),
        settings: r.str()?.to_owned(),
        structures: r.int()? != 0,
        hardcore: r.int()? != 0,
        plugin: r.int().unwrap_or(0) as u32,
    })
}

impl crate::game::Game {
    /// Seed of a world, the level seed for every world but plugin ones.
    pub(crate) fn world_seed(&self, dim: u8) -> i64 {
        self.worlds.get(dim).map_or(self.world.seed, |d| d.seed)
    }

    /// Publishes the world list for plugins and applies the spawns they set.
    pub(crate) fn publish_worlds(&mut self) {
        let writes = std::mem::take(&mut *self.host.spawn_writes.lock());
        for (dim, p, yaw) in writes {
            if let Some(d) = self.worlds.get_mut(dim) {
                d.spawn = Some((p, yaw));
            }
        }
        if self.dims.published == self.worlds.generation {
            return;
        }
        self.dims.published = self.worlds.generation;
        let list: Vec<HostWorld> = self.worlds.defs.values().map(HostWorld::of).collect();
        *self.host.world_list.write() = std::sync::Arc::new(list);
    }

    // Spawn of a new world, dry land near the origin like the initial spawn search.
    pub(crate) fn find_world_spawn(&mut self) -> ([i32; 3], f32) {
        if self.dims.active == dims::END {
            return ([100, 49, 0], 0.0);
        }
        let ty = dims::type_of(self.dims.active);
        if ty.has_skylight
            && !ty.has_ceiling
            && let Some(cg) = &self.chunkgen
        {
            let p = cg.spawn_point();
            return ([p[0].floor() as i32, p[1] as i32, p[2].floor() as i32], 0.0);
        }
        let (min, max) = dims::y_range(self.dims.active);
        let top = max.min(min + ty.logical_height - 1);
        self.ensure_chunk(magnetite_world::ChunkPos::new(0, 0));
        let free = |g: &Self, y: i32| {
            !magnetite_data::blocks::is_solid(g.bs([0, y, 0]))
                && !magnetite_data::blocks::is_solid(g.bs([0, y + 1, 0]))
                && magnetite_data::blocks::fluid(g.bs([0, y, 0]))
                    == magnetite_data::blocks::Fluid::None
        };
        let start = self.generator.surface_y().clamp(min + 1, top - 1);
        let y = (start..top)
            .chain((min + 1..start).rev())
            .find(|&y| magnetite_data::blocks::is_solid(self.bs([0, y - 1, 0])) && free(self, y))
            .unwrap_or(start);
        ([0, y, 0], 0.0)
    }

    /// Creates or loads a plugin world, the WorldCreator call. Errors with a host call code.
    pub(crate) fn plugin_create_world(&mut self, c: &Creator) -> Result<HostWorld, i32> {
        if let Some(d) = self
            .worlds
            .defs
            .values()
            .find(|d| d.key == c.key || d.name.eq_ignore_ascii_case(&c.name))
        {
            if d.key != c.key {
                return Err(-1);
            }
            return Ok(HostWorld::of(d));
        }
        if !valid_key(&c.key) {
            return Err(-1);
        }
        // A world a plugin unloaded comes back with its first definition.
        let ty = match c.env {
            Env::Custom => "minecraft:overworld",
            e => e.stem(),
        };
        let pack = load_pack_def(
            &c.key,
            &self.config.level_name,
            self.world.seed,
            self.config.generate_structures,
        );
        let id = match &pack {
            Some(d) => d.id,
            None if c.key == "minecraft:the_nether" || c.key == "minecraft:the_end" => {
                dims::id_of(&c.key).ok_or(FAILED)?
            }
            None => dims::register(&c.key, ty).map_err(|e| {
                tracing::error!("cannot create world {}: {e}", c.key);
                FAILED
            })?,
        };
        let mut def = match pack {
            Some(d) => d,
            None if id <= dims::END => {
                crate::worlds::vanilla(&self.config, self.world.seed, self.config.hardcore)
                    .into_iter()
                    .nth(id as usize)
                    .ok_or(FAILED)?
            }
            None => plugin_def(&self.store.root, &self.store.files, c, id),
        };
        def.name = c.name.clone();
        crate::plugin_gen::adopt(&mut def, c.plugin);
        crate::host_world_queries::reset_world(id);
        self.worlds.insert(def);
        crate::borders::load_one(&self.store.root, &c.key, &mut self.world.cmd);
        // A plugin generator world loads once Java holds its generator, Java then asks for the spawn.
        if c.plugin == 0 {
            let spawn = self.with_dim(id, |g| {
                let s = g.worlds.get(id).and_then(|d| d.spawn);
                s.unwrap_or_else(|| g.find_world_spawn())
            });
            let Some(spawn) = spawn else {
                self.worlds.remove(id);
                dims::retire(id);
                return Err(FAILED);
            };
            if let Some(d) = self.worlds.get_mut(id) {
                d.spawn = Some(spawn);
            }
        }
        self.save_world_data();
        self.publish_worlds();
        let d = self.worlds.get(id).ok_or(FAILED)?;
        tracing::info!("world {} is ready as {}", d.key, d.name);
        Ok(HostWorld::of(d))
    }

    /// Unloads a world for a plugin. With save off the changes since the last save are lost.
    pub(crate) fn plugin_unload_world(&mut self, dim: u8, save: bool) -> Result<(), i32> {
        if dim == dims::OVERWORLD || !self.worlds.contains(dim) {
            return Err(-1);
        }
        if self.views.values().any(|v| v.dim == dim) {
            return Err(OCCUPIED);
        }
        if save {
            self.save_world_data();
        }
        let before = self.dims.active;
        if self.loaded_dims().contains(&dim) {
            self.enter(dims::OVERWORLD);
            if save {
                self.unload_dim(dim);
            } else {
                self.discard_dim(dim);
            }
        }
        if before != dim {
            self.enter(before);
        }
        if let Some((path, tag)) = self.raids.unload(dim, save) {
            self.store.files.write(path, tag, false);
        }
        if save {
            crate::borders::save_one(
                &self.store.root,
                &self.store.files,
                &self.world.cmd,
                dims::key_of(dim),
            );
        } else {
            tracing::info!("{} unloads without saving", name_of(self, dim));
        }
        self.host.block_overlay[dim].lock().clear();
        self.host.dim_writes.lock().retain(|w| w.0 != dim);
        let removed = self.worlds.remove(dim);
        crate::host_world_queries::reset_world(dim);
        if removed.is_some_and(|d| d.source == Source::Plugin) {
            dims::retire(dim);
        }
        self.store.flush();
        self.publish_worlds();
        tracing::info!("unloaded world {}", dims::key_of(dim));
        Ok(())
    }

    /// Drops a loaded world without saving like Paper. Writes queued before still land.
    pub(crate) fn discard_dim(&mut self, dim: u8) {
        if dim == dims::OVERWORLD || !self.enter(dim) {
            return;
        }
        // Light owed to block edits is finished, so no work for this world stays queued.
        self.flush_light();
        let all: Vec<magnetite_world::ChunkPos> = self.chunks.keys().copied().collect();
        for pos in all {
            let ids = match self.chunks.get_mut(&pos) {
                Some(c) => c.inner_mut().entities.clone(),
                None => continue,
            };
            for id in ids {
                self.remove_entity_as(id, false);
            }
        }
        self.store.forget_kept(dim);
        self.store.chunks.flush();
        self.enter(dims::OVERWORLD);
        self.drop_slot(dim, false);
    }

    /// Queues the saved data of every world.
    pub(crate) fn save_world_data(&self) {
        let difficulty = self.world.difficulty.name();
        for d in self.worlds.defs.values() {
            save_world_data(
                &self.store.root,
                &self.store.files,
                d,
                self.world.game_time,
                difficulty,
            );
        }
    }

    /// Finds and keeps the own spawn of a world when a plugin first needs it, like Paper.
    pub(crate) fn ensure_spawn(&mut self, dim: u8) -> bool {
        let Some(d) = self.worlds.get(dim) else {
            return false;
        };
        if dim == dims::OVERWORLD || d.spawn.is_some() {
            return true;
        }
        let saved = saved_spawn(&self.store.root, &self.store.files, &d.key);
        let spawn = match saved {
            Some(s) => s,
            None => match self.with_dim(dim, |g| g.find_world_spawn()) {
                Some(s) => s,
                None => return false,
            },
        };
        if let Some(d) = self.worlds.get_mut(dim) {
            d.spawn = Some(spawn);
            self.worlds.generation += 1;
        }
        self.save_world_data();
        self.publish_worlds();
        true
    }
}

fn name_of(g: &crate::game::Game, dim: u8) -> String {
    g.worlds
        .get(dim)
        .map_or_else(String::new, |d| d.name.clone())
}

// The data pack definition of a key, so a pack dimension a plugin unloaded loads again.
fn load_pack_def(key: &str, level: &str, seed: i64, structures: bool) -> Option<WorldDef> {
    let (ns, path) = key.split_once(':')?;
    let bytes = magnetite_data::files::data(&if ns == "minecraft" {
        format!("dimension/{path}.json")
    } else {
        format!("dimension/{ns}:{path}.json")
    })?;
    stem_def(key, &bytes, level, seed, structures).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keys_and_folders() {
        assert_eq!(bukkit_name("minecraft:the_nether", "world"), "world_nether");
        assert_eq!(bukkit_name("ns:sky", "world"), "ns_sky");
        assert_eq!(folder_of_key("ns:a/b"), "dimensions/ns/a/b");
        assert!(valid_key("ns:a/b-c.d"));
        assert!(!valid_key("ns:A"));
        assert_eq!(
            overlay_key("ns", "worldgen/noise_settings/x.json").as_deref(),
            Some("worldgen/noise_settings/ns:x.json")
        );
        assert_eq!(
            overlay_key("ns", "tags/worldgen/biome/x.json").as_deref(),
            Some("tags/worldgen/biome/ns:x.json")
        );
        assert_eq!(
            overlay_key("ns", "dispense_behavior/x.json").as_deref(),
            Some("dispense_behavior/ns:x.json")
        );
        assert_eq!(overlay_key("ns", "function/x.mcfunction"), None);
    }

    #[test]
    fn generators_round_trip() {
        for g in [
            Gen::vanilla("minecraft:the_nether"),
            Gen::flat_default(),
            Gen::Debug,
            Gen::of_level_type("AMPLIFIED", ""),
        ] {
            assert_eq!(Gen::from_json(&g.to_json()).unwrap(), g);
        }
        assert_eq!(
            Gen::of_level_type("LARGE_BIOMES", "").world_type(),
            "LARGE_BIOMES"
        );
        let set = DimSet::overworld();
        set.set(&[0, 70, 200]);
        assert!(set.contains(70) && !set.contains(71));
        assert_eq!(set.list(), vec![0, 70, 200]);
    }

    #[test]
    fn custom_types_reach_clients_as_nbt() {
        let t = add_type(
            "worlds_test:low",
            json!({"min_y": 0, "height": 128, "has_skylight": true, "coordinate_scale": 2.0}),
        );
        assert_eq!(
            dims::y_range(dims::register("worlds_test:a", t.key).unwrap()),
            (0, 127)
        );
        let nbt = t.nbt.clone().unwrap();
        let tag = magnetite_nbt::read_network(&mut nbt.as_slice())
            .unwrap()
            .unwrap();
        let c = tag.as_compound().unwrap();
        assert_eq!(c.get("height"), Some(&Tag::Int(128)));
        assert_eq!(c.get("has_skylight"), Some(&Tag::Byte(1)));
        assert_eq!(c.get("coordinate_scale"), Some(&Tag::Double(2.0)));
        assert!(
            dims::custom_types()
                .iter()
                .any(|(k, _)| *k == "worlds_test:low")
        );
    }

    #[test]
    fn types_keep_their_height_within_vanilla_limits() {
        let tall = load_type(
            "worlds_test:tall",
            json!({"min_y": -128, "height": 512, "logical_height": 512, "has_skylight": true}),
        )
        .unwrap();
        assert_eq!(
            (tall.min_y, tall.height, tall.logical_height),
            (-128, 512, 512)
        );
        let nbt = tall.nbt.clone().unwrap();
        let tag = magnetite_nbt::read_network(&mut nbt.as_slice())
            .unwrap()
            .unwrap();
        let c = tag.as_compound().unwrap();
        assert_eq!(c.get("min_y"), Some(&Tag::Int(-128)));
        assert_eq!(c.get("height"), Some(&Tag::Int(512)));
        for bad in [
            json!({"min_y": -120, "height": 512, "logical_height": 512}),
            json!({"min_y": 0, "height": 250, "logical_height": 250}),
            json!({"min_y": 0, "height": 256, "logical_height": 300}),
            json!({"min_y": 1024, "height": 1024, "logical_height": 0}),
            json!({"min_y": 0, "height": 256}),
        ] {
            assert!(load_type("worlds_test:bad", bad).is_err());
        }
        assert!(dims::dim_type("worlds_test:bad").is_none());
    }
}

#[cfg(test)]
#[path = "worlds_tests.rs"]
mod worlds_tests;

#[cfg(test)]
#[path = "tall_tests.rs"]
mod tall_tests;
