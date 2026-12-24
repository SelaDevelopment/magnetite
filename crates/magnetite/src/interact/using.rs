// Using items in the air.

use super::adventure::may_use;
use super::player::{self, Me, me, set_hand};
use crate::game::{GameEntity, PlayerSim};
use crate::herds::scare;
use crate::packets::PlayerCtx;
use magnetite_block::items::bucket::{Content, content_of, raycast, raycast_solid};
use magnetite_block::items::stack;
use magnetite_block::ticking::fluid_at;
use magnetite_block::{Dir, Level, Pos, UseContext, UseResult, offset};
use magnetite_data::entity_data::living_entity::DATA_LIVING_ENTITY_FLAGS;
use magnetite_data::item_components;
use magnetite_entity::enchant_fx;
use magnetite_entity::enchant_values;
use magnetite_entity::fresh::Fresh;
use magnetite_entity::gameevent::GameEvent;
use magnetite_entity::mob::crossbow;
use magnetite_entity::projectile_hooks::{self as hooks, Loosed, Named};
use magnetite_entity::{
    Effect, GameOp, NEUTRAL, PLAYERS, Pickup, RECORDS, ThingKind, Throwable, Vec3, entity_rng,
    item_info, mth, new_firework, new_item, player_hooks, shoot_arrow, sound_packet,
    throw_item_along,
};
use magnetite_inventory::stack::same_stack;
use magnetite_nbt::Tag;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::EntityHand;
use magnetite_protocol::packets::play::UseItem;
use magnetite_protocol::types::{ComponentValue, Holder, ItemStack, MetaValue, SoundEvent};

/// Ticks a weapon can be drawn.
const DRAW: i32 = 72000;

/// What the held item does while it is in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Food and drinks.
    Consume,
    /// Bow being drawn.
    Bow,
    /// Crossbow being loaded.
    Crossbow,
    /// Trident being drawn.
    Trident,
    /// Shield being raised.
    Shield,
    /// Brush working on a block.
    Brush,
    /// Bundle that drops what it holds.
    Bundle,
    /// Anything that only plays an animation.
    Other,
    /// A spear held out in a charge.
    Kinetic,
}

/// An item the player is using.
#[derive(Debug, Clone)]
pub(crate) struct Using {
    /// Hand holding the item.
    pub hand: u8,
    /// Stack when use started.
    pub item: ItemStack,
    /// Tick use started.
    pub start: u64,
    /// Ticks until it completes.
    pub duration: i32,
    /// Kind of use.
    pub kind: Kind,
}

impl Using {
    // Ticks a weapon was drawn by the time that is left.
    fn pulled(&self, elapsed: i32) -> i32 {
        DRAW - self.duration + elapsed
    }
}

/// True when the player has a raised shield past its block delay.
#[cfg(test)]
pub(crate) fn is_blocking(e: &GameEntity, tick: u64) -> bool {
    crate::combat::Guard::raised(e, tick).is_some()
}

/// Raises a new shield in the main hand as if use started at a tick.
#[cfg(test)]
pub(crate) fn raise_shield(e: &mut GameEntity, tick: u64) {
    let shield = magnetite_data::registries::ITEM.id("minecraft:shield");
    set_hand(e, 0, ItemStack::new(shield.expect("shield") as i32, 1));
    if let Some(p) = e.player_mut() {
        p.actions.using = Some(Using {
            hand: 0,
            item: ItemStack::empty(),
            start: tick,
            duration: DRAW,
            kind: Kind::Shield,
        });
    }
}

/// Starts using the item in a hand as if use started at a tick.
#[cfg(test)]
pub(crate) fn hold_use(e: &mut GameEntity, hand: u8, tick: u64) {
    if let Some(p) = e.player_mut() {
        p.actions.using = Some(Using {
            hand,
            item: ItemStack::empty(),
            start: tick,
            duration: DRAW,
            kind: Kind::Other,
        });
    }
}

fn set_flags(e: &mut GameEntity, on: bool, hand: u8) {
    let cur = match e.meta.get(DATA_LIVING_ENTITY_FLAGS.index) {
        Some(MetaValue::Byte(b)) => *b,
        _ => 0,
    };
    let bits = 1 | if hand == 1 { 2 } else { 0 };
    let next = if on { cur | bits } else { cur & !3 };
    crate::survival::set_meta(e, DATA_LIVING_ENTITY_FLAGS.index, MetaValue::Byte(next));
}

// The item in use was just raised.
fn raised(ctx: &mut PlayerCtx<'_, '_, '_>, hand: u8) {
    set_flags(ctx.player, true, hand);
    let used = ctx.player.player().and_then(|p| p.actions.using.as_ref());
    if let Some(item) = used.map(|u| u.item.clone()) {
        let start = GameEvent::ItemInteractStart;
        vibrate(ctx.player, &item, start, &mut ctx.out.effects);
    }
}

// The block a brush works on. None when an entity is in the way.
fn brushed(ctx: &mut PlayerCtx<'_, '_, '_>, uctx: &UseContext) -> Option<([i32; 3], Dir)> {
    let (pos, face, at) = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        raycast_solid(&level, uctx)?
    };
    (!crate::combat::entity_before(ctx, at)).then_some((pos, face))
}

/// Starts brushing with the item in a hand.
pub(super) fn start_brush(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, hand: u8, item: ItemStack) {
    let uctx = player::air_use(ctx, m, hand, item.clone());
    if brushed(ctx, &uctx).is_none() {
        return;
    }
    let tick = ctx.shared.tick;
    if let Some(p) = ctx.player.player_mut() {
        p.actions.using = Some(Using {
            hand,
            item,
            start: tick,
            duration: 200,
            kind: Kind::Brush,
        });
    }
    raised(ctx, hand);
}

// Wears the item in a hand and puts back what is left. True when it broke.
fn wear_hand(ctx: &mut PlayerCtx<'_, '_, '_>, hand: u8, mut item: ItemStack, amount: i32) -> bool {
    let slot = if hand == 1 { "offhand" } else { "mainhand" };
    let fx = &mut ctx.out.effects;
    let broke = crate::wear::hurt(ctx.player, &mut item, amount, slot, fx);
    set_hand(ctx.player, hand, item);
    broke
}

// One tick of brushing.
fn brush_tick(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, u: &Using, elapsed: i32, held: ItemStack) {
    let uctx = player::air_use(ctx, m, u.hand, held.clone());
    let now = ctx.shared.tick as i64;
    let Some(aimed) = brushed(ctx, &uctx) else {
        stop(ctx.player, &mut ctx.out.effects);
        return;
    };
    if (elapsed + 1) % 10 != 5 {
        return;
    }
    let listed = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        may_use(&level, m, &held, aimed.0)
    };
    if !listed || !player::may_interact(ctx, aimed.0) {
        stop(ctx.player, &mut ctx.out.effects);
        return;
    }
    let (state, stroke) = {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks)
            .acting_for(ctx.player);
        let s = level.block(aimed.0);
        let (sound, _) = magnetite_block::items::brush::sounds(s);
        level.sound_by(Some(ctx.id), player::center(aimed.0), sound, 1.0, 1.0);
        let stroke = magnetite_block::items::brush::brush(&mut level, aimed, &held, ctx.id, now);
        (s, stroke.unwrap_or_default())
    };
    if let Some((at, item)) = stroke.found {
        let id = ctx.shared.entities.reserve_id();
        let mut drop = new_item(id, Vec3::from_array(at), item, None, 0, entity_rng());
        drop.vel = Vec3::ZERO;
        super::dig::offer_drops(ctx, aimed.0, state, vec![drop]);
    }
    if stroke.done && !m.creative() {
        wear_hand(ctx, u.hand, held, 1);
    }
}

