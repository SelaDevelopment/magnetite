// Enchantment effect components. Entity effects go to the game.

use crate::entity::Entity;
use crate::item_info;
use crate::loot::{self, LootAttack, LootContext, LootEntity, LootEnv, LootWorld};
use crate::math::{Rng, Vec3};
use magnetite_protocol::types::{ComponentValue, ItemStack};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Equipment slots in vanilla order.
pub const SLOTS: [&str; 8] = [
    "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
];

fn short(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// An enchantment definition by name. Data pack ones come from the registry.
pub fn definition(name: &str) -> Option<Arc<Value>> {
    type Cache = (u64, HashMap<String, Option<Arc<Value>>>);
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    let name = short(name);
    let mut c = C
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let generation = magnetite_data::network::registry_generation();
    if c.0 != generation {
        *c = (generation, HashMap::new());
    }
    c.1.entry(name.to_owned())
        .or_insert_with(|| {
            let key = if name.contains(':') {
                name.to_owned()
            } else {
                format!("minecraft:{name}")
            };
            match magnetite_data::network::pack_json("minecraft:enchantment", &key) {
                Some(v) => Some(Arc::new(v.clone())),
                None => magnetite_data::files::data_json(&format!("enchantment/{name}.json"))
                    .map(Arc::new),
            }
        })
        .clone()
}

/// One effect component of a definition as it is written.
pub fn component<'v>(def: &'v Value, name: &str) -> Option<&'v Value> {
    let e = def.get("effects")?;
    e.get(format!("minecraft:{name}")).or_else(|| e.get(name))
}

/// The entries of one effect component of a definition.
pub fn effects<'v>(def: &'v Value, name: &str) -> &'v [Value] {
    component(def, name)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// True if an enchantment works in a slot.
pub fn works_in(def: &Value, slot: &str) -> bool {
    let groups = match def.get("slots") {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        Some(Value::String(s)) => vec![s.as_str()],
        _ => Vec::new(),
    };
    groups.into_iter().any(|g| match short(g) {
        "any" => true,
        "hand" => matches!(slot, "mainhand" | "offhand"),
        "armor" => matches!(slot, "feet" | "legs" | "chest" | "head" | "body"),
        g => g == slot,
    })
}

/// True when any enchantment of a stack has an effect component.
pub fn has_component(stack: &ItemStack, name: &str) -> bool {
    !stack.is_empty()
        && item_info::enchantments(stack)
            .into_iter()
            .any(|(n, _)| definition(&n).is_some_and(|d| component(&d, name).is_some()))
}

/// How many enchantments of a stack have an effect component and work in a slot.
pub fn count_in_slot(stack: &ItemStack, name: &str, slot: &str) -> usize {
    let works = |d: &Value| component(d, name).is_some() && works_in(d, slot);
    item_info::enchantments(stack)
        .into_iter()
        .filter(|(n, _)| definition(n).is_some_and(|d| works(&d)))
        .count()
}

/// What the conditions of an enchantment effect may read.
#[derive(Default, Clone, Copy)]
pub struct EnchantContext<'a> {
    /// The this entity.
    pub this: Option<&'a LootEntity>,
    /// The damage of a hit with its attacker and direct attacker.
    pub attack: Option<&'a LootAttack>,
    /// Where the effect happens.
    pub origin: Option<[f64; 3]>,
    /// Whether a location effect was active before.
    pub active: Option<bool>,
    /// The enchanted item.
    pub tool: Option<&'a ItemStack>,
    /// The block a projectile hit.
    pub state: Option<u32>,
    /// The world around the origin.
    pub world: Option<&'a dyn LootWorld>,
}

struct Env<'a, 'r> {
    ctx: EnchantContext<'a>,
    level: i32,
    rng: &'r mut Rng,
}

impl LootEnv for Env<'_, '_> {
    fn next_int(&mut self, bound: i32) -> i32 {
        self.rng.next_int(bound.max(1))
    }

    fn next_float(&mut self) -> f32 {
        self.rng.next_float()
    }

    fn enchantment_level(&self) -> Option<i32> {
        Some(self.level)
    }

