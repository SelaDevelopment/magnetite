// Filled maps, saved map data, color updates, decorations and update packets.

use crate::atlas::{Atlas, Known};
use crate::game::{Game, GameEntity};
use magnetite_block::Dir;
use magnetite_block::ticking::face_sturdy;
use magnetite_data::registries as reg;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::packets::play::{MapColorPatch, MapDecoration, MapItemData};
use magnetite_protocol::types::{ByteArray, ComponentValue, ItemStack};
use magnetite_text::Component;
use magnetite_world::BlockEntity;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const NETHER: &str = "minecraft:the_nether";
const TRACKED_LIMIT: i32 = 256;

/// Shared handle to the maps of one world.
pub(crate) type Maps = Arc<Mutex<MapStore>>;

/// A marker on a map.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Deco {
    pub kind: i32,
    pub x: i8,
    pub y: i8,
    pub rot: i8,
    pub name: Option<Component>,
}

#[derive(Debug, Clone, PartialEq)]
struct Banner {
    pos: [i32; 3],
    color: String,
    name: Option<Component>,
}

impl Banner {
    fn id(&self) -> String {
        format!("banner-{},{},{}", self.pos[0], self.pos[1], self.pos[2])
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Frame {
    pos: [i32; 3],
    rotation: i32,
    entity_id: i32,
}

fn frame_key(entity: i32) -> String {
    format!("frame-{entity}")
}

// What one player has done with a map.
struct Holder {
    dirty_data: bool,
    min: (i32, i32),
    max: (i32, i32),
    dirty_deco: bool,
    tick: i32,
    step: i32,
    // Plugins know this player and everything the server sent it is older than their drawing.
    shared: bool,
}

impl Holder {
    fn new() -> Self {
        Self {
            dirty_data: true,
            min: (0, 0),
            max: (127, 127),
            dirty_deco: true,
            tick: 0,
            step: 0,
            shared: false,
        }
    }

    // Grows the part the player still has to get.
    fn mark(&mut self, min: (i32, i32), max: (i32, i32)) {
        if self.dirty_data {
            self.min = (self.min.0.min(min.0), self.min.1.min(min.1));
            self.max = (self.max.0.max(max.0), self.max.1.max(max.1));
        } else {
            self.dirty_data = true;
            self.min = min;
            self.max = max;
        }
    }
}

/// Pixels a plugin changed in its copy of a map.
pub(crate) struct Drawn<'a> {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub colors: &'a [u8],
    /// The plugin left the sending to the server.
    pub unsent: bool,
}

/// Saved data of one map.
pub(crate) struct MapData {
    pub dimension: String,
    pub cx: i32,
    pub cz: i32,
    pub scale: u8,
    pub tracking: bool,
    pub unlimited: bool,
    pub locked: bool,
    pub colors: Vec<u8>,
    banners: Vec<Banner>,
    frames: Vec<Frame>,
    decos: Vec<(String, Deco)>,
    tracked: i32,
    holders: HashMap<i32, Holder>,
    dirty: bool,
    // The server drew on the map since plugins last looked.
    drawn: bool,
    // Players came, went or got a picture since plugins last looked.
    viewers_changed: bool,
    // A plugin drew pixels that no file has.
    loose: bool,
    // Tick of the last look at the map.
    used: u64,
}

/// What the map needs to know about a player.
pub(crate) struct Who {
    pub id: i32,
    pub name: String,
    pub x: f64,
    pub z: f64,
    pub yaw: f32,
    pub dim: u8,
    pub invisible: bool,
    pub maps: HashSet<i32>,
}

/// The online players.
pub(crate) struct Crowd {
    list: Vec<Who>,
    at: HashMap<i32, usize, magnetite_entity::IdBuild>,
}

impl Crowd {
    fn new(list: Vec<Who>) -> Self {
        let at = list.iter().enumerate().map(|(i, w)| (w.id, i)).collect();
        Self { list, at }
    }

    fn get(&self, id: i32) -> Option<&Who> {
        self.at.get(&id).map(|&i| &self.list[i])
    }
}

fn track_count(kind: i32) -> bool {
    let name = reg::MAP_DECORATION_TYPE.name(kind as u32).unwrap_or("");
    matches!(
        name,
        "minecraft:player"
            | "minecraft:frame"
            | "minecraft:red_marker"
            | "minecraft:blue_marker"
            | "minecraft:player_off_map"
            | "minecraft:player_off_limits"
    ) || name.starts_with("minecraft:banner_")
}

fn deco_id(name: &str) -> i32 {
    reg::MAP_DECORATION_TYPE.id(name).map_or(0, |i| i as i32)
}

fn clamp_coord(d: f32) -> i8 {
    if d <= -63.0 {
        -128
    } else if d >= 63.0 {
        127
    } else {
        (d * 2.0 + 0.5) as i8
    }
}

fn inside(xd: f32, yd: f32) -> bool {
    xd >= -63.0 && yd >= -63.0 && xd <= 63.0 && yd <= 63.0
}

impl MapData {
    /// Marks the map for saving after a plugin changed it.
    pub(crate) fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// The markers the map shows.
    pub(crate) fn decorations(&self) -> Vec<Deco> {
        self.decos.iter().map(|(_, d)| d.clone()).collect()
    }

    /// A new map around a point.
    pub fn fresh(x: f64, z: f64, scale: u8, tracking: bool, unlimited: bool, dim: &str) -> Self {
        let size = 128 * (1i32 << scale);
        let ax = ((x + 64.0) / f64::from(size)).floor() as i32;
        let az = ((z + 64.0) / f64::from(size)).floor() as i32;
        Self {
            dimension: dim.to_owned(),
            cx: ax * size + size / 2 - 64,
            cz: az * size + size / 2 - 64,
            scale,
            tracking,
            unlimited,
            locked: false,
            colors: vec![0; 16384],
            banners: Vec::new(),
            frames: Vec::new(),
            decos: Vec::new(),
            tracked: 0,
            holders: HashMap::new(),
            dirty: true,
            drawn: true,
            viewers_changed: true,
            loose: false,
            used: 0,
        }
    }

