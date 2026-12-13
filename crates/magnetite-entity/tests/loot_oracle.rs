// Chest and mob loot against the items vanilla rolled with the same randoms, from the LootDump oracle tool.

use magnetite_entity::loot::{
    LootEnv, LootExtra, fill_loot, roll_loot_with, roll_table_raw, split_stacks,
};
use magnetite_entity::{LootContext, Rng, item_to_nbt, roll_loot_seeded};
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ItemStack;

fn enchants(t: Option<&Tag>) -> Option<String> {
    let c = t?.as_compound()?;
    let c = match c.get("levels") {
        Some(Tag::Compound(l)) => l,
        _ => c,
    };
    let mut out: Vec<String> = c
        .iter()
        .map(|(k, v)| format!("{k}={}", v.as_i64().unwrap_or(0)))
        .collect();
    out.sort();
    (!out.is_empty()).then(|| out.join("+"))
}

// The same text the oracle prints, the id, the count and the changed components.
fn show(s: &ItemStack) -> String {
    let nbt = item_to_nbt(s);
    let id = nbt
        .get("id")
        .and_then(Tag::as_str)
        .unwrap_or("?")
        .to_owned();
    let empty = Compound::new();
    let c = match nbt.get("components") {
        Some(Tag::Compound(c)) => c,
        _ => &empty,
    };
    let mut parts = Vec::new();
    if let Some(e) = enchants(c.get("minecraft:enchantments")) {
        parts.push(format!("ench={e}"));
    }
    if let Some(e) = enchants(c.get("minecraft:stored_enchantments")) {
        parts.push(format!("stored={e}"));
    }
    if let Some(d) = c
        .get("minecraft:damage")
        .and_then(Tag::as_i64)
        .filter(|&d| d != 0)
    {
        parts.push(format!("damage={d}"));
    }
    if let Some(p) = c.get("minecraft:potion_contents") {
        let p = match p {
            Tag::Compound(p) => p.get("potion").and_then(Tag::as_str),
            other => other.as_str(),
        };
        if let Some(p) = p {
            parts.push(format!("potion={p}"));
        }
    }
    if let Some(Tag::List(l)) = c.get("minecraft:suspicious_stew_effects") {
        let fx: Vec<String> = l
            .iter()
            .filter_map(Tag::as_compound)
            .map(|e| {
                format!(
                    "{}={}",
                    e.get("id").and_then(Tag::as_str).unwrap_or("?"),
                    e.get("duration").and_then(Tag::as_i64).unwrap_or(160)
                )
            })
            .collect();
        parts.push(format!("stew={}", fx.join("+")));
    }
    if let Some(i) = c.get("minecraft:instrument").and_then(Tag::as_str) {
        parts.push(format!("instrument={i}"));
    }
    if let Some(a) = c
        .get("minecraft:ominous_bottle_amplifier")
        .and_then(Tag::as_i64)
    {
        parts.push(format!("ominous={a}"));
    }
    if let Some(d) = c.get("minecraft:dyed_color") {
        let rgb = match d {
            Tag::Compound(d) => d.get("rgb").and_then(Tag::as_i64),
            other => other.as_i64(),
        };
        parts.push(format!("dye={}", rgb.unwrap_or(-1)));
    }
    if let Some(Tag::List(l)) = c.get("minecraft:attribute_modifiers") {
        let mods: Vec<String> = l
            .iter()
            .filter_map(Tag::as_compound)
            .map(|m| {
                let f = |k: &str| m.get(k).and_then(Tag::as_str).unwrap_or("any").to_owned();
                let amount = match m.get("amount") {
                    Some(Tag::Double(d)) => d.to_bits(),
                    _ => 0,
                };
                format!(
                    "{}/{}/{amount:x}/{}/{}",
                    f("type"),
                    f("id"),
                    f("operation"),
                    f("slot")
                )
            })
            .collect();
        parts.push(format!("attr={}", mods.join("+")));
    }
    let mut out = format!("{id}*{}", s.count);
    if !parts.is_empty() {
        out += &format!("{{{}}}", parts.join(","));
    }
    out
}

