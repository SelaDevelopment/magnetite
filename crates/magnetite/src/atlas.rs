// Explorer maps that lead to the nearest structure.

use crate::locating::{Search, Verdict, structures_named};
use crate::loot_world::here;
use crate::maps::{Maps, point_at};
use magnetite_anvil::ChunkStorage;
use magnetite_data::dims;
use magnetite_entity::explore::Exploration;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_world::ChunkPos;
use magnetite_worldgen::WorldGenerator;
use std::collections::HashSet;
use std::sync::Arc;

/// Where the structures of a world come from.
#[derive(Clone)]
pub(crate) struct Atlas {
    pub generator: &'static WorldGenerator,
    /// The saved chunks with the starts that searches found before.
    pub saved: Arc<ChunkStorage>,
}

impl Atlas {
    // True when the save says that a search found this start.
    fn counted(&self, name: &str, at: ChunkPos) -> bool {
        let Ok(Some(chunk)) = self.saved.load_raw(at) else {
            return false;
        };
        let part = |c: &Compound, key: &str| c.get(key)?.as_compound().cloned();
        let start = part(&chunk, "structures")
            .and_then(|s| part(&s, "starts"))
            .and_then(|s| part(&s, name));
        start
            .and_then(|s| s.get("references")?.as_i64())
            .is_some_and(|n| n > 0)
    }
}

/// Structure starts that searches already gave away.
#[derive(Debug, Default)]
pub(crate) struct Known {
    starts: HashSet<(String, i32, i32, String)>,
    dirty: bool,
}

impl Known {
    /// Remembers a start. False when it was known.
    pub(crate) fn add(&mut self, dim: u8, at: ChunkPos, name: &str) -> bool {
        let world = dims::key_of(dim).to_owned();
        let new = self.starts.insert((world, at.x, at.z, name.to_owned()));
        self.dirty |= new;
        new
    }

    /// True when a search gave this start away.
    pub(crate) fn has(&self, dim: u8, at: ChunkPos, name: &str) -> bool {
        let world = dims::key_of(dim).to_owned();
        let start = (world, at.x, at.z, name.to_owned());
        self.starts.contains(&start)
    }

    /// Reads the starts of a save.
    pub(crate) fn read(data: &Compound) -> Self {
        let Some(Tag::List(list)) = data.get("starts") else {
            return Self::default();
        };
        let one = |t: &Tag| {
            let c = t.as_compound()?;
            Some((
                c.get("world")?.as_str()?.to_owned(),
                c.get("x")?.as_i64()? as i32,
                c.get("z")?.as_i64()? as i32,
                c.get("id")?.as_str()?.to_owned(),
            ))
        };
        Self {
            starts: list.iter().filter_map(one).collect(),
            dirty: false,
        }
    }

    /// The starts to save when there are new ones.
    pub(crate) fn take_save(&mut self) -> Option<Compound> {
        if !std::mem::take(&mut self.dirty) {
            return None;
        }
        let one = |(world, x, z, id): &(String, i32, i32, String)| {
            let mut c = Compound::new();
            c.insert("world".into(), Tag::String(world.clone()));
            c.insert("x".into(), Tag::Int(*x));
            c.insert("z".into(), Tag::Int(*z));
            c.insert("id".into(), Tag::String(id.clone()));
            Tag::Compound(c)
        };
        let mut out = Compound::new();
        let list = self.starts.iter().map(one).collect();
        out.insert("starts".into(), Tag::List(list));
        Some(out)
    }
}

// A structure id with its namespace.
fn full(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

// The nearest structure a map may lead to.
fn nearest(maps: &Maps, dim: u8, search: Search) -> Option<[i32; 2]> {
    let atlas = maps.lock().atlas.get(&dim).cloned();
    let claim = |name: &str, at: ChunkPos| {
        let (name, atlas) = (full(name), atlas.as_ref());
        !maps.lock().known.has(dim, at, &name)
            && !atlas.is_some_and(|a| a.counted(&name, at))
            && maps.lock().known.add(dim, at, &name)
    };
    if let Some(a) = atlas.as_ref().filter(|_| search.unexplored) {
        // The place the map comes from is no destination.
        for (name, at) in search.around(a.generator) {
            claim(&name, at);
        }
    }
    let found = match search.ask() {
        Verdict::Refused => None,
        Verdict::Found(p, _) => Some(p),
        Verdict::Run(s) => {
            let accept = |name: &str, x, z| !s.unexplored || claim(name, ChunkPos::new(x, z));
            Some(s.run(atlas.as_ref()?.generator, accept)?.0)
        }
    };
    found.map(|p| [p[0], p[2]])
}

/// Makes a stack the map of the nearest structure. Without one it stays as it is.
pub(crate) fn draw_in(
    maps: &Maps,
    dim: u8,
    map: &Exploration,
    s: &mut ItemStack,
    at: [f64; 3],
) -> bool {
    let names = map.destination.split(',').filter(|d| !d.is_empty());
    let search = Search {
        names: names.flat_map(structures_named).collect(),
        origin: at.map(|v| v.floor() as i32),
        radius: map.radius,
        unexplored: map.skip_known,
    };
    let Some(place) = nearest(maps, dim, search) else {
        return false;
    };
    point_at(
        maps,
        s,
        dim,
        place,
        i32::from(map.zoom),
        map.decoration.clone(),
    );
    true
}

/// Draws a map for a roll on this thread.
pub(crate) fn draw(map: &Exploration, s: &mut ItemStack, at: [f64; 3]) {
    if let Some((dim, maps)) = here() {
        draw_in(&maps, dim, map, s, at);
    }
}

#[cfg(test)]
#[path = "atlas_tests.rs"]
mod tests;
