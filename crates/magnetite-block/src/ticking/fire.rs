// Fire, soul fire and everything that burns.

use super::util::{above, below, bid, face_sturdy, in_tag};
use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, default_of, flag, has, int, is_air, with_flag, with_int};
use magnetite_data::facts;
use magnetite_data::registries::BLOCK;
use std::sync::OnceLock;

struct Fire;
struct SoulFire;

static FIRE: Fire = Fire;
static SOUL_FIRE: SoulFire = SoulFire;

pub(crate) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    match short {
        "fire" => Some(&FIRE),
        "soul_fire" => Some(&SOUL_FIRE),
        _ => None,
    }
}

// Odds and lava flag of every block by registry id.
fn table() -> &'static [(i32, i32, bool)] {
    static T: OnceLock<Vec<(i32, i32, bool)>> = OnceLock::new();
    T.get_or_init(|| {
        let mut v = vec![(0, 0, false); BLOCK.len()];
        for (slot, name) in v.iter_mut().zip(BLOCK.names.iter()) {
            let Some(f) = facts::entry("block", name) else {
                continue;
            };
            let odds = |key: &str| f[key].as_i64().unwrap_or(0) as i32;
            *slot = (odds("ignite"), odds("burn"), f["flammable"] == true);
        }
        v
    })
}

fn entry(state: u32) -> (i32, i32, bool) {
    table()
        .get(bid(state) as usize)
        .copied()
        .unwrap_or_default()
}

fn wet(state: u32) -> bool {
    has(state, "waterlogged") && flag(state, "waterlogged")
}

/// Chance of a block to catch fire from a neighbour.
pub fn ignite_odds(state: u32) -> i32 {
    if wet(state) { 0 } else { entry(state).0 }
}

/// Chance of a block to burn away.
pub(crate) fn burn_odds(state: u32) -> i32 {
    if wet(state) { 0 } else { entry(state).1 }
}

/// True when fire can burn the block.
pub fn is_flammable(state: u32) -> bool {
    burn_odds(state) > 0
}

/// True when lava can set the block alight.
pub fn ignited_by_lava(state: u32) -> bool {
    entry(state).2
}

fn can_burn(state: u32) -> bool {
    ignite_odds(state) > 0
}

fn air() -> u32 {
    dflt!("minecraft:air")
}

fn is_fire(state: u32) -> bool {
    bid(state) == bkid!("minecraft:fire")
}

fn remove(level: &mut dyn Level, pos: Pos) {
    crate::update::set_block(level, pos, air(), 3);
}

// A fire going out by itself.
fn extinguish(level: &mut dyn Level, pos: Pos) {
    if crate::plugin::change(crate::plugin::kinds::BLOCK_FADE, pos, air()).is_some() {
        remove(level, pos);
    }
}

// Asks plugins whether fire may light next to a source. True when cancelled.
fn ignite_from(level: &dyn Level, pos: Pos, source: Pos) -> bool {
    use crate::plugin::cause;
    if !crate::plugin::listening(crate::plugin::kinds::BLOCK_IGNITE) || is_fire(level.block(pos)) {
        return false;
    }
    let why = if state::is(level.block(source), "minecraft:lava") {
        cause::LAVA
    } else {
        cause::SPREAD
    };
    crate::plugin::ignite(pos, why, Some(source), None)
}

fn soul_base(state: u32) -> bool {
    in_tag(state, "minecraft:soul_fire_base_blocks")
}

// Fire only spreads near players unless the rule lets it spread everywhere.
fn spread_allowed(level: &dyn Level, pos: Pos) -> bool {
    let radius = level.rule("fire_spread_radius_around_player");
    radius == -1 || radius > 0 && level.player_within(pos, radius)
}

fn near_rain(level: &dyn Level, pos: Pos) -> bool {
    level.is_raining_at(pos)
        || [Dir::West, Dir::East, Dir::North, Dir::South]
            .into_iter()
            .any(|d| level.is_raining_at(offset(pos, d)))
}

