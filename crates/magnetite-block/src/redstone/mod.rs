// Redstone components and power.

use crate::behaviour::{Behaviour, behaviour};
use crate::level::{Dir, Level, Pos, offset};
use crate::state;

mod consumers;
pub mod container;
mod data;
mod diode;
mod dispenser;
mod hopper;
mod observer;
mod piston;
pub(crate) mod rail;
mod sculk;
mod sources;
mod torch;
mod wire;

#[cfg(test)]
mod dispense_tests;
#[cfg(test)]
mod event_tests;
#[cfg(test)]
mod finish_tests;
#[cfg(test)]
mod parity;
#[cfg(test)]
mod sculk_tests;
#[cfg(test)]
pub(crate) mod testlevel;
#[cfg(test)]
mod tests;

pub use consumers::{
    crafter_front, crafter_signal, crafter_start_crafting, prime_tnt, ring_bell, set_crafter_hook,
    step_on_ore, tnt_exploded,
};
pub use data::{Push, instrument, push_reaction};
pub use hopper::tick_hopper;
pub use piston::{Resolver, is_pushable};
pub use sculk::step_on as sculk_step_on;
pub(crate) use sculk::{hear as sculk_hear, tick_listener as sculk_tick};
pub use sources::{
    disarm_tripwire, explosion_hit, lightning_rod_struck, pull_lever, trapped_chest_signal,
    trapped_chest_viewers_changed, tripwire_entity_changed,
};

/// Scheduled tick priorities like vanilla TickPriority.
pub mod priority {
    /// Runs first.
    pub const EXTREMELY_HIGH: i8 = -3;
    /// Very early.
    pub const VERY_HIGH: i8 = -2;
    /// Early.
    pub const HIGH: i8 = -1;
    /// Default.
    pub const NORMAL: i8 = 0;
}

pub(crate) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    wire::lookup(n)
        .or_else(|| torch::lookup(n))
        .or_else(|| diode::lookup(n))
        .or_else(|| sources::lookup(n))
        .or_else(|| observer::lookup(n))
        .or_else(|| consumers::lookup(n))
        .or_else(|| rail::lookup(n))
        .or_else(|| piston::lookup(n))
        .or_else(|| dispenser::lookup(n))
        .or_else(|| hopper::lookup(n))
        .or_else(|| sculk::lookup(n))
}

/// Ticks a redstone block entity such as a hopper or a moving piston, true when handled.
pub fn tick_block_entity(level: &mut dyn Level, pos: Pos, kind: &str) -> bool {
    match kind {
        "minecraft:hopper" => hopper::tick_hopper(level, pos),
        "minecraft:piston" => piston::tick_moving(level, pos),
        "minecraft:daylight_detector" => sources::tick_daylight(level, pos),
        "minecraft:crafter" => consumers::tick_crafter(level, pos),
        _ => return crate::sculk::tick_block_entity(level, pos, kind),
    }
    true
}

/// True when the state conducts redstone power like vanilla isRedstoneConductor.
pub fn is_conductor(state: u32) -> bool {
    magnetite_data::block_data::is_redstone_conductor(state)
}

/// Strong power a block receives from all sides, like vanilla getDirectSignalTo.
pub fn direct_signal_to(level: &dyn Level, pos: Pos) -> i32 {
    let mut best = 0;
    for dir in Dir::ALL {
        let npos = offset(pos, dir);
        let n = level.block(npos);
        best = best.max(behaviour(n).direct_signal(level, n, npos, dir));
        if best >= 15 {
            break;
        }
    }
    best
}

/// Power coming from the block next to pos in a direction, like vanilla getSignal.
pub fn signal(level: &dyn Level, pos: Pos, dir: Dir) -> i32 {
    let state = level.block(pos);
    let own = behaviour(state).signal(level, state, pos, dir);
    if is_conductor(state) {
        own.max(direct_signal_to(level, pos))
    } else {
        own
    }
}

/// True when the position receives power from the neighbour in a direction.
pub fn has_signal(level: &dyn Level, pos: Pos, dir: Dir) -> bool {
    signal(level, pos, dir) > 0
}

/// True when any neighbour powers the position.
pub fn has_neighbor_signal(level: &dyn Level, pos: Pos) -> bool {
    Dir::ALL
        .into_iter()
        .any(|dir| signal(level, offset(pos, dir), dir) > 0)
}

/// Strongest power from any neighbour.
pub fn best_neighbor_signal(level: &dyn Level, pos: Pos) -> i32 {
    let mut best = 0;
    for dir in Dir::ALL {
        best = best.max(signal(level, offset(pos, dir), dir));
        if best >= 15 {
            return 15;
        }
    }
    best
}

/// Strong signal of a block towards a direction, like vanilla getDirectSignal.
pub fn direct_signal(level: &dyn Level, pos: Pos, dir: Dir) -> i32 {
    let state = level.block(pos);
    behaviour(state).direct_signal(level, state, pos, dir)
}

/// True for repeaters and comparators.
pub fn is_diode(state: u32) -> bool {
    matches!(
        state::name(state),
        "minecraft:repeater" | "minecraft:comparator"
    )
}

