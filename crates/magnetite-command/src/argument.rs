use crate::args::GameMode;
use crate::lang::text;
use crate::reader::{ParseError, ReadResult, Reader, ident_char};
use crate::selector::Selector;
use crate::server::Server;
use crate::snbt::{java_float, read_compound};
use magnetite_data::blocks::BlockInfo;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::command::{ArgumentParser, ContextKind, PlainParser, StringKind};
use std::fmt::Display;

/// What the source of a command may name.
#[derive(Clone, Copy)]
pub struct Rules<'a> {
    /// The game whose data packs are asked for ids.
    pub server: Option<&'a dyn Server>,
    /// Whether selectors are allowed.
    pub selectors: bool,
}

impl Rules<'_> {
    /// Rules that know no data packs and allow selectors.
    pub const PLAIN: Rules<'static> = Rules {
        server: None,
        selectors: true,
    };
}

/// Names of the vanilla team colors.
pub const TEAM_COLORS: &[&str] = &[
    "black",
    "dark_blue",
    "dark_green",
    "dark_aqua",
    "dark_red",
    "dark_purple",
    "gold",
    "gray",
    "dark_gray",
    "blue",
    "green",
    "aqua",
    "red",
    "light_purple",
    "yellow",
    "white",
];

/// The operations of scoreboard players operation.
pub const OPERATIONS: &[&str] = &["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"];

/// Heightmaps the heightmap argument accepts.
pub const HEIGHTMAPS: &[&str] = &[
    "world_surface",
    "ocean_floor",
    "motion_blocking",
    "motion_blocking_no_leaves",
];

/// How a structure can be mirrored.
pub const MIRRORS: &[&str] = &["none", "left_right", "front_back"];

/// How a structure can be turned.
pub const TURNS: &[&str] = &["none", "clockwise_90", "180", "counterclockwise_90"];

/// The arm swings an item can have.
pub const SWINGS: &[&str] = &["none", "whack", "stab"];

const LONGEST_MESSAGE: usize = 256;

/// Reads one argument and leaves the cursor behind it.
pub fn read(rules: &Rules, parser: &ArgumentParser, r: &mut Reader) -> ReadResult<()> {
    match parser {
        ArgumentParser::Integer { min, max } => bounded(r, "integer", "int", *min, *max, show),
        ArgumentParser::Long { min, max } => bounded(r, "long", "long", *min, *max, show),
        ArgumentParser::Float { min, max } => bounded(r, "float", "float", *min, *max, |v| {
            java_float(f64::from(v), true)
        }),
        ArgumentParser::Double { min, max } => {
            bounded(r, "double", "double", *min, *max, |v| java_float(v, false))
        }
        ArgumentParser::String(StringKind::SingleWord) => {
            r.unquoted();
            Ok(())
        }
        ArgumentParser::String(StringKind::QuotablePhrase) => r.string().map(drop),
        ArgumentParser::String(StringKind::GreedyPhrase) => {
            r.take_rest();
            Ok(())
        }
        ArgumentParser::Entity {
            single,
            players_only,
        } => {
            let found = crate::selector::read(r, rules.selectors)?;
            entity(&found, *single, *players_only).inspect_err(|_| r.pos = 0)
        }
        ArgumentParser::ScoreHolder { multiple } => {
            if r.peek() != Some('@') {
                r.word();
                return Ok(());
            }
            let found = crate::selector::read(r, rules.selectors)?;
            if !multiple && found.multiple() {
                return Err(r.error("argument.entity.toomany"));
            }
            Ok(())
        }
        ArgumentParser::Time { min, max } => time(r, *min, *max).map(drop),
        ArgumentParser::ResourceOrTag(reg) => {
            let tag = r.eat('#');
            resource(rules, r, reg, tag)
        }
        ArgumentParser::Resource(reg) => resource(rules, r, reg, false),
        ArgumentParser::ResourceSelector(_) => {
            r.read_while(|c| ident_char(c) || matches!(c, '*' | '?'));
            Ok(())
        }
        ArgumentParser::Coords { kind, .. } => coords(r, kind.dims(), false),
        ArgumentParser::Contextual { kind, .. } => {
            let start = r.pos;
            if *kind == ContextKind::SlotSource
                && magnetite_entity::slot_source::slot_range(r.word()).is_some()
            {
                return Ok(());
            }
            r.pos = start;
            id_or_value(rules, r, context_registry(*kind))
        }
        // The client checks the expression itself.
        ArgumentParser::Pattern { .. } => {
            r.word();
            Ok(())
        }
        ArgumentParser::Plain(p) => plain(rules, *p, r),
    }
}