    // Water and land from biomes.
    fn render_biome_preview(&mut self, water: &dyn Fn(i32, i32) -> bool) {
        let scale = 1i32 << self.scale;
        let (ux, uz) = (self.cx / scale - 64, self.cz / scale - 64);
        let mut wet = vec![false; 16384];
        for row in 0..128 {
            for col in 0..128 {
                wet[row * 128 + col] = water((ux + col as i32) * scale, (uz + row as i32) * scale);
            }
        }
        for mx in 1..127usize {
            for mz in 1..127usize {
                let mut count = 0;
                for dx in -1i32..2 {
                    for dz in -1i32..2 {
                        if (dx != 0 || dz != 0)
                            && wet[(mz as i32 + dz) as usize * 128 + (mx as i32 + dx) as usize]
                        {
                            count += 1;
                        }
                    }
                }
                let mut brightness = 3u8;
                let mut color = 0u8;
                if wet[mz * 128 + mx] {
                    color = 15;
                    if count > 7 && mz % 2 == 0 {
                        let k = (mx as i32 + ((mz as f32).sin() * 7.0) as i32) / 8 % 5;
                        brightness = match k {
                            0 | 4 => LOW,
                            1 | 3 => NORMAL,
                            2 => HIGH,
                            _ => 3,
                        };
                    } else if count > 7 {
                        color = 0;
                    } else if count > 5 {
                        brightness = NORMAL;
                    } else if count > 1 {
                        brightness = LOW;
                    }
                } else if count > 0 {
                    color = 26;
                    brightness = if count > 3 { NORMAL } else { 3 };
                }
                if color != 0 {
                    self.set_color(mx as i32, mz as i32, pack(color, brightness));
                }
            }
        }
    }

    fn locked_copy(&self) -> Self {
        let mut m = Self::fresh(
            0.0,
            0.0,
            self.scale,
            self.tracking,
            self.unlimited,
            &self.dimension,
        );
        m.cx = self.cx;
        m.cz = self.cz;
        m.locked = true;
        m.banners = self.banners.clone();
        m.decos = self.decos.clone();
        m.tracked = self.tracked;
        m.colors = self.colors.clone();
        m
    }

    fn scaled_copy(&self) -> Self {
        Self::fresh(
            f64::from(self.cx),
            f64::from(self.cz),
            (self.scale + 1).min(4),
            self.tracking,
            self.unlimited,
            &self.dimension,
        )
    }

    fn holder(&mut self, id: i32) -> &mut Holder {
        self.holders.entry(id).or_insert_with(|| {
            self.viewers_changed = true;
            Holder::new()
        })
    }

    fn mark_colors(&mut self, x: i32, y: i32) {
        self.dirty = true;
        self.drawn = true;
        for h in self.holders.values_mut() {
            h.mark((x, y), (x, y));
        }
    }

    /// Takes the pixels a plugin drew. Players the plugin knew of got them from it.
    pub fn take_drawn(&mut self, d: &Drawn<'_>) -> bool {
        if d.width == 0 || d.colors.is_empty() || !d.colors.len().is_multiple_of(d.width) {
            return false;
        }
        let height = d.colors.len() / d.width;
        if d.x + d.width > 128 || d.y + height > 128 {
            return false;
        }
        for (i, row) in d.colors.chunks_exact(d.width).enumerate() {
            let at = (d.y + i) * 128 + d.x;
            self.colors[at..at + d.width].copy_from_slice(row);
        }
        self.loose = true;
        let min = (d.x as i32, d.y as i32);
        let max = ((d.x + d.width) as i32 - 1, (d.y + height) as i32 - 1);
        for h in self.holders.values_mut() {
            if d.unsent || !h.shared {
                h.mark(min, max);
            }
        }
        true
    }

    /// Draws colors at a place and returns the update with the players that need it now.
    pub fn draw(
        &mut self,
        map_id: i32,
        at: (usize, usize),
        width: usize,
        colors: &[u8],
    ) -> Option<(MapItemData, Vec<i32>)> {
        let mut min = (128, 128);
        let mut max = (0, 0);
        for (i, row) in colors.chunks_exact(width).enumerate() {
            let y = at.1 + i;
            let old = &mut self.colors[y * 128 + at.0..][..width];
            let Some(first) = old.iter().zip(row).position(|(a, b)| a != b) else {
                continue;
            };
            let last = old.iter().zip(row).rposition(|(a, b)| a != b)?;
            min = (min.0.min(at.0 + first), min.1.min(y));
            max = (max.0.max(at.0 + last), y);
            old.copy_from_slice(row);
        }
        if min.1 == 128 {
            return None;
        }
        self.dirty = true;
        self.drawn = true;
        let mut now = Vec::new();
        for (&id, h) in &mut self.holders {
            // A player who waits for the rest gets this with it.
            if h.dirty_data {
                h.mark((min.0 as i32, min.1 as i32), (max.0 as i32, max.1 as i32));
            } else {
                now.push(id);
            }
        }
        let patch = MapColorPatch {
            width: (max.0 + 1 - min.0) as u8,
            height: (max.1 + 1 - min.1) as u8,
            start_x: min.0 as u8,
            start_y: min.1 as u8,
            colors: ByteArray(
                (min.1..=max.1)
                    .flat_map(|y| &self.colors[y * 128 + min.0..=y * 128 + max.0])
                    .copied()
                    .collect(),
            ),
        };
        let update = MapItemData {
            map_id,
            scale: self.scale as i8,
            locked: self.locked,
            decorations: None,
            color_patch: Some(patch),
        };
        Some((update, now))
    }

    /// The players that get the map when that changed.
    pub fn take_viewers(&mut self) -> Option<Vec<i32>> {
        if !std::mem::take(&mut self.viewers_changed) {
            return None;
        }
        self.holders.values_mut().for_each(|h| h.shared = true);
        let mut ids: Vec<i32> = self.holders.keys().copied().collect();
        ids.sort_unstable();
        Some(ids)
    }

    /// The colors when the server drew on the map since the last call.
    pub fn take_server_drawn(&mut self) -> Option<&[u8]> {
        std::mem::take(&mut self.drawn).then_some(&self.colors)
    }

    /// Makes the next look of a plugin return the colors and the players.
    pub fn show_all(&mut self) {
        self.drawn = true;
        self.viewers_changed = true;
    }

    fn mark_decos(&mut self) {
        for h in self.holders.values_mut() {
            h.dirty_deco = true;
        }
    }

    /// Sets one pixel and marks it for every holder.
    pub fn set_color(&mut self, x: i32, y: i32, c: u8) {
        self.colors[(x + y * 128) as usize] = c;
        self.mark_colors(x, y);
    }

    fn update_color(&mut self, x: i32, y: i32, c: u8) -> bool {
        if self.colors[(x + y * 128) as usize] != c {
            self.set_color(x, y, c);
            true
        } else {
            false
        }
    }

    fn remove_deco(&mut self, key: &str) {
        self.drop_deco(key);
        self.mark_decos();
    }

