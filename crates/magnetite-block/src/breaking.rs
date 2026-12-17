// Blocks plugins break by hand.

use crate::items::stack;
use crate::level::{Level, Pos, flags};
use crate::state::{is_air, name};
use magnetite_data::block_data;
use magnetite_protocol::types::ItemStack;

/// How a plugin breaks a block.
#[derive(Debug, Clone, Default)]
pub struct Breaking {
    /// The tool that decides the drops.
    pub tool: Option<ItemStack>,
    /// Shows particles and plays the sound when something drops.
    pub effect: bool,
    /// Drops experience.
    pub xp: bool,
    /// Shows the effect without drops too.
    pub force: bool,
}

impl Breaking {
    /// True when the block drops something for the tool.
    pub fn pays(&self, state: u32) -> bool {
        !is_air(state)
            && self.tool.as_ref().is_none_or(|t| {
                !block_data::requires_tool(state)
                    || stack::tool(t)
                        .is_some_and(|t| t.correct_for_drops(crate::state::block_id(state)))
            })
    }
}

/// Breaks a block for a plugin. True when it is gone and gave its drops.
pub fn break_naturally(level: &mut dyn Level, pos: Pos, how: &Breaking) -> bool {
    const FIRE_OUT: i32 = 1009;
    const BREAK: i32 = 2001;
    let state = level.block(pos);
    let none = ItemStack::empty();
    let tool = how.tool.as_ref().unwrap_or(&none);
    let pays = how.pays(state);
    if pays {
        let be = level.block_entity(pos).cloned();
        let params = crate::loot::LootParams {
            tool: how.tool.as_ref(),
            be: be.as_ref(),
            ..Default::default()
        };
        for item in crate::loot::drops_with(level, state, pos, &params) {
            crate::registry::pop_resource(level, pos, item);
        }
        crate::blocks::spawn_after_break(level, state, pos, tool);
        if how.xp {
            let xp = crate::loot::block_xp(level, state, tool);
            crate::loot::pop_xp(level, pos, xp, None);
        }
    }
    if pays && how.effect || how.force && !is_air(state) {
        if matches!(name(state), "minecraft:fire" | "minecraft:soul_fire") {
            level.level_event(FIRE_OUT, pos, 0);
        } else {
            level.level_event(BREAK, pos, state as i32);
        }
    }
    let into = crate::update::fluid_remainder(state);
    let gone = crate::update::set_block(level, pos, into, flags::ALL);
    if pays {
        crate::ticking::ice_player_destroy(level, state, pos, tool);
        crate::ticking::fewer_eggs(level, pos, state);
    }
    gone && pays
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticking::testlevel::{TestLevel, stack as stack_of};

    const AT: Pos = [0, 1, 0];

    fn with(tool: Option<&str>) -> Breaking {
        Breaking {
            tool: tool.map(|t| stack_of(t, 1)),
            ..Default::default()
        }
    }

    #[test]
    fn the_tool_decides_the_drops() {
        for (tool, drops) in [
            (None, 1),
            (Some("minecraft:wooden_pickaxe"), 0),
            (Some("minecraft:iron_pickaxe"), 1),
        ] {
            let mut l = TestLevel::new();
            l.put(AT, "minecraft:diamond_ore");
            assert_eq!(break_naturally(&mut l, AT, &with(tool)), drops > 0);
            assert!(is_air(l.block(AT)));
            assert_eq!(l.items.len(), drops, "{tool:?}");
        }
    }

    #[test]
    fn turtle_eggs_break_one_by_one() {
        let mut l = TestLevel::new();
        l.put(AT, "minecraft:turtle_egg");
        let eggs = crate::state::with_int(l.block(AT), "eggs", 3);
        l.put_state(AT, eggs);
        break_naturally(&mut l, AT, &with(None));
        assert_eq!(crate::state::prop(l.block(AT), "eggs"), Some("2"));
    }
}
