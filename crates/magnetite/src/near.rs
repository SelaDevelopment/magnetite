// Entities around a place for plugin queries.

use crate::game::Game;
use crate::host::GameHost;
use crate::host_mobs::{MobRec, MobWrite};
use crate::host_ops::Pending;
use crate::world_access;
use magnetite_entity::{Aabb, Vec3};
use magnetite_jvm::wire::{WireReader, WireWriter};
use std::collections::HashMap;

/// How far an entity may reach out of the chunk that lists it.
const REACH: f64 = 16.0;
/// Areas with more chunks than this look at every entity.
const MOST_CHUNKS: i64 = 1024;
const DRAGON: &str = "minecraft:ender_dragon";

/// The chunks an entity in an area can stand in. None when the area is too large.
pub(crate) fn chunks(area: &Aabb) -> Option<Vec<[i32; 2]>> {
    let cells = |lo: f64, hi: f64| {
        let cell = |v: f64| (v / 16.0).floor().clamp(-1.0e7, 1.0e7) as i64;
        (cell(lo - REACH), cell(hi + REACH))
    };
    let ((x0, x1), (z0, z1)) = (cells(area.min.x, area.max.x), cells(area.min.z, area.max.z));
    let (wide, deep) = ((x1 - x0 + 1).max(0), (z1 - z0 + 1).max(0));
    if wide * deep > MOST_CHUNKS {
        return None;
    }
    let mut out = Vec::with_capacity((wide * deep) as usize);
    for x in x0..=x1 {
        for z in z0..=z1 {
            out.push([x as i32, z as i32]);
        }
    }
    Some(out)
}

/// Reads the area of a query. None when the query is about the whole world.
pub(crate) fn area(r: &mut WireReader<'_>) -> Option<Aabb> {
    let mut corner = || Some(Vec3::new(r.double()?, r.double()?, r.double()?));
    Some(Aabb::new(corner()?, corner()?))
}

impl MobRec {
    /// True when the box of the entity or a part of it can touch the area.
    pub fn touches(&self, area: &Aabb) -> bool {
        self.kind == DRAGON || self.bbox.intersects(area)
    }
}

impl Game {
    // Records of the entities that touch an area.
    fn mobs_in(&self, dim: u8, area: &Aabb) -> HashMap<i32, MobRec> {
        let Some(chunks) = chunks(area) else {
            let mut all = self.mob_records(Some(dim));
            all.retain(|_, m| m.touches(area));
            return all;
        };
        let mut out = HashMap::new();
        for chunk in chunks {
            let _ = world_access::with_chunk(dim, chunk, |c| {
                for &id in &c.entities {
                    // Safe because plugin code runs in the main window with no stage running.
                    let Some(e) = (unsafe { self.entities.get_shared(id) }) else {
                        continue;
                    };
                    let near = e.kind.name == DRAGON || e.bbox().intersects(area);
                    if near && !e.is_player() && !e.removed {
                        out.insert(id, MobRec::of(e));
                    }
                }
            });
        }
        out
    }
}

impl GameHost {
    /// Lists the players and the other entities that touch an area.
    pub(crate) fn near(&self, dim: u8, area: &Aabb, w: &mut WireWriter) {
        let players = self.players_in(dim, area);
        w.int(players.len() as i32);
        for (id, sure) in players {
            w.int(id).int(i32::from(sure));
        }
        self.ops.lock().mobs_queried = true;
        let live = world_access::in_main_window()
            .then(|| world_access::game(|g| g.mobs_in(dim, area)))
            .flatten();
        let mut recs: Vec<MobRec> = match live {
            Some(mobs) => self.with_waiting(dim, mobs),
            None => {
                let mut ops = self.ops.lock();
                let near = ops.mobs.near(dim, area);
                near.into_iter()
                    .filter(|m| !ops.asking.contains(&m.id))
                    .collect()
            }
        };
        recs.retain(|m| !m.gone && m.dim == dim && m.touches(area));
        recs.sort_by_key(|m| m.id);
        w.int(recs.len() as i32);
        for m in recs {
            self.show_record(&m, w);
            w.int(i32::from(m.bbox.intersects(area)));
        }
    }

    // Adds the changes that wait until a running event ends.
    fn with_waiting(&self, dim: u8, mut mobs: HashMap<i32, MobRec>) -> Vec<MobRec> {
        let ops = self.ops.lock();
        mobs.retain(|id, _| !ops.visiting.contains(id));
        for p in &ops.pending {
            match p {
                Pending::Spawn(d, e) if *d == dim && !e.removed && !ops.asking.contains(&e.id) => {
                    mobs.insert(e.id, MobRec::of(e));
                }
                Pending::Mob(id, w) => {
                    if matches!(w, MobWrite::Teleport(..))
                        && !mobs.contains_key(id)
                        && let Some(rec) = world_access::entity(*id, |_, e| MobRec::of(e)).flatten()
                    {
                        mobs.insert(*id, rec);
                    }
                    if let Some(rec) = mobs.get_mut(id) {
                        w.show(rec);
                    }
                }
                _ => {}
            }
        }
        mobs.into_values().collect()
    }

    // Players who can touch an area and whether they surely do.
    fn players_in(&self, dim: u8, area: &Aabb) -> Vec<(i32, bool)> {
        let ids: Vec<i32> = self.players.read().keys().copied().collect();
        let touch = |id: i32| {
            let live = world_access::calmly(id, |e| (e.dim, e.pos, e.bbox()));
            let moved = self.overlay.lock().get(&id).copied();
            let Some((here, pos, bbox)) = live else {
                let here = self.player_dims.read().get(&id).copied();
                let at = moved.or_else(|| self.positions.read().get(&id).copied())?;
                let near = here == Some(dim) && around(at).intersects(area);
                return near.then_some((id, false));
            };
            let bbox = match moved {
                Some([x, y, z, ..]) => shifted(&bbox, Vec3::new(x, y, z) - pos),
                None => bbox,
            };
            (here == dim && bbox.intersects(area)).then_some((id, true))
        };
        let mut out: Vec<(i32, bool)> = ids.into_iter().filter_map(touch).collect();
        out.sort_unstable();
        out
    }
}

/// A box moved by an offset.
pub(crate) fn shifted(bbox: &Aabb, way: Vec3) -> Aabb {
    Aabb::new(bbox.min + way, bbox.max + way)
}

// A box that holds a player in any pose.
fn around([x, y, z, ..]: [f64; 5]) -> Aabb {
    const WIDE: f64 = 16.0;
    let at = Vec3::new(x, y, z);
    let reach = Vec3::new(WIDE, 2.0 * WIDE, WIDE);
    Aabb::new(at - reach, at + reach)
}

#[cfg(test)]
#[path = "near_tests.rs"]
mod tests;