/// Starts using the item in a hand for a plugin.
pub(super) fn plugin_start(ctx: &mut PlayerCtx<'_, '_, '_>, hand: u8) {
    let item = player::held(ctx.player, hand);
    let using = ctx
        .player
        .player()
        .is_some_and(|p| p.actions.using.is_some());
    if item.is_empty() || using {
        return;
    }
    let (kind, duration) = use_kind(&item).unwrap_or((Kind::Other, 0));
    let tick = ctx.shared.tick;
    if let Some(p) = ctx.player.player_mut() {
        p.actions.using = Some(Using {
            hand,
            item,
            start: tick,
            duration,
            kind,
        });
    }
    raised(ctx, hand);
}

/// Finishes the item in use for a plugin.
pub(super) fn plugin_complete(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(u) = ctx.player.player().and_then(|p| p.actions.using.clone()) else {
        return;
    };
    let Some(m) = me(ctx.player) else {
        return;
    };
    let held = player::held(ctx.player, u.hand);
    stop(ctx.player, &mut ctx.out.effects);
    // Only food and drinks change when finished.
    if u.kind == Kind::Consume && held.item == u.item.item && !held.is_empty() {
        finish(ctx, &m, &u);
    }
}

/// Stops using the held item without completing it.
pub(super) fn stop(e: &mut GameEntity, fx: &mut Vec<Effect>) {
    let Some(used) = e.player_mut().and_then(|p| p.actions.using.take()) else {
        return;
    };
    set_flags(e, false, 0);
    vibrate(e, &used.item, GameEvent::ItemInteractFinish, fx);
}

/// Tells game event listeners that a player starts or stops using an item.
pub(crate) fn vibrate(e: &GameEntity, item: &ItemStack, what: GameEvent, fx: &mut Vec<Effect>) {
    if use_vibrations(item) {
        crate::gameevents::emit(fx, what, e.pos.to_array(), Some(e.id));
    }
}

// Whether an item is drunk and the sound of it.
fn munching(item: &ItemStack) -> (bool, Option<String>) {
    const DRINK: i32 = 2;
    if let Some(ComponentValue::Consumable(c)) = stack::patched(item, "minecraft:consumable") {
        return (c.animation == DRINK, c.sound.as_ref().and_then(sound_name));
    }
    let v = stack::default_component(item, "minecraft:consumable");
    let text = |key: &str| v.as_ref().and_then(|v| v[key].as_str());
    let sound = text("sound").unwrap_or("minecraft:entity.generic.eat");
    (text("animation") == Some("drink"), Some(sound.to_owned()))
}

// The bite or sip others hear while a player consumes an item.
fn munch(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, item: &ItemStack) {
    let (drink, Some(sound)) = munching(item) else {
        return;
    };
    let mut rng = entity_rng();
    let (volume, pitch) = if drink {
        (0.5, 0.9 + rng.next_float() * 0.1)
    } else {
        let volume = if rng.next_bool() { 0.5 } else { 1.0 };
        (volume, rng.triangle(1.0, 0.2) as f32)
    };
    play_others(ctx, m, (&sound, PLAYERS), volume, pitch);
}

fn consumable_ticks(item: &ItemStack) -> Option<i32> {
    if stack::removed(item, "minecraft:consumable") {
        return None;
    }
    if let Some(ComponentValue::Consumable(c)) = stack::patched(item, "minecraft:consumable") {
        return Some((c.consume_seconds * 20.0) as i32);
    }
    let v = stack::default_component(item, "minecraft:consumable")?;
    Some((v["consume_seconds"].as_f64().unwrap_or(1.6) * 20.0) as i32)
}

fn use_kind(item: &ItemStack) -> Option<(Kind, i32)> {
    if let Some(t) = consumable_ticks(item) {
        return Some((Kind::Consume, t));
    }
    let class = item_components::info(item.item)?.class.as_str();
    match class {
        "BowItem" => Some((Kind::Bow, DRAW)),
        "CrossbowItem" => Some((Kind::Crossbow, DRAW)),
        "TridentItem" => Some((Kind::Trident, DRAW)),
        "SpyglassItem" => Some((Kind::Other, 1200)),
        "BundleItem" => Some((Kind::Bundle, 200)),
        _ if stack::has_component(item, "minecraft:blocks_attacks") => Some((Kind::Shield, DRAW)),
        _ if stack::has_component(item, "minecraft:kinetic_weapon") => Some((Kind::Kinetic, DRAW)),
        _ => None,
    }
}

/// Ticks an item can be used for.
pub(crate) fn use_ticks(item: &ItemStack) -> i32 {
    let class = item_components::info(item.item).map_or("", |i| i.class.as_str());
    match class {
        "BrushItem" => 200,
        "EnderEyeItem" => 0,
        "InstrumentItem" => horn_of(item).map_or(0, |h| (h.seconds * 20.0).floor() as i32),
        _ => use_kind(item).map_or(0, |(_, t)| t),
    }
}

/// Disables the raised shield for some ticks.
pub(crate) fn disable_shield(e: &mut GameEntity, tick: u64, ticks: i32, fx: &mut Vec<Effect>) {
    let slots = e.player().map(|p| [p.inventory.selected, 40]);
    let Some(slots) = slots else { return };
    stop(e, fx);
    let id = e.id;
    let Some(p) = e.player_mut() else { return };
    let mut held = slots.map(|s| p.inventory.slots[s].clone()).into_iter();
    let blocks = |i: &ItemStack| stack::has_component(i, "minecraft:blocks_attacks");
    let Some(item) = held.find(|i| !i.is_empty() && blocks(i)) else {
        return;
    };
    let (name, group) = cooldown_names(&item);
    let Some(ticks) = crate::life_events::cooldown(id, &name, &group, ticks) else {
        return;
    };
    cool(p, &group, tick, ticks);
}

// The names of a stack and of the group that cools down with it.
fn cooldown_names(item: &ItemStack) -> (String, String) {
    let name = format!("minecraft:{}", item_info::item_name(item.item));
    let group = match item_info::component(item, "use_cooldown") {
        Some(ComponentValue::UseCooldown(c)) => c.group.clone(),
        _ => None,
    };
    let group = group.unwrap_or_else(|| name.clone());
    (name, group)
}

// Starts a cooldown and tells the client.
fn cool(p: &mut PlayerSim, group: &str, tick: u64, ticks: i32) {
    p.actions.set_cooldown(group, tick, ticks);
    p.link.send(&magnetite_protocol::packets::play::Cooldown {
        group: group.to_owned(),
        duration: ticks,
    });
}

pub(super) fn on_cooldown(e: &GameEntity, item: &ItemStack, tick: u64) -> bool {
    let group = cooldown_names(item).1;
    e.player()
        .is_some_and(|p| p.actions.cooldown_left(&group, tick) > 0)
}

// Starts the cooldown a used stack asks for.
fn set_cooldown(e: &mut GameEntity, item: &ItemStack, tick: u64) {
    if let Some(ComponentValue::UseCooldown(c)) = item_info::component(item, "use_cooldown") {
        rest(e, item, tick, (c.seconds * 20.0) as i32);
    }
}

/// Hands out what a used up item leaves behind and lets the item rest.
pub(super) fn after_use(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, hand: u8, before: &ItemStack) {
    let left = player::held(ctx.player, hand);
    if let Some(r) = item_info::remainder(before)
        && !m.creative()
        && left.count < before.count
    {
        if left.is_empty() {
            set_hand(ctx.player, hand, r);
        } else {
            super::actions::give(ctx, r);
        }
    }
    set_cooldown(ctx.player, before, ctx.shared.tick);
}