fn plain(rules: &Rules, parser: PlainParser, r: &mut Reader) -> ReadResult<()> {
    match parser {
        PlainParser::Bool => r.bool().map(drop),
        PlainParser::GameProfile => {
            if r.peek() != Some('@') {
                r.word();
                return Ok(());
            }
            let found = crate::selector::read(r, rules.selectors)?;
            if !found.players_only() {
                return Err(r.error("argument.player.entities"));
            }
            Ok(())
        }
        PlainParser::BlockPos => coords(r, 3, true),
        PlainParser::ColumnPos => coords(r, 2, true),
        PlainParser::Rotation => rotation(r),
        PlainParser::BlockState => block(r, false).map(drop),
        PlainParser::BlockPredicate => block(r, true).map(drop),
        PlainParser::ItemStack => crate::item_cmd::read_item(r).map(drop),
        PlainParser::ItemPredicate => crate::item_pred::read(r).map(drop),
        PlainParser::TeamColor => one_of(r, TEAM_COLORS, "argument.color.invalid"),
        PlainParser::HexColor => hex_color(r),
        PlainParser::Component => value(r, "argument.component.invalid", |_| true),
        PlainParser::Style => value(r, "argument.style.invalid", |t| t.as_compound().is_some()),
        PlainParser::NbtTag => crate::snbt_grammar::read(r).map(drop),
        PlainParser::NbtCompoundTag => read_compound(r).map(drop),
        PlainParser::Message => message(r, rules.selectors).map(drop),
        PlainParser::NbtPath => crate::nbtpath::NbtPath::read(r).map(drop),
        PlainParser::Objective | PlainParser::Team => {
            r.unquoted();
            Ok(())
        }
        PlainParser::ObjectiveCriteria => {
            let start = r.pos;
            let name = r.word();
            if crate::score::criteria_info(name).is_none() {
                return Err(r.error_at(start, "argument.criteria.invalid", name));
            }
            Ok(())
        }
        PlainParser::Operation => {
            if !r.can_read() {
                return Err(r.error("arguments.operation.invalid"));
            }
            if !OPERATIONS.contains(&r.word()) {
                return Err(ParseError::plain("arguments.operation.invalid", vec![]));
            }
            Ok(())
        }
        PlainParser::Particle => {
            let id = r.identifier()?;
            if magnetite_data::registries::PARTICLE_TYPE.id(&id).is_none() {
                return Err(r.error_with("particle.notFound", id));
            }
            if r.peek() == Some('{') {
                read_compound(r)?;
            }
            Ok(())
        }
        PlainParser::Angle => {
            if !r.can_read() {
                return Err(r.error("argument.angle.incomplete"));
            }
            r.eat('~');
            if r.peek().is_some_and(|c| c != ' ') && !r.number::<f32>("float")?.is_finite() {
                return Err(r.error("argument.angle.invalid"));
            }
            Ok(())
        }
        PlainParser::ScoreboardSlot => {
            let name = r.unquoted();
            let team = name.strip_prefix("sidebar.team.");
            let known = matches!(name, "list" | "sidebar" | "below_name")
                || team.is_some_and(|c| TEAM_COLORS.contains(&c));
            if !known {
                return Err(r.error_with("argument.scoreboardDisplaySlot.invalid", name));
            }
            Ok(())
        }
        PlainParser::Swizzle => swizzle(r),
        PlainParser::ItemSlot => slots(r, true),
        PlainParser::ItemSlots => slots(r, false),
        PlainParser::ResourceLocation | PlainParser::Dimension => r.identifier().map(drop),
        PlainParser::Function => {
            r.eat('#');
            r.identifier().map(drop)
        }
        PlainParser::EntityAnchor => {
            let start = r.pos;
            let name = r.unquoted();
            if !matches!(name, "feet" | "eyes") {
                return Err(r.error_at(start, "argument.anchor.invalid", name));
            }
            Ok(())
        }
        PlainParser::IntRange => r.ordered_range::<i32>("int").map(drop),
        PlainParser::FloatRange => r.ordered_range::<f64>("double").map(drop),
        PlainParser::Gamemode => {
            let name = r.unquoted();
            if GameMode::parse(name).is_none() {
                return Err(r.error_with("argument.gamemode.invalid", name));
            }
            Ok(())
        }
        PlainParser::TemplateMirror => one_of(r, MIRRORS, "argument.enum.invalid"),
        PlainParser::TemplateRotation => one_of(r, TURNS, "argument.enum.invalid"),
        PlainParser::Heightmap => one_of(r, HEIGHTMAPS, "argument.enum.invalid"),
        PlainParser::SwingAnimation => one_of(r, SWINGS, "argument.swing_animation.invalid"),
        PlainParser::Uuid => {
            let start = r.pos;
            let id = r.read_while(|c| c.is_ascii_hexdigit() || c == '-');
            if crate::args::uuid(id).is_none() {
                r.pos = start;
                return Err(r.error("argument.uuid.invalid"));
            }
            Ok(())
        }
        PlainParser::Dialog => id_or_value(rules, r, "minecraft:dialog"),
        PlainParser::Feature => id_or_value(rules, r, "minecraft:worldgen/feature"),
    }
}

