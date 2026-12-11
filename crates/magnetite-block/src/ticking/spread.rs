// Spreading and decaying blocks, grass, leaves, farmland, snow and ice.

#[path = "spread_copper.rs"]
mod spread_copper;
#[path = "spread_drip.rs"]
mod spread_drip;
#[path = "spread_eggs_amethyst.rs"]
mod spread_eggs_amethyst;
#[cfg(test)]
#[path = "spread_tests.rs"]
mod tests;

use super::fluid::fluid_of;
use super::util::{above, below, bid, drop_resources, full_collision, in_tag, set, shift};

use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::{self, default_of, flag, int, is_air, with_flag, with_int};
use crate::update::set_block;
use magnetite_data::blocks::{collision_boxes, is_solid};
use magnetite_data::light;
use std::collections::HashMap;

pub(crate) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    match short {
        "grass_block" | "mycelium" => Some(&SPREADING),
        "crimson_nylium" | "warped_nylium" => Some(&NYLIUM),
        "farmland" => Some(&FARMLAND),
        "dirt_path" => Some(&PATH),
        "snow" => Some(&SNOW),
        "ice" => Some(&ICE),
        "frosted_ice" => Some(&FROSTED),
        s if s.ends_with("_leaves") => Some(&LEAVES),
        _ => spread_eggs_amethyst::lookup(short)
            .or_else(|| spread_copper::lookup(short))
            .or_else(|| spread_drip::lookup(short)),
    }
}

/// Bone meal on a block handled here, none when the block is not handled here.
pub(crate) fn bonemeal(level: &mut dyn Level, pos: Pos, state: u32) -> Option<bool> {
    let n = state::name(state);
    let n = n.strip_prefix("minecraft:").unwrap_or(n);
    let above_pos = above(pos);
    match n {
        "grass_block" => {
            let valid = is_air(level.block(above_pos)) && inside_height(level, above_pos[1]);
            if valid {
                grass_bonemeal(level, pos, state);
            }
            Some(valid)
        }
        "crimson_nylium" | "warped_nylium" => {
            let valid = is_air(level.block(above_pos)) && inside_height(level, above_pos[1]);
            if valid {
                level.place_feature("minecraft:nylium_bonemeal", above_pos);
            }
            Some(valid)
        }
        "netherrack" => Some(netherrack_bonemeal(level, pos)),
        "moss_block" | "pale_moss_block" => {
            let valid = is_air(level.block(above_pos));
            if valid {
                let id = if n == "moss_block" {
                    "minecraft:moss_patch_bonemeal"
                } else {
                    "minecraft:pale_moss_patch_bonemeal"
                };
                level.place_feature(id, above_pos);
            }
            Some(valid)
        }
        "rooted_dirt" => {
            let below_pos = below(pos);
            let valid = is_air(level.block(below_pos)) && inside_height(level, below_pos[1]);
            if valid {
                set(level, below_pos, crate::dflt!("minecraft:hanging_roots"));
            }
            Some(valid)
        }
        _ => spread_eggs_amethyst::bonemeal(level, pos, state, n),
    }
}

// True when the height is inside the world.
fn inside_height(level: &dyn Level, y: i32) -> bool {
    level.in_build_height(y)
}

fn is_water(state: u32) -> bool {
    fluid_of(state).is_some_and(|f| f.is_water())
}

// Water source as the vanilla water fluid object.
fn is_water_source(state: u32) -> bool {
    fluid_of(state).is_some_and(|f| f.is_water() && f.source)
}

// Removes a block and leaves its fluid, like removeBlock.
fn remove_block(level: &mut dyn Level, pos: Pos) {
    let rest = fluid_of(level.block(pos)).map_or(0, |f| f.legacy_block());
    set(level, pos, rest);
}

// Dampening of the top face of a block into the state above, like getLightDampeningInto.
fn dampening_into(src: u32, dst: u32) -> i32 {
    let d = light::dampening(dst) as i32;
    if light::empty_shape(src) && light::empty_shape(dst) {
        return d;
    }
    if light::faces_occlude(light::faces(src)[1], light::faces(dst)[0]) {
        15
    } else {
        d
    }
}