// Lets a stack and its group rest. A stopped cooldown ends on the client too.
fn rest(e: &mut GameEntity, item: &ItemStack, tick: u64, ticks: i32) {
    let (name, group) = cooldown_names(item);
    let asked = crate::life_events::cooldown(e.id, &name, &group, ticks);
    if let Some(p) = e.player_mut() {
        cool(p, &group, tick, asked.unwrap_or(0));
    }
}

// True for items whose use is over with the click.
fn counts_at_once(ctx: &mut PlayerCtx<'_, '_, '_>, item: &ItemStack) -> bool {
    match item_components::info(item.item).map_or("", |i| i.class.as_str()) {
        // A rod only counts when it is cast.
        "FishingRodItem" => crate::fishing::cast_bobber(ctx).is_none(),
        "FoodOnAStickItem" => false,
        "CrossbowItem" => charged(item),
        _ => use_kind(item).is_none_or(|(kind, _)| kind == Kind::Other),
    }
}

/// Handles the use item packet.
pub(super) fn handle(ctx: &mut PlayerCtx<'_, '_, '_>, body: &[u8]) {
    let Ok(pkt) = UseItem::decode(&mut &body[..]) else {
        return;
    };
    super::ack(ctx.player, pkt.sequence);
    let Some(mut m) = me(ctx.player) else {
        return;
    };
    let hand = if pkt.hand == EntityHand::Off { 1 } else { 0 };
    let item = player::held(ctx.player, hand);
    if item.is_empty() || m.spectator() {
        return;
    }
    if pkt.yaw.is_finite() && pkt.pitch.is_finite() {
        ctx.player.yaw = mth::wrap_degrees(pkt.yaw);
        ctx.player.pitch = mth::wrap_degrees(pkt.pitch).clamp(-90.0, 90.0);
        m.yaw = ctx.player.yaw;
        m.pitch = ctx.player.pitch;
    }
    // Plugins hear of the click even when the item still rests.
    let denied = super::click::use_denied(ctx, hand, &item);
    crate::plugins::adopt(ctx);
    let item = player::held(ctx.player, hand);
    if denied || item.is_empty() {
        return;
    }
    let tick = ctx.shared.tick;
    if on_cooldown(ctx.player, &item, tick) {
        return;
    }
    let used = item.item;
    let counts = counts_at_once(ctx, &item);
    let before = item.clone();
    let result = use_item(ctx, &m, hand, item);
    if result.consumes() && use_ticks(&before) == 0 {
        after_use(ctx, &m, hand, &before);
    }
    if result.consumes() && counts {
        crate::stats::item(ctx.player, crate::stats::Kind::Used, used, 1);
    }
    if result == UseResult::Success {
        super::place::swing(ctx, hand);
        crate::combat::reset_strength(ctx.player);
    }
}

fn use_item(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, hand: u8, item: ItemStack) -> UseResult {
    let class = item_components::info(item.item).map_or("", |i| i.class.as_str());
    let tick = ctx.shared.tick;
    let iname = stack::item_name(item.item);
    if let Some(ok) = crate::vehicles::use_in_air(ctx, iname, hand, &item, m.eye, m.yaw, m.pitch) {
        return if ok {
            UseResult::Success
        } else {
            UseResult::Fail
        };
    }
    match class {
        "BucketItem" | "MobBucketItem" => return bucket(ctx, m, hand, item),
        "SpawnEggItem" => return super::place::spawn_egg_on_water(ctx, m, hand, item),
        "InstrumentItem" => return goat_horn(ctx, m, hand, item),
        "EmptyMapItem" => return empty_map(ctx, m, hand, item),
        "PlaceOnFluidBlockItem" => return super::place::place_on_water(ctx, m, hand, item),
        "SnowballItem" | "EggItem" | "EnderpearlItem" | "ExperienceBottleItem" | "IceBallItem" => {
            return throw(ctx, m, hand, item, class);
        }
        "WindChargeItem" => return wind_charge(ctx, m, hand, item),
        "CrossbowItem" if charged(&item) => return shoot_crossbow(ctx, m, hand, item),
        "EnderEyeItem" => return ender_eye(ctx, m, hand, item),
        "BottleItem" => return crate::bottles::fill(ctx, m, hand, &item),
        "KnowledgeBookItem" => return knowledge_book(ctx, m, hand, item),
        "WrittenBookItem" | "WritableBookItem" => {
            let open = GameOp::OpenBook { player: m.id, hand };
            ctx.out.effects.push(Effect::Game(open));
            return UseResult::Success;
        }
        "FoodOnAStickItem" => return food_on_a_stick(ctx, hand, item),
        _ => {}
    }
    let how = use_kind(&item);
    // Only the plain uses come after wearing the item.
    if matches!(how, None | Some((Kind::Shield | Kind::Kinetic, _)))
        && let Some(r) = equip(ctx, m, hand, &item)
    {
        return r;
    }
    let Some((kind, duration)) = how else {
        return UseResult::Pass;
    };
    match kind {
        Kind::Consume => {
            let can_always = item_info::food(&item).is_none_or(|f| f.can_always_eat);
            let hungry = crate::survival::state(ctx.player).is_some_and(|s| s.food < 20);
            let food = item_info::food(&item).is_some();
            if food && !m.creative() && !can_always && !hungry {
                return UseResult::Fail;
            }
        }
        Kind::Bow | Kind::Crossbow if !m.creative() && find_ammo(ctx.player, &item).is_none() => {
            return UseResult::Fail;
        }
        Kind::Trident => {
            let worn =
                stack::is_damageable(&item) && stack::damage(&item) >= stack::max_damage(&item) - 1;
            let spins = enchant_values::spin_strength(&item, &mut ctx.player.rng) > 0.0;
            if worn || spins && !in_water_or_rain(ctx) {
                return UseResult::Fail;
            }
        }
        _ => {}
    }
    if kind == Kind::Kinetic {
        crate::combat::start_charge(ctx, &item);
    }
    if let Some(p) = ctx.player.player_mut() {
        p.actions.using = Some(Using {
            hand,
            item,
            start: tick,
            duration,
            kind,
        });
    }
    raised(ctx, hand);
    if is_spyglass(&player::held(ctx.player, hand)) {
        let name = "minecraft:item.spyglass.use";
        play_others(ctx, m, (name, PLAYERS), 1.0, 1.0);
    }
    UseResult::Consume
}

/// Takes water from the block a player looks at. True when there was some.
pub(crate) fn aimed_water(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    item: &ItemStack,
) -> bool {
    let look = player::air_use(ctx, m, hand, item.clone());
    let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
    let hit = raycast(&level, &look, true);
    let wet = |pos: &Pos| fluid_at(&level, *pos).is_some_and(|f| f.is_water());
    let Some(pos) = hit.map(|h| h.0).filter(wet) else {
        return false;
    };
    drop(level);
    if !player::may_interact(ctx, pos) {
        return false;
    }
    let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
    magnetite_block::game_event(&mut level, GameEvent::FluidPickup, pos, Some(m.id), None);
    true
}

// Items whose use makes vibrations.
fn use_vibrations(item: &ItemStack) -> bool {
    matches!(
        item_info::component(item, "use_effects"),
        Some(ComponentValue::UseEffects(u)) if u.interact_vibrations
    )
}

