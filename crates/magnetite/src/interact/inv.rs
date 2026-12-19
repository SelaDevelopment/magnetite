// Dropping, swapping and picking items.

use super::player::{self, me, pos_of, set_slot};
use crate::host::{given, right};
use crate::life_events::Pick;
use crate::packets::PlayerCtx;
use crate::plugin_events::Dropped;
use magnetite_block::Level;
use magnetite_block::items::{self, blockentity, stack};
use magnetite_data::entities;
use magnetite_data::registries::{BLOCK_ENTITY_TYPE, ITEM};
use magnetite_entity::item_info::DYES;
use magnetite_entity::{Effect, Ext, GameOp, Missile, Vec3};
use magnetite_inventory::menu::OFFHAND;
use magnetite_nbt::Tag;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{PickItemFromBlock, PickItemFromEntity, SetHeldSlot};
use magnetite_protocol::types::{ComponentValue, ItemStack, TypedEntityData};
use magnetite_world::ChunkPos;
use std::sync::atomic::Ordering;

/// Drops a stack as an item entity at the player. False when a listener cancelled it.
pub(super) fn throw(ctx: &mut PlayerCtx<'_, '_, '_>, item: ItemStack, from_hand: bool) -> bool {
    if item.is_empty() {
        return false;
    }
    let id = ctx.shared.entities.reserve_id();
    let drop = crate::containers::let_go(ctx.player, id, item, from_hand);
    let dropped = crate::plugin_events::drop_item(ctx.id, drop);
    crate::plugins::adopt(ctx);
    match dropped {
        Dropped::Falls(e) => ctx.out.effects.push(Effect::Spawn(e)),
        Dropped::Gone => {}
        Dropped::Kept(stack) => {
            if from_hand && player::held(ctx.player, 0).is_empty() {
                player::set_hand(ctx.player, 0, stack);
            } else {
                crate::containers::give(ctx.player, stack);
            }
            return false;
        }
    }
    true
}

// Counts the single items dropped in one tick. Too many get the player kicked.
fn drops_too_fast(ctx: &mut PlayerCtx<'_, '_, '_>) -> bool {
    const MOST: u32 = 20;
    let tick = ctx.shared.tick;
    let Some(p) = ctx.player.player_mut() else {
        return false;
    };
    let drops = &mut p.actions.drops;
    *drops = (tick, if drops.0 == tick { drops.1 + 1 } else { 0 });
    let fast = drops.1 >= MOST;
    if fast {
        let reason = "You dropped your items too quickly (Hacking?)";
        crate::player_events::kick_illegal(ctx.player, reason);
    }
    fast
}

/// Drops one item or the whole selected stack.
pub(super) fn drop_selected(ctx: &mut PlayerCtx<'_, '_, '_>, all: bool) {
    let Some(m) = me(ctx.player) else {
        return;
    };
    if m.spectator() || !all && drops_too_fast(ctx) {
        return;
    }
    let mut held = player::held(ctx.player, 0);
    if held.is_empty() {
        return;
    }
    let take = if all { held.count } else { 1 };
    let mut dropped = held.clone();
    dropped.count = take;
    let kind = dropped.item;
    // The stack leaves the hand before plugins hear of it.
    held.count -= take;
    set_slot(ctx.player, m.selected, held);
    if !throw(ctx, dropped, true) {
        return;
    }
    super::using::stop(ctx.player, &mut ctx.out.effects);
    crate::stats::item(ctx.player, crate::stats::Kind::Dropped, kind, take);
    crate::stats::custom(ctx.player, "minecraft:drop", 1);
    super::place::swing_default(ctx);
}

