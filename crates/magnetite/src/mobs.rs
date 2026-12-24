// Mob interaction, breeding, arrow pickup and the commit phase side of mob effects.

use crate::entities::LeaseView;
use crate::game::{Game, GameEntity, Shared};
use crate::settled::Settled;
use crate::spawning::groups::{NewMob, rabbit_of};
use magnetite_block::items::stack::{in_tag, item_in_tag};
use magnetite_command::GameMode;
use magnetite_data::entity_data::{goat, sheep};
use magnetite_data::registries::ITEM;
use magnetite_entity::Gone;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::entity_hooks;
use magnetite_entity::fresh;
use magnetite_entity::item_info;
use magnetite_entity::mob::pickup::count_thrown;
use magnetite_entity::mob::state::LOVE_TICKS;
use magnetite_entity::mob_hooks;
use magnetite_entity::{
    Aabb, Award, Cradle, DamageSource, Effect, OrbReason, Pickup, Rng, ThingKind, Vec3,
    breed_child, finish_breeding, player_type, sound_packet, spawned,
};
use magnetite_inventory::recipe::Grid;
use magnetite_inventory::stack::same_stack;
use magnetite_lattice::TileLease;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{SetPlayerInventory, TakeItemEntity};
use magnetite_protocol::types::{ItemStack, MetaValue};
use magnetite_world::ChunkPos;
use std::sync::Arc;
use uuid::Uuid;

pub(crate) fn item_name(item: i32) -> &'static str {
    ITEM.name(item as u32)
        .map_or("", |n| n.strip_prefix("minecraft:").unwrap_or(n))
}

// Writes an inventory slot, mirrors it for plugins and tells the client.
pub(crate) fn set_slot(e: &mut GameEntity, slot: usize, mut stack: ItemStack) {
    let Some(p) = e.player_mut() else {
        return;
    };
    if slot >= p.inventory.slots.len() {
        return;
    }
    if stack.count <= 0 {
        stack = ItemStack::empty();
    }
    p.inventory.slots[slot] = stack.clone();
    if let Some(m) = p.host.inventory.lock().get_mut(slot) {
        *m = stack.clone();
    }
    p.link.send(&SetPlayerInventory {
        slot: slot as i32,
        item: stack,
    });
}

// Players collect arrows that stick in the ground and tridents that come back.
pub(crate) fn arrow_pickup(
    view: &LeaseView<'_, '_>,
    id: i32,
    e: &mut GameEntity,
    fx: &mut Vec<Effect>,
) {
    let Some(t) = e.thing() else {
        return;
    };
    let ThingKind::Arrow {
        in_ground,
        shake,
        pickup,
        trident,
        ..
    } = t.kind
    else {
        return;
    };
    let ghost = e.no_physics();
    // A trident on its way back comes to its owner whatever the rule says.
    let returns = trident && ghost;
    if !(in_ground || ghost) || shake > 0 || (pickup == Pickup::No && !returns) {
        return;
    }
    let owner = t
        .owner
        .filter(|&o| magnetite_entity::Level::kind_of(view, o).is_some());
    let item_stack = t.arrow_item(e.kind.name);
    let area = e.bbox();
    let mut ids = Vec::new();
    view.ids_near(&area.inflate(1.0, 1.0, 1.0), &mut ids);
    let player = player_type();
    for pid in ids {
        let Some(s) = view.entities.published(pid).map(|p| p.read()) else {
            continue;
        };
        if s.kind != player.id
            || !s.alive
            || !view.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z))
        {
            continue;
        }
        let pbox = Aabb::of_entity(Vec3::new(s.x, s.y, s.z), player.width, player.height);
        if !pbox.inflate(1.0, 0.5, 1.0).intersects(&area) {
            continue;
        }
        // Safe because the player is in this lease and is not the arrow being ticked.
        let Some(p) = (unsafe { view.entities.get_unchecked(pid) }) else {
            continue;
        };
        let Some(sim) = p.player_mut() else {
            continue;
        };
        if sim.game_mode == GameMode::Spectator {
            continue;
        }
        if !e.own_touch(pid) {
            continue;
        }
        let Some(sim) = p.player_mut() else {
            continue;
        };
        // Only its owner picks up a trident.
        if trident && owner.is_some_and(|o| o != pid) {
            continue;
        }
        let keeps = pickup == Pickup::CreativeOnly && sim.creative;
        if !(keeps || pickup == Pickup::Yes || returns && owner == Some(pid)) {
            continue;
        }
        let mut changed = Vec::new();
        if !keeps {
            let mut room = item_stack.clone();
            sim.inventory.clone().add(&mut room, sim.creative);
            if room.count >= item_stack.count && !sim.creative {
                continue;
            }
            let Some(mut stack) = crate::deeds::pickup_arrow(pid, e, item_stack.clone()) else {
                return;
            };
            // Plugins may have changed the player.
            let again = unsafe { view.entities.get_unchecked(pid) };
            let Some(sim) = again.and_then(|p| p.player_mut()) else {
                continue;
            };
            changed = sim.inventory.add(&mut stack, sim.creative);
            if stack.count >= 1 && !sim.creative {
                continue;
            }
        }
        // Safe for the same reason.
        let Some(sim) = (unsafe { view.entities.get_unchecked(pid) }).and_then(|p| p.player_mut())
        else {
            continue;
        };
        fx.push(Effect::Tracking {
            id,
            packet: Arc::new(
                TakeItemEntity {
                    item_id: id,
                    collector_id: pid,
                    amount: 1,
                }
                .to_bytes(),
            ),
        });
        let mut mirror = sim.host.inventory.lock();
        for slot in changed {
            mirror[slot] = sim.inventory.slots[slot].clone();
            sim.link.send(&SetPlayerInventory {
                slot: slot as i32,
                item: sim.inventory.slots[slot].clone(),
            });
        }
        drop(mirror);
        e.remove(Gone::Pickup, fx);
        return;
    }
}