/// Checks a selector against what an entity argument allows.
pub fn entity(found: &Selector, single: bool, players_only: bool) -> ReadResult<()> {
    let wrong = |key| Err(ParseError::new(0, key, vec![]));
    if single && found.multiple() {
        return wrong(if players_only {
            "argument.player.toomany"
        } else {
            "argument.entity.toomany"
        });
    }
    if players_only && !found.players_only() && !found.is_self() {
        return wrong("argument.player.entities");
    }
    Ok(())
}

fn show<T: Display>(v: T) -> String {
    v.to_string()
}

fn bounded<T: std::str::FromStr + PartialOrd + Copy>(
    r: &mut Reader,
    name: &str,
    kind: &str,
    min: Option<T>,
    max: Option<T>,
    show: impl Fn(T) -> String,
) -> ReadResult<()> {
    let start = r.pos;
    let v: T = r.number(kind)?;
    let (end, limit) = match (min, max) {
        (Some(m), _) if v < m => ("low", m),
        (_, Some(m)) if v > m => ("big", m),
        _ => return Ok(()),
    };
    r.pos = start;
    let key = format!("argument.{name}.{end}");
    Err(ParseError::new(
        start,
        &key,
        vec![text(show(limit)), text(show(v))],
    ))
}

/// Reads a duration in ticks.
pub fn time(r: &mut Reader, min: Option<i32>, max: Option<i32>) -> ReadResult<i32> {
    let v: f64 = r.number("double")?;
    let factor = match r.unquoted() {
        "d" => 24000.0,
        "s" => 20.0,
        "t" | "" => 1.0,
        _ => return Err(r.error("argument.time.invalid_unit")),
    };
    let ticks = (v * factor + 0.5).floor() as i64;
    let (key, limit) = match (min.unwrap_or(i32::MIN), max.unwrap_or(i32::MAX)) {
        (m, _) if ticks < i64::from(m) => ("argument.time.tick_count_too_low", m),
        (_, m) if ticks > i64::from(m) => ("argument.time.tick_count_too_high", m),
        _ => return Ok(ticks as i32),
    };
    Err(ParseError::new(
        r.pos,
        key,
        vec![text(show(limit)), text(show(ticks))],
    ))
}

