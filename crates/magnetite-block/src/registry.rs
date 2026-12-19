use crate::behaviour::Behaviour;
use crate::level::{Dir, Level, Pos};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;

// Each area of block behaviour registers its blocks here.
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

/// Drops an item at a block.
pub fn pop_resource(level: &mut dyn Level, pos: Pos, item: ItemStack) {
    if item.count <= 0 || level.rule("block_drops") == 0 {
        return;
    }
    let jitter = |level: &mut dyn Level| level.next_double() * 0.5 - 0.25;
    let x = pos[0] as f64 + 0.5 + jitter(level);
    let y = pos[1] as f64 + 0.5 + jitter(level) - 0.125;
    let z = pos[2] as f64 + 0.5 + jitter(level);
    level.spawn_item([x, y, z], item);
}

/// Throws an item out of the face of a block.
pub(crate) fn pop_from_face(level: &mut dyn Level, pos: Pos, face: Dir, item: &ItemStack) {
    // Half the size of an item entity.
    const HALF: f64 = 0.125;
    if item.count <= 0 || level.rule("block_drops") == 0 {
        return;
    }
    let step = face.step().map(f64::from);
    let mut at = pos.map(|v| f64::from(v) + 0.5);
    for (v, s) in at.iter_mut().zip(step) {
        *v += if s == 0.0 {
            level.next_double() * 0.5 - 0.25
        } else {
            s * (0.5 + HALF)
        };
    }
    at[1] -= HALF;
    let sideways = |level: &mut dyn Level, s: f64| {
        if s == 0.0 {
            level.next_double() * 0.2 - 0.1
        } else {
            s * 0.1
        }
    };
    let x = sideways(level, step[0]);
    let y = if step[1] == 0.0 {
        level.next_double() * 0.1
    } else {
        step[1] * 0.1 + 0.1
    };
    let z = sideways(level, step[2]);
    let mut data = Compound::new();
    data.insert(
        "Item".into(),
        Tag::Compound(magnetite_entity::item_to_nbt(item)),
    );
    data.insert(
        "Motion".into(),
        Tag::List([x, y, z].map(Tag::Double).to_vec()),
    );
    data.insert("PickupDelay".into(), Tag::Short(10));
    level.spawn_entity("minecraft:item", at, data);
}