    // Takes a marker off without telling the holders.
    fn drop_deco(&mut self, key: &str) {
        if let Some(i) = self.decos.iter().position(|(k, _)| k == key) {
            let (_, d) = self.decos.remove(i);
            if track_count(d.kind) {
                self.tracked -= 1;
            }
        }
    }

    fn rotation(&self, yaw: f64, time: u64) -> i8 {
        if self.dimension == NETHER {
            let s = (time / 10) as i32;
            return ((s
                .wrapping_mul(s)
                .wrapping_mul(34_187_121)
                .wrapping_add(s.wrapping_mul(121)))
                >> 15
                & 15) as i8;
        }
        let adj = if yaw < 0.0 { yaw - 8.0 } else { yaw + 8.0 };
        (adj * 16.0 / 360.0) as i8
    }

    // Adds or moves a marker.
    fn add_deco(&mut self, kind: i32, key: &str, at: [f64; 3], name: Option<Component>, time: u64) {
        let (x, z, yaw) = (at[0], at[1], at[2]);
        let scaling = (1 << self.scale) as f32;
        let xd = (x - f64::from(self.cx)) as f32 / scaling;
        let yd = (z - f64::from(self.cz)) as f32 / scaling;
        let (cxd, cyd) = (clamp_coord(xd), clamp_coord(yd));
        let player = reg::MAP_DECORATION_TYPE.name(kind as u32) == Some("minecraft:player");
        let placed = if player {
            if inside(xd, yd) {
                Some((kind, self.rotation(yaw, time)))
            } else if xd.abs() < 320.0 && yd.abs() < 320.0 {
                Some((
                    deco_id("minecraft:player_off_map"),
                    self.rotation(yaw, time),
                ))
            } else if self.unlimited {
                Some((
                    deco_id("minecraft:player_off_limits"),
                    self.rotation(yaw, time),
                ))
            } else {
                None
            }
        } else if !inside(xd, yd) && !self.unlimited {
            None
        } else {
            Some((kind, self.rotation(yaw, time)))
        };
        let Some((kind, rot)) = placed else {
            self.remove_deco(key);
            return;
        };
        let new = Deco {
            kind,
            x: cxd,
            y: cyd,
            rot,
            name,
        };
        match self.decos.iter().position(|(k, _)| k == key) {
            Some(i) => {
                if self.decos[i].1 == new {
                    return;
                }
                if track_count(self.decos[i].1.kind) {
                    self.tracked -= 1;
                }
                self.decos[i].1 = new;
            }
            None => self.decos.push((key.to_owned(), new)),
        }
        if track_count(kind) {
            self.tracked += 1;
        }
        self.mark_decos();
    }

    // One tick of a map a player carries.
    fn tick_carried_by(
        &mut self,
        who: &Who,
        crowd: &Crowd,
        map_id: i32,
        statics: &[(String, i32, f64, f64, f32)],
        time: u64,
    ) {
        self.holder(who.id);
        if !who.maps.contains(&map_id) {
            self.remove_deco(&who.name);
        }
        let holders: Vec<i32> = self.holders.keys().copied().collect();
        for hid in holders {
            let Some(o) = crowd.get(hid) else {
                self.drop_holder(hid);
                continue;
            };
            if o.maps.contains(&map_id) {
                if crate::dimension::name(o.dim) == self.dimension && self.tracking {
                    self.add_deco(
                        deco_id("minecraft:player"),
                        &o.name,
                        [o.x, o.z, f64::from(o.yaw)],
                        None,
                        time,
                    );
                }
            } else {
                self.drop_holder(hid);
                self.remove_deco(&o.name);
            }
            if o.id != who.id && o.invisible {
                self.remove_deco(&o.name);
            }
        }
        self.add_statics(statics, time);
    }

    // One update of a map in an item frame.
    fn tick_framed(&mut self, crowd: &Crowd, map_id: i32, frame: &FrameMap, time: u64) {
        let before = self.holders.len();
        self.holders.retain(|&id, _| crowd.get(id).is_some());
        self.viewers_changed |= self.holders.len() != before;
        let mut unmarked = false;
        for w in &crowd.list {
            self.holder(w.id);
            if !w.maps.contains(&map_id) || (w.invisible && crowd.list.len() > 1) {
                self.drop_deco(&w.name);
                unmarked = true;
            }
        }
        if unmarked {
            self.mark_decos();
        }
        if self.tracking {
            self.mark_frame(frame.entity, frame.block, dir_2d(frame.dir), time);
        }
        self.add_statics(&statics(&frame.item), time);
    }

    fn mark_frame(&mut self, entity: i32, pos: [i32; 3], dir: i32, time: u64) {
        if let Some(old) = self.frames.iter().find(|f| f.pos == pos).cloned()
            && old.entity_id != entity
        {
            self.remove_deco(&frame_key(old.entity_id));
        }
        let rotation = dir * 90;
        self.add_deco(
            deco_id("minecraft:frame"),
            &frame_key(entity),
            [f64::from(pos[0]), f64::from(pos[2]), f64::from(rotation)],
            None,
            time,
        );
        let f = Frame {
            pos,
            rotation,
            entity_id: entity,
        };
        match self.frames.iter().position(|x| x.pos == pos) {
            Some(i) if self.frames[i] == f => {}
            Some(i) => {
                self.frames[i] = f;
                self.dirty = true;
            }
            None => {
                self.frames.push(f);
                self.dirty = true;
            }
        }
    }

    /// Number of frames that show this map and of their markers.
    #[cfg(test)]
    pub(crate) fn framed(&self) -> (usize, usize) {
        let marks = self.decos.iter().filter(|(k, _)| k.starts_with("frame-"));
        (self.frames.len(), marks.count())
    }

    /// Forgets an item frame that no longer shows this map.
    pub(crate) fn unframe(&mut self, entity: i32, pos: [i32; 3]) {
        self.remove_deco(&frame_key(entity));
        self.frames.retain(|f| f.pos != pos);
        self.dirty = true;
    }

    // Markers the map item carries.
    fn add_statics(&mut self, statics: &[(String, i32, f64, f64, f32)], time: u64) {
        for (key, kind, x, z, rot) in statics {
            if !self.decos.iter().any(|(k, _)| k == key) {
                self.add_deco(*kind, key, [*x, *z, f64::from(*rot)], None, time);
            }
        }
    }

    fn drop_holder(&mut self, id: i32) {
        self.viewers_changed |= self.holders.remove(&id).is_some();
    }