fn resource(rules: &Rules, r: &mut Reader, reg: &str, tag: bool) -> ReadResult<()> {
    let id = r.identifier()?;
    if crate::providers::known(rules.server, reg, &id, tag) {
        return Ok(());
    }
    let key = if tag {
        "argument.resource_tag.not_found"
    } else {
        "argument.resource.not_found"
    };
    let reg = reg.strip_prefix("minecraft:").unwrap_or(reg);
    let reg = text(format!("minecraft:{reg}"));
    Err(ParseError::new(r.pos, key, vec![text(id), reg]))
}

/// The registry a data driven value comes from.
pub fn context_registry(kind: ContextKind) -> &'static str {
    match kind {
        ContextKind::LootTable => "minecraft:loot_table",
        ContextKind::LootPredicate => "minecraft:predicate",
        ContextKind::LootModifier => "minecraft:item_modifier",
        ContextKind::ContextFloatProvider => "minecraft:context_float_provider",
        ContextKind::ContextIntProvider => "minecraft:context_int_provider",
        ContextKind::SlotSource => "minecraft:slot_source",
    }
}

// Reads the id of a registry element or a value written in place.
fn id_or_value(rules: &Rules, r: &mut Reader, reg: &str) -> ReadResult<()> {
    let start = r.pos;
    r.skip_ws();
    if r.peek().is_some_and(ident_char)
        && let Ok(id) = r.identifier()
    {
        if crate::providers::known(rules.server, reg, &id, false) {
            return Ok(());
        }
        let key = "argument.resource_or_id.no_such_element";
        return Err(ParseError::new(r.pos, key, vec![text(id), text(reg)]));
    }
    r.pos = start;
    crate::snbt_grammar::read(r).map(drop)
}

fn value(r: &mut Reader, wrong: &str, fits: impl Fn(&Tag) -> bool) -> ReadResult<()> {
    let start = r.pos;
    let tag = crate::snbt_grammar::read(r)?;
    if !fits(&tag) {
        let shown = format!("Not a map: {tag}");
        return Err(r.error_at(start, wrong, shown));
    }
    Ok(())
}

fn one_of(r: &mut Reader, names: &[&str], wrong: &str) -> ReadResult<()> {
    let name = r.unquoted();
    if !names.contains(&name) {
        return Err(r.error_with(wrong, name));
    }
    Ok(())
}

fn hex_color(r: &mut Reader) -> ReadResult<()> {
    let t = r.unquoted();
    let size = match t.len() {
        3 => 1,
        6 => 2,
        _ => return Err(r.error_with("argument.hexcolor.invalid", t)),
    };
    let Some(at) = t.find(|c: char| !c.is_ascii_hexdigit()) else {
        return Ok(());
    };
    let from = at - at % size;
    let part = &t[from..from + size];
    let shown = format!("Error at index {} in: \"{part}\"", at - from);
    Err(r.error_with("command.exception", shown))
}

fn swizzle(r: &mut Reader) -> ReadResult<()> {
    let mut seen = String::new();
    while let Some(c) = r.peek().filter(|&c| c != ' ') {
        r.skip();
        if !matches!(c, 'x' | 'y' | 'z') || seen.contains(c) {
            return Err(r.error("arguments.swizzle.invalid"));
        }
        seen.push(c);
    }
    Ok(())
}

fn slots(r: &mut Reader, single: bool) -> ReadResult<()> {
    let name = r.word();
    match magnetite_entity::slot_source::slot_range(name) {
        None => Err(r.error_with("slot.unknown", name)),
        Some(s) if single && s.len() != 1 => Err(r.error_with("slot.only_single_allowed", name)),
        Some(_) => Ok(()),
    }
}