// Mobs near an item on the floor take what they want of it.
pub(crate) fn mob_pickup(view: &LeaseView<'_, '_>, item: &mut GameEntity, fx: &mut Vec<Effect>) {
    let Some(data) = item.item() else {
        return;
    };
    if data.pickup_delay > 0 || !data.mob_pickup {
        return;
    }
    let stack = data.stack.clone();
    let thrown = (&stack, data.thrower);
    let mut ids = Vec::new();
    view.ids_near(&item.bbox().inflate(1.0, 1.0, 1.0), &mut ids);
    let asks = magnetite_entity::projectile_hooks::mob_item_listening();
    for id in ids {
        let Some(s) = view.entities.published(id).map(|p| p.read()) else {
            continue;
        };
        if !s.alive || !view.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            continue;
        }
        // Safe because the mob is in this lease and is not the item being ticked.
        let Some(m) = (unsafe { view.entities.get_unchecked(id) }) else {
            continue;
        };
        if m.villager_brain().is_some() {
            // Villagers fill their inventory.
            let touch = m.bbox().inflate(1.0, 0.0, 1.0).intersects(&item.bbox());
            let saved = (asks && touch).then(|| m.villager_brain().map(|b| b.inventory.clone()));
            let taken = if touch && magnetite_entity::Level::mob_griefing(view) {
                m.villager_pick_up(&stack)
            } else {
                0
            };
            if taken <= 0 {
                continue;
            }
            // Paper asks plugins with the count left over.
            if asks && m.pickup_cancelled(item, stack.count - taken) {
                if let (Some(Some(inv)), Some(b)) = (saved, m.villager_brain_mut()) {
                    b.inventory = inv;
                }
                continue;
            }
            count_thrown(view, id, thrown, fx);
            take_from(item, id, taken, fx);
            return;
        }
        // An allay also reaches up and down.
        let up = f64::from(u8::from(m.kind.name == "minecraft:allay"));
        if m.mob().is_none()
            || !m.bbox().inflate(1.0, up, 1.0).intersects(&item.bbox())
            || !magnetite_entity::Level::mob_griefing(view)
        {
            continue;
        }
        let Some(plan) = m.plan_pickup(&stack) else {
            continue;
        };
        if asks && m.pickup_cancelled(item, plan.left) {
            continue;
        }
        m.take_pickup(&plan, &stack, view, fx);
        count_thrown(view, id, thrown, fx);
        take_from(item, id, plan.taken, fx);
        if let Some(p) = view.entities.published(id) {
            p.publish(&m.pub_state());
        }
        return;
    }
}

// Shows a mob taking some of an item entity and takes them off its stack.
fn take_from(item: &mut GameEntity, mob: i32, amount: i32, fx: &mut Vec<Effect>) {
    let take = TakeItemEntity {
        item_id: item.id,
        collector_id: mob,
        amount,
    };
    fx.push(Effect::Tracking {
        id: item.id,
        packet: Arc::new(take.to_bytes()),
    });
    let Some(mut left) = item.item().map(|d| d.stack.clone()) else {
        return;
    };
    left.count -= amount;
    if left.count <= 0 {
        item.remove(Gone::Pickup, fx);
    } else {
        item.set_item_stack(left);
    }
}

/// Runs draws on the level random of the server.
pub(crate) fn level_random<R>(
    cmd: &magnetite_command::CommandState,
    f: impl FnOnce(&mut magnetite_entity::Rng) -> R,
) -> R {
    // The lock is not held while drawing.
    let [lo, hi] = cmd.seq().level.state();
    let mut rng = magnetite_entity::Rng::from_state(lo as u64, hi as u64);
    let out = f(&mut rng);
    let (lo, hi) = rng.state();
    cmd.seq().level = magnetite_command::sequences::Xoroshiro::from_state(lo as i64, hi as i64);
    out
}

fn sneaking(p: &GameEntity) -> bool {
    p.player().is_some_and(|s| {
        s.host.flags.load(std::sync::atomic::Ordering::Relaxed) & crate::host::flag::SNEAKING != 0
    })
}

// Everyone around hears a player milk an animal. The client plays its own sound.
fn milk_sound(p: &GameEntity, e: &mut GameEntity, fx: &mut Vec<Effect>) {
    let loud = e.meta.get(goat::DATA_IS_SCREAMING_GOAT.index);
    let name = match e.kind.name {
        "minecraft:goat" if matches!(loud, Some(MetaValue::Boolean(true))) => {
            "minecraft:entity.goat.screaming.milk"
        }
        "minecraft:goat" => "minecraft:entity.goat.milk",
        _ => "minecraft:entity.cow.milk",
    };
    let seed = e.rng.next_long();
    let players = magnetite_entity::PLAYERS;
    if let Some(packet) = sound_packet(name, players, p.pos, 1.0, 1.0, seed) {
        let (pos, player) = (p.pos, p.id);
        fx.push(Effect::SoundExcept {
            pos,
            packet,
            player,
        });
    }
}

