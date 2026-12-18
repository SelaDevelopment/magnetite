use crate::dispatch::CommandError;
use crate::lang::{text, tr};
use crate::selector::Source;
use crate::server::Server;
use crate::snbt;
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
pub struct BlockPred {
    tag: bool,
    name: String,
    props: Vec<(String, String)>,
    nbt: Option<Compound>,
}

impl BlockPred {
    /// Parses the argument text.
    pub fn parse(raw: &str) -> Result<BlockPred, CommandError> {
        let (head, nbt) =
            match raw.find('{') {
                Some(i) => (
                    &raw[..i],
                    Some(snbt::parse_compound(&raw[i..]).map_err(|_| {
                        CommandError::from(tr("argument.nbt.invalid", vec![text("")]))
                    })?),
                ),
                None => (raw, None),
            };
        let (id, props) = match head.split_once('[') {
            Some((id, rest)) => (id, rest.trim_end_matches(']')),
            None => (head, ""),
        };
        let tag = id.starts_with('#');
        let id = id.trim_start_matches('#');
        let name = crate::state::normalize(id);
        if !tag && magnetite_data::blocks::by_name(&name).is_none() {
            return Err(tr("argument.block.id.invalid", vec![text(id)]).into());
        }
        let mut pairs = Vec::new();
        for kv in props.split(',').filter(|s| !s.trim().is_empty()) {
            let (k, v) = kv.split_once('=').ok_or_else(|| {
                CommandError::from(tr("argument.block.property.unclosed", vec![]))
            })?;
            pairs.push((k.trim().to_owned(), v.trim().to_owned()));
        }
        Ok(BlockPred {
            tag,
            name,
            props: pairs,
            nbt,
        })
    }

    /// Whether a block state and block entity match.
    pub fn test(&self, state: u32, entity: Option<&Compound>) -> bool {
        let Some(block) = magnetite_data::blocks::block_of_state(state) else {
            return false;
        };
        let ok = if self.tag {
            in_tag("block", &self.name, block.name)
        } else {
            crate::state::normalize(block.name) == self.name
        };
        if !ok {
            return false;
        }
        for (k, v) in &self.props {
            if state_prop(block, state, k).is_none_or(|x| x != *v) {
                return false;
            }
        }
        match &self.nbt {
            Some(p) => entity.is_some_and(|e| {
                snbt::matches(&Tag::Compound(p.clone()), Some(&Tag::Compound(e.clone())))
            }),
            None => true,
        }
    }