/// Reads coordinates of two or three axes.
pub fn coords(r: &mut Reader, axes: usize, int: bool) -> ReadResult<()> {
    let start = r.pos;
    let local = r.peek() == Some('^');
    for i in 0..axes {
        if i > 0 && !r.eat(' ') {
            r.pos = start;
            return Err(r.error(if axes == 3 {
                "argument.pos3d.incomplete"
            } else {
                "argument.pos2d.incomplete"
            }));
        }
        if local {
            local_coord(r, start)?;
        } else {
            world_coord(r, int)?;
        }
    }
    Ok(())
}

fn rotation(r: &mut Reader) -> ReadResult<()> {
    let start = r.pos;
    if r.can_read() {
        world_coord(r, false)?;
        if r.eat(' ') {
            return world_coord(r, false);
        }
        r.pos = start;
    }
    Err(r.error("argument.rotation.incomplete"))
}

fn local_coord(r: &mut Reader, start: usize) -> ReadResult<()> {
    if !r.can_read() {
        return Err(r.error("argument.pos.missing.double"));
    }
    if !r.eat('^') {
        r.pos = start;
        return Err(r.error("argument.pos.mixed"));
    }
    if r.peek().is_some_and(|c| c != ' ') {
        r.number::<f64>("double")?;
    }
    Ok(())
}

fn world_coord(r: &mut Reader, int: bool) -> ReadResult<()> {
    if r.peek() == Some('^') {
        return Err(r.error("argument.pos.mixed"));
    }
    if !r.can_read() {
        return Err(r.error(if int {
            "argument.pos.missing.int"
        } else {
            "argument.pos.missing.double"
        }));
    }
    let relative = r.eat('~');
    if r.peek().is_none_or(|c| c == ' ') {
        return Ok(());
    }
    if int && !relative {
        r.number::<i32>("int").map(drop)
    } else {
        r.number::<f64>("double").map(drop)
    }
}

/// Reads a message and gives the selectors in it with their places.
pub fn message(r: &mut Reader, selectors: bool) -> ReadResult<Vec<(usize, usize, Selector)>> {
    let length = r.rest().encode_utf16().count();
    if length > LONGEST_MESSAGE {
        let args = vec![text(show(length)), text(show(LONGEST_MESSAGE))];
        return Err(ParseError::plain("argument.message.too_long", args));
    }
    let offset = r.pos;
    let mut found = Vec::new();
    if !selectors {
        r.take_rest();
    }
    while r.can_read() {
        let start = r.pos;
        let after = r.rest().strip_prefix('@');
        if !after.is_some_and(|t| t.starts_with(['a', 'e', 'n', 'p', 'r', 's'])) {
            r.skip();
            continue;
        }
        let selector = crate::selector::read(r, true)?;
        found.push((start - offset, r.pos - offset, selector));
    }
    Ok(found)
}

/// What may follow the part of a block argument that was read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum BlockNext {
    /// The name of a block or a tag.
    #[default]
    Name,
    /// The name of a tag.
    Tag,
    /// Properties or data.
    Open,
    /// A property or the end of the properties.
    KeyOrEnd,
    /// A property.
    Key,
    /// The sign between a property and its value.
    Equals,
    /// The value of a property.
    Value,
    /// Another property or the end of the properties.
    NextOrEnd,
    /// Block entity data.
    Data,
    /// Nothing that could be told.
    Nothing,
}

/// A block argument as typed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BlockText {
    /// Whether the name is a tag.
    pub tag: bool,
    /// Full id of the block or the tag.
    pub name: String,
    /// Properties by name in the order they were given.
    pub properties: Vec<(String, String)>,
    /// Block entity data.
    pub nbt: Option<Compound>,
    /// The property that was read last.
    pub key: String,
    /// What may follow.
    pub next: BlockNext,
}

impl BlockText {
    /// Every block the name stands for.
    pub fn blocks(&self) -> Vec<&'static BlockInfo> {
        if !self.tag {
            return self.block().into_iter().collect();
        }
        let names = crate::cond::tag_values("block", &self.name);
        let blocks = names.iter().map(|n| magnetite_data::blocks::by_name(n));
        blocks.flatten().collect()
    }

    /// The named block.
    pub fn block(&self) -> Option<&'static BlockInfo> {
        magnetite_data::blocks::by_name(&self.name)
    }

    /// The block state with the given properties.
    pub fn state(&self) -> Option<u32> {
        let values: Vec<(&str, &str)> = self
            .properties
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        self.block()?.state_with(&values)
    }
}

