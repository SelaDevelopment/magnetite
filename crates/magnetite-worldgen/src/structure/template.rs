// Structure templates from the world generated folder, data packs and structure blocks.

use super::geom::{BoundingBox, Direction, Mirror, Pos, Rotation, transform};
use super::states;
use crate::random::{LegacyRandomSource, RandomSource, mth_get_seed};
use magnetite_nbt::{Compound, Tag};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

/// A block of a template with its optional block entity data.
#[derive(Debug, Clone)]
pub struct BlockInfo {
    /// Position inside the template.
    pub pos: Pos,
    /// Block state id.
    pub state: u32,
    /// Block entity data.
    pub nbt: Option<Arc<Compound>>,
}

/// An entity stored in a template.
#[derive(Debug, Clone)]
pub struct TemplateEntity {
    /// Position inside the template.
    pub pos: (f64, f64, f64),
    /// Block position inside the template.
    pub block_pos: Pos,
    /// Entity data.
    pub nbt: Compound,
}

/// A jigsaw block of a template.
#[derive(Debug, Clone)]
pub struct JigsawInfo {
    /// Position.
    pub pos: Pos,
    /// State id.
    pub state: u32,
    /// Front direction.
    pub front: Direction,
    /// Top direction.
    pub top: Direction,
    /// True for rollable joints.
    pub rollable: bool,
    /// Name of this connector, none for feature elements.
    pub name: Option<Arc<str>>,
    /// Pool to pull from.
    pub pool: Arc<str>,
    /// Name of the connector to attach to.
    pub target: Arc<str>,
    pub placement_priority: i32,
    pub selection_priority: i32,
}

/// A loaded structure template.
#[derive(Debug, Clone)]
pub struct Template {
    /// Size in blocks.
    pub size: Pos,
    /// Block lists per palette in vanilla order.
    pub palettes: Vec<Vec<BlockInfo>>,
    /// Entities of the template.
    pub entities: Vec<TemplateEntity>,
    /// Author, kept in memory only like vanilla, a question mark for loaded files.
    pub author: String,
    /// Plugin data saved as BukkitValues like a Paper template, none when empty.
    pub values: Option<Compound>,
    jigsaws: Vec<Vec<JigsawInfo>>,
}

// Bumped whenever a cached template changes, so the per thread caches start over.
static EPOCH: AtomicU64 = AtomicU64::new(0);

// Generated folder of the world, read before the data packs like vanilla.
static WORLD_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);

type Cache = Mutex<HashMap<String, Option<Arc<Template>>>>;

// Templates shared by every thread, keyed without the minecraft namespace.
fn cache() -> &'static Cache {
    static CACHE: OnceLock<Cache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn key_of(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}

fn int_list(t: Option<&Tag>) -> Pos {
    match t {
        Some(Tag::List(l)) if l.len() >= 3 => {
            let g = |i: usize| l[i].as_i64().unwrap_or(0) as i32;
            (g(0), g(1), g(2))
        }
        _ => (0, 0, 0),
    }
}

fn ints(v: [i32; 3]) -> Tag {
    Tag::List(v.into_iter().map(Tag::Int).collect())
}

fn parse_state(c: &Compound) -> u32 {
    let name = c
        .get("id")
        .or_else(|| c.get("Name"))
        .and_then(Tag::as_str)
        .unwrap_or("minecraft:air");
    let mut props: Vec<(String, String)> = Vec::new();
    if let Some(Tag::Compound(p)) = c.get("properties").or_else(|| c.get("Properties")) {
        for (k, v) in p {
            if let Some(s) = v.as_str() {
                props.push((k.clone(), s.to_owned()));
            }
        }
    }
    let refs: Vec<(&str, &str)> = props
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    states::state_with(name, &refs)
}

// Block state in the saved form, like vanilla NbtUtils writeBlockState.
fn write_state(state: u32) -> Tag {
    let mut c = Compound::new();
    c.insert(
        "id".into(),
        Tag::String(states::block_name(state).to_owned()),
    );
    let props = states::props(state);
    if !props.is_empty() {
        let p: Compound = props
            .into_iter()
            .map(|(k, v)| (k.to_owned(), Tag::String(v.to_owned())))
            .collect();
        c.insert("properties".into(), Tag::Compound(p));
    }
    Tag::Compound(c)
}

