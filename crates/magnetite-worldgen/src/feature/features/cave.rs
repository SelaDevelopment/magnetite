// Vines, multiface growth, underwater magma and monster rooms.

use super::{Feature, Pos, Region};
use crate::feature::behavior;
use crate::feature::block_states::{self, ids};
use crate::feature::pos::{DIRS, Dir, HORIZONTAL, between_closed, shuffle};
use crate::feature::provider::{block_set, jbool, jf, jint, jstr};
use crate::random::{RandomSource, WorldgenRandom};
use crate::structure::level::BlockEntity;
use serde_json::Value;
use std::sync::Arc;

type Rng = WorldgenRandom;

/// The vines feature.
pub struct Vines;

impl Feature for Vines {
    fn place(&self, r: &mut Region, _rng: &mut Rng, o: Pos) -> bool {
        if !r.is_air(o) {
            return false;
        }
        for d in DIRS {
            if d != Dir::Down && behavior::multiface_attach(r, o.rel(d), d) {
                r.set(o, block_states::with_bool(ids().vine.def, d.name(), true));
                return true;
            }
        }
        false
    }
}

struct Multiface {
    block: block_states::StateRange,
    search_range: i32,
    floor: bool,
    ceiling: bool,
    wall: bool,
    spread: f32,
    on: Arc<Vec<bool>>,
}

/// Parses multiface growth.
pub fn parse_multiface(v: &Value) -> Arc<dyn Feature> {
    Arc::new(Multiface {
        block: block_states::block(jstr(v, "block")),
        search_range: jint(v, "search_range", 10),
        floor: jbool(v, "can_place_on_floor", false),
        ceiling: jbool(v, "can_place_on_ceiling", false),
        wall: jbool(v, "can_place_on_wall", false),
        spread: jf(v, "chance_of_spreading", 0.5) as f32,
        on: block_set(&v["can_be_placed_on"]),
    })
}

fn air_or_water(s: u32) -> bool {
    block_states::is_air(s) || ids().water.is(s)
}

impl Multiface {
    fn valid_dirs(&self) -> Vec<Dir> {
        let mut v = Vec::new();
        if self.ceiling {
            v.push(Dir::Up);
        }
        if self.floor {
            v.push(Dir::Down);
        }
        if self.wall {
            v.extend(HORIZONTAL);
        }
        v
    }

    fn valid_for_placement(&self, r: &Region, old: u32, pos: Pos, dir: Dir) -> bool {
        if !self.block.is(old) || !block_states::bool_prop(old, dir.name()) {
            behavior::multiface_attach(r, pos.rel(dir), dir)
        } else {
            false
        }
    }

    fn state_for_placement(&self, r: &Region, old: u32, pos: Pos, dir: Dir) -> Option<u32> {
        if !self.valid_for_placement(r, old, pos, dir) {
            return None;
        }
        let new = if self.block.is(old) {
            old
        } else if block_states::is_water_fluid(old) && behavior::fluid_is_source(old) {
            block_states::with_bool(self.block.def, "waterlogged", true)
        } else {
            self.block.def
        };
        Some(block_states::with_bool(new, dir.name(), true))
    }

    fn place_growth(
        &self,
        r: &mut Region,
        rng: &mut Rng,
        pos: Pos,
        old: u32,
        dirs: &[Dir],
    ) -> bool {
        for d in dirs {
            let n = r.get(pos.rel(*d));
            if self.on[n as usize] {
                let Some(new) = self.state_for_placement(r, old, pos, *d) else {
                    return false;
                };
                r.set(pos, new);
                r.mark(pos);
                if rng.next_float() < self.spread {
                    self.spread_from(r, new, pos, *d, rng);
                }
                return true;
            }
        }
        false
    }

