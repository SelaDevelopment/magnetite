// Helpers for the plain blocks, tags, support shapes, water and sounds.

use crate::level::{Dir, Level, Pos, flags};
use crate::state::{self, block_id, name};
use magnetite_data::blocks::collision_boxes;
use magnetite_data::registries::{BLOCK, FLUID, ITEM};
use magnetite_protocol::types::ItemStack;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

fn tag_set(tag: &str) -> &'static [bool] {
    static CACHE: OnceLock<RwLock<HashMap<String, &'static [bool]>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(s) = cache.read().ok().and_then(|c| c.get(tag).copied()) {
        return s;
    }
    let mut set = vec![false; BLOCK.len()];
    let ids = magnetite_data::network::tags()
        .get("minecraft:block")
        .and_then(|t| t.get(tag));
    for &i in ids.map_or(&[][..], |v| v.as_slice()) {
        if let Some(slot) = set.get_mut(i as usize) {
            *slot = true;
        }
    }
    let leaked: &'static [bool] = Vec::leak(set);
    if let Ok(mut c) = cache.write() {
        c.insert(tag.to_string(), leaked);
    }
    leaked
}

/// True when the block of a state is in a block tag, given with its namespace.
pub fn in_tag(state: u32, tag: &str) -> bool {
    tag_set(tag)
        .get(block_id(state) as usize)
        .copied()
        .unwrap_or(false)
}

/// Block name without the namespace.
pub fn short(state: u32) -> &'static str {
    let n = name(state);
    n.strip_prefix("minecraft:").unwrap_or(n)
}

/// True when the state belongs to one of the named blocks, given without a namespace.
pub fn is_any(state: u32, names: &[&str]) -> bool {
    names.contains(&short(state))
}

/// True when two states belong to the same block.
pub fn same_block(a: u32, b: u32) -> bool {
    state::info(a).first_state == state::info(b).first_state
}

/// Direction held by a property, none when missing.
pub fn dir_prop(state: u32, key: &str) -> Option<Dir> {
    state::prop(state, key).and_then(Dir::from_name)
}

/// The state with a direction property set.
pub fn with_dir(state: u32, key: &str, dir: Dir) -> u32 {
    state::with(state, key, dir.name())
}

/// Facing property of the state, north when missing.
pub fn facing(state: u32) -> Dir {
    dir_prop(state, "facing").unwrap_or(Dir::North)
}

/// Flips a boolean property.
pub fn cycle(state: u32, key: &str) -> u32 {
    state::with_flag(state, key, !state::flag(state, key))
}

// Support shapes.

fn rects(state: u32, dir: Dir) -> Vec<[f64; 4]> {
    let plane = match dir {
        Dir::Up | Dir::South | Dir::East => 0.999_999_9,
        _ => 1.0e-7,
    };
    let mut out = Vec::new();
    for b in collision_boxes(state) {
        let (lo, hi, rect) = match dir {
            Dir::Down | Dir::Up => (b[1], b[4], [b[0], b[2], b[3], b[5]]),
            Dir::North | Dir::South => (b[2], b[5], [b[0], b[1], b[3], b[4]]),
            Dir::West | Dir::East => (b[0], b[3], [b[2], b[1], b[5], b[4]]),
        };
        if lo <= plane && hi > plane {
            out.push(rect);
        }
    }
    out
}

// True when the rectangles cover a part of the face, in sixteenths.
fn covers(rects: &[[f64; 4]], x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
    for i in x0..x1 {
        for j in y0..y1 {
            let (cx, cy) = ((i as f64 + 0.5) / 16.0, (j as f64 + 0.5) / 16.0);
            if !rects
                .iter()
                .any(|r| cx > r[0] && cx < r[2] && cy > r[1] && cy < r[3])
            {
                return false;
            }
        }
    }
    true
}

// Support shape overrides, some blocks hold more or less than they collide with.
fn support_override(state: u32) -> Option<bool> {
    match short(state) {
        "mud" | "soul_sand" => Some(true),
        "snow" => (state::int(state, "layers") == 8).then_some(true),
        _ if in_tag(state, "minecraft:leaves") => Some(false),
        _ if in_tag(state, "minecraft:fence_gates") => {
            Some(false).filter(|_| state::flag(state, "open"))
        }
        _ => None,
    }
}

/// True when a face is completely covered, like vanilla isFaceSturdy with full support.
pub fn face_sturdy(state: u32, dir: Dir) -> bool {
    if let Some(v) = support_override(state) {
        return v;
    }
    covers(&rects(state, dir), 0, 0, 16, 16)
}

