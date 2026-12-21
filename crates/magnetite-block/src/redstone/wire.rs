// Redstone wire with the default vanilla evaluator.

use super::{best_neighbor_signal, is_conductor, java_hash_order};
use crate::behaviour::{Behaviour, PlaceContext, UseContext, UseResult, behaviour};
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::{self, block_id, default_of};
use crate::ticking;
use crate::update::{
    drop_resources, neighbour_shape_changed, remove_block, set_block, update_neighbors_at,
    update_neighbors_except,
};
use std::cell::Cell;

thread_local! {
    static SHOULD_SIGNAL: Cell<bool> = const { Cell::new(true) };
}

fn should_signal() -> bool {
    SHOULD_SIGNAL.with(Cell::get)
}

struct Wire;

pub(super) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    (name == "redstone_wire").then_some(&Wire as &dyn Behaviour)
}

fn wire_id() -> u32 {
    block_id(default_of("minecraft:redstone_wire"))
}

fn side(state: u32, dir: Dir) -> &'static str {
    state::prop(state, dir.name()).unwrap_or("none")
}

fn connected(state: u32, dir: Dir) -> bool {
    side(state, dir) != "none"
}

fn is_dot(state: u32) -> bool {
    Dir::PLANE.iter().all(|&d| !connected(state, d))
}

fn is_cross(state: u32) -> bool {
    Dir::PLANE.iter().all(|&d| connected(state, d))
}

fn cross_state() -> u32 {
    let mut s = default_of("minecraft:redstone_wire");
    for d in Dir::PLANE {
        s = state::with(s, d.name(), "side");
    }
    s
}

fn can_survive_on(s: u32) -> bool {
    ticking::face_sturdy(s, Dir::Up) || state::is(s, "minecraft:hopper")
}

fn connects_to(level: &dyn Level, pos: Pos, dir: Option<Dir>) -> bool {
    let s = level.block(pos);
    behaviour(s).wire_connects(s, dir)
}

fn connecting_side(level: &dyn Level, pos: Pos, dir: Dir, can_connect_up: bool) -> &'static str {
    let rel = offset(pos, dir);
    let rs = level.block(rel);
    if can_connect_up {
        let placeable = magnetite_data::block_data::is_a(rs, "TrapDoorBlock") || can_survive_on(rs);
        if placeable && connects_to(level, offset(rel, Dir::Up), None) {
            if ticking::face_sturdy(rs, dir.opposite()) {
                return "up";
            }
            return "side";
        }
    }
    let connects = behaviour(rs).wire_connects(rs, Some(dir));
    if !connects && (is_conductor(rs) || !connects_to(level, offset(rel, Dir::Down), None)) {
        "none"
    } else {
        "side"
    }
}

fn missing_connections(level: &dyn Level, mut s: u32, pos: Pos) -> u32 {
    let can_up = !is_conductor(level.block(offset(pos, Dir::Up)));
    for d in Dir::PLANE {
        if !connected(s, d) {
            s = state::with(s, d.name(), connecting_side(level, pos, d, can_up));
        }
    }
    s
}

fn connection_state(level: &dyn Level, state: u32, pos: Pos) -> u32 {
    let was_dot = is_dot(state);
    let base = state::with(
        default_of("minecraft:redstone_wire"),
        "power",
        state::prop(state, "power").unwrap_or("0"),
    );
    let mut s = missing_connections(level, base, pos);
    if was_dot && is_dot(s) {
        return s;
    }
    let north = connected(s, Dir::North);
    let south = connected(s, Dir::South);
    let east = connected(s, Dir::East);
    let west = connected(s, Dir::West);
    let ns_empty = !north && !south;
    let ew_empty = !east && !west;
    if !west && ns_empty {
        s = state::with(s, "west", "side");
    }
    if !east && ns_empty {
        s = state::with(s, "east", "side");
    }
    if !north && ew_empty {
        s = state::with(s, "north", "side");
    }
    if !south && ew_empty {
        s = state::with(s, "south", "side");
    }
    s
}

fn wire_power(s: u32) -> i32 {
    if state::is(s, "minecraft:redstone_wire") {
        state::int(s, "power")
    } else {
        0
    }
}

fn incoming_wire_signal(level: &dyn Level, pos: Pos) -> i32 {
    let mut best = 0;
    for d in Dir::PLANE {
        let n = offset(pos, d);
        let ns = level.block(n);
        best = best.max(wire_power(ns));
        let above = offset(pos, Dir::Up);
        if is_conductor(ns) && !is_conductor(level.block(above)) {
            best = best.max(wire_power(level.block(offset(n, Dir::Up))));
        } else if !is_conductor(ns) {
            best = best.max(wire_power(level.block(offset(n, Dir::Down))));
        }
    }
    (best - 1).max(0)
}

fn block_signal(level: &dyn Level, pos: Pos) -> i32 {
    SHOULD_SIGNAL.with(|c| c.set(false));
    let s = best_neighbor_signal(level, pos);
    SHOULD_SIGNAL.with(|c| c.set(true));
    s
}

fn update_power_strength(level: &mut dyn Level, pos: Pos, state: u32) {
    let direct = block_signal(level, pos);
    let target = if direct == 15 {
        15
    } else {
        direct.max(incoming_wire_signal(level, pos))
    };
    let old = state::int(state, "power");
    if old == target {
        return;
    }
    let target = crate::plugin::current(pos, old, target);
    if old == target {
        return;
    }
    if level.block(pos) == state {
        set_block(
            level,
            pos,
            state::with_int(state, "power", target),
            flags::CLIENTS,
        );
    }
    let mut list = vec![pos];
    for d in Dir::ALL {
        list.push(offset(pos, d));
    }
    let wire = wire_id();
    for p in java_hash_order(list) {
        update_neighbors_at(level, p, wire);
    }
}

