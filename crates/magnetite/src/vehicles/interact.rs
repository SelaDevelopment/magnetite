// Player actions on vehicles and fixtures.

use crate::blocks::GameLevel;
use crate::combat::{click_reach, clip_with_fluids};
use crate::entities::{LeaseView, TileOut};
use crate::game::{Game, GameEntity, Shared};
use crate::interact::place::{item_config, trust};
use crate::move_check::MOST_PACKETS;
use crate::packets::PlayerCtx;
use crate::plugin_events::{RightClick, right_click};
use crate::survival::is_spectator;
use magnetite_block::{Dir, Level};
use magnetite_entity::entity_hooks;
use magnetite_entity::gameevent::{Emission, GameEvent};
use magnetite_entity::own::method;
use magnetite_entity::{
    Aabb, DamageSource, Effect, Ext, PLAYERS, STEPS, Vec3, VehicleOp, entity_rng, mth, new_boat,
    new_frame, new_minecart, new_painting, pick_painting,
};
use magnetite_inventory::Kind;
use magnetite_lattice::TileLease;
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{
    EntityPosRot, EntityVec3, MoveVehicle, MoveVehicleIn, PaddleBoat, SetPlayerInventory,
};
use magnetite_protocol::types::{ComponentValue, Holder, ItemStack};
use magnetite_text::Component;
use magnetite_world::ChunkPos;

// Safe because callers check the lease covers the entity chunk first.
#[allow(clippy::mut_from_ref)]
pub(crate) fn grab<'a>(
    shared: &'a Shared<'_>,
    lease: &TileLease<'_>,
    id: i32,
) -> Option<&'a mut GameEntity> {
    let s = shared.entities.published(id)?.read();
    if !lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
        return None;
    }
    // Safe because the lease covers the chunk the entity is listed in.
    unsafe { shared.entities.get_unchecked(id) }
}

fn set_slot(e: &mut GameEntity, slot: usize, stack: ItemStack) {
    let Some(p) = e.player_mut() else { return };
    let stack = if stack.count <= 0 {
        ItemStack::empty()
    } else {
        stack
    };
    p.inventory.slots[slot] = stack.clone();
    if let Some(m) = p.host.inventory.lock().get_mut(slot) {
        *m = stack.clone();
    }
    p.link.send(&SetPlayerInventory {
        slot: slot as i32,
        item: stack,
    });
}

// Coal or charcoal fuels a furnace minecart and is used up.
fn fuel_cart(cart: &mut GameEntity, p: &mut GameEntity, name: &str) {
    if matches!(name, "coal" | "charcoal") && cart.add_cart_fuel(p.pos) {
        consume_one(p, 0);
    }
}

pub(crate) fn consume_one(e: &mut GameEntity, hand: u8) {
    let Some(p) = e.player() else { return };
    if p.creative {
        return;
    }
    let slot = if hand == 0 { p.inventory.selected } else { 40 };
    let mut s = p.inventory.slots[slot].clone();
    s.count -= 1;
    set_slot(e, slot, s);
}

fn held(e: &GameEntity) -> (ItemStack, bool, bool) {
    match e.player() {
        Some(p) => (
            p.inventory.slots[p.inventory.selected].clone(),
            p.creative,
            p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & crate::host::flag::SNEAKING
                != 0,
        ),
        None => (ItemStack::empty(), false, false),
    }
}

// The slot that stands for the off hand.
const OFFHAND: usize = 40;

/// Runs a click with one hand. The off hand counts as the selected slot meanwhile.
pub(crate) fn with_hand<R>(
    p: &mut GameEntity,
    hand: u8,
    click: impl FnOnce(&mut GameEntity) -> R,
) -> R {
    let Some(before) = p.player().map(|s| s.inventory.selected) else {
        return click(p);
    };
    let select = |p: &mut GameEntity, slot: usize| {
        if let Some(s) = p.player_mut() {
            s.inventory.selected = slot;
        }
    };
    if hand != 0 {
        select(p, OFFHAND);
    }
    let done = click(p);
    if hand != 0 {
        select(p, before);
    }
    done
}

/// The hand a player clicks with.
pub(crate) fn hand_of(p: &GameEntity) -> u8 {
    u8::from(p.player().is_some_and(|s| s.inventory.selected == OFFHAND))
}

/// Lets the plugin class of an entity handle a click. False when the game goes on as usual.
pub(crate) fn own_click(
    shared: &Shared<'_>,
    p: &mut GameEntity,
    e: &mut GameEntity,
    what: i32,
    (hand, at): (u8, Vec3),
) -> bool {
    let done = e.own_click(what, p.id, hand, at).is_some();
    if done {
        crate::plugins::adopt_player(shared.host, p);
    }
    done
}

/// A player right clicks an entity with one hand.
pub(crate) fn click_entity(
    lease: &mut TileLease<'_>,
    shared: &Shared<'_>,
    p: &mut GameEntity,
    target: i32,
    out: &mut TileOut,
) {
    use crate::advancements::{Arg, EntF, ItemF, fire, listens};
    let id = p.id;
    let spot = shared.entities.published(target).map(|s| s.read().pos());
    if spot.is_some_and(|at| shared.world.beyond_border(at)) {
        return;
    }
    let used = held(p).0;
    let led = grab(shared, lease, target).is_some_and(|t| t.leash == Some(id));
    // A click that has nothing to do with the held item counts as one with an empty hand.
    let note = |p: &mut GameEntity, bare: bool| {
        const TRIGGER: &str = "minecraft:player_interacted_with_entity";
        // Safe because the interaction is in this lease and is not the player.
        if listens(p, TRIGGER)
            && let Some(t) = unsafe { shared.entities.get_unchecked(target) }
        {
            let none = ItemStack::empty();
            let item = ItemF::of(if bare { &none } else { &used });
            let ent = EntF::of(t);
            fire(p, TRIGGER, || {
                vec![("item", Arg::Item(item)), ("entity", Arg::Entity(ent))]
            });
        }
    };
    // Safe because the interaction is in this lease and is not the player.
    if crate::relations::interaction_in_lease(lease, shared, target)
        && let Some(t) = unsafe { shared.entities.get_unchecked(target) }
    {
        crate::relations::note_interaction(t, "interaction", p.uuid, shared.world.game_time);
        note(p, false);
    } else if crate::mobs::name_tag(lease, shared, p, target, &mut out.effects) {
        note(p, false);
    } else if held(p).2 && transfer_leashes(lease, shared, (id, hand_of(p)), target, out) {
        note(p, true);
    } else if interact(lease, shared, id, p, target, out) {
        let cut = magnetite_entity::item_info::item_name(used.item) == "shears";
        let freed = grab(shared, lease, target).is_some_and(|t| t.leash != Some(id));
        note(p, led && freed && !cut);
    } else if let Some(c) = crate::mobs::interact(lease, shared, p, target, &mut out.effects) {
        note(p, c.bare);
        let mut ctx = PlayerCtx {
            lease,
            shared,
            id,
            player: p,
            out,
        };
        if let Some(m) = c.open {
            crate::containers::show_trades(&mut ctx, m);
        }
    }
}

