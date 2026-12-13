// Mob interaction, breeding, arrow pickup and the commit phase side of mob effects.

use crate::entities::LeaseView;
use crate::game::{Game, GameEntity, Shared};
use magnetite_data::entity_data::sheep;
use magnetite_data::registries::ITEM;
use magnetite_entity::{
    Aabb, DamageSource, Effect, Pickup, Rng, ThingKind, Vec3, breed_child, entity_rng,
    finish_breeding, is_breeding_food, new_orb, player_type, sound_packet, spawned,
};
use magnetite_lattice::TileLease;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{SetPlayerInventory, TakeItemEntity};
use magnetite_protocol::types::{ItemStack, MetaValue};
use magnetite_world::ChunkPos;
use std::sync::Arc;

fn item_name(item: i32) -> &'static str {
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

// Players collect arrows that stick in the ground, like vanilla AbstractArrow playerTouch.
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
        ..
    } = t.kind
    else {
        return;
    };
    if !in_ground || shake > 0 || pickup == Pickup::No {
        return;
    }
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
        if pickup == Pickup::CreativeOnly && !sim.creative {
            continue;
        }
        let mut stack = item_stack.clone();
        let changed = sim.inventory.add(&mut stack, sim.creative);
        if stack.count >= 1 && !sim.creative {
            continue;
        }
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
        e.remove(fx);
        return;
    }
}

// Mobs that may loot take a worn or held item from the floor, like vanilla Mob aiStep.
pub(crate) fn mob_pickup(view: &LeaseView<'_, '_>, item: &mut GameEntity, fx: &mut Vec<Effect>) {
    let Some(data) = item.item() else {
        return;
    };
    if data.pickup_delay > 0 || !data.mob_pickup {
        return;
    }
    let stack = data.stack.clone();
    let mut ids = Vec::new();
    view.ids_near(&item.bbox().inflate(1.0, 0.0, 1.0), &mut ids);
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
            // Villagers fill their inventory, like InventoryCarrier pickUpItem.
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
            // Paper asks plugins with the count left over, a cancel puts the inventory back.
            if asks && m.pickup_cancelled(item, stack.count - taken) {
                if let (Some(Some(inv)), Some(b)) = (saved, m.villager_brain_mut()) {
                    b.inventory = inv;
                }
                continue;
            }
            fx.push(Effect::Tracking {
                id: item.id,
                packet: Arc::new(
                    TakeItemEntity {
                        item_id: item.id,
                        collector_id: id,
                        amount: taken,
                    }
                    .to_bytes(),
                ),
            });
            let mut left = stack.clone();
            left.count -= taken;
            if left.count <= 0 {
                item.remove(fx);
            } else {
                item.set_item_stack(left);
            }
            return;
        }
        if m.mob().is_none() || !m.bbox().inflate(1.0, 0.0, 1.0).intersects(&item.bbox()) {
            continue;
        }
        let gear = (asks && m.kind.name != "minecraft:sulfur_cube")
            .then(|| m.mob().map(|x| x.x.equip.drop))
            .flatten()
            .map(|drops| ((0..6).map(|i| m.equipment(i)).collect::<Vec<_>>(), drops));
        // A sulfur cube swallows one item, Paper asks with the rest that stays on the ground.
        if asks
            && m.kind.name == "minecraft:sulfur_cube"
            && m.sulfur_can_pickup(&stack)
            && m.pickup_cancelled(item, stack.count - 1)
        {
            continue;
        }
        if m.equip_if_better(&stack) {
            // Paper asks plugins before the mob takes the item, a cancel puts the gear back.
            if let Some((slots, drops)) = gear
                && m.pickup_cancelled(item, 0)
            {
                for (i, s) in slots.into_iter().enumerate() {
                    if m.equipment(i) != s {
                        m.set_equipment(i, s);
                    }
                }
                if let Some(x) = m.mob_mut() {
                    x.x.equip.drop = drops;
                }
                continue;
            }
            if let Some(d) = item.item_mut() {
                d.stack.count -= 1;
                if d.stack.count <= 0 {
                    item.remove(fx);
                }
            }
            if let Some(p) = view.entities.published(id) {
                p.publish(&m.pub_state());
            }
            return;
        }
    }
}

