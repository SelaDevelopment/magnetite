// Eggs, frogspawn, amethyst and the pale moss carpet.

use super::{full_face, is_water_source, remove_block};
use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, EntityRef, Level, Pos, center, flags, offset};
use crate::plugin::kinds;
use crate::state::{self, flag, int, is_air, with, with_flag, with_int};
use crate::ticking::fluid::{fluid_at, fluid_of};
use crate::ticking::util::{above, below, bid, in_tag, set};
use crate::update::{destroy_block, set_block};
use magnetite_entity::birth::{SpawnReason, spawn_reason};
use magnetite_nbt::{Compound, Tag};

pub(super) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    match short {
        "turtle_egg" => Some(&TURTLE),
        "sniffer_egg" => Some(&SNIFFER),
        "frogspawn" => Some(&FROGSPAWN),
        "amethyst_block" => Some(&AMETHYST),
        "budding_amethyst" => Some(&BUDDING),
        "amethyst_cluster"
        | "small_amethyst_bud"
        | "medium_amethyst_bud"
        | "large_amethyst_bud"
        | "ice_crystal" => Some(&CLUSTER),
        "pale_moss_carpet" => Some(&CARPET),
        _ => None,
    }
}

pub(super) fn bonemeal(level: &mut dyn Level, pos: Pos, state: u32, name: &str) -> Option<bool> {
    if name != "pale_moss_carpet" {
        return None;
    }
    if !flag(state, "bottom") {
        return Some(false);
    }
    let topper = topper(level, pos, true);
    if topper == 0 {
        return Some(false);
    }
    set(level, above(pos), topper);
    Some(true)
}

fn play(level: &mut dyn Level, pos: Pos, sound: &str) {
    let pitch = 0.9 + level.next_float() * 0.2;
    level.sound(center(pos), sound, 0.7, pitch);
}

// Default replacement rule of a block.
fn default_replaceable(state: u32, ctx: &PlaceContext) -> bool {
    state::is_replaceable(state)
        && (ctx.item.count <= 0
            || magnetite_data::block_data::item(state)
                != magnetite_data::registries::ITEM.name(ctx.item.item as u32))
}

fn item_is(ctx: &PlaceContext, name: &str) -> bool {
    magnetite_data::registries::ITEM.name(ctx.item.item as u32) == Some(name)
}

fn baby(age: i32) -> Compound {
    let mut c = Compound::new();
    c.insert("Age".into(), Tag::Int(age));
    c
}

// Turtle egg.

struct TurtleEgg;
static TURTLE: TurtleEgg = TurtleEgg;

// Hatch chance per random tick.
fn turtle_chance(level: &dyn Level, pos: Pos) -> f32 {
    const CHANCE: &str = "minecraft:gameplay/turtle_egg_hatch_chance";
    // A level without its rules only knows the time of day.
    let by_time = || match level.day_time().rem_euclid(24000) {
        21062..21905 => 1.0,
        _ => 0.002,
    };
    let chance = level.attribute_number(CHANCE, center(pos));
    chance.unwrap_or_else(by_time)
}

fn on_sand(level: &dyn Level, pos: Pos) -> bool {
    in_tag(level.block(below(pos)), "minecraft:sand")
}

/// An entity stands or lands on turtle eggs. One of them breaks with the odds of one in a number.
pub fn tread_on_eggs(level: &mut dyn Level, pos: Pos, by: &EntityRef, odds: i32) {
    let s = level.block(pos);
    if !state::is(s, "turtle_egg") || level.next_int(odds) != 0 || crate::plugin::trigger(by, pos) {
        return;
    }
    fewer_eggs(level, pos, s);
}

/// One egg of a mined or trampled clutch breaks.
pub fn fewer_eggs(level: &mut dyn Level, pos: Pos, s: u32) {
    if !state::is(s, "turtle_egg") {
        return;
    }
    let pitch = 0.9 + level.next_float() * 0.2;
    level.sound(center(pos), "minecraft:entity.turtle.egg_break", 0.7, pitch);
    let eggs = int(s, "eggs");
    if eggs <= 1 {
        destroy_block(level, pos, false, flags::LIMIT);
    } else {
        set_block(level, pos, with_int(s, "eggs", eggs - 1), flags::CLIENTS);
        crate::game_event(level, crate::GameEvent::BlockDestroy, pos, None, Some(s));
        level.level_event(2001, pos, s as i32);
    }
}