/// Right click on a vehicle or fixture. Returns true when it was handled.
fn interact(
    lease: &mut TileLease<'_>,
    shared: &Shared<'_>,
    id: i32,
    p: &mut GameEntity,
    target: i32,
    out: &mut TileOut,
) -> bool {
    if target == id {
        return false;
    }
    if cut_leads(lease, shared, p, target, out) {
        return true;
    }
    if grab(shared, lease, target).is_some_and(|e| matches!(e.ext(), Some(Ext::Knot))) {
        return knot_use(lease, shared, id, p, target, out);
    }
    let Some(e) = grab(shared, lease, target) else {
        return false;
    };
    if e.removed || e.is_player() {
        return false;
    }
    if e.mob().is_some() {
        if lead_interact(shared, p, e, out) {
            return true;
        }
        if own_click(shared, p, e, method::USE, (hand_of(p), Vec3::ZERO)) {
            return true;
        }
        let sneaking = held(p).2;
        let mut ctx = PlayerCtx {
            lease,
            shared,
            id,
            player: p,
            out,
        };
        return crate::mount_menu::interact(&mut ctx, e, sneaking);
    }
    if e.ext().is_none() {
        return false;
    }
    let eye = p.pos + Vec3::new(0.0, p.eye_height(), 0.0);
    let near = e
        .hanging()
        .map_or_else(|| e.bbox().distance_sqr(eye), |h| h.2.distance_sqr(eye));
    if near > 64.0 {
        return false;
    }
    let (item, creative, sneaking) = held(p);
    let name = magnetite_entity::item_info::item_name(item.item);
    let ride_ok = !sneaking && !e.passengers.contains(&id);
    if matches!(e.ext(), Some(Ext::Boat(_))) && lead_interact(shared, p, e, out) {
        return true;
    }
    match e.ext() {
        Some(Ext::Boat(b)) => {
            let full = e.passengers.len() >= e.max_passengers();
            if b.chest && (sneaking || full) {
                let mut ctx = PlayerCtx {
                    lease,
                    shared,
                    id,
                    player: p,
                    out,
                };
                open_chest(&mut ctx, target);
                return true;
            }
            let boards = ride_ok && b.out_of_control < 60.0 && !full;
            if boards {
                mount(out, id, target);
            }
            boards
        }
        Some(Ext::Cart(c)) => {
            use magnetite_entity::CartKind::*;
            let kind = c.kind;
            match kind {
                Rideable if ride_ok && !e.is_vehicle() => mount(out, id, target),
                Rideable => return false,
                Furnace => fuel_cart(e, p, name),
                Chest | Hopper => {
                    let mut ctx = PlayerCtx {
                        lease,
                        shared,
                        id,
                        player: p,
                        out,
                    };
                    open_chest(&mut ctx, target);
                }
                CommandBlock => {
                    return creative && shared.lists.lock().level(p.uuid) >= 2;
                }
                Tnt | Spawner => return false,
            }
            true
        }
        Some(Ext::Stand(_)) if name != "name_tag" => {
            let dir = mth::view_vector(p.yaw, p.pitch);
            let y = magnetite_entity::clip_box(eye, eye + dir * 8.0, &e.bbox())
                .map_or(1.0, |t| (eye + dir * (8.0 * t)).y - e.pos.y);
            let hand = hand_of(p);
            let gate = &mut |slot: usize, worn: &ItemStack| {
                crate::player_events::armor_stand(id, target, &item, worn, slot, hand)
            };
            match e.stand_use(&item, creative, y, gate, &mut out.effects) {
                magnetite_entity::StandUse::Done(hand) => {
                    let slot = p.player().map_or(0, |s| s.inventory.selected);
                    set_slot(p, slot, hand);
                    true
                }
                _ => false,
            }
        }
        Some(Ext::Missile(m)) if matches!(**m, magnetite_entity::Missile::Cushion(_)) => {
            // Sitting down on a free cushion.
            let free = !sneaking && !e.is_vehicle();
            if free {
                mount(out, id, target);
                let seed = e.rng.next_long();
                if let Some(packet) = magnetite_entity::sound_packet(
                    "minecraft:entity.cushion.sit",
                    magnetite_entity::NEUTRAL,
                    e.pos,
                    1.0,
                    1.0,
                    seed,
                ) {
                    out.effects.push(Effect::Sound { pos: e.pos, packet });
                }
            }
            free
        }
        Some(Ext::Frame(_)) => match e.frame_use(id, &item, &mut out.effects) {
            Some(consumed) => {
                if consumed && !creative {
                    consume_one(p, 0);
                }
                true
            }
            None => false,
        },
        _ => false,
    }
}

/// Holder of a lead for the leash physics.
pub(crate) fn leash_holder(view: &LeaseView<'_, '_>, id: i32) -> Option<magnetite_entity::Holder> {
    let s = view.entities.published(id)?.read();
    if !s.alive {
        return None;
    }
    let k = magnetite_data::entities::by_id(s.kind)?;
    let motion = match view.covered_entity(id) {
        Some(e) if e.mob().is_some_and(|m| m.x.no_ai) => Vec3::ZERO,
        Some(e) => crate::deeds::movement(e),
        None if k.name == "minecraft:player" => Vec3::ZERO,
        None => Vec3::new(s.vx, s.vy, s.vz),
    };
    Some(magnetite_entity::Holder {
        pos: Vec3::new(s.x, s.y, s.z),
        yaw: s.yaw,
        width: k.width,
        height: k.height,
        knot: k.name == "minecraft:leash_knot",
        id,
        quad: magnetite_entity::quad_leash_holder(k.name),
        motion,
    })
}

impl Game {
    /// How the holder of a lead is saved.
    pub(crate) fn lead_save(&self, holder: i32) -> Option<magnetite_entity::LeashSave> {
        let h = self.ent(holder)?;
        Some(if matches!(h.ext(), Some(Ext::Knot)) {
            magnetite_entity::LeashSave::Knot(h.pos.to_array().map(mth::floor))
        } else {
            magnetite_entity::LeashSave::Uuid(h.uuid)
        })
    }
}

