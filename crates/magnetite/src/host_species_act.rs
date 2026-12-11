// Species actions plugins start, like Creeper explode or Villager restock, and merchant trades.

use super::Val;
use crate::game::{Game, GameEntity};
use magnetite_entity::{BlockView, Effect, NearPlayer, Vec3};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_protocol::types::{ItemCost, ItemStack, MerchantOffer, MetaValue};

// Blocks of the active world for the actions that look at them, with no players near.
struct HostLevel<'a> {
    reader: crate::explosion::Reader<'a>,
    tick: u64,
}

impl BlockView for HostLevel<'_> {
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.reader.block(x, y, z)
    }
}

impl magnetite_entity::Level for HostLevel<'_> {
    fn tick(&self) -> u64 {
        self.tick
    }

    fn nearest_player(&self, _pos: Vec3, _range: f64) -> Option<NearPlayer> {
        None
    }

    fn player(&self, _id: i32) -> Option<NearPlayer> {
        None
    }
}

fn kind(e: &GameEntity) -> &'static str {
    e.kind.name.trim_start_matches("minecraft:")
}

fn yes(b: bool) -> Val {
    Val::Long(i64::from(b))
}

// The level of a villager from its synched data.
fn villager_level(e: &GameEntity) -> i32 {
    match e
        .meta
        .get(magnetite_data::entity_data::villager::DATA_VILLAGER_DATA.index)
    {
        Some(MetaValue::VillagerData(d)) => d.level,
        _ => 1,
    }
}

fn set_villager_level(e: &mut GameEntity, level: i32) {
    let index = magnetite_data::entity_data::villager::DATA_VILLAGER_DATA.index;
    if let Some(MetaValue::VillagerData(mut d)) = e.meta.get(index).cloned() {
        d.level = level;
        e.meta.set(index, MetaValue::VillagerData(d));
    }
    if let Some(t) = e.mob_mut().and_then(|m| m.x.trading.as_deref_mut()) {
        t.level = level;
    }
}

// Adds offers of the current level, like the Paper updateTrades. False when no trades exist there.
fn add_trades(e: &mut GameEntity, amount: usize) -> Option<bool> {
    let (prof, level) = {
        let t = e.mob()?.x.trading.as_deref()?;
        (t.profession.clone(), t.level.max(1))
    };
    let mut rng = magnetite_entity::Rng::new(e.rng.next_long() as u64);
    let mut picked: Vec<MerchantOffer> = Vec::new();
    // Each pick shuffles the level set again, distinct offers are kept until enough came.
    for _ in 0..amount.saturating_mul(4).max(4) {
        let batch = magnetite_entity::mob::villager::level_offers(&prof, level, &mut rng);
        if batch.is_empty() {
            return Some(false);
        }
        for o in batch {
            if picked.len() < amount && !picked.contains(&o) {
                picked.push(o);
            }
        }
        if picked.len() >= amount {
            break;
        }
    }
    e.mob_mut()?.x.trading.as_deref_mut()?.offers.extend(picked);
    Some(true)
}

// Like MerchantOffer updateDemand.
fn update_demand(e: &mut GameEntity) -> Option<()> {
    for o in &mut e.mob_mut()?.x.trading.as_deref_mut()?.offers {
        o.demand += o.uses - (o.max_uses - o.uses);
    }
    Some(())
}

// Turns a villager into a zombie villager keeping trades and gossip, like Paper zombify.
fn zombify(g: &mut Game, id: i32) -> Option<i32> {
    let difficulty = crate::survival::rules::difficulty();
    let e = g.entities.get_mut(id)?;
    if kind(e) != "villager" || !e.is_alive() || e.removed {
        return None;
    }
    let how = magnetite_entity::mob::convert::Conversion::Infection { zombie: -1 };
    let new = e.conversion_of(how, difficulty)?;
    if crate::conversions::transform_cancelled(
        e,
        magnetite_entity::life_events::reason::INFECTION,
        &new,
    ) {
        return None;
    }
    let at = (!e.is_silent()).then(|| {
        let p = e.pos;
        [p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32]
    });
    let made = g.finish_conversion(id, new, crate::plugin_events::reason::CUSTOM)?;
    if let Some(at) = at {
        g.entity_level_event(1026, at, 0);
    }
    Some(made)
}