fn valid_location(level: &dyn Level, pos: Pos) -> bool {
    Dir::ALL
        .into_iter()
        .any(|d| can_burn(level.block(offset(pos, d))))
}

fn fire_placement(level: &dyn Level, pos: Pos) -> u32 {
    let base = dflt!("minecraft:fire");
    let under = level.block(below(pos));
    if can_burn(under) || face_sturdy(under, Dir::Up) {
        return base;
    }
    let mut result = base;
    for d in Dir::ALL {
        if d != Dir::Down {
            result = with_flag(result, d.name(), can_burn(level.block(offset(pos, d))));
        }
    }
    result
}

/// State of a new fire at a position.
pub fn fire_state(level: &dyn Level, pos: Pos) -> u32 {
    if soul_base(level.block(below(pos))) {
        dflt!("minecraft:soul_fire")
    } else {
        fire_placement(level, pos)
    }
}

fn state_with_age(level: &dyn Level, pos: Pos, age: i32) -> u32 {
    let s = fire_state(level, pos);
    if is_fire(s) {
        with_int(s, "age", age)
    } else {
        s
    }
}

fn survives(level: &dyn Level, state: u32, pos: Pos) -> bool {
    let under = level.block(below(pos));
    if is_fire(state) {
        face_sturdy(under, Dir::Up) || valid_location(level, pos)
    } else {
        soul_base(under)
    }
}

/// True when a fire may be placed in the air block at a position.
pub fn can_be_placed_at(level: &dyn Level, pos: Pos) -> bool {
    is_air(level.block(pos)) && survives(level, fire_state(level, pos), pos)
}

fn ignite_odds_at(level: &dyn Level, pos: Pos) -> i32 {
    if !is_air(level.block(pos)) {
        return 0;
    }
    Dir::ALL
        .into_iter()
        .map(|d| ignite_odds(level.block(offset(pos, d))))
        .max()
        .unwrap_or(0)
}

fn check_burn_out(level: &mut dyn Level, pos: Pos, chance: i32, age: i32, source: Pos) {
    let old = level.block(pos);
    if level.next_int(chance) < burn_odds(old) {
        // Paper asks before either outcome.
        if level.plugin_event(45, pos, source) {
            return;
        }
        if level.next_int(age + 10) < 5 && !level.is_raining_at(pos) {
            let new_age = (age + level.next_int(5) / 4).min(15);
            let s = state_with_age(level, pos, new_age);
            crate::update::set_block(level, pos, s, 3);
        } else {
            remove(level, pos);
        }
        if state::is(old, "minecraft:tnt") {
            crate::redstone::prime_tnt(level, pos, crate::asks::Primer::Fire);
        }
    }
}

fn place_check(level: &mut dyn Level, state: u32, pos: Pos, old: u32) {
    if bid(old) != bid(state) && crate::blocks::light_portal(level, pos) {
        return;
    }
    if bid(old) != bid(state) && !survives(level, state, pos) {
        remove(level, pos);
    }
}