/// Ticks a lead.
pub(crate) fn tick_leashed(view: &LeaseView<'_, '_>, e: &mut GameEntity, fx: &mut Vec<Effect>) {
    if let Some(hid) = e.leash {
        let h = leash_holder(view, hid);
        e.tick_leash(h, view, fx);
        return;
    }
    let Some(save) = e.leash_save else { return };
    let area = Aabb::new(e.pos, e.pos).inflate(16.0, 16.0, 16.0);
    let mut ids = Vec::new();
    view.ids_near(&area, &mut ids);
    let found = ids.into_iter().find(|&id| {
        let covered = view.entities.published(id).is_some_and(|s| {
            view.lease
                .covers(ChunkPos::new(s.read().chunk_x, s.read().chunk_z))
        });
        // Safe because entities in covered chunks are only read in this stage.
        covered
            && unsafe { view.entities.get_shared(id) }.is_some_and(|o| match save {
                magnetite_entity::LeashSave::Uuid(u) => o.uuid == u,
                magnetite_entity::LeashSave::Knot(p) => {
                    matches!(o.ext(), Some(Ext::Knot))
                        && [
                            mth::floor(o.pos.x),
                            mth::floor(o.pos.y),
                            mth::floor(o.pos.z),
                        ] == p
                }
            })
    });
    match found {
        Some(id) => {
            e.leash_to(id, fx);
            e.leash_save = Some(save);
        }
        None => {
            if let magnetite_entity::LeashSave::Knot(fence) = save
                && e.leash_wait == 0
            {
                let led = e.id;
                fx.push(Effect::Vehicle(VehicleOp::KnotTie { led, fence }));
            }
            e.leash_wait += 1;
            if e.leash_wait > 100 {
                e.unleash(true, fx);
                e.leash_save = None;
            }
        }
    }
}

// A lead on a mob.
fn box_center(b: Aabb) -> Vec3 {
    (b.min + b.max) * 0.5
}

// Clicking a leash knot moves leads between it and the player.
fn knot_use(
    lease: &mut TileLease<'_>,
    shared: &Shared<'_>,
    id: i32,
    p: &mut GameEntity,
    knot: i32,
    out: &mut TileOut,
) -> bool {
    let sneaking = held(p).2;
    let by = (id, hand_of(p));
    let Some(k) = grab(shared, lease, knot) else {
        return false;
    };
    let kc = box_center(k.bbox());
    let fence = [
        mth::floor(k.pos.x),
        mth::floor(k.pos.y),
        mth::floor(k.pos.z),
    ];
    let pc = box_center(p.bbox());
    let mut done = false;
    for m in led_by(lease, shared, (id, id), pc) {
        if let Some(e) = grab(shared, lease, m)
            && leashable(shared, e)
            && (box_center(e.bbox()) - kc).length() <= e.leash_reach()
            && entity_hooks::may_leash_at(e, (knot, "minecraft:leash_knot", kc), by)
        {
            e.leash_to(knot, &mut out.effects);
            e.leash_save = Some(magnetite_entity::LeashSave::Knot(fence));
            done = true;
        }
    }
    if !done && !sneaking {
        for m in led_by(lease, shared, (knot, id), kc) {
            if let Some(e) = grab(shared, lease, m)
                && leashable(shared, e)
                && (box_center(e.bbox()) - pc).length() <= e.leash_reach()
                && entity_hooks::may_leash(e, p, by)
            {
                e.leash_to(id, &mut out.effects);
                e.leash_save = Some(magnetite_entity::LeashSave::Uuid(p.uuid));
                done = true;
            }
        }
        if done {
            out.effects
                .push(Effect::Vehicle(VehicleOp::KnotCheck { knot }));
        }
    }
    if done && let Some(k) = grab(shared, lease, knot) {
        leash_event(p, k, GameEvent::BlockAttach, out);
        lead_sound(k, "minecraft:item.lead.tied", out);
    }
    done
}

fn lead_sound(e: &mut GameEntity, name: &str, out: &mut TileOut) {
    let seed = e.rng.next_long();
    if let Some(packet) = magnetite_entity::sound_packet(name, 6, e.pos, 1.0, 1.0, seed) {
        out.effects.push(Effect::Sound { pos: e.pos, packet });
    }
}

// Takes the lead off for a player unless a plugin keeps it on.
fn untie(p: &GameEntity, e: &mut GameEntity, drop: bool, out: &mut TileOut) -> bool {
    let by = Some((p.id, hand_of(p)));
    let Some(drop) = entity_hooks::unleash(e, "PLAYER_UNLEASH", by, drop) else {
        return false;
    };
    e.unleash(drop, &mut out.effects);
    true
}

/// Lets go of every lead a player holds.
pub(super) fn drop_leashes(ctx: &mut PlayerCtx<'_, '_, '_>, hand: u8) {
    let center = box_center(ctx.player.bbox());
    let area = Aabb::new(center, center).inflate(16.0, 16.0, 16.0);
    let mut ids = Vec::new();
    LeaseView::new(ctx.lease, ctx.shared).ids_near(&area, &mut ids);
    let mut dropped = false;
    for id in ids {
        if id != ctx.id
            && let Some(e) = grab(ctx.shared, ctx.lease, id)
            && e.leash == Some(ctx.id)
            && area.intersects(&e.bbox())
        {
            dropped = true;
            let by = Some((ctx.id, hand));
            if let Some(drop) = entity_hooks::unleash(e, "PLAYER_UNLEASH", by, true) {
                e.unleash(drop, &mut ctx.out.effects);
            }
        }
    }
    if dropped {
        lead_sound(ctx.player, "minecraft:item.lead.break", ctx.out);
        let at = ctx.player.pos.to_array();
        crate::gameevents::emit(&mut ctx.out.effects, GameEvent::Shear, at, None);
    }
}

// A lead change a player made.
fn leash_event(p: &GameEntity, e: &GameEntity, event: GameEvent, out: &mut TileOut) {
    out.effects.push(Effect::GameEvent(Box::new(
        Emission::new(event, e.pos.to_array()).by(Some(crate::gameevents::source_of(p))),
    )));
}

// Entities near a point that are tied to a holder. Leaves out the player who acts.
fn led_by(
    lease: &TileLease<'_>,
    shared: &Shared<'_>,
    (holder, by): (i32, i32),
    near: Vec3,
) -> Vec<i32> {
    let area = Aabb::new(near, near).inflate(16.0, 16.0, 16.0);
    let mut ids = Vec::new();
    LeaseView::new(lease, shared).ids_near(&area, &mut ids);
    ids.retain(|&m| {
        m != holder
            && m != by
            && grab(shared, lease, m)
                .is_some_and(|e| e.leash == Some(holder) && area.intersects(&e.bbox()))
    });
    ids
}

// True when a lead may go onto an entity.
fn leashable(shared: &Shared<'_>, e: &GameEntity) -> bool {
    let person = [
        "minecraft:player",
        "minecraft:armor_stand",
        "minecraft:mannequin",
    ];
    let driver = e
        .passengers
        .first()
        .and_then(|&d| shared.entities.published(d));
    let driver = driver.and_then(|d| magnetite_data::entities::by_id(d.read().kind));
    e.takes_leads(driver.is_some_and(|k| k.is_living() && !person.contains(&k.name)))
}