    // The default multiface spreader toward a random direction.
    fn spread_from(&self, r: &mut Region, state: u32, pos: Pos, face: Dir, rng: &mut Rng) {
        let mut dirs = DIRS.to_vec();
        shuffle(&mut dirs, rng);
        for sd in dirs {
            if sd.axis() == face.axis() {
                continue;
            }
            if !(block_states::bool_prop(state, face.name())
                && !block_states::bool_prop(state, sd.name()))
            {
                continue;
            }
            for kind in 0..3 {
                let (sp, sf) = match kind {
                    0 => (pos, sd),
                    1 => (pos.rel(sd), face),
                    _ => (pos.rel(sd).rel(face), sd.opposite()),
                };
                let existing = r.get(sp);
                let replace = block_states::is_air(existing)
                    || self.block.is(existing)
                    || (ids().water.is(existing) && behavior::fluid_is_source(existing));
                if replace && self.valid_for_placement(r, existing, sp, sf) {
                    if let Some(new) = self.state_for_placement(r, existing, sp, sf) {
                        r.mark(sp);
                        // A refused write lets the next direction try, like vanilla.
                        if r.set(sp, new) {
                            return;
                        }
                    }
                    break;
                }
            }
        }
    }
}

impl Feature for Multiface {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        if !air_or_water(r.get(o)) {
            return false;
        }
        let mut dirs = self.valid_dirs();
        shuffle(&mut dirs, rng);
        let here = r.get(o);
        if self.place_growth(r, rng, o, here, &dirs) {
            return true;
        }
        for sd in &dirs {
            let mut placement: Vec<Dir> = self
                .valid_dirs()
                .into_iter()
                .filter(|d| *d != sd.opposite())
                .collect();
            shuffle(&mut placement, rng);
            for _ in 0..self.search_range {
                let pos = o.rel(*sd);
                let state = r.get(pos);
                if !air_or_water(state) && !self.block.is(state) {
                    break;
                }
                if self.place_growth(r, rng, pos, state, &placement) {
                    return true;
                }
            }
        }
        false
    }
}

/// The underwater magma feature.
pub struct UnderwaterMagma {
    range: i32,
    radius: i32,
    prob: f32,
}

/// Parses underwater magma.
pub fn parse_magma(v: &Value) -> Arc<dyn Feature> {
    Arc::new(UnderwaterMagma {
        range: jint(v, "floor_search_range", 0),
        radius: jint(v, "placement_radius_around_floor", 0),
        prob: jf(v, "placement_probability_per_valid_position", 0.0) as f32,
    })
}

fn visible_from_outside(r: &Region, pos: Pos) -> bool {
    !magnetite_data::blocks::is_solid_render(r.get(pos))
}

impl UnderwaterMagma {
    fn floor_y(&self, r: &Region, origin: Pos) -> Option<i32> {
        if !ids().water.is(r.get(origin)) {
            return None;
        }
        let mut pos = origin;
        let mut i = 1;
        while i < self.range && ids().water.is(r.get(pos)) {
            pos = pos.below();
            i += 1;
        }
        if !ids().water.is(r.get(pos)) {
            Some(pos.y)
        } else {
            None
        }
    }

    fn valid(&self, r: &Region, pos: Pos) -> bool {
        if !air_or_water(r.get(pos)) && !visible_from_outside(r, pos.below()) {
            for d in HORIZONTAL {
                if visible_from_outside(r, pos.rel(d)) {
                    return false;
                }
            }
            true
        } else {
            false
        }
    }
}

impl Feature for UnderwaterMagma {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let Some(fy) = self.floor_y(r, o) else {
            return false;
        };
        let floor = o.at_y(fy);
        let rad = self.radius;
        let mut any = false;
        for q in between_closed(floor.off(-rad, -rad, -rad), floor.off(rad, rad, rad)) {
            if rng.next_float() < self.prob && self.valid(r, q) {
                r.set(q, ids().magma_block.def);
                any = true;
            }
        }
        any
    }
}

/// The monster room feature.
pub struct MonsterRoom;

fn safe_set(r: &mut Region, q: Pos, s: u32) {
    if !block_states::in_tag("features_cannot_replace", r.get(q)) {
        r.set(q, s);
    }
}

fn solid(r: &Region, q: Pos) -> bool {
    magnetite_data::blocks::is_solid(r.get(q))
}

