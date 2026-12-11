// Structure blocks, saving, loading and scanning templates like vanilla StructureBlockEntity.

use super::{
    be_data, block_at, can_use_game_master_blocks, chunk_of, live, put_be_data, resend, set_state,
    tell, tr,
};
use crate::game::Game;
use magnetite_block::Pos;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::SetStructureBlock;
use magnetite_text::Component;
use magnetite_world::ChunkPos;
use magnetite_worldgen::structure::template::{BlockInfo, Template, TemplateEntity, parse_id};
use magnetite_worldgen::structure::{Mirror, Rotation};
use std::sync::Arc;

/// Most a structure block offset reaches on each axis.
pub(crate) const MAX_OFFSET: i32 = 48;
/// Largest structure a block saves on each axis.
pub(crate) const MAX_SIZE: i32 = 48;
// Horizontal reach of the corner search, like SCAN_CORNER_BLOCKS_RANGE.
const SCAN_RANGE: i32 = 80;

const KIND: &str = "minecraft:structure_block";

/// Mode of a structure block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Saves an area.
    Save,
    /// Loads a template.
    Load,
    /// Marks a corner for size detection.
    Corner,
    /// Holds data marker metadata.
    Data,
}

impl Mode {
    const ALL: [Mode; 4] = [Mode::Save, Mode::Load, Mode::Corner, Mode::Data];

    /// Vanilla enum name, saved in the block entity.
    pub fn name(self) -> &'static str {
        magnetite_block::blocks::STRUCTURE_MODES[self as usize]
    }

    fn from_name(s: &str) -> Option<Mode> {
        Self::ALL.into_iter().find(|m| m.name() == s)
    }

    fn from_id(id: i32) -> Option<Mode> {
        Self::ALL.get(usize::try_from(id).ok()?).copied()
    }
}

/// What a structure block packet asks for, like StructureBlockEntity UpdateType.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Update {
    Data,
    Save,
    Load,
    Scan,
}

/// Vanilla enum name of a rotation.
pub(crate) fn rotation_name(r: Rotation) -> &'static str {
    match r {
        Rotation::None => "NONE",
        Rotation::Cw90 => "CLOCKWISE_90",
        Rotation::Cw180 => "CLOCKWISE_180",
        Rotation::Ccw90 => "COUNTERCLOCKWISE_90",
    }
}

fn mirror_name(m: Mirror) -> &'static str {
    match m {
        Mirror::None => "NONE",
        Mirror::LeftRight => "LEFT_RIGHT",
        Mirror::FrontBack => "FRONT_BACK",
    }
}

/// Rotation from its protocol id, wrapping like Rotation STREAM_CODEC.
pub(crate) fn rotation_of_id(id: i32) -> Rotation {
    Rotation::ALL[id.rem_euclid(4) as usize]
}

/// Name a structure block keeps, like setStructureName, none for empty or invalid names.
pub(crate) fn parse_name(s: &str) -> Option<String> {
    if s.is_empty() {
        return None;
    }
    let (ns, path) = parse_id(s)?;
    Some(format!("{ns}:{path}"))
}

// Number of any width like getIntOr, the default when missing.
fn num(c: &Compound, k: &str) -> Option<f64> {
    match c.get(k)? {
        Tag::Float(f) => Some(f64::from(*f)),
        Tag::Double(d) => Some(*d),
        t => t.as_i64().map(|v| v as f64),
    }
}

/// Settings of a structure block entity.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Settings {
    pub name: Option<String>,
    pub author: String,
    pub metadata: String,
    pub pos: [i32; 3],
    pub size: [i32; 3],
    pub rotation: Rotation,
    pub mirror: Mirror,
    pub mode: Mode,
    pub ignore_entities: bool,
    pub strict: bool,
    pub powered: bool,
    pub show_air: bool,
    pub show_bounding_box: bool,
    pub integrity: f32,
    pub seed: i64,
}

