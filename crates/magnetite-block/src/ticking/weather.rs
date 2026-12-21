// Rain and snow on a column.

use super::fluid::{FluidState, fluid_of, is_liquid_block};
use crate::asks::set_cauldron;
use crate::behaviour::behaviour;
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::{self, default_of, is_air};

fn is_water_at(level: &dyn Level, pos: Pos) -> bool {
    fluid_of(level.block(pos)).is_some_and(|f| f.is_water())
}

/// True when water at a position freezes.
pub fn should_freeze(level: &dyn Level, pos: Pos) -> bool {
    if level.warm_enough_to_rain(pos) {
        return false;
    }
    if !level.in_build_height(pos[1]) || level.block_light(pos) >= 10 {
        return false;
    }
    let s = level.block(pos);
    let source_water = fluid_of(s).is_some_and(|f| f.is_water() && f.source);
    if source_water && is_liquid_block(s) {
        let surrounded = [Dir::West, Dir::East, Dir::North, Dir::South]
            .into_iter()
            .all(|d| is_water_at(level, offset(pos, d)));
        return !surrounded;
    }
    false
}

/// True when snow can fall and lie at a position.
pub fn should_snow(level: &dyn Level, pos: Pos) -> bool {
    if !level.has_precipitation(pos) || level.warm_enough_to_rain(pos) {
        return false;
    }
    if !level.in_build_height(pos[1]) || level.block_light(pos) >= 10 {
        return false;
    }
    let s = level.block(pos);
    if is_air(s) || state::is(s, "snow") {
        let snow = dflt!("minecraft:snow");
        return behaviour(snow).can_survive(level, snow, pos);
    }
    false
}

// Why weather and dripping water fill a cauldron.
const NATURAL: &str = "NATURAL_FILL";

/// Rain or snow reaching a block.
pub fn handle_precipitation(level: &mut dyn Level, pos: Pos, s: u32, snow: bool) {
    let chance = if snow { 0.1 } else { 0.05 };
    if state::is(s, "cauldron") {
        if level.next_float() < chance {
            let to = if snow {
                "minecraft:powder_snow_cauldron"
            } else {
                "minecraft:water_cauldron"
            };
            set_cauldron(level, pos, default_of(to), None, NATURAL);
        }
    } else if (state::is(s, "water_cauldron") && !snow
        || state::is(s, "powder_snow_cauldron") && snow)
        && level.next_float() < chance
        && state::int(s, "level") != 3
    {
        let new = state::with_int(s, "level", state::int(s, "level") + 1);
        set_cauldron(level, pos, new, None, NATURAL);
    }
}

/// Precipitation work on one column.
pub fn tick_precipitation(level: &mut dyn Level, x: i32, z: i32) {
    let y = level.motion_blocking_y(x, z);
    let top = [x, y, z];
    let below = offset(top, Dir::Down);
    let form = crate::plugin::kinds::BLOCK_FORM;
    if should_freeze(level, below) {
        crate::plugin::set_if(level, form, below, dflt!("minecraft:ice"), flags::ALL);
    }
    if !level.is_raining() {
        return;
    }
    let max = level.rule("max_snow_accumulation_height");
    if max > 0 && should_snow(level, top) {
        let s = level.block(top);
        if state::is(s, "snow") {
            let layers = state::int(s, "layers");
            if layers < max.min(8) {
                let more = state::with_int(s, "layers", layers + 1);
                level.push_entities_up(top, s, more);
                crate::plugin::set_if(level, form, top, more, flags::ALL);
            }
        } else {
            crate::plugin::set_if(level, form, top, dflt!("minecraft:snow"), flags::ALL);
        }
    }
    if level.has_precipitation(below) {
        let snow = !level.warm_enough_to_rain(below);
        let s = level.block(below);
        handle_precipitation(level, below, s, snow);
    }
}

/// A drip from a stalactite reaching a cauldron.
pub fn receive_drip(level: &mut dyn Level, pos: Pos, fluid: FluidState) {
    let s = level.block(pos);
    if state::is(s, "cauldron") {
        let (to, event) = if fluid.is_water() {
            ("minecraft:water_cauldron", 1047)
        } else {
            ("minecraft:lava_cauldron", 1046)
        };
        if set_cauldron(level, pos, default_of(to), None, NATURAL) {
            level.level_event(event, pos, 0);
        }
    } else if state::is(s, "water_cauldron") && fluid.is_water() && state::int(s, "level") < 3 {
        let more = state::with_int(s, "level", state::int(s, "level") + 1);
        if set_cauldron(level, pos, more, None, NATURAL) {
            level.level_event(1047, pos, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticking::testlevel::TestLevel;

    #[test]
    fn rain_fills_a_cauldron_eventually() {
        let mut l = TestLevel::new();
        l.put([0, 1, 0], "minecraft:cauldron");
        for _ in 0..400 {
            let s = l.block([0, 1, 0]);
            handle_precipitation(&mut l, [0, 1, 0], s, false);
        }
        assert!(state::is(l.block([0, 1, 0]), "water_cauldron"));
    }

    #[test]
    fn drip_fills_cauldron_levels() {
        let mut l = TestLevel::new();
        l.put([0, 1, 0], "minecraft:cauldron");
        receive_drip(
            &mut l,
            [0, 1, 0],
            FluidState::source(super::super::fluid::Kind::Water),
        );
        assert!(state::is(l.block([0, 1, 0]), "water_cauldron"));
        receive_drip(
            &mut l,
            [0, 1, 0],
            FluidState::source(super::super::fluid::Kind::Water),
        );
        assert_eq!(state::int(l.block([0, 1, 0]), "level"), 2);
    }
}