// Teaches the recipes a knowledge book holds. A book without them is spent too.
fn knowledge_book(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    mut item: ItemStack,
) -> UseResult {
    let known = magnetite_inventory::recipe::recipes();
    let names: Option<Vec<String>> = match item_info::component(&item, "recipes") {
        Some(ComponentValue::Nbt(Tag::List(all))) => {
            let names = all.iter().map(|t| t.as_str().map(full_name));
            let known = |n: &String| known.get(n).is_some();
            names.map(|n| n.filter(known)).collect()
        }
        _ => None,
    };
    if !m.creative() {
        item.count -= 1;
        set_hand(ctx.player, hand, item);
    }
    match names {
        Some(names) if !names.is_empty() => {
            crate::containers::set_recipes(ctx.player, true, &names);
            UseResult::Success
        }
        _ => UseResult::Fail,
    }
}

// A name with its namespace.
fn full_name(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

// Using an empty map makes a filled map around the player.
fn empty_map(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, hand: u8, mut item: ItemStack) -> UseResult {
    if m.spectator() {
        return UseResult::Pass;
    }
    let Some(maps) = ctx.player.player().map(|p| p.maps.clone()) else {
        return UseResult::Pass;
    };
    let map = maps.lock().create(
        ctx.player.pos.x.floor(),
        ctx.player.pos.z.floor(),
        0,
        true,
        false,
        crate::dimension::name(ctx.player.dim),
    );
    crate::maps::announce(&maps);
    let map = magnetite_entity::work_hooks::map_filled(ctx.id, &item, map);
    if !m.creative() {
        item.count -= 1;
    }
    play(
        ctx,
        m,
        "minecraft:ui.cartography_table.take_result",
        1.0,
        1.0,
    );
    if item.count <= 0 {
        set_hand(ctx.player, hand, map);
    } else {
        set_hand(ctx.player, hand, item);
        let rest = crate::containers::give(ctx.player, map);
        if !rest.is_empty() {
            super::inv::throw(ctx, rest, false);
        }
    }
    UseResult::Success
}

// Armor and other equippable items swap with the worn piece on use.
fn equip(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, hand: u8, item: &ItemStack) -> Option<UseResult> {
    let name = item_info::equip_slot(item)?;
    let slot = match name {
        "feet" => 36,
        "legs" => 37,
        "chest" => 38,
        "head" => 39,
        "offhand" => 40,
        _ => return None,
    };
    if !item_info::equippable(item)?.swappable {
        return None;
    }
    if !item_info::may_wear(item, ctx.player.kind.id) {
        return Some(UseResult::Pass);
    }
    let worn = ctx.player.player()?.inventory.slots[slot].clone();
    if m.spectator() {
        return Some(UseResult::Pass);
    }
    let bound = !m.creative() && enchant_fx::has_component(&worn, "prevent_armor_change");
    if bound || same_stack(item, &worn) {
        return Some(UseResult::Fail);
    }
    if crate::deeds::equipment_swap(ctx.id, item, name, &worn) {
        crate::player_events::resync_hands(ctx.player);
        return Some(UseResult::Fail);
    }
    let mut one = item.clone();
    one.count = 1;
    player::set_slot(ctx.player, slot, one);
    let mut left = item.clone();
    if !m.creative() {
        left.count -= 1;
    }
    if left.count <= 0 || item.count == 1 && !worn.is_empty() {
        set_hand(ctx.player, hand, worn);
    } else {
        set_hand(ctx.player, hand, left);
        if !worn.is_empty() {
            let rest = crate::containers::give(ctx.player, worn);
            if !rest.is_empty() {
                super::inv::throw(ctx, rest, false);
            }
        }
    }
    let index = crate::player_equip::index_of(slot)?;
    let sound = ctx.player.equip_sound(index, item, ctx.shared.tick as i64);
    ctx.out.effects.extend(sound);
    Some(UseResult::Success)
}

fn bucket(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, hand: u8, item: ItemStack) -> UseResult {
    let mut uctx = player::air_use(ctx, m, hand, item.clone());
    if !may_use_bucket(ctx, m, &uctx) {
        resend_bucket_blocks(ctx, &uctx);
        return UseResult::Fail;
    }
    let r = {
        let mut level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        magnetite_block::items::bucket::use_item(&mut level, &mut uctx)
    };
    // A cancelled bucket event leaves the client with its guess.
    if r == UseResult::Fail
        && (player_hooks::bucket_listening(true) || player_hooks::bucket_listening(false))
    {
        resend_bucket_blocks(ctx, &uctx);
    }
    if r.consumes() && uctx.item != item {
        set_hand(ctx.player, hand, uctx.item.clone());
    }
    let actions = std::mem::take(&mut uctx.actions);
    super::actions::run(ctx, actions);
    r
}

// True when a player may use a bucket on the block it aims at and on the block it fills.
fn may_use_bucket(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, uctx: &UseContext) -> bool {
    let content = match content_of(uctx.item.item) {
        None | Some(Content::PowderSnow) => return true,
        Some(content) => content,
    };
    let takes = content == Content::Empty;
    let (aim, listed) = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        let aim = raycast(&level, uctx, takes);
        let listed = aim.is_none_or(|(pos, _)| may_use(&level, m, &uctx.item, pos));
        (aim, listed)
    };
    aim.is_none_or(|(pos, face)| {
        let filled = offset(pos, face);
        listed && player::may_interact(ctx, pos) && (takes || player::may_interact(ctx, filled))
    })
}

// The blocks a bucket aims at and the hands.
fn resend_bucket_blocks(ctx: &mut PlayerCtx<'_, '_, '_>, uctx: &UseContext) {
    let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
    for fluids in [true, false] {
        if let Some((pos, face)) = raycast(&level, uctx, fluids) {
            player::send_block(ctx.player, &level, pos);
            player::send_block(ctx.player, &level, offset(pos, face));
        }
    }
    drop(level);
    crate::player_events::resync_hands(ctx.player);
}

// Snowballs, eggs, pearls and bottles fly off along the view.
fn throw(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    mut item: ItemStack,
    class: &str,
) -> UseResult {
    let (what, sound, source) = match class {
        "SnowballItem" => (Throwable::Snowball, "snowball", NEUTRAL),
        "EggItem" => (Throwable::Egg, "egg", PLAYERS),
        "IceBallItem" => (Throwable::IceBall, "ice_ball", PLAYERS),
        "EnderpearlItem" => (Throwable::EnderPearl, "ender_pearl", NEUTRAL),
        _ => (Throwable::ExperienceBottle, "experience_bottle", NEUTRAL),
    };
    let (power, offset) = match what {
        Throwable::ExperienceBottle => (0.7, -20.0),
        _ => (1.5, 0.0),
    };
    let id = ctx.shared.entities.reserve_id();
    let pos = Vec3::new(m.eye[0], m.eye[1] - 0.1, m.eye[2]);
    let dir = mth::throw_vector(m.yaw, m.pitch, offset);
    let owner = Some(m.id);
    let mut e = throw_item_along(
        id,
        what,
        (pos, dir),
        (power, 1.0),
        owner,
        true,
        entity_rng(),
    );
    crate::deeds::carry(ctx.player, &mut e);
    // The projectile carries one of the thrown stack with its components.
    magnetite_entity::set_thrown_item(&mut e, &item);
    // A cancelled launch keeps the item and makes no sound.
    let Some((e, spent)) = crate::deeds::launch(e, ctx.id, &item) else {
        crate::player_events::resync_hands(ctx.player);
        return UseResult::Fail;
    };
    ctx.out.effects.push(Effect::Spawn(Box::new(e)));
    let r = ctx.player.rng.next_float();
    if let Some(packet) = sound_packet(
        &format!("minecraft:entity.{sound}.throw"),
        source,
        Vec3::new(m.pos[0], m.pos[1], m.pos[2]),
        0.5,
        0.4 / (r * 0.4 + 0.8),
        ctx.shared.tick as i64,
    ) {
        ctx.out.effects.push(Effect::Sound {
            pos: Vec3::new(m.pos[0], m.pos[1], m.pos[2]),
            packet,
        });
    }
    if !spent {
        crate::player_events::resync_hands(ctx.player);
    } else if !m.creative() {
        item.count -= 1;
        set_hand(ctx.player, hand, item);
    }
    UseResult::Success
}

