use crate::argument::BlockText;
use crate::dispatch::CommandError;
use crate::reader::Reader;
use crate::server::Server;
use crate::snbt;
use magnetite_entity::loot::{LootContext, mob_env};
use magnetite_nbt::{Compound, Tag};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

/// Tag files of the data packs by registry and tag id.
pub type PackTags =
    std::collections::BTreeMap<String, std::collections::BTreeMap<String, Vec<serde_json::Value>>>;

fn pack_tags() -> &'static std::sync::RwLock<Arc<PackTags>> {
    static P: OnceLock<std::sync::RwLock<Arc<PackTags>>> = OnceLock::new();
    P.get_or_init(Default::default)
}

/// Members of the tags plugins filled by registry and tag id.
pub type PluginTags =
    std::collections::BTreeMap<String, std::collections::BTreeMap<String, Vec<String>>>;

static PLUGIN_TAGS: std::sync::RwLock<PluginTags> =
    std::sync::RwLock::new(std::collections::BTreeMap::new());

/// Replaces the tags of plugins and forgets the resolved tags.
pub fn set_plugin_tags(tags: PluginTags) {
    *PLUGIN_TAGS.write().unwrap_or_else(|e| e.into_inner()) = tags;
    if let Ok(mut c) = tag_cache().lock() {
        c.clear();
    }
}

/// True when plugins filled tags of a registry.
pub fn has_plugin_tags(kind: &str) -> bool {
    let tags = PLUGIN_TAGS.read().unwrap_or_else(|e| e.into_inner());
    tags.contains_key(kind)
}

fn plugin_tag(kind: &str, name: &str) -> Option<Vec<String>> {
    let tags = PLUGIN_TAGS.read().unwrap_or_else(|e| e.into_inner());
    tags.get(kind)?.get(&crate::state::normalize(name)).cloned()
}

/// One line of a tag file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagLine {
    /// Id of the entry or the nested tag.
    pub id: String,
    /// It names a tag.
    pub tag: bool,
    /// The tag needs it.
    pub required: bool,
}

/// Replaces the data pack tags and forgets the resolved tags.
pub fn set_pack_tags(tags: PackTags) {
    if let Ok(mut p) = pack_tags().write() {
        *p = Arc::new(tags);
    }
    if let Ok(mut c) = tag_cache().lock() {
        c.clear();
    }
}

/// Ids of the tags data packs define for a registry such as block.
pub fn data_tag_names(kind: &str) -> Vec<String> {
    let packs = pack_tags().read().unwrap_or_else(|e| e.into_inner());
    let tags = packs.get(kind).into_iter();
    tags.flat_map(|m| m.keys().cloned()).collect()
}

/// Ids of the tags data packs and plugins define for a registry such as block.
pub fn pack_tag_names(kind: &str) -> Vec<String> {
    let mut out = data_tag_names(kind);
    let plugins = PLUGIN_TAGS.read().unwrap_or_else(|e| e.into_inner());
    let tags = plugins.get(kind).into_iter();
    out.extend(tags.flat_map(|m| m.keys().cloned()));
    out
}

/// Members of a tag with nested tags resolved.
pub fn tag_values(kind: &str, tag: &str) -> Vec<String> {
    let mut v: Vec<String> = tag_members(kind, tag).iter().cloned().collect();
    v.sort();
    v
}

fn tag_cache() -> &'static Mutex<HashMap<String, Arc<HashSet<String>>>> {
    static C: OnceLock<Mutex<HashMap<String, Arc<HashSet<String>>>>> = OnceLock::new();
    C.get_or_init(Default::default)
}

// Members of a vanilla tag of a registry such as block.
fn tag_members(kind: &str, name: &str) -> Arc<HashSet<String>> {
    let key = format!("{kind}/{name}");
    if let Some(v) = tag_cache().lock().ok().and_then(|c| c.get(&key).cloned()) {
        return v;
    }
    let mut set = HashSet::new();
    collect_tag(kind, name, &mut set, 0);
    let arc = Arc::new(set);
    if let Ok(mut c) = tag_cache().lock() {
        c.insert(key, arc.clone());
    }
    arc
}

fn collect_tag(kind: &str, name: &str, out: &mut HashSet<String>, depth: u32) {
    if depth > 16 {
        return;
    }
    if let Some(all) = plugin_tag(kind, name) {
        out.extend(all);
        return;
    }
    for line in tag_lines(kind, name) {
        if line.tag {
            collect_tag(kind, &line.id, out, depth + 1);
        } else {
            out.insert(line.id);
        }
    }
}

/// The lines of a tag in the vanilla data and the data packs.
pub fn tag_lines(kind: &str, name: &str) -> Vec<TagLine> {
    let path = name.strip_prefix("minecraft:").unwrap_or(name);
    let mut values: Vec<serde_json::Value> = Vec::new();
    if !name.contains(':') || name.starts_with("minecraft:") {
        let vanilla = magnetite_data::files::data_json(&format!("tags/{kind}/{path}.json"));
        values.extend(vanilla.iter().flat_map(tag_entries));
    }
    let packs = pack_tags().read().map(|p| p.clone()).unwrap_or_default();
    for f in packs
        .get(kind)
        .and_then(|m| m.get(&crate::state::normalize(name)))
        .into_iter()
        .flatten()
    {
        // A replacing file drops what earlier packs added.
        if f.get("replace").and_then(|r| r.as_bool()).unwrap_or(false) {
            values.clear();
        }
        values.extend(tag_entries(f));
    }
    let line = |e: &serde_json::Value| {
        let s = match e {
            serde_json::Value::String(s) => s.as_str(),
            serde_json::Value::Object(o) => o.get("id")?.as_str()?,
            _ => return None,
        };
        let id = s.strip_prefix('#').unwrap_or(s);
        let required = e.get("required").and_then(serde_json::Value::as_bool);
        (!id.is_empty()).then(|| TagLine {
            id: crate::state::normalize(id),
            tag: s.starts_with('#'),
            required: required.unwrap_or(true),
        })
    };
    values.iter().filter_map(line).collect()
}

