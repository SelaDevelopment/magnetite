// Dropping, swapping and picking items.

use super::player::{self, me, pos_of, set_slot};
use crate::life_events::Pick;
use crate::packets::PlayerCtx;
use magnetite_block::Level;
use magnetite_block::items::{blockentity, stack};
use magnetite_data::registries::{BLOCK_ENTITY_TYPE, ITEM};
use magnetite_data::{block_data, entities};
use magnetite_entity::fresh::Fresh;
use magnetite_entity::{Effect, Vec3, entity_rng, new_item};
use magnetite_inventory::menu::OFFHAND;
use magnetite_nbt::Tag;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{PickItemFromBlock, PickItemFromEntity, SetHeldSlot};
use magnetite_protocol::types::{ComponentValue, ItemStack, TypedEntityData};
use magnetite_world::ChunkPos;
use std::sync::atomic::Ordering;

/// Drops a stack as an item entity at the player. False when nothing dropped.
pub(super) fn throw(ctx: &mut PlayerCtx<'_, '_, '_>, item: ItemStack, from_hand: bool) -> bool {
    let drop = thrown(ctx, item, from_hand);
    let dropped = drop.is_some();
    let drop = drop.map(|e| Effect::Spawn(Box::new(e)));
    ctx.out.effects.extend(drop);
    dropped
}

// The item entity of a throw after plugins saw it. None when nothing drops.
fn thrown(ctx: &mut PlayerCtx<'_, '_, '_>, item: ItemStack, from_hand: bool) -> Option<Fresh> {
    if item.is_empty() {
        return None;
    }
    let e = &mut *ctx.player;
    let y = e.pos.y + e.eye_height() - 0.3;
    let pos = Vec3::new(e.pos.x, y, e.pos.z);
    let (x_rot, y_rot) = (e.pitch * 0.017_453_292, e.yaw * 0.017_453_292);
    let vel = if from_hand {
        let dir = e.rng.next_float() * 6.283_185_5;
        let pow = 0.02 * e.rng.next_float();
        Vec3::new(
            (-y_rot.sin() * x_rot.cos() * 0.3) as f64 + (dir.cos() * pow) as f64,
            (-x_rot.sin() * 0.3 + 0.1 + (e.rng.next_float() - e.rng.next_float()) * 0.1) as f64,
            (y_rot.cos() * x_rot.cos() * 0.3) as f64 + (dir.sin() * pow) as f64,
        )
    } else {
        let pow = e.rng.next_float() * 0.5;
        let dir = e.rng.next_float() * 6.283_185_5;
        Vec3::new((-dir.sin() * pow) as f64, 0.2, (dir.cos() * pow) as f64)
    };
    let id = ctx.shared.entities.reserve_id();
    let mut drop = new_item(id, pos, item, Some(vel), 40, entity_rng());
    if from_hand && let magnetite_entity::Body::Item(d) = &mut drop.body {
        d.thrower = Some(e.uuid);
    }
    crate::plugin_events::drop_item(ctx.id, drop)
}

/// Drops one item or the whole selected stack.
pub(super) fn drop_selected(ctx: &mut PlayerCtx<'_, '_, '_>, all: bool) {
    let Some(m) = me(ctx.player) else {
        return;
    };
    if m.spectator() {
        return;
    }
    let mut held = player::held(ctx.player, 0);
    if held.is_empty() {
        return;
    }
    let take = if all { held.count } else { 1 };
    let mut dropped = held.clone();
    dropped.count = take;
    let Some(drop) = thrown(ctx, dropped.clone(), true) else {
        set_slot(ctx.player, m.selected, held);
        return;
    };
    held.count -= take;
    set_slot(ctx.player, m.selected, held);
    super::using::stop(ctx.player);
    crate::stats::item(ctx.player, crate::stats::Kind::Dropped, dropped.item, take);
    crate::stats::custom(ctx.player, "minecraft:drop", 1);
    ctx.out.effects.push(Effect::Spawn(Box::new(drop)));
    super::place::swing_default(ctx);
}

/// Swaps the main hand and the off hand.
pub(super) fn swap_hands(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(m) = me(ctx.player) else {
        return;
    };
    if m.spectator() {
        return;
    }
    let main = player::held(ctx.player, 0);
    let off = player::held(ctx.player, 1);
    let Some((to_main, to_off)) = crate::plugin_events::swap_hands(ctx.id, &main, &off) else {
        return;
    };
    set_slot(ctx.player, OFFHAND, to_off);
    set_slot(ctx.player, m.selected, to_main);
    super::using::stop(ctx.player);
}

fn enchanted(s: &ItemStack) -> bool {
    matches!(
        stack::patched(s, "minecraft:enchantments"),
        Some(ComponentValue::Enchantments(l)) if !l.is_empty()
    )
}

// Hotbar slot to put a picked item in.
fn suitable_hotbar_slot(slots: &[ItemStack], selected: usize) -> usize {
    for i in 0..9 {
        let idx = (selected + i) % 9;
        if slots[idx].is_empty() {
            return idx;
        }
    }
    for i in 0..9 {
        let idx = (selected + i) % 9;
        if !enchanted(&slots[idx]) {
            return idx;
        }
    }
    selected
}