/// An animal a player fed falls in love unless a plugin stops it.
pub(crate) fn fall_in_love(
    p: &mut GameEntity,
    e: &mut GameEntity,
    food: &ItemStack,
    fx: &mut Vec<Effect>,
) {
    let asked = mob_hooks::love_mode(e, Some(p.id), LOVE_TICKS);
    if let Some(m) = e.mob_mut() {
        m.x.love_food = asked.map(|_| Box::new(food.clone()));
    }
    let Some(ticks) = asked else {
        return;
    };
    if let Some(m) = e.mob_mut() {
        m.x.love = ticks;
    }
    e.set_love_cause(p.uuid);
    e.broadcast_love(fx);
}

/// A player names a living entity with the tag in the main hand. True when the tag is used up.
pub(crate) fn name_tag(
    lease: &TileLease<'_>,
    shared: &Shared<'_>,
    p: &mut GameEntity,
    target: i32,
    fx: &mut Vec<Effect>,
) -> bool {
    let Some((held, selected, creative)) = p.player().map(|s| {
        let at = s.inventory.selected;
        (s.inventory.slots[at].clone(), at, s.creative)
    }) else {
        return false;
    };
    let Some(name) = crate::mob_items::tag_name(&held) else {
        return false;
    };
    let seen = shared.entities.published(target).map(|p| p.read());
    if target == p.id
        || seen.is_none_or(|s| !lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) || !s.alive)
    {
        return false;
    }
    // Safe because the target is in this lease and is not the player.
    let Some(e) = (unsafe { shared.entities.get_unchecked(target) }) else {
        return false;
    };
    let eye = p.pos + Vec3::new(0.0, p.eye_height(), 0.0);
    if e.bbox().distance_sqr(eye) > 36.0 || !crate::mob_items::name_entity(p.id, e, name) {
        return false;
    }
    if !creative {
        let mut left = held;
        left.count -= 1;
        set_slot(p, selected, left);
    }
    if e.mob().is_some() {
        fx.push(Effect::GameEvent(Box::new(
            magnetite_entity::gameevent::Emission::new(
                magnetite_entity::gameevent::GameEvent::EntityInteract,
                e.pos.to_array(),
            )
            .by(Some(crate::gameevents::source_of(p))),
        )));
    }
    true
}