fn tag_entries(v: &serde_json::Value) -> Vec<serde_json::Value> {
    v.get("values")
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default()
}

/// Whether a tag of a registry has any member.
pub fn tag_known(kind: &str, tag: &str) -> bool {
    !tag_members(kind, tag).is_empty()
}

/// Whether an id is in a tag of the vanilla data or the data packs.
pub fn in_tag(kind: &str, tag: &str, id: &str) -> bool {
    tag_members(kind, tag).contains(&crate::state::normalize(id))
}

/// A parsed block predicate such as stone, a tag, or oak_log with properties.
#[derive(Debug, Clone)]
pub struct BlockPred(BlockText);

impl BlockPred {
    /// Parses the argument text.
    pub fn parse(raw: &str) -> Result<BlockPred, CommandError> {
        Ok(BlockPred(crate::argument::block(
            &mut Reader::new(raw, 0),
            true,
        )?))
    }

    /// Whether a block state and block entity match.
    pub fn test(&self, state: u32, entity: Option<&Compound>) -> bool {
        let Some(block) = magnetite_data::blocks::block_of_state(state) else {
            return false;
        };
        let ok = if self.0.tag {
            in_tag("block", &self.0.name, block.name)
        } else {
            crate::state::normalize(block.name) == self.0.name
        };
        if !ok {
            return false;
        }
        for (k, v) in &self.0.properties {
            if state_prop(block, state, k).is_none_or(|x| x != *v) {
                return false;
            }
        }
        match &self.0.nbt {
            Some(p) => entity.is_some_and(|e| {
                snbt::matches(&Tag::Compound(p.clone()), Some(&Tag::Compound(e.clone())))
            }),
            None => true,
        }
    }

    /// Whether the predicate needs block entity data.
    pub fn needs_entity(&self) -> bool {
        self.0.nbt.is_some()
    }
}

/// Value of a block state property.
pub fn state_prop(
    block: &magnetite_data::blocks::BlockInfo,
    state: u32,
    key: &str,
) -> Option<String> {
    let mut idx = state - block.first_state;
    for (name, vals) in block.properties.iter().rev() {
        let n = vals.len() as u32;
        let cur = idx % n;
        idx /= n;
        if *name == key {
            return Some(vals[cur as usize].to_string());
        }
    }
    None
}

/// Tests a block predicate against the world.
pub fn block_matches(server: &dyn Server, pred: &BlockPred, pos: [i32; 3]) -> bool {
    let Some(state) = server.block(pos) else {
        return false;
    };
    let ent = if pred.needs_entity() {
        server.block_entity_nbt(pos)
    } else {
        None
    };
    pred.test(state, ent.as_ref())
}

/// Integer range like 1, 1.., ..5 or 1..5.
pub fn int_range(s: &str) -> Option<(Option<i64>, Option<i64>)> {
    let num = |t: &str| {
        if t.is_empty() {
            Ok(None)
        } else {
            t.parse::<i64>().map(Some)
        }
    };
    match s.split_once("..") {
        Some((a, b)) => Some((num(a).ok()?, num(b).ok()?)),
        None => {
            let v = s.parse::<i64>().ok()?;
            Some((Some(v), Some(v)))
        }
    }
}

/// Float range like 1.5, 1.5.., ..5 or 1..5.5.
pub fn float_range(s: &str) -> Option<(Option<f64>, Option<f64>)> {
    let num = |t: &str| {
        if t.is_empty() {
            Ok(None)
        } else {
            t.parse::<f64>().map(Some)
        }
    };
    match s.split_once("..") {
        Some((a, b)) => Some((num(a).ok()?, num(b).ok()?)),
        None => {
            let v = s.parse::<f64>().ok()?;
            Some((Some(v), Some(v)))
        }
    }
}

/// Whether a value is in a range.
pub fn in_range(r: (Option<i64>, Option<i64>), v: i64) -> bool {
    r.0.is_none_or(|a| v >= a) && r.1.is_none_or(|b| v <= b)
}

/// Whether a float is in a range.
pub fn in_frange(r: (Option<f64>, Option<f64>), v: f64) -> bool {
    r.0.is_none_or(|a| v >= a) && r.1.is_none_or(|b| v <= b)
}

/// A predicate of the data packs or the vanilla data by id.
pub fn predicate(cmd: &crate::state::CommandState, id: &str) -> Option<serde_json::Value> {
    if let Some(v) = cmd.library.json("predicate", id) {
        return Some(v.clone());
    }
    let path = id.strip_prefix("minecraft:").unwrap_or(id);
    magnetite_data::files::data_json(&format!("predicate/{path}.json"))
}

/// Tests a loot condition that knows nothing but a position.
pub(crate) fn bare(condition: &serde_json::Value, pos: [f64; 3]) -> bool {
    let ctx = LootContext {
        origin: Some(pos),
        ..Default::default()
    };
    let extra = Default::default();
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    let mut rng = magnetite_entity::Rng::new(seed);
    let mut env = mob_env(&ctx, &extra, None, &mut rng);
    magnetite_entity::loot::test(&mut env, condition, 0)
}