// Block light at a position, exact when it is at least fifteen minus the budget.
fn block_light(level: &dyn Level, pos: Pos, budget: i32) -> i32 {
    let mut dist: HashMap<Pos, i32> = HashMap::new();
    let mut buckets: Vec<Vec<Pos>> = vec![Vec::new(); budget as usize + 1];
    dist.insert(pos, 0);
    buckets[0].push(pos);
    let mut best = 0;
    for c in 0..=budget {
        let mut i = 0;
        while i < buckets[c as usize].len() {
            let p = buckets[c as usize][i];
            i += 1;
            if dist.get(&p) != Some(&c) {
                continue;
            }
            let s = level.block(p);
            best = best.max(light::emission(s) as i32 - c);
            let nc = c + (light::dampening(s) as i32).max(1);
            if nc > budget {
                continue;
            }
            for d in Dir::ALL {
                let q = offset(p, d);
                if dist.get(&q).is_none_or(|&o| o > nc) {
                    dist.insert(q, nc);
                    buckets[nc as usize].push(q);
                }
            }
        }
    }
    best.clamp(0, 15)
}

// True when the dimension evaporates water.
fn evaporates(level: &dyn Level) -> bool {
    level
        .dim_type()
        .attribute_flag("minecraft:gameplay/water_evaporates", false)
}

// Turns a block into another with neighbour updates, entities are not pushed up.
fn replace_with(level: &mut dyn Level, pos: Pos, name: &str) {
    set(level, pos, default_of(name));
}

fn item_is(ctx: &PlaceContext, name: &str) -> bool {
    magnetite_data::registries::ITEM.name(ctx.item.item as u32) == Some(name)
}

// Grass and mycelium.

struct Spreading;
static SPREADING: Spreading = Spreading;

fn snowy_above(above_state: u32) -> bool {
    in_tag(above_state, "minecraft:snow")
}

fn can_stay_alive(level: &dyn Level, state: u32, pos: Pos) -> bool {
    let a = level.block(above(pos));
    if state::is(a, "snow") && int(a, "layers") == 1 {
        return true;
    }
    if fluid_of(a).is_some_and(|f| f.amount >= 8) {
        return false;
    }
    dampening_into(state, a) < 15
}

fn can_propagate(level: &dyn Level, state: u32, pos: Pos) -> bool {
    can_stay_alive(level, state, pos) && !is_water(level.block(above(pos)))
}

impl Behaviour for Spreading {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let a = level.block(above(ctx.pos));
        Some(with_flag(default, "snowy", snowy_above(a)))
    }

    fn update_shape(
        &self,
        _level: &mut dyn Level,
        state: u32,
        _pos: Pos,
        dir: Dir,
        _neighbor_pos: Pos,
        neighbor: u32,
    ) -> u32 {
        if dir == Dir::Up {
            with_flag(state, "snowy", snowy_above(neighbor))
        } else {
            state
        }
    }

    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if !can_stay_alive(level, state, pos) {
            // Like Paper, the block fade event may keep the grass.
            let dirt = default_of("minecraft:dirt");
            crate::plugin::set_if(
                level,
                crate::plugin::kinds::BLOCK_FADE,
                pos,
                dirt,
                flags::ALL,
            );
            return;
        }
        if level.raw_brightness(above(pos)) >= 9 {
            let own = state::default_state(state);
            let dirt = crate::bkid!("minecraft:dirt");
            for _ in 0..4 {
                let dx = level.next_int(3) - 1;
                let dy = level.next_int(5) - 3;
                let dz = level.next_int(3) - 1;
                let test = shift(pos, [dx, dy, dz]);
                if bid(level.block(test)) == dirt && can_propagate(level, own, test) {
                    let snowy = snowy_above(level.block(above(test)));
                    let grown = with_flag(own, "snowy", snowy);
                    crate::plugin::spread_if(level, test, pos, grown, flags::ALL);
                }
            }
        }
    }
}

fn grass_bonemeal(level: &mut dyn Level, pos: Pos, state: u32) {
    let start = above(pos);
    'attempt: for attempt in 0..128 {
        let mut test = start;
        for _ in 0..attempt / 16 {
            let dx = level.next_int(3) - 1;
            let a = level.next_int(3) - 1;
            let b = level.next_int(3);
            let dy = a * b / 2;
            let dz = level.next_int(3) - 1;
            test = shift(test, [dx, dy, dz]);
            let ground = level.block(below(test));
            if state::block_id(ground) != state::block_id(state)
                || full_collision(level.block(test))
            {
                continue 'attempt;
            }
        }
        grass_effect(level, test);
    }
}

