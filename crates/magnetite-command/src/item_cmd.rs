use crate::dispatch::{CommandError, Ctx};
use crate::lang::{text, tr};
use crate::loot::item_display;
use crate::reader::{ParseError, ReadResult, Reader};
use crate::selector::Source;
use crate::server::{Scene, Server};
use crate::slots::{CmdStore, SlotArg};
use crate::util::{err, failed, num};
use magnetite_entity::slot_source::{Provider, Sel, SlotOwner, is_empty};
use magnetite_nbt::{Compound, Tag};
use magnetite_text::Component;

type R = Result<i32, CommandError>;

/// Whether an id names a component that can be saved.
pub(crate) fn is_component(id: &str) -> bool {
    const UNSAVED: [&str; 3] = [
        "minecraft:creative_slot_lock",
        "minecraft:additional_trade_cost",
        "minecraft:map_post_processing",
    ];
    let known = &magnetite_data::registries::DATA_COMPONENT_TYPE;
    known.id(id).is_some() && !UNSAVED.contains(&id)
}

/// What may follow the part of an item argument that was read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ItemNext {
    #[default]
    Item,
    Open,
    Entry,
    Removed,
    Equals,
    NextOrEnd,
    Nothing,
}

/// Reads an item with its components as a stack of one in saved form.
pub fn read_item(r: &mut Reader) -> ReadResult<Compound> {
    read_item_steps(r, &mut ItemNext::default())
}

/// Reads an item and tells what may follow where reading stopped.
pub(crate) fn read_item_steps(r: &mut Reader, next: &mut ItemNext) -> ReadResult<Compound> {
    let start = r.pos;
    let id = r.identifier()?;
    if magnetite_data::registries::ITEM.id(&id).is_none() {
        return Err(r.error_at(start, "argument.item.id.invalid", id));
    }
    let mut stack = Compound::new();
    stack.insert("id".into(), Tag::String(id));
    stack.insert("count".into(), Tag::Int(1));
    *next = ItemNext::Open;
    if r.eat('[') {
        let components = read_components(r, next)?;
        *next = ItemNext::Nothing;
        if !components.is_empty() {
            stack.insert("components".into(), Tag::Compound(components));
        }
    }
    Ok(stack)
}

fn read_components(r: &mut Reader, next: &mut ItemNext) -> ReadResult<Compound> {
    let mut out = Compound::new();
    *next = ItemNext::Entry;
    while r.can_read() && r.peek() != Some(']') {
        r.skip_ws();
        let removed = r.eat('!');
        if removed {
            *next = ItemNext::Removed;
        }
        let id = component_type(r)?;
        let other = format!("!{id}");
        if out.contains_key(&id) || out.contains_key(&other) {
            let wrong = "arguments.item.component.repeated";
            return Err(ParseError::plain(wrong, vec![text(id)]));
        }
        r.skip_ws();
        if removed {
            out.insert(other, Tag::Compound(Compound::new()));
        } else {
            *next = ItemNext::Equals;
            r.expect('=')?;
            *next = ItemNext::Nothing;
            r.skip_ws();
            out.insert(id, crate::snbt_grammar::read(r)?);
            r.skip_ws();
        }
        *next = ItemNext::NextOrEnd;
        if !r.eat(',') {
            break;
        }
        r.skip_ws();
        *next = ItemNext::Entry;
        if !r.can_read() {
            return Err(r.error("arguments.item.component.expected"));
        }
    }
    r.expect(']')?;
    Ok(out)
}

fn component_type(r: &mut Reader) -> ReadResult<String> {
    if !r.can_read() {
        return Err(r.error("arguments.item.component.expected"));
    }
    let start = r.pos;
    let id = r.identifier()?;
    if !is_component(&id) {
        return Err(r.error_at(start, "arguments.item.component.unknown", id));
    }
    Ok(id)
}

/// A stack from an item argument such as stone[damage=3] in saved form.
pub fn parse_item(raw: &str, count: i32) -> Result<Compound, CommandError> {
    let mut r = Reader::new(raw, 0);
    let mut stack = read_item(&mut r)?;
    if r.can_read() {
        return Err(r.error("command.expected.separator").into());
    }
    stack.insert("count".into(), Tag::Int(count));
    Ok(stack)
}

// What the shared loot functions ask of a command.
struct ModifierEnv<'b> {
    server: &'b dyn Server,
    source: &'b Source,
    cx: crate::numbers::Cx<'b>,
}