impl Settings {
    /// Reads saved data like loadAdditional, clamping offsets and sizes.
    pub fn read(c: &Compound) -> Settings {
        let int = |k: &str, d: i32| num(c, k).map_or(d, |v| v as i32);
        let flag = |k: &str, d: bool| num(c, k).map_or(d, |v| v != 0.0);
        let text = |k: &str| c.get(k).and_then(Tag::as_str).unwrap_or("").to_owned();
        let off = |k: &str, d: i32| int(k, d).clamp(-MAX_OFFSET, MAX_OFFSET);
        let size = |k: &str| int(k, 0).clamp(0, MAX_SIZE);
        let rotation = match c.get("rotation").and_then(Tag::as_str) {
            Some("CLOCKWISE_90") => Rotation::Cw90,
            Some("CLOCKWISE_180") => Rotation::Cw180,
            Some("COUNTERCLOCKWISE_90") => Rotation::Ccw90,
            _ => Rotation::None,
        };
        let mirror = match c.get("mirror").and_then(Tag::as_str) {
            Some("LEFT_RIGHT") => Mirror::LeftRight,
            Some("FRONT_BACK") => Mirror::FrontBack,
            _ => Mirror::None,
        };
        Settings {
            name: parse_name(&text("name")),
            author: text("author"),
            metadata: text("metadata"),
            pos: [off("posX", 0), off("posY", 1), off("posZ", 0)],
            size: [size("sizeX"), size("sizeY"), size("sizeZ")],
            rotation,
            mirror,
            mode: c
                .get("mode")
                .and_then(Tag::as_str)
                .and_then(Mode::from_name)
                .unwrap_or(Mode::Data),
            ignore_entities: flag("ignoreEntities", true),
            strict: flag("strict", false),
            powered: flag("powered", false),
            show_air: flag("showair", false),
            show_bounding_box: flag("showboundingbox", true),
            integrity: num(c, "integrity").map_or(1.0, |v| v as f32),
            seed: match c.get("seed") {
                Some(Tag::Long(v)) => *v,
                Some(t) => t.as_i64().unwrap_or(0),
                None => 0,
            },
        }
    }

    /// Writes every field like saveAdditional, other keys of the data stay.
    pub fn write(&self, c: &mut Compound) {
        let s = |v: &str| Tag::String(v.to_owned());
        c.insert("name".into(), s(self.name.as_deref().unwrap_or("")));
        c.insert("author".into(), s(&self.author));
        c.insert("metadata".into(), s(&self.metadata));
        for (k, v) in [
            ("posX", self.pos[0]),
            ("posY", self.pos[1]),
            ("posZ", self.pos[2]),
            ("sizeX", self.size[0]),
            ("sizeY", self.size[1]),
            ("sizeZ", self.size[2]),
        ] {
            c.insert(k.into(), Tag::Int(v));
        }
        c.insert("rotation".into(), s(rotation_name(self.rotation)));
        c.insert("mirror".into(), s(mirror_name(self.mirror)));
        c.insert("mode".into(), s(self.mode.name()));
        for (k, v) in [
            ("ignoreEntities", self.ignore_entities),
            ("strict", self.strict),
            ("powered", self.powered),
            ("showair", self.show_air),
            ("showboundingbox", self.show_bounding_box),
        ] {
            c.insert(k.into(), Tag::Byte(v as i8));
        }
        c.insert("integrity".into(), Tag::Float(self.integrity));
        c.insert("seed".into(), Tag::Long(self.seed));
    }

    // Corner of the area, the block position plus the offset.
    fn origin(&self, at: Pos) -> Pos {
        [
            at[0] + self.pos[0],
            at[1] + self.pos[1],
            at[2] + self.pos[2],
        ]
    }
}

fn read_at(game: &Game, pos: Pos) -> Option<Settings> {
    be_data(game, pos, KIND).map(|d| Settings::read(&d))
}

// Writes the settings back into the block entity data, quietly unless asked to send.
fn store(game: &mut Game, pos: Pos, s: &Settings, send: bool) {
    let Some(mut data) = be_data(game, pos, KIND) else {
        return;
    };
    s.write(&mut data);
    put_be_data(game, pos, KIND, data, send);
}

/// Like setMode, the block state follows the mode with flag two.
fn set_mode(game: &mut Game, pos: Pos, s: &mut Settings, mode: Mode) {
    s.mode = mode;
    store(game, pos, s, false);
    set_state(game, pos, KIND, "mode", &mode.name().to_ascii_lowercase());
}

