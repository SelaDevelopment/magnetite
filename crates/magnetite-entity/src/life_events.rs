// Events of mob lives through plugin hooks, costing one load without listeners.

use crate::entity_events::Who;
use crate::plugin_hooks::{self as hooks, Answer, Payload, ids};
use magnetite_protocol::types::{ComponentPatch, ItemCost, ItemStack, MerchantOffer};

/// Transform reasons by their Bukkit names.
pub mod reason {
    /// A zombie villager was cured.
    pub const CURED: &str = "CURED";
    /// A skeleton froze in powder snow.
    pub const FROZEN: &str = "FROZEN";
    /// A zombie infected a villager.
    pub const INFECTION: &str = "INFECTION";
    /// A zombie or husk drowned.
    pub const DROWNED: &str = "DROWNED";
    /// A mooshroom was sheared.
    pub const SHEARED: &str = "SHEARED";
    /// Lightning struck the entity.
    pub const LIGHTNING: &str = "LIGHTNING";
    /// A slime split on death.
    pub const SPLIT: &str = "SPLIT";
    /// A piglin or hoglin zombified outside the nether.
    pub const PIGLIN_ZOMBIFIED: &str = "PIGLIN_ZOMBIFIED";
    /// A tadpole grew into a frog.
    pub const METAMORPHOSIS: &str = "METAMORPHOSIS";
    /// Any other reason.
    pub const UNKNOWN: &str = "UNKNOWN";
}

const BREED: i32 = 0;
const TAME: i32 = 1;
const ACQUIRE: i32 = 0;
const REPLENISH: i32 = 1;
const CONVERT: i32 = 0;
const SPLIT: i32 = 1;

fn put(p: &mut Payload, w: Who<'_>) {
    p.entity(w.id, w.kind, w.pos);
}

/// True when a plugin listens to breeding or taming here.
pub fn listening_breed_tame() -> bool {
    hooks::listening(ids::BREED_TAME)
}

/// Asks plugins about a baby two animals make. None when cancelled, else the experience to drop.
pub fn breed(
    child: Who<'_>,
    mother: Who<'_>,
    father: Who<'_>,
    breeder: Option<i32>,
    item: &ItemStack,
    exp: i32,
) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::BREED_TAME, |p| {
        p.int(BREED);
        put(p, child);
        put(p, mother);
        put(p, father);
        p.int(breeder.unwrap_or(-1)).item(item).int(exp);
    }) else {
        return Some(exp);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.int().unwrap_or(exp))
}

/// Asks plugins whether an owner may tame an animal, like EntityTameEvent. True when cancelled.
pub fn tame(animal: Who<'_>, owner: i32) -> bool {
    hooks::cancelled(ids::BREED_TAME, |p| {
        p.int(TAME);
        put(p, animal);
        p.int(owner);
    })
}

/// True when a plugin listens to explosives about to go off here.
pub fn listening_prime() -> bool {
    hooks::listening(ids::EXPLOSION_PRIME)
}

/// Asks plugins about an explosive about to go off. None when cancelled, else radius and fire.
pub fn prime(who: Who<'_>, radius: f32, fire: bool) -> Option<(f32, bool)> {
    let Some(mut a) = hooks::fire(ids::EXPLOSION_PRIME, |p| {
        put(p, who);
        p.double(f64::from(radius)).int(i32::from(fire));
    }) else {
        return Some((radius, fire));
    };
    if a.cancelled() {
        return None;
    }
    let radius = a.double().map_or(radius, |r| r as f32);
    let fire = a.int().map_or(fire, |f| f != 0);
    Some((radius, fire))
}

/// The prime event of an entity, asked only when a plugin listens. None when cancelled.
pub fn prime_entity<P>(
    e: &crate::entity::Entity<P>,
    radius: f32,
    fire: bool,
) -> Option<(f32, bool)> {
    if !listening_prime() {
        return Some((radius, fire));
    }
    prime(Who::of(e), radius, fire)
}

/// True when a plugin listens to air supply changes here.
pub fn listening_air() -> bool {
    hooks::listening(ids::AIR_CHANGE)
}

