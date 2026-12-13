use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::util::{err, failed, num};
use magnetite_nbt::{Compound, Tag};
use magnetite_text::Component;

type R = Result<i32, CommandError>;

pub(crate) fn item_display(id: &str) -> Component {
    let key = id.replacen(':', ".", 1);
    let block = magnetite_data::blocks::by_name(id).is_some();
    let t = tr(
        &format!("{}.{key}", if block { "block" } else { "item" }),
        vec![],
    );
    crate::util::bracketed(t)
}

fn stack_of(it: &Compound) -> (String, i32) {
    (
        it.get("id")
            .and_then(Tag::as_str)
            .unwrap_or("minecraft:air")
            .to_owned(),
        it.get("count").and_then(Tag::as_i64).unwrap_or(1) as i32,
    )
}

pub fn loot(c: &mut Ctx) -> R {
    use crate::server::{LootReq, SlotHolder};
    let lits = c.lits();
    let target_kind = lits.get(1).copied().unwrap_or("");
    let source_kind = lits
        .iter()
        .rev()
        .find(|l| matches!(**l, "fish" | "loot" | "kill" | "mine"))
        .copied()
        .unwrap_or("loot");
    let origin = c.source.pos;
    // Tool of fish and mine, an item or the held item of the source.
    let tool: Option<Compound> = if lits.contains(&"mainhand") || lits.contains(&"offhand") {
        let slot = if lits.contains(&"offhand") {
            "weapon.offhand"
        } else {
            "weapon.mainhand"
        };
        let me = c
            .source
            .player
            .ok_or_else(|| err("permissions.requires.entity"))?;
        let item = c.server.get_slot(&SlotHolder::Entity(me), slot);
        match item {
            Some(i) if !i.is_empty() => Some(i),
            _ => {
                let who = c.player().map(|p| p.name).unwrap_or_default();
                return Err(failed("commands.drop.no_held_items", text(who)));
            }
        }
    } else {
        c.arg("tool").map(|raw| {
            let id = raw.split(['[', '{']).next().unwrap_or(raw);
            let mut t = Compound::new();
            t.insert("id".into(), Tag::String(crate::state::normalize(id)));
            t.insert("count".into(), Tag::Int(1));
            t
        })
    };
    let (table, req) = match source_kind {
        "kill" => {
            let t = c.targets("target", false, true)?.remove(0);
            let name = t
                .kind
                .strip_prefix("minecraft:")
                .unwrap_or(&t.kind)
                .to_owned();
            // A mob may carry its own table, like Mob getLootTable.
            let own = c.server.entity_nbt(t.id).and_then(|n| {
                n.get("DeathLootTable")
                    .and_then(Tag::as_str)
                    .map(str::to_owned)
            });
            let table = match own {
                Some(id) => crate::state::normalize(&id),
                None => {
                    if magnetite_data::files::data(&format!("loot_table/entities/{name}.json"))
                        .is_none()
                        && magnetite_entity::pack_loot_table(&format!("entities/{name}")).is_none()
                    {
                        return Err(failed("commands.drop.no_loot_table.entity", text(&t.name)));
                    }
                    format!("minecraft:entities/{name}")
                }
            };
            (
                table,
                LootReq::Entity {
                    id: t.id,
                    killer: c.source.player,
                },
            )
        }
        "mine" => {
            let pos = c.loaded_pos("pos")?;
            let Some(state) = c.server.block(pos) else {
                return Err(err("argument.pos.unloaded"));
            };
            let b =
                magnetite_data::blocks::block_of_state(state).map_or("minecraft:air", |b| b.name);
            let short = b.strip_prefix("minecraft:").unwrap_or(b);
            if magnetite_data::files::data(&format!("loot_table/blocks/{short}.json")).is_none()
                && magnetite_entity::pack_loot_table(&format!("blocks/{short}")).is_none()
            {
                return Err(failed(
                    "commands.drop.no_loot_table.block",
                    tr(&format!("block.{}", b.replacen(':', ".", 1)), vec![]),
                ));
            }
            (
                format!("minecraft:blocks/{short}"),
                LootReq::Block {
                    pos,
                    tool,
                    by: c.source.player,
                },
            )
        }
        "fish" => {
            let t = crate::state::normalize(c.arg("loot_table").unwrap_or(""));
            let pos = crate::args::block_pos(c.arg("pos").unwrap_or(""), origin, c.source.rot)?;
            let by = c.source.player;
            (t, LootReq::Fish { pos, by })
        }
        _ => {
            let t = crate::state::normalize(c.arg("loot_table").unwrap_or(""));
            let by = c.source.player;
            (t, LootReq::Plain { pos: origin, by })
        }
    };
    let short = table
        .strip_prefix("minecraft:")
        .unwrap_or(&table)
        .to_owned();
    if matches!(source_kind, "loot" | "fish")
        && magnetite_data::files::data(&format!("loot_table/{short}.json")).is_none()
        && magnetite_entity::pack_loot_table(&table).is_none()
    {
        return Err(failed("argument.id.unknown", text(&table)));
    }
    // The fishing spot is checked after its table, like getLoadedBlockPos in vanilla.
    if let LootReq::Fish { pos, .. } = &req {
        crate::util::loaded_pos(&*c.server, &c.env.dim, *pos)?;
    }
    let drops = c.server.roll_loot(&table, &req);
    let mut used: Vec<Compound> = Vec::new();
    match target_kind {
        "replace" => {
            use magnetite_entity::slot_source::SlotOwner;
            let slot = c.arg("slot").unwrap_or("").to_owned();
            // The slot argument names one slot, like SlotArgument.
            let start = match magnetite_entity::slot_source::slot_range(&slot).as_deref() {
                Some([n]) => *n,
                Some(_) => return Err(failed("slot.only_single_allowed", text(&slot))),
                None => return Err(failed("slot.unknown", text(&slot))),
            };
            let count: usize = c
                .arg("count")
                .and_then(|v| v.parse().ok())
                .unwrap_or(drops.len());
            let owners: Vec<SlotOwner> = if lits.get(2) == Some(&"block") {
                let pos = c.loaded_pos("targetPos")?;
                if !c.server.is_container(pos) {
                    return Err(tr(
                        "commands.item.target.not_a_container",
                        vec![num(pos[0]), num(pos[1]), num(pos[2])],
                    )
                    .into());
                }
                // A start outside the container fails with its number, like blockReplace.
                if c.server.item_slot(SlotOwner::Block(pos), start).is_none() {
                    return Err(failed("commands.item.target.no_such_slot", num(start)));
                }
                vec![SlotOwner::Block(pos)]
            } else {
                c.targets("entities", false, false)?
                    .into_iter()
                    .map(|t| SlotOwner::Entity(t.id))
                    .collect()
            };
            // Slots follow on by number from the start, like setSlots.
            for &o in &owners {
                for i in 0..count {
                    let item = drops.get(i).cloned().unwrap_or_default();
                    if c.server.set_item_slot(o, start + i as i32, &item) {
                        used.push(item);
                    }
                }
            }
        }
        "insert" => {
            let pos = c.loaded_pos("targetPos")?;
            let holder = SlotHolder::Block(pos);
            let Some(slots) = c.server.slot_names(&holder, "container.*") else {
                return Err(tr(
                    "commands.item.target.not_a_container",
                    vec![num(pos[0]), num(pos[1]), num(pos[2])],
                )
                .into());
            };
            if !drops.is_empty() {
                let owner = magnetite_entity::slot_source::SlotOwner::Block(pos);
                c.server.open_slots(owner);
            }
            for drop in &drops {
                let (id, mut left) = stack_of(drop);
                let max = magnetite_data::registries::ITEM.id(&id).map_or(64, |i| {
                    magnetite_data::items::max_stack_size(i as i32).max(1)
                });
                let mut placed = false;
                for s in &slots {
                    if left <= 0 {
                        break;
                    }
                    let cur = c.server.get_slot(&holder, s).unwrap_or_default();
                    if cur.is_empty() {
                        let mut it = drop.clone();
                        it.insert("count".into(), Tag::Int(left));
                        c.server.put_slot(&holder, s, Some(&it));
                        left = 0;
                        placed = true;
                    } else {
                        let (cid, cn) = stack_of(&cur);
                        let same = cid == id && cur.get("components") == drop.get("components");
                        if same && cn < max {
                            let add = left.min(max - cn);
                            let mut it = cur.clone();
                            it.insert("count".into(), Tag::Int(cn + add));
                            c.server.put_slot(&holder, s, Some(&it));
                            left -= add;
                            placed = true;
                        }
                    }
                }
                if placed {
                    used.push(drop.clone());
                }
            }
        }
        "give" => {
            let players = c.targets("players", true, false)?;
            for p in &players {
                for d in &drops {
                    if c.server.give_stack(p.id, d) {
                        used.push(d.clone());
                    }
                }
            }
        }
        _ => {
            let pos = crate::args::position(
                c.arg("targetPos").unwrap_or(""),
                origin,
                c.source.rot,
                true,
            )?;
            for d in &drops {
                if c.server.spawn_item(pos, d) {
                    used.push(d.clone());
                }
            }
        }
    }
    let with_table = matches!(source_kind, "kill" | "mine");
    let msg = if let [one] = used.as_slice() {
        let (id, n) = stack_of(one);
        if with_table {
            tr(
                "commands.drop.success.single_with_table",
                vec![num(n), item_display(&id), text(&table)],
            )
        } else {
            tr(
                "commands.drop.success.single",
                vec![num(n), item_display(&id)],
            )
        }
    } else if with_table {
        tr(
            "commands.drop.success.multiple_with_table",
            vec![num(used.len()), text(&table)],
        )
    } else {
        tr("commands.drop.success.multiple", vec![num(used.len())])
    };
    c.ok(msg, false);
    Ok(used.len() as i32)
}