// A copy of an allay, like Paper duplicateAllay, both wait the vanilla cooldown.
fn duplicate(g: &mut Game, id: i32) -> Option<i32> {
    let twin = g.entities.get_mut(id)?.duplicate_allay()?;
    Some(g.add_entity(magnetite_entity::spawned(twin)))
}

// True for an entity a warden may be angry at, like Warden canTargetEntity.
fn warden_can_target(g: &Game, id: i32) -> bool {
    g.ent(id).is_some_and(|t| {
        let living = magnetite_data::entities::by_name(t.kind.name).is_some_and(|k| k.is_living());
        let survival = t.player().is_none_or(|p| {
            matches!(
                p.game_mode,
                magnetite_command::GameMode::Survival | magnetite_command::GameMode::Adventure
            )
        });
        living
            && survival
            && t.is_alive()
            && !t.removed
            && !matches!(t.kind.name, "minecraft:warden" | "minecraft:armor_stand")
    })
}

/// Reads the anger of a warden, at one entity, the highest, or who it is angry at.
pub(super) fn warden_read(g: &Game, e: &GameEntity, key: &str) -> Option<Val> {
    if let Some(at) = key.strip_prefix("anger_at:") {
        return Some(Val::Long(i64::from(e.warden_anger(at.parse().ok()?)?)));
    }
    Some(match key {
        "highest_anger" => Val::Long(i64::from(e.warden_highest_anger()?)),
        "angry_at" => {
            e.warden_highest_anger()?;
            let first = e
                .warden_angry_candidates()
                .into_iter()
                .find(|&c| warden_can_target(g, c));
            Val::Long(i64::from(first.unwrap_or(-1)))
        }
        _ => return None,
    })
}

// Changes the anger of a warden at an entity, like CraftWarden increaseAnger and setAnger.
fn warden_anger(g: &mut Game, id: i32, action: &str, v: &Val) -> Option<Val> {
    let (target, amount) = match action {
        "clear_anger" => (v.int()?, 0),
        _ => {
            let s = v.text()?;
            let (t, n) = s.split_once(',')?;
            (t.trim().parse().ok()?, n.trim().parse().ok()?)
        }
    };
    let (uuid, player) = {
        let t = g.ent(target)?;
        (t.uuid, t.is_player())
    };
    let e = g.entities.get_mut(id)?;
    if action != "add_anger" && !e.warden_clear_anger(target) {
        return None;
    }
    if action != "clear_anger" && !e.warden_add_anger(target, uuid, player, amount) {
        return None;
    }
    Some(Val::None)
}