/// Asks plugins about a new air supply like Paper setAirSupply. None when cancelled.
pub fn air(who: Who<'_>, amount: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::AIR_CHANGE, |p| {
        put(p, who);
        p.int(amount);
    }) else {
        return Some(amount);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.int().unwrap_or(amount))
}

/// True when a plugin listens to villager trades here.
pub fn listening_trade() -> bool {
    hooks::listening(ids::VILLAGER_TRADE)
}

fn cost_stack(c: &ItemCost) -> ItemStack {
    ItemStack {
        count: c.count,
        item: c.item,
        components: ComponentPatch {
            added: c.components.clone(),
            removed: Vec::new(),
        },
    }
}

fn stack_cost(s: ItemStack) -> Option<ItemCost> {
    (!s.is_empty()).then(|| ItemCost {
        item: s.item,
        count: s.count,
        components: s.components.added,
    })
}

fn put_offer(p: &mut Payload, o: &MerchantOffer) {
    p.item(&o.result);
    let costs: Vec<ItemStack> = std::iter::once(&o.cost_a)
        .chain(o.cost_b.as_ref())
        .map(cost_stack)
        .collect();
    p.int(costs.len() as i32);
    for c in &costs {
        p.item(c);
    }
    p.int(o.uses).int(o.max_uses).int(1).int(o.xp);
    p.double(f64::from(o.price_multiplier));
    p.int(o.demand).int(o.special_price_diff);
}

// The recipe listeners left, none when they took every ingredient or the result away.
fn read_offer(a: &mut Answer) -> Option<MerchantOffer> {
    let result = a.item()?;
    let n = a.int()?.clamp(0, 16);
    let mut costs = Vec::new();
    for _ in 0..n {
        costs.push(a.item()?);
    }
    let (uses, max_uses, _reward, xp) = (a.int()?, a.int()?, a.int()?, a.int()?);
    let multiplier = a.double()? as f32;
    let (demand, special) = (a.int()?, a.int()?);
    let mut costs = costs.into_iter().filter_map(stack_cost);
    let cost_a = costs.next()?;
    if result.is_empty() {
        return None;
    }
    Some(MerchantOffer {
        cost_a,
        cost_b: costs.next(),
        out_of_stock: uses >= max_uses,
        result,
        uses,
        max_uses,
        xp,
        special_price_diff: special,
        price_multiplier: multiplier,
        demand,
    })
}

fn trade(sub: i32, villager: Who<'_>, offer: &MerchantOffer) -> Option<MerchantOffer> {
    let Some(mut a) = hooks::fire(ids::VILLAGER_TRADE, |p| {
        p.int(sub);
        put(p, villager);
        put_offer(p, offer);
    }) else {
        return Some(offer.clone());
    };
    if a.cancelled() {
        return None;
    }
    // An answer without a recipe keeps the offer as it was.
    if a.clone().int().is_none() {
        return Some(offer.clone());
    }
    read_offer(&mut a)
}

/// Asks plugins about an offer a villager gains. None when cancelled or without ingredients.
pub fn acquire_trade(villager: Who<'_>, offer: &MerchantOffer) -> Option<MerchantOffer> {
    trade(ACQUIRE, villager, offer)
}

/// Asks plugins about an offer a villager restocks. None when cancelled, else the offer.
pub fn replenish_trade(villager: Who<'_>, offer: &MerchantOffer) -> Option<MerchantOffer> {
    trade(REPLENISH, villager, offer)
}

/// True when a plugin listens to transformations or slime splits here.
pub fn listening_transform() -> bool {
    hooks::listening(ids::TRANSFORM)
}

/// Asks plugins whether an entity may turn into others. True when cancelled.
pub fn transform(from: Who<'_>, why: &str, into: &[Who<'_>]) -> bool {
    hooks::cancelled(ids::TRANSFORM, |p| {
        p.int(CONVERT);
        put(p, from);
        p.str(why).int(into.len() as i32);
        for w in into {
            put(p, *w);
        }
    })
}

/// Asks plugins how many cubes a dying slime splits into. None when cancelled.
pub fn slime_split(cube: Who<'_>, count: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::TRANSFORM, |p| {
        p.int(SPLIT);
        put(p, cube);
        p.int(count);
    }) else {
        return Some(count);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.int().unwrap_or(count))
}