fn grass_effect(level: &mut dyn Level, test: Pos) {
    let grass = crate::dflt!("minecraft:short_grass");
    let ts = level.block(test);
    if state::block_id(ts) == state::block_id(grass) && level.next_float() < 0.1 {
        super::plants::bonemeal(level, test, ts);
    }
    if is_air(ts) && inside_height(level, test[1]) {
        if level.next_float() < 0.125 {
            let feature = level
                .flower_feature(test)
                .unwrap_or_else(|| "minecraft:flower_default".to_owned());
            level.place_feature(&feature, test);
        } else if crate::behaviour(grass).can_survive(level, grass, test) {
            set_block(level, test, grass, flags::CLIENTS);
        }
    }
}

fn netherrack_bonemeal(level: &mut dyn Level, pos: Pos) -> bool {
    if !light::propagates_skylight_down(level.block(above(pos))) {
        return false;
    }
    let (mut blue, mut red) = (false, false);
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                let s = level.block(shift(pos, [dx, dy, dz]));
                if in_tag(s, "minecraft:nylium") {
                    blue |= state::is(s, "warped_nylium");
                    red |= state::is(s, "crimson_nylium");
                }
            }
        }
    }
    if !blue && !red {
        return false;
    }
    if blue && red {
        let warped = level.next_int(2) != 0;
        replace_with(
            level,
            pos,
            if warped {
                "minecraft:warped_nylium"
            } else {
                "minecraft:crimson_nylium"
            },
        );
    } else if blue {
        replace_with(level, pos, "minecraft:warped_nylium");
    } else if red {
        replace_with(level, pos, "minecraft:crimson_nylium");
    }
    true
}

// Nylium.

struct Nylium;
static NYLIUM: Nylium = Nylium;

impl Behaviour for Nylium {
    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let a = level.block(above(pos));
        if dampening_into(state, a) >= 15 {
            let rack = default_of("minecraft:netherrack");
            crate::plugin::set_if(
                level,
                crate::plugin::kinds::BLOCK_FADE,
                pos,
                rack,
                flags::ALL,
            );
        }
    }
}

// Leaves.

struct Leaves;
static LEAVES: Leaves = Leaves;

fn distance_at(state: u32) -> i32 {
    if in_tag(state, "minecraft:prevents_nearby_leaf_decay") {
        0
    } else if state::has(state, "distance") {
        int(state, "distance")
    } else {
        7
    }
}

fn update_distance(level: &dyn Level, state: u32, pos: Pos) -> u32 {
    let mut d = 7;
    for dir in Dir::ALL {
        d = d.min(distance_at(level.block(offset(pos, dir))) + 1);
        if d == 1 {
            break;
        }
    }
    with_int(state, "distance", d)
}

impl Behaviour for Leaves {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let water = is_water_source(level.block(ctx.pos));
        let s = with_flag(with_flag(default, "persistent", true), "waterlogged", water);
        Some(update_distance(level, s, ctx.pos))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _neighbor_pos: Pos,
        neighbor: u32,
    ) -> u32 {
        super::fluid::on_shape_update(level, pos, state);
        let d = distance_at(neighbor) + 1;
        if d != 1 || int(state, "distance") != d {
            level.schedule_tick(pos, bid(state), 1, 0);
        }
        state
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let new = update_distance(level, state, pos);
        set(level, pos, new);
    }

    fn is_randomly_ticking(&self, state: u32) -> bool {
        int(state, "distance") == 7 && !flag(state, "persistent")
    }

    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if !flag(state, "persistent")
            && int(state, "distance") == 7
            && !level.plugin_event(46, pos, pos)
        {
            drop_resources(level, pos, state);
            remove_block(level, pos);
        }
    }
}

// Farmland.

struct Farmland;
static FARMLAND: Farmland = Farmland;

fn maintains_farmland(level: &dyn Level, pos: Pos) -> bool {
    in_tag(level.block(above(pos)), "minecraft:maintains_farmland")
}

fn farmland_survives(level: &dyn Level, pos: Pos) -> bool {
    !is_solid(level.block(above(pos))) || maintains_farmland(level, pos)
}

fn near_water(level: &dyn Level, pos: Pos) -> bool {
    for dx in -4..=4 {
        for dz in -4..=4 {
            for dy in 0..=1 {
                if is_water(level.block(shift(pos, [dx, dy, dz]))) {
                    return true;
                }
            }
        }
    }
    false
}

/// Turns farmland into dirt and lifts what stands in it, like vanilla turnToBaseBlock.
pub(crate) fn turn_to_dirt(level: &mut dyn Level, pos: Pos) {
    let old = level.block(pos);
    replace_with(level, pos, "minecraft:dirt");
    let dirt = level.block(pos);
    level.push_entities_up(pos, old, dirt);
    crate::game_event(level, crate::GameEvent::BlockChange, pos, None, Some(dirt));
}