// A roll with nothing but a random, like an empty loot context.
struct Plain<'a>(&'a mut Rng);

impl LootEnv for Plain<'_> {
    fn next_int(&mut self, bound: i32) -> i32 {
        self.0.next_int(bound)
    }

    fn next_float(&mut self) -> f32 {
        self.0.next_float()
    }

    fn context_condition(&mut self, _kind: &str, _c: &serde_json::Value) -> Option<bool> {
        None
    }
}

fn expected(list: &str) -> Vec<String> {
    list.split('|')
        .filter(|s| !s.is_empty() && *s != "-" && !s.ends_with("*0"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn chest_and_mob_loot_match_vanilla() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../generated/oracle/worldgen/loot.txt"
    );
    let Ok(text) = std::fs::read_to_string(path) else {
        magnetite_data::skip_test("loot.txt is missing, run cargo xtask fixtures");
        return;
    };
    let ctx = LootContext::default();
    let (mut checked, mut tables, mut failed) = (0, 0, Vec::new());
    for line in text.lines() {
        let t: Vec<&str> = line.splitn(6, ' ').collect();
        let got: Vec<String> = match t[0] {
            "items" => {
                let seed: i64 = t[2].parse().unwrap();
                roll_loot_seeded(t[1], &ctx, &mut Rng::new(seed as u64))
                    .iter()
                    .map(show)
                    .collect()
            }
            "fill" => {
                let seed: i64 = t[2].parse().unwrap();
                let free: Vec<usize> = (0..27).collect();
                let extra = LootExtra::default();
                let mut placed = fill_loot(t[1], &ctx, &extra, seed, &free, &mut || Rng::new(0));
                placed.sort_by_key(|p| p.0);
                placed
                    .iter()
                    .map(|(slot, s)| format!("{slot}:{}", show(s)))
                    .collect()
            }
            "mob" => {
                let looting: i32 = t[2].parse().unwrap();
                let seed: i64 = t[4].parse().unwrap();
                let ctx = LootContext {
                    killed_by_player: t[3] == "1",
                    ..ctx
                };
                let gear = move |e: &str| if e == "looting" { looting } else { 0 };
                let extra = LootExtra {
                    luck: 0.0,
                    attacker_enchant: &gear,
                };
                roll_loot_with(t[1], &ctx, &extra, &mut Rng::xoroshiro(seed))
                    .iter()
                    .map(show)
                    .collect()
            }
            "table" => {
                let t: Vec<&str> = line.splitn(5, ' ').collect();
                let seed: i64 = t[2].parse().unwrap();
                let mut rng = if t[1] == "xoro" {
                    Rng::xoroshiro(seed)
                } else {
                    Rng::new(seed as u64)
                };
                let table: serde_json::Value = serde_json::from_str(t[3]).unwrap();
                let mut raw = Vec::new();
                roll_table_raw(&mut Plain(&mut rng), &table, &mut raw);
                let got: Vec<String> = split_stacks(raw).iter().map(show).collect();
                tables += 1;
                checked += 1;
                if got != expected(t.get(4).copied().unwrap_or("")) {
                    failed.push(format!(
                        "{line}
  got {}",
                        got.join("|")
                    ));
                }
                continue;
            }
            _ => continue,
        };
        let want = match t[0] {
            "mob" => expected(t.get(5).copied().unwrap_or("")),
            _ => expected(t.get(3).copied().unwrap_or("")),
        };
        checked += 1;
        if got != want {
            failed.push(format!("{line}\n  got {}", got.join("|")));
        }
    }
    assert!(checked > 100, "checked {checked} lines");
    assert!(
        tables >= 12,
        "only {tables} inline table lines, rerun the LootDump oracle tool"
    );
    assert!(
        failed.is_empty(),
        "{} of {checked} differ\n{}",
        failed.len(),
        failed
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