    fn context_condition(&mut self, kind: &str, c: &Value) -> Option<bool> {
        let world = self.ctx.world;
        if let Some(holds) = world.and_then(|w| w.condition(kind, c, &self.ctx, self.level)) {
            return Some(holds);
        }
        let a = self.ctx.attack;
        Some(match kind {
            "entity_properties" => {
                let who = match c.get("entity").and_then(Value::as_str) {
                    Some("this") => self.ctx.this,
                    Some("attacker") => a.and_then(|a| a.attacker.as_ref()),
                    Some("direct_attacker") => a.and_then(|a| a.direct_attacker.as_ref()),
                    Some("attacking_player") => a.and_then(|a| a.player.as_ref()),
                    _ => None,
                };
                c.get("predicate")
                    .is_none_or(|p| who.is_some_and(|e| e.matches(p)))
            }
            "damage_source_properties" => {
                self.ctx.origin.is_some() && a.is_some_and(|a| a.damage_matches(c.get("predicate")))
            }
            "enchantment_active_check" => {
                let want = c.get("active").and_then(Value::as_bool);
                self.ctx.active.is_some() && self.ctx.active == want
            }
            "match_tool" => self.ctx.tool.is_some_and(|t| loot::tool_matches(t, c)),
            "location_check" => {
                let ctx = LootContext {
                    origin: self.ctx.origin,
                    world: self.ctx.world,
                    ..Default::default()
                };
                loot::location_check(&ctx, c)
            }
            "environment_attribute_check" => {
                loot::attribute_check(self.ctx.world, c, self.ctx.origin)
            }
            "killed_by_player" => false,
            _ => return None,
        })
    }
}

/// True when the requirements of one effect entry hold.
pub fn requirements_hold(
    entry: &Value,
    ctx: EnchantContext<'_>,
    level: i32,
    rng: &mut Rng,
) -> bool {
    entry
        .get("requirements")
        .is_none_or(|r| loot::test(&mut Env { ctx, level, rng }, r, 0))
}

/// Runs a value effect such as add or multiply.
pub fn process(effect: &Value, level: i32, value: f32, rng: &mut Rng) -> f32 {
    let lv = |k: &str| loot::level_value(effect.get(k).unwrap_or(&Value::Null), level);
    let kind = effect.get("type").and_then(Value::as_str).map_or("", short);
    match kind {
        "add" => value + lv("value"),
        "multiply" => value * lv("factor"),
        "set" => lv("value"),
        "exponential" => {
            (f64::from(value) * f64::from(lv("base")).powf(f64::from(lv("exponent")))) as f32
        }
        "remove_binomial" => {
            let p = lv("chance");
            let n = value;
            let mut drop = 0i64;
            if n > 128.0 && n * p >= 20.0 && n * (1.0 - p) >= 20.0 {
                let miu = f64::from(n * p).floor();
                let sigma = f64::from(n * p * (1.0 - p)).sqrt();
                drop = (miu + rng.next_gaussian() * sigma).round() as i64;
                drop = drop.clamp(0, n as i64);
            } else {
                let mut y = 0.0f32;
                while y < n {
                    if rng.next_float() < p {
                        drop += 1;
                    }
                    y += 1.0;
                }
            }
            n - drop as f32
        }
        "all_of" => effect
            .get("effects")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .fold(value, |v, e| process(e, level, v, rng)),
        _ => value,
    }
}

/// Runs one value component of every enchantment on an item without a slot check.
pub fn modify_value(
    component: &str,
    item: &ItemStack,
    ctx: EnchantContext<'_>,
    mut value: f32,
    rng: &mut Rng,
) -> f32 {
    if item.is_empty() {
        return value;
    }
    for (name, level) in item_info::enchantments(item) {
        let Some(def) = definition(&name) else {
            continue;
        };
        for entry in effects(&def, component) {
            if requirements_hold(entry, ctx, level, rng)
                && let Some(e) = entry.get("effect")
            {
                value = process(e, level, value, rng);
            }
        }
    }
    value
}