fn is_full_block(state: u32) -> bool {
    let b = magnetite_data::blocks::collision_boxes(state);
    b.len() == 1 && b[0] == [0.0, 0.0, 0.0, 1.0, 1.0, 1.0]
}

fn norm_id(s: &str) -> String {
    if s.contains(':') {
        s.to_owned()
    } else {
        format!("minecraft:{s}")
    }
}

fn parse_jigsaw(b: &BlockInfo) -> Option<JigsawInfo> {
    let nbt = b.nbt.as_ref()?;
    let orient = states::get(b.state, "orientation").unwrap_or("north_up");
    let (f, t) = orient.split_once('_')?;
    let front = Direction::from_name(f)?;
    let top = Direction::from_name(t)?;
    let s = |k: &str| nbt.get(k).and_then(Tag::as_str).map(norm_id);
    let rollable = match nbt.get("joint").and_then(Tag::as_str) {
        Some("rollable") => true,
        Some("aligned") => false,
        _ => !front.is_horizontal(),
    };
    Some(JigsawInfo {
        pos: b.pos,
        state: b.state,
        front,
        top,
        rollable,
        name: Some(s("name").unwrap_or_else(|| "minecraft:empty".into()).into()),
        pool: s("pool").unwrap_or_else(|| "minecraft:empty".into()).into(),
        target: s("target")
            .unwrap_or_else(|| "minecraft:empty".into())
            .into(),
        placement_priority: nbt
            .get("placement_priority")
            .and_then(Tag::as_i64)
            .unwrap_or(0) as i32,
        selection_priority: nbt
            .get("selection_priority")
            .and_then(Tag::as_i64)
            .unwrap_or(0) as i32,
    })
}

fn gunzip(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(bytes)
            .read_to_end(&mut out)
            .ok()?;
        Some(out)
    } else {
        Some(bytes.to_vec())
    }
}

// Sorts blocks like vanilla buildInfoList, full blocks, then others, then block entities.
fn sort_blocks(blocks: Vec<BlockInfo>) -> Vec<BlockInfo> {
    let (mut full, mut other, mut entities) = (Vec::new(), Vec::new(), Vec::new());
    for info in blocks {
        if info.nbt.is_some() {
            entities.push(info);
        } else if is_full_block(info.state) {
            full.push(info);
        } else {
            other.push(info);
        }
    }
    let key = |b: &BlockInfo| (b.pos.1, b.pos.0, b.pos.2);
    full.sort_by_key(key);
    other.sort_by_key(key);
    entities.sort_by_key(key);
    full.extend(other);
    full.extend(entities);
    full
}

// True for a path segment vanilla FileUtil accepts and that is portable.
fn portable_segment(s: &str) -> bool {
    if matches!(s, "" | "." | "..")
        || !s
            .bytes()
            .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_'))
        || s.ends_with('.')
    {
        return false;
    }
    let stem = s.split('.').next().unwrap_or(s).to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    !reserved
}

/// Splits a resource name into namespace and path like vanilla Identifier tryParse.
pub fn parse_id(name: &str) -> Option<(&str, &str)> {
    let path_ok = |p: &str| {
        p.bytes()
            .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'/'))
    };
    match name.find(':') {
        Some(0) => path_ok(&name[1..]).then_some(("minecraft", &name[1..])),
        Some(i) => {
            let (ns, path) = (&name[..i], &name[i + 1..]);
            let ns_ok = ns != ".."
                && ns
                    .bytes()
                    .all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_'));
            (ns_ok && path_ok(path)).then_some((ns, path))
        }
        None => path_ok(name).then_some(("minecraft", name)),
    }
}

impl Template {
    /// Loads a template by name, such as village/plains/houses/plains_small_house_1.
    pub fn load(name: &str) -> Option<Arc<Template>> {
        type Local = (u64, HashMap<String, Option<Arc<Template>>>);
        thread_local! {
            // Per thread copy of the shared cache, so a lookup takes no lock.
            static LOCAL: std::cell::RefCell<Local> = Default::default();
        }
        let epoch = EPOCH.load(Ordering::Acquire);
        let hit = LOCAL.with(|l| {
            let mut l = l.borrow_mut();
            if l.0 != epoch {
                l.1.clear();
                l.0 = epoch;
            }
            l.1.get(name).cloned()
        });
        if let Some(t) = hit {
            return t;
        }
        let t = Self::load_shared(name);
        LOCAL.with(|l| {
            let mut l = l.borrow_mut();
            if l.0 == epoch {
                l.1.insert(name.to_owned(), t.clone());
            }
        });
        t
    }

