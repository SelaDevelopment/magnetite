// Hopper minecarts pulling items from containers above and from item entities.

use crate::game::Game;
use magnetite_block::Dir;
use magnetite_block::redstone::container::Cont;
use magnetite_entity::{Aabb, Vec3, mth};
use magnetite_protocol::types::ItemStack;
use magnetite_world::ChunkPos;

// Adds as much of a stack as fits into slots, giving back what is left.
fn add_stack(slots: &mut [ItemStack], mut stack: ItemStack) -> ItemStack {
    for cur in slots.iter_mut() {
        if stack.count <= 0 {
            break;
        }
        if cur.count <= 0 {
            *cur = stack;
            return ItemStack::empty();
        }
        if cur.item == stack.item && cur.components == stack.components {
            let space = magnetite_data::items::max_stack_size(stack.item) - cur.count;
            let n = stack.count.min(space);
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

// Ids of the entities listed in the chunks around a box.
fn ids_near(game: &Game, area: &Aabb) -> Vec<i32> {
    let mut out = Vec::new();
    let (x0, x1) = (
        mth::floor(area.min.x - 2.0) >> 4,
        mth::floor(area.max.x + 2.0) >> 4,
    );
    let (z0, z1) = (
        mth::floor(area.min.z - 2.0) >> 4,
        mth::floor(area.max.z + 2.0) >> 4,
    );
    for cx in x0..=x1 {
        for cz in z0..=z1 {
            if let Some(cell) = game.chunks.get(&ChunkPos::new(cx, cz)) {
                // Safe because the commit phase runs while no stage touches chunks.
                out.extend_from_slice(&unsafe { cell.get() }.entities);
            }
        }
    }
    out
}

// A container entity like a chest minecart in a cell, picked at random like getEntityContainer.
fn entity_container(game: &mut Game, cell: [i32; 3], me: i32) -> Option<(i32, Vec<ItemStack>)> {
    let min = Vec3::new(cell[0] as f64, cell[1] as f64, cell[2] as f64);
    let area = Aabb::new(min, min + Vec3::new(1.0, 1.0, 1.0));
    let mut found = Vec::new();
    for id in ids_near(game, &area) {
        // Safe because entities do not tick during the commit phase.
        let Some(o) = (unsafe { game.entities.get_shared(id) }) else {
            continue;
        };
        if id != me && !o.removed && o.bbox().intersects(&area) && o.chest_items().is_some() {
            found.push(id);
        }
    }
    if found.is_empty() {
        return None;
    }
    let i = magnetite_entity::Rng::new(game.tick ^ me as u64).next_int(found.len() as i32);
    let id = found.swap_remove(i as usize);
    let o = game.entities.get_mut(id)?;
    crate::plugin_entity_ext::unpack(o, None);
    Some((id, o.chest_items()?.clone()))
}

// Takes one item from a slot list into the cart, like tryTakeInItemFromSlot.
fn take_one_from(items: &mut [ItemStack], from: &mut [ItemStack]) -> bool {
    for s in from.iter_mut() {
        if s.count <= 0 {
            continue;
        }
        let mut one = s.clone();
        one.count = 1;
        if add_stack(items, one).count <= 0 {
            s.count -= 1;
            if s.count <= 0 {
                *s = ItemStack::empty();
            }
            return true;
        }
    }
    false
}

// Item entities in an area until one is taken whole, like HopperBlockEntity.addItem.
fn take_items(game: &mut Game, area: &Aabb, items: &mut [ItemStack]) -> (bool, bool) {
    let mut hits = Vec::new();
    for id in ids_near(game, area) {
        // Safe because entities do not tick during the commit phase.
        let Some(o) = (unsafe { game.entities.get_shared(id) }) else {
            continue;
        };
        if let Some(i) = o.item()
            && !o.removed
            && i.stack.count > 0
            && o.bbox().intersects(area)
        {
            hits.push((id, i.stack.clone()));
        }
    }
    let mut changed = false;
    for (id, stack) in hits {
        let left = add_stack(items, stack.clone());
        if left.count <= 0 {
            game.remove_entity(id);
            return (true, true);
        }
        if left.count != stack.count {
            changed = true;
            if let Some(o) = game.entities.get_mut(id) {
                o.set_item_stack(left);
            }
        }
    }
    (false, changed)
}

/// One suction step of a hopper cart, like vanilla MinecartHopper suckInItems.
pub(crate) fn suck(game: &mut Game, cart: i32) {
    let Some(e) = game.entities.get_mut(cart) else {
        return;
    };
    if e.removed {
        return;
    }
    let pos = e.pos;
    let box_ = e.bbox();
    crate::plugin_entity_ext::unpack(e, None);
    let Some(mut items) = e.chest_items().cloned() else {
        return;
    };
    let above = [
        mth::floor(pos.x),
        mth::floor(pos.y + 0.5) + 1,
        mth::floor(pos.z),
    ];
    // A block container above gives one item, Some of None when it gave nothing.
    let block = game.with_level(|l| {
        let mut c = Cont::at(l, above)?;
        for slot in c.slots_for_face(Dir::Down) {
            let s = c.items[slot].clone();
            if s.count <= 0 || !c.can_take(slot, &s, Dir::Down) {
                continue;
            }
            let mut one = s;
            one.count = 1;
            let mut copy = items.clone();
            if add_stack(&mut copy, one).count > 0 {
                continue;
            }
            c.take_one(slot);
            c.store(l);
            return Some(Some(copy));
        }
        Some(None)
    });
    let mut changed = false;
    let mut done = false;
    match block {
        Some(Some(new)) => {
            items = new;
            changed = true;
            done = true;
        }
        Some(None) => {}
        None => {
            if let Some((id, mut from)) = entity_container(game, above, cart) {
                if take_one_from(&mut items, &mut from) {
                    if let Some(list) = game.entities.get_mut(id).and_then(|o| o.chest_items_mut())
                    {
                        *list = from;
                    }
                    changed = true;
                    done = true;
                }
            } else {
                // The hopper suction area above the cart.
                let area = Aabb::new(
                    Vec3::new(pos.x - 0.5, pos.y + 11.0 / 16.0, pos.z - 0.5),
                    Vec3::new(pos.x + 0.5, pos.y + 2.0, pos.z + 0.5),
                );
                let (whole, any) = take_items(game, &area, &mut items);
                changed |= any;
                done = whole;
            }
        }
    }
    if !done {
        let area = Aabb::new(
            Vec3::new(box_.min.x - 0.25, box_.min.y, box_.min.z - 0.25),
            Vec3::new(box_.max.x + 0.25, box_.max.y, box_.max.z + 0.25),
        );
        let (_, any) = take_items(game, &area, &mut items);
        changed |= any;
    }
    if changed
        && let Some(list) = game
            .entities
            .get_mut(cart)
            .and_then(|e| e.chest_items_mut())
    {
        *list = items;
    }
}