/// Runs one action, none when the entity cannot do it.
pub(super) fn act(g: &mut Game, id: i32, action: &str, v: &Val) -> Option<Val> {
    // An entity or target a plugin spawned in this window joins the world first, like Paper.
    let target = match action {
        "ranged_attack" | "ram" | "teleport_towards" => v.int(),
        _ => None,
    };
    let ids: Vec<i32> = [Some(id), target].into_iter().flatten().collect();
    g.land_spawns(&ids);
    let now = g.world.game_time;
    let tick = g.tick;
    let mut fx: Vec<Effect> = Vec::new();
    let out = match action {
        "zombify" => Val::Long(i64::from(zombify(g, id)?)),
        "duplicate" => Val::Long(i64::from(duplicate(g, id)?)),
        "teleport_random" | "teleport_towards" => {
            let towards = match action {
                "teleport_towards" => {
                    let t = g.ent(v.int()?)?;
                    Some(Vec3::new(t.pos.x, t.pos.y + t.eye_height(), t.pos.z))
                }
                _ => None,
            };
            let level = HostLevel {
                reader: crate::explosion::Reader(&g.chunks),
                tick,
            };
            let e = g.entities.get_mut(id)?;
            if kind(e) != "enderman" {
                return None;
            }
            let moved = match towards {
                Some(to) => e.enderman_teleport_towards(&level, to, &mut fx),
                None => e.enderman_teleport(&level, &mut fx),
            };
            yes(moved)
        }
        "add_anger" | "set_anger" | "clear_anger" => warden_anger(g, id, action, v)?,
        "disturb" => {
            // Like WardenAi setDisturbanceLocation, only inside the world border.
            let pos = super::table::pos_of(v)??;
            let angry = g
                .ent(id)
                .map(|e| e.warden_angry_candidates())
                .is_some_and(|c| c.into_iter().any(|c| warden_can_target(g, c)));
            let inside = g
                .world
                .cmd
                .border
                .within(f64::from(pos[0]), f64::from(pos[2]), 0.0);
            let e = g.entities.get_mut(id)?;
            if inside {
                yes(e.warden_disturb(pos, angry))
            } else {
                yes(e.warden_highest_anger().is_some())
            }
        }
        "ranged_attack" => {
            // Like the Paper RangedEntity rangedAttack, the mob fires once at a living entity.
            let t = g.ent(v.int()?)?;
            if t.id == id || !t.is_alive() {
                return None;
            }
            let target = NearPlayer {
                id: t.id,
                pos: t.pos,
                eye_height: t.eye_height(),
                attackable: true,
            };
            let level = HostLevel {
                reader: crate::explosion::Reader(&g.chunks),
                tick,
            };
            let e = g.entities.get_mut(id)?;
            if !e.is_alive() || !e.ranged_attack(&target, &level, &mut fx) {
                return None;
            }
            Val::None
        }
        "can_dig" | "dig_spot" => {
            // Like CraftSniffer canDig and findPossibleDigLocation.
            let level = HostLevel {
                reader: crate::explosion::Reader(&g.chunks),
                tick,
            };
            let e = g.entities.get_mut(id)?;
            if kind(e) != "sniffer" {
                return None;
            }
            if action == "can_dig" {
                yes(e.sniffer_can_dig(&level))
            } else {
                super::table::pos_text(e.sniffer_dig_spot(&level))
            }
        }
        "ignite" => {
            // Like the Paper SulfurCube ignite, true once the fuse burns.
            let e = g.entities.get_mut(id)?;
            if kind(e) != "sulfur_cube" {
                return None;
            }
            if e.sulfur_can_explode() {
                g.apply_effects(vec![Effect::Game(magnetite_entity::GameOp::PrimeSulfur {
                    cube: id,
                    imminent: v.flag()?,
                    powered_only: false,
                })]);
            }
            yes(g.ent(id).is_some_and(|e| e.sulfur_primed()))
        }
        "ram" => {
            // Like the Paper Goat ram, the goat goes for a living entity.
            let target = v.int()?;
            if target == id || g.ent(target).is_none_or(|t| !t.is_alive()) {
                return None;
            }
            let e = g.entities.get_mut(id)?;
            if kind(e) != "goat" {
                return None;
            }
            yes(e.mob_mut()?.ram(target))
        }
        "sleep" | "wakeup" => {
            let level = HostLevel {
                reader: crate::explosion::Reader(&g.chunks),
                tick,
            };
            let e = g.entities.get_mut(id)?;
            if kind(e) != "villager" {
                return None;
            }
            let mut b = e.mob_mut()?.x.villager.take()?;
            let done = if action == "sleep" {
                match super::table::pos_of(v).flatten() {
                    Some(bed) => e.start_sleeping(&mut b, &level, bed, &mut fx),
                    None => false,
                }
            } else {
                e.stop_sleeping(&mut b, &level, now, &mut fx);
                true
            };
            if let Some(m) = e.mob_mut() {
                m.x.villager = Some(b);
            }
            yes(done)
        }
        _ => {
            let e = g.entities.get_mut(id)?;
            let name = kind(e);
            match (action, name) {
                ("explode", "creeper") => {
                    e.creeper_explode(&mut fx);
                    Val::None
                }
                ("shake_head", "villager") => {
                    e.villager_no(&mut fx);
                    Val::None
                }
                ("update_demand", "villager") => {
                    update_demand(e)?;
                    Val::None
                }
                ("restock", "villager") => {
                    // Like Villager restock, demand first, then the uses start over.
                    update_demand(e)?;
                    let m = e.mob_mut()?;
                    for o in &mut m.x.trading.as_deref_mut()?.offers {
                        o.uses = 0;
                        o.out_of_stock = false;
                    }
                    let b = m.x.villager.as_deref_mut()?;
                    b.last_restock = now;
                    b.restocks_today += 1;
                    Val::None
                }
                ("reset_offers", "villager" | "wandering_trader") => {
                    e.mob_mut()?.x.trading.as_deref_mut()?.offers.clear();
                    e.trade_offers();
                    Val::None
                }
                ("add_trades", "villager") => {
                    let n = usize::try_from(v.int()?).ok().filter(|n| *n > 0)?;
                    // Offers that were never shown come first, like vanilla getOffers.
                    e.trade_offers();
                    yes(add_trades(e, n)?)
                }
                ("increase_level", "villager") => {
                    // Like Paper increaseLevel, each level up adds the trades of the new level.
                    let n = v.int().filter(|n| *n > 0)?;
                    let target = villager_level(e) + n;
                    if !(1..=5).contains(&target) {
                        return None;
                    }
                    e.trade_offers();
                    let prof = e.mob()?.x.trading.as_deref()?.profession.clone();
                    let has_trades = !matches!(prof.as_str(), "none" | "nitwit");
                    if !has_trades {
                        set_villager_level(e, target);
                        return Some(yes(false));
                    }
                    for _ in 0..n {
                        let next = villager_level(e) + 1;
                        set_villager_level(e, next);
                        add_trades(e, 2)?;
                    }
                    yes(true)
                }
                ("roll_up", "armadillo") => {
                    e.armadillo_roll_up(&mut fx);
                    Val::None
                }
                ("roll_out", "armadillo") => {
                    e.armadillo_roll_out(&mut fx);
                    Val::None
                }
                ("shear", _) => {
                    // Like the Paper shear, with the sound in the given category.
                    let source = v.int().filter(|s| (0..=10).contains(s))?;
                    if !matches!(
                        name,
                        "sheep" | "mooshroom" | "snow_golem" | "bogged" | "copper_golem"
                    ) {
                        return None;
                    }
                    crate::dispense_entity::shear(e, source, &mut fx);
                    Val::None
                }
                _ => return None,
            }
        }
    };
    if !fx.is_empty() {
        g.apply_effects(fx);
    }
    Some(out)
}

