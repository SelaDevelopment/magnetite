// Enchantment data from the vanilla files and the enchanting table algorithm.

use crate::recipe::Ingredient;
use crate::stack;
use magnetite_data::network::FromTags;
use magnetite_entity::item_info;
use magnetite_protocol::types::{ComponentValue, EnchantmentLevel, ItemStack};
use serde_json::Value;

/// One enchantment definition.
#[derive(Debug, Clone)]
pub struct Ench {
    /// Registry name.
    pub name: String,
    /// Network registry id.
    pub id: i32,
    /// Selection weight.
    pub weight: i32,
    pub max_level: i32,
    /// Min cost base and per level.
    pub min_cost: (i32, i32),
    /// Max cost base and per level.
    pub max_cost: (i32, i32),
    pub anvil_cost: i32,
    /// Sorted item ids that can take it.
    pub supported: Vec<i32>,
    /// Sorted item ids a table offers it for when they are fewer.
    pub primary: Option<Vec<i32>>,
    /// Enchantment ids that conflict with it.
    pub exclusive: Vec<i32>,
}

impl Ench {
    /// Cost bounds for a level.
    pub fn min_cost(&self, level: i32) -> i32 {
        self.min_cost.0 + self.min_cost.1 * (level - 1)
    }

    /// Upper cost bound for a level.
    pub fn max_cost(&self, level: i32) -> i32 {
        self.max_cost.0 + self.max_cost.1 * (level - 1)
    }

    /// True when the item can carry it.
    pub fn supports(&self, item: i32) -> bool {
        self.supported.binary_search(&item).is_ok()
    }

    /// True when a table offers it for the item.
    pub fn offered_for(&self, item: i32) -> bool {
        let primary = self.primary.as_ref();
        self.supports(item) && primary.is_none_or(|p| p.binary_search(&item).is_ok())
    }
}

fn cost(v: Option<&Value>) -> (i32, i32) {
    let g = |k: &str| {
        v.and_then(|c| c.get(k))
            .and_then(Value::as_f64)
            .unwrap_or(0.0) as i32
    };
    (g("base"), g("per_level_above_first"))
}

fn enchant_tag(name: &str) -> Vec<i32> {
    magnetite_data::network::tags()
        .get("minecraft:enchantment")
        .and_then(|t| t.get(name))
        .cloned()
        .unwrap_or_default()
}

fn id_of(name: &str) -> Option<i32> {
    magnetite_data::network::registry("minecraft:enchantment")?
        .id_of(name)
        .map(|i| i as i32)
}

/// All enchantments in registry order.
pub fn all() -> &'static [Ench] {
    static E: FromTags<Vec<Ench>> = FromTags::new();
    E.get(|| {
        let Some(reg) = magnetite_data::network::registry("minecraft:enchantment") else {
            return Vec::new();
        };
        reg.entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let path = format!("enchantment/{}.json", e.id.trim_start_matches("minecraft:"));
                let j = magnetite_data::files::data_json(&path).unwrap_or(Value::Null);
                let exclusive = match j.get("exclusive_set") {
                    Some(Value::String(s)) if s.starts_with('#') => {
                        enchant_tag(s.trim_start_matches('#'))
                    }
                    Some(Value::String(s)) => id_of(s).into_iter().collect(),
                    Some(Value::Array(a)) => a
                        .iter()
                        .filter_map(Value::as_str)
                        .filter_map(id_of)
                        .collect(),
                    _ => Vec::new(),
                };
                Ench {
                    name: e.id.clone(),
                    id: i as i32,
                    weight: j.get("weight").and_then(Value::as_i64).unwrap_or(1) as i32,
                    max_level: j.get("max_level").and_then(Value::as_i64).unwrap_or(1) as i32,
                    min_cost: cost(j.get("min_cost")),
                    max_cost: cost(j.get("max_cost")),
                    anvil_cost: j.get("anvil_cost").and_then(Value::as_i64).unwrap_or(1) as i32,
                    supported: j
                        .get("supported_items")
                        .map(|v| Ingredient::parse(v).ids)
                        .unwrap_or_default(),
                    primary: j.get("primary_items").map(|v| Ingredient::parse(v).ids),
                    exclusive,
                }
            })
            .collect()
    })
}

/// Enchantment by id.
pub fn get(id: i32) -> Option<&'static Ench> {
    all().get(usize::try_from(id).ok()?)
}

/// True when two enchantments can be on one item.
pub fn compatible(a: i32, b: i32) -> bool {
    a == b
        || (!get(a).is_some_and(|e| e.exclusive.contains(&b))
            && !get(b).is_some_and(|e| e.exclusive.contains(&a)))
}

/// Enchantability of an item.
pub fn enchantability(s: &ItemStack) -> i32 {
    match item_info::component(s, "enchantable") {
        Some(ComponentValue::VarInt(value)) => *value,
        _ => 0,
    }
}

/// The java.util.Random generator used by the enchanting table.
#[derive(Debug, Clone)]
pub struct JRandom(i64);