/// Tramples farmland after a fall when the roll is below the fall distance minus one half.
pub(crate) fn fall_on_farmland(
    level: &mut dyn Level,
    pos: Pos,
    fall_distance: f64,
    random_roll: f32,
    by: Option<&crate::level::EntityRef>,
) -> bool {
    if state::is(level.block(pos), "farmland") && (random_roll as f64) < fall_distance - 0.5 {
        // Like Paper, the entity must be allowed to turn the farmland into dirt.
        if let Some(e) =
            by.filter(|_| crate::plugin::listening(crate::plugin::kinds::ENTITY_CHANGE_BLOCK))
        {
            let who = crate::plugin::Who {
                id: e.id,
                kind: &e.kind,
                pos: e.pos,
            };
            if crate::plugin::entity_change_block(who, pos, crate::dflt!("minecraft:dirt")) {
                return false;
            }
        }
        turn_to_dirt(level, pos);
        return true;
    }
    false
}

impl Behaviour for Farmland {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(if farmland_survives(level, ctx.pos) {
            default
        } else {
            crate::dflt!("minecraft:dirt")
        })
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _neighbor_pos: Pos,
        _neighbor: u32,
    ) -> u32 {
        if dir == Dir::Up && !farmland_survives(level, pos) {
            level.schedule_tick(pos, bid(state), 1, 0);
        }
        state
    }

    fn can_survive(&self, level: &dyn Level, _state: u32, pos: Pos) -> bool {
        farmland_survives(level, pos)
    }

    fn tick(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        if !farmland_survives(level, pos) {
            turn_to_dirt(level, pos);
        }
    }

    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let moisture = int(state, "moisture");
        let moist = crate::plugin::kinds::MOISTURE_CHANGE;
        if !near_water(level, pos) && !level.is_raining_at(above(pos)) {
            if moisture > 0 {
                let drier = with_int(state, "moisture", moisture - 1);
                crate::plugin::set_if(level, moist, pos, drier, flags::CLIENTS);
            } else if !maintains_farmland(level, pos) {
                // Like Paper, the block fade event may keep dry farmland.
                let dirt = default_of("minecraft:dirt");
                if crate::plugin::change(crate::plugin::kinds::BLOCK_FADE, pos, dirt).is_some() {
                    turn_to_dirt(level, pos);
                }
            }
        } else if moisture < 7 {
            let wet = with_int(state, "moisture", 7);
            crate::plugin::set_if(level, moist, pos, wet, flags::CLIENTS);
        }
    }
}

// Dirt path.

struct Path;
static PATH: Path = Path;

fn path_survives(level: &dyn Level, pos: Pos) -> bool {
    let a = level.block(above(pos));
    !is_solid(a) || super::util::in_tag(a, "minecraft:fence_gates")
}

impl Behaviour for Path {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(if path_survives(level, ctx.pos) {
            default
        } else {
            crate::dflt!("minecraft:dirt")
        })
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _neighbor_pos: Pos,
        _neighbor: u32,
    ) -> u32 {
        if dir == Dir::Up && !path_survives(level, pos) {
            level.schedule_tick(pos, bid(state), 1, 0);
        }
        state
    }

    fn can_survive(&self, level: &dyn Level, _state: u32, pos: Pos) -> bool {
        path_survives(level, pos)
    }

    fn tick(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        turn_to_dirt(level, pos);
    }
}

// Snow layers.

struct Snow;
static SNOW: Snow = Snow;

// True when the collision shape covers a whole face.
fn full_face(state: u32, dir: Dir) -> bool {
    collision_boxes(state).iter().any(|b| {
        let (x, y, z) = (
            b[0] <= 0.0 && b[3] >= 1.0,
            b[1] <= 0.0 && b[4] >= 1.0,
            b[2] <= 0.0 && b[5] >= 1.0,
        );
        match dir {
            Dir::Down => x && z && b[1] <= 0.0,
            Dir::Up => x && z && b[4] >= 1.0,
            Dir::North => x && y && b[2] <= 0.0,
            Dir::South => x && y && b[5] >= 1.0,
            Dir::West => y && z && b[0] <= 0.0,
            Dir::East => y && z && b[3] >= 1.0,
        }
    })
}

fn snow_survives(level: &dyn Level, pos: Pos) -> bool {
    let b = level.block(below(pos));
    if in_tag(b, "minecraft:cannot_support_snow_layer") {
        return false;
    }
    if in_tag(b, "minecraft:support_override_snow_layer") {
        return true;
    }
    full_face(b, Dir::Up) || (state::is(b, "snow") && int(b, "layers") == 8)
}

