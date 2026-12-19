use crate::dispatch::{CommandError, Ctx};
use crate::lang::{render, text, tr};
use crate::util::{err, failed, num};
use magnetite_nbt::{Compound, Tag};
use magnetite_text::{Component, NamedColor};

type R = Result<i32, CommandError>;

fn read_json(path: &str) -> Option<serde_json::Value> {
    magnetite_data::files::data_json(path)
}

// Whether an item id is in a supported_items style value.
fn matches_items(v: &serde_json::Value, item: &str) -> bool {
    match v {
        serde_json::Value::String(s) => match s.strip_prefix('#') {
            Some(t) => crate::cond::in_tag("item", t, item),
            None => crate::state::normalize(s) == item,
        },
        serde_json::Value::Array(a) => a.iter().any(|x| matches_items(x, item)),
        _ => false,
    }
}

fn matches_enchants(v: &serde_json::Value, ench: &str) -> bool {
    match v {
        serde_json::Value::String(s) => match s.strip_prefix('#') {
            Some(t) => crate::cond::in_tag("enchantment", t, ench),
            None => crate::state::normalize(s) == ench,
        },
        serde_json::Value::Array(a) => a.iter().any(|x| matches_enchants(x, ench)),
        _ => false,
    }
}

fn enchant_name(id: &str, level: i32, max: i32) -> Component {
    let mut c = tr(&format!("enchantment.{}", id.replacen(':', ".", 1)), vec![]);
    let curse = crate::cond::in_tag("enchantment", "curse", id);
    c = c.color(if curse {
        NamedColor::Red
    } else {
        NamedColor::Gray
    });
    if level != 1 || max != 1 {
        c = c
            .append(text(" "))
            .append(tr(&format!("enchantment.level.{level}"), vec![]));
    }
    c
}

pub fn enchant(c: &mut Ctx) -> R {
    let targets = c.targets("targets", false, false)?;
    let id = crate::state::normalize(c.arg("enchantment").unwrap_or(""));
    let level: i32 = c.arg("level").and_then(|v| v.parse().ok()).unwrap_or(1);
    let def = read_json(&format!(
        "enchantment/{}.json",
        id.strip_prefix("minecraft:").unwrap_or(&id)
    ))
    .ok_or_else(|| err("argument.enchantment.invalid"))?;
    let max = def["max_level"].as_i64().unwrap_or(1) as i32;
    if level > max {
        return Err(tr("commands.enchant.failed.level", vec![num(level), num(max)]).into());
    }
    let single = targets.len() == 1;
    let mut done = Vec::new();
    for t in &targets {
        let holder = crate::server::SlotHolder::Entity(t.id);
        let Some(mut item) = c.server.get_slot(&holder, "weapon.mainhand") else {
            if single {
                let name = text(render(&c.named(t)));
                return Err(failed("commands.enchant.failed.entity", name));
            }
            continue;
        };
        let item_id = item
            .get("id")
            .and_then(Tag::as_str)
            .unwrap_or("minecraft:air")
            .to_owned();
        if item_id == "minecraft:air" {
            if single {
                let name = text(render(&c.named(t)));
                return Err(failed("commands.enchant.failed.itemless", name));
            }
            continue;
        }
        let book = item_id == "minecraft:enchanted_book";
        let key = if book {
            "minecraft:stored_enchantments"
        } else {
            "minecraft:enchantments"
        };
        let mut comps = match item.shift_remove("components") {
            Some(Tag::Compound(x)) => x,
            _ => Compound::new(),
        };
        let mut list = match comps.shift_remove(key) {
            Some(Tag::Compound(x)) => x,
            _ => Compound::new(),
        };
        let supported = book
            || def
                .get("supported_items")
                .is_some_and(|s| matches_items(s, &item_id));
        let compatible = list.keys().all(|other| {
            *other == id
                || !(def
                    .get("exclusive_set")
                    .is_some_and(|e| matches_enchants(e, other))
                    || read_json(&format!(
                        "enchantment/{}.json",
                        other.strip_prefix("minecraft:").unwrap_or(other)
                    ))
                    .and_then(|o| o.get("exclusive_set").cloned())
                    .is_some_and(|e| matches_enchants(&e, &id)))
        });
        if !(supported && compatible) {
            if single {
                let name = tr(&format!("item.{}", item_id.replacen(':', ".", 1)), vec![]);
                return Err(failed("commands.enchant.failed.incompatible", name));
            }
            continue;
        }
        if level > 0 {
            list.insert(id.clone(), Tag::Int(level));
        } else {
            list.shift_remove(&id);
        }
        if !list.is_empty() || book {
            comps.insert(key.into(), Tag::Compound(list));
        }
        if !comps.is_empty() {
            item.insert("components".into(), Tag::Compound(comps));
        }
        if c.server.put_slot(&holder, "weapon.mainhand", Some(&item)) {
            done.push(t.clone());
        }
    }
    if done.is_empty() {
        return Err(err("commands.enchant.failed"));
    }
    let name = enchant_name(&id, level, max);
    let msg = if done.len() == 1 {
        tr(
            "commands.enchant.success.single",
            vec![name, c.named(&done[0])],
        )
    } else {
        tr(
            "commands.enchant.success.multiple",
            vec![name, num(done.len())],
        )
    };
    c.ok(msg, true);
    Ok(done.len() as i32)
}