/// Applies a structure block packet like handleSetStructureBlock.
pub(super) fn packet(game: &mut Game, player: i32, body: &[u8]) {
    let Ok(p) = SetStructureBlock::decode(&mut &body[..]) else {
        return;
    };
    // Vanilla readEnum fails on ids out of range, which drops the packet.
    let update = match p.update_type {
        0 => Update::Data,
        1 => Update::Save,
        2 => Update::Load,
        3 => Update::Scan,
        _ => return,
    };
    let (Some(mode), Some(mirror)) = (
        Mode::from_id(p.mode),
        [Mirror::None, Mirror::LeftRight, Mirror::FrontBack]
            .get(usize::try_from(p.mirror).unwrap_or(usize::MAX))
            .copied(),
    ) else {
        return;
    };
    if !can_use_game_master_blocks(game, player) {
        return;
    }
    let pos = [p.pos.x, p.pos.y, p.pos.z];
    let Some(mut s) = read_at(game, pos) else {
        return;
    };
    let off = |v: i8| i32::from(v).clamp(-MAX_OFFSET, MAX_OFFSET);
    let size = |v: i8| i32::from(v).clamp(0, MAX_SIZE);
    s.name = parse_name(&p.name);
    s.pos = [off(p.offset.x), off(p.offset.y), off(p.offset.z)];
    s.size = [size(p.size.x), size(p.size.y), size(p.size.z)];
    s.mirror = mirror;
    s.rotation = rotation_of_id(p.rotation);
    s.metadata = p.data.clone();
    s.ignore_entities = p.flags & 1 != 0;
    s.strict = p.flags & 8 != 0;
    s.show_air = p.flags & 2 != 0;
    s.show_bounding_box = p.flags & 4 != 0;
    // Like Mth clamp, a NaN goes through.
    s.integrity = p.integrity.clamp(0.0, 1.0);
    s.seed = p.seed;
    set_mode(game, pos, &mut s, mode);
    match s.name.clone() {
        Some(name) => {
            let arg = || vec![Component::text(name.clone())];
            let key = match update {
                Update::Data => None,
                Update::Save => Some(if s.mode == Mode::Save && save(game, pos, &s, true) {
                    "structure_block.save_success"
                } else {
                    "structure_block.save_failure"
                }),
                Update::Load => Some(if !loadable(&s) {
                    "structure_block.load_not_found"
                } else if place_if_same_size(game, pos, &mut s) {
                    "structure_block.load_success"
                } else {
                    "structure_block.load_prepare"
                }),
                Update::Scan => {
                    if detect_size(game, pos, &mut s) {
                        Some("structure_block.size_success")
                    } else {
                        tell(game, player, tr("structure_block.size_failure", Vec::new()));
                        None
                    }
                }
            };
            if let Some(k) = key {
                tell(game, player, tr(k, arg()));
            }
        }
        None => tell(
            game,
            player,
            tr(
                "structure_block.invalid_structure_name",
                vec![Component::text(p.name.clone())],
            ),
        ),
    }
    resend(game, pos);
}

/// The author of a placed structure block is the player who placed it, like createdBy.
pub(super) fn author(game: &mut Game, pos: Pos, player: i32) {
    let Some(name) = game.views.get(&player).map(|v| v.link.profile.name.clone()) else {
        return;
    };
    let Some(mut s) = read_at(game, pos) else {
        return;
    };
    s.author = name;
    store(game, pos, &s, true);
}

/// A rising redstone edge runs the mode of the block, like StructureBlock trigger.
pub(super) fn trigger(game: &mut Game, pos: Pos) {
    let Some(mut s) = read_at(game, pos) else {
        return;
    };
    match s.mode {
        Mode::Save => {
            save(game, pos, &s, false);
        }
        Mode::Load => {
            if let Some(t) = s.name.as_deref().and_then(Template::load) {
                place(game, pos, &mut s, &t, false);
            }
        }
        Mode::Corner => {
            if let Some(n) = &s.name {
                Template::forget(n);
            }
        }
        Mode::Data => {}
    }
}

/// Saves the area of a block like saveStructure, into memory and on disk when asked.
fn save(game: &mut Game, pos: Pos, s: &Settings, disk: bool) -> bool {
    let Some(name) = &s.name else {
        return false;
    };
    save_area(
        game,
        name,
        s.origin(pos),
        s.size,
        !s.ignore_entities,
        &s.author,
        disk,
        &[],
    )
}