// A wind charge flies off along the view.
fn wind_charge(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    mut item: ItemStack,
) -> UseResult {
    let id = ctx.shared.entities.reserve_id();
    let feet = Vec3::new(m.pos[0], m.pos[1], m.pos[2]);
    let mut e =
        magnetite_entity::throw_wind_charge(id, feet, m.eye[1], m.yaw, m.pitch, m.id, entity_rng());
    crate::deeds::carry(ctx.player, &mut e);
    let Some((e, spent)) = crate::deeds::launch(e, ctx.id, &item) else {
        crate::player_events::resync_hands(ctx.player);
        return UseResult::Fail;
    };
    ctx.out.effects.push(Effect::Spawn(Box::new(e)));
    let r = ctx.player.rng.next_float();
    if let Some(packet) = sound_packet(
        "minecraft:entity.wind_charge.throw",
        magnetite_entity::NEUTRAL,
        feet,
        0.5,
        0.4 / (r * 0.4 + 0.8),
        ctx.shared.tick as i64,
    ) {
        ctx.out.effects.push(Effect::Sound { pos: feet, packet });
    }
    if !spent {
        crate::player_events::resync_hands(ctx.player);
    } else if !m.creative() {
        item.count -= 1;
        set_hand(ctx.player, hand, item);
    }
    UseResult::Success
}

// A carrot or warped fungus on a stick boosts the pig or strider it steers.
fn food_on_a_stick(ctx: &mut PlayerCtx<'_, '_, '_>, hand: u8, item: ItemStack) -> UseResult {
    let (mount, cost) = if stack::is_item(&item, "minecraft:carrot_on_a_stick") {
        ("minecraft:pig", 7)
    } else {
        ("minecraft:strider", 1)
    };
    let held = crate::mounts::held_items(ctx.player);
    let boosted = ctx.player.vehicle.is_some_and(|vid| {
        let covered = ctx
            .shared
            .entities
            .published(vid)
            .map(|p| p.read())
            .is_some_and(|s| {
                ctx.lease
                    .covers(magnetite_world::ChunkPos::new(s.chunk_x, s.chunk_z))
            });
        // Safe because the mount sits in a chunk of this lease and is not the player.
        let v = covered
            .then(|| unsafe { ctx.shared.entities.get_unchecked(vid) })
            .flatten();
        v.is_some_and(|v| {
            v.kind.name == mount
                && v.passengers.first() == Some(&ctx.id)
                && v.steered_by_rider(&held)
                && v.steer_boost()
        })
    });
    if !boosted {
        crate::stats::item(ctx.player, crate::stats::Kind::Used, item.item, 1);
        return UseResult::Pass;
    }
    let parts = item.components.clone();
    if wear_hand(ctx, hand, item, cost) {
        // A worn out stick leaves its fishing rod.
        let mut rod = stack::stack_of("minecraft:fishing_rod", 1);
        rod.components = parts;
        magnetite_inventory::stack::clear_component(&mut rod, "damage");
        set_hand(ctx.player, hand, rod);
    }
    super::place::swing(ctx, hand);
    UseResult::Pass
}

// An eye of ender flies to a stronghold unless the player aims at an end portal frame.
fn ender_eye(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, hand: u8, item: ItemStack) -> UseResult {
    let uctx = player::air_use(ctx, m, hand, item);
    let frame = {
        let level = player::level(&mut *ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
        raycast(&level, &uctx, false).is_some_and(|(pos, _)| {
            magnetite_block::state::name(level.block(pos)) == "minecraft:end_portal_frame"
        })
    };
    if frame {
        return UseResult::Pass;
    }
    // The throw.
    ctx.out
        .effects
        .push(Effect::Game(magnetite_entity::GameOp::EyeOfEnder {
            player: m.id,
            hand,
        }));
    UseResult::Pass
}

// Goat horns play one of eight calls and then rest for seven seconds.
fn sound_name(sound: &SoundEvent) -> Option<String> {
    match sound {
        Holder::Reference(id) => magnetite_data::registries::SOUND_EVENT
            .name(*id as u32)
            .map(str::to_owned),
        Holder::Direct(s) => Some(s.id.clone()),
    }
}

// What a horn plays.
struct Horn {
    sound: String,
    seconds: f32,
    range: f32,
    wear: i32,
}

fn horn_of(item: &ItemStack) -> Option<Horn> {
    if stack::removed(item, "minecraft:instrument") {
        return None;
    }
    let name = match stack::patched(item, "minecraft:instrument") {
        Some(ComponentValue::Instrument(Holder::Direct(d))) => {
            let sound = sound_name(&d.sound)?;
            return Some(Horn {
                sound,
                seconds: d.use_duration,
                range: d.range,
                wear: d.durability_damage,
            });
        }
        Some(ComponentValue::Instrument(Holder::Reference(id))) => {
            let reg = magnetite_data::network::registry("minecraft:instrument")?;
            reg.entries.get(*id as usize)?.id.clone()
        }
        _ if stack::removed(item, "minecraft:instrument") => return None,
        _ => stack::default_component(item, "minecraft:instrument")?
            .as_str()?
            .to_owned(),
    };
    let short = name.strip_prefix("minecraft:").unwrap_or(&name);
    let json = magnetite_data::files::data_json(&format!("instrument/{short}.json"))?;
    let number = |key: &str| json[key].as_f64().unwrap_or(0.0) as f32;
    Some(Horn {
        sound: json["sound_event"].as_str()?.to_owned(),
        seconds: number("use_duration"),
        range: number("range"),
        wear: json["durability_damage"].as_i64().unwrap_or(0) as i32,
    })
}

// Blowing a horn plays its own instrument and rests the item that long.
fn goat_horn(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, hand: u8, item: ItemStack) -> UseResult {
    let Some(horn) = horn_of(&item) else {
        return UseResult::Fail;
    };
    let ticks = (horn.seconds * 20.0).floor() as i32;
    let loud = horn.range / 16.0;
    play_others(ctx, m, (&horn.sound, RECORDS), loud, 1.0);
    let at = ctx.player.pos.to_array();
    crate::gameevents::emit(
        &mut ctx.out.effects,
        GameEvent::InstrumentPlay,
        at,
        Some(ctx.id),
    );
    let tick = ctx.shared.tick;
    rest(ctx.player, &item, tick, ticks);
    if let Some(p) = ctx.player.player_mut() {
        p.actions.using = Some(Using {
            hand,
            item,
            start: tick,
            duration: ticks,
            kind: Kind::Other,
        });
    }
    raised(ctx, hand);
    if horn.wear > 0 {
        let slot = if hand == 1 { "offhand" } else { "mainhand" };
        let mut rng = entity_rng();
        crate::combat::wear_slot(ctx.player, slot, horn.wear, &mut rng, &mut ctx.out.effects);
    }
    UseResult::Consume
}

fn charged(item: &ItemStack) -> bool {
    !crossbow::charged(item).is_empty()
}

// What a bow or crossbow shoots next. A crossbow takes rockets from the hands too.
fn find_ammo(e: &GameEntity, weapon: &ItemStack) -> Option<(usize, ItemStack)> {
    let p = e.player()?;
    let crossbow = stack::is_item(weapon, "minecraft:crossbow");
    let hands = [magnetite_inventory::menu::OFFHAND, p.inventory.selected];
    let fits = |i: usize, s: &ItemStack| {
        !s.is_empty()
            && (stack::item_in_tag("minecraft:arrows", s.item)
                || crossbow && hands.contains(&i) && stack::is_item(s, "minecraft:firework_rocket"))
    };
    hands
        .into_iter()
        .chain(0..36)
        .map(|i| (i, &p.inventory.slots[i]))
        .find(|(i, s)| fits(*i, s) && crate::deeds::ready_arrow(e.id, weapon, s))
        .map(|(i, s)| (i, s.clone()))
}

fn arrow_entity(item: &ItemStack) -> &'static str {
    if stack::is_item(item, "minecraft:spectral_arrow") {
        "minecraft:spectral_arrow"
    } else {
        "minecraft:arrow"
    }
}