// Shears cut the lead of an entity and every lead it holds.
fn cut_leads(
    lease: &TileLease<'_>,
    shared: &Shared<'_>,
    p: &mut GameEntity,
    target: i32,
    out: &mut TileOut,
) -> bool {
    let (item, creative, _) = held(p);
    if magnetite_entity::item_info::item_name(item.item) != "shears" {
        return false;
    }
    let Some(t) = grab(shared, lease, target).filter(|t| !t.removed) else {
        return false;
    };
    if t.mob().is_some() && !t.is_alive() {
        return false;
    }
    let mut cut = t.leash.is_some() && untie(p, t, true, out);
    for m in led_by(lease, shared, (target, p.id), box_center(t.bbox())) {
        if let Some(e) = grab(shared, lease, m) {
            cut |= untie(p, e, true, out);
        }
    }
    if !cut {
        return false;
    }
    leash_event(p, t, GameEvent::Shear, out);
    let at = magnetite_entity::gameevent::containing(t.pos.to_array());
    let at = Vec3::from_array(magnetite_entity::gameevent::center(at));
    let (snip, seed) = ("minecraft:item.shears.snip", t.rng.next_long());
    if let Some(packet) = magnetite_entity::sound_packet(snip, PLAYERS, at, 1.0, 1.0, seed) {
        out.effects.push(Effect::Sound { pos: at, packet });
    }
    if !creative {
        let slot = p.player().map_or(0, |s| s.inventory.selected);
        let mut s = item;
        crate::wear::hurt(p, &mut s, 1, crate::wear::hand_slot(slot), &mut out.effects);
        set_slot(p, slot, s);
    }
    true
}

// A lead goes onto a mob or boat or comes off again.
fn lead_interact(
    shared: &Shared<'_>,
    p: &mut GameEntity,
    e: &mut GameEntity,
    out: &mut TileOut,
) -> bool {
    let id = p.id;
    let (item, creative, _) = held(p);
    let name = magnetite_entity::item_info::item_name(item.item);
    if e.mob().is_some() && !e.is_alive() {
        return false;
    }
    if e.leash == Some(id) {
        if !untie(p, e, !creative, out) {
            return true;
        }
        lead_sound(e, "minecraft:item.lead.untied", out);
        leash_event(p, e, GameEvent::EntityInteract, out);
        return true;
    }
    // A lead takes over from a knot or another holder that is not a player.
    let holder = e.leash.and_then(|h| shared.entities.published(h));
    let holder = holder.and_then(|h| magnetite_data::entities::by_id(h.read().kind));
    let held_by_player = holder.is_some_and(|k| k.name == "minecraft:player");
    let near = (box_center(e.bbox()) - box_center(p.bbox())).length() <= e.leash_reach();
    if name == "lead" && !held_by_player && near && leashable(shared, e) {
        if !entity_hooks::may_leash(e, p, (id, hand_of(p))) {
            crate::player_events::resync_hands(p);
            return true;
        }
        if e.leash.is_some() {
            e.unleash(true, &mut out.effects);
        }
        e.leash_to(id, &mut out.effects);
        e.leash_save = Some(magnetite_entity::LeashSave::Uuid(p.uuid));
        lead_sound(e, "minecraft:item.lead.tied", out);
        consume_one(p, 0);
        return true;
    }
    false
}

/// Ties the mobs leashed to a player near a fence to a knot on it.
pub(crate) fn bind_to_knot(ctx: &mut PlayerCtx<'_, '_, '_>, fence: [i32; 3]) -> bool {
    let me = ctx.id;
    let center = Vec3::new(
        fence[0] as f64 + 0.5,
        fence[1] as f64 + 0.5,
        fence[2] as f64 + 0.5,
    );
    let area = Aabb::new(center, center).inflate(16.0, 16.0, 16.0);
    let view = LeaseView::new(ctx.lease, ctx.shared);
    let mut ids = Vec::new();
    view.ids_near(&area, &mut ids);
    let mut knot = None;
    let mut mobs = Vec::new();
    for id in ids.into_iter().filter(|&id| id != me) {
        let Some(e) = grab(ctx.shared, ctx.lease, id) else {
            continue;
        };
        if matches!(e.ext(), Some(Ext::Knot))
            && mth::floor(e.pos.x) == fence[0]
            && mth::floor(e.pos.y) == fence[1]
            && mth::floor(e.pos.z) == fence[2]
        {
            knot = Some(id);
        }
        if e.leash == Some(me) && area.intersects(&e.bbox()) {
            mobs.push(id);
        }
    }
    if mobs.is_empty() {
        return false;
    }
    let knot_center = Vec3::new(center.x, fence[1] as f64 + 0.625, center.z);
    let fresh = knot.is_none();
    let knot_id = match knot {
        Some(id) => id,
        None => {
            let id = ctx.shared.entities.reserve_id();
            let k = magnetite_entity::new_knot(id, fence, entity_rng());
            let hand = hand_of(ctx.player);
            let Some(k) = magnetite_entity::vehicle_events::hang_fresh(
                k,
                me,
                fence,
                SELF_FACE,
                hand,
                &ItemStack::empty(),
            ) else {
                return false;
            };
            ctx.out.effects.push(Effect::Spawn(Box::new(k)));
            id
        }
    };
    let mut any = false;
    for m in mobs {
        if let Some(e) = grab(ctx.shared, ctx.lease, m)
            && leashable(ctx.shared, e)
            && (box_center(e.bbox()) - knot_center).length() <= e.leash_reach()
            && entity_hooks::may_leash_at(
                e,
                (knot_id, "minecraft:leash_knot", knot_center),
                (me, hand_of(ctx.player)),
            )
        {
            if fresh {
                // The knot only exists after the commit.
                e.leash = None;
                e.leash_wait = 0;
            } else {
                e.leash_to(knot_id, &mut ctx.out.effects);
            }
            e.leash_save = Some(magnetite_entity::LeashSave::Knot(fence));
            any = true;
        }
    }
    if any {
        let (sound, seed) = ("minecraft:item.lead.tied", i64::from(knot_id));
        let packet = magnetite_entity::sound_packet(sound, 6, knot_center, 1.0, 1.0, seed);
        ctx.out.effects.extend(packet.map(|packet| {
            let pos = knot_center;
            Effect::Sound { pos, packet }
        }));
        let tied = Emission::new(GameEvent::BlockAttach, center.to_array())
            .by(Some(crate::gameevents::source_of(ctx.player)));
        ctx.out.effects.push(Effect::GameEvent(Box::new(tied)));
    } else {
        ctx.out
            .effects
            .push(Effect::Vehicle(VehicleOp::KnotCheck { knot: knot_id }));
    }
    any
}