/// Runs one value component over worn and held items in each enchantment slot.
pub fn modify_worn_value(
    component: &str,
    equipment: &[(&'static str, ItemStack)],
    ctx: EnchantContext<'_>,
    mut value: f32,
    rng: &mut Rng,
) -> f32 {
    for (slot, item) in equipment {
        for (name, level) in item_info::enchantments(item) {
            let Some(def) = definition(&name).filter(|d| works_in(d, slot)) else {
                continue;
            };
            for entry in effects(&def, component) {
                if requirements_hold(entry, ctx, level, rng)
                    && let Some(e) = entry.get("effect")
                {
                    value = process(e, level, value, rng);
                }
            }
        }
    }
    value
}

/// Chance of a worn item to drop after the enchantments of both sides of a kill.
pub fn equipment_drop_chance(ctx: EnchantContext<'_>, mut chance: f32, rng: &mut Rng) -> f32 {
    let killer = ctx.attack.and_then(|a| a.attacker.as_ref());
    let Some(killer) = killer.filter(|k| k.living) else {
        return chance;
    };
    let victim = ctx.this.map(|v| ("victim", v));
    for (side, who) in victim.into_iter().chain([("attacker", killer)]) {
        for (slot, item) in &who.equipment {
            for (name, level) in item_info::enchantments(item) {
                let Some(def) = definition(&name).filter(|d| works_in(d, slot)) else {
                    continue;
                };
                for entry in effects(&def, "equipment_drops") {
                    if entry.get("enchanted").and_then(Value::as_str) == Some(side)
                        && requirements_hold(entry, ctx, level, rng)
                        && let Some(e) = entry.get("effect")
                    {
                        chance = process(e, level, chance, rng);
                    }
                }
            }
        }
    }
    chance
}

/// True when a worn enchantment makes the wearer immune to a hit.
pub fn immune(
    equipment: &[(&'static str, ItemStack)],
    ctx: EnchantContext<'_>,
    rng: &mut Rng,
) -> bool {
    equipment.iter().any(|(slot, item)| {
        item_info::enchantments(item)
            .into_iter()
            .any(|(name, level)| {
                definition(&name).is_some_and(|def| {
                    works_in(&def, slot)
                        && effects(&def, "damage_immunity")
                            .iter()
                            .any(|e| requirements_hold(e, ctx, level, rng))
                })
            })
    })
}

/// Durability an item loses after its enchantments.
pub fn durability_change(item: &ItemStack, amount: i32, rng: &mut Rng) -> i32 {
    if amount <= 0 {
        return amount;
    }
    let ctx = EnchantContext {
        tool: Some(item),
        ..Default::default()
    };
    modify_value("item_damage", item, ctx, amount as f32, rng) as i32
}

/// True when an item wears out.
pub fn damageable(item: &ItemStack) -> bool {
    !item.is_empty()
        && item_info::max_damage(item) > 0
        && item_info::patched(item, "unbreakable").is_none()
}

/// Wears an item after unbreaking. True when it broke.
pub fn wear(item: &mut ItemStack, amount: i32, rng: &mut Rng) -> bool {
    if !damageable(item) {
        return false;
    }
    let change = durability_change(item, amount, rng);
    lose(item, change)
}

// Takes durability from an item. True when it broke.
fn lose(item: &mut ItemStack, change: i32) -> bool {
    if change == 0 {
        return false;
    }
    let total = item_info::damage(item) + change;
    set_damage(item, total);
    if total >= item_info::max_damage(item) {
        item.count -= 1;
        if item.count <= 0 {
            *item = ItemStack::empty();
        }
        return true;
    }
    false
}

/// Wears an item of a mob after unbreaking and plugins. True when it broke.
pub fn wear_of<P>(e: &Entity<P>, item: &mut ItemStack, amount: i32, rng: &mut Rng) -> bool {
    if !damageable(item) {
        return false;
    }
    let change = durability_change(item, amount, rng);
    if change <= 0 {
        return false;
    }
    let change = crate::body_hooks::item_damage(e, item, change);
    lose(item, change)
}

/// A stack with another level of an enchantment it has.
pub fn with_level(item: &ItemStack, name: &str, level: i32) -> ItemStack {
    let mut out = item.clone();
    let kind = magnetite_data::registries::DATA_COMPONENT_TYPE.id("minecraft:enchantments");
    let reg = magnetite_data::network::registry("minecraft:enchantment");
    let id = reg.and_then(|r| {
        r.entries
            .iter()
            .position(|e| e.id.trim_start_matches("minecraft:") == name)
    });
    for c in &mut out.components.added {
        if Some(c.kind as u32) == kind
            && let ComponentValue::Enchantments(list) = &mut c.value
        {
            for e in list
                .iter_mut()
                .filter(|e| Some(e.enchantment as usize) == id)
            {
                e.level = level;
            }
        }
    }
    out
}

/// True for a worn out item that stays in its slot.
pub fn broken(item: &ItemStack) -> bool {
    damageable(item) && item_info::damage(item) >= item_info::max_damage(item)
}

/// Sets the damage component of a stack.
pub fn set_damage(item: &mut ItemStack, damage: i32) {
    let Some(id) = magnetite_data::registries::DATA_COMPONENT_TYPE.id("minecraft:damage") else {
        return;
    };
    crate::item_nbt::put_component(item, id as i32, ComponentValue::VarInt(damage));
}

/// Who an entity effect of a hit lands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The entity behind the damage.
    Attacker,
    /// The entity that dealt it directly.
    Damaging,
    /// The entity that was hit.
    Victim,
}

impl Target {
    fn parse(v: Option<&Value>) -> Option<Self> {
        Some(match v?.as_str()? {
            "attacker" => Self::Attacker,
            "damaging_entity" => Self::Damaging,
            "victim" => Self::Victim,
            _ => return None,
        })
    }
}

/// An entity effect that fired.
#[derive(Debug, Clone, PartialEq)]
pub struct Fired {
    /// The effect, such as an ignite or an explosion.
    pub effect: Value,
    /// Level of the enchantment.
    pub level: i32,
    /// Entity the effect applies to.
    pub target: i32,
    /// Where it applies.
    pub pos: Vec3,
    /// Entity that holds or wears the enchanted item.
    pub owner: Option<i32>,
    /// Slot of the enchanted item.
    pub slot: Option<&'static str>,
    /// The enchanted item.
    pub item: i32,
}

/// The parties of a hit for its post attack effects.
#[derive(Clone, Copy)]
pub struct HitParties<'a> {
    /// The victim with its equipment.
    pub victim: &'a LootEntity,
    /// Victim position.
    pub victim_pos: Vec3,
    /// The damage with its attacker and direct attacker.
    pub attack: &'a LootAttack,
    /// Attacker id and position.
    pub attacker: Option<(i32, Vec3)>,
    /// Direct attacker id and position.
    pub direct: Option<(i32, Vec3)>,
    /// The weapon also works without an attacker.
    pub lone: bool,
    /// The world around the victim.
    pub world: Option<&'a dyn LootWorld>,
}

impl HitParties<'_> {
    fn ctx(&self) -> EnchantContext<'_> {
        EnchantContext {
            this: Some(self.victim),
            attack: Some(self.attack),
            origin: Some(self.victim_pos.to_array()),
            world: self.world,
            ..Default::default()
        }
    }

    fn resolve(&self, t: Target) -> Option<(i32, Vec3)> {
        match t {
            Target::Attacker => self.attacker,
            Target::Damaging => self.direct,
            Target::Victim => Some((self.victim.id, self.victim_pos)),
        }
    }
}

