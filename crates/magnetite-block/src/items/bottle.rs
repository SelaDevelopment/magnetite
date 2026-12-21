// Water from bottles on blocks.

use super::{consume_held, refused};
use crate::behaviour::{UseAction, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, center, flags};
use crate::state::default_of;
use crate::update::set_block;
use magnetite_protocol::types::{ItemStack, Particle, ParticleOptions, VarInt};

/// True for a stack holding a potion of water.
pub(crate) fn holds_water(item: &ItemStack) -> bool {
    let water = magnetite_data::registries::POTION.id("minecraft:water");
    let potion = magnetite_entity::item_info::potion_contents(item).potion;
    potion.is_some() && potion == water.map(|w| VarInt(w as i32))
}

/// True for dirt that water turns into mud.
pub(crate) fn turns_to_mud(state: u32) -> bool {
    crate::ticking::in_tag(state, "minecraft:convertible_to_mud")
}

/// Splashes over a block.
pub(crate) fn splash(level: &mut dyn Level, pos: Pos) {
    let kind = magnetite_data::registries::PARTICLE_TYPE.id("minecraft:splash");
    let drop = Particle {
        kind: kind.unwrap_or(0) as i32,
        options: ParticleOptions::None,
    };
    for _ in 0..5 {
        let at = [
            f64::from(pos[0]) + level.next_double(),
            f64::from(pos[1]) + 1.0,
            f64::from(pos[2]) + level.next_double(),
        ];
        level.particles(drop.clone(), at, 1, [0.0; 3], 1.0);
    }
}

/// Pours a water bottle over a block.
pub(super) fn pour(level: &mut dyn Level, state: u32, pos: Pos, ctx: &mut UseContext) -> UseResult {
    if ctx.face == Dir::Down || !turns_to_mud(state) || !holds_water(&ctx.item) {
        return UseResult::Pass;
    }
    let mud = default_of("minecraft:mud");
    if crate::plugin::player_change_block(ctx.player, pos, mud) {
        ctx.actions.push(UseAction::Resync);
        return UseResult::Pass;
    }
    if refused(level, ctx, pos, pos, mud) {
        return UseResult::Fail;
    }
    level.sound(center(pos), "minecraft:entity.generic.splash", 1.0, 1.0);
    consume_held(ctx, 1);
    splash(level, pos);
    level.sound(center(pos), "minecraft:item.bottle.empty", 1.0, 1.0);
    crate::game_event(level, crate::GameEvent::FluidPlace, pos, None, None);
    set_block(level, pos, mud, flags::ALL);
    UseResult::Success
}