impl Behaviour for TurtleEgg {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let s = level.block(ctx.pos);
        if state::is(s, "turtle_egg") {
            return Some(with_int(s, "eggs", (int(s, "eggs") + 1).min(4)));
        }
        Some(default)
    }

    fn can_be_replaced(&self, state: u32, ctx: &PlaceContext) -> bool {
        if !ctx.sneaking && item_is(ctx, "minecraft:turtle_egg") && int(state, "eggs") < 4 {
            return true;
        }
        default_replaceable(state, ctx)
    }

    fn on_place(&self, level: &mut dyn Level, _state: u32, pos: Pos, _old: u32, _moved: bool) {
        if on_sand(level, pos) {
            level.level_event(2012, pos, 15);
        }
    }

    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let chance = turtle_chance(level, pos);
        if !(chance > 0.0 && level.next_float() < chance && on_sand(level, pos)) {
            return;
        }
        let hatch = int(state, "hatch");
        // A crack is a grow event and a hatch a fade event.
        if hatch < 2 {
            let cracked = with_int(state, "hatch", hatch + 1);
            let Some(cracked) = crate::plugin::change(kinds::BLOCK_GROW, pos, cracked) else {
                return;
            };
            play(level, pos, "minecraft:entity.turtle.egg_crack");
            set_block(level, pos, cracked, flags::CLIENTS);
            crate::game_event(level, crate::GameEvent::BlockChange, pos, None, Some(state));
        } else {
            if crate::plugin::change(kinds::BLOCK_FADE, pos, 0).is_none() {
                return;
            }
            play(level, pos, "minecraft:entity.turtle.egg_hatch");
            remove_block(level, pos);
            crate::game_event(
                level,
                crate::GameEvent::BlockDestroy,
                pos,
                None,
                Some(state),
            );
            for i in 0..int(state, "eggs") {
                level.level_event(2001, pos, state as i32);
                let at = [
                    pos[0] as f64 + 0.3 + i as f64 * 0.2,
                    pos[1] as f64,
                    pos[2] as f64 + 0.3,
                ];
                let mut data = baby(-24000);
                data.insert("home_pos".into(), Tag::IntArray(pos.to_vec()));
                data.insert("Rotation".into(), facing_list(0.0));
                spawn_reason(&mut data, SpawnReason::Egg);
                level.spawn_entity("minecraft:turtle", at, data);
            }
        }
    }
}

// Saved rotation of a hatched animal.
fn facing_list(yaw: f32) -> Tag {
    Tag::List(vec![Tag::Float(yaw), Tag::Float(0.0)])
}

// Sniffer egg.

struct SnifferEgg;
static SNIFFER: SnifferEgg = SnifferEgg;

// Schedules the next crack of a sniffer egg.
fn sniffer_reschedule(level: &mut dyn Level, state: u32, pos: Pos) {
    let boosted = in_tag(level.block(below(pos)), "minecraft:sniffer_egg_hatch_boost");
    let time = if boosted { 12000 } else { 24000 };
    let delay = time / 3 + level.next_int(300);
    level.schedule_tick(pos, bid(state), delay, 0);
}

impl Behaviour for SnifferEgg {
    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, _old: u32, _moved: bool) {
        let boosted = in_tag(level.block(below(pos)), "minecraft:sniffer_egg_hatch_boost");
        if boosted {
            level.level_event(3009, pos, 0);
        }
        let time = if boosted { 12000 } else { 24000 };
        crate::game_event(level, crate::GameEvent::BlockPlace, pos, None, Some(state));
        let delay = time / 3 + level.next_int(300);
        level.schedule_tick(pos, bid(state), delay, 0);
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let hatch = int(state, "hatch");
        // A cancelled crack or hatch tries again after a new delay.
        if hatch < 2 {
            let cracked = with_int(state, "hatch", hatch + 1);
            let Some(cracked) = crate::plugin::change(kinds::BLOCK_GROW, pos, cracked) else {
                sniffer_reschedule(level, state, pos);
                return;
            };
            play(level, pos, "block.sniffer_egg.crack");
            set_block(level, pos, cracked, flags::CLIENTS);
        } else {
            if crate::plugin::change(kinds::BLOCK_FADE, pos, 0).is_none() {
                sniffer_reschedule(level, state, pos);
                return;
            }
            play(level, pos, "block.sniffer_egg.hatch");
            crate::update::destroy_block(level, pos, false, flags::LIMIT);
            let mut data = baby(-48000);
            let yaw = level.next_float() * 360.0;
            let yaw = if yaw >= 180.0 { yaw - 360.0 } else { yaw };
            data.insert("Rotation".into(), facing_list(yaw));
            spawn_reason(&mut data, SpawnReason::Egg);
            level.spawn_entity("minecraft:sniffer", center(pos), data);
        }
    }
}