// An enchanted item on one side of a hit.
struct Side<'a> {
    item: &'a ItemStack,
    slot: Option<&'static str>,
    owner: Option<i32>,
    side: Target,
}

// The targeted entries of one item for one side of a hit.
fn post_attack_item(s: &Side<'_>, hit: &HitParties<'_>, rng: &mut Rng, out: &mut Vec<Fired>) {
    for (name, level) in item_info::enchantments(s.item) {
        let works = |d: &Value| s.slot.is_none_or(|slot| works_in(d, slot));
        let Some(def) = definition(&name).filter(|d| works(d)) else {
            continue;
        };
        for entry in effects(&def, "post_attack") {
            if Target::parse(entry.get("enchanted")) != Some(s.side) {
                continue;
            }
            if !requirements_hold(entry, hit.ctx(), level, rng) {
                continue;
            }
            let affected = Target::parse(entry.get("affected"));
            let Some((target, pos)) = affected.and_then(|t| hit.resolve(t)) else {
                continue;
            };
            if let Some(e) = entry.get("effect") {
                out.push(Fired {
                    effect: e.clone(),
                    level,
                    target,
                    pos,
                    owner: s.owner,
                    slot: s.slot,
                    item: s.item.item,
                });
            }
        }
    }
}

/// Post attack effects of a hit.
pub fn post_attack(hit: &HitParties<'_>, weapon: Option<&ItemStack>, rng: &mut Rng) -> Vec<Fired> {
    let mut out = Vec::new();
    if hit.victim.living {
        for slot in SLOTS {
            let mut worn = hit.victim.equipment.iter();
            if let Some((_, item)) = worn.find(|(s, i)| *s == slot && !i.is_empty()) {
                let side = Side {
                    item,
                    slot: Some(slot),
                    owner: Some(hit.victim.id),
                    side: Target::Victim,
                };
                post_attack_item(&side, hit, rng, &mut out);
            }
        }
    }
    let held = hit.attack.attacker.as_ref().is_some_and(|a| a.living);
    if let Some(w) = weapon.filter(|w| !w.is_empty() && (held || hit.lone)) {
        let side = Side {
            item: w,
            slot: held.then_some("mainhand"),
            owner: hit.attacker.filter(|_| held).map(|a| a.0),
            side: Target::Attacker,
        };
        post_attack_item(&side, hit, rng, &mut out);
    }
    out
}