fn reorient(r: &Region, pos: Pos, chest: u32) -> u32 {
    let mut solid_neighbor: Option<Dir> = None;
    for d in HORIZONTAL {
        let s = r.get(pos.rel(d));
        if ids().chest.is(s) {
            return chest;
        }
        if magnetite_data::blocks::is_solid_render(s) {
            if solid_neighbor.is_some() {
                solid_neighbor = None;
                break;
            }
            solid_neighbor = Some(d);
        }
    }
    if let Some(d) = solid_neighbor {
        return block_states::with(chest, "facing", d.opposite().name());
    }
    let mut lock =
        Dir::parse(block_states::prop(chest, "facing").unwrap_or("north")).unwrap_or(Dir::North);
    let sr = |r: &Region, d: Dir| magnetite_data::blocks::is_solid_render(r.get(pos.rel(d)));
    if sr(r, lock) {
        lock = lock.opposite();
    }
    if sr(r, lock) {
        lock = lock.clockwise();
    }
    if sr(r, lock) {
        lock = lock.opposite();
    }
    block_states::with(chest, "facing", lock.name())
}

impl Feature for MonsterRoom {
    fn place(&self, r: &mut Region, rng: &mut Rng, o: Pos) -> bool {
        let air = ids().cave_air.def;
        let xr = rng.next_int_bound(2) + 2;
        let (min_x, max_x) = (-xr - 1, xr + 1);
        let zr = rng.next_int_bound(2) + 2;
        let (min_z, max_z) = (-zr - 1, zr + 1);
        let mut holes = 0;
        for dx in min_x..=max_x {
            for dy in -1..=4 {
                for dz in min_z..=max_z {
                    let hp = o.off(dx, dy, dz);
                    let sol = solid(r, hp);
                    if dy == -1 && !sol {
                        return false;
                    }
                    if dy == 4 && !sol {
                        return false;
                    }
                    if (dx == min_x || dx == max_x || dz == min_z || dz == max_z)
                        && dy == 0
                        && r.is_air(hp)
                        && r.is_air(hp.above())
                    {
                        holes += 1;
                    }
                }
            }
        }
        if !(1..=5).contains(&holes) {
            return false;
        }
        for dx in min_x..=max_x {
            for dy in (-1..=3).rev() {
                for dz in min_z..=max_z {
                    let wall = o.off(dx, dy, dz);
                    let ws = r.get(wall);
                    if dx == min_x
                        || dy == -1
                        || dz == min_z
                        || dx == max_x
                        || dy == 4
                        || dz == max_z
                    {
                        if wall.y >= r.min_y && !solid(r, wall.below()) {
                            r.set(wall, air);
                        } else if magnetite_data::blocks::is_solid(ws) && !ids().chest.is(ws) {
                            if dy == -1 && rng.next_int_bound(4) != 0 {
                                safe_set(r, wall, ids().mossy_cobblestone.def);
                            } else {
                                safe_set(r, wall, ids().cobblestone.def);
                            }
                        }
                    } else if !ids().chest.is(ws) && !ids().spawner.is(ws) {
                        safe_set(r, wall, air);
                    }
                }
            }
        }
        for _ in 0..2 {
            for _ in 0..3 {
                let xc = o.x + rng.next_int_bound(xr * 2 + 1) - xr;
                let zc = o.z + rng.next_int_bound(zr * 2 + 1) - zr;
                let chest_pos = Pos {
                    x: xc,
                    y: o.y,
                    z: zc,
                };
                if r.is_air(chest_pos) {
                    let walls = HORIZONTAL
                        .iter()
                        .filter(|d| solid(r, chest_pos.rel(**d)))
                        .count();
                    if walls == 1 {
                        let c = reorient(r, chest_pos, ids().chest.def);
                        safe_set(r, chest_pos, c);
                        // A placed chest gets the dungeon loot and its seed.
                        if ids().chest.is(r.get(chest_pos)) {
                            let p = (chest_pos.x, chest_pos.y, chest_pos.z);
                            let mut be = BlockEntity::new(p, "minecraft:chest");
                            be.set_loot("minecraft:chests/simple_dungeon", rng.next_long());
                            r.block_entities.push(be);
                        }
                        break;
                    }
                }
            }
        }
        safe_set(r, o, ids().spawner.def);
        // A placed spawner gets one of the dungeon mobs, like randomEntityId.
        if ids().spawner.is(r.get(o)) {
            const MOBS: [&str; 4] = [
                "minecraft:skeleton",
                "minecraft:zombie",
                "minecraft:zombie",
                "minecraft:spider",
            ];
            let mob = MOBS[rng.next_int_bound(4) as usize];
            let mut be = BlockEntity::new((o.x, o.y, o.z), "minecraft:mob_spawner");
            be.set_spawner_entity(mob);
            r.block_entities.push(be);
        }
        true
    }
}