fn check_corner_change_at(level: &mut dyn Level, pos: Pos) {
    if state::is(level.block(pos), "minecraft:redstone_wire") {
        let wire = wire_id();
        update_neighbors_at(level, pos, wire);
        for d in Dir::ALL {
            update_neighbors_at(level, offset(pos, d), wire);
        }
    }
}

fn update_neighbors_of_neighboring_wires(level: &mut dyn Level, pos: Pos) {
    for d in Dir::PLANE {
        check_corner_change_at(level, offset(pos, d));
    }
    for d in Dir::PLANE {
        let target = offset(pos, d);
        if is_conductor(level.block(target)) {
            check_corner_change_at(level, offset(target, Dir::Up));
        } else {
            check_corner_change_at(level, offset(target, Dir::Down));
        }
    }
}

impl Behaviour for Wire {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, _default: u32) -> Option<u32> {
        Some(connection_state(level, cross_state(), ctx.pos))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        dir: Dir,
        _neighbor_pos: Pos,
        neighbor: u32,
    ) -> u32 {
        match dir {
            Dir::Down => {
                if can_survive_on(neighbor) {
                    s
                } else {
                    0
                }
            }
            Dir::Up => connection_state(level, s, pos),
            _ => {
                let side_conn = connecting_side(
                    level,
                    pos,
                    dir,
                    !is_conductor(level.block(offset(pos, Dir::Up))),
                );
                if (side_conn != "none") == connected(s, dir) && !is_cross(s) {
                    state::with(s, dir.name(), side_conn)
                } else {
                    let base = state::with(
                        cross_state(),
                        "power",
                        state::prop(s, "power").unwrap_or("0"),
                    );
                    connection_state(level, state::with(base, dir.name(), side_conn), pos)
                }
            }
        }
    }

    fn update_indirect_neighbour_shapes(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        fl: u32,
        limit: i32,
    ) {
        for d in Dir::PLANE {
            if !connected(s, d) {
                continue;
            }
            let side_pos = offset(pos, d);
            if state::is(level.block(side_pos), "minecraft:redstone_wire") {
                continue;
            }
            let down = offset(side_pos, Dir::Down);
            if state::is(level.block(down), "minecraft:redstone_wire") {
                let n = offset(down, d.opposite());
                let ns = level.block(n);
                neighbour_shape_changed(level, d.opposite(), down, n, ns, fl, limit);
            }
            let up = offset(side_pos, Dir::Up);
            if state::is(level.block(up), "minecraft:redstone_wire") {
                let n = offset(up, d.opposite());
                let ns = level.block(n);
                neighbour_shape_changed(level, d.opposite(), up, n, ns, fl, limit);
            }
        }
    }

    fn can_survive(&self, level: &dyn Level, _s: u32, pos: Pos) -> bool {
        let below = offset(pos, Dir::Down);
        can_survive_on(level.block(below))
    }

    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, old: u32, _moved: bool) {
        if block_id(old) == block_id(s) {
            return;
        }
        update_power_strength(level, pos, s);
        let wire = wire_id();
        for d in [Dir::Up, Dir::Down] {
            update_neighbors_at(level, offset(pos, d), wire);
        }
        update_neighbors_of_neighboring_wires(level, pos);
    }

    fn affect_neighbors_after_removal(&self, level: &mut dyn Level, s: u32, pos: Pos, moved: bool) {
        if moved {
            return;
        }
        let wire = wire_id();
        for d in Dir::ALL {
            update_neighbors_at(level, offset(pos, d), wire);
        }
        update_power_strength(level, pos, s);
        update_neighbors_of_neighboring_wires(level, pos);
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        if self.can_survive(level, s, pos) {
            update_power_strength(level, pos, s);
        } else {
            drop_resources(level, s, pos);
            remove_block(level, pos, false);
        }
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        should_signal()
    }

    fn direct_signal(&self, level: &dyn Level, s: u32, pos: Pos, dir: Dir) -> i32 {
        if should_signal() {
            self.signal(level, s, pos, dir)
        } else {
            0
        }
    }

    fn signal(&self, level: &dyn Level, s: u32, pos: Pos, dir: Dir) -> i32 {
        if !should_signal() || dir == Dir::Down {
            return 0;
        }
        let power = state::int(s, "power");
        if power == 0 {
            return 0;
        }
        if dir != Dir::Up && !connected(connection_state(level, s, pos), dir.opposite()) {
            0
        } else {
            power
        }
    }

    fn wire_connects(&self, _s: u32, _dir: Option<Dir>) -> bool {
        true
    }

    fn use_without_item(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if !ctx.may_build {
            return UseResult::Pass;
        }
        if !(is_cross(s) || is_dot(s)) {
            return UseResult::Pass;
        }
        let base = if is_cross(s) {
            default_of("minecraft:redstone_wire")
        } else {
            cross_state()
        };
        let base = state::with(base, "power", state::prop(s, "power").unwrap_or("0"));
        let new = connection_state(level, base, pos);
        if new == s {
            return UseResult::Pass;
        }
        set_block(level, pos, new, flags::ALL);
        let wire = wire_id();
        for d in Dir::PLANE {
            let rel = offset(pos, d);
            if connected(s, d) != connected(new, d) && is_conductor(level.block(rel)) {
                update_neighbors_except(level, rel, wire, d.opposite());
            }
        }
        UseResult::Success
    }
}