impl magnetite_entity::item_fn::FnEnv for ModifierEnv<'_> {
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
        let scene = Scene {
            this: self.source.player,
            pos: self.source.pos,
            ..Default::default()
        };
        self.server.test_condition(cond, &scene)
    }

    fn named(&self, id: &str) -> Option<serde_json::Value> {
        self.server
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
        self.source.player.map(|_| self.source.name.clone())
    }

    fn fill_text(&self, who: &str, text: &Component) -> Option<Component> {
        let who = self.source.player.filter(|_| who == "this")?;
        let by = Source::acting(&self.server.entity(who)?, 2);
        let dim = self.server.dimension_of(who);
        crate::resolve::Resolver::new(&self.server, &by, &dim)
            .fill(text)
            .ok()
    }

    fn parse_snbt(&self, s: &str) -> Option<Compound> {
        crate::snbt::parse_compound(s).ok()
    }
}

/// Applies an item modifier to a stack in saved form and cuts it to its max stack size.
pub fn apply_modifier(
    server: &dyn Server,
    source: &Source,
    m: &serde_json::Value,
    item: &mut Compound,
) {
    let mut env = ModifierEnv {
        server,
        source,
        cx: crate::numbers::Cx::new(server, source),
    };
    magnetite_entity::item_fn::apply(&mut env, m, item);
    if item
        .get("count")
        .and_then(Tag::as_i64)
        .is_some_and(|n| n <= 0)
    {
        item.clear();
    }
    limit(item);
}