/// A player uses the item in the hand it clicks with on a mob.
pub(crate) fn interact(
    lease: &TileLease<'_>,
    shared: &Shared<'_>,
    p: &mut GameEntity,
    target: i32,
    fx: &mut Vec<Effect>,
) -> Option<Clicked> {
    let s = shared.entities.published(target).map(|p| p.read())?;
    if !lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) || s.kind == player_type().id || !s.alive
    {
        return None;
    }
    let sim = p.player()?;
    let mut open = None;
    let mut bare = false;
    let eye = p.pos + Vec3::new(0.0, p.eye_height(), 0.0);
    let selected = sim.inventory.selected;
    let creative = sim.creative;
    let held = sim.inventory.slots[selected].clone();
    // Safe because the target is in this lease and is not a player.
    let e = (unsafe { shared.entities.get_unchecked(target) })?;
    if e.mob().is_none() || e.bbox().distance_sqr(eye) > 36.0 {
        return None;
    }
    let item = if held.is_empty() {
        ""
    } else {
        item_name(held.item)
    };
    let name = e.mob().map_or("", |m| m.x.name);
    let pid = p.id;
    let hand = crate::vehicles::hand_of(p);
    let owner = e.mob().and_then(|m| m.x.owner);
    // A tamed animal knows its owner by uuid.
    let owner = match e.owner_uuid() {
        Some(u) if u == p.uuid => {
            if let Some(m) = e.mob_mut() {
                m.x.owner = Some(pid);
            }
            Some(pid)
        }
        Some(_) => Some(owner.filter(|&o| o != pid).unwrap_or(-1)),
        None => owner,
    };
    let consume = |p: &mut GameEntity| consume(p, &held);
    let drops = shared.world.rules.is_none_or(|r| r.mob_drops);
    // Whether mobInteract consumed the click.
    let mut used = true;
    // Eggs and flowers and gear come before what the mob does with the item.
    if item.ends_with("_spawn_egg") && {
        let own = crate::interact::place::trust(shared, p);
        crate::mob_items::egg_baby(e, &held, own, fx)
    } {
        consume(p);
    } else if item == "golden_dandelion" && e.takes_golden_dandelion() {
        if crate::mob_items::age_lock_stopped(pid, e, &held) {
            crate::player_events::resync_hands(p);
            return None;
        }
        e.toggle_age_lock(fx);
        consume(p);
    } else if let Some(h) = crate::mob_gear::click((p, hand), e, &held, sneaking(p), creative, fx) {
        match h {
            crate::mob_gear::Held::Keep => {}
            crate::mob_gear::Held::Consume => consume(p),
            crate::mob_gear::Held::Replace(s) => set_slot(p, selected, s),
            crate::mob_gear::Held::Wear => {
                let mut s = held.clone();
                crate::wear::hurt(p, &mut s, 1, crate::wear::hand_slot(selected), fx);
                set_slot(p, selected, s);
            }
        }
    } else if e.is_nautilus() {
        let sneak = sneaking(p);
        used = crate::nautilus::click(p, e, &held, sneak, fx);
    } else if let Some(took) = {
        let tame = owner.is_some() || e.is_tame();
        let click = crate::pets::Click {
            held: &held,
            mine: owner == Some(pid),
            tame,
            angry: e.anger().is_some_and(|a| a.lasts(shared.world.game_time)),
            creative,
            entities: shared.entities,
            tick: shared.tick,
        };
        let sits = |e: &GameEntity| e.mob().is_some_and(|m| m.x.sitting);
        let sat = sits(e);
        let took = crate::pets::click(p, e, &click, fx);
        // Telling a wolf to sit takes no item.
        bare = name == "wolf" && tame && sits(e) != sat;
        took
    } {
        used = took;
    } else if let Some(took) = {
        let thunder = shared.world.thundering;
        crate::feeding::panda(p, e, &held, thunder, creative, fx)
    } {
        used = took;
    } else if name == "mooshroom" && crate::stews::click(p, e, &held, fx) {
        // It filled a bowl or ate a flower.
    } else if crate::feeding::poison_bee(p, e, &held) {
        // Some flowers hurt a bee.
    } else if let Some(took) = (name == "sulfur_cube")
        .then(|| {
            let tnt_ok = shared.world.rules.is_none_or(|r| r.tnt_explodes);
            crate::sulfur::click((p, hand), e, &held, tnt_ok, fx)
        })
        .flatten()
    {
        used = took;
    } else if let Some(took) = crate::fish_bucket::click(p, e, &held, fx) {
        used = took;
    } else if name == "allay"
        && (e.allay_duplicate(&held, fx)
            || !held.is_empty() && e.allay_accept((pid, p.uuid), &held, fx))
    {
        consume(p);
    } else if let Some(back) = (held.is_empty() && hand == 0)
        .then(|| e.allay_return(fx))
        .flatten()
    {
        crate::containers::give(p, back);
    } else if name == "zombie_villager" && item == "golden_apple" {
        if e.feed_golden_apple(p.uuid, &held, fx) {
            consume(p);
        }
    } else if name == "creeper" && in_tag("minecraft:item", "minecraft:creeper_igniters", held.item)
    {
        let sound = if item == "fire_charge" {
            "minecraft:item.firecharge.use"
        } else {
            "minecraft:item.flintandsteel.use"
        };
        let pitch = e.rng.next_float() * 0.4 + 0.8;
        e.play_sound(sound, 1.0, pitch, fx);
        e.ignite_creeper();
        if let Some(m) = e.mob_mut().filter(|m| m.x.ignited) {
            m.x.igniter = Some(pid);
        }
        if !magnetite_entity::enchant_fx::damageable(&held) {
            consume(p);
        } else if !creative {
            let mut s = held.clone();
            crate::wear::hurt(p, &mut s, 1, crate::wear::hand_slot(selected), fx);
            set_slot(p, selected, s);
        }
    } else if name == "tadpole" && e.feed_tadpole(&held, fx) {
        // Frog food brings a tadpole closer to a frog.
        consume(p);
    } else if let Some(ate) = crate::feeding::feed_mount(p, e, &held, drops, fx) {
        used = ate;
    } else if let Some(took) = {
        let led = crate::mounts::led_by_trader(shared, e);
        crate::mounts::click(p, e, &held, sneaking(p), led, fx)
    } {
        if took {
            consume(p);
        }
    } else if matches!(name, "camel" | "camel_husk")
        && e.mob().is_some_and(|m| m.x.age >= 0)
        && !p.passengers.contains(&target)
        && e.passengers.len() < 2
        && !sneaking(p)
    {
        fx.push(Effect::Vehicle(magnetite_entity::VehicleOp::Mount {
            passenger: pid,
            vehicle: target,
            force: false,
        }));
    } else if name == "armadillo" && (item == "brush" || e.armadillo_scared()) {
        // A brush takes a scute.
        if item == "brush" && e.brush_off_scute(&held, fx) {
            if !creative {
                let mut s = held.clone();
                crate::wear::hurt(p, &mut s, 16, crate::wear::hand_slot(selected), fx);
                set_slot(p, selected, s);
            }
        } else {
            used = false;
        }
    } else if name == "piglin" && e.takes_gold(&held) {
        let mut one = held.clone();
        one.count = 1;
        consume(p);
        e.admire_item(one, fx);
    } else if crate::feeding::dolphin(p, e, &held, fx) {
        // It took the fish.
    } else if crate::feeding::feed(p, e, &held, drops, fx) {
        // It ate or grew.
    } else if item == "shears" && crate::dispense_entity::ready_for_shearing(e) {
        // Sheep, mooshrooms, snow golems and bogged.
        let mut rng = magnetite_entity::Rng::new(e.rng.next_long() as u64);
        let drops = crate::dispense_entity::shear_drops(e, &held, &mut rng);
        let Some(drops) = crate::life_events::shear((pid, hand), e, &held, drops) else {
            crate::player_events::resync_hands(p);
            return None;
        };
        crate::dispense_entity::shear(e, 7, drops, fx);
        crate::gameevents::emit(
            fx,
            magnetite_entity::gameevent::GameEvent::Shear,
            e.pos.to_array(),
            Some(p.id),
        );
        if !creative {
            let mut s = held.clone();
            crate::wear::hurt(p, &mut s, 1, crate::wear::hand_slot(selected), fx);
            set_slot(p, selected, s);
        }
    } else if name == "sheep" && item == "shears" {
        // A sheep without wool still takes the click.
    } else if item == "bucket"
        && matches!(name, "cow" | "mooshroom" | "goat")
        && e.mob().is_some_and(|m| m.x.age >= 0)
    {
        if let Some(milk) = ITEM.id("milk_bucket") {
            // Paper asks the bucket fill event at the block of the mob.
            let block = [
                e.pos.x.floor() as i32,
                e.pos.y.floor() as i32,
                e.pos.z.floor() as i32,
            ];
            let at = magnetite_entity::player_hooks::BucketAt {
                block,
                clicked: block,
                face: -1,
            };
            let milk = ItemStack::new(milk as i32, 1);
            match magnetite_entity::player_hooks::bucket(true, pid, at, hand, &held, &milk) {
                Some(milk) => {
                    milk_sound(p, e, fx);
                    filled_result(p, &held, milk, fx);
                }
                None => {
                    crate::player_events::resync_hands(p);
                    used = false;
                }
            }
        }
    } else if name == "sheep"
        && item_in_tag("minecraft:sheep_wool_dyes", held.item)
        && e.mob().is_some_and(|m| !m.sheared)
    {
        if let Some(c) = item_info::dye(&held)
            && e.mob().is_some_and(|m| m.sheep_color != c)
        {
            let Some(c) = entity_hooks::dye(e, pid, c) else {
                crate::player_events::resync_hands(p);
                return None;
            };
            if let Some(m) = e.mob_mut() {
                m.sheep_color = c;
            }
            e.meta
                .set(sheep::DATA_WOOL_ID.index, MetaValue::Byte(c as i8));
            crate::pets::dye_sound(e, Some(pid), fx);
            consume(p);
        }
    } else {
        used = false;
    }
    if (held.is_empty() || !matches!(item, "bone" | "cod" | "salmon"))
        && e.mob()
            .is_some_and(|m| m.x.trading.is_some() && m.x.target.is_none())
        && e.villager_brain().is_none_or(|b| b.sleeping.is_none())
        // One player trades at a time.
        && e.trading_player().is_none()
    {
        if e.mob().is_some_and(|m| m.x.age < 0) {
            e.villager_no(fx);
            used |= e.villager_brain().is_some();
        } else if let Some(m) = trades(e, p) {
            if hand == 0 {
                crate::stats::custom(p, "minecraft:talked_to_villager", 1);
            }
            used = true;
            if m.offers.is_empty() {
                // A villager with nothing to sell shakes its head.
                if hand == 0 && e.villager_brain().is_some() {
                    e.villager_no(fx);
                }
            } else {
                e.set_trading_player(Some(pid));
                open = Some(m);
            }
        }
    }
    if used || open.is_some() {
        fx.push(Effect::GameEvent(Box::new(
            magnetite_entity::gameevent::Emission::new(
                magnetite_entity::gameevent::GameEvent::EntityInteract,
                e.pos.to_array(),
            )
            .by(Some(crate::gameevents::source_of(p))),
        )));
    }
    if let Some(pubs) = shared.entities.published(target) {
        pubs.publish(&e.pub_state());
    }
    (used || open.is_some()).then_some(Clicked { open, bare })
}