    /// Update packet for one holder.
    fn next_packet(&mut self, map_id: i32, player: i32) -> Option<MapItemData> {
        let scale = self.scale as i8;
        let locked = self.locked;
        let decos: Vec<MapDecoration> = self
            .decos
            .iter()
            .map(|(_, d)| MapDecoration {
                kind: d.kind,
                x: d.x,
                y: d.y,
                rotation: d.rot,
                name: d.name.clone(),
            })
            .collect();
        let colors = &self.colors;
        let h = self.holders.get_mut(&player)?;
        let patch = if h.dirty_data {
            h.dirty_data = false;
            h.shared = false;
            self.viewers_changed = true;
            let (w, hh) = (h.max.0 + 1 - h.min.0, h.max.1 + 1 - h.min.1);
            let mut bytes = Vec::with_capacity((w * hh) as usize);
            for y in 0..hh {
                for x in 0..w {
                    bytes.push(colors[(h.min.0 + x + (h.min.1 + y) * 128) as usize] as i8);
                }
            }
            Some(MapColorPatch {
                width: w as u8,
                height: hh as u8,
                start_x: h.min.0 as u8,
                start_y: h.min.1 as u8,
                colors: ByteArray(bytes.into_iter().map(|b| b as u8).collect()),
            })
        } else {
            None
        };
        let send_decos = h.dirty_deco && {
            let go = h.tick % 5 == 0;
            h.tick += 1;
            go
        };
        if send_decos {
            h.dirty_deco = false;
        }
        if !send_decos && patch.is_none() {
            return None;
        }
        Some(MapItemData {
            map_id,
            scale,
            locked,
            decorations: send_decos.then_some(decos),
            color_patch: patch,
        })
    }

    fn to_nbt(&self) -> Compound {
        let mut c = Compound::new();
        c.insert("dimension".into(), Tag::String(self.dimension.clone()));
        c.insert("xCenter".into(), Tag::Int(self.cx));
        c.insert("zCenter".into(), Tag::Int(self.cz));
        c.insert("scale".into(), Tag::Byte(self.scale as i8));
        c.insert(
            "colors".into(),
            Tag::ByteArray(self.colors.iter().map(|&b| b as i8).collect()),
        );
        c.insert("trackingPosition".into(), Tag::from(self.tracking));
        c.insert("unlimitedTracking".into(), Tag::from(self.unlimited));
        c.insert("locked".into(), Tag::from(self.locked));
        let banners = self
            .banners
            .iter()
            .map(|b| {
                let mut t = Compound::new();
                t.insert("pos".into(), Tag::IntArray(b.pos.to_vec()));
                t.insert("color".into(), Tag::String(b.color.clone()));
                if let Some(n) = &b.name {
                    t.insert("name".into(), n.to_nbt());
                }
                Tag::Compound(t)
            })
            .collect();
        c.insert("banners".into(), Tag::List(banners));
        let frames = self
            .frames
            .iter()
            .map(|f| {
                let mut t = Compound::new();
                t.insert("pos".into(), Tag::IntArray(f.pos.to_vec()));
                t.insert("rotation".into(), Tag::Int(f.rotation));
                t.insert("entity_id".into(), Tag::Int(f.entity_id));
                Tag::Compound(t)
            })
            .collect();
        c.insert("frames".into(), Tag::List(frames));
        c
    }

    fn from_nbt(c: &Compound, time: u64) -> Option<Self> {
        let int = |k: &str| c.get(k).and_then(Tag::as_i64).map(|v| v as i32);
        let flag = |k: &str, d: bool| c.get(k).and_then(Tag::as_i64).map_or(d, |v| v != 0);
        let mut m = Self::fresh(0.0, 0.0, 0, true, false, "minecraft:overworld");
        m.dimension = match c.get("dimension") {
            Some(Tag::String(s)) => s.clone(),
            _ => m.dimension,
        };
        m.cx = int("xCenter")?;
        m.cz = int("zCenter")?;
        m.scale = int("scale").unwrap_or(0).clamp(0, 4) as u8;
        m.tracking = flag("trackingPosition", true);
        m.unlimited = flag("unlimitedTracking", false);
        m.locked = flag("locked", false);
        if let Some(Tag::ByteArray(b)) = c.get("colors")
            && b.len() == 16384
        {
            m.colors = b.iter().map(|&x| x as u8).collect();
        }
        if let Some(Tag::List(list)) = c.get("banners") {
            for t in list {
                let Tag::Compound(t) = t else { continue };
                let Some(Tag::IntArray(p)) = t.get("pos") else {
                    continue;
                };
                if p.len() != 3 {
                    continue;
                }
                let color = match t.get("color") {
                    Some(Tag::String(s)) => s.clone(),
                    _ => "white".into(),
                };
                let b = Banner {
                    pos: [p[0], p[1], p[2]],
                    color,
                    name: t.get("name").map(Component::from_nbt),
                };
                let kind = deco_id(&format!("minecraft:banner_{}", b.color));
                let id = b.id();
                let name = b.name.clone();
                m.banners.push(b);
                m.add_deco(
                    kind,
                    &id,
                    [f64::from(p[0]) + 0.5, f64::from(p[2]) + 0.5, 180.0],
                    name,
                    time,
                );
            }
        }
        if let Some(Tag::List(list)) = c.get("frames") {
            for t in list {
                let Tag::Compound(t) = t else { continue };
                let Some(Tag::IntArray(p)) = t.get("pos") else {
                    continue;
                };
                if p.len() != 3 {
                    continue;
                }
                let f = Frame {
                    pos: [p[0], p[1], p[2]],
                    rotation: t.get("rotation").and_then(Tag::as_i64).unwrap_or(0) as i32,
                    entity_id: t.get("entity_id").and_then(Tag::as_i64).unwrap_or(0) as i32,
                };
                m.add_deco(
                    deco_id("minecraft:frame"),
                    &frame_key(f.entity_id),
                    [f64::from(p[0]), f64::from(p[2]), f64::from(f.rotation)],
                    None,
                    time,
                );
                m.frames.push(f);
            }
        }
        m.dirty = false;
        Some(m)
    }
}

/// File with the structures that maps and searches already led to.
const KNOWN_FILE: &str = "data/magnetite_known_structures.dat";

/// How many ids without a map are remembered.
const MOST_MISSING: usize = 4096;

/// Ticks until a map whose file did not open is looked up again.
const RETRY_AFTER: u64 = 100;

/// How many maps stay in memory without anybody looking at them.
const MOST_RESTING: usize = 1024;

/// Ticks without a look until a map may leave the memory.
const RESTS_AFTER: u64 = 600;

/// Every map of a world.
pub(crate) struct MapStore {
    root: PathBuf,
    maps: HashMap<i32, MapData>,
    // Ids without a readable file and the tick of the next try.
    missing: HashMap<i32, u64>,
    // Ids whose map left the memory.
    rested: HashSet<i32>,
    last_id: i32,
    index_dirty: bool,
    time: u64,
    /// Maps that plugins do not know yet.
    unseen: Vec<i32>,
    /// Where the structures of each world come from.
    pub atlas: HashMap<u8, Atlas>,
    /// Structures that maps and searches already led to.
    pub known: Known,
    water: Option<WaterAt>,
}

/// True when the biome at a block column counts as water on map outlines.
pub(crate) type WaterAt = Arc<dyn Fn(i32, i32) -> bool + Send + Sync>;

/// Biome names that draw as water on explorer maps.
pub(crate) fn watery_biomes() -> HashSet<String> {
    fn add(tag: &str, out: &mut HashSet<String>) {
        let n = tag.strip_prefix("minecraft:").unwrap_or(tag);
        let Some(j) = magnetite_data::files::data_json(&format!("tags/worldgen/biome/{n}.json"))
        else {
            return;
        };
        for v in j["values"].as_array().into_iter().flatten() {
            match v.as_str() {
                Some(s) if s.starts_with('#') => add(&s[1..], out),
                Some(s) => {
                    out.insert(s.to_owned());
                }
                None => {}
            }
        }
    }
    let mut out = HashSet::new();
    add("water_on_map_outlines", &mut out);
    out
}

impl MapStore {
    /// Sets how biomes are sampled for the preview of explorer maps.
    pub fn set_water(&mut self, w: WaterAt) {
        self.water = Some(w);
    }