impl JRandom {
    /// Seeded generator.
    pub fn new(seed: i64) -> Self {
        JRandom((seed ^ 0x5DEECE66D) & ((1 << 48) - 1))
    }

    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(0x5DEECE66D).wrapping_add(0xB)) & ((1 << 48) - 1);
        (self.0 >> (48 - bits)) as i32
    }

    /// Random int below the bound.
    pub fn next_int(&mut self, bound: i32) -> i32 {
        if bound <= 0 {
            return 0;
        }
        let mut r = self.next(31);
        let m = bound - 1;
        if bound & m == 0 {
            return ((bound as i64 * r as i64) >> 31) as i32;
        }
        let mut u = r;
        loop {
            r = u % bound;
            if u.wrapping_sub(r).wrapping_add(m) >= 0 {
                break;
            }
            u = self.next(31);
        }
        r
    }

    /// Random float from zero to one.
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }
}

/// Cost of one table row for the item.
pub fn row_cost(rng: &mut JRandom, row: i32, power: i32, s: &ItemStack) -> i32 {
    if enchantability(s) <= 0 {
        return 0;
    }
    let power = power.min(15);
    let selected = rng.next_int(8) + 1 + (power >> 1) + rng.next_int(power + 1);
    match row {
        0 => (selected / 3).max(1),
        1 => selected * 2 / 3 + 1,
        _ => selected.max(power * 2),
    }
}

fn available(cost: i32, s: &ItemStack, set: Option<&[i32]>) -> Vec<(i32, i32, i32)> {
    let table = enchant_tag("minecraft:in_enchanting_table");
    let set = set.unwrap_or(&table);
    let book = stack::is(s, "minecraft:book");
    let mut out = Vec::new();
    for e in all() {
        if !set.contains(&e.id) || !(e.offered_for(s.item) || book) {
            continue;
        }
        for level in (1..=e.max_level).rev() {
            if cost >= e.min_cost(level) && cost <= e.max_cost(level) {
                out.push((e.id, level, e.weight));
                break;
            }
        }
    }
    out
}

fn pick(rng: &mut JRandom, list: &[(i32, i32, i32)]) -> Option<usize> {
    let total: i32 = list.iter().map(|e| e.2).sum();
    if total <= 0 {
        return None;
    }
    let mut r = rng.next_int(total);
    for (i, e) in list.iter().enumerate() {
        r -= e.2;
        if r < 0 {
            return Some(i);
        }
    }
    None
}

/// Enchantments the table offers for a row.
pub fn select(rng: &mut JRandom, s: &ItemStack, cost: i32) -> Vec<EnchantmentLevel> {
    select_from(rng, s, cost, None)
}

/// Selects from a set of enchantment ids.
pub fn select_from(
    rng: &mut JRandom,
    s: &ItemStack,
    cost: i32,
    set: Option<&[i32]>,
) -> Vec<EnchantmentLevel> {
    let value = enchantability(s);
    let mut results: Vec<(i32, i32, i32)> = Vec::new();
    if value <= 0 {
        return Vec::new();
    }
    let mut cost = cost + 1 + rng.next_int(value / 4 + 1) + rng.next_int(value / 4 + 1);
    let span = (rng.next_float() + rng.next_float() - 1.0) * 0.15;
    cost = ((cost as f32 + cost as f32 * span).round() as i32).max(1);
    let mut avail = available(cost, s, set);
    if !avail.is_empty() {
        if let Some(i) = pick(rng, &avail) {
            results.push(avail[i]);
        }
        while rng.next_int(50) <= cost {
            if let Some(last) = results.last().copied() {
                avail.retain(|e| compatible(e.0, last.0) && e.0 != last.0);
            }
            if avail.is_empty() {
                break;
            }
            if let Some(i) = pick(rng, &avail) {
                results.push(avail[i]);
            }
            cost /= 2;
        }
    }
    results
        .into_iter()
        .map(|(e, l, _)| EnchantmentLevel {
            enchantment: e,
            level: l,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches_known_values() {
        let mut r = JRandom::new(42);
        assert_eq!(r.next(32), -1170105035);
        assert_eq!(r.next(32), 234785527);
    }

    #[test]
    fn data_loads() {
        let sharp = all()
            .iter()
            .find(|e| e.name == "minecraft:sharpness")
            .unwrap();
        assert_eq!(sharp.max_level, 5);
        assert!(sharp.supports(stack::item_id("minecraft:diamond_sword")));
        let smite = all().iter().find(|e| e.name == "minecraft:smite").unwrap();
        assert!(!compatible(sharp.id, smite.id));
    }

    #[test]
    fn tables_only_offer_what_fits_an_item_well() {
        let has = |item: &str, name: &str| {
            let item = stack::make(item, 1);
            let list = (1..60).flat_map(|cost| available(cost, &item, None));
            let id = all().iter().find(|e| e.name == name).unwrap().id;
            list.into_iter().any(|e| e.0 == id)
        };
        assert!(has("minecraft:diamond_chestplate", "minecraft:thorns"));
        assert!(!has("minecraft:diamond_boots", "minecraft:thorns"));
        assert!(has("minecraft:book", "minecraft:thorns"));
        assert!(has("minecraft:diamond_sword", "minecraft:sharpness"));
        assert!(!has("minecraft:diamond_axe", "minecraft:sharpness"));
    }

    #[test]
    fn table_offers_for_sword() {
        let s = stack::make("minecraft:diamond_sword", 1);
        let mut r = JRandom::new(7);
        let list = select(&mut r, &s, 30);
        assert!(!list.is_empty());
    }
}