/// A click a mob took.
pub(crate) struct Clicked {
    /// The trades to show.
    pub open: Option<Merchant>,
    /// The held item had no part in it.
    pub bare: bool,
}

/// What a villager offers a player.
pub(crate) fn trades(e: &mut GameEntity, p: &GameEntity) -> Option<Merchant> {
    e.mob()?.x.trading.as_ref()?;
    let hero = crate::survival::effects::effect_of(p, "hero_of_the_village").map(|f| f.amplifier);
    let (offers, level, xp) = e.trade_offers_for(p.uuid, hero)?;
    Some(Merchant {
        id: e.id,
        title: crate::names::display_name(None, e),
        offers,
        level,
        xp,
        restocks: e.kind.name == "minecraft:villager",
        changes: e.offer_changes(),
    })
}

/// A villager a player opened the trading screen of.
pub(crate) struct Merchant {
    /// Entity id.
    pub id: i32,
    /// Name shown as the title.
    pub title: magnetite_text::Component,
    pub offers: Vec<magnetite_protocol::types::MerchantOffer>,
    pub level: i32,
    /// Experience.
    pub xp: i32,
    /// True for a villager that learns and restocks.
    pub restocks: bool,
    /// Offer changes so far.
    pub changes: u32,
}

/// Applies the trades a player finished to the villagers that own the offers.
pub(crate) fn apply_trades(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>) {
    let (trades, nods) = match ctx.player.player_mut() {
        Some(sim) => (sim.menus.take_trades(), sim.menus.take_nods()),
        None => return,
    };
    finish_trades(ctx, trades);
    for (merchant, valid) in nods {
        if let Some(v) = own_merchant(ctx, merchant) {
            v.trade_nod(valid, &mut ctx.out.effects);
        }
    }
}

