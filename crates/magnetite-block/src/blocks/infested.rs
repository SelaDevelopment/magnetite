// Infested blocks let a silverfish out when they break, like InfestedBlock spawnAfterBreak.

use crate::level::{Level, Pos};
use magnetite_nbt::Compound;
use magnetite_protocol::types::{ItemStack, Particle, ParticleOptions};

// True when an enchantment of the tool keeps the silverfish in, via prevents_infested_spawns.
fn keeps_silverfish_in(tool: &ItemStack) -> bool {
    let Some(reg) = magnetite_data::network::registry("minecraft:enchantment") else {
        return false;
    };
    magnetite_entity::item_info::enchantments(tool)
        .iter()
        .filter_map(|(name, _)| reg.id_of(&format!("minecraft:{name}")))
        .any(|id| {
            crate::items::stack::in_tag(
                "minecraft:enchantment",
                "minecraft:prevents_infested_spawns",
                id as i32,
            )
        })
}

/// Lets the silverfish out of a broken infested block like spawnAfterBreak. Mobs pass no tool.
pub fn spawn_after_break(level: &mut dyn Level, state: u32, pos: Pos, tool: &ItemStack) {
    if !magnetite_entity::mob::grief::is_infested(state)
        || level.rule("block_drops") == 0
        || keeps_silverfish_in(tool)
    {
        return;
    }
    let at = [
        f64::from(pos[0]) + 0.5,
        f64::from(pos[1]),
        f64::from(pos[2]) + 0.5,
    ];
    level.spawn_entity("minecraft:silverfish", at, Compound::new());
    // The spawn smoke of spawnAnim around the box of the new silverfish.
    let poof = Particle::named("minecraft:poof", ParticleOptions::None);
    level.particles(
        poof,
        [at[0], at[1] + 0.15, at[2]],
        20,
        [0.2, 0.15, 0.2],
        0.02,
    );
}
