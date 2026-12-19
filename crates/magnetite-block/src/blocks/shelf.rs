// Shelf side chains and hotbar swaps.

use super::util::in_tag;
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, block_id};
use magnetite_entity::{item_from_nbt, item_to_nbt};
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;

const MAX_CHAIN: usize = 3;

fn facing(s: u32) -> Dir {
    state::prop(s, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

fn part(s: u32) -> &'static str {
    state::prop(s, "side_chain").unwrap_or("unconnected")
}

// Powered wooden shelves join chains.
fn connectable(s: u32) -> bool {
    in_tag(s, "minecraft:wooden_shelves") && state::flag(s, "powered")
}

fn connected_right(p: &str) -> &'static str {
    match p {
        "unconnected" | "left" => "left",
        _ => "center",
    }
}

fn connected_left(p: &str) -> &'static str {
    match p {
        "unconnected" | "right" => "right",
        _ => "center",
    }
}

fn disconnected_right(p: &str) -> &'static str {
    match p {
        "unconnected" | "left" => "unconnected",
        _ => "right",
    }
}

fn disconnected_left(p: &str) -> &'static str {
    match p {
        "unconnected" | "right" => "unconnected",
        _ => "left",
    }
}

// The chain part of a shelf facing the same way.
fn neighbor(level: &dyn Level, pos: Pos, f: Dir) -> Option<&'static str> {
    let s = level.block(pos);
    (connectable(s) && facing(s) == f).then(|| part(s))
}

fn step(pos: Pos, dir: Dir, n: i32) -> Pos {
    let d = dir.step();
    [pos[0] + d[0] * n, pos[1] + d[1] * n, pos[2] + d[2] * n]
}

fn set_part(level: &mut dyn Level, pos: Pos, p: &str) {
    let s = level.block(pos);
    if part(s) != p {
        crate::update::set_block(level, pos, state::with(s, "side_chain", p), 3);
    }
}

/// Shelves chained to one.
pub fn connected(level: &dyn Level, pos: Pos) -> Vec<Pos> {
    let s = level.block(pos);
    if !connectable(s) {
        return Vec::new();
    }
    let f = facing(s);
    let mut out = vec![pos];
    for (dir, end, front) in [
        (f.clockwise(), "left", true),
        (f.counter_clockwise(), "right", false),
    ] {
        for n in 1..MAX_CHAIN as i32 {
            let at = step(pos, dir, n);
            let Some(p) = neighbor(level, at, f) else {
                break;
            };
            if p == "center" || p == end {
                if front {
                    out.insert(0, at);
                } else {
                    out.push(at);
                }
            }
            if p != "center" {
                break;
            }
        }
    }
    out
}

/// Joins a newly powered shelf with its neighbours.
pub fn powering_up(level: &mut dyn Level, pos: Pos, s: u32, old: u32) {
    if !connectable(s) {
        return;
    }
    let was = connectable(old) && part(old) != "unconnected";
    if part(s) != "unconnected" || was {
        return;
    }
    let f = facing(s);
    let (lp, rp) = (
        offset(pos, f.clockwise()),
        offset(pos, f.counter_clockwise()),
    );
    let left = neighbor(level, lp, f).map_or(0, |_| connected(level, lp).len());
    let right = neighbor(level, rp, f).map_or(0, |_| connected(level, rp).len());
    let mut me = "unconnected";
    let mut len = 1;
    if left > 0 && len + left <= MAX_CHAIN {
        me = connected_left(me);
        if let Some(p) = neighbor(level, lp, f) {
            set_part(level, lp, connected_right(p));
        }
        len += left;
    }
    if right > 0 && len + right <= MAX_CHAIN {
        me = connected_right(me);
        if let Some(p) = neighbor(level, rp, f) {
            set_part(level, rp, connected_left(p));
        }
    }
    set_part(level, pos, me);
}

/// Unhooks the neighbours of a shelf that lost power or went away.
pub fn powering_down(level: &mut dyn Level, pos: Pos, s: u32) {
    let f = facing(s);
    let (lp, rp) = (
        offset(pos, f.clockwise()),
        offset(pos, f.counter_clockwise()),
    );
    if let Some(p) = neighbor(level, lp, f) {
        set_part(level, lp, disconnected_right(p));
    }
    if let Some(p) = neighbor(level, rp, f) {
        set_part(level, rp, disconnected_left(p));
    }
}

fn read(level: &dyn Level, pos: Pos) -> [ItemStack; 3] {
    let mut out: [ItemStack; 3] = Default::default();
    if let Some(Tag::List(l)) = level.block_entity(pos).and_then(|b| b.data.get("Items")) {
        for c in l.iter().filter_map(Tag::as_compound) {
            let slot = c.get("Slot").and_then(Tag::as_i64).unwrap_or(-1);
            if (0..3).contains(&slot)
                && let Some(s) = item_from_nbt(c)
            {
                out[slot as usize] = s;
            }
        }
    }
    out
}

fn write(level: &mut dyn Level, pos: Pos, items: &[ItemStack; 3]) {
    let Some(be) = level.block_entity_mut(pos) else {
        return;
    };
    let list = items
        .iter()
        .enumerate()
        .filter(|(_, s)| s.count > 0)
        .map(|(i, s)| {
            let mut c = item_to_nbt(s);
            c.insert("Slot".into(), Tag::Byte(i as i8));
            Tag::Compound(c)
        })
        .collect();
    be.data.insert("Items".into(), Tag::List(list));
    let id = block_id(level.block(pos));
    crate::update::update_neighbour_for_output_signal(level, pos, id);
}

/// True when a swap with a hotbar of these filled slots would move an item.
pub(super) fn would_swap(level: &dyn Level, pos: Pos, hotbar: u16) -> bool {
    let chain = connected(level, pos);
    let first = 9 - chain.len() * 3;
    let held = (first..9).any(|i| hotbar & (1 << i) != 0);
    held || chain
        .iter()
        .any(|&p| read(level, p).iter().any(|s| s.count > 0))
}

/// Swaps a powered shelf chain with the end of the hotbar.
pub fn swap_hotbar(level: &mut dyn Level, pos: Pos, hotbar: &mut [ItemStack]) -> bool {
    let chain = connected(level, pos);
    let mut any = false;
    for (i, &p) in chain.iter().enumerate() {
        if level.block_entity(p).is_none() {
            continue;
        }
        let mut items = read(level, p);
        for (slot, item) in items.iter_mut().enumerate() {
            let inv = 9 - (chain.len() - i) * 3 + slot;
            let Some(h) = hotbar.get_mut(inv) else {
                continue;
            };
            if h.count > 0 || item.count > 0 {
                std::mem::swap(h, item);
                any = true;
            }
        }
        write(level, p, &items);
        let shown = level.block(p);
        crate::game_event(
            level,
            crate::GameEvent::EntityInteract,
            p,
            None,
            Some(shown),
        );
    }
    if any {
        let c = [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + 0.5,
            pos[2] as f64 + 0.5,
        ];
        level.sound(c, "minecraft:block.shelf.multi_swap", 1.0, 1.0);
    }
    any
}

/// Comparator output of a shelf read from a direction.
pub fn signal(level: &dyn Level, s: u32, pos: Pos, from: Dir) -> i32 {
    if from != facing(s).opposite() {
        return 0;
    }
    read(level, pos)
        .iter()
        .enumerate()
        .map(|(i, it)| i32::from(it.count > 0) << i)
        .sum()
}