/// Fills the named template from an area like saveStructure, leaving out voids and listed blocks.
#[allow(clippy::too_many_arguments)]
pub(crate) fn save_area(
    game: &mut Game,
    name: &str,
    origin: Pos,
    size: [i32; 3],
    entities: bool,
    author: &str,
    disk: bool,
    ignore: &[&str],
) -> bool {
    // Like fillFromWorld, an area without volume leaves the template as it was.
    let mut t = if size.iter().all(|&v| v >= 1) {
        capture(game, origin, size, entities, ignore)
    } else {
        match Template::load(name) {
            Some(old) => (*old).clone(),
            None => Template::from_blocks((0, 0, 0), Vec::new(), Vec::new(), String::new()),
        }
    };
    author.clone_into(&mut t.author);
    Template::store(name, Arc::new(t));
    !disk || Template::save_in(&game.store.root.join("generated"), name)
}

/// Reads blocks and entities of an area into a template, like fillFromWorld.
pub(crate) fn capture(
    game: &mut Game,
    origin: Pos,
    size: [i32; 3],
    entities: bool,
    ignore: &[&str],
) -> Template {
    let far = [
        origin[0] + size[0] - 1,
        origin[1] + size[1] - 1,
        origin[2] + size[2] - 1,
    ];
    let min = [0, 1, 2].map(|i| origin[i].min(far[i]));
    let max = [0, 1, 2].map(|i| origin[i].max(far[i]));
    // Vanilla reads through getChunk, which loads what is missing.
    for cx in (min[0] >> 4)..=(max[0] >> 4) {
        for cz in (min[2] >> 4)..=(max[2] >> 4) {
            game.ensure_chunk(ChunkPos::new(cx, cz));
        }
    }
    let mut blocks = Vec::new();
    for x in min[0]..=max[0] {
        for y in min[1]..=max[1] {
            for z in min[2]..=max[2] {
                let p = [x, y, z];
                let state = block_at(game, p);
                let name = magnetite_block::state::name(state);
                if name == "minecraft:structure_void" || ignore.contains(&name) {
                    continue;
                }
                let nbt = game.chunks.get(&chunk_of(p)).and_then(|cell| {
                    // Safe because this runs in the commit phase while no stage holds chunks.
                    let be = unsafe { cell.get() }.block_entity(x & 15, y, z & 15)?;
                    let mut data = be.data.clone();
                    data.insert("id".into(), Tag::String(be.kind.clone()));
                    Some(Arc::new(data))
                });
                blocks.push(BlockInfo {
                    pos: (x - min[0], y - min[1], z - min[2]),
                    state,
                    nbt,
                });
            }
        }
    }
    let list = if entities {
        entity_list(game, min, max)
    } else {
        Vec::new()
    };
    Template::from_blocks((size[0], size[1], size[2]), blocks, list, String::new())
}

// Entities in the area but players, like fillEntityList. Riders are saved inside their vehicle.
fn entity_list(game: &mut Game, min: Pos, max: Pos) -> Vec<TemplateEntity> {
    let lo = min.map(f64::from);
    let hi = max.map(|v| f64::from(v + 1));
    let found = game.with_level(|level| magnetite_block::Level::entities_in_box(level, lo, hi));
    let mut out = Vec::new();
    for r in found {
        let Some(e) = game.ent(r.id) else {
            continue;
        };
        if e.is_player() {
            continue;
        }
        let rel = (e.pos.x - lo[0], e.pos.y - lo[1], e.pos.z - lo[2]);
        let mut block_pos = (
            rel.0.floor() as i32,
            rel.1.floor() as i32,
            rel.2.floor() as i32,
        );
        let nbt = if e.vehicle.is_some() {
            Compound::new()
        } else {
            game.entity_tree_nbt(r.id).unwrap_or_default()
        };
        // A painting keeps the block it hangs on, like Painting getPos.
        if e.kind.name == "minecraft:painting"
            && let Some(Tag::IntArray(b)) = nbt.get("block_pos")
            && b.len() == 3
        {
            block_pos = (b[0] - min[0], b[1] - min[1], b[2] - min[2]);
        }
        out.push(TemplateEntity {
            pos: rel,
            block_pos,
            nbt,
        });
    }
    out
}

