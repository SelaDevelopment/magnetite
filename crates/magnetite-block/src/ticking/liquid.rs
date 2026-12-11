// The water and lava blocks and the bubble column.

use super::fluid::{self, Kind, fluid_of};
use super::util::{bid, in_tag};
use crate::behaviour::Behaviour;
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, default_of};

/// Behaviour of a water or lava block.
pub struct Liquid(pub Kind);

fn bubble_occupy(state: u32) -> bool {
    fluid_of(state).is_some_and(|f| f.is_water() && f.source && f.amount >= 8)
}

fn try_schedule_bubble(level: &mut dyn Level, pos: Pos, below: u32, block: u32) {
    if in_tag(below, "minecraft:enables_bubble_column_drag_down")
        || in_tag(below, "minecraft:enables_bubble_column_push_up")
    {
        level.schedule_tick(pos, block, 20, 0);
    }
}

// Lava next to water becomes stone, lava over soul soil next to blue ice becomes basalt.
fn should_spread(level: &mut dyn Level, kind: Kind, pos: Pos) -> bool {
    if kind != Kind::Lava {
        return true;
    }
    let over_soul_soil = state::is(level.block(offset(pos, Dir::Down)), "soul_soil");
    for dir in [Dir::Down, Dir::South, Dir::North, Dir::East, Dir::West] {
        let np = offset(pos, dir.opposite());
        if fluid::fluid_at(level, np).is_some_and(|f| f.is_water()) {
            let source = fluid::fluid_at(level, pos).is_some_and(|f| f.source);
            let to = if source {
                dflt!("minecraft:obsidian")
            } else {
                dflt!("minecraft:cobblestone")
            };
            // Like Paper, the block form event may stop the block, the liquid then stays.
            let form = crate::plugin::kinds::BLOCK_FORM;
            if crate::plugin::set_if(level, form, pos, to, crate::level::flags::ALL) {
                level.level_event(1501, pos, 0);
            }
            return false;
        }
        if over_soul_soil && state::is(level.block(np), "blue_ice") {
            let form = crate::plugin::kinds::BLOCK_FORM;
            let basalt = dflt!("minecraft:basalt");
            if crate::plugin::set_if(level, form, pos, basalt, crate::level::flags::ALL) {
                level.level_event(1501, pos, 0);
            }
            return false;
        }
    }
    true
}

impl Liquid {
    fn after_change(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if should_spread(level, self.0, pos)
            && let Some(f) = fluid_of(state)
        {
            let d = f.tick_delay(level);
            level.schedule_fluid_tick(pos, f.type_id(), d);
        }
        if bubble_occupy(state) {
            let below = level.block(offset(pos, Dir::Down));
            try_schedule_bubble(level, pos, below, bid(state));
        }
    }
}

impl Behaviour for Liquid {
    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, _old: u32, _moved: bool) {
        self.after_change(level, state, pos);
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        self.after_change(level, state, pos);
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _neighbor_pos: Pos,
        neighbor: u32,
    ) -> u32 {
        let mine = fluid_of(state);
        if (mine.is_some_and(|f| f.source) || fluid_of(neighbor).is_some_and(|f| f.source))
            && let Some(f) = mine
        {
            let d = f.tick_delay(level);
            level.schedule_fluid_tick(pos, f.type_id(), d);
        }
        if dir == Dir::Down && bubble_occupy(state) {
            try_schedule_bubble(level, pos, neighbor, bid(state));
        }
        state
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if bubble_occupy(state) {
            let below = level.block(offset(pos, Dir::Down));
            update_column(level, pos, below);
        }
    }

    fn random_tick(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        if self.0 == Kind::Lava {
            super::fire::lava_random_tick(level, pos);
        }
    }

    fn is_randomly_ticking(&self, _state: u32) -> bool {
        self.0 == Kind::Lava
    }
}

/// Behaviour of the bubble column.
pub struct BubbleColumn;

fn can_occupy(state: u32) -> bool {
    state::is(state, "bubble_column") || fluid::is_liquid_block(state) && bubble_occupy(state)
}

fn column_state(below: u32, occupy: u32) -> u32 {
    if state::is(below, "bubble_column") {
        below
    } else if in_tag(below, "minecraft:enables_bubble_column_push_up") {
        state::with_flag(dflt!("minecraft:bubble_column"), "drag", false)
    } else if in_tag(below, "minecraft:enables_bubble_column_drag_down") {
        state::with_flag(dflt!("minecraft:bubble_column"), "drag", true)
    } else if state::is(occupy, "bubble_column") {
        default_of("minecraft:water")
    } else {
        occupy
    }
}

/// Fills the water above a bubble source with a bubble column or clears it.
pub fn update_column(level: &mut dyn Level, at: Pos, below: u32) {
    let occupy = level.block(at);
    if !can_occupy(occupy) {
        return;
    }
    let col = column_state(below, occupy);
    set_quiet(level, at, col);
    let mut p = offset(at, Dir::Up);
    while can_occupy(level.block(p)) {
        if !set_quiet(level, p, col) {
            return;
        }
        p = offset(p, Dir::Up);
    }
}

// Flag two write, client update without neighbour notification.
fn set_quiet(level: &mut dyn Level, pos: Pos, state: u32) -> bool {
    crate::update::set_block(level, pos, state, crate::level::flags::CLIENTS)
}

impl Behaviour for BubbleColumn {
    fn tick(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        let below = level.block(offset(pos, Dir::Down));
        update_column(level, pos, below);
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _neighbor_pos: Pos,
        neighbor: u32,
    ) -> u32 {
        let d = fluid::FluidState::source(Kind::Water);
        level.schedule_fluid_tick(pos, d.type_id(), 5);
        let me = bkid!("minecraft:bubble_column");
        if !self.can_survive(level, state, pos)
            || dir == Dir::Down
            || dir == Dir::Up && !state::is(neighbor, "bubble_column") && can_occupy(neighbor)
        {
            level.schedule_tick(pos, me, 5, 0);
        }
        state
    }

    fn can_survive(&self, level: &dyn Level, _state: u32, pos: Pos) -> bool {
        let below = level.block(offset(pos, Dir::Down));
        state::is(below, "bubble_column")
            || in_tag(below, "minecraft:enables_bubble_column_push_up")
            || in_tag(below, "minecraft:enables_bubble_column_drag_down")
    }
}