// A sneaking player ties their leashed mobs to the clicked leashable.
fn transfer_leashes(
    lease: &mut TileLease<'_>,
    shared: &Shared<'_>,
    (id, hand): (i32, u8),
    target: i32,
    out: &mut TileOut,
) -> bool {
    let Some(t) = grab(shared, lease, target) else {
        return false;
    };
    let up = !t.removed && (t.mob().is_none() || t.is_alive() && !t.is_young());
    if !up || !leashable(shared, t) {
        return false;
    }
    let tc = box_center(t.bbox());
    let tuuid = t.uuid;
    let holder = (target, t.kind.name, t.pos);
    let mut any = false;
    for m in led_by(lease, shared, (id, id), tc) {
        if m == target {
            continue;
        }
        if let Some(e) = grab(shared, lease, m)
            && leashable(shared, e)
            && (box_center(e.bbox()) - tc).length() <= e.leash_reach()
            && entity_hooks::may_leash_at(e, holder, (id, hand))
        {
            e.leash_to(target, &mut out.effects);
            e.leash_save = Some(magnetite_entity::LeashSave::Uuid(tuuid));
            any = true;
        }
    }
    if any && let Some(t) = grab(shared, lease, target) {
        lead_sound(t, "minecraft:item.lead.tied", out);
        // The action sits at the block of the new holder.
        let at = magnetite_entity::gameevent::center(magnetite_entity::gameevent::containing(
            t.pos.to_array(),
        ));
        crate::gameevents::emit(&mut out.effects, GameEvent::EntityAction, at, Some(id));
    }
    any
}

fn mount(out: &mut TileOut, passenger: i32, vehicle: i32) {
    out.effects.push(Effect::Vehicle(VehicleOp::Mount {
        passenger,
        vehicle,
        force: false,
    }));
}

/// Opens the container of a vehicle or mount for a plugin.
pub(crate) fn open_container(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    target: i32,
    title: Option<Component>,
) {
    let Some(at) = ctx.shared.entities.published(target).map(|p| p.read()) else {
        return;
    };
    if !ctx.lease.covers(ChunkPos::new(at.chunk_x, at.chunk_z)) || target == ctx.id {
        return;
    }
    // Safe because the entity sits in a chunk of this lease and is not the player.
    let Some(e) = (unsafe { ctx.shared.entities.get_unchecked(target) }) else {
        return;
    };
    if e.mount_columns().is_some() {
        crate::mount_menu::show(ctx, e);
    } else if let Some(mut m) = crate::mobs::trades(e, ctx.player) {
        m.title = title.unwrap_or(m.title);
        e.set_trading_player(Some(ctx.id));
        crate::containers::show_trades(ctx, m);
    } else {
        open_chest(ctx, target);
    }
}

fn open_chest(ctx: &mut PlayerCtx<'_, '_, '_>, target: i32) {
    let Some(e) = grab(ctx.shared, ctx.lease, target) else {
        return;
    };
    crate::plugin_entity_ext::unpack(e, Some(ctx.player));
    let Some(items) = e.chest_items().cloned() else {
        return;
    };
    let kind = match items.len() {
        5 => Kind::Hopper,
        _ => Kind::Generic(3),
    };
    let title = crate::names::display_name(None, e);
    crate::containers::open_entity_chest(ctx, target, kind, title, items);
    if kind != Kind::Hopper {
        crate::containers::rob(ctx);
    }
}

/// Items of a chest vehicle for an open menu.
pub(crate) fn chest_read(ctx: &mut PlayerCtx<'_, '_, '_>, eid: i32) -> Option<Vec<ItemStack>> {
    let e = grab(ctx.shared, ctx.lease, eid)?;
    if e.mob().is_some() {
        return crate::mount_menu::read(e);
    }
    e.chest_items().cloned()
}

/// Writes the items of an open menu back to a chest vehicle.
pub(crate) fn chest_write(ctx: &mut PlayerCtx<'_, '_, '_>, eid: i32, items: &[ItemStack]) {
    if let Some(e) = grab(ctx.shared, ctx.lease, eid)
        && e.mob().is_some()
    {
        crate::mount_menu::write(e, items, &mut ctx.out.effects);
        return;
    }
    if let Some(list) = grab(ctx.shared, ctx.lease, eid).and_then(|e| e.chest_items_mut()) {
        for (slot, s) in list.iter_mut().zip(items) {
            *slot = s.clone();
        }
    }
}

/// A player hit a vehicle or fixture with its attack damage. True when the hit counted.
pub(crate) fn attack(
    tick: u64,
    p: &mut GameEntity,
    victim: &mut GameEntity,
    damage: f32,
    fx: &mut Vec<Effect>,
) -> bool {
    if victim.mob().is_some() || victim.ext().is_none() || victim.removed {
        return false;
    }
    let src = DamageSource {
        creative: p.player().is_some_and(|s| s.creative),
        ..DamageSource::player_attack(p.id, p.pos)
    };
    let dealer = (p.id, p.kind.name, p.pos.to_array());
    magnetite_entity::dealers::with_dealers(vec![dealer], || victim.hurt(&src, damage, tick, fx))
}

/// MOVE_VEHICLE and PADDLE_BOAT packets of a riding player.
pub(crate) fn packet(ctx: &mut PlayerCtx<'_, '_, '_>, id: i32, body: &[u8]) {
    use magnetite_data::packets::play::serverbound as sb;
    let Some(vid) = ctx.player.vehicle else {
        return;
    };
    match id {
        sb::PADDLE_BOAT => {
            let Ok(p) = PaddleBoat::decode(&mut &body[..]) else {
                return;
            };
            if let Some(v) = grab(ctx.shared, ctx.lease, vid)
                && v.boat_driven()
                && v.passengers.first() == Some(&ctx.id)
            {
                v.set_paddles(p.left, p.right);
            }
        }
        sb::MOVE_VEHICLE => {
            let Ok(p) = MoveVehicleIn::decode(&mut &body[..]) else {
                return;
            };
            move_vehicle(ctx, vid, p);
        }
        _ => {}
    }
}

// Keys of a driver.
// The face id of a block that names no side.
const SELF_FACE: u8 = 6;
const FORWARD: u8 = 1;
const BACKWARD: u8 = 2;

// Tells a driver where its vehicle is.
fn resend(ctx: &PlayerCtx<'_, '_, '_>, v: &GameEntity) {
    if let Some(s) = ctx.player.player() {
        s.link.send(&MoveVehicle {
            to: EntityPosRot {
                pos: EntityVec3 {
                    x: v.pos.x,
                    y: v.pos.y,
                    z: v.pos.z,
                },
                yaw: v.yaw,
                pitch: v.pitch,
            },
        });
    }
}

// Squared blocks a vehicle may move per packet.
const FASTEST: f64 = 100.0;
// Ticks between two corrections of a rider that does not drive.
const CORRECTED: u64 = 20;