    pub fn new(root: PathBuf) -> Self {
        let last_id = crate::storage::read_file(&root.join("data/minecraft/maps/last_id.dat"))
            .and_then(|c| c.get("data").and_then(Tag::as_compound).cloned())
            .and_then(|d| d.get("map").and_then(Tag::as_i64))
            .map_or(-1, |v| v as i32);
        let known = crate::storage::read_file(&root.join(KNOWN_FILE))
            .and_then(|c| Some(Known::read(c.get("data")?.as_compound()?)))
            .unwrap_or_default();
        Self {
            root,
            maps: HashMap::new(),
            missing: HashMap::new(),
            rested: HashSet::new(),
            last_id,
            index_dirty: false,
            unseen: Vec::new(),
            time: 0,
            atlas: HashMap::new(),
            known,
            water: None,
        }
    }

    fn path(&self, id: i32) -> PathBuf {
        self.root.join(format!("data/minecraft/map_{id}.dat"))
    }

    /// Map data by id.
    pub fn get(&mut self, id: i32) -> Option<&mut MapData> {
        if !self.maps.contains_key(&id) {
            if self.missing.get(&id).is_some_and(|&end| self.time < end) {
                return None;
            }
            let read = self.read(id);
            let end = read.as_ref().map_or(self.time + RETRY_AFTER, |_| u64::MAX);
            let Some(m) = read.unwrap_or_default() else {
                if self.missing.len() >= MOST_MISSING {
                    self.missing.clear();
                }
                self.missing.insert(id, end);
                return None;
            };
            self.missing.remove(&id);
            self.maps.insert(id, m);
            if !self.rested.remove(&id) {
                self.unseen.push(id);
            }
        }
        let m = self.maps.get_mut(&id)?;
        m.used = self.time;
        Some(m)
    }

    /// Lets saved maps nobody looked at for a while leave the memory once there are many.
    pub fn rest(&mut self, wrote: impl Fn(&Path) -> bool) {
        let over = self.maps.len().saturating_sub(MOST_RESTING);
        if over == 0 {
            return;
        }
        let idle = |m: &MapData| !m.dirty && !m.loose && m.used + RESTS_AFTER <= self.time;
        let maps = self.maps.iter().filter(|(_, m)| idle(m));
        let mut old: Vec<(u64, i32)> = maps.map(|(&id, m)| (m.used, id)).collect();
        old.sort_unstable();
        for (_, id) in old.into_iter().take(over) {
            if wrote(&self.path(id)) {
                self.maps.remove(&id);
                self.missing.remove(&id);
                self.rested.insert(id);
            }
        }
    }

    // Reads a map from its file.
    fn read(&self, id: i32) -> std::io::Result<Option<MapData>> {
        let c = crate::storage::try_file(&self.path(id))?;
        let data = c.as_ref().and_then(|c| c.get("data")?.as_compound());
        Ok(data.and_then(|d| MapData::from_nbt(d, self.time)))
    }

    /// Adds a map and returns its id.
    pub fn add(&mut self, mut data: MapData) -> i32 {
        data.used = self.time;
        self.last_id += 1;
        self.index_dirty = true;
        self.maps.insert(self.last_id, data);
        self.unseen.push(self.last_id);
        self.last_id
    }

    /// Stores a map under an id. False when the id is out of range.
    pub fn put(&mut self, id: i32, mut data: MapData) -> bool {
        if !(0..i32::MAX).contains(&id) {
            return false;
        }
        data.used = self.time;
        self.raise(id);
        self.maps.insert(id, data);
        self.unseen.push(id);
        true
    }

    /// Makes new maps start after an id and returns the highest id.
    pub fn raise(&mut self, id: i32) -> i32 {
        if id > self.last_id && id < i32::MAX {
            self.last_id = id;
            self.index_dirty = true;
        }
        self.last_id
    }

    /// Creates a map item centered near a point.
    pub fn create(
        &mut self,
        x: f64,
        z: f64,
        scale: u8,
        tracking: bool,
        unlimited: bool,
        dim: &str,
    ) -> ItemStack {
        let id = self.add(MapData::fresh(x, z, scale, tracking, unlimited, dim));
        filled_map(id)
    }