// The merchant when this lease covers it.
fn own_merchant<'a>(
    ctx: &crate::packets::PlayerCtx<'a, '_, '_>,
    id: i32,
) -> Option<&'a mut GameEntity> {
    let s = ctx.shared.entities.published(id).map(|p| p.read())?;
    if !ctx.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
        return None;
    }
    // Safe because the merchant is in this lease and is not the player.
    unsafe { ctx.shared.entities.get_unchecked(id) }
}

fn finish_trades(
    ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>,
    trades: Vec<crate::containers::TradeDone>,
) {
    for t in trades {
        // A plugin merchant owns no entity.
        if t.merchant == 0 {
            if let Some(p) = ctx.player.player_mut() {
                let max = t.fixed.as_ref().map_or(-1, |f| f.0);
                p.plugin
                    .merchant_trades
                    .push((t.offer as i32, t.count_use, max));
            }
            if t.reward {
                let award = Award::new(ctx.player.pos, t.xp, OrbReason::VillagerTrade)
                    .by(Some(ctx.id), None);
                let op = magnetite_entity::GameOp::Award(award.whole());
                ctx.out.effects.push(Effect::Game(op));
            }
            continue;
        }
        if let Some(v) = own_merchant(ctx, t.merchant) {
            let uses = v
                .mob()
                .and_then(|m| m.x.trading.as_ref())
                .and_then(|tr| tr.offers.get(t.offer))
                .map(|o| o.uses);
            v.use_offer(t.offer);
            // A trade listener may keep the use count and change the offer.
            if let Some(o) = v
                .mob_mut()
                .and_then(|m| m.x.trading.as_mut())
                .and_then(|tr| tr.offers.get_mut(t.offer))
            {
                if !t.count_use
                    && let Some(u) = uses
                {
                    o.uses = u;
                }
                if let Some((max, result)) = &t.fixed {
                    o.max_uses = *max;
                    o.result = result.clone();
                }
                o.out_of_stock = o.uses >= o.max_uses;
            }
            if t.reward {
                let worth = v.reward_trade(t.xp, ctx.id);
                let at = Vec3::new(v.pos.x, v.pos.y + 0.5, v.pos.z);
                if t.orb {
                    let award = Award::new(at, worth, OrbReason::VillagerTrade)
                        .by(Some(ctx.id), Some(v.uuid));
                    let op = magnetite_entity::GameOp::Award(award.whole());
                    ctx.out.effects.push(Effect::Game(op));
                }
            }
        }
    }
}

/// Takes one of the held item from a player in survival.
pub(crate) fn consume(p: &mut GameEntity, held: &ItemStack) {
    let Some((slot, creative)) = p.player().map(|s| (s.inventory.selected, s.creative)) else {
        return;
    };
    if !creative {
        let mut left = held.clone();
        left.count -= 1;
        set_slot(p, slot, left);
    }
}

/// Puts a filled item in hand. Creative keeps the stack.
pub(crate) fn filled_result(
    p: &mut GameEntity,
    held: &ItemStack,
    filled: ItemStack,
    fx: &mut Vec<Effect>,
) {
    if let Some(selected) = p.player().map(|s| s.inventory.selected) {
        fill_slot(p, selected, held, filled, fx);
    }
}

/// Turns one item of a slot into a filled one. Creative keeps the stack.
pub(crate) fn fill_slot(
    p: &mut GameEntity,
    slot: usize,
    held: &ItemStack,
    filled: ItemStack,
    fx: &mut Vec<Effect>,
) {
    let Some(s) = p.player() else {
        return;
    };
    if s.creative {
        if !s.inventory.slots.iter().any(|i| same_stack(i, &filled)) {
            crate::containers::give(p, filled);
        }
    } else {
        let mut left = held.clone();
        left.count -= 1;
        if left.count <= 0 {
            set_slot(p, slot, filled);
            return;
        }
        set_slot(p, slot, left);
        crate::containers::give_or_toss(p, filled, fx);
    }
}

/// The tame event of a lucky try. True when cancelled.
pub(crate) fn tame_cancelled(e: &GameEntity, owner: i32) -> bool {
    magnetite_entity::life_events::listening_breed_tame()
        && magnetite_entity::life_events::tame(magnetite_entity::entity_events::Who::of(e), owner)
}

// The dye two dyes make in a crafting grid.
fn mixed_dye(a: u8, b: u8) -> Option<u8> {
    let dye = |c: u8| {
        let id = ITEM.id(&format!("{}_dye", item_info::DYES.get(usize::from(c))?))?;
        Some(ItemStack::new(id as i32, 1))
    };
    let cells = [dye(a)?, dye(b)?];
    let grid = Grid {
        w: 2,
        h: 1,
        cells: &cells,
    };
    let made = magnetite_inventory::recipes().craft(&grid)?;
    item_info::dye(&made.result)
}

/// The baby two animals have where the first one stands.
pub(crate) fn baby_of(a: &GameEntity, b: &GameEntity) -> Option<NewMob> {
    let here = a.pos.to_array().map(|v| v.floor() as i32);
    let biome = || crate::loot_world::biome_at(a.dim, here);
    let cradle = Cradle {
        mix: &mixed_dye,
        rabbit: &|rng| rabbit_of(biome(), rng),
    };
    breed_child(a, b, &cradle)
}

