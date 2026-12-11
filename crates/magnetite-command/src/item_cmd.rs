use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::loot::item_display;
use crate::util::{err, failed, num};
use magnetite_nbt::{Compound, Tag};
use magnetite_text::Component;

type R = Result<i32, CommandError>;

// Splits at top level commas, keeping brackets and quotes together.
fn split_top(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0usize);
    let mut esc = false;
    for (i, ch) in s.char_indices() {
        if let Some(q) = quote {
            if esc {
                esc = false;
            } else if ch == '\u{5c}' {
                esc = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '[' | '{' | '(' => depth += 1,
            ']' | '}' | ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

/// A stack from an item argument such as stone[damage=3] in saved form.
pub fn parse_item(raw: &str, count: i32) -> Result<Compound, CommandError> {
    let head = raw.split(['[', '{']).next().unwrap_or("");
    let id = crate::state::normalize(head);
    if magnetite_data::registries::ITEM.id(&id).is_none() {
        return Err(failed("argument.item.id.invalid", text(&id)));
    }
    let mut stack = Compound::new();
    stack.insert("id".into(), Tag::String(id));
    stack.insert("count".into(), Tag::Int(count));
    let rest = &raw[head.len()..];
    if let Some(inner) = rest.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        let mut comps = Compound::new();
        for part in split_top(inner) {
            let part = part.trim();
            if let Some(name) = part.strip_prefix('!') {
                comps.insert(
                    format!("!{}", crate::state::normalize(name)),
                    Tag::Compound(Compound::new()),
                );
                continue;
            }
            let Some((k, v)) = part.split_once('=') else {
                return Err(failed("arguments.item.malformed_component", text(part)));
            };
            let value = crate::snbt::parse(v.trim())
                .map_err(|_| failed("arguments.item.malformed_component", text(part)))?;
            comps.insert(crate::state::normalize(k.trim()), value);
        }
        if !comps.is_empty() {
            stack.insert("components".into(), Tag::Compound(comps));
        }
    }
    Ok(stack)
}

// What the shared loot functions ask of a command.
struct ModifierEnv<'a, 'b> {
    c: &'b Ctx<'a>,
    cx: crate::numbers::Cx<'b>,
}

impl magnetite_entity::item_fn::FnEnv for ModifierEnv<'_, '_> {
    fn next_float(&mut self) -> f32 {
        self.cx.rng.float()
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        self.cx.rng.bounded(bound.max(1) as u64) as i32
    }

    fn number(&mut self, v: &serde_json::Value) -> f64 {
        f64::from(crate::numbers::float(&mut self.cx, v).unwrap_or(0.0))
    }

    fn int(&mut self, v: &serde_json::Value) -> i32 {
        crate::numbers::int(&mut self.cx, v).unwrap_or(0)
    }

    fn condition(&mut self, cond: &serde_json::Value) -> bool {
        crate::cond::eval_predicate(&*self.c.server, self.c.source, cond, 0)
    }

    fn named(&self, id: &str) -> Option<serde_json::Value> {
        self.c
            .server
            .cmd()
            .library
            .json
            .get("item_modifier")
            .and_then(|j| j.get(id))
            .cloned()
            .or_else(|| {
                magnetite_data::files::data_json(&format!(
                    "item_modifier/{}.json",
                    id.strip_prefix("minecraft:").unwrap_or(id)
                ))
            })
    }

    fn player_name(&self) -> Option<String> {
        self.c.source.player.map(|_| self.c.source.name.clone())
    }

    fn parse_snbt(&self, s: &str) -> Option<Compound> {
        crate::snbt::parse_compound(s).ok()
    }
}

// Applies an item modifier to a stack in saved form, the stack is empty when it was discarded.
fn apply_modifier(c: &Ctx, m: &serde_json::Value, item: &mut Compound) {
    let mut env = ModifierEnv {
        c,
        cx: crate::numbers::Cx::new(&*c.server, c.source),
    };
    magnetite_entity::item_fn::apply(&mut env, m, item);
    if item
        .get("count")
        .and_then(Tag::as_i64)
        .is_some_and(|n| n <= 0)
    {
        item.clear();
    }
}

fn load_modifier(c: &Ctx, raw: &str) -> Result<serde_json::Value, CommandError> {
    if raw.starts_with('{') || raw.starts_with('[') {
        return serde_json::from_str(raw).map_err(|_| err("argument.nbt.invalid"));
    }
    let id = crate::state::normalize(raw);
    c.server
        .cmd()
        .library
        .json
        .get("item_modifier")
        .and_then(|j| j.get(&id))
        .cloned()
        .or_else(|| {
            magnetite_data::files::data_json(&format!(
                "item_modifier/{}.json",
                id.strip_prefix("minecraft:").unwrap_or(&id)
            ))
        })
        .ok_or_else(|| failed("argument.item_modifier.unknown", text(&id)))
}

pub fn item(c: &mut Ctx) -> R {
    use crate::server::SlotHolder;
    let lits = c.lits();
    let mode = lits.get(1).copied().unwrap_or("replace");
    let target_block = lits.get(2) == Some(&"block");
    let target_names: Vec<(SlotHolder, Component, String)> = if target_block {
        let pos = c.loaded_pos("target")?;
        if c.server
            .slot_names(&SlotHolder::Block(pos), "container.*")
            .is_none()
        {
            return Err(tr(
                "commands.item.target.not_a_container",
                vec![num(pos[0]), num(pos[1]), num(pos[2])],
            )
            .into());
        }
        vec![(
            SlotHolder::Block(pos),
            text(""),
            format!("{} {} {}", pos[0], pos[1], pos[2]),
        )]
    } else {
        c.targets("target", false, false)?
            .into_iter()
            .map(|t| (SlotHolder::Entity(t.id), text(&t.name), t.name.clone()))
            .collect()
    };
    let spec = c.arg("slots").unwrap_or("").to_owned();
    // Items to place and the known item for messages.
    let mut known: Option<Compound> = None;
    let mut items: Vec<Compound> = Vec::new();
    if mode != "modify" {
        if lits.get(3) == Some(&"from") {
            let from_block = lits.get(4) == Some(&"block");
            let sspec = c.arg("sourceSlots").unwrap_or("").to_owned();
            let holders: Vec<SlotHolder> = if from_block {
                let pos = c.loaded_pos("source")?;
                if c.server
                    .slot_names(&SlotHolder::Block(pos), "container.*")
                    .is_none()
                {
                    return Err(tr(
                        "commands.item.source.not_a_container",
                        vec![num(pos[0]), num(pos[1]), num(pos[2])],
                    )
                    .into());
                }
                vec![SlotHolder::Block(pos)]
            } else {
                c.targets("source", false, false)?
                    .into_iter()
                    .map(|t| SlotHolder::Entity(t.id))
                    .collect()
            };
            for h in &holders {
                for n in c.server.slot_names(h, &sspec).unwrap_or_default() {
                    items.push(c.server.get_slot(h, &n).unwrap_or_default());
                }
            }
            if items.is_empty() {
                return Err(failed("commands.item.source.no_such_slot", text(&sspec)));
            }
            if let Some(m) = c.arg("modifier") {
                let m = load_modifier(c, m)?;
                for it in items.iter_mut().filter(|i| !i.is_empty()) {
                    apply_modifier(c, &m, it);
                }
            }
        } else {
            let count: i32 = c.arg("count").and_then(|v| v.parse().ok()).unwrap_or(1);
            let stack = parse_item(c.arg("item").unwrap_or(""), count)?;
            known = Some(stack.clone());
            items.push(stack);
        }
    }
    let modifier = if mode == "modify" {
        Some(load_modifier(c, c.arg("modifier").unwrap_or(""))?)
    } else {
        None
    };
    let mut results: Vec<(usize, i32)> = Vec::new();
    let mut selected = 0usize;
    for (n, (holder, _, _)) in target_names.iter().enumerate() {
        let slots = c.server.slot_names(holder, &spec).unwrap_or_default();
        selected += slots.len();
        let mut done = 0;
        let mut next = 0usize;
        for s in &slots {
            if let Some(m) = &modifier {
                let cur = c.server.get_slot(holder, s).unwrap_or_default();
                if cur.is_empty() {
                    continue;
                }
                let mut it = cur;
                apply_modifier(c, m, &mut it);
                if c.server.put_slot(holder, s, Some(&it)) {
                    done += 1;
                }
                continue;
            }
            let pick = match mode {
                "fill" => Some(items[next % items.len()].clone()),
                "override" => Some(items.get(next).cloned().unwrap_or_default()),
                _ => items.get(next).cloned(),
            };
            next += 1;
            if let Some(it) = pick
                && c.server
                    .put_slot(holder, s, Some(&it).filter(|i| !i.is_empty()))
            {
                done += 1;
            }
        }
        results.push((n, done));
    }
    if selected == 0 {
        return Err(failed("commands.item.target.no_such_slot", text(&spec)));
    }
    let changed: Vec<&(usize, i32)> = results.iter().filter(|(_, d)| *d > 0).collect();
    let item_name = known
        .as_ref()
        .map(|k| item_display(k.get("id").and_then(Tag::as_str).unwrap_or("minecraft:air")));
    if changed.is_empty() {
        return Err(match item_name {
            Some(n) if mode != "modify" => failed("commands.item.target.failed.known_item", n),
            _ => err("commands.item.target.failed"),
        });
    }
    let total: i32 = results.iter().map(|(_, d)| *d).sum();
    let kind = if mode == "modify" {
        "modify"
    } else {
        "replace"
    };
    let msg = if target_block {
        let SlotHolder::Block(p) = &target_names[0].0 else {
            unreachable!()
        };
        let mut args = vec![num(total), num(p[0]), num(p[1]), num(p[2])];
        match (&item_name, kind) {
            (Some(n), "replace") => {
                args.push(n.clone());
                tr("commands.item.block.replace.success.known_item", args)
            }
            _ => tr(&format!("commands.item.block.{kind}.success"), args),
        }
    } else if changed.len() == 1 {
        let who = &target_names[changed[0].0].1;
        let mut args = vec![num(changed[0].1), who.clone()];
        match (&item_name, kind) {
            (Some(n), "replace") => {
                args.push(n.clone());
                tr(
                    "commands.item.entity.replace.success.single.known_item",
                    args,
                )
            }
            _ => tr(&format!("commands.item.entity.{kind}.success.single"), args),
        }
    } else {
        let mut args = vec![num(changed.len())];
        match (&item_name, kind) {
            (Some(n), "replace") => {
                args.push(n.clone());
                tr(
                    "commands.item.entity.replace.success.multiple.known_item",
                    args,
                )
            }
            _ => tr(
                &format!("commands.item.entity.{kind}.success.multiple"),
                args,
            ),
        }
    };
    c.ok(msg, true);
    Ok(total)
}