// The facts of a bow or crossbow shot for the shoot bow event.
struct BowShot<'a> {
    hand: u8,
    force: f32,
    ammo: &'a ItemStack,
}

// Asks plugins about one shot projectile. None when cancelled.
fn shoot_bow_event(
    m: &Me,
    weapon: &ItemStack,
    shot: &BowShot<'_>,
    e: Fresh,
    consume: bool,
) -> Option<Loosed> {
    if !hooks::shoot_bow_listening() {
        return Some(Loosed {
            projectile: Some(e),
            consume,
        });
    }
    let id = e.id;
    let me = Named {
        id: m.id,
        kind: "minecraft:player",
        pos: Vec3::from_array(m.pos),
    };
    let ammo = ItemStack {
        count: 1,
        ..shot.ammo.clone()
    };
    let shot = hooks::Shot {
        shooter: me,
        bow: weapon,
        ammo: &ammo,
        hand: shot.hand,
        force: shot.force,
        consume,
    };
    let loosed = hooks::shoot_bow(&shot, e);
    if loosed.as_ref().is_none_or(|l| l.projectile.is_none()) {
        crate::fresh::forget(id);
    }
    loosed
}

// What a shot draws from the ammo of a player. The first one costs some of it.
fn draw(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    weapon: &ItemStack,
    ammo: &ItemStack,
    cost: i32,
) -> Vec<ItemStack> {
    let who = crate::combat::loot_of(ctx.player);
    let at = ctx.player.pos;
    let count = enchant_values::projectile_count(weapon, &who, at, &mut ctx.player.rng);
    crossbow::drawn(ammo, cost, count)
}

// How far a volley of a player spreads.
fn volley_spread(ctx: &mut PlayerCtx<'_, '_, '_>, weapon: &ItemStack) -> f64 {
    let who = crate::combat::loot_of(ctx.player);
    let at = ctx.player.pos;
    enchant_values::projectile_spread(weapon, &who, at, &mut ctx.player.rng)
}

// Leaves an arrow only creative players may take.
fn spare(e: &mut Fresh) {
    if let Some(ThingKind::Arrow { pickup, .. }) = e.thing_mut().map(|t| &mut t.kind)
        && *pickup == Pickup::Yes
    {
        *pickup = Pickup::CreativeOnly;
    }
}

// Shoots the arrows a bow drew. Returns whether they cost ammo and none when plugins stopped the first.
fn shoot_bow(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    (hand, bow): (u8, &mut ItemStack),
    loads: &[ItemStack],
    (power, costs): (f32, bool),
) -> Option<bool> {
    let wide = volley_spread(ctx, bow);
    let mut used = costs;
    for (i, ammo) in loads.iter().enumerate() {
        let turn = crossbow::angle(i, loads.len(), wide) as f32;
        let mut e = shoot_arrow(
            ctx.shared.entities.reserve_id(),
            arrow_entity(ammo),
            Vec3::new(m.eye[0], m.eye[1] - 0.1, m.eye[2]),
            mth::view_vector(m.yaw + turn, m.pitch),
            power * 3.0,
            1.0,
            Some(m.id),
            true,
            crossbow::pickup_of(ammo, Pickup::Yes),
            power >= 1.0,
            entity_rng(),
        );
        crate::deeds::carry(ctx.player, &mut e);
        e.shot_from(bow, Some(ammo));
        let force = power;
        let shot = BowShot { hand, force, ammo };
        // A cancel stops this arrow and the ones after it.
        let loosed = shoot_bow_event(m, bow, &shot, e, costs && i == 0);
        let first = i == 0;
        let Some(loosed) = loosed else {
            if first {
                return None;
            }
            break;
        };
        if first {
            used = loosed.consume;
        }
        if let Some(mut e) = loosed.projectile {
            if first && !used {
                spare(&mut e);
            }
            // A cancelled launch acts like a cancelled shot and keeps the ammo.
            let Some(e) = crate::spawn_hooks::launch_now(e) else {
                if first {
                    crate::player_events::resync_hands(ctx.player);
                    return None;
                }
                break;
            };
            ctx.out.effects.push(Effect::Spawn(Box::new(e)));
        }
        let slot = if hand == 1 { "offhand" } else { "mainhand" };
        if crate::wear::hurt(ctx.player, bow, 1, slot, &mut ctx.out.effects) {
            break;
        }
    }
    Some(used)
}

// Throws a trident. Returns whether it leaves the hand and none when plugins stopped it.
fn throw_trident(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, item: &ItemStack) -> Option<bool> {
    let pickup = if m.creative() {
        Pickup::CreativeOnly
    } else {
        Pickup::Yes
    };
    let at = Vec3::new(m.eye[0], m.eye[1] - 0.1, m.eye[2]);
    let mut e = shoot_arrow(
        ctx.shared.entities.reserve_id(),
        "minecraft:trident",
        at,
        mth::view_vector(m.yaw, m.pitch),
        2.5,
        1.0,
        Some(m.id),
        true,
        pickup,
        false,
        entity_rng(),
    );
    crate::deeds::carry(ctx.player, &mut e);
    e.shot_from(item, None);
    let Some((e, spent)) = crate::deeds::launch(e, ctx.id, item) else {
        crate::player_events::resync_hands(ctx.player);
        return None;
    };
    ctx.out.effects.push(Effect::Spawn(Box::new(e)));
    let sound = enchant_values::trident_sound(item);
    let seed = ctx.shared.tick as i64;
    if let Some(packet) = sound_packet(&sound, PLAYERS, at, 1.0, 1.0, seed) {
        ctx.out.effects.push(Effect::Sound { pos: at, packet });
    }
    Some(spent)
}

fn play(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, name: &str, volume: f32, pitch: f32) {
    let at = Vec3::new(m.pos[0], m.pos[1], m.pos[2]);
    if let Some(packet) = sound_packet(name, 7, at, volume, pitch, ctx.shared.tick as i64) {
        ctx.out.effects.push(Effect::Sound { pos: at, packet });
    }
}

// Plays a sound for everyone but the player.
fn play_others(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    (name, source): (&str, i32),
    volume: f32,
    pitch: f32,
) {
    let pos = Vec3::new(m.pos[0], m.pos[1], m.pos[2]);
    let seed = ctx.shared.tick as i64;
    if let Some(packet) = sound_packet(name, source, pos, volume, pitch, seed) {
        let player = ctx.id;
        ctx.out.effects.push(Effect::SoundExcept {
            pos,
            packet,
            player,
        });
    }
}

// How much of its ammo a shot of a player uses up.
fn ammo_cost(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, weapon: &ItemStack, ammo: &ItemStack) -> i32 {
    if m.creative() {
        return 0;
    }
    enchant_values::ammo_use(weapon, ammo, &mut ctx.player.rng)
}

// Takes what a shot cost from the slot of its ammo.
fn use_ammo(ctx: &mut PlayerCtx<'_, '_, '_>, slot: usize, mut ammo: ItemStack, cost: i32) {
    if cost > 0 {
        ammo.count -= cost;
        player::set_slot(ctx.player, slot, ammo);
    }
}

