// Flower pots, composters and double plants.

use super::util::*;
use crate::behaviour::Behaviour;
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, int, with, with_int};
use magnetite_entity::item_info;
use magnetite_protocol::types::{ComponentValue, ItemStack, ResolvableInt};

/// Places both halves of a double plant.
pub fn place_double(level: &mut dyn Level, state: u32, lower: Pos, fl: u32) {
    let up = offset(lower, Dir::Up);
    let l = waterlog_from(level, lower, with(state, "half", "lower"));
    let u = waterlog_from(level, up, with(state, "half", "upper"));
    crate::update::set_block(level, lower, l, fl);
    crate::update::set_block(level, up, u, fl);
}

/// Potted plants and the empty pot.
pub struct FlowerPot;

/// The plant a flower pot holds.
pub(crate) fn plant_of_pot(state: u32) -> Option<&'static str> {
    let n = short(state);
    let p = n.strip_prefix("potted_")?;
    Some(match p {
        "azalea_bush" => "azalea",
        "flowering_azalea_bush" => "flowering_azalea",
        o => o,
    })
}

impl Behaviour for FlowerPot {
    fn is_randomly_ticking(&self, state: u32) -> bool {
        matches!(
            short(state),
            "potted_open_eyeblossom" | "potted_closed_eyeblossom"
        )
    }
    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        crate::ticking::turn_potted_eyeblossom(level, state, pos);
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut crate::behaviour::UseContext,
    ) -> crate::behaviour::UseResult {
        use crate::behaviour::UseResult;
        let name = item_name(&ctx.item);
        let short_item = name.strip_prefix("minecraft:").unwrap_or(name);
        let potted_name = match short_item {
            "azalea" => "minecraft:potted_azalea_bush".to_string(),
            "flowering_azalea" => "minecraft:potted_flowering_azalea_bush".to_string(),
            o => format!("minecraft:potted_{o}"),
        };
        let potted = block_default(&potted_name);
        if ctx.item.count <= 0
            || potted == 0
            || !magnetite_data::block_data::is_a(potted, "FlowerPotBlock")
        {
            return UseResult::TryEmptyHand;
        }
        if plant_of_pot(state).is_some() {
            return UseResult::Consume;
        }
        let mut plant = ctx.item.clone();
        plant.count = 1;
        if crate::asks::flower_pot(ctx.player, pos, &plant, true) {
            return UseResult::Consume;
        }
        set(level, pos, potted);
        crate::game_event(
            level,
            crate::GameEvent::BlockChange,
            pos,
            Some(ctx.player),
            None,
        );
        if !ctx.creative {
            ctx.item.count -= 1;
        }
        UseResult::Success
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut crate::behaviour::UseContext,
    ) -> crate::behaviour::UseResult {
        use crate::behaviour::{UseAction, UseResult};
        let Some(plant) = plant_of_pot(state) else {
            return UseResult::Pass;
        };
        let item = stack(&format!("minecraft:{plant}"), 1);
        if crate::asks::flower_pot(ctx.player, pos, &item, false) {
            return UseResult::Consume;
        }
        if ctx.item.count <= 0 {
            ctx.item = item;
        } else {
            ctx.actions.push(UseAction::Give(item));
        }
        set(level, pos, block_default("minecraft:flower_pot"));
        crate::game_event(
            level,
            crate::GameEvent::BlockChange,
            pos,
            Some(ctx.player),
            None,
        );
        UseResult::Success
    }
}

/// Composters.
pub struct Composter;

/// Chance in percent that a stack raises a composter.
pub fn compost_chance(stack: &ItemStack) -> Option<i32> {
    let Some(ComponentValue::ResolvableInt(layers)) = item_info::component(stack, "compostable")
    else {
        return None;
    };
    Some(match layers {
        ResolvableInt::Constant(n) => (*n).clamp(0, 1) * 100,
        ResolvableInt::Reference(name) => match name.trim_start_matches("minecraft:") {
            "compostable/low" => 30,
            "compostable/low_medium" => 50,
            "compostable/medium" => 65,
            "compostable/medium_high" => 85,
            _ => 100,
        },
    })
}

impl Behaviour for Composter {
    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, _old: u32, _moved: bool) {
        if int(state, "level") == 7 {
            level.schedule_tick(pos, state::block_id(state), 20, 0);
        }
    }
    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if int(state, "level") == 7 {
            set(level, pos, with_int(state, "level", 8));
            play(level, pos, "minecraft:block.composter.ready", 1.0, 1.0);
        }
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut crate::behaviour::UseContext,
    ) -> crate::behaviour::UseResult {
        use crate::behaviour::UseResult;
        let lvl = int(state, "level");
        if lvl < 8
            && ctx.item.count > 0
            && magnetite_inventory::stack::has(&ctx.item, "compostable")
        {
            if lvl < 7 {
                let by = Some(ctx.player);
                let layers = crate::loot::compost_layers(level, state, pos, &ctx.item, by);
                let mut one = ctx.item.clone();
                one.count = 1;
                let asked = crate::asks::compost(pos, &one, layers.unwrap_or(0).max(0), by);
                let Some(levels) = asked else {
                    return UseResult::Pass;
                };
                let mut new = state;
                if levels > 0 {
                    new = with_int(state, "level", (lvl + levels).min(7));
                    if crate::plugin::player_change_block(ctx.player, pos, new) {
                        return UseResult::Pass;
                    }
                    set(level, pos, new);
                    crate::game_event(
                        level,
                        crate::GameEvent::BlockChange,
                        pos,
                        Some(ctx.player),
                        Some(new),
                    );
                    if int(new, "level") == 7 {
                        level.schedule_tick(pos, state::block_id(new), 20, 0);
                    }
                }
                level.level_event(1500, pos, i32::from(new != state));
                if !ctx.creative {
                    ctx.item.count -= 1;
                }
            }
            return UseResult::Success;
        }
        UseResult::TryEmptyHand
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut crate::behaviour::UseContext,
    ) -> crate::behaviour::UseResult {
        use crate::behaviour::UseResult;
        if int(state, "level") == 8 {
            let empty = with_int(state, "level", 0);
            if crate::plugin::player_change_block(ctx.player, pos, empty) {
                return UseResult::Success;
            }
            let x = pos[0] as f64 + 0.5 + (level.next_double() - 0.5) * 0.7 * 0.5;
            let z = pos[2] as f64 + 0.5 + (level.next_double() - 0.5) * 0.7 * 0.5;
            level.spawn_item(
                [x, pos[1] as f64 + 1.01, z],
                stack("minecraft:bone_meal", 1),
            );
            set(level, pos, empty);
            play(level, pos, "minecraft:block.composter.empty", 1.0, 1.0);
            crate::game_event(
                level,
                crate::GameEvent::BlockChange,
                pos,
                Some(ctx.player),
                Some(empty),
            );
            UseResult::Success
        } else {
            UseResult::Pass
        }
    }
}