// The wire form of a stack, empty bytes for the empty stack.
fn item_bytes(w: &mut WireWriter, s: &ItemStack) {
    crate::plugin_events::item(w, s);
}

fn cost_stack(c: &ItemCost) -> ItemStack {
    let mut s = ItemStack::new(c.item, c.count);
    s.components.added = c.components.clone();
    s
}

fn cost_of(s: &ItemStack) -> Option<ItemCost> {
    (!s.is_empty()).then(|| ItemCost {
        item: s.item,
        count: s.count,
        components: s.components.added.clone(),
    })
}

/// Writes offers like the Java MerchantRecipe codec, see SpeciesVillagers.
fn write_offers(w: &mut WireWriter, offers: &[MerchantOffer]) {
    w.int(offers.len() as i32);
    for o in offers {
        item_bytes(w, &o.result);
        let n = 1 + i32::from(o.cost_b.is_some());
        w.int(n);
        item_bytes(w, &cost_stack(&o.cost_a));
        if let Some(b) = &o.cost_b {
            item_bytes(w, &cost_stack(b));
        }
        w.int(o.uses).int(o.max_uses).int(1).int(o.xp);
        w.double(f64::from(o.price_multiplier));
        w.int(o.demand).int(o.special_price_diff);
    }
}

fn read_offers(r: &mut WireReader<'_>) -> Option<Vec<MerchantOffer>> {
    let n = r.int()?;
    let mut out = Vec::new();
    for _ in 0..n.clamp(0, 1024) {
        let result = crate::plugin_events::parse_item(r.bytes()?);
        let count = r.int()?;
        let mut costs = Vec::new();
        for _ in 0..count.clamp(0, 8) {
            costs.push(crate::plugin_events::parse_item(r.bytes()?));
        }
        let (uses, max_uses, _reward, xp) = (r.int()?, r.int()?, r.int()?, r.int()?);
        let mult = f64::from_bits(r.long()? as u64) as f32;
        let (demand, special) = (r.int()?, r.int()?);
        // Like the vanilla offer, a recipe needs a result and a first cost.
        let Some(cost_a) = costs.first().and_then(cost_of) else {
            continue;
        };
        if result.is_empty() {
            continue;
        }
        out.push(MerchantOffer {
            cost_a,
            result,
            cost_b: costs.get(1).and_then(cost_of),
            out_of_stock: uses >= max_uses,
            uses,
            max_uses,
            xp,
            special_price_diff: special,
            price_multiplier: mult,
            demand,
        });
    }
    Some(out)
}

