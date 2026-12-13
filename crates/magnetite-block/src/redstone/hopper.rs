// Hoppers.

use super::container::Cont;
use super::has_neighbor_signal;
use crate::behaviour::{Behaviour, PlaceContext, UseAction, UseContext, UseResult};
use crate::container_loot::opened;
use crate::level::{Dir, EntityRef, Level, Pos, offset};
use crate::state;
use crate::update::set_block;
use magnetite_data::items::max_stack_size;
use magnetite_nbt::Tag;
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

struct Hopper;

static HOPPER: Hopper = Hopper;

pub(super) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    (name == "hopper").then_some(&HOPPER as &dyn Behaviour)
}

fn facing(s: u32) -> Dir {
    state::prop(s, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::Down)
}

fn cooldown(level: &dyn Level, pos: Pos) -> i32 {
    level
        .block_entity(pos)
        .and_then(|b| b.data.get("TransferCooldown"))
        .and_then(Tag::as_i64)
        .unwrap_or(-1) as i32
}

fn set_cooldown(level: &mut dyn Level, pos: Pos, value: i32) {
    if let Some(be) = level.block_entity_mut(pos) {
        be.data.insert("TransferCooldown".into(), Tag::Int(value));
    }
}

fn ticked_time(level: &dyn Level, pos: Pos) -> i64 {
    level
        .block_entity(pos)
        .and_then(|b| b.data.get("TickedGameTime"))
        .and_then(Tag::as_i64)
        .unwrap_or(0)
}

fn is_hopper_at(level: &dyn Level, pos: Pos) -> bool {
    level
        .block_entity(pos)
        .is_some_and(|b| b.kind == "minecraft:hopper")
}

/// Puts a stack into the container at a position, giving back what did not fit.
pub(super) fn insert(
    level: &mut dyn Level,
    from: Option<Pos>,
    target: Pos,
    stack: ItemStack,
    dir: Option<Dir>,
) -> ItemStack {
    let Some(mut c) = opened(level, target) else {
        return stack;
    };
    let was_empty = c.is_empty();
    let original = stack.count;
    let rest = c.add_item(stack, dir);
    let success = rest.count < original;
    c.store(level);
    if success && was_empty && c.kind == "minecraft:hopper" && cooldown(level, target) <= 8 {
        let skip = match from {
            Some(f)
                if is_hopper_at(level, f)
                    && ticked_time(level, target) >= ticked_time(level, f) =>
            {
                1
            }
            _ => 0,
        };
        set_cooldown(level, target, 8 - skip);
    }
    rest
}

// A container entity in a cell picked at random, like getEntityContainer.
fn entity_cont(level: &mut dyn Level, cell: Pos) -> Option<(i32, Vec<ItemStack>)> {
    let min = [cell[0] as f64, cell[1] as f64, cell[2] as f64];
    let mut all = level.container_entities_in_box(min, [min[0] + 1.0, min[1] + 1.0, min[2] + 1.0]);
    if all.is_empty() {
        return None;
    }
    let i = level.next_int(all.len() as i32) as usize;
    let found = all.swap_remove(i);
    (!level.unpack_container_entity(found.0)).then_some(found)
}

// Adds as much of a stack as fits into slots, giving back what is left.
fn add_to(slots: &mut [ItemStack], mut stack: ItemStack) -> ItemStack {
    for cur in slots.iter_mut() {
        if stack.count <= 0 {
            break;
        }
        if cur.count <= 0 {
            *cur = stack;
            return ItemStack::empty();
        }
        if cur.item == stack.item && cur.components == stack.components {
            let n = stack.count.min(max_stack_size(stack.item) - cur.count);
            if n > 0 {
                cur.count += n;
                stack.count -= n;
            }
        }
    }
    if stack.count <= 0 {
        ItemStack::empty()
    } else {
        stack
    }
}

