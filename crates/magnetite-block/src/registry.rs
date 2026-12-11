use crate::behaviour::Behaviour;
use crate::level::{Level, Pos};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

// Each area of block behaviour registers its blocks here, the first match wins.
pub(crate) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    crate::redstone::lookup(name)
        .or_else(|| crate::ticking::lookup(name))
        .or_else(|| crate::blocks::lookup(name))
}

/// Items a block drops when broken without a tool.
pub fn drops(
    level: &mut dyn Level,
    state: u32,
    pos: Pos,
    be: Option<&BlockEntity>,
) -> Vec<ItemStack> {
    crate::loot::drops(level, state, pos, be, None)
}

/// Drops an item at a block like vanilla popResource.
pub fn pop_resource(level: &mut dyn Level, pos: Pos, item: ItemStack) {
    if item.count <= 0 {
        return;
    }
    let jitter = |level: &mut dyn Level| level.next_double() * 0.5 - 0.25;
    let x = pos[0] as f64 + 0.5 + jitter(level);
    let y = pos[1] as f64 + 0.5 + jitter(level) - 0.125;
    let z = pos[2] as f64 + 0.5 + jitter(level);
    level.spawn_item([x, y, z], item);
}