impl Behaviour for Snow {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let s = level.block(ctx.pos);
        if state::is(s, "snow") {
            return Some(with_int(s, "layers", (int(s, "layers") + 1).min(8)));
        }
        Some(default)
    }

    fn can_be_replaced(&self, state: u32, ctx: &PlaceContext) -> bool {
        let layers = int(state, "layers");
        if !item_is(ctx, "minecraft:snow") || layers >= 8 {
            layers == 1
        } else if ctx.replacing_clicked {
            ctx.face == Dir::Up
        } else {
            true
        }
    }

    fn can_survive(&self, level: &dyn Level, _state: u32, pos: Pos) -> bool {
        snow_survives(level, pos)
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
        if snow_survives(level, pos) { state } else { 0 }
    }

    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if block_light(level, pos, 4) > 11 {
            if crate::plugin::change(crate::plugin::kinds::BLOCK_FADE, pos, 0).is_none() {
                return;
            }
            drop_resources(level, pos, state);
            remove_block(level, pos);
            crate::game_event(
                level,
                crate::GameEvent::BlockDestroy,
                pos,
                None,
                Some(state),
            );
        }
    }
}

// Ice and frosted ice.

struct Ice;
static ICE: Ice = Ice;

// Melts an ice block, like IceBlock.melt.
fn melt(level: &mut dyn Level, pos: Pos) {
    let into = if evaporates(level) {
        0
    } else {
        crate::dflt!("minecraft:water")
    };
    // Like Paper, the block fade event may keep the ice.
    if crate::plugin::change(crate::plugin::kinds::BLOCK_FADE, pos, into).is_none() {
        return;
    }
    if evaporates(level) {
        remove_block(level, pos);
    } else {
        let ice = level.block(pos);
        let water = crate::dflt!("minecraft:water");
        set(level, pos, water);
        crate::update::neighbor_changed(level, pos, bid(water));
        crate::game_event(level, crate::GameEvent::BlockDestroy, pos, None, Some(ice));
    }
}

impl Behaviour for Ice {
    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if block_light(level, pos, 5) > 11 - light::dampening(state) as i32 {
            melt(level, pos);
        }
    }
}

struct Frosted;
static FROSTED: Frosted = Frosted;

// True when fewer than the limit of the six neighbours are frosted ice.
fn fewer_neighbours(level: &dyn Level, pos: Pos, limit: i32) -> bool {
    let id = bid(crate::dflt!("minecraft:frosted_ice"));
    let n = Dir::ALL
        .into_iter()
        .filter(|&d| bid(level.block(offset(pos, d))) == id)
        .count() as i32;
    n < limit
}

// Ages a frosted ice block, true when it melted.
fn slightly_melt(level: &mut dyn Level, state: u32, pos: Pos) -> bool {
    let age = int(state, "age");
    if age < 3 {
        set_block(level, pos, with_int(state, "age", age + 1), flags::CLIENTS);
        false
    } else {
        melt(level, pos);
        true
    }
}

// Random delay between the bounds, like Mth.nextInt.
fn next_between(level: &mut dyn Level, min: i32, max: i32) -> i32 {
    min + level.next_int(max - min + 1)
}

impl Behaviour for Frosted {
    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, _old: u32, _moved: bool) {
        let delay = next_between(level, 60, 120);
        level.schedule_tick(pos, bid(state), delay, 0);
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let id = bid(state);
        if level.next_int(3) == 0 || fewer_neighbours(level, pos, 4) {
            let brightness = if level.dimension() == "minecraft:the_end" {
                block_light(level, pos, 8)
            } else {
                level.raw_brightness(pos)
            };
            let threshold = 11 - int(state, "age") - light::dampening(state) as i32;
            if brightness > threshold && slightly_melt(level, state, pos) {
                for dir in Dir::ALL {
                    let np = offset(pos, dir);
                    let ns = level.block(np);
                    if bid(ns) == id && !slightly_melt(level, ns, np) {
                        let delay = next_between(level, 20, 40);
                        level.schedule_tick(np, id, delay, 0);
                    }
                }
                return;
            }
        }
        let delay = next_between(level, 20, 40);
        level.schedule_tick(pos, id, delay, 0);
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        source: u32,
        _moved: bool,
    ) {
        if source == bid(state) && fewer_neighbours(level, pos, 2) {
            melt(level, pos);
        }
    }
}