/// Signal used by repeater and comparator side inputs, like vanilla getControlInputSignal.
pub fn control_input_signal(level: &dyn Level, pos: Pos, dir: Dir, only_diodes: bool) -> i32 {
    let s = level.block(pos);
    if only_diodes {
        if is_diode(s) {
            direct_signal(level, pos, dir)
        } else {
            0
        }
    } else if state::is(s, "minecraft:redstone_block") {
        15
    } else if state::is(s, "minecraft:redstone_wire") {
        state::int(s, "power")
    } else if behaviour(s).is_signal_source(s) {
        direct_signal(level, pos, dir)
    } else {
        0
    }
}

/// True when a face of the state covers the square from lo to hi of the face, in sixteenths.
pub fn face_covers(state: u32, dir: Dir, lo: f64, hi: f64) -> bool {
    let boxes = magnetite_data::blocks::collision_boxes(state);
    let (a1, a2) = match dir {
        Dir::Down | Dir::Up => (0, 2),
        Dir::North | Dir::South => (0, 1),
        Dir::West | Dir::East => (1, 2),
    };
    let axis = match dir {
        Dir::Down | Dir::Up => 1,
        Dir::North | Dir::South => 2,
        Dir::West | Dir::East => 0,
    };
    let positive = matches!(dir, Dir::Up | Dir::South | Dir::East);
    let on_face = |b: &[f64; 6]| {
        if positive {
            b[axis + 3] >= 1.0
        } else {
            b[axis] <= 0.0
        }
    };
    let touching: Vec<&[f64; 6]> = boxes.iter().filter(|b| on_face(b)).collect();
    if touching.is_empty() {
        return false;
    }
    let covers =
        |b: &[f64; 6], u: f64, v: f64| b[a1] <= u && u <= b[a1 + 3] && b[a2] <= v && v <= b[a2 + 3];
    if touching
        .iter()
        .any(|b| b[a1] <= lo && b[a2] <= lo && b[a1 + 3] >= hi && b[a2 + 3] >= hi)
    {
        return true;
    }
    if touching.len() < 2 {
        return false;
    }
    let steps = ((hi - lo) * 16.0).round() as i32;
    for i in 0..steps {
        for j in 0..steps {
            let u = lo + (i as f64 + 0.5) / 16.0;
            let v = lo + (j as f64 + 0.5) / 16.0;
            if !touching.iter().any(|b| covers(b, u, v)) {
                return false;
            }
        }
    }
    true
}

/// True when the face of the block at a position is a full square, like vanilla isFaceSturdy.
pub fn face_sturdy(level: &dyn Level, pos: Pos, dir: Dir) -> bool {
    face_covers(level.block(pos), dir, 0.0, 1.0)
}

/// True when the face holds a rigid support, the middle twelve sixteenths.
pub fn face_rigid(level: &dyn Level, pos: Pos, dir: Dir) -> bool {
    face_covers(level.block(pos), dir, 0.125, 0.875)
}

/// True when the face holds a center support, the middle two sixteenths.
pub fn face_center(level: &dyn Level, pos: Pos, dir: Dir) -> bool {
    face_covers(level.block(pos), dir, 0.4375, 0.5625)
}

// Position order of a Java hash set of block positions, bucket by bucket.
pub(crate) fn java_hash_order(mut list: Vec<Pos>) -> Vec<Pos> {
    let bucket = |p: &Pos| {
        let h = p[1]
            .wrapping_add(p[2].wrapping_mul(31))
            .wrapping_mul(31)
            .wrapping_add(p[0]);
        let spread = h ^ ((h as u32) >> 16) as i32;
        (spread & 15) as usize
    };
    list.sort_by_key(bucket);
    list
}

/// Comparator output of a block read from a direction pointing back at the comparator.
pub fn analog_output_toward(level: &dyn Level, s: u32, pos: Pos, from: Dir) -> Option<i32> {
    if crate::blocks::util_is_shelf(s) {
        return Some(crate::blocks::shelf_signal(level, s, pos, from));
    }
    analog_output(level, s, pos)
}

/// Comparator output of a block, from its behaviour or the generic block rules.
pub fn analog_output(level: &dyn Level, s: u32, pos: Pos) -> Option<i32> {
    if crate::blocks::util_is_shelf(s) {
        let f = state::prop(s, "facing")
            .and_then(Dir::from_name)
            .unwrap_or(Dir::North);
        return Some(crate::blocks::shelf_signal(level, s, pos, f.opposite()));
    }
    if let Some(v) = behaviour(s).analog_output(level, s, pos) {
        return Some(v);
    }
    if let Some(kind) = magnetite_data::block_data::block_entity(s)
        && container::container_size(kind).is_some()
    {
        return container::comparator_signal(level, pos);
    }
    match state::name(s) {
        "minecraft:composter" => Some(state::int(s, "level")),
        "minecraft:cake" => Some((7 - state::int(s, "bites")) * 2),
        "minecraft:water_cauldron" | "minecraft:powder_snow_cauldron" => {
            Some(state::int(s, "level"))
        }
        "minecraft:lava_cauldron" => Some(3),
        "minecraft:end_portal_frame" => Some(if state::flag(s, "eye") { 15 } else { 0 }),
        "minecraft:respawn_anchor" => {
            Some((state::int(s, "charges") as f32 / 4.0 * 15.0).floor() as i32)
        }
        "minecraft:beehive" | "minecraft:bee_nest" => Some(state::int(s, "honey_level")),
        _ => None,
    }
}

/// True when the block handles its own block events, so a failed event is not sent to clients.
pub fn owns_events(s: u32) -> bool {
    matches!(
        state::name(s),
        "minecraft:piston" | "minecraft:sticky_piston" | "minecraft:note_block"
    )
}