/// Selects a hotbar slot. The item in the main hand is no longer used.
pub(crate) fn select(ctx: &mut PlayerCtx<'_, '_, '_>, slot: usize) {
    let (id, to) = (ctx.id, slot as i32);
    let Some(p) = ctx.player.player() else {
        return;
    };
    let from = p.inventory.selected as i32;
    if from == to {
        return;
    }
    let held = magnetite_jvm::events::ITEM_HELD;
    let refused = crate::plugin_events::cancelled(held, |w| {
        w.int(id).int(from).int(to);
    });
    crate::plugins::adopt(ctx);
    if refused {
        if let Some(p) = ctx.player.player() {
            p.link.send(&SetHeldSlot { slot: from });
        }
        return;
    }
    if ctx
        .player
        .player()
        .is_some_and(|p| p.actions.using_hand() == Some(0))
    {
        super::using::stop(ctx.player, &mut ctx.out.effects);
    }
    if let Some(p) = ctx.player.player_mut() {
        p.inventory.selected = slot;
        p.host.held.store(to, Ordering::Relaxed);
    }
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
    let swapped = crate::plugin_events::swap_hands(ctx.id, &main, &off);
    crate::plugins::adopt(ctx);
    let Some((to_main, to_off)) = swapped else {
        return;
    };
    set_slot(ctx.player, OFFHAND, to_off);
    set_slot(ctx.player, m.selected, to_main);
    super::using::stop(ctx.player, &mut ctx.out.effects);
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
    let mut picked = items::clone_item(state, be.as_ref(), include);
    if picked.is_empty() {
        return;
    }
    let copies = given(m.rights, right::COPY_DATA, true);
    if include
        && copies
        && let Some(be) = be
    {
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
    let base = kind.strip_prefix("minecraft:").unwrap_or(kind);
    let mut color = "white";
    if ctx.lease.covers(chunk) {
        // Safe because the entity is in this lease and is not the player.
        let there = unsafe { ctx.shared.entities.get_unchecked(id) };
        match there.as_ref().and_then(|e| e.ext()) {
            Some(Ext::Frame(f)) if !f.item.is_empty() => return f.item.clone(),
            Some(Ext::Frame(_)) => {
                let own = there.and_then(|e| e.own_item(kind));
                return own.unwrap_or_else(ItemStack::empty);
            }
            Some(Ext::Missile(m)) => {
                if let Missile::Cushion(c) = **m {
                    color = DYES.get(usize::from(c)).copied().unwrap_or(color);
                }
            }
            _ => {}
        }
    }
    let egg = ITEM.id(&format!("minecraft:{base}_spawn_egg"));
    let own = match base {
        "spawner_minecart" => "minecart".to_owned(),
        "leash_knot" => "lead".to_owned(),
        "cushion" => format!("{color}_cushion"),
        "armor_stand" | "end_crystal" | "painting" | "item_frame" | "glow_item_frame" => {
            base.to_owned()
        }
        _ if base.ends_with("boat") || base.ends_with("raft") || base.ends_with("minecart") => {
            base.to_owned()
        }
        _ => String::new(),
    };
    let found = egg.or_else(|| ITEM.id(&format!("minecraft:{own}")));
    found.map_or_else(ItemStack::empty, |i| ItemStack::new(i as i32, 1))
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
    let reach = crate::combat::click_reach(ctx.player).1 + 3.0;
    if !s.alive || s.bbox().distance_sqr(eye) >= reach * reach {
        return;
    }
    let picked = pick_result(ctx, pkt.id, kind.name, ChunkPos::new(s.chunk_x, s.chunk_z));
    if !picked.is_empty() {
        let entity = (pkt.id, kind.name, [s.x, s.y, s.z]);
        try_pick(ctx, picked, Pick::Entity(entity, pkt.include_data));
    }
    if pkt.include_data
        && matches!(kind.name, "minecraft:player" | "minecraft:mannequin")
        && m.game_master(ctx.shared)
    {
        let (player, avatar) = (ctx.id, pkt.id);
        let show = GameOp::ShowProfile { player, avatar };
        ctx.out.effects.push(Effect::Game(show));
    }
}
