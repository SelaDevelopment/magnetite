// Trade offers rolled from the trade sets and trades of the data.

use crate::entity::Entity;
use crate::loot::{self, LootContext, LootEntity, LootEnv};
use crate::math::{Rng, Vec3};
use magnetite_data::files::data_json;
use magnetite_data::registries::{DATA_COMPONENT_TYPE, ITEM};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemCost, ItemStack, MerchantOffer};
use serde_json::Value;

/// Trade sets of a wandering trader in the order they are rolled.
const TRADER_SETS: [&str; 3] = ["buying", "uncommon", "common"];
/// Uses of a trade that names none.
const DEFAULT_USES: i32 = 4;
/// Experience of a trade that names none.
const DEFAULT_XP: i32 = 1;

// The merchant of a roll with the random behind it.
struct TradeEnv<'a> {
    rng: &'a mut Rng,
    merchant: &'a LootEntity,
    at: Vec3,
}

impl LootEnv for TradeEnv<'_> {
    fn next_int(&mut self, bound: i32) -> i32 {
        self.rng.next_int(bound)
    }

    fn next_float(&mut self) -> f32 {
        self.rng.next_float()
    }

    fn context_condition(&mut self, kind: &str, c: &Value) -> Option<bool> {
        let ctx = LootContext {
            killed_by_player: false,
            this: Some(self.merchant),
            origin: None,
            world: None,
            slots: None,
        };
        loot::mob_env(&ctx, &Default::default(), None, self.rng).context_condition(kind, c)
    }

    fn context_function(&mut self, kind: &str, f: &Value, s: &mut ItemStack) -> bool {
        if kind == "exploration_map" {
            crate::explore::draw(f, s, Some(self.at.to_array()));
            return true;
        }
        false
    }

    fn additional_cost(&self) -> bool {
        true
    }
}

