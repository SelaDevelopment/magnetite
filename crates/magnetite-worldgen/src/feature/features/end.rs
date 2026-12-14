// End dimension features.

use super::{Feature, Pos, Region};
use crate::feature::block_states::{self, ids};
use crate::feature::pos::{Dir, HORIZONTAL, between_closed, p, shuffle};
use crate::random::{LegacyRandomSource, RandomSource, WorldgenRandom};
use crate::structure::level::{BlockEntity, EntitySpawn};
use magnetite_nbt::{Compound, Tag};
use serde_json::Value;
use std::sync::{Arc, Mutex, OnceLock};

type Rng = WorldgenRandom;

struct Spike {
    cx: i32,
    cz: i32,
    radius: i32,
    height: i32,
    guarded: bool,
}

/// The end spike feature.
pub struct EndSpike {
    spikes: Vec<Spike>,
    invulnerable: bool,
    beam: Option<Vec<i32>>,
}

// A block position written as a list of three numbers.
fn block_pos(v: &Value) -> Option<Vec<i32>> {
    let list: Vec<i32> = v
        .as_array()?
        .iter()
        .filter_map(|n| n.as_i64().map(|n| n as i32))
        .collect();
    (list.len() == 3).then_some(list)
}

/// Parses the end spike feature.
pub fn parse_spike(v: &Value) -> Arc<dyn Feature> {
    let spikes = v["spikes"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|s| Spike {
                    cx: s["centerX"].as_i64().unwrap_or(0) as i32,
                    cz: s["centerZ"].as_i64().unwrap_or(0) as i32,
                    radius: s["radius"].as_i64().unwrap_or(0) as i32,
                    height: s["height"].as_i64().unwrap_or(0) as i32,
                    guarded: s["guarded"].as_bool().unwrap_or(false),
                })
                .collect()
        })
        .unwrap_or_default();
    Arc::new(EndSpike {
        spikes,
        invulnerable: v["crystal_invulnerable"].as_bool().unwrap_or(false),
        beam: block_pos(&v["crystal_beam_target"]),
    })
}

/// The ten end spikes of a world seed as center x, center z, radius, height and guarded flag.
pub fn level_spikes(seed: i64) -> Vec<(i32, i32, i32, i32, bool)> {
    static CACHE: OnceLock<Mutex<std::collections::HashMap<i64, Vec<(i32, i32, i32, i32, bool)>>>> =
        OnceLock::new();
    let mut rnd = LegacyRandomSource::new(seed);
    let key = rnd.next_long() & 65535;
    let mut cache = CACHE
        .get_or_init(|| Mutex::new(std::collections::HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    cache
        .entry(key)
        .or_insert_with(|| {
            let mut r = LegacyRandomSource::new(key);
            let mut sizes: Vec<i32> = (0..10).collect();
            shuffle(&mut sizes, &mut r);
            (0..10)
                .map(|i| {
                    let a = 2.0 * (-std::f64::consts::PI + 0.3141592653589793 * i as f64);
                    let x = (42.0 * a.cos()).floor() as i32;
                    let z = (42.0 * a.sin()).floor() as i32;
                    let size = sizes[i];
                    (x, z, 2 + size / 3, 76 + size * 3, size == 1 || size == 2)
                })
                .collect()
        })
        .clone()
}

impl Feature for EndSpike {
    fn place(&self, r: &mut Region, rng: &mut Rng, origin: Pos) -> bool {
        let spikes: Vec<(i32, i32, i32, i32, bool)> = if self.spikes.is_empty() {
            level_spikes(r.seed)
        } else {
            self.spikes
                .iter()
                .map(|s| (s.cx, s.cz, s.radius, s.height, s.guarded))
                .collect()
        };
        for (cx, cz, radius, height, guarded) in spikes {
            if origin.chunk_x() == (cx >> 4) && origin.chunk_z() == (cz >> 4) {
                place_spike(r, cx, cz, radius, height, guarded);
                self.place_crystal(r, rng, cx, cz, height);
            }
        }
        true
    }
}

impl EndSpike {
    // The crystal that heals the dragon, over bedrock and fire.
    fn place_crystal(&self, r: &mut Region, rng: &mut Rng, cx: i32, cz: i32, height: i32) {
        let mut nbt = Compound::new();
        let turn = [rng.next_float() * 360.0, 0.0].map(Tag::Float);
        nbt.insert("Rotation".into(), Tag::List(turn.to_vec()));
        nbt.insert("ShowBottom".into(), Tag::from(true));
        if self.invulnerable {
            nbt.insert("Invulnerable".into(), Tag::from(true));
        }
        if let Some(to) = &self.beam {
            nbt.insert("beam_target".into(), Tag::IntArray(to.clone()));
        }
        let crystal = p(cx, height + 1, cz);
        r.entities.push(EntitySpawn {
            id: "minecraft:end_crystal".into(),
            pos: (crystal.x, crystal.y, crystal.z),
            nbt: Some(nbt),
            fresh: false,
        });
        r.set(crystal.below(), ids().bedrock.def);
        r.set(crystal, ids().fire.def);
    }
}

fn place_spike(r: &mut Region, cx: i32, cz: i32, radius: i32, height: i32, guarded: bool) {
    for pos in between_closed(
        p(cx - radius, r.min_y, cz - radius),
        p(cx + radius, height + 10, cz + radius),
    ) {
        let dx = (pos.x - cx) as f64;
        let dz = (pos.z - cz) as f64;
        if dx * dx + dz * dz <= (radius * radius + 1) as f64 && pos.y < height {
            r.set(pos, ids().obsidian.def);
        } else if pos.y > 65 {
            r.set(pos, ids().air.def);
        }
    }
    if guarded {
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                for dy in 0..=3 {
                    let x_side = dx.abs() == 2;
                    let z_side = dz.abs() == 2;
                    let top = dy == 3;
                    if x_side || z_side || top {
                        let x_edge = dx == -2 || dx == 2 || top;
                        let z_edge = dz == -2 || dz == 2 || top;
                        let mut s = ids().iron_bars.def;
                        s = block_states::with_bool(s, "north", x_edge && dz != -2);
                        s = block_states::with_bool(s, "south", x_edge && dz != 2);
                        s = block_states::with_bool(s, "west", z_edge && dx != -2);
                        s = block_states::with_bool(s, "east", z_edge && dx != 2);
                        r.set(p(cx + dx, height + dy, cz + dz), s);
                    }
                }
            }
        }
    }
}

