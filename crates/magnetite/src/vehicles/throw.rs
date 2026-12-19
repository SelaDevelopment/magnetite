// Items used in the air.

use super::interact::{consume_one, drop_leashes, use_boat};
use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use magnetite_entity::{
    Effect, NEUTRAL, PLAYERS, Vec3, entity_rng, mth, new_firework, sound_packet, throw_potion,
};
use magnetite_protocol::types::ItemStack;

pub(super) fn gliding(ctx: &PlayerCtx<'_, '_, '_>) -> bool {
    matches!(ctx.player.meta.get(0), Some(magnetite_protocol::types::MetaValue::Byte(b)) if (*b as u8) & 0x80 != 0)
}

/// Uses a boat, potion or firework item in the air. Returns none for other items.
pub(crate) fn use_in_air(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    name: &str,
    hand: u8,
    item: &ItemStack,
    eye: [f64; 3],
    yaw: f32,
    pitch: f32,
) -> Option<bool> {
    if let Some(ok) = use_boat(ctx, name, item, hand, eye, yaw, pitch) {
        if ok {
            consume_one(ctx.player, hand);
        }
        return Some(ok);
    }
    match name {
        "minecraft:splash_potion" | "minecraft:lingering_potion" => {
            let lingering = name.ends_with("lingering_potion");
            let id = ctx.shared.entities.reserve_id();
            let pos = Vec3::new(eye[0], eye[1] - 0.1, eye[2]);
            let mut one = item.clone();
            one.count = 1;
            let mut e = throw_potion(
                id,
                one,
                lingering,
                pos,
                mth::throw_vector(yaw, pitch, -20.0),
                Some(ctx.id),
                true,
                entity_rng(),
            );
            crate::deeds::carry(ctx.player, &mut e);
            // A cancelled launch keeps the potion and makes no sound.
            let Some((e, used)) = crate::deeds::launch(e, ctx.id, item) else {
                crate::player_events::resync_hands(ctx.player);
                return Some(false);
            };
            ctx.out.effects.push(Effect::Spawn(Box::new(e)));
            let r = ctx.player.rng.next_float();
            let at = ctx.player.pos;
            let (sound, source) = if lingering {
                ("minecraft:entity.lingering_potion.throw", NEUTRAL)
            } else {
                ("minecraft:entity.splash_potion.throw", PLAYERS)
            };
            if let Some(packet) = sound_packet(
                sound,
                source,
                at,
                0.5,
                0.4 / (r * 0.4 + 0.8),
                ctx.shared.tick as i64,
            ) {
                ctx.out.effects.push(Effect::Sound { pos: at, packet });
            }
            spend(ctx.player, hand, used);
            Some(true)
        }
        "minecraft:fishing_rod" => Some(crate::fishing::use_rod(ctx, hand, item, eye, yaw, pitch)),
        "minecraft:firework_rocket" => {
            if !gliding(ctx) {
                return None;
            }
            let id = ctx.shared.entities.reserve_id();
            let pos = ctx.player.pos;
            let mut one = item.clone();
            one.count = 1;
            let e = new_firework(
                id,
                one,
                pos,
                Some(ctx.id),
                true,
                Some(ctx.id),
                None,
                entity_rng(),
            );
            let Some((e, used)) = crate::deeds::boost(e, ctx.id, item, hand) else {
                crate::player_events::resync_hands(ctx.player);
                return Some(false);
            };
            ctx.out.effects.push(Effect::Spawn(Box::new(e)));
            drop_leashes(ctx, hand);
            spend(ctx.player, hand, used);
            Some(true)
        }
        _ => None,
    }
}

// Takes one of the used stack unless a plugin spared it.
fn spend(e: &mut GameEntity, hand: u8, used: bool) {
    if used {
        consume_one(e, hand);
    } else {
        crate::player_events::resync_hands(e);
    }
}