/// True when the middle of a face is covered, like the center support type.
pub fn face_center(state: u32, dir: Dir) -> bool {
    if dir == Dir::Down && in_tag(state, "minecraft:unstable_bottom_center") {
        return false;
    }
    if let Some(v) = support_override(state) {
        return v;
    }
    covers(&rects(state, dir), 7, 7, 9, 9)
}

/// True when a part of the collision footprint on a face is covered, in sixteenths.
pub fn face_covers_part(state: u32, dir: Dir, x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
    covers(&rects(state, dir), x0, y0, x1, y1)
}

/// Face of the block at a position is completely covered.
pub fn sturdy_at(level: &dyn Level, pos: Pos, dir: Dir) -> bool {
    face_sturdy(level.block(pos), dir)
}

/// Block at a position can carry a thin block like a torch from a side.
pub fn can_support_center(level: &dyn Level, at: Pos, dir: Dir) -> bool {
    face_center(level.block(at), dir)
}

/// True when the collision shape is exactly one full block.
pub fn full_collision(state: u32) -> bool {
    collision_boxes(state) == [[0.0, 0.0, 0.0, 1.0, 1.0, 1.0]]
}

/// Vanilla isExceptionForConnection, blocks that never connect to fences and bars.
pub fn connection_exception(state: u32) -> bool {
    in_tag(state, "minecraft:leaves")
        || is_any(
            state,
            &[
                "barrier",
                "carved_pumpkin",
                "jack_o_lantern",
                "melon",
                "pumpkin",
            ],
        )
        || in_tag(state, "minecraft:shulker_boxes")
}

// Fluids.

/// True when the state holds a water source, like a waterlogged block or still water.
pub fn is_water_source(state: u32) -> bool {
    magnetite_data::blocks::fluid(state) == magnetite_data::blocks::Fluid::Water
        && (!state::is(state, "minecraft:water") || state::int(state, "level") == 0)
}

/// True when the position holds a water source.
pub fn water_at(level: &dyn Level, pos: Pos) -> bool {
    is_water_source(level.block(pos))
}

/// Schedules a water tick like a waterlogged block does when it updates.
pub fn schedule_water(level: &mut dyn Level, pos: Pos) {
    let id = FLUID.id("minecraft:water").unwrap_or(0);
    level.schedule_fluid_tick(pos, id, 5);
}

/// Schedules the water tick when the state is waterlogged.
pub fn keep_water(level: &mut dyn Level, state: u32, pos: Pos) {
    if state::flag(state, "waterlogged") {
        schedule_water(level, pos);
    }
}

/// The state with waterlogged set from the fluid at the position.
pub fn waterlog_from(level: &dyn Level, pos: Pos, state: u32) -> u32 {
    if state::has(state, "waterlogged") {
        state::with_flag(state, "waterlogged", water_at(level, pos))
    } else {
        state
    }
}

// Items, sounds and edits.

/// Item stack by item name with a count.
pub fn stack(name: &str, count: i32) -> ItemStack {
    ItemStack::new(ITEM.id(name).unwrap_or(0) as i32, count)
}

/// Item registry name of a stack.
pub fn item_name(item: &ItemStack) -> &'static str {
    if item.count <= 0 {
        return "minecraft:air";
    }
    ITEM.name(item.item as u32).unwrap_or("minecraft:air")
}

/// True when the stack is the named item.
pub fn item_is(item: &ItemStack, name: &str) -> bool {
    item_name(item) == name
}

/// Plays a sound at the middle of a block.
pub fn play(level: &mut dyn Level, pos: Pos, sound: &str, volume: f32, pitch: f32) {
    level.sound(
        [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + 0.5,
            pos[2] as f64 + 0.5,
        ],
        sound,
        volume,
        pitch,
    );
}

/// Plays a sound with the pitch of vanilla doors and gates, from 0.9 to 1.0.
pub fn play_varied(level: &mut dyn Level, pos: Pos, sound: &str) {
    let pitch = level.next_float() * 0.1 + 0.9;
    play(level, pos, sound, 1.0, pitch);
}

/// Sets a block with neighbour and client updates, like setBlockAndUpdate.
pub fn set(level: &mut dyn Level, pos: Pos, state: u32) -> bool {
    crate::update::set_block(level, pos, state, flags::ALL)
}

/// Sets a block with client updates only, flag 2 in vanilla.
pub fn set_quiet(level: &mut dyn Level, pos: Pos, state: u32) -> bool {
    crate::update::set_block(level, pos, state, flags::CLIENTS)
}

/// Default state of a block by name.
pub fn block_default(n: &str) -> u32 {
    state::default_of(n)
}