// Selects or fetches a picked item.
fn try_pick(ctx: &mut PlayerCtx<'_, '_, '_>, picked: ItemStack, what: Pick<'_>) {
    let id = ctx.id;
    let Some(p) = ctx.player.player_mut() else {
        return;
    };
    let found = (0..36).find(|&i| {
        let s = &p.inventory.slots[i];
        !s.is_empty() && s.item == picked.item && s.components == picked.components
    });
    let mut changed: Vec<usize> = Vec::new();
    let target = match found {
        Some(slot) if slot < 9 => slot,
        _ => suitable_hotbar_slot(&p.inventory.slots, p.inventory.selected),
    };
    let Some((target, found)) = crate::life_events::pick(id, what, &picked, target, found) else {
        return;
    };
    match found {
        Some(slot) if slot < 9 && slot == target => p.inventory.selected = slot,
        Some(slot) => {
            p.inventory.selected = target;
            p.inventory.slots.swap(target, slot);
            changed.extend([target, slot]);
        }
        None if p.creative => {
            p.inventory.selected = target;
            if !p.inventory.slots[target].is_empty()
                && let Some(free) = (0..36).find(|&i| p.inventory.slots[i].is_empty())
            {
                p.inventory.slots[free] = p.inventory.slots[target].clone();
                changed.push(free);
            }
            p.inventory.slots[target] = picked;
            changed.push(target);
        }
        None => {}
    }
    let selected = p.inventory.selected;
    p.host.held.store(selected as i32, Ordering::Relaxed);
    for slot in changed {
        let s = ctx.player.player().map(|p| p.inventory.slots[slot].clone());
        if let Some(s) = s {
            set_slot(ctx.player, slot, s);
        }
    }
    if let Some(p) = ctx.player.player() {
        p.link.send(&SetHeldSlot {
            slot: selected as i32,
        });
    }
}

/// Handles pick block.
pub(super) fn pick_block(ctx: &mut PlayerCtx<'_, '_, '_>, body: &[u8]) {
    let Ok(pkt) = PickItemFromBlock::decode(&mut &body[..]) else {
        return;
    };
    let pos = pos_of(pkt.pos);
    let Some(m) = me(ctx.player) else {
        return;
    };
    if !m.in_reach(pos, 1.0) {
        return;
    }
    let include = m.creative() && pkt.include_data;
    let (state, be) = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        if !level.is_loaded(pos) {
            return;
        }
        (level.block(pos), level.block_entity(pos).cloned())
    };
    let Some(name) = block_data::item(state) else {
        return;
    };
    let mut picked = stack::stack_of(name, 1);
    if picked.is_empty() {
        return;
    }
    if include && let Some(be) = be {
        magnetite_block::loot::apply_components(&mut picked, blockentity::components(&be));
        let mut data = blockentity::uncovered(&be);
        if !data.is_empty()
            && let Some(kind) = BLOCK_ENTITY_TYPE.id(&be.kind)
        {
            data.insert("id".into(), Tag::String(be.kind.clone()));
            stack::set_component(
                &mut picked,
                "minecraft:block_entity_data",
                ComponentValue::TypedData(TypedEntityData {
                    kind: kind as i32,
                    tag: Tag::Compound(data),
                }),
            );
        }
    }
    try_pick(ctx, picked, Pick::Block(pos, pkt.include_data));
}

// Item that picks an entity.
fn pick_result(ctx: &PlayerCtx<'_, '_, '_>, id: i32, kind: &str, chunk: ChunkPos) -> ItemStack {
    if kind == "minecraft:item" && ctx.lease.covers(chunk) {
        // Safe because the entity is in this lease and is not the player.
        if let Some(e) = unsafe { ctx.shared.entities.get_unchecked(id) }
            && let Some(item) = e.item()
        {
            return item.stack.clone();
        }
        return ItemStack::empty();
    }
    let base = kind.strip_prefix("minecraft:").unwrap_or(kind);
    let candidates = [
        format!("minecraft:{base}_spawn_egg"),
        format!("minecraft:{base}"),
    ];
    for c in candidates {
        if let Some(i) = ITEM.id(&c) {
            return ItemStack::new(i as i32, 1);
        }
    }
    ItemStack::empty()
}

/// Handles pick entity.
pub(super) fn pick_entity(ctx: &mut PlayerCtx<'_, '_, '_>, body: &[u8]) {
    let Ok(pkt) = PickItemFromEntity::decode(&mut &body[..]) else {
        return;
    };
    let Some(m) = me(ctx.player) else {
        return;
    };
    let Some(s) = ctx.shared.entities.published(pkt.id).map(|p| p.read()) else {
        return;
    };
    let Some(kind) = entities::by_id(s.kind) else {
        return;
    };
    let eye = Vec3::new(m.eye[0], m.eye[1], m.eye[2]);
    if !s.alive || s.bbox().distance_sqr(eye) >= 36.0 {
        return;
    }
    let picked = pick_result(ctx, pkt.id, kind.name, ChunkPos::new(s.chunk_x, s.chunk_z));
    if !picked.is_empty() {
        let entity = (pkt.id, kind.name, [s.x, s.y, s.z]);
        try_pick(ctx, picked, Pick::Entity(entity, pkt.include_data));
    }
}