/// The end island feature.
pub struct EndIsland;

impl Feature for EndIsland {
    fn place(&self, r: &mut Region, rng: &mut Rng, origin: Pos) -> bool {
        let mut size = rng.next_int_bound(3) as f32 + 4.0f32;
        let mut y = 0;
        while size > 0.5f32 {
            let lo = (-size).floor() as i32;
            let hi = size.ceil() as i32;
            for x in lo..=hi {
                for z in lo..=hi {
                    if ((x * x + z * z) as f32) <= (size + 1.0f32) * (size + 1.0f32) {
                        r.set(origin.off(x, y, z), ids().end_stone.def);
                    }
                }
            }
            size -= rng.next_int_bound(2) as f32 + 0.5f32;
            y -= 1;
        }
        true
    }
}

/// The chorus plant feature.
pub struct ChorusPlant;

fn all_neighbors_empty(r: &Region, pos: Pos, ignore: Option<Dir>) -> bool {
    for d in HORIZONTAL {
        if Some(d) != ignore && !r.is_air(pos.rel(d)) {
            return false;
        }
    }
    true
}

fn chorus_state(r: &Region, pos: Pos) -> u32 {
    let plant = ids().chorus_plant;
    let flower = ids().chorus_flower;
    let is = |s: u32| plant.is(s) || flower.is(s);
    let down = r.get(pos.below());
    let mut s = plant.def;
    s = block_states::with_bool(
        s,
        "down",
        is(down) || block_states::in_tag("supports_chorus_plant", down),
    );
    s = block_states::with_bool(s, "up", is(r.get(pos.above())));
    s = block_states::with_bool(s, "north", is(r.get(pos.rel(Dir::North))));
    s = block_states::with_bool(s, "east", is(r.get(pos.rel(Dir::East))));
    s = block_states::with_bool(s, "south", is(r.get(pos.rel(Dir::South))));
    s = block_states::with_bool(s, "west", is(r.get(pos.rel(Dir::West))));
    s
}