impl Game {
    /// Damages any entity by id.
    pub(crate) fn hurt_entity(&mut self, target: i32, src: DamageSource, amount: f32) {
        if src.note.answered {
            crate::combat::missile_hit(self, target, src, amount);
        } else {
            self.hurt_entity_hit(target, src, amount);
        }
    }

    /// Same as hurt_entity. Players report false.
    pub(crate) fn hurt_entity_hit(
        &mut self,
        target: i32,
        mut src: DamageSource,
        amount: f32,
    ) -> bool {
        let (target, part) = self.dragons.owner(target);
        src.note.part = part.or(src.note.part);
        if crate::wind::breeze_immune(self, target, &src)
            || crate::bosses::wither_spared(self, target, &src)
        {
            return false;
        }
        // A creative player behind the hit reaches through invulnerability.
        let mut src = crate::kills::with_tamer(&mut self.entities, src);
        src.note.returned = crate::fireballs::sent_back(self, &src);
        if let Some(by) = src.attacker.filter(|_| src.by_player)
            && let Some(player) = self.entities.get(by)
        {
            src.creative |= crate::combat::creative(player);
            src.note.bound = crate::combat::bound(player);
        }
        let tick = self.tick;
        let mut fx = Vec::new();
        // The loot of a kill sees everyone behind it with their gear.
        let last = self.entities.get(target).and_then(|t| t.killer());
        let last = last.filter(|&p| src.attacker != Some(p));
        let mut gear = Vec::new();
        for id in [src.attacker, src.direct, last].into_iter().flatten() {
            if id != target
                && let Some(a) = self.entities.get(id)
            {
                gear.push(crate::cmd_host::killer_gear(a));
            }
        }
        let dealers = crate::plugin_events::dealers(&self.entities, &src);
        let Some(e) = self.entities.get_mut(target) else {
            return false;
        };
        if e.removed {
            return false;
        }
        // Players take their hit later in the queue.
        let hit = magnetite_entity::dealers::with_dealers(dealers, || {
            magnetite_entity::loot::with_killers(gear, || e.hurt(&src, amount, tick, &mut fx))
        }) && !e.is_player();
        let resist = e
            .mob_attribute("knockback_resistance")
            .map_or(0.0, |(_, v)| v);
        let pos = e.pos;
        let state = e.pub_state();
        if let Some(p) = self.entities.published(target) {
            p.publish(&state);
        }
        // An adult hoglin or zoglin throws the mob it hit.
        if hit
            && src.kind == DamageSource::kind_of("minecraft:mob_attack")
            && let Some(push) = src
                .attacker
                .and_then(|a| self.entities.get(a))
                .and_then(|a| level_random(&self.world.cmd, |r| a.hoglin_throw(pos, resist, r)))
        {
            self.push_entity(target, push);
        }
        self.apply_effects(fx);
        hit
    }

    /// Adds velocity to an entity.
    pub(crate) fn push_entity(&mut self, target: i32, vel: Vec3) {
        if let Some(e) = self.entities.get_mut(target)
            && !e.is_player()
        {
            e.vel = e.vel + vel;
            e.needs_sync = true;
            e.sync_velocity = true;
        }
    }

    fn end_love(&mut self, pair: [i32; 2]) {
        for id in pair {
            if let Some(m) = self.entities.get_mut(id).and_then(|e| e.mob_mut()) {
                m.x.love = 0;
            }
        }
    }

    // The player whose food brought an animal in love.
    fn who_fed(&self, animal: i32) -> Option<Uuid> {
        Some(self.ent(self.fed_by(animal)?)?.uuid)
    }

    fn fed_by(&self, animal: i32) -> Option<i32> {
        let e = self.ent(animal)?;
        let cause = e.love_cause()?;
        let is = |id: &i32| {
            self.ent(*id)
                .is_some_and(|p| p.uuid == cause && p.dim == e.dim)
        };
        self.views.keys().copied().find(is)
    }

    /// A pet jumps to its owner far away in the same world.
    pub(crate) fn join_owner(&mut self, pet: i32) {
        let owner = |g: &Self| {
            let e = g.ent(pet).filter(|e| e.is_alive())?;
            let o = g.ent(e.mob()?.x.owner?)?;
            (o.is_alive() && o.dim == e.dim).then_some(o.pos)
        };
        let Some(to) = owner(self) else {
            return;
        };
        let (world, bodies) = (self.world_info(), self.bodies(Some(pet)));
        let view = Settled::new(&self.chunks, world, self.tick).with_bodies(bodies);
        if let Some(e) = self.entities.get_mut(pet) {
            e.join_owner(&view, to);
        }
        self.rehome(pet);
    }