impl Behaviour for Fire {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, _default: u32) -> Option<u32> {
        Some(fire_state(level, ctx.pos))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _neighbor_pos: Pos,
        _neighbor: u32,
    ) -> u32 {
        if survives(level, state, pos) {
            return state_with_age(level, pos, int(state, "age"));
        }
        // Paper keeps the fire when a fade listener cancels.
        crate::plugin::change(crate::plugin::kinds::BLOCK_FADE, pos, air())
            .unwrap_or_else(|| state_with_age(level, pos, int(state, "age")))
    }

    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        survives(level, state, pos)
    }

    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, old: u32, _moved: bool) {
        place_check(level, state, pos, old);
        let delay = 30 + level.next_int(10);
        schedule_self_for(level, state, pos, delay);
    }

    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        _player: i32,
        _creative: bool,
    ) {
        level.level_event(1009, pos, 0);
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let delay = 30 + level.next_int(10);
        schedule_self_for(level, state, pos, delay);
        if !spread_allowed(level, pos) {
            return;
        }
        let mut state = state;
        if !survives(level, state, pos) {
            extinguish(level, pos);
        }
        let under = level.block(below(pos));
        let infini = in_tag(under, infiniburn_tag(level));
        let age = int(state, "age");
        if !infini && near_rain(level, pos) && level.next_float() < 0.2 + age as f32 * 0.03 {
            extinguish(level, pos);
            return;
        }
        let new_age = 15.min(age + level.next_int(3) / 2);
        if age != new_age {
            state = with_int(state, "age", new_age);
            crate::update::set_block(level, pos, state, 260);
        }
        if !infini {
            if !valid_location(level, pos) {
                if !face_sturdy(level.block(below(pos)), Dir::Up) || age > 3 {
                    extinguish(level, pos);
                }
                return;
            }
            if age == 15 && level.next_int(4) == 0 && !can_burn(level.block(below(pos))) {
                extinguish(level, pos);
                return;
            }
        }
        let burnout = level.increased_fire_burnout(pos);
        let extra = if burnout { -50 } else { 0 };
        check_burn_out(level, offset(pos, Dir::East), 300 + extra, age, pos);
        check_burn_out(level, offset(pos, Dir::West), 300 + extra, age, pos);
        check_burn_out(level, below(pos), 250 + extra, age, pos);
        check_burn_out(level, above(pos), 250 + extra, age, pos);
        check_burn_out(level, offset(pos, Dir::North), 300 + extra, age, pos);
        check_burn_out(level, offset(pos, Dir::South), 300 + extra, age, pos);
        let difficulty = level.rule("difficulty");
        for xx in -1..=1 {
            for zz in -1..=1 {
                for yy in -1..=4 {
                    if xx == 0 && yy == 0 && zz == 0 {
                        continue;
                    }
                    let mut rate = 100;
                    if yy > 1 {
                        rate += (yy - 1) * 100;
                    }
                    let test = [pos[0] + xx, pos[1] + yy, pos[2] + zz];
                    let ignite = ignite_odds_at(level, test);
                    if ignite > 0 {
                        let mut odds = (ignite + 40 + difficulty * 7) / (age + 30);
                        if burnout {
                            odds /= 2;
                        }
                        if odds > 0 && level.next_int(rate) <= odds && !near_rain(level, test) {
                            let spread_age = 15.min(age + level.next_int(5) / 4);
                            if ignite_from(level, test, pos) {
                                continue;
                            }
                            let s = state_with_age(level, test, spread_age);
                            crate::plugin::spread_if(level, test, pos, s, 3);
                        }
                    }
                }
            }
        }
    }
}

fn schedule_self_for(level: &mut dyn Level, state: u32, pos: Pos, delay: i32) {
    level.schedule_tick(pos, bid(state), delay, 0);
}

fn infiniburn_tag(level: &dyn Level) -> &'static str {
    level
        .dim_type()
        .json
        .get("infiniburn")
        .and_then(serde_json::Value::as_str)
        .map_or("minecraft:infiniburn_overworld", |t| {
            t.trim_start_matches('#')
        })
}

impl Behaviour for SoulFire {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, _default: u32) -> Option<u32> {
        Some(fire_state(level, ctx.pos))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _neighbor_pos: Pos,
        _neighbor: u32,
    ) -> u32 {
        if survives(level, state, pos) {
            default_of("minecraft:soul_fire")
        } else {
            air()
        }
    }

    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        survives(level, state, pos)
    }

    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, old: u32, _moved: bool) {
        place_check(level, state, pos, old);
    }

    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        _player: i32,
        _creative: bool,
    ) {
        level.level_event(1009, pos, 0);
    }
}

fn lava_flammable(level: &dyn Level, pos: Pos) -> bool {
    level.is_loaded(pos) && ignited_by_lava(level.block(pos))
}