fn grow(r: &mut Region, rng: &mut Rng, current: Pos, start: Pos, spread: i32, depth: i32) {
    let mut height = rng.next_int_bound(4) + 1;
    if depth == 0 {
        height += 1;
    }
    for i in 0..height {
        let target = current.above_n(i + 1);
        if !all_neighbors_empty(r, target, None) {
            return;
        }
        let s = chorus_state(r, target);
        r.set(target, s);
        let below = target.below();
        let s = chorus_state(r, below);
        r.set(below, s);
    }
    let mut placed_stem = false;
    if depth < 4 {
        let mut stems = rng.next_int_bound(4);
        if depth == 0 {
            stems += 1;
        }
        for _ in 0..stems {
            let dir = HORIZONTAL[rng.next_int_bound(4) as usize];
            let target = current.above_n(height).rel(dir);
            if (target.x - start.x).abs() < spread
                && (target.z - start.z).abs() < spread
                && r.is_air(target)
                && r.is_air(target.below())
                && all_neighbors_empty(r, target, Some(dir.opposite()))
            {
                placed_stem = true;
                let s = chorus_state(r, target);
                r.set(target, s);
                let back = target.rel(dir.opposite());
                let s = chorus_state(r, back);
                r.set(back, s);
                grow(r, rng, target, start, spread, depth + 1);
            }
        }
    }
    if !placed_stem {
        r.set(
            current.above_n(height),
            block_states::with_int(ids().chorus_flower.def, "age", 5),
        );
    }
}

impl Feature for ChorusPlant {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if r.is_air(o) && block_states::in_tag("supports_chorus_plant", r.get(o.below())) {
            let s = chorus_state(r, o);
            r.set(o, s);
            grow(r, rng, o, o, 8, 0);
            true
        } else {
            false
        }
    }
}

/// The end gateway feature.
pub struct EndGateway {
    exit: Option<Vec<i32>>,
    exact: bool,
}

/// Parses the end gateway feature.
pub fn parse_gateway(v: &Value) -> Arc<dyn Feature> {
    Arc::new(EndGateway {
        exit: block_pos(&v["exit"]),
        exact: v["exact"].as_bool().unwrap_or(false),
    })
}

impl Feature for EndGateway {
    fn place(&self, r: &mut Region, _rng: &mut Rng, o: Pos) -> bool {
        for pos in between_closed(o.off(-1, -2, -1), o.off(1, 2, 1)) {
            let same_x = pos.x == o.x;
            let same_y = pos.y == o.y;
            let same_z = pos.z == o.z;
            let end = (pos.y - o.y).abs() == 2;
            if same_x && same_y && same_z {
                r.set(pos, ids().end_gateway.def);
                if let Some(exit) = &self.exit {
                    let mut gate = BlockEntity::new((pos.x, pos.y, pos.z), "minecraft:end_gateway");
                    gate.nbt
                        .insert("exit_portal".into(), Tag::IntArray(exit.clone()));
                    if self.exact {
                        gate.nbt.insert("ExactTeleport".into(), Tag::from(true));
                    }
                    r.block_entities.push(gate);
                }
            } else if same_y {
                r.set(pos, ids().air.def);
            } else if (end && same_x && same_z) || ((same_x || same_z) && !end) {
                r.set(pos, ids().bedrock.def);
            } else {
                r.set(pos, ids().air.def);
            }
        }
        true
    }
}

/// The end platform feature.
pub struct EndPlatform;

impl Feature for EndPlatform {
    fn place(&self, r: &mut Region, _rng: &mut Rng, o: Pos) -> bool {
        for dz in -2..=2 {
            for dx in -2..=2 {
                for dy in -1..3 {
                    let pos = o.off(dx, dy, dz);
                    let want = if dy == -1 {
                        ids().obsidian.def
                    } else {
                        ids().air.def
                    };
                    let cur = r.get(pos);
                    if block_states::info(cur).name != block_states::info(want).name {
                        r.set(pos, want);
                    }
                }
            }
        }
        true
    }
}

/// The void start platform feature.
pub struct VoidStartPlatform;

impl Feature for VoidStartPlatform {
    fn place(&self, r: &mut Region, _rng: &mut Rng, o: Pos) -> bool {
        let (cx, cz) = (o.chunk_x(), o.chunk_z());
        if (cx).abs().max((cz).abs()) > 1 {
            return true;
        }
        let origin = p(8, o.y + 3, 8);
        for z in cz * 16..=cz * 16 + 15 {
            for x in cx * 16..=cx * 16 + 15 {
                if (origin.x - x).abs().max((origin.z - z).abs()) <= 16 {
                    let pos = p(x, origin.y, z);
                    let s = if pos == origin {
                        ids().cobblestone.def
                    } else {
                        ids().stone.def
                    };
                    r.set(pos, s);
                }
            }
        }
        true
    }
}