impl crate::host::GameHost {
    /// Op 125, runs one species action in the main window, see jvm-abi.md.
    pub(crate) fn mob_action(&self, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let action = r.str().ok_or(-1)?.to_owned();
        let v = Val::read(r).ok_or(-1)?;
        // Actions need the world, so they run only where the entity table may change.
        let (out, recs) = crate::world_access::game_mut(|g| {
            let out = act(g, id, &action, &v)?;
            // The mob and the one the action made are read again at once, like Paper sees them.
            let made = match (action.as_str(), &out) {
                ("zombify" | "duplicate", Val::Long(n)) => i32::try_from(*n).ok(),
                _ => None,
            };
            let recs: Vec<(i32, Option<crate::host_mobs::MobRec>)> = [Some(id), made]
                .into_iter()
                .flatten()
                .map(|x| (x, g.entities.get(x).map(crate::host_mobs::MobRec::of)))
                .collect();
            Some((out, recs))
        })
        .ok_or(-3)?
        .ok_or(-1)?;
        let mut ops = self.ops.lock();
        for (x, rec) in recs {
            match rec {
                Some(r) => {
                    ops.mobs.insert(x, r);
                }
                None => {
                    ops.mobs.remove(&x);
                }
            }
        }
        drop(ops);
        out.write(w);
        Ok(())
    }

    /// Op 126, reads or replaces the offers of a villager or wandering trader.
    pub(crate) fn mob_offers(&self, r: &mut WireReader<'_>, w: &mut WireWriter) -> Result<(), i32> {
        let id = r.int().ok_or(-1)?;
        let write = r.int().ok_or(-1)? != 0;
        let offers = if write {
            Some(read_offers(r).ok_or(-1)?)
        } else {
            None
        };
        let out = crate::world_access::game_mut(|g| {
            let e = g.entities.get_mut(id)?;
            if !matches!(kind(e), "villager" | "wandering_trader") {
                return None;
            }
            match offers {
                Some(list) => {
                    e.mob_mut()?.x.trading.as_deref_mut()?.offers = list;
                    Some(Vec::new())
                }
                None => e.trade_offers().map(|(o, _, _)| o),
            }
        })
        .ok_or(-3)?
        .ok_or(-1)?;
        if !write {
            write_offers(w, &out);
        }
        Ok(())
    }
}