/// Plain entity effects of one component on an item in a slot.
pub fn entity_effects(
    component: &str,
    item: &ItemStack,
    slot: &'static str,
    who: &LootEntity,
    pos: Vec3,
    rng: &mut Rng,
) -> Vec<Fired> {
    let ctx = EnchantContext {
        this: Some(who),
        origin: Some(pos.to_array()),
        ..Default::default()
    };
    gather(component, item, Some(slot), ctx, Some(who.id), rng)
}

/// Plain entity effects of one component on an item that is in no slot.
pub fn loose_effects(
    component: &str,
    item: &ItemStack,
    ctx: EnchantContext<'_>,
    owner: Option<i32>,
    rng: &mut Rng,
) -> Vec<Fired> {
    gather(component, item, None, ctx, owner, rng)
}

// The effects on the this entity of a context at its origin.
fn gather(
    component: &str,
    item: &ItemStack,
    slot: Option<&'static str>,
    ctx: EnchantContext<'_>,
    owner: Option<i32>,
    rng: &mut Rng,
) -> Vec<Fired> {
    let mut out = Vec::new();
    let (Some(who), Some(at)) = (ctx.this, ctx.origin) else {
        return out;
    };
    for (name, level) in item_info::enchantments(item) {
        let works = |d: &Value| slot.is_none_or(|slot| works_in(d, slot));
        let Some(def) = definition(&name).filter(|d| works(d)) else {
            continue;
        };
        for entry in effects(&def, component) {
            if requirements_hold(entry, ctx, level, rng)
                && let Some(e) = entry.get("effect")
            {
                out.push(Fired {
                    effect: e.clone(),
                    level,
                    target: who.id,
                    pos: Vec3::from_array(at),
                    owner,
                    slot,
                    item: item.item,
                });
            }
        }
    }
    out
}

/// One attribute modifier an enchantment adds.
#[derive(Debug, Clone, PartialEq)]
pub struct AttrMod {
    /// Attribute name without the namespace.
    pub attribute: String,
    /// Modifier id with the slot suffix.
    pub id: String,
    /// Amount for the level.
    pub amount: f64,
    /// Add value first.
    pub op: u8,
}

fn attr_mod(effect: &Value, level: i32, slot: &str) -> Option<AttrMod> {
    let attribute = short(effect.get("attribute")?.as_str()?).to_owned();
    let id = effect.get("id")?.as_str()?;
    let id = if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    };
    let amount = loot::level_value(effect.get("amount").unwrap_or(&Value::Null), level);
    let op = match effect.get("operation").and_then(Value::as_str)? {
        "add_value" => crate::attributes::ADD_VALUE,
        "add_multiplied_base" => crate::attributes::ADD_MULTIPLIED_BASE,
        _ => crate::attributes::ADD_MULTIPLIED_TOTAL,
    };
    Some(AttrMod {
        attribute,
        id: format!("{id}/{slot}"),
        amount: f64::from(amount),
        op,
    })
}