// One projectile of a loaded crossbow on its way.
fn bolt(
    ctx: &PlayerCtx<'_, '_, '_>,
    m: &Me,
    bow: &ItemStack,
    ammo: &ItemStack,
    (power, turn): (f32, f64),
) -> Fresh {
    let id = ctx.shared.entities.reserve_id();
    let yaw = f64::from(m.yaw).to_radians();
    let side = Vec3::new(yaw.cos(), 0.0, yaw.sin());
    let (sin, cos) = turn.to_radians().sin_cos();
    let dir = mth::view_vector(m.yaw, m.pitch) * cos + side * sin;
    let from = |down: f64| Vec3::new(m.eye[0], m.eye[1] - down, m.eye[2]);
    let (owner, rng) = (Some(m.id), entity_rng());
    if is_rocket(ammo) {
        let (at, shot) = (from(0.15), Some((dir, power)));
        return new_firework(id, ammo.clone(), at, owner, true, None, shot, rng);
    }
    let pick = crossbow::pickup_of(ammo, Pickup::Yes);
    let kind = arrow_entity(ammo);
    let mut e = shoot_arrow(
        id,
        kind,
        from(0.1),
        dir,
        power,
        1.0,
        owner,
        true,
        pick,
        true,
        rng,
    );
    e.shot_from(bow, Some(ammo));
    e.hits_like_a_bolt();
    e
}

fn is_rocket(item: &ItemStack) -> bool {
    stack::is_item(item, "minecraft:firework_rocket")
}

// Shoots everything a crossbow holds.
fn shoot_crossbow(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    mut item: ItemStack,
) -> UseResult {
    let loads = crossbow::charged(&item);
    let power = if loads.iter().any(is_rocket) {
        1.6
    } else {
        3.15
    };
    crossbow::set_charged(&mut item, Vec::new());
    let wide = volley_spread(ctx, &item);
    for (i, ammo) in loads.iter().enumerate() {
        let turn = crossbow::angle(i, loads.len(), wide);
        let e = bolt(ctx, m, &item, ammo, (power, turn));
        let pitch = crossbow::shot_pitch(&mut ctx.player.rng, i);
        play(ctx, m, "minecraft:item.crossbow.shoot", 1.0, pitch);
        let shot = BowShot {
            hand,
            force: 1.0,
            ammo,
        };
        // A cancelled shot or launch ends the volley and leaves the crossbow empty.
        let Some(loosed) = shoot_bow_event(m, &item, &shot, e, true) else {
            break;
        };
        if let Some(e) = loosed.projectile {
            let Some(e) = crate::spawn_hooks::launch_now(e) else {
                crate::player_events::resync_hands(ctx.player);
                break;
            };
            ctx.out.effects.push(Effect::Spawn(Box::new(e)));
        }
        let wear = if is_rocket(ammo) { 3 } else { 1 };
        let slot = if hand == 1 { "offhand" } else { "mainhand" };
        let fx = &mut ctx.out.effects;
        if crate::wear::hurt(ctx.player, &mut item, wear, slot, fx) {
            break;
        }
    }
    crate::advancements::fire(ctx.player, "minecraft:shot_crossbow", || {
        vec![(
            "item",
            crate::advancements::Arg::Item(crate::advancements::ItemF::of(&item)),
        )]
    });
    set_hand(ctx.player, hand, item);
    UseResult::Consume
}

// The sound of a spyglass that comes down.
fn lower_spyglass(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, item: &ItemStack) {
    if is_spyglass(item) {
        let name = "minecraft:item.spyglass.stop_using";
        play_others(ctx, m, (name, PLAYERS), 1.0, 1.0);
    }
}

fn is_spyglass(item: &ItemStack) -> bool {
    item_components::info(item.item).is_some_and(|i| i.class == "SpyglassItem")
}

/// Releases a drawn bow or trident or cancels eating.
pub(super) fn release(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(u) = ctx.player.player().and_then(|p| p.actions.using.clone()) else {
        return;
    };
    let Some(m) = me(ctx.player) else {
        return;
    };
    let tick = ctx.shared.tick;
    let held = player::held(ctx.player, u.hand);
    let elapsed = tick.saturating_sub(u.start) as i32;
    crate::life_events::stop_using(ctx.id, &u.item, elapsed);
    stop(ctx.player, &mut ctx.out.effects);
    if held.item != u.item.item {
        return;
    }
    lower_spyglass(ctx, &m, &held);
    let before = held.clone();
    let used = match u.kind {
        Kind::Bow => release_bow(ctx, &m, u.hand, held, u.pulled(elapsed)),
        Kind::Trident => release_trident(ctx, &m, u.hand, held, u.pulled(elapsed)),
        _ => false,
    };
    if used {
        after_use(ctx, &m, u.hand, &before);
    }
}

fn release_bow(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    mut bow: ItemStack,
    elapsed: i32,
) -> bool {
    let ammo = find_ammo(ctx.player, &bow);
    if ammo.is_none() && !m.creative() {
        return false;
    }
    let f = elapsed as f32 / 20.0;
    let power = ((f * f + f * 2.0) / 3.0).min(1.0);
    if power < 0.1 {
        return false;
    }
    let real = ammo.is_some();
    let (slot, arrow) = ammo.unwrap_or((0, stack::stack_of("minecraft:arrow", 1)));
    let cost = if real {
        ammo_cost(ctx, m, &bow, &arrow)
    } else {
        0
    };
    let loads = draw(ctx, &bow, &arrow, cost);
    crate::stats::item(ctx.player, crate::stats::Kind::Used, bow.item, 1);
    let mut used = false;
    if !loads.is_empty() {
        let fired = shoot_bow(ctx, m, (hand, &mut bow), &loads, (power, cost > 0));
        // A cancelled shot uses no arrow, makes no sound and spares the bow.
        let Some(spent) = fired else {
            return false;
        };
        used = spent;
    }
    let r = ctx.player.rng.next_float();
    play(
        ctx,
        m,
        "minecraft:entity.arrow.shoot",
        1.0,
        1.0 / (r * 0.4 + 1.2) + power * 0.5,
    );
    // The shoot bow listeners decide whether the arrow is used.
    if used {
        use_ammo(ctx, slot, arrow, cost);
    }
    set_hand(ctx.player, hand, bow);
    true
}

// Pulls the string of a crossbow and loads it once it is tight.
fn pull_crossbow(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    mut item: ItemStack,
    elapsed: i32,
) {
    let need = enchant_values::load_ticks(&item, &mut ctx.player.rng);
    for sound in crossbow::creaks(&item, elapsed, need) {
        play(ctx, m, &sound, 0.5, 1.0);
    }
    if elapsed < need.max(1) || charged(&item) {
        return;
    }
    let Some(consume) = crate::deeds::load_crossbow(ctx.player, &item, hand) else {
        crate::player_events::resync_hands(ctx.player);
        return;
    };
    let ammo = find_ammo(ctx.player, &item);
    if ammo.is_none() && !m.creative() {
        return;
    }
    let (slot, arrow) = ammo.unwrap_or((0, stack::stack_of("minecraft:arrow", 1)));
    let cost = if consume {
        ammo_cost(ctx, m, &item, &arrow)
    } else {
        0
    };
    let loads = draw(ctx, &item, &arrow, cost);
    if loads.is_empty() {
        return;
    }
    crossbow::set_charged(&mut item, loads);
    use_ammo(ctx, slot, arrow, cost);
    let click = enchant_values::load_sounds(&item).end;
    set_hand(ctx.player, hand, item);
    // Paper leaves out the sound when the ammo is spared.
    if !consume {
        crate::player_events::resync_hands(ctx.player);
        return;
    }
    let pitch = 1.0 / (ctx.player.rng.next_float() * 0.5 + 1.0) + 0.2;
    if let Some(sound) = click {
        play(ctx, m, &sound, 1.0, pitch);
    }
}