    // Loads a template through the cache shared by every thread.
    fn load_shared(name: &str) -> Option<Arc<Template>> {
        let key = key_of(name).to_owned();
        if let Some(t) = cache().lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return t.clone();
        }
        let loaded = Self::read(&key).map(Arc::new);
        // A template stored meanwhile wins over the one just read.
        cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(key)
            .or_insert(loaded)
            .clone()
    }

    fn read(key: &str) -> Option<Template> {
        let dir = WORLD_DIR.read().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(path) = dir.and_then(|d| Self::file_path(&d, key))
            && let Some(t) = Self::read_file(&path)
        {
            return Some(t);
        }
        let raw = magnetite_data::files::data(&format!("structure/{key}.nbt"))?;
        Self::from_bytes(&raw)
    }

    fn from_bytes(raw: &[u8]) -> Option<Template> {
        let bytes = gunzip(raw)?;
        let (_, root) = magnetite_nbt::read_named(&mut bytes.as_slice()).ok()?;
        Some(Self::from_nbt(&root))
    }

    /// Sets the generated folder of the world, whose saved templates come before data packs.
    pub fn set_world_dir(dir: Option<PathBuf>) {
        *WORLD_DIR.write().unwrap_or_else(|e| e.into_inner()) = dir;
        cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|_, t| t.is_some());
        EPOCH.fetch_add(1, Ordering::AcqRel);
    }

    /// Puts a template into the shared cache, like vanilla getOrCreate followed by a fill.
    pub fn store(name: &str, t: Arc<Template>) {
        cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key_of(name).to_owned(), Some(t));
        EPOCH.fetch_add(1, Ordering::AcqRel);
    }

    /// Drops every cached template, like the template manager when data packs reload.
    pub fn clear_cache() {
        cache().lock().unwrap_or_else(|e| e.into_inner()).clear();
        EPOCH.fetch_add(1, Ordering::AcqRel);
    }

    /// Names of the templates the cache holds, loaded or stored, without missing ones.
    pub fn cached_names() -> Vec<String> {
        cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, t)| t.is_some())
            .map(|(k, _)| k.clone())
            .collect()
    }

    /// Drops a cached template so the next load reads its files again.
    pub fn forget(name: &str) {
        cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(key_of(name));
        EPOCH.fetch_add(1, Ordering::AcqRel);
    }

    /// Writes a cached template into a generated folder, false when there is none or it fails.
    pub fn save_in(dir: &Path, name: &str) -> bool {
        let cached = cache()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(key_of(name))
            .cloned()
            .flatten();
        let (Some(t), Some(path)) = (cached, Self::file_path(dir, name)) else {
            return false;
        };
        t.write_file(&path).is_ok()
    }

    /// File of a template below a folder as namespace, structure and path, none for bad names.
    pub fn file_path(dir: &Path, name: &str) -> Option<PathBuf> {
        let (ns, path) = parse_id(name)?;
        if !portable_segment(ns) {
            return None;
        }
        let file = format!("structure/{path}.nbt");
        let mut out = dir.join(ns);
        for seg in file.split('/') {
            if !portable_segment(seg) {
                return None;
            }
            out.push(seg);
        }
        Some(out)
    }

    /// Reads a gzip or plain nbt template file.
    pub fn read_file(path: &Path) -> Option<Template> {
        Self::from_bytes(&std::fs::read(path).ok()?)
    }

    /// Writes the template as a gzip nbt file, making the folders it needs.
    pub fn write_file(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut raw = Vec::new();
        magnetite_nbt::write_named(&mut raw, "", &self.to_nbt());
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gz.write_all(&raw)?;
        std::fs::write(path, gz.finish()?)
    }

    /// Template from blocks read out of a world, sorted like vanilla fillFromWorld.
    pub fn from_blocks(
        size: Pos,
        blocks: Vec<BlockInfo>,
        entities: Vec<TemplateEntity>,
        author: String,
    ) -> Template {
        Self::build(size, vec![sort_blocks(blocks)], entities, author)
    }

    fn build(
        size: Pos,
        palettes: Vec<Vec<BlockInfo>>,
        entities: Vec<TemplateEntity>,
        author: String,
    ) -> Template {
        let jigsaw_block = states::block_name(states::state("minecraft:jigsaw"));
        let jigsaws = palettes
            .iter()
            .map(|p| {
                p.iter()
                    .filter(|b| states::block_name(b.state) == jigsaw_block)
                    .filter_map(parse_jigsaw)
                    .collect()
            })
            .collect();
        Template {
            size,
            palettes,
            entities,
            author,
            values: None,
            jigsaws,
        }
    }

    /// Template from the root compound of a structure file.
    pub fn from_nbt(root: &Compound) -> Template {
        let size = int_list(root.get("size"));
        let blocks = match root.get("blocks") {
            Some(Tag::List(l)) => l.as_slice(),
            _ => &[],
        };
        let mut palette_lists: Vec<&Vec<Tag>> = Vec::new();
        if let Some(Tag::List(ps)) = root.get("palettes") {
            for p in ps {
                if let Tag::List(l) = p {
                    palette_lists.push(l);
                }
            }
        } else if let Some(Tag::List(l)) = root.get("palette") {
            palette_lists.push(l);
        }
        let mut palettes = Vec::new();
        for pl in palette_lists {
            let states: Vec<u32> = pl
                .iter()
                .map(|t| t.as_compound().map_or(0, parse_state))
                .collect();
            let mut list = Vec::new();
            for b in blocks {
                let Some(c) = b.as_compound() else { continue };
                let st = c.get("state").and_then(Tag::as_i64).unwrap_or(0) as usize;
                list.push(BlockInfo {
                    pos: int_list(c.get("pos")),
                    state: states.get(st).copied().unwrap_or(0),
                    nbt: c
                        .get("nbt")
                        .and_then(Tag::as_compound)
                        .map(|n| Arc::new(n.clone())),
                });
            }
            palettes.push(sort_blocks(list));
        }
        let mut entities = Vec::new();
        if let Some(Tag::List(l)) = root.get("entities") {
            for e in l {
                let Some(c) = e.as_compound() else { continue };
                let Some(nbt) = c.get("nbt").and_then(Tag::as_compound) else {
                    continue;
                };
                let pos = match c.get("pos") {
                    Some(Tag::List(p)) if p.len() >= 3 => {
                        let g = |i: usize| match &p[i] {
                            Tag::Double(d) => *d,
                            Tag::Float(f) => f64::from(*f),
                            t => t.as_i64().unwrap_or(0) as f64,
                        };
                        (g(0), g(1), g(2))
                    }
                    _ => continue,
                };
                entities.push(TemplateEntity {
                    pos,
                    block_pos: int_list(c.get("blockPos")),
                    nbt: nbt.clone(),
                });
            }
        }
        let mut t = Self::build(size, palettes, entities, "?".to_owned());
        t.values = root
            .get("BukkitValues")
            .and_then(Tag::as_compound)
            .filter(|c| !c.is_empty())
            .cloned();
        t
    }

    /// Saved form in the vanilla structure file format with the data version.
    pub fn to_nbt(&self) -> Compound {
        let mut root = Compound::new();
        match self.palettes.first() {
            None => {
                root.insert("blocks".into(), Tag::List(Vec::new()));
                root.insert("palette".into(), Tag::List(Vec::new()));
            }
            Some(main) => {
                // Ids follow the first palette, the others map the same ids to their states.
                let mut ids: HashMap<u32, i32> = HashMap::new();
                let mut by_id: Vec<Vec<Option<u32>>> = vec![Vec::new(); self.palettes.len()];
                let mut blocks = Vec::with_capacity(main.len());
                for (i, b) in main.iter().enumerate() {
                    let next = ids.len() as i32;
                    let id = *ids.entry(b.state).or_insert(next);
                    if id == next {
                        by_id[0].push(Some(b.state));
                    }
                    let mut tag = Compound::new();
                    tag.insert("pos".into(), ints([b.pos.0, b.pos.1, b.pos.2]));
                    tag.insert("state".into(), Tag::Int(id));
                    if let Some(n) = &b.nbt {
                        tag.insert("nbt".into(), Tag::Compound((**n).clone()));
                    }
                    blocks.push(Tag::Compound(tag));
                    for (p, palette) in self.palettes.iter().enumerate().skip(1) {
                        let list = &mut by_id[p];
                        if list.len() <= id as usize {
                            list.resize(id as usize + 1, None);
                        }
                        list[id as usize] = palette.get(i).map(|x| x.state);
                    }
                }
                root.insert("blocks".into(), Tag::List(blocks));
                let write = |l: &Vec<Option<u32>>| {
                    Tag::List(l.iter().flatten().map(|&s| write_state(s)).collect())
                };
                if by_id.len() == 1 {
                    root.insert("palette".into(), write(&by_id[0]));
                } else {
                    root.insert(
                        "palettes".into(),
                        Tag::List(by_id.iter().map(write).collect()),
                    );
                }
            }
        }
        let entities = self
            .entities
            .iter()
            .map(|e| {
                let mut tag = Compound::new();
                tag.insert(
                    "pos".into(),
                    Tag::List(vec![
                        Tag::Double(e.pos.0),
                        Tag::Double(e.pos.1),
                        Tag::Double(e.pos.2),
                    ]),
                );
                tag.insert(
                    "blockPos".into(),
                    ints([e.block_pos.0, e.block_pos.1, e.block_pos.2]),
                );
                tag.insert("nbt".into(), Tag::Compound(e.nbt.clone()));
                Tag::Compound(tag)
            })
            .collect();
        root.insert("entities".into(), Tag::List(entities));
        root.insert("size".into(), ints([self.size.0, self.size.1, self.size.2]));
        if let Some(v) = self.values.as_ref().filter(|v| !v.is_empty()) {
            root.insert("BukkitValues".into(), Tag::Compound(v.clone()));
        }
        root.insert(
            "DataVersion".into(),
            Tag::Int(magnetite_data::version::DATA_VERSION),
        );
        root
    }

    /// Size after rotation.
    pub fn size_rot(&self, r: Rotation) -> Pos {
        match r {
            Rotation::Cw90 | Rotation::Ccw90 => (self.size.2, self.size.1, self.size.0),
            _ => self.size,
        }
    }

    /// Bounding box for a placement.
    pub fn bounding_box(&self, pos: Pos, rot: Rotation, pivot: Pos, mirror: Mirror) -> BoundingBox {
        let d = (self.size.0 - 1, self.size.1 - 1, self.size.2 - 1);
        let c1 = transform((0, 0, 0), mirror, rot, pivot);
        let c2 = transform(d, mirror, rot, pivot);
        BoundingBox::from_corners(c1, c2).moved(pos.0, pos.1, pos.2)
    }

    /// Data markers of the template as world positions with their metadata, in palette order.
    pub fn data_markers(
        &self,
        pos: Pos,
        rot: Rotation,
        pivot: Pos,
        mirror: Mirror,
    ) -> Vec<(Pos, String)> {
        let Some(list) = self.palettes.get(self.palette_index(pos)) else {
            return Vec::new();
        };
        let sb = states::block_name(states::state("minecraft:structure_block"));
        let mut out = Vec::new();
        for b in list {
            if states::block_name(b.state) != sb {
                continue;
            }
            let Some(nbt) = &b.nbt else { continue };
            if nbt.get("mode").and_then(Tag::as_str) != Some("DATA") {
                continue;
            }
            let p = transform(b.pos, mirror, rot, pivot);
            let meta = nbt
                .get("metadata")
                .and_then(Tag::as_str)
                .unwrap_or("")
                .to_owned();
            out.push(((p.0 + pos.0, p.1 + pos.1, p.2 + pos.2), meta));
        }
        out
    }

    /// Index of the palette used at a position.
    pub fn palette_index(&self, pos: Pos) -> usize {
        let n = self.palettes.len();
        if n <= 1 {
            return 0;
        }
        LegacyRandomSource::new(mth_get_seed(pos.0, pos.1, pos.2)).next_int_bound(n as i32) as usize
    }

    /// Jigsaw blocks placed at a position with a rotation, in template order.
    pub fn jigsaws(&self, pos: Pos, rot: Rotation) -> Vec<JigsawInfo> {
        if self.palettes.is_empty() {
            return Vec::new();
        }
        let list = &self.jigsaws[self.palette_index(pos)];
        list.iter()
            .map(|j| {
                let p = transform(j.pos, Mirror::None, rot, (0, 0, 0));
                let state = states::rotate(j.state, rot);
                JigsawInfo {
                    pos: (p.0 + pos.0, p.1 + pos.1, p.2 + pos.2),
                    state,
                    front: j.front.rotate(rot),
                    top: j.top.rotate(rot),
                    ..j.clone()
                }
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "template_tests.rs"]
mod tests;