// Frogspawn.

struct Frogspawn;
static FROGSPAWN: Frogspawn = Frogspawn;

fn frogspawn_survives(level: &dyn Level, pos: Pos) -> bool {
    let b = below(pos);
    let s = level.block(b);
    (is_water_source(s) || in_tag(s, "minecraft:supports_frogspawn"))
        && fluid_at(level, above(b)).is_none()
}

impl Behaviour for Frogspawn {
    fn can_survive(&self, level: &dyn Level, _state: u32, pos: Pos) -> bool {
        frogspawn_survives(level, pos)
    }

    fn on_place(&self, level: &mut dyn Level, state: u32, pos: Pos, _old: u32, _moved: bool) {
        let delay = 3600 + level.next_int(12000 - 3600);
        level.schedule_tick(pos, bid(state), delay, 0);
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
        if frogspawn_survives(level, pos) {
            state
        } else {
            0
        }
    }

    fn tick(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        let survives = frogspawn_survives(level, pos);
        if survives && !crate::plugin::fades(pos, 0) {
            return;
        }
        crate::update::destroy_block(level, pos, false, flags::LIMIT);
        if !survives {
            return;
        }
        level.sound(center(pos), "minecraft:block.frogspawn.hatch", 1.0, 1.0);
        for _ in 0..2 + level.next_int(4) {
            let x = pos[0] as f64 + level.next_double().clamp(0.2, 0.8);
            let z = pos[2] as f64 + level.next_double().clamp(0.2, 0.8);
            let yaw = 1 + level.next_int(360);
            let mut data = baby(0);
            data.insert("PersistenceRequired".into(), Tag::Byte(1));
            data.insert(
                "Rotation".into(),
                Tag::List(vec![Tag::Float(yaw as f32), Tag::Float(0.0)]),
            );
            spawn_reason(&mut data, SpawnReason::Egg);
            level.spawn_entity("minecraft:tadpole", [x, pos[1] as f64 - 0.5, z], data);
        }
    }
}

// Amethyst.

struct Amethyst;
static AMETHYST: Amethyst = Amethyst;

impl Behaviour for Amethyst {
    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        _shot: &crate::Shot<'_>,
    ) {
        chime(level, pos);
    }
}

// The sound amethyst makes when shot.
fn chime(level: &mut dyn Level, pos: Pos) {
    let pitch = 0.5 + level.next_float() * 1.2;
    level.sound(
        center(pos),
        "minecraft:block.amethyst_block.chime",
        1.0,
        pitch,
    );
}

struct Budding;
static BUDDING: Budding = Budding;

fn cluster_can_grow_at(state: u32) -> bool {
    is_air(state) || (state::is(state, "water") && fluid_of(state).is_some_and(|f| f.amount >= 8))
}

impl Behaviour for Budding {
    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        _shot: &crate::Shot<'_>,
    ) {
        chime(level, pos);
    }

    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        if level.next_int(5) != 0 {
            return;
        }
        let dir = Dir::ALL[level.next_int(6) as usize];
        let grow = offset(pos, dir);
        let rel = level.block(grow);
        let facing_dir = state::prop(rel, "facing") == Some(dir.name());
        let next = if cluster_can_grow_at(rel) {
            "minecraft:small_amethyst_bud"
        } else if state::is(rel, "small_amethyst_bud") && facing_dir {
            "minecraft:medium_amethyst_bud"
        } else if state::is(rel, "medium_amethyst_bud") && facing_dir {
            "minecraft:large_amethyst_bud"
        } else if state::is(rel, "large_amethyst_bud") && facing_dir {
            "minecraft:amethyst_cluster"
        } else {
            return;
        };
        let s = with(state::default_of(next), "facing", dir.name());
        let s = with_flag(s, "waterlogged", is_water_source(rel));
        // A new bud spreads and an old one grows.
        if cluster_can_grow_at(rel) {
            crate::plugin::spread_if(level, grow, pos, s, flags::ALL);
        } else {
            crate::plugin::set_if(level, kinds::BLOCK_GROW, grow, s, flags::ALL);
        }
    }
}

