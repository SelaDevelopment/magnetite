// Empty, water, lava and powder snow cauldrons.

use super::util::*;
use crate::asks::set_cauldron;
use crate::behaviour::{Behaviour, UseAction, UseContext, UseResult};
use crate::level::{Level, Pos};
use crate::state::{int, with_int};
use magnetite_protocol::types::{
    ComponentPatch, ComponentValue, ItemStack, PotionContents, TypedComponent, VarInt,
};

/// Empty, water, lava and powder snow cauldrons.
pub struct Cauldron;

/// A potion of water.
pub fn water_potion_stack() -> ItemStack {
    let water = magnetite_data::registries::POTION
        .id("minecraft:water")
        .unwrap_or(0) as i32;
    let mut s = stack("minecraft:potion", 1);
    s.components = ComponentPatch {
        added: vec![TypedComponent::named(
            "minecraft:potion_contents",
            ComponentValue::PotionContents(PotionContents {
                potion: Some(VarInt(water)),
                custom_color: None,
                custom_effects: Vec::new(),
                custom_name: None,
            }),
        )],
        removed: Vec::new(),
    };
    s
}

/// True for a potion of water.
pub fn is_water_potion(item: &ItemStack) -> bool {
    if !item_is(item, "minecraft:potion") {
        return false;
    }
    let water = magnetite_data::registries::POTION
        .id("minecraft:water")
        .unwrap_or(0) as i32;
    item.components.added.iter().any(|c| {
        matches!(&c.value, ComponentValue::PotionContents(p) if p.potion == Some(VarInt(water)))
    })
}

// Replaces one held item by a result. Creative keeps the item and fills one more slot.
fn swap_held(ctx: &mut UseContext, new: ItemStack) {
    if ctx.creative {
        ctx.actions.push(UseAction::Fill(new));
        return;
    }
    ctx.item.count -= 1;
    if ctx.item.count <= 0 {
        ctx.item = new;
    } else {
        ctx.actions.push(UseAction::Give(new));
    }
}

// Replaces one held item by its clean form. Creative always gets one more.
fn wash_held(ctx: &mut UseContext, clean: ItemStack) {
    if ctx.creative {
        ctx.actions.push(UseAction::Give(clean));
    } else {
        swap_held(ctx, clean);
    }
}

// Takes one level out when plugins allow it.
fn lower_fill(level: &mut dyn Level, state: u32, pos: Pos, by: i32, reason: &str) -> bool {
    let l = int(state, "level") - 1;
    let s = if l == 0 {
        block_default("minecraft:cauldron")
    } else {
        with_int(state, "level", l)
    };
    let lowered = set_cauldron(level, pos, s, Some(by), reason);
    if lowered {
        crate::game_event(level, crate::GameEvent::BlockChange, pos, None, Some(s));
    }
    lowered
}

/// Puts out a burning entity in a cauldron. Powder snow melts to water.
pub fn quench(level: &mut dyn Level, state: u32, pos: Pos, by: i32) -> bool {
    let wet = block_default("minecraft:water_cauldron");
    let filled = with_int(wet, "level", int(state, "level"));
    lower_fill(level, filled, pos, by, "EXTINGUISH")
}

impl Cauldron {
    fn kind(state: u32) -> &'static str {
        match short(state) {
            "water_cauldron" => "water",
            "lava_cauldron" => "lava",
            "powder_snow_cauldron" => "powder_snow",
            _ => "empty",
        }
    }
}

impl Behaviour for Cauldron {
    fn tick(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        if let Some(fluid) = crate::ticking::drips_on(level, pos) {
            crate::ticking::receive_drip(level, pos, fluid);
        }
    }

    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if ctx.item.count <= 0 {
            return UseResult::TryEmptyHand;
        }
        let kind = Self::kind(state);
        let name = item_name(&ctx.item);
        let full = int(state, "level") == 3;
        match name {
            "minecraft:potion" if is_water_potion(&ctx.item) => match kind {
                "empty" => {
                    let wet = block_default("minecraft:water_cauldron");
                    if !set_cauldron(level, pos, wet, Some(ctx.player), "BOTTLE_EMPTY") {
                        return UseResult::Success;
                    }
                    swap_held(ctx, stack("minecraft:glass_bottle", 1));
                    play(level, pos, "minecraft:item.bottle.empty", 1.0, 1.0);
                    crate::game_event(level, crate::GameEvent::FluidPlace, pos, None, None);
                    return UseResult::Success;
                }
                "water" if !full => {
                    let more = with_int(state, "level", int(state, "level") + 1);
                    if !set_cauldron(level, pos, more, Some(ctx.player), "BOTTLE_EMPTY") {
                        return UseResult::Success;
                    }
                    swap_held(ctx, stack("minecraft:glass_bottle", 1));
                    play(level, pos, "minecraft:item.bottle.empty", 1.0, 1.0);
                    crate::game_event(level, crate::GameEvent::FluidPlace, pos, None, None);
                    return UseResult::Success;
                }
                _ => return UseResult::TryEmptyHand,
            },
            "minecraft:glass_bottle" if kind == "water" => {
                if !lower_fill(level, state, pos, ctx.player, "BOTTLE_FILL") {
                    return UseResult::Success;
                }
                swap_held(ctx, water_potion_stack());
                play(level, pos, "minecraft:item.bottle.fill", 1.0, 1.0);
                crate::game_event(level, crate::GameEvent::FluidPickup, pos, None, None);
                return UseResult::Success;
            }
            _ => {}
        }
        if kind == "water" {
            if name.ends_with("shulker_box") && name != "minecraft:shulker_box" {
                if !lower_fill(level, state, pos, ctx.player, "SHULKER_WASH") {
                    return UseResult::Success;
                }
                let mut cleaned = ctx.item.clone();
                cleaned.count = 1;
                cleaned.item = magnetite_data::registries::ITEM
                    .id("minecraft:shulker_box")
                    .unwrap_or(0) as i32;
                wash_held(ctx, cleaned);
                return UseResult::Success;
            }
            if name.ends_with("_banner") {
                let banner = magnetite_data::registries::DATA_COMPONENT_TYPE
                    .id("minecraft:banner_patterns")
                    .unwrap_or(0) as i32;
                let mut cleaned = ctx.item.clone();
                cleaned.count = 1;
                let mut removed = false;
                for c in &mut cleaned.components.added {
                    if c.kind == banner
                        && let ComponentValue::BannerLayers(l) = &mut c.value
                        && l.pop().is_some()
                    {
                        removed = true;
                    }
                }
                if removed {
                    if !lower_fill(level, state, pos, ctx.player, "BANNER_WASH") {
                        return UseResult::Success;
                    }
                    wash_held(ctx, cleaned);
                    return UseResult::Success;
                }
            }
            if super::attached::in_item_tag(name, "minecraft:cauldron_can_remove_dye") {
                let dyed = magnetite_data::registries::DATA_COMPONENT_TYPE
                    .id("minecraft:dyed_color")
                    .unwrap_or(0) as i32;
                if ctx.item.components.added.iter().any(|c| c.kind == dyed) {
                    if lower_fill(level, state, pos, ctx.player, "ARMOR_WASH") {
                        ctx.item.components.added.retain(|c| c.kind != dyed);
                    }
                    return UseResult::Success;
                }
            }
        }
        UseResult::TryEmptyHand
    }
}
