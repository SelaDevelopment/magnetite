// How a crafter hands out what it made.

use super::consumers::crafter_front;
use super::dispenser::{dispense_position, spawn_item_at};
use super::hopper::{insert, insert_into_entity};
use crate::asks::Holder;
use crate::container_loot::opened;
use crate::level::{Level, Pos, offset};
use magnetite_inventory::stack::{max_stack, with_count};
use magnetite_protocol::types::ItemStack;

/// Puts a stack into the container in front of a crafter and throws out the rest. True when something flew out.
pub fn crafter_eject(level: &mut dyn Level, pos: Pos, s: u32, stack: ItemStack) -> bool {
    let dir = crafter_front(s);
    let front = offset(pos, dir);
    let from = Holder::Block(pos);
    let mut rest = stack;
    if let Some(c) = opened(level, front) {
        let asked = level.plugin_move_item(from, Holder::Block(front), true, &rest);
        if let Some(item) = asked {
            rest = item;
            let side = Some(dir.opposite());
            if c.kind == "minecraft:composter" {
                // A composter takes one item.
                let left = insert(level, Some(pos), front, with_count(&rest, 1), side);
                rest.count -= i32::from(left.count <= 0);
            } else if c.kind == "minecraft:crafter" || rest.count > max_stack(&rest) {
                while rest.count > 0 {
                    let left = insert(level, Some(pos), front, with_count(&rest, 1), side);
                    if left.count > 0 {
                        break;
                    }
                    rest.count -= 1;
                }
            } else {
                rest = insert(level, Some(pos), front, rest, side);
            }
        }
    } else if let Some(left) = insert_into_entity(level, from, front, rest.clone()) {
        rest = left;
    }
    if rest.count <= 0 {
        return false;
    }
    let at = dispense_position(pos, dir, 0.7, [0.0; 3]);
    spawn_item_at(level, rest, 6, dir, at);
    true
}