fn load_modifier(c: &Ctx, raw: &str) -> Result<serde_json::Value, CommandError> {
    // An inline modifier is snbt.
    if raw.starts_with('{') || raw.starts_with('[') {
        return crate::snbt::parse(raw)
            .map(|t| crate::util::definition_json(&t))
            .map_err(CommandError::from);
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

// Where the item command reads or writes slots.
enum Access {
    Block([i32; 3]),
    Entities(Vec<(i32, Component)>),
}

impl Access {
    fn owners(&self) -> Vec<SlotOwner> {
        match self {
            Access::Block(p) => vec![SlotOwner::Block(*p)],
            Access::Entities(list) => list.iter().map(|(id, _)| SlotOwner::Entity(*id)).collect(),
        }
    }
}

// The target or source of the item command.
fn access(c: &Ctx, lit: &str, arg: &str) -> Result<Access, CommandError> {
    if lit == "block" {
        return Ok(Access::Block(c.loaded_pos(arg)?));
    }
    Ok(Access::Entities(
        c.targets(arg, false, false)?
            .into_iter()
            .map(|t| (t.id, c.named(&t)))
            .collect(),
    ))
}

// Fails unless a block is a container.
fn container(c: &Ctx, a: &Access, key: &str) -> Result<(), CommandError> {
    match a {
        Access::Block(p) if !c.server.is_container(*p) => {
            Err(tr(key, vec![num(p[0]), num(p[1]), num(p[2])]).into())
        }
        _ => Ok(()),
    }
}

// The error for a slot source that selected no slot.
fn no_slot(key: &str, arg: &SlotArg) -> CommandError {
    match &arg.name {
        Some(n) => failed(key, text(n)),
        None => err(&format!("{key}.unnamed")),
    }
}

// Cuts a stack down to its max stack size.
fn limit(item: &mut Compound) {
    if item.is_empty() {
        return;
    }
    let max = i64::from(magnetite_entity::slot_source::max_stack(item));
    if item.get("count").and_then(Tag::as_i64).unwrap_or(1) > max {
        item.insert("count".into(), Tag::Int(max as i32));
    }
}

pub fn item(c: &mut Ctx) -> R {
    let lits = c.lits();
    let mode = lits.get(1).copied().unwrap_or("replace");
    let target_kind = lits.get(2).copied().unwrap_or("entity");
    let slots = crate::slots::parse(&*c.server, c.arg("slots").unwrap_or(""))?;
    let source_slots = match c.arg("sourceSlots") {
        Some(raw) => Some(crate::slots::parse(&*c.server, raw)?),
        None => None,
    };
    let this = c.source.player;
    let target = access(c, target_kind, "target")?;
    if mode == "modify" {
        let modifier = load_modifier(c, c.arg("modifier").unwrap_or(""))?;
        container(c, &target, "commands.item.target.not_a_container")?;
        crate::slots::validate(&*c.server, &slots)?;
        let mut sel = Sel::default();
        let mut counts = Vec::new();
        for owner in target.owners() {
            // Each slot gets a modified copy and counts when it takes it.
            let mut store = CmdStore {
                server: &mut *c.server,
                container: owner,
                this,
                modifier: Some((&modifier, c.source)),
            };
            let coll = slots.source.provide(&store);
            let mut done = 0;
            coll.modify(&mut store, &mut sel, &mut |s| {
                let mut it = s.get();
                if !is_empty(&it) {
                    s.transform(&mut it);
                }
                if s.set(it) {
                    done += 1;
                }
            });
            counts.push(done);
        }
        if sel.selected == 0 {
            return Err(no_slot("commands.item.target.no_such_slot", &slots));
        }
        return feedback(c, &target, &counts, "modify", None);
    }
    let (items, known) = match (lits.get(3).copied(), &source_slots) {
        (Some("from"), Some(src)) => {
            let source = access(c, lits.get(4).copied().unwrap_or("entity"), "source")?;
            container(c, &source, "commands.item.source.not_a_container")?;
            crate::slots::validate(&*c.server, src)?;
            let mut items = crate::slots::copies(&mut *c.server, this, src, &source.owners());
            if let Some(m) = c.arg("modifier") {
                let m = load_modifier(c, m)?;
                for it in items.iter_mut().filter(|i| !is_empty(i)) {
                    apply_modifier(&*c.server, c.source, &m, it);
                }
            }
            // Replace and fill need a source slot.
            if items.is_empty() && mode != "override" {
                return Err(no_slot("commands.item.source.no_such_slot", src));
            }
            (items, None)
        }
        _ => {
            let count: i32 = c.arg("count").and_then(|v| v.parse().ok()).unwrap_or(1);
            let stack = parse_item(c.arg("item").unwrap_or(""), count)?;
            let max = magnetite_entity::slot_source::max_stack(&stack);
            if count > max {
                let id = stack.get("id").and_then(Tag::as_str).unwrap_or("");
                return Err(tr("arguments.item.overstacked", vec![text(id), num(max)]).into());
            }
            (vec![stack.clone()], Some(stack))
        }
    };
    container(c, &target, "commands.item.target.not_a_container")?;
    crate::slots::validate(&*c.server, &slots)?;
    let mut provider = match mode {
        "fill" => Provider::cycle(items),
        "override" => Provider::or_empty(items),
        _ => Provider::of(items),
    };
    let mut sel = Sel::default();
    let mut counts = Vec::new();
    for owner in target.owners() {
        provider.restart();
        let mut store = CmdStore {
            server: &mut *c.server,
            container: owner,
            this,
            modifier: None,
        };
        let coll = slots.source.provide(&store);
        counts.push(coll.replace(&mut store, &mut provider, &mut sel));
    }
    if sel.selected == 0 {
        return Err(no_slot("commands.item.target.no_such_slot", &slots));
    }
    feedback(c, &target, &counts, "replace", known.as_ref())
}

// Success message and result of the item command.
fn feedback(
    c: &mut Ctx,
    target: &Access,
    counts: &[i32],
    kind: &str,
    known: Option<&Compound>,
) -> R {
    let item_name =
        known.map(|k| item_display(k.get("id").and_then(Tag::as_str).unwrap_or("minecraft:air")));
    let changed: Vec<usize> = (0..counts.len()).filter(|&i| counts[i] != 0).collect();
    if changed.is_empty() {
        return Err(match item_name {
            Some(n) => failed("commands.item.target.failed.known_item", n),
            None => err("commands.item.target.failed"),
        });
    }
    let total: i32 = counts.iter().sum();
    let msg = match target {
        Access::Block(p) => {
            let mut args = vec![num(total), num(p[0]), num(p[1]), num(p[2])];
            match item_name {
                Some(n) => {
                    args.push(n);
                    tr("commands.item.block.replace.success.known_item", args)
                }
                None => tr(&format!("commands.item.block.{kind}.success"), args),
            }
        }
        Access::Entities(list) if changed.len() == 1 => {
            let mut args = vec![num(total), list[changed[0]].1.clone()];
            match item_name {
                Some(n) => {
                    args.push(n);
                    tr(
                        "commands.item.entity.replace.success.single.known_item",
                        args,
                    )
                }
                None => tr(&format!("commands.item.entity.{kind}.success.single"), args),
            }
        }
        Access::Entities(_) => {
            let mut args = vec![num(changed.len())];
            match item_name {
                Some(n) => {
                    args.push(n);
                    tr(
                        "commands.item.entity.replace.success.multiple.known_item",
                        args,
                    )
                }
                None => tr(
                    &format!("commands.item.entity.{kind}.success.multiple"),
                    args,
                ),
            }
        }
    };
    c.ok(msg, true);
    Ok(total)
}