/// Runs draws on the level random of the server, like Level getRandom on the tick thread.
pub(crate) fn level_random<R>(
    cmd: &magnetite_command::CommandState,
    f: impl FnOnce(&mut magnetite_entity::Rng) -> R,
) -> R {
    // The lock is not held while drawing, so loot rolls inside may take it.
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

fn sound(e: &mut GameEntity, name: &str, fx: &mut Vec<Effect>) {
    let seed = e.rng.next_long();
    if let Some(packet) = sound_packet(name, 6, e.pos, 1.0, 1.0, seed) {
        fx.push(Effect::Sound { pos: e.pos, packet });
    }
}

/// A player uses their main hand item on a mob, feeding, shearing, milking and dyeing.
pub(crate) fn interact(
    lease: &TileLease<'_>,
    shared: &Shared<'_>,
    p: &mut GameEntity,
    target: i32,
    fx: &mut Vec<Effect>,
) -> Option<Merchant> {
    let s = shared.entities.published(target).map(|p| p.read())?;
    if !lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) || s.kind == player_type().id || !s.alive
    {
        return None;
    }
    let sim = p.player()?;
    let mut open = None;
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
    let owner = e.mob().and_then(|m| m.x.owner);
    // A tamed animal knows its owner by uuid, so the owner may have a new id after a relog.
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
    let consume = |p: &mut GameEntity| {
        if !creative {
            let mut left = held.clone();
            left.count -= 1;
            set_slot(p, selected, left);
        }
    };
    // Whether mobInteract consumed the click, which makes the interact game event.
    let mut used = true;
    // Gear comes first, shears take it off and wolves and copper golems have their own uses.
    if let Some(h) = crate::mob_gear::click(p, e, &held, sneaking(p), creative, fx) {
        match h {
            crate::mob_gear::Held::Keep => {}
            crate::mob_gear::Held::Consume => consume(p),
            crate::mob_gear::Held::Replace(s) => set_slot(p, selected, s),
        }
    } else if e.is_nautilus() {
        let sneak = sneaking(p);
        used = crate::nautilus::click(p, e, &held, sneak, fx);
    } else if owner == Some(pid)
        && !matches!(name, "allay" | "camel")
        && !(is_breeding_food(name, item) && e.mob().is_some_and(|m| m.health < m.max_health))
    {
        e.toggle_sit();
    } else if owner.is_none() && tame_item(name, item) {
        consume(p);
        if e.rng.next_int(3) == 0 && !tame_cancelled(e, pid) {
            if e.tame(pid) {
                e.set_owner_uuid(p.uuid);
            }
            crate::advancements::fire(p, "minecraft:tame_animal", || {
                vec![(
                    "entity",
                    crate::advancements::Arg::Entity(crate::advancements::EntF::of(e)),
                )]
            });
            e.broadcast_status(7, fx);
        } else {
            e.broadcast_status(6, fx);
        }
    } else if let Some(took) = (name == "sulfur_cube")
        .then(|| {
            let tnt_ok = shared.world.rules.is_none_or(|r| r.tnt_explodes);
            crate::sulfur::click(p, e, &held, tnt_ok, fx)
        })
        .flatten()
    {
        used = took;
    } else if let Some(took) = crate::fish_bucket::click(p, e, &held, fx) {
        used = took;
    } else if name == "allay"
        && (e.allay_duplicate(&held, fx) || !held.is_empty() && e.allay_accept(pid, &held, fx))
    {
        consume(p);
    } else if name == "zombie_villager" && item == "golden_apple" {
        if e.feed_golden_apple(p.uuid, &held, fx) {
            consume(p);
        } else {
            used = false;
        }
    } else if name == "tadpole" && e.feed_tadpole(&held, fx) {
        // Frog food brings a tadpole closer to a frog, like Tadpole mobInteract.
        consume(p);
    } else if let Some(took) =
        crate::mounts::click(p, e, &held, is_breeding_food(name, item), sneaking(p), fx)
    {
        if took {
            consume(p);
        }
    } else if matches!(name, "camel" | "camel_husk")
        && e.mob().is_some_and(|m| m.x.age >= 0)
        && !is_breeding_food(name, item)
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
        // A brush takes a scute, a rolled up armadillo ignores the rest, like its mobInteract.
        if item == "brush" && e.brush_off_scute(fx) {
            if !creative {
                let mut s = held.clone();
                let rng = &mut p.rng;
                magnetite_entity::player_hooks::hurt(pid, &mut s, 16, &mut |b| rng.next_int(b));
                set_slot(p, selected, s);
            }
        } else {
            used = false;
        }
    } else if name == "piglin"
        && item == "gold_ingot"
        && e.mob()
            .is_some_and(|m| m.x.age >= 0 && m.x.barter.is_none())
    {
        consume(p);
        e.start_barter(pid);
    } else if is_breeding_food(name, item) {
        let age = e.mob().map_or(0, |m| m.x.age);
        if age == 0 && e.can_fall_in_love() {
            if let Some(m) = e.mob_mut() {
                m.x.love = magnetite_entity::mob::state::LOVE_TICKS;
            }
            if let Some(sim) = p.player_mut() {
                sim.stats.fed.retain(|&f| f != target);
                sim.stats.fed.push(target);
                sim.stats.fed.truncate(16);
            }
            consume(p);
            e.broadcast_love(fx);
        } else if age < 0 {
            // Feeding takes a tenth of the time left in whole seconds, like vanilla.
            let seconds = ((-age / 20) as f32 * 0.1) as i32;
            e.apply_age((age + seconds * 20).min(0));
            // A turtle that grew up sheds its scute with the bite.
            let drops = shared.world.rules.is_none_or(|r| r.mob_drops);
            e.turtle_scute_now(drops, fx);
            consume(p);
        } else {
            used = false;
        }
        // Horses, llamas and camels chew what they are fed, like vanilla handleEating.
        let chews = matches!(
            name,
            "horse" | "donkey" | "mule" | "llama" | "trader_llama" | "camel" | "camel_husk"
        );
        if used && chews {
            e.game_event(magnetite_entity::gameevent::GameEvent::Eat, fx);
        }
    } else if item == "shears" && crate::dispense_entity::ready_for_shearing(e) {
        // Sheep, mooshrooms, snow golems and bogged, like their mobInteract with shears.
        crate::dispense_entity::shear(e, 7, fx);
        crate::gameevents::emit(
            fx,
            magnetite_entity::gameevent::GameEvent::Shear,
            e.pos.to_array(),
            Some(p.id),
        );
        if !creative {
            let mut s = held.clone();
            let rng = &mut p.rng;
            magnetite_entity::player_hooks::hurt(pid, &mut s, 1, &mut |b| rng.next_int(b));
            set_slot(p, selected, s);
        }
    } else if item == "bucket" && matches!(name, "cow" | "mooshroom" | "goat") {
        if e.mob().is_some_and(|m| m.x.age >= 0)
            && let Some(milk) = ITEM.id("milk_bucket")
        {
            // Paper asks the bucket fill event at the block of the mob, with no face.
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
            match magnetite_entity::player_hooks::bucket(true, pid, at, 0, &held, &milk) {
                Some(milk) => {
                    sound(e, "minecraft:entity.cow.milk", fx);
                    filled_result(p, selected, &held, milk, creative, fx);
                }
                None => {
                    crate::player_events::resync_hands(p);
                    used = false;
                }
            }
        }
    } else if item.ends_with("_dye") && name == "sheep" {
        let dye = item.trim_end_matches("_dye");
        if let Some(c) = DYES.iter().position(|d| *d == dye)
            && e.mob()
                .is_some_and(|m| !m.sheared && m.sheep_color != c as u8)
        {
            if let Some(m) = e.mob_mut() {
                m.sheep_color = c as u8;
            }
            e.meta
                .set(sheep::DATA_WOOL_ID.index, MetaValue::Byte(c as i8));
            consume(p);
        } else {
            used = false;
        }
    } else {
        used = false;
    }
    if (held.is_empty() || !matches!(item, "bone" | "cod" | "salmon"))
        && e.mob()
            .is_some_and(|m| m.x.trading.is_some() && m.x.age >= 0 && m.x.target.is_none())
        && e.villager_brain().is_none_or(|b| b.sleeping.is_none())
        // One player trades at a time, like the isTrading check of mobInteract.
        && e.trading_player().is_none()
        && let Some((offers, level, xp)) = e.trade_offers_for(
            p.uuid,
            crate::survival::effects::effect_of(p, "hero_of_the_village").map(|f| f.amplifier),
        )
    {
        let title = e
            .mob()
            .and_then(|m| m.x.trading.as_ref())
            .map_or(String::new(), |t| t.profession.replace('_', " "));
        if offers.is_empty() {
            // A villager with nothing to sell shakes its head, like vanilla setUnhappy.
            e.villager_no(fx);
        } else {
            e.set_trading_player(Some(pid));
            open = Some(Merchant {
                id: target,
                title,
                offers,
                level,
                xp,
            });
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
    open
}

/// A villager a player opened the trading screen of.
pub(crate) struct Merchant {
    /// Entity id.
    pub id: i32,
    /// Profession shown as the title.
    pub title: String,
    pub offers: Vec<magnetite_protocol::types::MerchantOffer>,
    pub level: i32,
    /// Experience.
    pub xp: i32,
}

/// Applies the trades a player finished to the villagers that own the offers.
pub(crate) fn apply_trades(ctx: &mut crate::packets::PlayerCtx<'_, '_, '_>) {
    let trades = match ctx.player.player_mut() {
        Some(sim) => sim.menus.take_trades(),
        None => return,
    };
    for t in trades {
        // A plugin merchant owns no entity, its Java recipes count the use.
        if t.merchant == 0 {
            if let Some(p) = ctx.player.player_mut() {
                let max = t.fixed.as_ref().map_or(-1, |f| f.0);
                p.plugin
                    .merchant_trades
                    .push((t.offer as i32, t.count_use, max));
            }
            continue;
        }
        let Some(s) = ctx.shared.entities.published(t.merchant).map(|p| p.read()) else {
            continue;
        };
        if !ctx.lease.covers(ChunkPos::new(s.chunk_x, s.chunk_z)) {
            continue;
        }
        // Safe because the villager is in this lease and is not the player.
        if let Some(v) = unsafe { ctx.shared.entities.get_unchecked(t.merchant) } {
            let uses = v
                .mob()
                .and_then(|m| m.x.trading.as_ref())
                .and_then(|tr| tr.offers.get(t.offer))
                .map(|o| o.uses);
            v.apply_trade(t.offer, if t.reward { t.xp } else { 0 });
            // Like Paper a trade listener may keep the use count and change the offer.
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
        }
    }
}

// Puts a filled item in hand like createFilledResult. Creative keeps the stack.
fn filled_result(
    p: &mut GameEntity,
    selected: usize,
    held: &ItemStack,
    filled: ItemStack,
    creative: bool,
    fx: &mut Vec<Effect>,
) {
    let rest = if creative {
        let has = p
            .player()
            .is_some_and(|s| s.inventory.slots.iter().any(|i| i.item == filled.item));
        if has {
            return;
        }
        crate::containers::give(p, filled)
    } else {
        let mut left = held.clone();
        left.count -= 1;
        if left.count <= 0 {
            set_slot(p, selected, filled);
            return;
        }
        set_slot(p, selected, left);
        crate::containers::give(p, filled)
    };
    if !rest.is_empty() {
        let at = Vec3::new(p.pos.x, p.pos.y + p.eye_height() - 0.3, p.pos.z);
        let it = magnetite_entity::new_item(0, at, rest, None, 40, magnetite_entity::entity_rng());
        fx.push(Effect::Spawn(Box::new(it)));
    }
}

// Items that may tame an animal.
fn tame_item(name: &str, item: &str) -> bool {
    matches!((name, item), ("wolf", "bone") | ("cat", "cod" | "salmon"))
}

/// The tame event of a lucky try like Paper. True when cancelled, which shows smoke.
pub(crate) fn tame_cancelled(e: &GameEntity, owner: i32) -> bool {
    magnetite_entity::life_events::listening_breed_tame()
        && magnetite_entity::life_events::tame(magnetite_entity::entity_events::Who::of(e), owner)
}

const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

impl Game {
    /// Damages any entity by id, players through the survival queue.
    pub(crate) fn hurt_entity(&mut self, target: i32, src: DamageSource, amount: f32) {
        self.hurt_entity_hit(target, src, amount);
    }

    /// Same as hurt_entity, true when a mob or thing took the hit. Players report false.
    pub(crate) fn hurt_entity_hit(&mut self, target: i32, src: DamageSource, amount: f32) -> bool {
        if crate::wind::breeze_immune(self, target, &src) {
            return false;
        }
        // A creative player behind the hit reaches through invulnerability.
        let mut src = src;
        src.creative |= src
            .attacker
            .filter(|_| src.by_player)
            .and_then(|a| self.entities.get_mut(a))
            .is_some_and(|a| crate::combat::creative(a));
        let tick = self.tick;
        let mut fx = Vec::new();
        // The loot of a kill sees everyone behind it with their gear, like vanilla.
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
        let was_alive = e.is_alive();
        // Players take their hit later in the queue, which throws them itself.
        let hit = crate::plugin_events::with_dealers(dealers, || {
            magnetite_entity::loot::with_killers(gear, || e.hurt(&src, amount, tick, &mut fx))
        }) && !e.is_player();
        let resist = e
            .mob_attribute("knockback_resistance")
            .map_or(0.0, |(_, v)| v);
        let pos = e.pos;
        let state = e.pub_state();
        let killed = was_alive && !e.is_alive();
        if let Some(p) = self.entities.published(target) {
            p.publish(&state);
        }
        if killed
            && src.by_player
            && let Some(att) = src.attacker
        {
            self.killed_by_player_hit(att, target, &src);
        }
        // An adult hoglin or zoglin throws the mob it hit, like vanilla hurtAndThrowTarget.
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

    /// Two animals in love breed, spawning a baby and experience.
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
        // Sniffers mate only while idle, scenting or happy, like Sniffer canMate.
        let ready = |e: &GameEntity| {
            e.is_alive()
                && e.mob().is_some_and(|m| m.x.love > 0 && m.x.age == 0)
                && (e.kind.name != "minecraft:sniffer" || e.sniffer_can_mate())
        };
        if !ready(ea) || !ready(eb) {
            return;
        }
        // Turtles have no baby, the first one carries eggs home, like vanilla TurtleBreedGoal.
        let turtle = ea.kind.name == "minecraft:turtle";
        let child = match breed_child(ea, eb) {
            Some(_) if turtle => None,
            Some(c) => Some(c),
            None => return,
        };
        let pos = ea.pos;
        // The player who fed one of the parents gets the credit. Safe for the same reason.
        let feeder = self.views.keys().copied().find(|pid| {
            unsafe { self.entities.get_shared(*pid) }
                .and_then(|p| p.player())
                .is_some_and(|s| s.stats.fed.iter().any(|f| *f == a || *f == b))
        });
        let mut rng = Rng::new(self.tick ^ a as u64);
        let mut xp = 1 + rng.next_int(7);
        // Paper asks the breed event before the parents rest. Egg layers skip it.
        if let Some(c) = child.as_ref()
            && c.kind.name != "minecraft:sniffer"
            && magnetite_entity::life_events::listening_breed_tame()
        {
            let who = |e: &GameEntity| magnetite_entity::entity_events::Who::of(e);
            let kid = magnetite_entity::entity_events::Who {
                id: -1,
                kind: c.kind.name,
                pos: c.pos.to_array(),
            };
            let empty = magnetite_protocol::types::ItemStack::empty();
            match magnetite_entity::life_events::breed(kid, who(ea), who(eb), feeder, &empty, xp) {
                Some(n) => xp = n,
                None => {
                    for id in [a, b] {
                        if let Some(m) = self.entities.get_mut(id).and_then(|e| e.mob_mut()) {
                            m.x.love = 0;
                        }
                    }
                    return;
                }
            }
        }
        let parent_f = crate::advancements::EntF::of(ea);
        let partner_f = crate::advancements::EntF::of(eb);
        let child_f = child.as_ref().map(|c| crate::advancements::EntF {
            kind: c.kind.name.to_owned(),
            pos: c.pos.to_array(),
            baby: true,
            ..Default::default()
        });
        let denied = child.as_ref().is_some_and(|c| {
            crate::plugin_events::spawn(
                c.kind.name,
                c.pos.to_array(),
                crate::plugin_events::reason::BREEDING,
                Some(ea.dim),
            )
        });
        for id in [a, b] {
            if let Some(e) = self.entities.get_mut(id) {
                finish_breeding(e);
            }
        }
        if turtle && let Some(e) = self.entities.get_mut(a) {
            e.turtle_bred();
        }
        if let Some(pid) = feeder
            && let Some(p) = self.entities.get_mut(pid)
        {
            if let Some(s) = p.player_mut() {
                s.stats.fed.retain(|f| *f != a && *f != b);
            }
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
        if let Some(mut child) = child.filter(|_| !denied) {
            // A sniffer lays an egg instead of a baby, like Sniffer spawnChildFromBreeding.
            if child.kind.name == "minecraft:sniffer" {
                crate::mob_gear::lay_sniffer_egg(self, pos);
            } else {
                child.id = self.entities.reserve_id();
                self.add_entity(spawned(child));
            }
        }
        // Breeding experience is a mob drop, like vanilla Animal and TurtleBreedGoal.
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
        let orb = new_orb(0, pos, Vec3::ZERO, xp, entity_rng());
        self.add_entity(spawned(orb));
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
            .push((target, [pos.x, pos.y, pos.z, yaw, pitch]));
    }
}

#[cfg(test)]
#[path = "zombie_goals_tests.rs"]
mod zombie_goals_tests;