fn strip(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

// The data of a trade set by its path.
fn trade_set(path: &str) -> Option<Value> {
    data_json(&format!("trade_set/{path}.json"))
}

// Adds the trades a name or tag stands for.
fn trades_into(name: &str, out: &mut Vec<String>, depth: u32) {
    let Some(tag) = name.strip_prefix('#') else {
        out.push(strip(name).to_owned());
        return;
    };
    if depth > 8 {
        return;
    }
    let Some(j) = data_json(&format!("tags/villager_trade/{}.json", strip(tag))) else {
        return;
    };
    for v in j["values"].as_array().into_iter().flatten() {
        if let Some(n) = v.as_str().or_else(|| v["id"].as_str()) {
            trades_into(n, out, depth + 1);
        }
    }
}

// Trade ids a trade set names.
fn trade_ids(set: &Value) -> Vec<String> {
    let mut out = Vec::new();
    match &set["trades"] {
        Value::String(s) => trades_into(s, &mut out, 0),
        Value::Array(a) => {
            for n in a.iter().filter_map(Value::as_str) {
                trades_into(n, &mut out, 0);
            }
        }
        _ => {}
    }
    out
}

// The stack of an item template.
fn template(v: &Value) -> Option<ItemStack> {
    let mut saved = Compound::new();
    saved.insert("id".into(), Tag::String(v["id"].as_str()?.to_owned()));
    let count = v["count"].as_i64().unwrap_or(1) as i32;
    saved.insert("count".into(), Tag::Int(count));
    if let Some(c) = v.get("components") {
        saved.insert("components".into(), crate::item_fn::json_to_nbt(c));
    }
    crate::item_nbt::item_from_nbt(&saved)
}

// A cost with the price an enchantment adds.
fn cost(env: &mut TradeEnv<'_>, v: &Value, additional: i32) -> Option<ItemCost> {
    let item = ITEM.id(v["id"].as_str()?)? as i32;
    let count = v.get("count").map_or(1, |c| loot::int_value(env, c));
    let max = magnetite_data::items::max_stack_size(item);
    let components = match v.get("components") {
        Some(_) => {
            let mut one = v.clone();
            one["count"] = Value::from(1);
            template(&one)?.components.added
        }
        None => Vec::new(),
    };
    let count = count.saturating_add(additional).clamp(0, max);
    (count >= 1).then_some(ItemCost {
        item,
        count,
        components,
    })
}

// Takes the price an enchantment adds out of a stack.
fn take_extra_cost(s: &mut ItemStack) -> i32 {
    let Some(kind) = DATA_COMPONENT_TYPE.id("minecraft:additional_trade_cost") else {
        return 0;
    };
    let mut cost = 0;
    s.components.added.retain(|c| {
        if c.kind != kind as i32 {
            return true;
        }
        if let ComponentValue::VarInt(n) = c.value {
            cost = n;
        }
        false
    });
    cost
}

// Whether a stack stores one of the enchantments that double the price.
fn doubles_price(t: &Value, s: &ItemStack) -> bool {
    let Some(set) = t.get("double_trade_price_enchantments") else {
        return false;
    };
    let mut names = Vec::new();
    crate::item_fn::members_into("enchantment", set, &mut names);
    let saved = crate::item_nbt::item_to_nbt(s);
    loot::enchant_list(&saved, "stored_enchantments")
        .iter()
        .any(|(id, _)| names.contains(id))
}

// The offer of one trade for a merchant.
fn roll_offer(env: &mut TradeEnv<'_>, t: &Value) -> Option<MerchantOffer> {
    if t.get("merchant_predicate")
        .is_some_and(|p| !loot::test(env, p, 0))
    {
        return None;
    }
    let mut result = template(&t["gives"])?;
    let one;
    let modifiers: &[Value] = match t.get("given_item_modifier") {
        Some(Value::Array(a)) => a,
        Some(v) => {
            one = [v.clone()];
            &one
        }
        None => &[],
    };
    for f in modifiers {
        loot::apply_function(env, f, &mut result);
    }
    if result.is_empty() {
        return None;
    }
    let mut additional = take_extra_cost(&mut result);
    if doubles_price(t, &result) {
        additional = additional.saturating_mul(2);
    }
    let cost_a = cost(env, &t["wants"], additional)?;
    let cost_b = match t.get("additional_wants") {
        Some(v) => Some(cost(env, v, 0)?),
        None => None,
    };
    let mut int = |key: &str, default: i32| match t.get(key) {
        Some(v) => loot::int_value(env, v),
        None => default,
    };
    let max_uses = int("max_uses", DEFAULT_USES).max(1);
    let xp = int("xp", DEFAULT_XP).max(0);
    let price_multiplier = t
        .get("reputation_discount")
        .map_or(0.0, |v| loot::float_value(env, v).max(0.0));
    Some(MerchantOffer {
        cost_a,
        result,
        cost_b,
        out_of_stock: false,
        uses: 0,
        max_uses,
        xp,
        special_price_diff: 0,
        price_multiplier,
        demand: 0,
        no_orb: false,
    })
}

// Rolls offers of a trade set until enough were found.
fn roll_set(
    set: &Value,
    amount: Option<usize>,
    (merchant, at): (&LootEntity, Vec3),
    rng: &mut Rng,
) -> Vec<MerchantOffer> {
    let mut out = Vec::new();
    let mut roll = |rng: &mut Rng| {
        let mut env = TradeEnv { rng, merchant, at };
        let want = match amount {
            Some(n) => n,
            None => loot::int_value(&mut env, &set["amount"]).max(0) as usize,
        };
        let again = set["allow_duplicates"].as_bool().unwrap_or(false);
        let mut left = trade_ids(set);
        while out.len() < want && !left.is_empty() {
            let i = env.rng.next_int(left.len() as i32) as usize;
            let offer = data_json(&format!("villager_trade/{}.json", left[i]))
                .and_then(|t| roll_offer(&mut env, &t));
            // A trade stays in the pool only where duplicates may come.
            if offer.is_none() || !again {
                left.remove(i);
            }
            out.extend(offer);
        }
    };
    if !loot::roll_with_sequence(set, &mut roll) {
        roll(rng);
    }
    out
}

/// Offers a merchant of a profession gains at a level where it stands.
pub fn level_offers(
    profession: &str,
    level: i32,
    merchant: (&LootEntity, Vec3),
    rng: &mut Rng,
) -> Vec<MerchantOffer> {
    if profession == "wandering_trader" {
        return TRADER_SETS
            .iter()
            .filter_map(|name| trade_set(&format!("wandering_trader/{name}")))
            .flat_map(|set| roll_set(&set, None, merchant, rng))
            .collect();
    }
    trade_set(&format!("{profession}/level_{level}"))
        .map(|set| roll_set(&set, None, merchant, rng))
        .unwrap_or_default()
}

impl<P> Entity<P> {
    /// Rolls a number of offers of one level. None when the level has no trades.
    pub fn roll_trades(
        &self,
        profession: &str,
        level: i32,
        amount: usize,
        rng: &mut Rng,
    ) -> Option<Vec<MerchantOffer>> {
        let set = trade_set(&format!("{profession}/level_{level}"))?;
        let merchant = (&self.loot_entity(), self.pos);
        Some(roll_set(&set, Some(amount), merchant, rng))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn villager(kind: &str) -> LootEntity {
        LootEntity {
            kind: "minecraft:villager".into(),
            living: true,
            components: vec![(
                "minecraft:villager/variant".into(),
                format!("minecraft:{kind}"),
            )],
            ..LootEntity::default()
        }
    }

    fn trade(path: &str) -> Value {
        data_json(&format!("villager_trade/{path}.json")).unwrap()
    }

    fn roll(path: &str, who: &LootEntity, seed: u64) -> Option<MerchantOffer> {
        let mut rng = Rng::new(seed);
        let mut env = TradeEnv {
            rng: &mut rng,
            merchant: who,
            at: Vec3::ZERO,
        };
        roll_offer(&mut env, &trade(path))
    }

    fn name(item: i32) -> &'static str {
        ITEM.name(item as u32).unwrap()
    }

    #[test]
    fn books_cost_what_their_enchantment_adds() {
        let who = villager("plains");
        for seed in 0..60 {
            let o = roll("librarian/1/emerald_and_book_enchanted_book", &who, seed).unwrap();
            assert_eq!(name(o.result.item), "minecraft:enchanted_book");
            let saved = crate::item_nbt::item_to_nbt(&o.result);
            let list = loot::enchant_list(&saved, "stored_enchantments");
            assert_eq!(list.len(), 1, "{saved:?}");
            assert!((5..=64).contains(&o.cost_a.count), "{o:?}");
            assert_eq!(name(o.cost_a.item), "minecraft:emerald");
            assert_eq!(name(o.cost_b.unwrap().item), "minecraft:book");
            assert_eq!(take_extra_cost(&mut o.result.clone()), 0);
            assert_eq!((o.max_uses, o.xp), (12, 1));
        }
    }

    #[test]
    fn traded_gear_is_enchanted_and_dyed() {
        let who = villager("plains");
        let boots = trade("armorer/4/emerald_enchanted_diamond_boots");
        let base = boots["wants"]["count"].as_i64().unwrap() as i32;
        for seed in 0..40 {
            let o = roll("armorer/4/emerald_enchanted_diamond_boots", &who, seed).unwrap();
            let saved = crate::item_nbt::item_to_nbt(&o.result);
            assert!(!loot::enchant_list(&saved, "enchantments").is_empty());
            assert!(o.cost_a.count > base, "{o:?}");
            let o = roll(
                "leatherworker/1/emerald_dyed_leather_chestplate",
                &who,
                seed,
            )
            .unwrap();
            let saved = crate::item_nbt::item_to_nbt(&o.result);
            assert!(crate::item_sub::component(&saved, "minecraft:dyed_color").is_some());
        }
    }

    #[test]
    fn maps_depend_on_the_type_of_the_villager() {
        let path = "cartographer/2/emerald_and_compass_explorer_jungle_map";
        assert!(roll(path, &villager("plains"), 1).is_none());
        crate::explore::tests::draw_above_zero();
        let o = roll(path, &villager("desert"), 1).unwrap();
        assert_eq!(name(o.cost_b.unwrap().item), "minecraft:compass");
    }

    #[test]
    fn a_map_without_a_structure_is_no_trade() {
        crate::explore::tests::draw_above_zero();
        let maps = |y: f64| {
            let at = Vec3::new(0.0, y, 0.0);
            let who = villager("desert");
            let all = (0..40).flat_map(|seed| {
                let mut rng = Rng::new(seed);
                level_offers("cartographer", 2, (&who, at), &mut rng)
            });
            let map = |o: &MerchantOffer| name(o.result.item).ends_with("_map");
            all.filter(map).count()
        };
        assert!(maps(0.0) > 0);
        assert_eq!(maps(-1.0), 0);
    }

    #[test]
    fn a_trader_rolls_its_three_sets() {
        let who = LootEntity {
            kind: "minecraft:wandering_trader".into(),
            ..LootEntity::default()
        };
        for seed in 0..20 {
            let offers = level_offers(
                "wandering_trader",
                1,
                (&who, Vec3::ZERO),
                &mut Rng::new(seed),
            );
            assert_eq!(offers.len(), 9, "{offers:?}");
            // The first two buy things from the player.
            for o in &offers[..2] {
                assert_eq!(name(o.result.item), "minecraft:emerald");
            }
            for o in &offers[2..] {
                assert_eq!(name(o.cost_a.item), "minecraft:emerald");
            }
        }
    }

    #[test]
    fn a_water_bottle_trade_names_its_potion() {
        let who = villager("plains");
        let o = roll("wandering_trader/water_bottle_emerald", &who, 1).unwrap();
        assert_eq!(name(o.cost_a.item), "minecraft:potion");
        assert_eq!(o.cost_a.components.len(), 1);
    }

    #[test]
    fn every_trade_gives_an_offer_to_someone() {
        crate::explore::tests::draw_above_zero();
        let types = [
            "plains", "desert", "jungle", "savanna", "snow", "swamp", "taiga",
        ];
        for path in magnetite_data::files::list("villager_trade/") {
            let id = &path["villager_trade/".len()..path.len() - ".json".len()];
            let found = types
                .iter()
                .any(|t| (0..8).any(|seed| roll(id, &villager(t), seed).is_some()));
            assert!(found, "{id}");
        }
    }
}