    /// Two animals in love breed.
    pub(crate) fn breed(&mut self, a: i32, b: i32) {
        if a == b {
            return;
        }
        // Safe because nothing ticks entities while the commit phase runs.
        let (Some(ea), Some(eb)) = (unsafe { self.entities.get_shared(a) }, unsafe {
            self.entities.get_shared(b)
        }) else {
            return;
        };
        // Sniffers mate only while idle.
        let ready = |e: &GameEntity| {
            e.is_alive()
                && e.mob().is_some_and(|m| m.x.love > 0 && m.x.age == 0)
                && (e.kind.name != "minecraft:sniffer" || e.sniffer_can_mate())
        };
        if !ready(ea) || !ready(eb) {
            return;
        }
        // Turtles and frogs have no baby.
        let turtle = ea.kind.name == "minecraft:turtle";
        let frog = ea.kind.name == "minecraft:frog";
        let mut child = match baby_of(ea, eb) {
            Some(_) if turtle || frog => None,
            Some(c) => Some(c),
            None => return,
        };
        let pos = ea.pos;
        // Feeding the first parent counts before feeding the other.
        let feeder = self.fed_by(a).or_else(|| self.fed_by(b));
        if let Some(c) = child.as_mut().filter(|c| c.kind.name == "minecraft:fox") {
            // A baby fox trusts those who fed its parents.
            let mut friends: Vec<Uuid> = [a, b]
                .iter()
                .filter_map(|parent| self.who_fed(*parent))
                .collect();
            friends.dedup();
            friends.into_iter().for_each(|f| c.fox_trust(f));
        }
        let mut rng = Rng::new(self.tick ^ a as u64);
        let mut xp = 1 + rng.next_int(7);
        let food = ea.mob().and_then(|m| m.x.love_food.as_deref().cloned());
        let food = food.unwrap_or_else(ItemStack::empty);
        // Egg layers ask about the egg.
        if child
            .as_ref()
            .is_none_or(|c| c.kind.name == "minecraft:sniffer")
        {
            match magnetite_entity::work_hooks::fertilize(ea, eb, feeder, &food, xp) {
                Some(n) => xp = n,
                None => {
                    self.end_love([a, b]);
                    return;
                }
            }
        }
        // Paper asks the breed event before the parents rest. Egg layers skip it.
        if child
            .as_ref()
            .is_some_and(|c| c.kind.name != "minecraft:sniffer")
            && magnetite_entity::life_events::listening_breed_tame()
            && let Some(c) = child.take()
        {
            let who = |e: &GameEntity| magnetite_entity::entity_events::Who::of(e);
            let asked = fresh::show(Some(ea.dim), c, |kid| {
                let kid = magnetite_entity::entity_events::Who::named(kid);
                magnetite_entity::life_events::breed(kid, who(ea), who(eb), feeder, &food, xp)
            });
            match asked {
                Some((c, Some(n))) => {
                    xp = n;
                    child = Some(c);
                }
                _ => {
                    self.end_love([a, b]);
                    return;
                }
            }
        }
        let born = match &child {
            _ if turtle => Some(ea.uuid),
            Some(c) if c.kind.name != "minecraft:sniffer" => Some(c.uuid),
            _ => None,
        };
        let parent_f = crate::advancements::EntF::of(ea);
        let partner_f = crate::advancements::EntF::of(eb);
        // A sniffer lays an egg and has no child yet.
        let child_f = child.as_ref();
        let child_f = child_f.filter(|c| c.kind.name != "minecraft:sniffer");
        let child_f = child_f.map(crate::advancements::EntF::unborn);
        let reason = SpawnReason::Breeding;
        let child = child.and_then(|c| crate::plugin_events::spawn(c, reason, Some(ea.dim)));
        for id in [a, b] {
            if let Some(e) = self.entities.get_mut(id) {
                finish_breeding(e);
            }
        }
        if turtle && let Some(e) = self.entities.get_mut(a) {
            e.turtle_bred();
        }
        if frog && let Some(e) = self.entities.get_mut(a) {
            e.set_pregnant(true);
        }
        if let Some(pid) = feeder
            && let Some(p) = self.entities.get_mut(pid)
        {
            crate::stats::custom(p, "minecraft:animals_bred", 1);
            crate::advancements::fire(p, "minecraft:bred_animals", || {
                use crate::advancements::Arg;
                let mut args = vec![
                    ("parent", Arg::Entity(parent_f)),
                    ("partner", Arg::Entity(partner_f)),
                ];
                if let Some(c) = child_f {
                    args.push(("child", Arg::Entity(c)));
                }
                args
            });
        }
        if let Some(child) = child {
            // A sniffer lays an egg instead of a baby.
            if child.kind.name == "minecraft:sniffer" {
                crate::mob_gear::lay_sniffer_egg(self, pos);
            } else {
                self.add_entity(spawned(child));
            }
        }
        // Breeding experience is a mob drop.
        if !self
            .world
            .cmd
            .rules
            .bool(magnetite_command::rules::id::MOB_DROPS)
        {
            return;
        }
        if xp <= 0 {
            return;
        }
        let award = Award::new(pos, xp, OrbReason::Breed).by(feeder, born);
        self.award(award.whole());
    }

    /// Teleports an entity to a position through the plugin teleport queue.
    pub(crate) fn teleport_entity(&mut self, target: i32, pos: Vec3) {
        let (yaw, pitch) = match self.entities.get(target) {
            Some(e) => (e.yaw as f64, e.pitch as f64),
            None => return,
        };
        self.host
            .pending
            .lock()
            .push((target, [pos.x, pos.y, pos.z, yaw, pitch], 0));
    }
}

#[cfg(test)]
#[path = "pet_tests.rs"]
mod pet_tests;
#[cfg(test)]
#[path = "zombie_goals_tests.rs"]
mod zombie_goals_tests;
