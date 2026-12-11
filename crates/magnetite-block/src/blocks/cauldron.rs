// Empty, water, lava and powder snow cauldrons.

use super::util::*;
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

// Replaces one held item by a result, like vanilla createFilledResult.
fn swap_held(ctx: &mut UseContext, new: ItemStack) {
    if ctx.creative {
        return;
    }
    ctx.item.count -= 1;
    if ctx.item.count <= 0 {
        ctx.item = new;
    } else {
        ctx.actions.push(UseAction::Give(new));
    }
}

fn lower_fill(level: &mut dyn Level, state: u32, pos: Pos) {
    let l = int(state, "level") - 1;
    let s = if l == 0 {
        block_default("minecraft:cauldron")
    } else {
        with_int(state, "level", l)
    };
    set(level, pos, s);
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
                    swap_held(ctx, stack("minecraft:glass_bottle", 1));
                    set(level, pos, block_default("minecraft:water_cauldron"));
                    play(level, pos, "minecraft:item.bottle.empty", 1.0, 1.0);
                    return UseResult::Success;
                }
                "water" if !full => {
                    swap_held(ctx, stack("minecraft:glass_bottle", 1));
                    set(
                        level,
                        pos,
                        with_int(state, "level", int(state, "level") + 1),
                    );
                    play(level, pos, "minecraft:item.bottle.empty", 1.0, 1.0);
                    return UseResult::Success;
                }
                _ => return UseResult::TryEmptyHand,
            },
            "minecraft:glass_bottle" if kind == "water" => {
                swap_held(ctx, water_potion_stack());
                lower_fill(level, state, pos);
                play(level, pos, "minecraft:item.bottle.fill", 1.0, 1.0);
                return UseResult::Success;
            }
            _ => {}
        }
        if kind == "water" {
            if name.ends_with("shulker_box") && name != "minecraft:shulker_box" {
                ctx.item.item = magnetite_data::registries::ITEM
                    .id("minecraft:shulker_box")
                    .unwrap_or(0) as i32;
                lower_fill(level, state, pos);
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
                    ctx.item.count -= 1;
                    if ctx.item.count <= 0 {
                        ctx.item = cleaned;
                    } else {
                        ctx.actions.push(UseAction::Give(cleaned));
                    }
                    lower_fill(level, state, pos);
                    return UseResult::Success;
                }
            }
            if super::attached::in_item_tag(name, "minecraft:cauldron_can_remove_dye") {
                let dyed = magnetite_data::registries::DATA_COMPONENT_TYPE
                    .id("minecraft:dyed_color")
                    .unwrap_or(0) as i32;
                let before = ctx.item.components.added.len();
                ctx.item.components.added.retain(|c| c.kind != dyed);
                if ctx.item.components.added.len() != before {
                    lower_fill(level, state, pos);
                    return UseResult::Success;
                }
            }
        }
        UseResult::TryEmptyHand
    }
}