    /// Files to write for changed maps.
    pub fn take_saves(&mut self) -> Vec<(PathBuf, Compound)> {
        let mut out = Vec::new();
        let ids: Vec<i32> = self
            .maps
            .iter()
            .filter(|(_, m)| m.dirty)
            .map(|(&i, _)| i)
            .collect();
        for id in ids {
            let path = self.path(id);
            if let Some(m) = self.maps.get_mut(&id) {
                m.dirty = false;
                m.loose = false;
                out.push((path, wrap(m.to_nbt())));
            }
        }
        if self.index_dirty {
            self.index_dirty = false;
            let mut d = Compound::new();
            d.insert("map".into(), Tag::Int(self.last_id));
            out.push((self.root.join("data/minecraft/maps/last_id.dat"), wrap(d)));
        }
        if let Some(d) = self.known.take_save() {
            out.push((self.root.join(KNOWN_FILE), wrap(d)));
        }
        out
    }
}

fn wrap(data: Compound) -> Compound {
    let mut c = Compound::new();
    c.insert("data".into(), Tag::Compound(data));
    c.insert(
        "DataVersion".into(),
        Tag::Int(magnetite_data::version::DATA_VERSION),
    );
    c
}

/// A filled map item for a map id.
pub(crate) fn filled_map(id: i32) -> ItemStack {
    let mut s = magnetite_inventory::stack::make("minecraft:filled_map", 1);
    magnetite_inventory::stack::set_component(&mut s, "map_id", ComponentValue::VarInt(id));
    s
}

/// Map id of a filled map item.
pub(crate) fn map_id(s: &ItemStack) -> Option<i32> {
    match magnetite_inventory::stack::component(s, "map_id") {
        Some(ComponentValue::VarInt(i)) => Some(*i),
        _ => None,
    }
}

/// Applies a cartography or crafting post processing component.
pub(crate) fn post_process(maps: &Maps, s: &mut ItemStack) {
    let Some(ComponentValue::VarInt(kind)) =
        magnetite_inventory::stack::component(s, "map_post_processing").cloned()
    else {
        return;
    };
    magnetite_inventory::stack::clear_component(s, "map_post_processing");
    let Some(id) = map_id(s) else { return };
    let mut store = maps.lock();
    let copy = match store.get(id) {
        Some(m) if kind == 0 => m.locked_copy(),
        Some(m) => m.scaled_copy(),
        None => return,
    };
    let new = store.add(copy);
    magnetite_inventory::stack::set_component(s, "map_id", ComponentValue::VarInt(new));
}

/// Applies post processing to the stacks of a menu the player holds.
pub(crate) fn post_process_menu(
    maps: &Maps,
    menu: &mut magnetite_inventory::menu::Menu,
    at: [f64; 2],
) {
    let has = |s: &ItemStack| {
        !s.is_empty()
            && (magnetite_inventory::stack::component(s, "map_post_processing").is_some()
                || magnetite_entity::explore::read(s).is_some())
    };
    let fix = |s: &mut ItemStack| {
        post_process(maps, s);
        resolve_exploration(maps, s, at);
    };
    if has(&menu.carried) {
        fix(&mut menu.carried);
    }
    for i in 0..menu.inv.len() {
        if has(&menu.inv[i]) {
            let mut s = menu.inv[i].clone();
            fix(&mut s);
            menu.inv[i] = s;
        }
    }
}

/// Turns a marker of an older save into a map of the nearest structure.
pub(crate) fn resolve_exploration(maps: &Maps, s: &mut ItemStack, at: [f64; 2]) {
    let Some(ex) = magnetite_entity::explore::read(s) else {
        return;
    };
    magnetite_entity::explore::clear(s);
    let (dim, at) = (crate::dimension::OVERWORLD, [at[0], 0.0, at[1]]);
    if !crate::atlas::draw_in(maps, dim, &ex, s, at) {
        *s = ItemStack::empty();
    }
}

/// Makes a stack a map around a place with a marker on it.
pub(crate) fn point_at(
    maps: &Maps,
    s: &mut ItemStack,
    dim: u8,
    [x, z]: [i32; 2],
    zoom: i32,
    decoration: String,
) {
    let mut store = maps.lock();
    let id = store.add(MapData::fresh(
        f64::from(x),
        f64::from(z),
        zoom.clamp(0, 4) as u8,
        true,
        true,
        crate::dimension::name(dim),
    ));
    // Other worlds have no biome that draws as water.
    if dim == crate::dimension::OVERWORLD
        && let (Some(w), Some(m)) = (store.water.clone(), store.get(id))
    {
        m.render_biome_preview(&*w);
    }
    drop(store);
    magnetite_inventory::stack::set_component(s, "map_id", ComponentValue::VarInt(id));
    let mut entry = Compound::new();
    entry.insert("type".into(), Tag::String(decoration));
    entry.insert("x".into(), Tag::Double(f64::from(x)));
    entry.insert("z".into(), Tag::Double(f64::from(z)));
    entry.insert("rotation".into(), Tag::Float(180.0));
    let mut all = Compound::new();
    all.insert("+".into(), Tag::Compound(entry));
    magnetite_inventory::stack::set_component(
        s,
        "map_decorations",
        ComponentValue::Nbt(Tag::Compound(all)),
    );
}

// Static markers carried by the map item.
fn statics(s: &ItemStack) -> Vec<(String, i32, f64, f64, f32)> {
    let Some(ComponentValue::Nbt(Tag::Compound(c))) =
        magnetite_inventory::stack::component(s, "map_decorations")
    else {
        return Vec::new();
    };
    c.iter()
        .filter_map(|(k, v)| {
            let t = v.as_compound()?;
            let kind = match t.get("type") {
                Some(Tag::String(s)) => deco_id(s),
                _ => return None,
            };
            let f = |n: &str| t.get(n).and_then(Tag::as_f64).unwrap_or(0.0);
            Some((k.clone(), kind, f("x"), f("z"), f("rotation") as f32))
        })
        .collect()
}

fn banner_color(name: &str) -> Option<&str> {
    name.strip_prefix("minecraft:")?
        .strip_suffix("_wall_banner")
        .or_else(|| name.strip_prefix("minecraft:")?.strip_suffix("_banner"))
}

// Source of block states for the color update.
struct Column<'a> {
    chunks: &'a magnetite_lattice::ChunkMap,
}

impl Column<'_> {
    fn chunk(&self, x: i32, z: i32) -> Option<&magnetite_world::Chunk> {
        let c = self
            .chunks
            .get(&magnetite_world::ChunkPos::new(x >> 4, z >> 4))?;
        // Safe because this runs in the serial phase while no stage touches chunks.
        Some(unsafe { c.get() })
    }

    // Top non air block of a column.
    fn top(&self, x: i32, z: i32) -> Option<i32> {
        let c = self.chunk(x, z)?;
        let (lx, lz) = ((x & 15) as usize, (z & 15) as usize);
        for si in (0..c.sections.len()).rev() {
            if c.sections[si].is_empty() {
                continue;
            }
            let base = c.section_y(si);
            for y in (base..base + 16).rev() {
                if !magnetite_data::blocks::is_air_state(c.block(lx, y, lz)) {
                    return Some(y + 1);
                }
            }
        }
        Some(c.min_y())
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.chunk(x, z)
            .map_or(0, |c| c.block((x & 15) as usize, y, (z & 15) as usize))
    }

    fn banner(&self, pos: [i32; 3]) -> Option<Banner> {
        let [x, y, z] = pos;
        let chunk = self.chunk(x, z)?;
        let be = chunk.block_entity(x & 15, y, z & 15);
        banner_of(pos, self.block(x, y, z), be)
    }
}