/// Puts a stack into a container entity in a cell, none when there is no such entity.
pub(super) fn insert_into_entity(
    level: &mut dyn Level,
    cell: Pos,
    stack: ItemStack,
) -> Option<ItemStack> {
    let (id, mut items) = entity_cont(level, cell)?;
    let rest = add_to(&mut items, stack.clone());
    if rest.count < stack.count {
        level.set_container_entity(id, items);
    }
    Some(rest)
}

// Pushes one item from the hopper into a container entity in front of it.
fn eject_entity(level: &mut dyn Level, me: &mut Cont, target: Pos) -> bool {
    let Some((id, mut items)) = entity_cont(level, target) else {
        return false;
    };
    for slot in 0..me.size() {
        if me.items[slot].count <= 0 {
            continue;
        }
        let backup = me.items[slot].clone();
        let one = me.take_one(slot);
        if add_to(&mut items, one).count <= 0 {
            level.set_container_entity(id, items);
            return true;
        }
        me.items[slot] = backup;
    }
    false
}

// Pulls one item from a container entity above the hopper.
fn suck_entity(level: &mut dyn Level, me: &mut Cont, above: Pos) -> bool {
    let Some((id, mut items)) = entity_cont(level, above) else {
        return false;
    };
    for slot in 0..items.len() {
        if items[slot].count <= 0 {
            continue;
        }
        let mut one = items[slot].clone();
        one.count = 1;
        if me.add_item(one, None).count <= 0 {
            items[slot].count -= 1;
            if items[slot].count <= 0 {
                items[slot] = ItemStack::empty();
            }
            level.set_container_entity(id, items);
            return true;
        }
    }
    false
}

fn eject(level: &mut dyn Level, pos: Pos, me: &mut Cont, f: Dir) -> bool {
    let target = offset(pos, f);
    let Some(container) = opened(level, target) else {
        return eject_entity(level, me, target);
    };
    let dir = f.opposite();
    if container.is_full(dir) {
        return false;
    }
    drop(container);
    for slot in 0..me.size() {
        if me.items[slot].count <= 0 {
            continue;
        }
        let backup = me.items[slot].clone();
        let one = me.take_one(slot);
        let Some(one) = level.plugin_move_item(pos, target, true, &one) else {
            me.items[slot] = backup;
            continue;
        };
        let rest = insert(level, Some(pos), target, one, Some(dir));
        if rest.count <= 0 {
            return true;
        }
        me.items[slot] = backup;
    }
    false
}

fn full_hopper(me: &Cont) -> bool {
    me.items
        .iter()
        .all(|s| s.count > 0 && s.count >= max_stack_size(s.item))
}

fn suck_from_container(level: &mut dyn Level, me: &mut Cont, source: Pos) -> Option<bool> {
    let mut c = opened(level, source)?;
    for slot in c.slots_for_face(Dir::Down) {
        let item = c.items[slot].clone();
        if item.count <= 0 || !c.can_take(slot, &item, Dir::Down) {
            continue;
        }
        let one = c.take_one(slot);
        let below = offset(source, Dir::Down);
        let Some(one) = level.plugin_move_item(source, below, false, &one) else {
            c.items[slot] = item;
            continue;
        };
        let rest = me.add_item(one, None);
        if rest.count <= 0 {
            c.store(level);
            return Some(true);
        }
        c.items[slot] = item;
    }
    Some(false)
}

fn suck_aabb(pos: Pos) -> ([f64; 3], [f64; 3]) {
    let p = [pos[0] as f64, pos[1] as f64, pos[2] as f64];
    (
        [p[0], p[1] + 11.0 / 16.0, p[2]],
        [p[0] + 1.0, p[1] + 2.0, p[2] + 1.0],
    )
}

fn add_entity(level: &mut dyn Level, me: &mut Cont, id: i32, stack: ItemStack) -> bool {
    let rest = me.add_item(stack, None);
    if rest.count <= 0 {
        level.set_item_entity(id, None);
        true
    } else {
        level.set_item_entity(id, Some(rest));
        false
    }
}

