// Bottling dragon breath from a cloud with a glass bottle.

use crate::entities::LeaseView;
use crate::packets::PlayerCtx;
use magnetite_entity::{Aabb, Ext};
use magnetite_protocol::types::ItemStack;

/// Uses a glass bottle on a dragon breath cloud near the player, true when a bottle was filled.
pub(crate) fn bottle_breath(ctx: &mut PlayerCtx<'_, '_, '_>, hand: u8) -> bool {
    let Some(particle) = magnetite_data::registries::PARTICLE_TYPE.id("dragon_breath") else {
        return false;
    };
    let Some(cloud_kind) = magnetite_data::entities::by_name("minecraft:area_effect_cloud") else {
        return false;
    };
    let eye = ctx.player.pos + magnetite_entity::Vec3::new(0.0, 1.0, 0.0);
    let view = LeaseView::new(ctx.lease, ctx.shared);
    let mut ids = Vec::new();
    view.ids_near(&Aabb::new(eye, eye).inflate(3.5, 3.0, 3.5), &mut ids);
    let found = ids.into_iter().find(|&id| {
        view.entities
            .published(id)
            .is_some_and(|s| s.read().kind == cloud_kind.id)
            && (unsafe { view.entities.get_unchecked(id) })
                .and_then(|e| e.ext())
                .is_some_and(|x| matches!(x, Ext::Cloud(c) if c.particle == particle as i32))
    });
    let Some(id) = found else {
        return false;
    };
    // Safe because the cloud is in this lease and is not the player.
    let Some(cloud) = (unsafe { ctx.shared.entities.get_unchecked(id) }) else {
        return false;
    };
    let mut radius = 0.0;
    if let Some(Ext::Cloud(c)) = cloud.ext_mut() {
        c.radius -= 0.5;
        radius = c.radius;
    }
    cloud
        .meta
        .set(8, magnetite_protocol::types::MetaValue::Float(radius));
    if radius < 0.5 {
        cloud.removed = true;
    }
    let Some(item) = magnetite_data::registries::ITEM.id("dragon_breath") else {
        return false;
    };
    crate::vehicles::consume_one(ctx.player, hand);
    let mut stack = ItemStack::new(item as i32, 1);
    let Some(sim) = ctx.player.player_mut() else {
        return true;
    };
    let creative = sim.creative;
    let changed = sim.inventory.add(&mut stack, creative);
    let slots: Vec<(usize, ItemStack)> = changed
        .into_iter()
        .map(|i| (i, sim.inventory.slots[i].clone()))
        .collect();
    for (i, s) in slots {
        crate::mobs::set_slot(ctx.player, i, s);
    }
    true
}