// Tells a rider that believes it drives where the lowest vehicle is.
fn put_back(ctx: &mut PlayerCtx<'_, '_, '_>, mut vid: i32, to: EntityVec3) {
    while let Some(below) = grab(ctx.shared, ctx.lease, vid).and_then(|v| v.vehicle) {
        vid = below;
    }
    let now = ctx.shared.tick;
    let Some(v) = grab(ctx.shared, ctx.lease, vid) else {
        return;
    };
    let far = v.pos.distance_sqr(Vec3::new(to.x, to.y, to.z)) > 1.0;
    let rested = |at: u64| now.saturating_sub(at) > CORRECTED;
    if far || ctx.player.player().is_some_and(|s| rested(s.corrected)) {
        resend(ctx, v);
        if let Some(s) = ctx.player.player_mut() {
            s.corrected = now;
        }
    }
}

/// Moves of a driven vehicle in one tick.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Drive {
    tick: u64,
    vehicle: i32,
    // Where the vehicle stood when the tick began.
    from: Vec3,
    // Its squared speed back then.
    speed: f64,
    packets: usize,
}

impl Drive {
    // Counts a move. True when the vehicle gets too far in this tick.
    fn too_far(&mut self, tick: u64, v: &GameEntity, to: Vec3) -> bool {
        if (self.tick, self.vehicle) != (tick, v.id) || self.packets == 0 {
            *self = Self {
                tick,
                vehicle: v.id,
                from: v.pos,
                speed: v.vel.length_sqr(),
                packets: 0,
            };
        }
        self.packets += 1;
        let counted = if self.packets > MOST_PACKETS {
            1
        } else {
            self.packets
        };
        to.distance_sqr(self.from) - self.speed > FASTEST * counted as f64
    }
}

// Server checks of a vehicle move from its driver.
fn move_vehicle(ctx: &mut PlayerCtx<'_, '_, '_>, vid: i32, p: MoveVehicleIn) {
    let to = p.to.pos;
    let real = ![to.x, to.y, to.z].iter().any(|v| v.is_nan())
        && p.to.yaw.is_finite()
        && p.to.pitch.is_finite();
    if !real {
        let cause = "INVALID_VEHICLE_MOVEMENT";
        crate::player_events::kick_invalid(ctx.player, "invalid_vehicle_movement", cause);
        return;
    }
    let sim = ctx.player.player();
    if sim.is_some_and(|s| s.awaiting_teleport.is_some()) {
        return;
    }
    let held = crate::mounts::held_items(ctx.player);
    let keys = ctx.player.player().map_or(0, |s| s.plugin.input);
    let Some(v) = grab(ctx.shared, ctx.lease, vid) else {
        return;
    };
    if v.passengers.first() != Some(&ctx.id) || !(v.boat_driven() || v.steered_by_rider(&held)) {
        put_back(ctx, vid, to);
        return;
    }
    let target = Vec3::new(
        to.x.clamp(-3.0e7, 3.0e7),
        to.y.clamp(-2.0e7, 2.0e7),
        to.z.clamp(-3.0e7, 3.0e7),
    );
    let (yaw, pitch) = (mth::wrap_degrees(p.to.yaw), mth::wrap_degrees(p.to.pitch));
    let old = v.pos;
    let from = magnetite_entity::vehicle_events::spot(v);
    let delta = target - old;
    let expected = v.vel.length_sqr();
    let tick = ctx.shared.tick;
    let sim = ctx.player.player_mut();
    if sim.is_some_and(|s| s.drive.too_far(tick, v, target))
        || delta.length_sqr() - expected > FASTEST
    {
        resend(ctx, v);
        return;
    }
    let view = LeaseView::new(ctx.lease, ctx.shared);
    let old_box = v.bbox();
    // A ridden animal climbs with its own step height.
    let step = if v.mob().is_some() {
        v.kind.attribute("step_height").unwrap_or(0.6) as f32
    } else {
        0.0
    };
    // The client of the driver sees the entities in the way.
    let calm = Calm(&view);
    // The fall of a driven mount counts after the checks.
    let fallen = if v.mob().is_some() && v.on_climbable(&view) {
        0.0
    } else {
        v.fall_distance
    };
    v.move_self(&calm, delta, step, false);
    v.fall_distance = fallen;
    let landed = v.vertical_collision && delta.y < 0.0;
    let moved = v.pos;
    let miss = Vec3::new(target.x - moved.x, 0.0, target.z - moved.z);
    let wrong = miss.length_sqr() > 0.0625;
    let new_box = v.size().at(target).deflate(1.0e-5);
    // Shapes met at the target count from the old feet as placements do.
    let mut pre = crate::entities::shaper_of(v);
    pre.placement = true;
    pre.bottom = old_box.min.y;
    let inner = old_box.deflate(1.0e-5);
    let hits_new = magnetite_entity::collect_boxes_for(&view, &new_box, &pre)
        .iter()
        .any(|b| !b.intersects(&inner));
    if (wrong && v.no_collision(&calm, &old_box)) || hits_new {
        v.pos = old;
        v.vel = Vec3::ZERO;
        resend(ctx, v);
        return;
    }
    v.pos = target;
    v.yaw = yaw;
    v.head_yaw = yaw;
    v.pitch = pitch;
    // A steered mob stops moving itself while its rider drives it.
    if v.mob().is_some() {
        v.body_yaw = yaw;
        v.mark_driven(ctx.shared.tick);
        if keys & FORWARD == 0 || keys & BACKWARD != 0 {
            v.walk.gallop = 0;
        }
        v.movement_events(&view, target - old, &mut ctx.out.effects);
    }
    v.on_ground = p.on_ground;
    v.driven_fall(&view, target - old, ctx.shared.tick, &mut ctx.out.effects);
    v.vel = Vec3::ZERO;
    v.needs_sync = true;
    // A driven vehicle moves here.
    magnetite_entity::vehicle_events::moved(
        magnetite_entity::vehicle_events::Ref::of(v),
        from,
        magnetite_entity::vehicle_events::spot(v),
    );
    crate::entities::rehome(ctx.lease, vid, v, &mut ctx.out.rehome);
    if let Some(pubs) = ctx.shared.entities.published(vid) {
        pubs.publish(&v.pub_state());
    }
    crate::admin::vehicle_moved(ctx, v, delta.y, landed);
}

fn level<'a, 'l>(ctx: &'a mut PlayerCtx<'_, 'l, '_>) -> GameLevel<'a, TileLease<'l>> {
    let seed = ctx
        .shared
        .tick
        .wrapping_mul(0x9e37_79b9)
        .wrapping_add(ctx.id as u64);
    GameLevel::new(&mut *ctx.lease, ctx.shared.world, seed, &mut ctx.out.blocks)
}

fn is_rail(state: u32) -> bool {
    magnetite_block::state::name(state).ends_with("rail")
}

