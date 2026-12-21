// Corals, hanging plants, shelves, bookshelves, decorated pots and respawn anchors.

use super::attached::{default_entity, in_item_tag};
use super::containers::{drop_items, saved_items};
use super::util::*;
use crate::behaviour::{Behaviour, PlaceContext, UseAction, UseContext, UseResult};
use crate::items::stack::has_enchant_tag;
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::{self, flag, int, with, with_flag, with_int};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ItemStack, Particle, ParticleOptions};
use magnetite_world::BlockEntity;

fn drop_saved(level: &mut dyn Level, pos: Pos) {
    let items = level
        .block_entity(pos)
        .map(|b| saved_items(b, "Items"))
        .unwrap_or_default();
    drop_items(level, pos, items);
}

/// Shelves.
pub struct Shelf;

impl Behaviour for Shelf {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let mut s = with_dir(default, "facing", ctx.horizontal_facing().opposite());
        s = with_flag(
            s,
            "powered",
            crate::redstone::has_neighbor_signal(level, ctx.pos),
        );
        Some(waterlog_from(level, ctx.pos, s))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        state
    }
    fn neighbor_changed(&self, level: &mut dyn Level, state: u32, pos: Pos, _src: u32, _m: bool) {
        let signal = crate::redstone::has_neighbor_signal(level, pos);
        if flag(state, "powered") != signal && crate::plugin::switches_fully(pos, signal) {
            let mut s = with_flag(state, "powered", signal);
            if !signal && state::has(s, "side_chain") {
                s = with(s, "side_chain", "unconnected");
            }
            set(level, pos, s);
            let sound = if signal {
                "minecraft:block.shelf.activate"
            } else {
                "minecraft:block.shelf.deactivate"
            };
            play(level, pos, sound, 1.0, 1.0);
            let event = if signal {
                crate::GameEvent::BlockActivate
            } else {
                crate::GameEvent::BlockDeactivate
            };
            crate::game_event(level, event, pos, None, Some(s));
        }
    }
    fn pre_remove(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        drop_saved(level, pos);
    }
    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, old: u32, _moved: bool) {
        if flag(state, "powered") {
            super::shelf::powering_up(level, pos, state, old);
        } else {
            super::shelf::powering_down(level, pos, state);
        }
    }
    fn affect_neighbors_after_removal(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _moved: bool,
    ) {
        super::shelf::powering_down(level, pos, state);
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if level.block_entity(pos).is_none() || ctx.hand != 0 {
            return UseResult::Pass;
        }
        let f = facing(state);
        if ctx.face != f {
            return UseResult::Pass;
        }
        if flag(state, "powered") {
            if !super::shelf::would_swap(level, pos, ctx.clicker.hotbar) {
                return UseResult::Consume;
            }
            ctx.actions.push(UseAction::ShelfSwap { pos });
            return UseResult::Success;
        }
        let (rx, rz) = (ctx.hit[0] - pos[0] as f64, ctx.hit[2] - pos[2] as f64);
        let u = match f {
            Dir::North => 1.0 - rx,
            Dir::South => rx,
            Dir::West => rz,
            _ => 1.0 - rz,
        };
        let slot = ((u * 3.0).floor() as i32).clamp(0, 2);
        let mut items = level.block_entity(pos).map(shelf_items).unwrap_or_default();
        let old = items
            .iter()
            .position(|(s, _)| *s == slot)
            .map(|i| items.remove(i).1);
        let removed = old.as_ref().and_then(magnetite_entity::item_from_nbt);
        let next = match &removed {
            Some(r) => r.clone(),
            None if ctx.creative => ctx.item.clone(),
            None => ItemStack::empty(),
        };
        if !magnetite_entity::item_info::uses_quietly(&next) {
            let done = crate::GameEvent::ItemInteractFinish;
            crate::game_event(level, done, pos, None, Some(state));
        }
        if removed.is_none() && ctx.item.count <= 0 {
            return UseResult::Pass;
        }
        if ctx.item.count > 0 {
            let mut c = magnetite_entity::item_to_nbt(&ctx.item);
            c.insert("Slot".into(), Tag::Byte(slot as i8));
            items.push((slot, c));
        }
        shelf_put(level, pos, items);
        let sound = match (&removed, ctx.item.count > 0) {
            (Some(_), false) => "minecraft:block.shelf.take_item",
            (Some(_), true) => "minecraft:block.shelf.single_swap",
            _ => "minecraft:block.shelf.place_item",
        };
        play(level, pos, sound, 1.0, 1.0);
        ctx.item = next;
        UseResult::Success
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

/// Chiseled bookshelves hold six books.
pub struct ChiseledBookshelf;

fn shelf_slot(state: u32, pos: Pos, ctx: &UseContext) -> Option<usize> {
    let f = facing(state);
    if ctx.face != f {
        return None;
    }
    let (rx, ry, rz) = (
        ctx.hit[0] - pos[0] as f64,
        ctx.hit[1] - pos[1] as f64,
        ctx.hit[2] - pos[2] as f64,
    );
    let u = match f {
        Dir::North => 1.0 - rx,
        Dir::South => rx,
        Dir::West => rz,
        Dir::East => 1.0 - rz,
        _ => return None,
    };
    let section = |v: f64, n: i32| ((v * n as f64).floor() as i32).clamp(0, n - 1);
    let row = section(1.0 - ry, 2);
    let col = section(u, 3);
    Some((col + row * 3) as usize)
}

fn shelf_items(be: &BlockEntity) -> Vec<(i32, Compound)> {
    match be.data.get("Items") {
        Some(Tag::List(l)) => l
            .iter()
            .filter_map(Tag::as_compound)
            .map(|c| {
                (
                    c.get("Slot").and_then(Tag::as_i64).unwrap_or(0) as i32,
                    c.clone(),
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn shelf_store(level: &mut dyn Level, pos: Pos, items: Vec<(i32, Compound)>, last: i32) {
    if let Some(be) = level.block_entity_mut(pos) {
        let list = items.into_iter().map(|(_, c)| Tag::Compound(c)).collect();
        be.data.insert("Items".into(), Tag::List(list));
        be.data
            .insert("last_interacted_slot".into(), Tag::Int(last));
    }
}

// Writes the items of a shelf and tells comparators.
fn shelf_put(level: &mut dyn Level, pos: Pos, items: Vec<(i32, Compound)>) {
    if let Some(be) = level.block_entity_mut(pos) {
        let list = items.into_iter().map(|(_, c)| Tag::Compound(c)).collect();
        be.data.insert("Items".into(), Tag::List(list));
    }
    let id = state::block_id(level.block(pos));
    crate::update::update_neighbour_for_output_signal(level, pos, id);
}

fn occupied_key(slot: usize) -> String {
    format!("slot_{slot}_occupied")
}

impl Behaviour for ChiseledBookshelf {
    fn placement_state(&self, _l: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(with_dir(
            default,
            "facing",
            ctx.horizontal_facing().opposite(),
        ))
    }
    fn pre_remove(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        drop_saved(level, pos);
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if level.block_entity(pos).is_none() {
            return UseResult::Pass;
        }
        if ctx.item.count <= 0 || !in_item_tag(item_name(&ctx.item), "minecraft:bookshelf_books") {
            return UseResult::TryEmptyHand;
        }
        let Some(slot) = shelf_slot(state, pos, ctx) else {
            return UseResult::Pass;
        };
        if flag(state, &occupied_key(slot)) {
            return UseResult::TryEmptyHand;
        }
        let mut book = ctx.item.clone();
        book.count = 1;
        let mut c = magnetite_entity::item_to_nbt(&book);
        c.insert("Slot".into(), Tag::Byte(slot as i8));
        let mut items = level.block_entity(pos).map(shelf_items).unwrap_or_default();
        items.retain(|(s, _)| *s != slot as i32);
        items.push((slot as i32, c));
        shelf_store(level, pos, items, slot as i32);
        let filled = with_flag(state, &occupied_key(slot), true);
        set(level, pos, filled);
        let event = crate::GameEvent::BlockChange;
        crate::game_event(level, event, pos, None, Some(filled));
        let sound = if item_is(&ctx.item, "minecraft:enchanted_book") {
            "minecraft:block.chiseled_bookshelf.insert_enchanted"
        } else {
            "minecraft:block.chiseled_bookshelf.insert"
        };
        play(level, pos, sound, 1.0, 1.0);
        if !ctx.creative {
            ctx.item.count -= 1;
        }
        UseResult::Success
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if level.block_entity(pos).is_none() {
            return UseResult::Pass;
        }
        let Some(slot) = shelf_slot(state, pos, ctx) else {
            return UseResult::Pass;
        };
        if !flag(state, &occupied_key(slot)) {
            return UseResult::Consume;
        }
        let mut items = level.block_entity(pos).map(shelf_items).unwrap_or_default();
        let taken = items
            .iter()
            .position(|(s, _)| *s == slot as i32)
            .map(|i| items.remove(i));
        shelf_store(level, pos, items, slot as i32);
        let emptied = with_flag(state, &occupied_key(slot), false);
        set(level, pos, emptied);
        let event = crate::GameEvent::BlockChange;
        crate::game_event(level, event, pos, None, Some(emptied));
        if let Some((_, c)) = taken
            && let Some(book) = magnetite_entity::item_from_nbt(&c)
        {
            let sound = if item_is(&book, "minecraft:enchanted_book") {
                "minecraft:block.chiseled_bookshelf.pickup_enchanted"
            } else {
                "minecraft:block.chiseled_bookshelf.pickup"
            };
            play(level, pos, sound, 1.0, 1.0);
            ctx.actions.push(UseAction::Give(book));
            crate::game_event(level, event, pos, Some(ctx.player), None);
        }
        UseResult::Success
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

// Cracks a pot without telling anyone.
fn crack(level: &mut dyn Level, state: u32, pos: Pos) -> u32 {
    let cracked = with_flag(state, "cracked", true);
    let fl = flags::INVISIBLE | flags::SKIP_BLOCK_ENTITY_SIDEEFFECTS;
    crate::update::set_block(level, pos, cracked, fl);
    cracked
}

/// The state a player breaks.
pub fn cracked_by(level: &mut dyn Level, state: u32, pos: Pos, tool: &ItemStack) -> u32 {
    if state::name(state) != "minecraft:decorated_pot"
        || !in_item_tag(item_name(tool), "minecraft:breaks_decorated_pots")
        || has_enchant_tag(tool, "minecraft:prevents_decorated_pot_shattering")
    {
        return state;
    }
    crack(level, state, pos)
}

// The block event of a shaking pot and its two ways to shake.
const WOBBLE: u8 = 1;
const WOBBLES: u8 = 0;
const REFUSES: u8 = 1;

fn wobble(level: &mut dyn Level, state: u32, pos: Pos, way: u8) {
    level.block_event(pos, state::block_id(state), WOBBLE, way);
}

/// Decorated pots hold one stack.
pub struct DecoratedPot;

impl Behaviour for DecoratedPot {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let s = with_dir(default, "facing", ctx.horizontal_facing());
        Some(with_flag(
            waterlog_from(level, ctx.pos, s),
            "cracked",
            false,
        ))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        state
    }
    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        shot: &crate::Shot<'_>,
    ) {
        // A pot that is shot cracks first.
        if shot.breaks(pos, state) {
            crack(level, state, pos);
            crate::update::destroy_block_by(level, pos, true, shot.id, flags::LIMIT);
        }
    }
    fn triggered_event(
        &self,
        level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        b0: u8,
        b1: u8,
    ) -> bool {
        b0 == WOBBLE && b1 <= REFUSES && level.block_entity(pos).is_some()
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if level.block_entity(pos).is_none() {
            return UseResult::Pass;
        }
        let sound = "minecraft:block.decorated_pot.insert_fail";
        play(level, pos, sound, 1.0, 1.0);
        wobble(level, state, pos, REFUSES);
        let event = crate::GameEvent::BlockChange;
        crate::game_event(level, event, pos, Some(ctx.player), None);
        UseResult::Success
    }
    fn pre_remove(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        crate::container_loot::unpack(level, pos, None);
        let item = level
            .block_entity(pos)
            .and_then(|b| b.data.get("item"))
            .and_then(Tag::as_compound)
            .and_then(magnetite_entity::item_from_nbt);
        if let Some(i) = item {
            drop_items(level, pos, vec![i]);
        }
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        crate::container_loot::unpack(level, pos, None);
        let Some(be) = level.block_entity(pos) else {
            return UseResult::Pass;
        };
        if ctx.item.count <= 0 {
            return UseResult::TryEmptyHand;
        }
        let held = be
            .data
            .get("item")
            .and_then(Tag::as_compound)
            .and_then(magnetite_entity::item_from_nbt);
        let max = magnetite_inventory::stack::max_stack(&ctx.item);
        let ok = match &held {
            None => true,
            Some(h) => {
                h.item == ctx.item.item && h.components == ctx.item.components && h.count < max
            }
        };
        if !ok {
            return UseResult::TryEmptyHand;
        }
        wobble(level, state, pos, WOBBLES);
        let mut one = ctx.item.clone();
        one.count = held.as_ref().map_or(1, |h| h.count + 1);
        if let Some(be) = level.block_entity_mut(pos) {
            be.data.insert(
                "item".into(),
                Tag::Compound(magnetite_entity::item_to_nbt(&one)),
            );
        }
        if !ctx.creative {
            ctx.item.count -= 1;
        }
        let pitch = 0.7 + 0.5 * one.count as f32 / max.max(1) as f32;
        play(
            level,
            pos,
            "minecraft:block.decorated_pot.insert",
            1.0,
            pitch,
        );
        if let Some(dust) = magnetite_data::registries::PARTICLE_TYPE.id("minecraft:dust_plume") {
            let p = Particle {
                kind: dust as i32,
                options: ParticleOptions::None,
            };
            let [x, y, z] = pos.map(f64::from);
            level.particles(p, [x + 0.5, y + 1.2, z + 0.5], 7, [0.0; 3], 0.0);
        }
        crate::game_event(
            level,
            crate::GameEvent::BlockChange,
            pos,
            Some(ctx.player),
            None,
        );
        UseResult::Success
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}

/// Respawn anchors charge with glowstone and set the spawn point.
pub struct RespawnAnchor;

// Water next to an anchor that would flow into its cell.
fn water_would_flow(level: &dyn Level, pos: Pos) -> bool {
    use crate::ticking::{FluidKind, fluid_at};
    let Some(f) = fluid_at(level, pos).filter(|f| f.kind == FluidKind::Water) else {
        return false;
    };
    if f.source {
        return true;
    }
    f.amount >= 2
        && fluid_at(level, offset(pos, Dir::Down)).is_none_or(|b| b.kind != FluidKind::Water)
}

// An anchor used outside the nether blows up.
fn anchor_explode(level: &mut dyn Level, pos: Pos) {
    let state = level.block(pos);
    crate::update::remove_block(level, pos, false);
    let near = Dir::PLANE
        .iter()
        .any(|d| water_would_flow(level, offset(pos, *d)));
    let above = crate::ticking::fluid_at(level, offset(pos, Dir::Up))
        .is_some_and(|f| f.kind == crate::ticking::FluidKind::Water);
    let c = [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 0.5,
        pos[2] as f64 + 0.5,
    ];
    let shield = (near || above).then_some(pos);
    let kind = "minecraft:bad_respawn_point";
    level.explode(c, 5.0, true, kind, shield, (pos, state));
}

impl Behaviour for RespawnAnchor {
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if item_is(&ctx.item, "minecraft:glowstone") && int(state, "charges") < 4 {
            let charged = with_int(state, "charges", int(state, "charges") + 1);
            set(level, pos, charged);
            crate::game_event(
                level,
                crate::GameEvent::BlockChange,
                pos,
                Some(ctx.player),
                Some(charged),
            );
            play(
                level,
                pos,
                "minecraft:block.respawn_anchor.charge",
                1.0,
                1.0,
            );
            if !ctx.creative {
                ctx.item.count -= 1;
            }
            return UseResult::Success;
        }
        // The other hand charges it.
        let other = item_is(&ctx.clicker.other, "minecraft:glowstone");
        if ctx.hand == 0 && other && int(state, "charges") < 4 {
            return UseResult::Pass;
        }
        UseResult::TryEmptyHand
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if int(state, "charges") == 0 {
            return UseResult::Pass;
        }
        if !level
            .dim_type()
            .attribute_flag("minecraft:gameplay/respawn_anchor_works", false)
        {
            anchor_explode(level, pos);
            return UseResult::Success;
        }
        if ctx.clicker.respawn == Some(pos) {
            return UseResult::Consume;
        }
        ctx.actions.push(UseAction::SetSpawn { pos });
        UseResult::Success
    }
}