/// Attribute modifiers the enchantments of an item add in a slot.
pub fn attribute_mods(item: &ItemStack, slot: &str) -> Vec<AttrMod> {
    let mut out = Vec::new();
    if item.is_empty() {
        return out;
    }
    for (name, level) in item_info::enchantments(item) {
        let Some(def) = definition(&name).filter(|d| works_in(d, slot)) else {
            continue;
        };
        out.extend(
            effects(&def, "attributes")
                .iter()
                .filter_map(|e| attr_mod(e, level, slot)),
        );
    }
    out
}

/// A location effect that is active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveEffect {
    /// Slot of the item.
    pub slot: &'static str,
    /// Enchantment name.
    pub enchantment: String,
    /// Index of the entry in the location changed list.
    pub index: usize,
    /// Level when it became active.
    pub level: i32,
}

/// Enchantment state of a mob gear.
#[derive(Debug, Clone, Default)]
pub struct MobWorn {
    /// Stacks the effects were made from.
    pub worn: Vec<ItemStack>,
    /// Location effects that are active.
    pub active: Vec<ActiveEffect>,
    /// Enchantment attribute modifiers by attribute and id.
    pub mods: Vec<(String, String)>,
    /// Block position of the last location check.
    pub block: Option<[i32; 3]>,
    /// On the ground at the end of the last tick.
    pub ground: bool,
    /// Some worn enchantment has location changed effects.
    pub has_location: bool,
    /// Some worn enchantment has tick effects.
    pub has_tick: bool,
}

/// What a location change asks the game to do.
#[derive(Debug, Clone, PartialEq)]
pub enum LocationOut {
    /// Adds an attribute modifier.
    AddAttr(AttrMod),
    /// Removes an attribute modifier.
    RemoveAttr(AttrMod),
    /// Runs an entity effect.
    Fire(Fired),
}

/// The entity that wears an enchanted item.
#[derive(Clone, Copy)]
pub struct Wearer<'a> {
    /// Slot of the item.
    pub slot: &'static str,
    /// The entity as conditions see it.
    pub who: &'a LootEntity,
    /// Its position.
    pub pos: Vec3,
}

// A location effect turned on or changed block.
fn location_effect(
    effect: &Value,
    (level, item): (i32, i32),
    w: Wearer<'_>,
    on: bool,
    became: bool,
    out: &mut Vec<LocationOut>,
) {
    match effect.get("type").and_then(Value::as_str).map_or("", short) {
        "all_of" => {
            for e in effect
                .get("effects")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                location_effect(e, (level, item), w, on, became, out);
            }
        }
        "attribute" => {
            if let Some(m) = attr_mod(effect, level, w.slot) {
                if !on {
                    out.push(LocationOut::RemoveAttr(m));
                } else if became {
                    out.push(LocationOut::AddAttr(m));
                }
            }
        }
        _ if on => out.push(LocationOut::Fire(Fired {
            effect: effect.clone(),
            level,
            target: w.who.id,
            pos: w.pos,
            owner: Some(w.who.id),
            slot: Some(w.slot),
            item,
        })),
        _ => {}
    }
}

/// Runs the location changed effects of one item in a slot.
pub fn location_changed(
    item: &ItemStack,
    w: Wearer<'_>,
    active: &mut Vec<ActiveEffect>,
    rng: &mut Rng,
    out: &mut Vec<LocationOut>,
) {
    for (name, level) in item_info::enchantments(item) {
        let Some(def) = definition(&name) else {
            continue;
        };
        if !works_in(&def, w.slot) {
            stop_one(&def, &name, w, active, out);
            continue;
        }
        for (index, entry) in effects(&def, "location_changed").iter().enumerate() {
            let key = (name.as_str(), index);
            location_entry(entry, key, (level, item.item), w, active, rng, out);
        }
    }
}

