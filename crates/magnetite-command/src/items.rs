use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::num;
use magnetite_data::registries::ITEM;
use magnetite_text::Component;

/// Item id of an argument such as stone or minecraft:stone[damage=3], components are ignored.
fn item_name(raw: &str) -> Result<String, CommandError> {
    let id = raw.split(['[', '{']).next().unwrap_or("");
    let id = if id.contains(':') {
        id.to_owned()
    } else {
        format!("minecraft:{id}")
    };
    if ITEM.id(&id).is_none() {
        return Err(tr("argument.item.id.invalid", vec![text(&id)]).into());
    }
    Ok(id)
}

/// Name of an item type.
pub fn type_name(id: &str) -> Component {
    let key = magnetite_data::item_components::get(id, "minecraft:item_name")
        .and_then(|v| v.get("translate"))
        .and_then(|v| v.as_str())
        .map_or_else(
            || format!("item.{}", id.replacen(':', ".", 1)),
            str::to_owned,
        );
    tr(&key, vec![])
}

/// Display name of an item as chat text.
fn display(id: &str) -> Component {
    tr("chat.square_brackets", vec![type_name(id)])
}

fn targets(c: &Ctx, name: &str) -> Result<Vec<crate::Target>, CommandError> {
    c.targets(name, true, false)
}

/// The give command.
pub fn give(c: &mut Ctx) -> Result<i32, CommandError> {
    let id = item_name(c.arg("item").unwrap_or(""))?;
    let count: i32 = c.arg("count").and_then(|v| v.parse().ok()).unwrap_or(1);
    let players = targets(c, "targets")?;
    let max = magnetite_data::items::max_stack_size(ITEM.id(&id).unwrap_or(0) as i32);
    if count > max * 100 {
        return Err(tr(
            "commands.give.failed.toomanyitems",
            vec![num(max * 100), display(&id)],
        )
        .into());
    }
    let raw = c.arg("item").unwrap_or("").to_owned();
    for p in &players {
        if raw.contains('[') {
            let mut left = count;
            while left > 0 {
                let n = left.min(max.max(1));
                left -= n;
                if let Ok(stack) = crate::item_cmd::parse_item(&raw, n) {
                    c.server.give_stack(p.id, &stack);
                }
            }
        } else {
            c.server.give_item(p.id, &id, count);
        }
    }
    let msg = if players.len() == 1 {
        tr(
            "commands.give.success.single",
            vec![num(count), display(&id), text(&players[0].name)],
        )
    } else {
        tr(
            "commands.give.success.multiple",
            vec![num(count), display(&id), num(players.len())],
        )
    };
    c.ok(msg, true);
    Ok(players.len() as i32)
}

/// The clear command.
pub fn clear(c: &mut Ctx) -> Result<i32, CommandError> {
    let players = if c.arg("targets").is_some() {
        targets(c, "targets")?
    } else {
        vec![c.player()?]
    };
    let item = match c.arg("item") {
        Some(raw) if raw.starts_with('#') => Some(raw.to_owned()),
        Some(raw) => Some(item_name(raw)?),
        None => None,
    };
    let max: i32 = c.arg("maxCount").and_then(|v| v.parse().ok()).unwrap_or(-1);
    let mut total = 0;
    for p in &players {
        total += c.server.clear_items(p.id, item.as_deref(), max);
    }
    let test = max == 0;
    if total == 0 {
        let msg = if players.len() == 1 {
            tr("clear.failed.single", vec![text(&players[0].name)])
        } else {
            tr("clear.failed.multiple", vec![num(players.len())])
        };
        return Err(msg.into());
    }
    let msg = match (test, players.len() == 1) {
        (true, true) => tr(
            "commands.clear.test.single",
            vec![num(total), text(&players[0].name)],
        ),
        (true, false) => tr(
            "commands.clear.test.multiple",
            vec![num(total), num(players.len())],
        ),
        (false, true) => tr(
            "commands.clear.success.single",
            vec![num(total), text(&players[0].name)],
        ),
        (false, false) => tr(
            "commands.clear.success.multiple",
            vec![num(total), num(players.len())],
        ),
    };
    c.ok(msg, true);
    Ok(total)
}

/// The recipe command.
pub fn recipe(c: &mut Ctx) -> Result<i32, CommandError> {
    let unlock = c.has("give");
    let players = targets(c, "targets")?;
    let names: Vec<String> = match c.arg("recipe") {
        Some(r) if !c.has("*") => vec![if r.contains(':') {
            r.to_owned()
        } else {
            format!("minecraft:{r}")
        }],
        _ => Vec::new(),
    };
    let mut total = 0;
    for p in &players {
        total += c.server.recipes(p.id, unlock, &names);
    }
    let what = if unlock { "give" } else { "take" };
    if total == 0 {
        return Err(tr(&format!("commands.recipe.{what}.failed"), vec![]).into());
    }
    let msg = if players.len() == 1 {
        tr(
            &format!("commands.recipe.{what}.success.single"),
            vec![num(total), text(&players[0].name)],
        )
    } else {
        tr(
            &format!("commands.recipe.{what}.success.multiple"),
            vec![num(total), num(players.len())],
        )
    };
    c.ok(msg, true);
    Ok(total)
}