// Other hanging entities that block a new one.
fn crowded(
    ctx: &PlayerCtx<'_, '_, '_>,
    area: &Aabb,
    dir: u8,
    painting: bool,
    any_dir: bool,
) -> bool {
    let view = LeaseView::new(ctx.lease, ctx.shared);
    let mut ids = Vec::new();
    view.ids_near(area, &mut ids);
    ids.into_iter().any(|id| {
        // Safe because the entity sits in a chunk of this lease and nothing writes it now.
        let Some(o) = (unsafe { ctx.shared.entities.get_shared(id) }) else {
            return false;
        };
        let Some((_, odir, obox)) = o.hanging() else {
            return false;
        };
        if !obox.intersects(area) {
            return false;
        }
        let same_type = matches!(o.ext(), Some(Ext::Painting(_))) == painting;
        (!any_dir && same_type) || odir == dir
    })
}

fn in_border(ctx: &PlayerCtx<'_, '_, '_>, area: &Aabb) -> bool {
    ctx.shared.world.edges().is_none_or(|e| e.holds_box(area))
}

// Puts a frame or painting into the world.
fn hang_up(ctx: &mut PlayerCtx<'_, '_, '_>, mut e: magnetite_entity::fresh::Fresh) {
    let fx = &mut ctx.out.effects;
    e.play_place_sound(fx);
    crate::gameevents::emit(fx, GameEvent::EntityPlace, e.pos.to_array(), Some(ctx.id));
    fx.push(Effect::Spawn(Box::new(e)));
}

// Size of any painting variant.
fn painting_size(variant: i32) -> Option<[i32; 2]> {
    let reg = magnetite_data::network::registry("minecraft:painting_variant")?;
    let name = &reg.entries.get(usize::try_from(variant).ok()?)?.id;
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let d = magnetite_data::files::data_json(&format!("painting_variant/{short}.json"))?;
    let side = |key: &str| d[key].as_i64().unwrap_or(1) as i32;
    Some([side("width"), side("height")])
}

/// Places a boat, minecart, item frame or painting from an item. None for other items.
pub(crate) fn use_on_block(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    item: &str,
    clicked: [i32; 3],
    (face, hit): (u8, [f64; 3]),
    hand: u8,
    stack: &ItemStack,
) -> Option<bool> {
    use magnetite_entity::vehicle_events::{create_fresh, hang_fresh};
    let step = STEPS[face as usize];
    let at = [
        clicked[0] + step[0],
        clicked[1] + step[1],
        clicked[2] + step[2],
    ];
    let short = item.strip_prefix("minecraft:").unwrap_or(item);
    if short.ends_with("minecart") {
        let state = level(ctx).block(clicked);
        if !is_rail(state) {
            return Some(false);
        }
        let slope = magnetite_block::state::prop(state, "shape")
            .is_some_and(|s| s.starts_with("ascending"));
        let pos = Vec3::new(
            clicked[0] as f64 + 0.5,
            clicked[1] as f64 + 0.0625 + if slope { 0.5 } else { 0.0 },
            clicked[2] as f64 + 0.5,
        );
        let id = ctx.shared.entities.reserve_id();
        let e = new_minecart(id, item, pos, 0.0, entity_rng())?;
        let e = item_config(e, stack, trust(ctx.shared, ctx.player));
        // A cancelled event keeps the item.
        let side = magnetite_block::Dir::ALL[face as usize];
        let Some(e) = crate::plugin_events::place_entity(ctx.id, e, clicked, side, hand) else {
            return Some(false);
        };
        let Some(e) = create_fresh(e) else {
            return Some(false);
        };
        ctx.out.effects.push(Effect::Spawn(Box::new(e)));
        // The event sits at the rail with the rail state.
        ctx.out.effects.push(Effect::GameEvent(Box::new(
            Emission::at_block(GameEvent::EntityPlace, clicked)
                .by(Some(magnetite_entity::gameevent::Source::by_id(ctx.id)))
                .with_state(Some(state)),
        )));
        return Some(true);
    }
    if short == "lead" {
        let fence = magnetite_block::ticking::in_tag(level(ctx).block(clicked), "minecraft:fences");
        if fence && bind_to_knot(ctx, clicked) {
            return Some(true);
        }
        return None;
    }
    match short {
        "item_frame" | "glow_item_frame" => {
            let ok = {
                let lv = level(ctx);
                magnetite_entity::Entity::<()>::can_hang(&BlockAdapter(&lv, None), at, face, None)
            };
            let area = magnetite_entity::frame_box(at, face, false);
            let (low, high) = magnetite_data::dims::y_range(ctx.player.dim);
            let inside = (low..=high).contains(&at[1]) && in_border(ctx, &area);
            if !ok || !inside || crowded(ctx, &area, face, false, true) {
                return Some(false);
            }
            let id = ctx.shared.entities.reserve_id();
            let e = new_frame(id, short == "glow_item_frame", at, face, entity_rng());
            let e = item_config(e, stack, trust(ctx.shared, ctx.player));
            let Some(e) = hang_fresh(e, ctx.id, clicked, face, hand, stack) else {
                return Some(false);
            };
            hang_up(ctx, e);
            Some(true)
        }
        "painting" => {
            if face < 2 {
                return Some(false);
            }
            let variants = painting_variants();
            let mut fits = Vec::new();
            {
                let lv = level(ctx);
                let view = BlockAdapter(&lv, None);
                for &(vid, size) in &variants {
                    if magnetite_entity::Entity::<()>::can_hang(&view, at, face, Some(size)) {
                        fits.push((vid, size));
                    }
                }
            }
            let fits: Vec<_> = fits
                .into_iter()
                .filter(|&(_, size)| {
                    let b = magnetite_entity::painting_box(at, face, size[0], size[1]);
                    in_border(ctx, &b) && !crowded(ctx, &b, face, true, false)
                })
                .collect();
            let Some((mut vid, mut size)) = pick_painting(&fits, &mut ctx.player.rng) else {
                return Some(false);
            };
            // An item with a picture hangs that one or none.
            let picture = magnetite_entity::item_info::component(stack, "painting/variant");
            if let Some(ComponentValue::PaintingVariant(Holder::Reference(wanted))) = picture {
                let found = painting_size(*wanted)?;
                let fits = {
                    let lv = level(ctx);
                    let view = BlockAdapter(&lv, None);
                    magnetite_entity::Entity::<()>::can_hang(&view, at, face, Some(found))
                };
                let area = magnetite_entity::painting_box(at, face, found[0], found[1]);
                if !fits || !in_border(ctx, &area) || crowded(ctx, &area, face, true, false) {
                    return Some(false);
                }
                (vid, size) = (*wanted, found);
            }
            let id = ctx.shared.entities.reserve_id();
            let e = new_painting(id, at, face, vid, size, entity_rng());
            let e = item_config(e, stack, trust(ctx.shared, ctx.player));
            let Some(e) = hang_fresh(e, ctx.id, clicked, face, hand, stack) else {
                return Some(false);
            };
            hang_up(ctx, e);
            Some(true)
        }
        "firework_rocket" => {
            if super::throw::gliding(ctx) {
                return None;
            }
            // The rocket starts just off the clicked point and flies up.
            let away = Vec3::from_array(step.map(f64::from));
            let pos = Vec3::from_array(hit) + away * 0.15;
            let id = ctx.shared.entities.reserve_id();
            let mut one = stack.clone();
            one.count = 1;
            let e = magnetite_entity::new_firework(
                id,
                one,
                pos,
                Some(ctx.id),
                true,
                None,
                None,
                entity_rng(),
            );
            let Some((e, used)) = crate::deeds::launch(e, ctx.id, stack) else {
                crate::player_events::resync_hands(ctx.player);
                return Some(false);
            };
            ctx.out.effects.push(Effect::Spawn(Box::new(e)));
            if !used {
                crate::player_events::resync_hands(ctx.player);
            }
            Some(used)
        }
        _ => None,
    }
}

