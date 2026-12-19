// Filling glass bottles with dragon breath and water.

use crate::advancements::{Arg, EntF, ItemF, fire};
use crate::entities::LeaseView;
use crate::gameevents::emit;
use crate::interact::{Me, aimed_water};
use crate::packets::PlayerCtx;
use magnetite_block::blocks::water_potion_stack;
use magnetite_block::{GameEvent, UseResult};
use magnetite_entity::{Effect, Ext, NEUTRAL, sound_packet};
use magnetite_protocol::types::{ItemStack, MetaValue};

/// Breath one bottle takes from the radius of a cloud.
const SIP: f32 = 0.5;

/// Uses a glass bottle in the air.
pub(crate) fn fill(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    item: &ItemStack,
) -> UseResult {
    let seed = ctx.shared.tick as i64;
    let at = ctx.player.pos;
    let sound = |name: &str| sound_packet(name, NEUTRAL, at, 1.0, 1.0, seed);
    let filled = if let Some(cloud) = breath_cloud(ctx) {
        sip(ctx, cloud, item);
        if let Some(packet) = sound("minecraft:item.bottle.fill_dragonbreath") {
            ctx.out.effects.push(Effect::Sound { pos: at, packet });
        }
        let picked = GameEvent::FluidPickup;
        emit(&mut ctx.out.effects, picked, at.to_array(), Some(ctx.id));
        magnetite_inventory::stack::make("dragon_breath", 1)
    } else if aimed_water(ctx, m, hand, item) {
        if let Some(packet) = sound("minecraft:item.bottle.fill") {
            let player = ctx.id;
            ctx.out.effects.push(Effect::SoundExcept {
                pos: at,
                packet,
                player,
            });
        }
        water_potion_stack()
    } else {
        return UseResult::Pass;
    };
    let slot = if hand == 1 { 40 } else { m.selected };
    crate::mobs::fill_slot(ctx.player, slot, item, filled, &mut ctx.out.effects);
    UseResult::Success
}

// A cloud of dragon breath the player stands in.
fn breath_cloud(ctx: &PlayerCtx<'_, '_, '_>) -> Option<i32> {
    let kind = magnetite_data::entities::by_name("minecraft:area_effect_cloud")?.id;
    let dragon = magnetite_data::entities::by_name("minecraft:ender_dragon")?.id;
    let area = ctx.player.bbox().inflate(2.0, 2.0, 2.0);
    let view = LeaseView::new(ctx.lease, ctx.shared);
    let mut ids = Vec::new();
    view.ids_near(&area, &mut ids);
    let seen = |id: i32| view.entities.published(id).map(|s| s.read());
    ids.into_iter().find(|&id| {
        // Safe because the cloud is in this lease and is not the player.
        let owner = || match unsafe { view.entities.get_unchecked(id) }?.ext()? {
            Ext::Cloud(c) => c.owner,
            _ => None,
        };
        seen(id).is_some_and(|s| s.alive && s.kind == kind && s.bbox().intersects(&area))
            && owner().and_then(seen).is_some_and(|o| o.kind == dragon)
    })
}

// Shrinks a cloud by one bottle.
fn sip(ctx: &mut PlayerCtx<'_, '_, '_>, cloud: i32, item: &ItemStack) {
    // Safe because the cloud is in this lease and is not the player.
    let Some(cloud) = (unsafe { ctx.shared.entities.get_unchecked(cloud) }) else {
        return;
    };
    if let Some(Ext::Cloud(c)) = cloud.ext_mut() {
        c.radius = (c.radius - SIP).clamp(0.0, 32.0);
        let radius = MetaValue::Float(c.radius);
        cloud.meta.set(8, radius);
    }
    fire(
        ctx.player,
        "minecraft:player_interacted_with_entity",
        || {
            vec![
                ("item", Arg::Item(ItemF::of(item))),
                ("entity", Arg::Entity(EntF::of(cloud))),
            ]
        },
    );
}