fn release_trident(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    mut item: ItemStack,
    elapsed: i32,
) -> bool {
    if elapsed < 10 {
        return false;
    }
    let strength = enchant_values::spin_strength(&item, &mut ctx.player.rng);
    let spins = strength > 0.0;
    // A spin needs water or rain and no vehicle.
    if spins && !(in_water_or_rain(ctx) && ctx.player.vehicle.is_none()) {
        return false;
    }
    // A trident one use from breaking does nothing.
    if stack::is_damageable(&item) && stack::damage(&item) >= stack::max_damage(&item) - 1 {
        return false;
    }
    crate::stats::item(ctx.player, crate::stats::Kind::Used, item.item, 1);
    if spins {
        let push = mth::view_vector(ctx.player.yaw, ctx.player.pitch) * f64::from(strength);
        if crate::life_events::riptide_refused(ctx.id, &item, push) {
            crate::player_events::tell_motion(ctx.player);
            crate::player_events::resync_hands(ctx.player);
            return false;
        }
    }
    let whole = item.clone();
    crate::wear::hurt_safely(ctx.player, &mut item, 1);
    if spins {
        // The client launches itself along the view.
        let spun = item.clone();
        let sound = enchant_values::trident_sound(&item);
        if !m.creative() {
            set_hand(ctx.player, hand, item);
        }
        crate::vehicles::start_spin(ctx.player, ctx.shared.tick + 20, spun, hand);
        scare(ctx.player, &mut ctx.out.effects);
        play(ctx, m, &sound, 1.0, 1.0);
        return true;
    }
    let Some(spent) = throw_trident(ctx, m, &item) else {
        return false;
    };
    if !spent {
        set_hand(ctx.player, hand, whole);
        crate::player_events::resync_hands(ctx.player);
    } else if !m.creative() {
        set_hand(ctx.player, hand, ItemStack::empty());
    }
    true
}

/// Water at the player or rain at the feet or the head block.
pub(crate) fn in_water_or_rain(ctx: &mut PlayerCtx<'_, '_, '_>) -> bool {
    if ctx.player.in_water {
        return true;
    }
    let p = ctx.player.pos;
    let top = ctx.player.bbox().max.y;
    let feet = [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32];
    let head = [feet[0], top.floor() as i32, feet[2]];
    let level = player::level(ctx.lease, ctx.shared, ctx.id, &mut ctx.out.blocks);
    level.is_raining_at(feet) || level.is_raining_at(head)
}

// Sound and effects of a finished meal or drink.
fn finish(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, u: &Using) {
    let hand = u.hand;
    let held = player::held(ctx.player, hand);
    let Some(verdict) = crate::plugin_events::consume(ctx.id, &held, hand) else {
        crate::player_events::resync_hands(ctx.player);
        return;
    };
    // An item a listener set is eaten instead and its rest stays in the hand.
    let mut item = verdict.item.unwrap_or(held);
    let before = item.clone();
    let at = ctx.player.pos.to_array();
    crate::stats::item(ctx.player, crate::stats::Kind::Used, before.item, 1);
    crate::survival::consume(ctx, &before);
    let (drink, sound) = munching(&before);
    let event = if drink {
        GameEvent::Drink
    } else {
        GameEvent::Eat
    };
    crate::gameevents::emit(&mut ctx.out.effects, event, at, Some(ctx.id));
    munch(ctx, m, &before);
    if item_info::food(&before).is_some() {
        let mut rng = entity_rng();
        if let Some(s) = sound {
            let pitch = rng.triangle(1.0, 0.4) as f32;
            play_others(ctx, m, (&s, PLAYERS), 1.0, pitch);
        }
        let burp = ("minecraft:entity.player.burp", PLAYERS);
        play_others(ctx, m, burp, 0.5, 0.9 + rng.next_float() * 0.1);
    }
    if !m.creative() {
        item.count -= 1;
    }
    set_hand(ctx.player, hand, item);
    after_use(ctx, m, hand, &before);
    // A replacement a listener set takes the place of what the hand would keep.
    if let Some(r) = verdict.replacement {
        set_hand(ctx.player, hand, r);
    }
}

// Drops the newest stack of a bundle.
fn spill(ctx: &mut PlayerCtx<'_, '_, '_>, m: &Me, u: &Using, mut held: ItemStack) {
    let Some(mut bundle) = magnetite_inventory::Bundle::open(&held) else {
        return;
    };
    let Some(out) = bundle.remove(None) else {
        return;
    };
    let item = held.item;
    bundle.close(&mut held);
    set_hand(ctx.player, u.hand, held);
    super::inv::throw(ctx, out, true);
    let pitch = 0.8 + ctx.player.rng.next_float() * 0.4;
    let one = ("minecraft:item.bundle.remove_one", 7);
    play_others(ctx, m, one, 0.8, pitch);
    let pitch = 0.8 + ctx.player.rng.next_float() * 0.4;
    let seed = ctx.shared.tick as i64;
    let name = "minecraft:item.bundle.drop_contents";
    let pos = ctx.player.pos;
    if let Some(packet) = sound_packet(name, 7, pos, 0.8, pitch, seed) {
        ctx.out.effects.push(Effect::Sound { pos, packet });
    }
    crate::stats::item(ctx.player, crate::stats::Kind::Used, item, 1);
}

/// Per tick work of the item in use.
pub(super) fn tick(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(u) = ctx.player.player().and_then(|p| p.actions.using.clone()) else {
        return;
    };
    let Some(m) = me(ctx.player) else {
        return;
    };
    let held = player::held(ctx.player, u.hand);
    if held.item != u.item.item || held.is_empty() {
        stop(ctx.player, &mut ctx.out.effects);
        return;
    }
    crate::advancements::fire(ctx.player, "minecraft:using_item", || {
        vec![(
            "item",
            crate::advancements::Arg::Item(crate::advancements::ItemF::of(&held)),
        )]
    });
    let elapsed = ctx.shared.tick.saturating_sub(u.start) as i32;
    if u.kind == Kind::Kinetic {
        crate::combat::charge(ctx, &held, u.hand, elapsed);
        return;
    }
    if u.kind == Kind::Brush {
        if elapsed >= u.duration {
            stop(ctx.player, &mut ctx.out.effects);
        } else {
            brush_tick(ctx, &m, &u, elapsed, held);
        }
        return;
    }
    if u.kind == Kind::Crossbow {
        pull_crossbow(ctx, &m, u.hand, held.clone(), u.pulled(elapsed));
    }
    let pours = elapsed == 0 || elapsed > 10 && elapsed % 2 == 0;
    if u.kind == Kind::Bundle && pours && elapsed < u.duration {
        spill(ctx, &m, &u, held);
        return;
    }
    if u.kind != Kind::Consume {
        if elapsed >= u.duration {
            stop(ctx.player, &mut ctx.out.effects);
            lower_spyglass(ctx, &m, &held);
        }
        return;
    }
    // The first bites make no sound.
    let quiet = (u.duration as f32 * 0.21875) as i32;
    if elapsed > quiet && elapsed < u.duration && (u.duration - elapsed) % 4 == 0 {
        munch(ctx, &m, &held);
    }
    if elapsed >= u.duration {
        stop(ctx.player, &mut ctx.out.effects);
        finish(ctx, &m, &u);
    }
}

#[cfg(test)]
#[path = "using_tests.rs"]
mod using_tests;