fn suck_items(level: &mut dyn Level, pos: Pos, me: &mut Cont, only: Option<i32>) -> bool {
    let above = offset(pos, Dir::Up);
    if only.is_none() {
        if let Some(done) = suck_from_container(level, me, above) {
            return done;
        }
        if suck_entity(level, me, above) {
            return true;
        }
        let s = level.block(above);
        let blocked = magnetite_data::blocks::collision_boxes(s)
            .contains(&[0.0, 0.0, 0.0, 1.0, 1.0, 1.0])
            && !matches!(state::name(s), "minecraft:beehive" | "minecraft:bee_nest");
        if blocked {
            return false;
        }
    }
    let (min, max) = suck_aabb(pos);
    for (id, stack) in level.item_entities_in_box(min, max) {
        if only.is_some_and(|o| o != id) {
            continue;
        }
        if add_entity(level, me, id, stack) {
            return true;
        }
    }
    false
}

fn try_move_items(level: &mut dyn Level, pos: Pos, s: u32, only: Option<i32>) -> bool {
    if cooldown(level, pos) > 0 || !state::flag(s, "enabled") {
        return false;
    }
    let Some(mut me) = opened(level, pos) else {
        return false;
    };
    let mut changed = false;
    if !me.is_empty() {
        changed = eject(level, pos, &mut me, facing(s));
    }
    if !full_hopper(&me) {
        changed |= suck_items(level, pos, &mut me, only);
    }
    if changed {
        me.touch();
        me.store(level);
        set_cooldown(level, pos, 8);
    }
    changed
}

/// Ticks a hopper block entity once, called every game tick.
pub fn tick_hopper(level: &mut dyn Level, pos: Pos) {
    let s = level.block(pos);
    if !state::is(s, "minecraft:hopper") || level.block_entity(pos).is_none() {
        return;
    }
    let cd = cooldown(level, pos) - 1;
    let now = level.game_time();
    if let Some(be) = level.block_entity_mut(pos) {
        be.data.insert("TransferCooldown".into(), Tag::Int(cd));
        be.data.insert("TickedGameTime".into(), Tag::Long(now));
    }
    if cd <= 0 {
        set_cooldown(level, pos, 0);
        try_move_items(level, pos, s, None);
    }
}

impl Behaviour for Hopper {
    fn placement_state(&self, _level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let d = ctx.face.opposite();
        let f = if d.is_horizontal() { d } else { Dir::Down };
        Some(state::with_flag(
            state::with(default, "facing", f.name()),
            "enabled",
            true,
        ))
    }

    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, old: u32, _moved: bool) {
        if state::block_id(old) != state::block_id(s) {
            check_powered(level, pos, s);
        }
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        check_powered(level, pos, s);
    }

    fn use_without_item(
        &self,
        _level: &mut dyn Level,
        _s: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        ctx.actions.push(UseAction::OpenMenu { pos });
        UseResult::Success
    }

    fn is_entity_sensitive(&self, _s: u32) -> bool {
        true
    }

    fn entity_inside(&self, level: &mut dyn Level, s: u32, pos: Pos, e: &EntityRef) {
        if e.kind == "minecraft:item" {
            try_move_items(level, pos, s, Some(e.id));
        }
    }

    fn new_block_entity(&self, _s: u32) -> Option<BlockEntity> {
        let mut be = BlockEntity::new("minecraft:hopper");
        be.data.insert("Items".into(), Tag::List(Vec::new()));
        be.data.insert("TransferCooldown".into(), Tag::Int(-1));
        Some(be)
    }
}

fn check_powered(level: &mut dyn Level, pos: Pos, s: u32) {
    let should = !has_neighbor_signal(level, pos);
    if should != state::flag(s, "enabled") {
        set_block(level, pos, state::with_flag(s, "enabled", should), 2);
    }
}