// Runs one location effect or ends it by its conditions.
fn location_entry(
    entry: &Value,
    (name, index): (&str, usize),
    (level, item): (i32, i32),
    w: Wearer<'_>,
    active: &mut Vec<ActiveEffect>,
    rng: &mut Rng,
    out: &mut Vec<LocationOut>,
) {
    let Some(effect) = entry.get("effect") else {
        return;
    };
    let at = active
        .iter()
        .position(|a| a.slot == w.slot && a.enchantment == name && a.index == index);
    let ctx = EnchantContext {
        this: Some(w.who),
        origin: Some(w.pos.to_array()),
        active: Some(at.is_some()),
        ..Default::default()
    };
    if requirements_hold(entry, ctx, level, rng) {
        if at.is_none() {
            active.push(ActiveEffect {
                slot: w.slot,
                enchantment: name.to_owned(),
                index,
                level,
            });
        }
        location_effect(effect, (level, item), w, true, at.is_none(), out);
    } else if let Some(i) = at {
        let gone = active.remove(i);
        location_effect(effect, (gone.level, item), w, false, false, out);
    }
}

/// A location effect that an archetype gives by its name and index.
pub(crate) type GivenEffect = (&'static str, usize, &'static Value);

/// Runs the location effects a swallowed block gives and ends those of the block before.
pub(crate) fn given_effects(
    given: &[GivenEffect],
    item: i32,
    w: Wearer<'_>,
    active: &mut Vec<ActiveEffect>,
    rng: &mut Rng,
    out: &mut Vec<LocationOut>,
) {
    for &(name, index, entry) in given {
        location_entry(entry, (name, index), (1, item), w, active, rng, out);
    }
}

/// Ends active effects that a swallowed block gave.
pub(crate) fn end_given(old: &[GivenEffect], w: Wearer<'_>, out: &mut Vec<LocationOut>) {
    for effect in old.iter().filter_map(|(_, _, entry)| entry.get("effect")) {
        location_effect(effect, (1, 0), w, false, false, out);
    }
}

fn stop_one(
    def: &Value,
    name: &str,
    w: Wearer<'_>,
    active: &mut Vec<ActiveEffect>,
    out: &mut Vec<LocationOut>,
) {
    let list = effects(def, "location_changed");
    active.retain(|a| {
        if a.slot != w.slot || a.enchantment != name {
            return true;
        }
        if let Some(e) = list.get(a.index).and_then(|e| e.get("effect")) {
            location_effect(e, (a.level, 0), w, false, false, out);
        }
        false
    });
}

/// Turns off the active location effects of a slot.
pub fn stop_location(w: Wearer<'_>, active: &mut Vec<ActiveEffect>, out: &mut Vec<LocationOut>) {
    let names: Vec<String> = active
        .iter()
        .filter(|a| a.slot == w.slot)
        .map(|a| a.enchantment.clone())
        .collect();
    for name in names {
        if let Some(def) = definition(&name) {
            stop_one(&def, &name, w, active, out);
        } else {
            active.retain(|a| a.slot != w.slot || a.enchantment != name);
        }
    }
}

/// How the weapon of an attacker scales and shifts the armor share of a hit.
pub fn weapon_armor(
    src: &crate::entity::DamageSource,
    victim: &dyn Fn() -> LootEntity,
    pos: Vec3,
    rng: &mut Rng,
) -> (f32, f32) {
    const SAME: (f32, f32) = (1.0, 0.0);
    if src.is("minecraft:is_projectile") {
        return SAME;
    }
    let Some(gear) = src.attacker.and_then(loot::killer_gear) else {
        return SAME;
    };
    let mut held = gear.entity.equipment.iter();
    let Some((_, weapon)) = held.find(|(s, i)| *s == "mainhand" && !i.is_empty()) else {
        return SAME;
    };
    if !has_component(weapon, "armor_effectiveness") {
        return SAME;
    }
    let them = victim();
    let attack = loot::kill_attack(src, Some(&gear));
    let ctx = EnchantContext {
        this: Some(&them),
        attack: Some(&attack),
        origin: Some(pos.to_array()),
        ..Default::default()
    };
    let none = modify_value("armor_effectiveness", weapon, ctx, 0.0, rng);
    let whole = modify_value("armor_effectiveness", weapon, ctx, 1.0, rng);
    (whole - none, none)
}

impl<P> crate::entity::Entity<P> {
    // Worn and held items of a mob when any of them is enchanted.
    fn enchanted_gear(&self) -> bool {
        self.mob().is_some()
            && (0..6).any(|i| !item_info::enchantments(&self.equipment(i)).is_empty())
    }