/// Random tick of a lava block.
pub(crate) fn lava_random_tick(level: &mut dyn Level, pos: Pos) {
    if !spread_allowed(level, pos) {
        return;
    }
    let passes = level.next_int(3);
    if passes > 0 {
        let mut test = pos;
        for _ in 0..passes {
            let dx = level.next_int(3) - 1;
            let dz = level.next_int(3) - 1;
            test = [test[0] + dx, test[1] + 1, test[2] + dz];
            if !level.is_loaded(test) {
                return;
            }
            let s = level.block(test);
            if is_air(s) {
                if Dir::ALL
                    .into_iter()
                    .any(|d| lava_flammable(level, offset(test, d)))
                {
                    if ignite_from(level, test, pos) {
                        continue;
                    }
                    let f = fire_state(level, test);
                    crate::update::set_block(level, test, f, 3);
                    return;
                }
            } else if in_tag(s, "minecraft:blocks_lava_fire_spread") {
                return;
            }
        }
    } else {
        for _ in 0..3 {
            let dx = level.next_int(3) - 1;
            let dz = level.next_int(3) - 1;
            let test = [pos[0] + dx, pos[1], pos[2] + dz];
            if !level.is_loaded(test) {
                return;
            }
            if is_air(level.block(above(test))) && lava_flammable(level, test) {
                if ignite_from(level, above(test), pos) {
                    continue;
                }
                let f = fire_state(level, test);
                crate::update::set_block(level, above(test), f, 3);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ticking::testlevel::TestLevel;

    fn light(lvl: &mut TestLevel, pos: Pos) {
        let f = fire_state(lvl, pos);
        crate::update::set_block(lvl, pos, f, 3);
    }

    #[test]
    fn fire_burns_planks() {
        let mut lvl = TestLevel::new();
        lvl.put([0, 1, 0], "oak_planks");
        light(&mut lvl, [0, 2, 0]);
        lvl.run(3000);
        assert!(!state::is(lvl.block([0, 1, 0]), "minecraft:oak_planks"));
    }

    #[test]
    fn fire_on_stone_burns_out() {
        let mut lvl = TestLevel::new();
        light(&mut lvl, [0, 1, 0]);
        assert!(is_fire(lvl.block([0, 1, 0])));
        lvl.run(3000);
        assert!(is_air(lvl.block([0, 1, 0])));
    }

    #[test]
    fn soul_fire_base() {
        let mut lvl = TestLevel::new();
        lvl.put([0, 0, 0], "soul_sand");
        assert!(state::is(
            fire_state(&lvl, [0, 1, 0]),
            "minecraft:soul_fire"
        ));
        assert!(is_fire(fire_state(&lvl, [5, 1, 0])));
        assert!(can_be_placed_at(&lvl, [0, 1, 0]));
    }

    #[test]
    fn side_flags() {
        let mut lvl = TestLevel::new();
        lvl.put([0, 5, 0], "oak_planks");
        let s = fire_state(&lvl, [1, 5, 0]);
        assert!(flag(s, "west") && !flag(s, "east"));
    }

    #[test]
    fn rain_extinguishes() {
        let mut lvl = TestLevel::new();
        lvl.put([1, 1, 0], "oak_planks");
        lvl.raining = true;
        light(&mut lvl, [0, 1, 0]);
        lvl.run(400);
        assert!(is_air(lvl.block([0, 1, 0])));
    }

    #[test]
    fn lava_ignites_planks() {
        let mut lvl = TestLevel::new();
        lvl.put([0, 1, 0], "lava");
        lvl.put([1, 1, 0], "oak_planks");
        for _ in 0..600 {
            lvl.random_tick([0, 1, 0]);
        }
        assert!(is_fire(lvl.block([1, 2, 0])));
    }

    #[test]
    fn odds() {
        let planks = default_of("minecraft:oak_planks");
        assert_eq!((ignite_odds(planks), burn_odds(planks)), (5, 20));
        let wool = default_of("minecraft:red_wool_stairs");
        assert!(is_flammable(wool));
        assert!(!is_flammable(default_of("minecraft:stone")));
        assert!(ignited_by_lava(default_of("minecraft:oak_log")));
        assert!(!ignited_by_lava(default_of("minecraft:dandelion")));
    }
}