fn color_of(state: u32) -> u8 {
    magnetite_data::map_colors::of_state(state)
}

fn pack(color: u8, brightness: u8) -> u8 {
    color << 2 | (brightness & 3)
}

// Brightness ids.
const LOW: u8 = 0;
const NORMAL: u8 = 1;
const HIGH: u8 = 2;

impl MapData {
    // Recolors the part of the map around a player.
    fn update(&mut self, who: &Who, step_player: i32, cols: &Column<'_>, ceiling: bool) {
        let scale = 1i32 << self.scale;
        let (cx, cz) = (self.cx, self.cz);
        let pix = (who.x.floor() as i32 - cx) / scale + 64;
        let piy = (who.z.floor() as i32 - cz) / scale + 64;
        let mut radius = 128 / scale;
        if ceiling {
            radius /= 2;
        }
        let step = {
            let h = self.holder(step_player);
            h.step += 1;
            h.step
        };
        let mut consecutive = false;
        for ix in (pix - radius + 1)..(pix + radius) {
            if (ix & 15) != (step & 15) && !consecutive {
                continue;
            }
            consecutive = false;
            let mut prev_height = 0.0f64;
            for iy in (piy - radius - 1)..(piy + radius) {
                if !(ix >= 0 && iy >= -1 && ix < 128 && iy < 128) {
                    continue;
                }
                let dist2 = (ix - pix).pow(2) + (iy - piy).pow(2);
                let dither = dist2 > (radius - 2) * (radius - 2);
                let ax = (cx / scale + ix - 64) * scale;
                let az = (cz / scale + iy - 64) * scale;
                if cols.chunk(ax, az).is_none() {
                    continue;
                }
                let mut counts: Vec<(u8, i32)> = Vec::new();
                let mut add = |c: u8, n: i32| match counts.iter_mut().find(|(k, _)| *k == c) {
                    Some(e) => e.1 += n,
                    None => counts.push((c, n)),
                };
                let mut water_depth = 0;
                let mut avg_height = 0.0f64;
                if ceiling {
                    let mut n = ax.wrapping_add(az.wrapping_mul(231_871));
                    n = n
                        .wrapping_mul(n)
                        .wrapping_mul(31_287_121)
                        .wrapping_add(n.wrapping_mul(11));
                    if (n >> 20) & 1 == 0 {
                        add(color_of(default_state("dirt")), 10);
                    } else {
                        add(color_of(default_state("stone")), 100);
                    }
                    avg_height = 100.0;
                } else {
                    for dx in 0..scale {
                        for dz in 0..scale {
                            let (bx, bz) = (ax + dx, az + dz);
                            let Some(top) = cols.top(bx, bz) else {
                                continue;
                            };
                            let min_y = cols
                                .chunk(bx, bz)
                                .map_or(magnetite_world::MIN_Y, |c| c.min_y());
                            let mut y = top;
                            let mut state;
                            if y <= min_y {
                                state = default_state("bedrock");
                            } else {
                                loop {
                                    y -= 1;
                                    state = cols.block(bx, y, bz);
                                    if !(color_of(state) == 0 && y > min_y) {
                                        break;
                                    }
                                }
                                let fluid = magnetite_data::blocks::fluid(state);
                                if y > min_y && fluid != magnetite_data::blocks::Fluid::None {
                                    let mut solid_y = y - 1;
                                    loop {
                                        let below = cols.block(bx, solid_y, bz);
                                        solid_y -= 1;
                                        water_depth += 1;
                                        if !(solid_y > min_y
                                            && magnetite_data::blocks::fluid(below)
                                                != magnetite_data::blocks::Fluid::None)
                                        {
                                            break;
                                        }
                                    }
                                    if !face_sturdy(state, Dir::Up) {
                                        state = default_state(
                                            if fluid == magnetite_data::blocks::Fluid::Water {
                                                "water"
                                            } else {
                                                "lava"
                                            },
                                        );
                                    }
                                }
                            }
                            self.check_banner(cols, bx, bz);
                            avg_height += f64::from(y) / f64::from(scale * scale);
                            add(color_of(state), 1);
                        }
                    }
                }
                water_depth /= scale * scale;
                // Highest count first.
                let mut best = (0u8, 0);
                for &(c, n) in &counts {
                    if n > best.1 {
                        best = (c, n);
                    }
                }
                let color = best.0;
                let brightness = if color == 12 {
                    let diff = f64::from(water_depth) * 0.1 + f64::from((ix + iy) & 1) * 0.2;
                    if diff < 0.5 {
                        HIGH
                    } else if diff > 0.9 {
                        LOW
                    } else {
                        NORMAL
                    }
                } else {
                    let diff = (avg_height - prev_height) * 4.0 / f64::from(scale + 4)
                        + (f64::from((ix + iy) & 1) - 0.5) * 0.4;
                    if diff > 0.6 {
                        HIGH
                    } else if diff < -0.6 {
                        LOW
                    } else {
                        NORMAL
                    }
                };
                prev_height = avg_height;
                if iy >= 0 && dist2 < radius * radius && (!dither || (ix + iy) & 1 != 0) {
                    let packed = if color == 0 {
                        0
                    } else {
                        pack(color, brightness)
                    };
                    consecutive |= self.update_color(ix, iy, packed);
                }
            }
        }
    }

    // Drops a banner marker when the banner at the column changed.
    fn check_banner(&mut self, cols: &Column<'_>, x: i32, z: i32) {
        let gone: Vec<Banner> = self
            .banners
            .iter()
            .filter(|b| b.pos[0] == x && b.pos[2] == z)
            .filter(|b| cols.banner(b.pos).as_ref() != Some(*b))
            .cloned()
            .collect();
        for b in gone {
            self.banners.retain(|o| o != &b);
            self.remove_deco(&b.id());
            self.dirty = true;
        }
    }
}

fn default_state(name: &str) -> u32 {
    magnetite_data::blocks::default_state(name).unwrap_or(0)
}

// The banner a block and its saved data make.
fn banner_of(pos: [i32; 3], state: u32, be: Option<&BlockEntity>) -> Option<Banner> {
    let color = banner_color(magnetite_block::state::name(state))?.to_owned();
    let name = be?.data.get("CustomName").map(Component::from_nbt);
    Some(Banner { pos, color, name })
}