fn loadable(s: &Settings) -> bool {
    s.mode == Mode::Load && s.name.as_deref().and_then(Template::load).is_some()
}

/// Places the template when its size matches, else takes its size, like placeStructureIfSameSize.
fn place_if_same_size(game: &mut Game, pos: Pos, s: &mut Settings) -> bool {
    let Some(t) = s.name.as_deref().and_then(Template::load) else {
        return false;
    };
    if [t.size.0, t.size.1, t.size.2] == s.size {
        place(game, pos, s, &t, true);
        true
    } else {
        load_info(s, &t);
        store(game, pos, s, true);
        false
    }
}

fn load_info(s: &mut Settings, t: &Template) {
    s.author = t.author.clone();
    s.size = [t.size.0, t.size.1, t.size.2];
}

/// Places a template at the area of the block, like placeStructure.
fn place(game: &mut Game, pos: Pos, s: &mut Settings, t: &Template, send: bool) {
    load_info(s, t);
    store(game, pos, s, send);
    let placement = live::Placement {
        mirror: s.mirror,
        rotation: s.rotation,
        ignore_entities: s.ignore_entities,
        known_shape: s.strict,
        integrity: if s.integrity < 1.0 {
            Some(s.integrity.clamp(0.0, 1.0))
        } else {
            None
        },
        seed: s.seed,
        flags: magnetite_block::flags::CLIENTS | if s.strict { 816 } else { 0 },
    };
    live::place(game, t, s.origin(pos), &placement);
}

/// Area spanned by corner blocks of the same name, like detectSize.
fn detect_size(game: &mut Game, pos: Pos, s: &mut Settings) -> bool {
    if s.mode != Mode::Save {
        return false;
    }
    let Some((lo, hi)) = enclosing_box(game, pos, s.name.as_deref()) else {
        return false;
    };
    let d = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    if d.iter().any(|&v| v <= 1) {
        return false;
    }
    s.pos = [lo[0] - pos[0] + 1, lo[1] - pos[1] + 1, lo[2] - pos[2] + 1];
    s.size = [d[0] - 1, d[1] - 1, d[2] - 1];
    store(game, pos, s, true);
    true
}

/// Box around the corner blocks of a name near a block, like getEnclosingBoundingBox.
pub(crate) fn enclosing_box(game: &Game, at: Pos, name: Option<&str>) -> Option<(Pos, Pos)> {
    let (x0, x1) = (at[0] - SCAN_RANGE, at[0] + SCAN_RANGE);
    let (z0, z1) = (at[2] - SCAN_RANGE, at[2] + SCAN_RANGE);
    let mut found: Option<(Pos, Pos)> = None;
    let mut count = 0;
    for cx in (x0 >> 4)..=(x1 >> 4) {
        for cz in (z0 >> 4)..=(z1 >> 4) {
            let Some(cell) = game.chunks.get(&ChunkPos::new(cx, cz)) else {
                continue;
            };
            // Safe because this runs in the commit phase while no stage holds chunks.
            let chunk = unsafe { cell.get() };
            for (&key, be) in &chunk.block_entities {
                if be.kind != KIND {
                    continue;
                }
                let p = chunk.key_pos(key);
                if p[0] < x0 || p[0] > x1 || p[2] < z0 || p[2] > z1 {
                    continue;
                }
                let state = chunk.block((p[0] & 15) as usize, p[1], (p[2] & 15) as usize);
                if magnetite_block::state::name(state) != KIND {
                    continue;
                }
                let other = Settings::read(&be.data);
                if other.mode != Mode::Corner || other.name.as_deref() != name {
                    continue;
                }
                count += 1;
                found = Some(match found {
                    None => (p, p),
                    Some((lo, hi)) => (
                        [0, 1, 2].map(|i| lo[i].min(p[i])),
                        [0, 1, 2].map(|i| hi[i].max(p[i])),
                    ),
                });
            }
        }
    }
    match (count, found) {
        (0, _) | (_, None) => None,
        (1, Some((lo, hi))) => Some((
            [0, 1, 2].map(|i| lo[i].min(at[i])),
            [0, 1, 2].map(|i| hi[i].max(at[i])),
        )),
        (_, Some(b)) => Some(b),
    }
}