    fn damage_ctx_of(&self, src: &crate::entity::DamageSource) -> (LootEntity, LootAttack) {
        let gear = src.attacker.and_then(loot::killer_gear);
        (self.loot_entity(), loot::kill_attack(src, gear.as_ref()))
    }

    /// Chance of a worn item to drop at a death by this blow.
    pub(crate) fn gear_drop_chance(
        &mut self,
        src: &crate::entity::DamageSource,
        chance: f32,
    ) -> f32 {
        let (who, attack) = self.damage_ctx_of(src);
        let ctx = EnchantContext {
            this: Some(&who),
            attack: Some(&attack),
            origin: Some(self.pos.to_array()),
            ..Default::default()
        };
        equipment_drop_chance(ctx, chance, &mut self.rng)
    }

    /// Experience of this mob after the enchantments of its killer.
    pub(crate) fn worth_to(&mut self, killer: &LootEntity, worth: i32) -> i32 {
        if !killer.living {
            return worth;
        }
        let who = self.loot_entity();
        let ctx = EnchantContext {
            this: Some(&who),
            origin: Some(self.pos.to_array()),
            ..Default::default()
        };
        let gear = &killer.equipment;
        modify_worn_value("mob_experience", gear, ctx, worth as f32, &mut self.rng) as i32
    }

    /// Protection points of a mob's enchanted gear against a hit.
    pub fn enchant_protection(&mut self, src: &crate::entity::DamageSource) -> f32 {
        if !self.enchanted_gear() {
            return 0.0;
        }
        let (who, attack) = self.damage_ctx_of(src);
        let ctx = EnchantContext {
            this: Some(&who),
            attack: Some(&attack),
            origin: Some(self.pos.to_array()),
            ..Default::default()
        };
        modify_worn_value("damage_protection", &who.equipment, ctx, 0.0, &mut self.rng)
    }

    /// True when a mob's enchanted gear makes it immune to a hit.
    pub fn enchant_immune(&mut self, src: &crate::entity::DamageSource) -> bool {
        if !self.enchanted_gear() {
            return false;
        }
        let (who, attack) = self.damage_ctx_of(src);
        let ctx = EnchantContext {
            this: Some(&who),
            attack: Some(&attack),
            origin: Some(self.pos.to_array()),
            ..Default::default()
        };
        immune(&who.equipment, ctx, &mut self.rng)
    }

    /// How the weapon of an attacker changes the armor share of a hit on this entity.
    pub fn weapon_armor(&mut self, src: &crate::entity::DamageSource) -> (f32, f32) {
        if src.attacker.is_none() {
            return (1.0, 0.0);
        }
        let pos = self.pos;
        let mut rng = Rng::new(self.rng.next_long() as u64);
        weapon_armor(src, &|| self.loot_entity(), pos, &mut rng)
    }
}

/// A stack of an item with enchantments by name.
pub fn enchanted_stack(item: &str, enchants: &[(&str, i32)]) -> ItemStack {
    use magnetite_nbt::{Compound, Tag};
    let full = |n: &str| {
        if n.contains(':') {
            n.to_owned()
        } else {
            format!("minecraft:{n}")
        }
    };
    let mut tag = Compound::new();
    tag.insert("id".into(), Tag::String(full(item)));
    tag.insert("count".into(), Tag::Int(1));
    if !enchants.is_empty() {
        let levels = enchants
            .iter()
            .map(|(e, l)| (full(e), Tag::Int(*l)))
            .collect();
        let mut comps = Compound::new();
        comps.insert("minecraft:enchantments".into(), Tag::Compound(levels));
        tag.insert("components".into(), Tag::Compound(comps));
    }
    crate::item_nbt::item_from_nbt(&tag).unwrap_or_else(ItemStack::empty)
}

/// A float of a value effect field that is a level based value.
pub fn level_field(effect: &Value, key: &str, level: i32) -> f32 {
    loot::level_value(effect.get(key).unwrap_or(&Value::Null), level)
}

#[cfg(test)]
#[path = "enchant_fx_tests.rs"]
mod tests;