/// Reads a block with properties and data or a tag of blocks.
pub fn block(r: &mut Reader, tags: bool) -> ReadResult<BlockText> {
    let mut out = BlockText::default();
    read_block(r, tags, &mut out)?;
    Ok(out)
}

/// Reads a block step by step so that a failure leaves what was read.
pub fn read_block(r: &mut Reader, tags: bool, out: &mut BlockText) -> ReadResult<()> {
    let start = r.pos;
    let tag = r.peek() == Some('#');
    if tag && !tags {
        return Err(r.error("argument.block.tag.disallowed"));
    }
    if r.eat('#') {
        out.next = BlockNext::Tag;
    }
    let name = r.identifier()?;
    let known = if tag {
        crate::cond::tag_known("block", &name)
    } else {
        magnetite_data::blocks::by_name(&name).is_some()
    };
    if !known {
        let wrong = if tag {
            "arguments.block.tag.unknown"
        } else {
            "argument.block.id.invalid"
        };
        return Err(r.error_at(start, wrong, name));
    }
    (out.tag, out.name, out.next) = (tag, name, BlockNext::Open);
    if r.eat('[') {
        properties(r, out)?;
        out.next = BlockNext::Data;
    }
    if r.peek() == Some('{') {
        out.next = BlockNext::Nothing;
        out.nbt = Some(read_compound(r)?);
    }
    Ok(())
}

fn properties(r: &mut Reader, out: &mut BlockText) -> ReadResult<()> {
    // A tag takes properties of any name.
    let block = if out.tag { None } else { out.block() };
    let wrong =
        |at: usize, key: &str, args: [&str; 2]| ParseError::new(at, key, args.map(text).into());
    out.next = BlockNext::KeyOrEnd;
    let mut value_at = None;
    r.skip_ws();
    while r.can_read() && r.peek() != Some(']') {
        r.skip_ws();
        let start = r.pos;
        let key = r.string()?;
        let values = block.map(|b| b.properties.iter().find(|(n, _)| *n == key));
        if values == Some(None) {
            r.pos = start;
            let args = [out.name.as_str(), &key];
            return Err(wrong(start, "argument.block.property.unknown", args));
        }
        if out.properties.iter().any(|(k, _)| *k == key) {
            r.pos = start;
            let args = [key.as_str(), &out.name];
            return Err(wrong(start, "argument.block.property.duplicate", args));
        }
        r.skip_ws();
        if !out.tag {
            out.next = BlockNext::Equals;
        }
        if !r.eat('=') {
            if out.tag {
                r.pos = start;
            }
            let args = [key.as_str(), &out.name];
            return Err(wrong(r.pos, "argument.block.property.novalue", args));
        }
        r.skip_ws();
        let start = r.pos;
        out.next = BlockNext::Value;
        out.key.clone_from(&key);
        let value = r.string()?;
        if let Some(Some((_, known))) = values
            && !known.contains(&value.as_str())
        {
            r.pos = start;
            let args = [&out.name, &value, &key].map(text);
            let key = "argument.block.property.invalid";
            return Err(ParseError::new(start, key, args.into()));
        }
        out.properties.push((key, value));
        if !out.tag {
            out.next = BlockNext::NextOrEnd;
        }
        r.skip_ws();
        if !r.eat(',') {
            value_at = Some(start);
            break;
        }
        out.next = BlockNext::Key;
    }
    if !r.eat(']') {
        // The last value of a tag may still change.
        if let Some(at) = value_at.filter(|_| out.tag && !r.can_read()) {
            r.pos = at;
        }
        return Err(r.error("argument.block.property.unclosed"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "argument_tests.rs"]
mod tests;