// Blocks without the entities between them.
struct Calm<'a, V>(&'a V);

impl<V: magnetite_entity::BlockView> magnetite_entity::BlockView for Calm<'_, V> {
    fn border(&self) -> Option<magnetite_entity::Edges> {
        self.0.border()
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.block(x, y, z)
    }
}

struct BlockAdapter<'a, L: Level>(&'a L, Option<magnetite_entity::Edges>);

impl<L: Level> magnetite_entity::BlockView for BlockAdapter<'_, L> {
    fn border(&self) -> Option<magnetite_entity::Edges> {
        self.1
    }

    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.0.block([x, y, z])
    }
}

// Placeable painting variants with their registry id and size.
pub(crate) fn painting_variants() -> Vec<(i32, [i32; 2])> {
    static V: std::sync::OnceLock<Vec<(i32, [i32; 2])>> = std::sync::OnceLock::new();
    V.get_or_init(|| {
        let reg = magnetite_data::network::registry("minecraft:painting_variant");
        let names = magnetite_data::files::data_json("tags/painting_variant/placeable.json")
            .and_then(|v| v.get("values").cloned())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        let mut out = Vec::new();
        for n in names.iter().filter_map(|v| v.as_str()) {
            let short = n.strip_prefix("minecraft:").unwrap_or(n);
            let Some(id) = reg.as_ref().and_then(|r| r.id_of(n)) else {
                continue;
            };
            let Some(d) =
                magnetite_data::files::data_json(&format!("painting_variant/{short}.json"))
            else {
                continue;
            };
            let w = d["width"].as_i64().unwrap_or(1) as i32;
            let h = d["height"].as_i64().unwrap_or(1) as i32;
            out.push((id as i32, [w, h]));
        }
        out
    })
    .clone()
}

// True when something a boat bumps into is inside the box.
fn stands_in(ctx: &PlayerCtx<'_, '_, '_>, area: &Aabb) -> bool {
    let bumps = |o: &GameEntity| {
        let solid = matches!(o.ext(), Some(Ext::Boat(_) | Ext::Cart(_)))
            || o.kind.is_living()
                && o.is_alive()
                && !is_spectator(o)
                && !matches!(o.kind.name, "minecraft:armor_stand" | "minecraft:bat");
        solid && o.bbox().intersects(area)
    };
    if bumps(ctx.player) {
        return true;
    }
    let view = LeaseView::new(ctx.lease, ctx.shared);
    let mut ids = Vec::new();
    view.ids_near(area, &mut ids);
    ids.into_iter().filter(|&id| id != ctx.id).any(|id| {
        // Safe because the entity sits in a chunk of this lease and nothing writes it now.
        unsafe { ctx.shared.entities.get_shared(id) }.is_some_and(bumps)
    })
}

// True when the eye of the player is inside something it could click.
fn eye_in_entity(ctx: &PlayerCtx<'_, '_, '_>, eye: Vec3) -> bool {
    let holds_eye = |o: &GameEntity| {
        o.is_alive() && crate::spectate::pickable(o) && Aabb::new(eye, eye).intersects(&o.bbox())
    };
    let view = LeaseView::new(ctx.lease, ctx.shared);
    let mut ids = Vec::new();
    view.ids_near(&Aabb::new(eye, eye).inflate(1.0, 1.0, 1.0), &mut ids);
    ids.into_iter().filter(|&id| id != ctx.id).any(|id| {
        // Safe because the entity sits in a chunk of this lease and nothing writes it now.
        unsafe { ctx.shared.entities.get_shared(id) }.is_some_and(holds_eye)
    })
}

/// Uses a boat item against the water or ground the player looks at.
pub(crate) fn use_boat(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    item: &str,
    held: &ItemStack,
    hand: u8,
    eye: [f64; 3],
    yaw: f32,
    pitch: f32,
) -> Option<bool> {
    let short = item.strip_prefix("minecraft:").unwrap_or(item);
    if !(short.ends_with("_boat")
        || short.ends_with("_raft")
        || short.ends_with("chest_boat")
        || short.ends_with("chest_raft"))
    {
        return None;
    }
    let (reach, _) = click_reach(ctx.player);
    let from = Vec3::from_array(eye);
    let to = from + mth::view_vector(yaw, pitch) * reach;
    let hit = {
        let lv = level(ctx);
        clip_with_fluids(&BlockAdapter(&lv, None), from, to)
    };
    let Some((cell, face, at)) = hit else {
        return Some(false);
    };
    if eye_in_entity(ctx, from) {
        return Some(false);
    }
    let click = RightClick {
        hand,
        target: Some((cell, face, at)),
        ..RightClick::default()
    };
    let denied = right_click(ctx.id, held, &click);
    crate::plugins::adopt(ctx);
    if denied.block {
        return Some(false);
    }
    let id = ctx.shared.entities.reserve_id();
    let mut e = item_config(
        new_boat(id, item, at, yaw, entity_rng()),
        held,
        trust(ctx.shared, ctx.player),
    );
    e.yaw = yaw;
    // Fails when the new boat would sit inside blocks.
    let free = {
        let edges = ctx.shared.world.edges();
        let lv = level(ctx);
        e.no_collision(&BlockAdapter(&lv, edges), &e.bbox())
    };
    if !free || stands_in(ctx, &e.bbox()) {
        return Some(false);
    }
    // Listeners hear where the player looks and not the clicked face.
    let front = Dir::from_yaw(ctx.player.yaw);
    let Some(e) = crate::plugin_events::place_entity(ctx.id, e, cell, front, hand) else {
        return Some(false);
    };
    let Some(e) = magnetite_entity::vehicle_events::create_fresh(e) else {
        return Some(false);
    };
    ctx.out.effects.push(Effect::Spawn(Box::new(e)));
    crate::gameevents::emit(
        &mut ctx.out.effects,
        GameEvent::EntityPlace,
        at.to_array(),
        Some(ctx.id),
    );
    Some(true)
}