    /// Whether the predicate needs block entity data.
    pub fn needs_entity(&self) -> bool {
        self.nbt.is_some()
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

fn bounds_f(v: &serde_json::Value, x: f64) -> bool {
    match v {
        serde_json::Value::Number(n) => n.as_f64() == Some(x),
        serde_json::Value::Object(o) => {
            o.get("min").and_then(|m| m.as_f64()).is_none_or(|m| x >= m)
                && o.get("max").and_then(|m| m.as_f64()).is_none_or(|m| x <= m)
        }
        _ => true,
    }
}

fn pseudo_random(seed: u64) -> f64 {
    crate::numbers::Rng::from_seed(seed.wrapping_mul(0x9E3779B97F4A7C15)).double()
}

/// Evaluates a loot condition JSON for a command source. Unknown kinds count as true.
pub fn eval_predicate(
    server: &dyn Server,
    src: &Source,
    v: &serde_json::Value,
    depth: u32,
) -> bool {
    if depth > 16 {
        return false;
    }
    if let Some(a) = v.as_array() {
        return a.iter().all(|p| eval_predicate(server, src, p, depth + 1));
    }
    let kind = v
        .get("condition")
        .or_else(|| v.get("type"))
        .and_then(|c| c.as_str())
        .map(|c| c.trim_start_matches("minecraft:"))
        .unwrap_or("");
    let sub = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
    };
    match kind {
        "all_of" => sub("terms")
            .iter()
            .all(|p| eval_predicate(server, src, p, depth + 1)),
        "any_of" => sub("terms")
            .iter()
            .any(|p| eval_predicate(server, src, p, depth + 1)),
        "inverted" => v
            .get("term")
            .is_none_or(|t| !eval_predicate(server, src, t, depth + 1)),
        "random_chance" => {
            let chance = v.get("chance").and_then(|c| c.as_f64()).unwrap_or(1.0);
            let t = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(1, |d| d.as_nanos() as u64);
            pseudo_random(t) < chance
        }
        "time_check" => {
            let day = server.world_ref().day_time();
            let t = match v.get("period").and_then(|p| p.as_i64()) {
                Some(p) if p > 0 => day % p,
                _ => day,
            };
            v.get("value").is_none_or(|b| bounds_f(b, t as f64))
        }
        "weather_check" => {
            let w = server.world_ref().weather;
            v.get("raining")
                .and_then(|r| r.as_bool())
                .is_none_or(|r| r == w.is_raining())
                && v.get("thundering")
                    .and_then(|r| r.as_bool())
                    .is_none_or(|r| r == w.is_thundering())
        }
        "environment_attribute_check" => server.attribute_check(v, src.pos),
        "value_check" => true,
        "entity_properties" => {
            let Some(id) = src.player else {
                return false;
            };
            let Some(t) = server.entities().into_iter().find(|t| t.id == id) else {
                return false;
            };
            match v.get("predicate") {
                Some(p) => entity_matches(server, &t, p),
                None => true,
            }
        }
        "entity_scores" => {
            let Some(id) = src.player else {
                return false;
            };
            let Some(t) = server.entities().into_iter().find(|t| t.id == id) else {
                return false;
            };
            let holder = crate::util::holder_name(&t);
            let Some(obj) = v.get("scores").and_then(|s| s.as_object()) else {
                return true;
            };
            obj.iter().all(|(o, b)| {
                server
                    .cmd()
                    .scoreboard
                    .get(&holder, o)
                    .is_some_and(|s| bounds_f(b, s.value as f64))
            })
        }
        "location_check" => {
            let Some(p) = v.get("predicate") else {
                return true;
            };
            let pos = [
                (src.pos[0] + v.get("offsetX").and_then(|x| x.as_f64()).unwrap_or(0.0)).floor()
                    as i32,
                (src.pos[1] + v.get("offsetY").and_then(|x| x.as_f64()).unwrap_or(0.0)).floor()
                    as i32,
                (src.pos[2] + v.get("offsetZ").and_then(|x| x.as_f64()).unwrap_or(0.0)).floor()
                    as i32,
            ];
            location_matches(server, pos, p)
        }
        "reference" => true,
        _ => true,
    }
}

fn location_matches(server: &dyn Server, pos: [i32; 3], p: &serde_json::Value) -> bool {
    if let Some(b) = p.get("biomes") {
        let ids: Vec<&str> = match b {
            serde_json::Value::String(s) => vec![s.as_str()],
            serde_json::Value::Array(a) => a.iter().filter_map(|x| x.as_str()).collect(),
            _ => vec![],
        };
        let here = server.biome_at(pos).unwrap_or_default();
        let ok = ids.iter().any(|i| match i.strip_prefix('#') {
            Some(t) => in_tag("worldgen/biome", t, &here),
            None => crate::state::normalize(i) == here,
        });
        if !ids.is_empty() && !ok {
            return false;
        }
    }
    if let Some(b) = p.get("block")
        && let Some(blocks) = b.get("blocks")
    {
        let ids: Vec<&str> = match blocks {
            serde_json::Value::String(s) => vec![s.as_str()],
            serde_json::Value::Array(a) => a.iter().filter_map(|x| x.as_str()).collect(),
            _ => vec![],
        };
        let state = server.block(pos).unwrap_or(0);
        let name = magnetite_data::blocks::block_of_state(state).map_or("", |b| b.name);
        let ok = ids.iter().any(|i| match i.strip_prefix('#') {
            Some(t) => in_tag("block", t, name),
            None => crate::state::normalize(i) == crate::state::normalize(name),
        });
        if !ids.is_empty() && !ok {
            return false;
        }
    }
    if let Some(y) = p.get("position").and_then(|x| x.get("y"))
        && !bounds_f(y, pos[1] as f64)
    {
        return false;
    }
    true
}

fn entity_matches(server: &dyn Server, t: &crate::selector::Target, p: &serde_json::Value) -> bool {
    if let Some(ty) = p.get("type").and_then(|x| x.as_str()) {
        let ok = match ty.strip_prefix('#') {
            Some(tag) => in_tag("entity_type", tag, &t.kind),
            None => crate::state::normalize(ty) == t.kind,
        };
        if !ok {
            return false;
        }
    }
    if let Some(n) = p.get("nbt").and_then(|x| x.as_str()) {
        let (Ok(pat), Some(have)) = (snbt::parse(n), server.entity_nbt(t.id)) else {
            return false;
        };
        if !snbt::matches(&pat, Some(&Tag::Compound(have))) {
            return false;
        }
    }
    if let Some(team) = p.get("team").and_then(|x| x.as_str()) {
        let holder = crate::util::holder_name(t);
        if server
            .cmd()
            .scoreboard
            .team_of(&holder)
            .map(|x| x.name.as_str())
            != Some(team)
        {
            return false;
        }
    }
    if let Some(flags) = p.get("flags").and_then(|x| x.as_object())
        && let Some(f) = flags.get("is_on_fire").and_then(|x| x.as_bool())
    {
        let fire = server
            .entity_nbt(t.id)
            .and_then(|c| c.get("Fire").and_then(Tag::as_i64))
            .unwrap_or(0)
            > 0;
        if fire != f {
            return false;
        }
    }
    if let Some(g) = p.get("type_specific").and_then(|x| x.get("gamemode")) {
        let want: Vec<&str> = g
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
            .unwrap_or_default();
        let have = t.game_mode.map(|m| m.name());
        if !want.is_empty() && !want.iter().any(|w| Some(*w) == have) {
            return false;
        }
    }
    true
}
