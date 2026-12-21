// Reading and changing block states with a debug stick.

use super::stack::set_component;
use crate::behaviour::{UseAction, UseContext, UseResult};
use crate::level::{Level, Pos, flags};
use crate::state::{self, info, prop};
use crate::update::set_block;
use magnetite_entity::item_info::component;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::{ComponentValue, ItemStack};

const STATE: &str = "minecraft:debug_stick_state";

/// A message above the hotbar with its texts.
pub type Note = (&'static str, Vec<String>);

// The value after or before one in a list that goes round. No value starts at an end.
fn turn<'a>(all: &[&'a str], now: Option<&str>, back: bool) -> Option<&'a str> {
    let at = now.and_then(|now| all.iter().position(|v| *v == now));
    let last = all.len().checked_sub(1)?;
    let next = match (at, back) {
        (None | Some(0), true) => last,
        (Some(at), true) => at - 1,
        (Some(at), false) if at < last => at + 1,
        _ => 0,
    };
    Some(all[next])
}

// The property the stick changes on each block.
fn picks(stick: &ItemStack) -> Option<Compound> {
    match component(stick, STATE)? {
        ComponentValue::Nbt(Tag::Compound(picks)) => Some(picks.clone()),
        _ => Some(Compound::new()),
    }
}

// Names of the properties of a block in order.
fn names(block: u32) -> Vec<&'static str> {
    let mut names: Vec<_> = info(block).properties.iter().map(|p| p.0).collect();
    names.sort_unstable();
    names
}

fn empty(block: u32) -> Note {
    let name = state::name(block).to_owned();
    ("item.minecraft.debug_stick.empty", vec![name])
}

/// Picks the next property of a block to change. Shows what happened.
pub fn select(block: u32, sneaking: bool, stick: &mut ItemStack) -> Option<Note> {
    let names = names(block);
    if names.is_empty() {
        return Some(empty(block));
    }
    let mut picks = picks(stick)?;
    let own = state::name(block);
    let now = picks.get(own).and_then(Tag::as_str);
    let next = turn(&names, now, sneaking)?;
    picks.insert(own.to_owned(), Tag::from(next));
    set_component(stick, STATE, ComponentValue::Nbt(Tag::Compound(picks)));
    let value = prop(block, next).unwrap_or_default();
    let texts = vec![next.to_owned(), value.to_owned()];
    Some(("item.minecraft.debug_stick.select", texts))
}

/// Moves the picked property of a block to its next value.
pub(super) fn cycle(
    level: &mut dyn Level,
    block: u32,
    pos: Pos,
    ctx: &mut UseContext,
) -> UseResult {
    if !ctx.clicker.debugs {
        return UseResult::Fail;
    }
    let names = names(block);
    let Some(first) = names.first() else {
        let (key, texts) = empty(block);
        ctx.actions.push(UseAction::Overlay(key, texts));
        return UseResult::Fail;
    };
    let Some(picks) = picks(&ctx.item) else {
        return UseResult::Fail;
    };
    let picked = picks.get(state::name(block)).and_then(Tag::as_str);
    let key = names.iter().find(|n| Some(**n) == picked).unwrap_or(first);
    let values = info(block).properties.iter().find(|p| p.0 == *key);
    let values = values.map_or(&[][..], |p| p.1);
    let Some(next) = turn(values, prop(block, key), ctx.sneaking) else {
        return UseResult::Fail;
    };
    let changed = state::with(block, key, next);
    if super::refused(level, ctx, pos, pos, changed) {
        return UseResult::Fail;
    }
    set_block(level, pos, changed, flags::CLIENTS | flags::KNOWN_SHAPE);
    let texts = vec![(*key).to_owned(), next.to_owned()];
    let note = UseAction::Overlay("item.minecraft.debug_stick.update", texts);
    ctx.actions.push(note);
    UseResult::Success
}