// Amethyst buds, clusters and ice crystals.
struct Cluster;
static CLUSTER: Cluster = Cluster;

fn facing_of(state: u32) -> Dir {
    state::prop(state, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::Up)
}

fn cluster_survives(level: &dyn Level, state: u32, pos: Pos) -> bool {
    let f = facing_of(state);
    crate::ticking::util::face_sturdy(level.block(offset(pos, f.opposite())), f)
}

impl Behaviour for Cluster {
    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        _shot: &crate::Shot<'_>,
    ) {
        if !state::is(state, "ice_crystal") {
            chime(level, pos);
        }
    }

    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let s = with_flag(
            default,
            "waterlogged",
            is_water_source(level.block(ctx.pos)),
        );
        Some(with(s, "facing", ctx.face.name()))
    }

    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        cluster_survives(level, state, pos)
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
        crate::ticking::fluid::on_shape_update(level, pos, state);
        if dir == facing_of(state).opposite() && !cluster_survives(level, state, pos) {
            0
        } else {
            state
        }
    }
}

// Pale moss carpet.

struct Carpet;
static CARPET: Carpet = Carpet;

fn is_carpet(state: u32) -> bool {
    state::is(state, "pale_moss_carpet")
}

fn has_faces(state: u32) -> bool {
    flag(state, "bottom")
        || Dir::PLANE
            .into_iter()
            .any(|d| state::prop(state, d.name()) != Some("none"))
}

fn can_support_at_face(level: &dyn Level, pos: Pos, dir: Dir) -> bool {
    if dir == Dir::Up {
        return false;
    }
    let n = level.block(offset(pos, dir));
    crate::ticking::util::face_sturdy(n, dir.opposite()) || full_face(n, dir.opposite())
}

fn updated_state(level: &dyn Level, mut state: u32, pos: Pos, create_sides: bool) -> u32 {
    let create_sides = create_sides || flag(state, "bottom");
    for dir in Dir::PLANE {
        let key = dir.name();
        let mut side = if !can_support_at_face(level, pos, dir) {
            "none"
        } else if create_sides {
            "low"
        } else {
            state::prop(state, key).unwrap_or("none")
        };
        if side == "low" {
            let a = level.block(above(pos));
            if is_carpet(a) && state::prop(a, key) != Some("none") && !flag(a, "bottom") {
                side = "tall";
            }
            if !flag(state, "bottom") {
                let b = level.block(below(pos));
                if is_carpet(b) && state::prop(b, key) == Some("none") {
                    side = "none";
                }
            }
        }
        state = with(state, key, side);
    }
    state
}

// The carpet to grow on top.
fn topper(level: &mut dyn Level, pos: Pos, always: bool) -> u32 {
    let ap = above(pos);
    let prev = level.block(ap);
    let carpet = is_carpet(prev);
    if (carpet && flag(prev, "bottom")) || (!carpet && !state::is_replaceable(prev)) {
        return 0;
    }
    let base = with_flag(crate::dflt!("minecraft:pale_moss_carpet"), "bottom", false);
    let mut s = updated_state(level, base, ap, true);
    for dir in Dir::PLANE {
        if state::prop(s, dir.name()) != Some("none") && !(always || level.next_int(2) != 0) {
            s = with(s, dir.name(), "none");
        }
    }
    if has_faces(s) && s != prev { s } else { 0 }
}

fn carpet_survives(level: &dyn Level, state: u32, pos: Pos) -> bool {
    let b = level.block(below(pos));
    if flag(state, "bottom") {
        !is_air(b)
    } else {
        is_carpet(b) && flag(b, "bottom")
    }
}

impl Behaviour for Carpet {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(updated_state(level, default, ctx.pos, true))
    }

    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        carpet_survives(level, state, pos)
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
        if !carpet_survives(level, state, pos) {
            return 0;
        }
        let s = updated_state(level, state, pos, false);
        if has_faces(s) { s } else { 0 }
    }

    fn placed_by(&self, level: &mut dyn Level, _state: u32, pos: Pos, _player: Option<i32>) {
        let t = topper(level, pos, false);
        if t != 0 {
            set(level, above(pos), t);
        }
    }
}