/// Toggles the marker of a banner a map is used on. True when the map changed or is unknown.
pub(crate) fn toggle_banner(
    maps: &Maps,
    map: Option<i32>,
    pos: [i32; 3],
    state: u32,
    be: Option<&BlockEntity>,
) -> bool {
    let mut store = maps.lock();
    let Some(m) = map.and_then(|id| store.get(id)) else {
        return true;
    };
    let (xp, zp) = (f64::from(pos[0]) + 0.5, f64::from(pos[2]) + 0.5);
    let sc = f64::from(1 << m.scale);
    let (xd, yd) = ((xp - f64::from(m.cx)) / sc, (zp - f64::from(m.cz)) / sc);
    if !(xd >= -63.0 && yd >= -63.0 && xd <= 63.0 && yd <= 63.0) {
        return false;
    }
    let Some(banner) = banner_of(pos, state, be) else {
        return false;
    };
    if let Some(i) = m.banners.iter().position(|b| *b == banner) {
        m.banners.remove(i);
        m.remove_deco(&banner.id());
        m.dirty = true;
        return true;
    }
    if m.tracked > TRACKED_LIMIT {
        return false;
    }
    let kind = deco_id(&format!("minecraft:banner_{}", banner.color));
    let (key, name) = (banner.id(), banner.name.clone());
    m.banners.retain(|b| b.pos != pos);
    m.banners.push(banner);
    m.add_deco(kind, &key, [xp, zp, 180.0], name, 0);
    m.dirty = true;
    true
}

fn who_of(e: &GameEntity, dim: u8) -> Option<Who> {
    let p = e.player()?;
    let mut maps = HashSet::new();
    for s in p.inventory.slots.iter() {
        if !s.is_empty()
            && let Some(id) = map_id(s)
        {
            maps.insert(id);
        }
    }
    let invisible = (36..40).any(|i| {
        let s = &p.inventory.slots[i];
        !s.is_empty() && magnetite_inventory::stack::item_name(s.item) == "minecraft:carved_pumpkin"
    });
    Some(Who {
        id: e.id,
        name: p.survival.name.clone(),
        x: e.pos.x,
        z: e.pos.z,
        yaw: e.yaw,
        dim,
        invisible,
        maps,
    })
}

/// Item frame facts the map code needs.
pub(crate) struct FrameMap {
    pub entity: i32,
    pub block: [i32; 3],
    pub dir: u8,
    pub item: ItemStack,
}

// Horizontal data value of a facing.
fn dir_2d(dir: u8) -> i32 {
    match dir {
        3 => 0,
        4 => 1,
        2 => 2,
        _ => 3,
    }
}

/// Tells plugins about maps that were made or loaded. The store must be free.
pub(crate) fn announce(maps: &Maps) {
    let unseen = std::mem::take(&mut maps.lock().unseen);
    for id in unseen {
        magnetite_entity::work_hooks::map_init(id);
    }
}

/// Per tick map work in the serial phase.
pub(crate) fn tick(game: &mut Game) {
    announce(&game.maps);
    let time = game.tick;
    if time.is_multiple_of(600) {
        game.save_maps();
    }
    {
        let mut s = game.maps.lock();
        if s.maps.is_empty() && s.last_id < 0 {
            return;
        }
        s.time = time;
    }
    let crowd = game.map_crowd();
    {
        let mut store = game.maps.lock();
        for w in &crowd.list {
            let Some(e) = (unsafe { game.entities.get_shared(w.id) }) else {
                continue;
            };
            let Some(p) = e.player() else { continue };
            let selected = p.inventory.selected;
            for (i, s) in p.inventory.slots.iter().enumerate() {
                if s.is_empty() {
                    continue;
                }
                let Some(mid) = map_id(s) else { continue };
                let Some(m) = store.get(mid) else { continue };
                let held = i == selected || i == 40;
                m.tick_carried_by(w, &crowd, mid, &statics(s), time);
                if held
                    && !m.locked
                    && m.dimension == crate::dimension::name(w.dim)
                    && let Some((chunks, _)) = game.peek_world(w.dim)
                {
                    let ceiling = magnetite_data::dims::type_of(w.dim).has_ceiling;
                    m.update(w, w.id, &Column { chunks }, ceiling);
                }
                if let Some(packet) = m.next_packet(mid, w.id) {
                    p.link.send(&packet);
                }
            }
        }
    }
    if time.is_multiple_of(10) {
        let frames = game.map_frames();
        if !frames.is_empty() {
            frame_tick(game, &frames, &crowd);
        }
    }
}

// Item frames holding maps.
fn frame_tick(game: &Game, frames: &[FrameMap], crowd: &Crowd) {
    let mut store = game.maps.lock();
    for f in frames {
        let Some(mid) = map_id(&f.item) else { continue };
        let Some(m) = store.get(mid) else { continue };
        m.tick_framed(crowd, mid, f, game.tick);
        for w in &crowd.list {
            if let Some(packet) = m.next_packet(mid, w.id)
                && let Some(e) = unsafe { game.entities.get_shared(w.id) }
                && let Some(p) = e.player()
            {
                p.link.send(&packet);
            }
        }
    }
}

impl Game {
    fn map_crowd(&mut self) -> Crowd {
        let players: Vec<(i32, u8)> = self.views.iter().map(|(&id, v)| (id, v.dim)).collect();
        Crowd::new(
            players
                .into_iter()
                .filter_map(|(id, dim)| who_of(self.entities.get(id)?, dim))
                .collect(),
        )
    }

    /// Queues every changed map for writing.
    pub(crate) fn save_maps(&mut self) {
        for (path, tag) in self.raids.take_saves() {
            self.store.files.write(path, tag, false);
        }
        let saves = {
            let mut maps = self.maps.lock();
            maps.rest(|path| self.store.files.wrote(path));
            maps.take_saves()
        };
        for (path, tag) in saves {
            self.store.files.write(path, tag, false);
        }
    }

    /// Item frames with maps in the loaded world.
    pub(crate) fn map_frames(&mut self) -> Vec<FrameMap> {
        let mut out = Vec::new();
        for id in self.entities.ids() {
            let Some(e) = self.entities.get(id) else {
                continue;
            };
            let Some((block, dir)) = e.frame_facing() else {
                continue;
            };
            let Some(magnetite_entity::Ext::Frame(f)) = e.ext() else {
                continue;
            };
            if map_id(&f.item).is_some() {
                out.push(FrameMap {
                    entity: id,
                    block,
                    dir,
                    item: f.item.clone(),
                });
            }
        }
        out
    }
}

/// Highest non air block of a column plus one.
pub(crate) fn surface_y(chunks: &magnetite_lattice::ChunkMap, x: i32, z: i32) -> Option<i32> {
    Column { chunks }.top(x, z)
}

#[cfg(test)]
#[path = "maps_tests.rs"]
mod tests;
