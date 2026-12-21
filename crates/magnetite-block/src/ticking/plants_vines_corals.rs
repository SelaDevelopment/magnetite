// Vines, lichen, corals, sea pickles, seagrass, dripleaf, moss, hanging plants and flower beds.

use super::{
    Sup, air_at, at, can_attach_face, copy_waterlogged, dn, inside_build, may_place_on,
    place_double, short, shuffle, up, water_at, water_full_at, water_source_at, water_tick,
};
use crate::behaviour::{Behaviour, PlaceContext, behaviour};
use crate::level::{Dir, EntityRef, Level, Pos, flags, offset};
use crate::plugin::kinds::{BLOCK_FADE, BLOCK_GROW};
use crate::plugin::{set_if, spread_if};
use crate::state::{self, default_of, flag, int, is_air, prop, with, with_flag, with_int};
use crate::ticking::util::{
    bid, destroy, face_center_sturdy, face_sturdy, in_tag, pop, set, stack,
};
use crate::update::{destroy_block, set_block};
use magnetite_entity::birth::{SpawnReason, spawn_reason};

// True when the item in hand places the block of this state.
fn same_item(ctx: &PlaceContext, st: u32) -> bool {
    magnetite_data::block_data::item(st)
        == magnetite_data::registries::ITEM.name(ctx.item.item as u32)
}

// The replace rule of a plain block.
fn replace_default(st: u32, ctx: &PlaceContext) -> bool {
    state::is_replaceable(st) && (ctx.item.count <= 0 || !same_item(ctx, st))
}

fn face_of(st: u32, d: Dir) -> bool {
    flag(st, d.name())
}

// Vines.
struct Vine;

const VINE_FACES: [Dir; 5] = [Dir::Up, Dir::North, Dir::East, Dir::South, Dir::West];

fn vine_count(st: u32) -> usize {
    VINE_FACES.iter().filter(|&&d| face_of(st, d)).count()
}

fn vine_acceptable(level: &dyn Level, pos: Pos, towards: Dir) -> bool {
    can_attach_face(level.block(pos), towards)
}

fn vine_can_support(level: &dyn Level, pos: Pos, d: Dir) -> bool {
    if d == Dir::Down {
        return false;
    }
    if vine_acceptable(level, offset(pos, d), d) {
        return true;
    }
    if !d.is_horizontal() {
        return false;
    }
    let above = level.block(up(pos));
    state::is(above, "vine") && face_of(above, d)
}

fn vine_updated(st: u32, level: &dyn Level, pos: Pos) -> u32 {
    let mut s = st;
    if face_of(s, Dir::Up) {
        s = with_flag(s, "up", vine_acceptable(level, up(pos), Dir::Down));
    }
    for d in Dir::PLANE {
        if face_of(s, d) {
            let can = vine_can_support(level, pos, d) || {
                let above = level.block(up(pos));
                state::is(above, "vine") && face_of(above, d)
            };
            s = with_flag(s, d.name(), can);
        }
    }
    s
}

fn vine_horizontal(st: u32) -> bool {
    Dir::PLANE.iter().any(|&d| face_of(st, d))
}

// True when at most four vines grow around a position.
fn vine_can_spread(level: &dyn Level, pos: Pos) -> bool {
    let mut n = 0;
    for dx in -4..=4 {
        for dy in -1..=1 {
            for dz in -4..=4 {
                if state::is(level.block(at(pos, dx, dy, dz)), "vine") {
                    n += 1;
                    if n > 4 {
                        return false;
                    }
                }
            }
        }
    }
    true
}

fn vine_with(face: Dir, on: bool) -> u32 {
    with_flag(dflt!("minecraft:vine"), face.name(), on)
}

impl Behaviour for Vine {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let clicked = level.block(ctx.pos);
        let is_vine = state::is(clicked, "vine");
        let result = if is_vine { clicked } else { default };
        for d in ctx.nearest_looking_directions() {
            if d != Dir::Down {
                let occupied = is_vine && face_of(clicked, d);
                if !occupied && vine_can_support(level, ctx.pos, d) {
                    return Some(with_flag(result, d.name(), true));
                }
            }
        }
        is_vine.then_some(result)
    }

    fn can_be_replaced(&self, st: u32, ctx: &PlaceContext) -> bool {
        if state::is(st, "vine") {
            vine_count(st) < 5
        } else {
            replace_default(st, ctx)
        }
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if dir == Dir::Down {
            return st;
        }
        let s = vine_updated(st, level, pos);
        if vine_count(s) == 0 { 0 } else { s }
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        vine_count(vine_updated(st, level, pos)) > 0
    }

    fn is_randomly_ticking(&self, _st: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if level.rule("spread_vines") == 0 || level.next_int(4) != 0 {
            return;
        }
        let test = Dir::ALL[level.next_int(6) as usize];
        let above = up(pos);
        let cl = flags::CLIENTS;
        if test.is_horizontal() && !face_of(st, test) {
            if !vine_can_spread(level, pos) {
                return;
            }
            let test_pos = offset(pos, test);
            if air_at(level, test_pos) {
                let (cw, ccw) = (test.clockwise(), test.counter_clockwise());
                let (cw_has, ccw_has) = (face_of(st, cw), face_of(st, ccw));
                let (cw_pos, ccw_pos) = (offset(test_pos, cw), offset(test_pos, ccw));
                if cw_has && vine_acceptable(level, cw_pos, cw) {
                    spread_if(level, test_pos, pos, vine_with(cw, true), cl);
                } else if ccw_has && vine_acceptable(level, ccw_pos, ccw) {
                    spread_if(level, test_pos, pos, vine_with(ccw, true), cl);
                } else {
                    let opp = test.opposite();
                    if cw_has
                        && air_at(level, cw_pos)
                        && vine_acceptable(level, offset(pos, cw), opp)
                    {
                        spread_if(level, cw_pos, pos, vine_with(opp, true), cl);
                    } else if ccw_has
                        && air_at(level, ccw_pos)
                        && vine_acceptable(level, offset(pos, ccw), opp)
                    {
                        spread_if(level, ccw_pos, pos, vine_with(opp, true), cl);
                    } else if level.next_float() < 0.05
                        && vine_acceptable(level, up(test_pos), Dir::Up)
                    {
                        spread_if(level, test_pos, pos, vine_with(Dir::Up, true), cl);
                    }
                }
            } else if vine_acceptable(level, test_pos, test) {
                set_if(level, BLOCK_GROW, pos, with_flag(st, test.name(), true), cl);
            }
            return;
        }
        if test == Dir::Up && pos[1] < super::max_y(level) {
            if vine_can_support(level, pos, Dir::Up) {
                set_if(level, BLOCK_GROW, pos, with_flag(st, "up", true), cl);
                return;
            }
            if air_at(level, above) {
                if !vine_can_spread(level, pos) {
                    return;
                }
                let mut s = st;
                for d in Dir::PLANE {
                    if level.next_int(2) != 0 || !vine_acceptable(level, offset(above, d), d) {
                        s = with_flag(s, d.name(), false);
                    }
                }
                if vine_horizontal(s) {
                    spread_if(level, above, pos, s, cl);
                }
                return;
            }
        }
        if pos[1] > level.dim_type().min_y {
            let below = dn(pos);
            let bs = level.block(below);
            if is_air(bs) || state::is(bs, "vine") {
                let before = if is_air(bs) {
                    dflt!("minecraft:vine")
                } else {
                    bs
                };
                let mut after = before;
                for d in Dir::PLANE {
                    if level.next_int(2) != 0 && face_of(st, d) {
                        after = with_flag(after, d.name(), true);
                    }
                }
                if before != after && vine_horizontal(after) {
                    spread_if(level, below, pos, after, cl);
                }
            }
        }
    }
}

static VINE: Vine = Vine;

// Multiface blocks, glow lichen and resin clump.
struct Multi;

fn multi_has_any(st: u32) -> bool {
    Dir::ALL.iter().any(|&d| face_of(st, d))
}

fn multi_attach(level: &dyn Level, pos: Pos, d: Dir) -> bool {
    can_attach_face(level.block(offset(pos, d)), d)
}

// State a multiface block takes when a face is added at a position.
fn multi_place(level: &dyn Level, st: u32, old: u32, pos: Pos, d: Dir) -> Option<u32> {
    let same = bid(old) == bid(st);
    if same && face_of(old, d) {
        return None;
    }
    if !multi_attach(level, pos, d) {
        return None;
    }
    let base = if same {
        old
    } else if water_source_at(level, pos) {
        with_flag(state::default_state(st), "waterlogged", true)
    } else {
        state::default_state(st)
    };
    Some(with_flag(base, d.name(), true))
}

// Spread targets from a face toward a direction in the vanilla order.
fn multi_spread_target(
    level: &dyn Level,
    st: u32,
    pos: Pos,
    from: Dir,
    to: Dir,
) -> Option<(Pos, Dir)> {
    if to.axis() == from.axis() || !face_of(st, from) || face_of(st, to) {
        return None;
    }
    let options = [
        (pos, to),
        (offset(pos, to), from),
        (offset(offset(pos, to), from), to.opposite()),
    ];
    options.into_iter().find(|&(p, face)| {
        let existing = level.block(p);
        let replaceable = is_air(existing)
            || bid(existing) == bid(st)
            || state::is(existing, "water") && water_source_at(level, p);
        replaceable && multi_place(level, st, existing, p, face).is_some()
    })
}

impl Behaviour for Multi {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let old = level.block(ctx.pos);
        ctx.nearest_looking_directions()
            .into_iter()
            .find_map(|d| multi_place(level, default, old, ctx.pos, d))
    }

    fn can_be_replaced(&self, st: u32, ctx: &PlaceContext) -> bool {
        state::is_replaceable(st)
            && (!same_item(ctx, st) || Dir::ALL.iter().any(|&d| !face_of(st, d)))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        n: u32,
    ) -> u32 {
        if flag(st, "waterlogged") {
            water_tick(level, pos);
        }
        if !multi_has_any(st) {
            return 0;
        }
        if face_of(st, dir) && !can_attach_face(n, dir) {
            let s = with_flag(st, dir.name(), false);
            return if multi_has_any(s) { s } else { 0 };
        }
        st
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        let mut any = false;
        for d in Dir::ALL {
            if face_of(st, d) {
                if !multi_attach(level, pos, d) {
                    return false;
                }
                any = true;
            }
        }
        any
    }
}

static MULTI: Multi = Multi;

// Bone meal on glow lichen.
fn lichen_bonemeal(level: &mut dyn Level, pos: Pos, st: u32) -> bool {
    let valid = Dir::ALL.iter().any(|&face| {
        Dir::ALL
            .iter()
            .any(|&to| multi_spread_target(level, st, pos, face.opposite(), to).is_some())
    });
    if !valid {
        return false;
    }
    let mut faces = Dir::ALL;
    shuffle(&mut faces, level);
    for from in faces {
        if !face_of(st, from) {
            continue;
        }
        let mut dirs = Dir::ALL;
        shuffle(&mut dirs, level);
        for to in dirs {
            if let Some((p, face)) = multi_spread_target(level, st, pos, from, to) {
                let old = level.block(p);
                if let Some(ns) = multi_place(level, st, old, p, face)
                    && spread_if(level, p, pos, ns, flags::CLIENTS)
                {
                    return true;
                }
            }
        }
    }
    true
}

// What a coral block does when it leaves the water.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ck {
    Plant,
    Fan,
    Wall,
    Block,
}

struct Coral {
    kind: Ck,
    live: bool,
}

fn scan_for_water(level: &dyn Level, st: u32, pos: Pos) -> bool {
    if flag(st, "waterlogged") {
        return true;
    }
    Dir::ALL.iter().any(|&d| water_at(level, offset(pos, d)))
}

fn wall_facing(st: u32) -> Dir {
    prop(st, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

fn die_delay(level: &mut dyn Level) -> i32 {
    60 + level.next_int(40)
}

impl Coral {
    fn try_schedule_die(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        let scan = if self.kind == Ck::Block {
            Dir::ALL.iter().any(|&d| water_at(level, offset(pos, d)))
        } else {
            scan_for_water(level, st, pos)
        };
        if !scan {
            let d = die_delay(level);
            level.schedule_tick(pos, bid(st), d, 0);
        }
    }
}

impl Behaviour for Coral {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        if self.kind == Ck::Block {
            return Some(default);
        }
        let s = with_flag(default, "waterlogged", water_full_at(level, ctx.pos));
        if self.kind != Ck::Wall {
            return Some(s);
        }
        for d in ctx.nearest_looking_directions() {
            if d.is_horizontal() {
                let c = with(s, "facing", d.opposite().name());
                if self.can_survive(level, c, ctx.pos) {
                    return Some(c);
                }
            }
        }
        None
    }

    fn on_place(&self, level: &mut dyn Level, st: u32, pos: Pos, _old: u32, _moved: bool) {
        if self.live && self.kind != Ck::Block {
            self.try_schedule_die(level, st, pos);
        }
    }

    fn placed_by(&self, level: &mut dyn Level, st: u32, pos: Pos, _player: Option<i32>) {
        if self.live && self.kind == Ck::Block {
            self.try_schedule_die(level, st, pos);
        }
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        match self.kind {
            Ck::Block => {
                if self.live {
                    self.try_schedule_die(level, st, pos);
                }
                st
            }
            Ck::Wall => {
                if dir.opposite() == wall_facing(st) && !self.can_survive(level, st, pos) {
                    return 0;
                }
                if flag(st, "waterlogged") {
                    water_tick(level, pos);
                }
                if self.live {
                    self.try_schedule_die(level, st, pos);
                }
                st
            }
            _ => {
                if self.live {
                    if dir == Dir::Down && !self.can_survive(level, st, pos) {
                        return 0;
                    }
                    self.try_schedule_die(level, st, pos);
                    if flag(st, "waterlogged") {
                        water_tick(level, pos);
                    }
                    return st;
                }
                if flag(st, "waterlogged") {
                    water_tick(level, pos);
                }
                if dir == Dir::Down && !self.can_survive(level, st, pos) {
                    0
                } else {
                    st
                }
            }
        }
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        match self.kind {
            Ck::Block => true,
            Ck::Wall => {
                let f = wall_facing(st);
                face_sturdy(level.block(offset(pos, f.opposite())), f)
            }
            _ => face_sturdy(level.block(dn(pos)), Dir::Up),
        }
    }

    fn tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if !self.live {
            return;
        }
        if self.kind == Ck::Block {
            if !Dir::ALL.iter().any(|&d| water_at(level, offset(pos, d))) {
                let dead = default_of(&format!("minecraft:dead_{}", short(st)));
                set_if(level, BLOCK_FADE, pos, dead, flags::CLIENTS);
            }
            return;
        }
        if scan_for_water(level, st, pos) {
            return;
        }
        let dead = default_of(&format!("minecraft:dead_{}", short(st)));
        let mut s = with_flag(dead, "waterlogged", false);
        if self.kind == Ck::Wall {
            s = with(s, "facing", wall_facing(st).name());
        }
        set_if(level, BLOCK_FADE, pos, s, flags::CLIENTS);
    }
}

static LIVE_PLANT: Coral = Coral {
    kind: Ck::Plant,
    live: true,
};
static LIVE_FAN: Coral = Coral {
    kind: Ck::Fan,
    live: true,
};
static LIVE_WALL: Coral = Coral {
    kind: Ck::Wall,
    live: true,
};
static LIVE_BLOCK: Coral = Coral {
    kind: Ck::Block,
    live: true,
};
static DEAD_PLANT: Coral = Coral {
    kind: Ck::Plant,
    live: false,
};
static DEAD_FAN: Coral = Coral {
    kind: Ck::Fan,
    live: false,
};
static DEAD_WALL: Coral = Coral {
    kind: Ck::Wall,
    live: false,
};

fn coral_of(short: &str) -> Option<&'static dyn Behaviour> {
    let (dead, rest) = match short.strip_prefix("dead_") {
        Some(r) => (true, r),
        None => (false, short),
    };
    let kinds = ["tube", "brain", "bubble", "fire", "horn"];
    let rest = rest.strip_suffix("_coral").map(|k| (k, 0)).or_else(|| {
        rest.strip_suffix("_coral_fan")
            .map(|k| (k, 1))
            .or_else(|| rest.strip_suffix("_coral_wall_fan").map(|k| (k, 2)))
            .or_else(|| rest.strip_suffix("_coral_block").map(|k| (k, 3)))
    })?;
    if !kinds.contains(&rest.0) {
        return None;
    }
    Some(match (rest.1, dead) {
        (0, false) => &LIVE_PLANT,
        (0, true) => &DEAD_PLANT,
        (1, false) => &LIVE_FAN,
        (1, true) => &DEAD_FAN,
        (2, false) => &LIVE_WALL,
        (2, true) => &DEAD_WALL,
        (3, false) => &LIVE_BLOCK,
        _ => return None,
    })
}

// Sea pickles.
struct Pickle;

impl Behaviour for Pickle {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let here = level.block(ctx.pos);
        if bid(here) == bid(default) {
            return Some(with_int(here, "pickles", (int(here, "pickles") + 1).min(4)));
        }
        Some(with_flag(
            default,
            "waterlogged",
            water_source_at(level, ctx.pos),
        ))
    }

    fn can_be_replaced(&self, st: u32, ctx: &PlaceContext) -> bool {
        if !ctx.sneaking && same_item(ctx, st) && int(st, "pickles") < 4 {
            true
        } else {
            replace_default(st, ctx)
        }
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if !self.can_survive(level, st, pos) {
            return 0;
        }
        if flag(st, "waterlogged") {
            water_tick(level, pos);
        }
        st
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        let b = dn(pos);
        may_place_on(Sup::SeaPickle, level, level.block(b), b)
    }
}

static PICKLE: Pickle = Pickle;

// Sea pickle bone meal spreads pickles over a coral block.
fn pickle_bonemeal(level: &mut dyn Level, pos: Pos, st: u32) -> bool {
    if !flag(st, "waterlogged") || !in_tag(level.block(dn(pos)), "minecraft:coral_blocks") {
        return false;
    }
    let mut z_span = 1;
    let mut z_off = 0;
    for x in 0..5 {
        for z in 0..z_span {
            let end_y = 2 + pos[1] - 1;
            for y in (end_y - 2)..end_y {
                let p = [pos[0] - 2 + x, y, pos[2] - z_off + z];
                if p != pos && level.next_int(6) == 0 && state::is(level.block(p), "water") {
                    let below = level.block(dn(p));
                    if in_tag(below, "minecraft:coral_blocks") {
                        let n = level.next_int(4) + 1;
                        set(
                            level,
                            p,
                            with_int(dflt!("minecraft:sea_pickle"), "pickles", n),
                        );
                    }
                }
            }
        }
        if x < 2 {
            z_span += 2;
            z_off += 1;
        } else {
            z_span -= 2;
            z_off -= 1;
        }
    }
    set_block(level, pos, with_int(st, "pickles", 4), flags::CLIENTS);
    true
}

// Seagrass.
struct Seagrass;

impl Behaviour for Seagrass {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        water_full_at(level, ctx.pos).then_some(default)
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if !self.can_survive(level, st, pos) {
            return 0;
        }
        water_tick(level, pos);
        st
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        let b = dn(pos);
        may_place_on(Sup::Seagrass, level, level.block(b), b)
    }
}

static SEAGRASS: Seagrass = Seagrass;

// Frogspawn.
struct Frogspawn;

impl Behaviour for Frogspawn {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if self.can_survive(level, st, pos) {
            st
        } else {
            0
        }
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        let b = dn(pos);
        may_place_on(Sup::Frogspawn, level, level.block(b), b)
    }

    fn on_place(&self, level: &mut dyn Level, st: u32, pos: Pos, _old: u32, _moved: bool) {
        let delay = 3600 + level.next_int(8400);
        level.schedule_tick(pos, bid(st), delay, 0);
    }

    fn tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        let survive = self.can_survive(level, st, pos);
        if survive && !crate::plugin::fades(pos, 0) {
            return;
        }
        destroy_block(level, pos, false, flags::LIMIT);
        if !survive {
            return;
        }
        level.sound(
            [
                pos[0] as f64 + 0.5,
                pos[1] as f64 + 0.5,
                pos[2] as f64 + 0.5,
            ],
            "minecraft:block.frogspawn.hatch",
            1.0,
            1.0,
        );
        let count = 2 + level.next_int(4);
        for _ in 0..count {
            let x = pos[0] as f64 + level.next_double().clamp(0.2, 0.8);
            let z = pos[2] as f64 + level.next_double().clamp(0.2, 0.8);
            let yaw = 1 + level.next_int(360);
            let mut data = magnetite_nbt::Compound::new();
            data.insert("PersistenceRequired".into(), magnetite_nbt::Tag::Byte(1));
            data.insert(
                "Rotation".into(),
                magnetite_nbt::Tag::List(vec![
                    magnetite_nbt::Tag::Float(yaw as f32),
                    magnetite_nbt::Tag::Float(0.0),
                ]),
            );
            spawn_reason(&mut data, SpawnReason::Egg);
            level.spawn_entity("minecraft:tadpole", [x, pos[1] as f64 - 0.5, z], data);
        }
    }
}

static FROGSPAWN: Frogspawn = Frogspawn;

// Small dripleaf.
struct SmallDripleaf;

fn big_place_leaf(level: &mut dyn Level, pos: Pos, facing: Dir) {
    let s = with(
        with_flag(
            dflt!("minecraft:big_dripleaf"),
            "waterlogged",
            water_source_at(level, pos),
        ),
        "facing",
        facing.name(),
    );
    set(level, pos, s);
}

fn big_place_stem(level: &mut dyn Level, pos: Pos, facing: Dir) {
    let s = with(
        with_flag(
            dflt!("minecraft:big_dripleaf_stem"),
            "waterlogged",
            water_source_at(level, pos),
        ),
        "facing",
        facing.name(),
    );
    set(level, pos, s);
}

fn big_can_grow_into(level: &dyn Level, pos: Pos) -> bool {
    let s = level.block(pos);
    inside_build(level, pos)
        && (is_air(s) || state::is(s, "water") || state::is(s, "small_dripleaf"))
}

fn big_place_random_height(level: &mut dyn Level, bottom: Pos, facing: Dir) {
    let desired = level.next_int(4) + 2;
    let mut p = bottom;
    let mut height = 0;
    while height < desired && big_can_grow_into(level, p) {
        height += 1;
        p = up(p);
    }
    let leaf_y = bottom[1] + height - 1;
    p[1] = bottom[1];
    while p[1] < leaf_y {
        big_place_stem(level, p, facing);
        p = up(p);
    }
    big_place_leaf(level, p, facing);
}

impl Behaviour for SmallDripleaf {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let a = up(ctx.pos);
        let above = level.block(a);
        if ctx.pos[1] >= super::max_y(level) || !behaviour(above).can_be_replaced(above, ctx) {
            return None;
        }
        let s = with(default, "facing", ctx.horizontal_facing().opposite().name());
        Some(copy_waterlogged(level, ctx.pos, s))
    }

    fn placed_by(&self, level: &mut dyn Level, st: u32, pos: Pos, _player: Option<i32>) {
        let a = up(pos);
        let hi = copy_waterlogged(level, a, with(st, "half", "upper"));
        set(level, a, hi);
    }

    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        player: i32,
        creative: bool,
    ) {
        super::lower_goes_quietly(level, st, pos, player, creative);
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        n: u32,
    ) -> u32 {
        if flag(st, "waterlogged") {
            water_tick(level, pos);
        }
        if !super::double_keeps(st, dir, n) || !self.can_survive(level, st, pos) {
            0
        } else {
            st
        }
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        let b = dn(pos);
        let below = level.block(b);
        if prop(st, "half") == Some("upper") {
            return bid(below) == bid(st) && prop(below, "half") == Some("lower");
        }
        may_place_on(Sup::SmallDripleaf, level, below, b)
    }
}

static SMALL_DRIPLEAF: SmallDripleaf = SmallDripleaf;

// Delay until the next tilt step of a big dripleaf.
fn tilt_delay(tilt: &str) -> Option<i32> {
    match tilt {
        "unstable" | "partial" => Some(10),
        "full" => Some(100),
        _ => None,
    }
}

fn tilt_sound(level: &mut dyn Level, pos: Pos, name: &str) {
    let pitch = level.next_float() * 0.4 + 0.8;
    level.sound(
        [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + 0.5,
            pos[2] as f64 + 0.5,
        ],
        name,
        1.0,
        pitch,
    );
}

fn set_tilt(level: &mut dyn Level, st: u32, pos: Pos, tilt: &str) {
    set_block(level, pos, with(st, "tilt", tilt), flags::CLIENTS);
    // Every tilt but unstable shakes listeners.
    if tilt != "unstable" && prop(st, "tilt") != Some(tilt) {
        crate::game_event(level, crate::GameEvent::BlockChange, pos, None, None);
    }
}

fn set_tilt_and_schedule(level: &mut dyn Level, st: u32, pos: Pos, tilt: &str, sound: bool) {
    set_tilt(level, st, pos, tilt);
    if sound {
        tilt_sound(level, pos, "minecraft:block.big_dripleaf.tilt_down");
    }
    if let Some(d) = tilt_delay(tilt) {
        level.schedule_tick(pos, bid(st), d, 0);
    }
}

fn reset_tilt(level: &mut dyn Level, st: u32, pos: Pos) {
    set_tilt(level, st, pos, "none");
    if prop(st, "tilt") != Some("none") {
        tilt_sound(level, pos, "minecraft:block.big_dripleaf.tilt_up");
    }
}

// True when plugins keep an entity from tilting the leaf.
fn leaf_kept(e: &EntityRef, pos: Pos, tilted: u32) -> bool {
    let who = crate::plugin::Who {
        id: e.id,
        kind: &e.kind,
        pos: e.pos,
    };
    crate::plugin::entity_change_block(who, pos, tilted)
}

struct BigDripleaf;

impl Behaviour for BigDripleaf {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let below = level.block(dn(ctx.pos));
        let part = state::is(below, "big_dripleaf") || state::is(below, "big_dripleaf_stem");
        let facing = if part {
            wall_facing(below)
        } else {
            ctx.horizontal_facing().opposite()
        };
        let s = with_flag(default, "waterlogged", water_source_at(level, ctx.pos));
        Some(with(s, "facing", facing.name()))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        n: u32,
    ) -> u32 {
        if dir == Dir::Down && !self.can_survive(level, st, pos) {
            return 0;
        }
        if flag(st, "waterlogged") {
            water_tick(level, pos);
        }
        if dir == Dir::Up && bid(n) == bid(st) {
            return state::copy_props(st, dflt!("minecraft:big_dripleaf_stem"));
        }
        st
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        let below = level.block(dn(pos));
        bid(below) == bid(st)
            || state::is(below, "big_dripleaf_stem")
            || in_tag(below, "minecraft:supports_big_dripleaf")
    }

    fn tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if crate::redstone::has_neighbor_signal(level, pos) {
            reset_tilt(level, st, pos);
            return;
        }
        match prop(st, "tilt") {
            Some("unstable") => set_tilt_and_schedule(level, st, pos, "partial", true),
            Some("partial") => set_tilt_and_schedule(level, st, pos, "full", true),
            Some("full") => reset_tilt(level, st, pos),
            _ => {}
        }
    }

    fn neighbor_changed(&self, level: &mut dyn Level, st: u32, pos: Pos, _src: u32, _moved: bool) {
        if crate::redstone::has_neighbor_signal(level, pos) {
            reset_tilt(level, st, pos);
        }
    }

    fn is_entity_sensitive(&self, _st: u32) -> bool {
        true
    }

    // The leaf gives way under an entity that stands on it.
    fn entity_inside(&self, level: &mut dyn Level, st: u32, pos: Pos, e: &EntityRef) {
        if prop(st, "tilt") == Some("none")
            && !e.spectator
            && e.on_ground
            && e.pos[1] > f64::from(pos[1]) + 0.6875
            && !crate::redstone::has_neighbor_signal(level, pos)
            && !crate::plugin::trigger(e, pos)
            && !leaf_kept(e, pos, with(st, "tilt", "unstable"))
        {
            set_tilt_and_schedule(level, st, pos, "unstable", false);
        }
    }

    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        _shot: &crate::Shot<'_>,
    ) {
        set_tilt_and_schedule(level, st, pos, "full", true);
    }
}

static BIG_DRIPLEAF: BigDripleaf = BigDripleaf;

struct BigDripleafStem;

impl Behaviour for BigDripleafStem {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if matches!(dir, Dir::Down | Dir::Up) && !self.can_survive(level, st, pos) {
            level.schedule_tick(pos, bid(st), 1, 0);
        }
        if flag(st, "waterlogged") {
            water_tick(level, pos);
        }
        st
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        let below = level.block(dn(pos));
        let above = level.block(up(pos));
        (bid(below) == bid(st) || in_tag(below, "minecraft:supports_big_dripleaf"))
            && (bid(above) == bid(st) || state::is(above, "big_dripleaf"))
    }

    fn tick(&self, level: &mut dyn Level, st: u32, pos: Pos) {
        if !self.can_survive(level, st, pos) {
            destroy(level, pos);
        }
    }
}

static BIG_DRIPLEAF_STEM: BigDripleafStem = BigDripleafStem;

// Spore blossom.
struct SporeBlossom;

impl Behaviour for SporeBlossom {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if dir == Dir::Up && !self.can_survive(level, st, pos) {
            0
        } else {
            st
        }
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        face_center_sturdy(level.block(up(pos)), Dir::Down) && !water_at(level, pos)
    }
}

static SPORE_BLOSSOM: SporeBlossom = SporeBlossom;

// Hanging roots.
struct HangingRoots;

impl Behaviour for HangingRoots {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(with_flag(
            default,
            "waterlogged",
            water_source_at(level, ctx.pos),
        ))
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if dir == Dir::Up && !self.can_survive(level, st, pos) {
            return 0;
        }
        if flag(st, "waterlogged") {
            water_tick(level, pos);
        }
        st
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        face_sturdy(level.block(up(pos)), Dir::Down)
    }
}

static HANGING_ROOTS: HangingRoots = HangingRoots;

// Pale hanging moss.
struct HangingMoss;

impl HangingMoss {
    fn can_stay(&self, level: &dyn Level, pos: Pos) -> bool {
        let a = level.block(up(pos));
        can_attach_face(a, Dir::Up) || state::is(a, "pale_hanging_moss")
    }
}

impl Behaviour for HangingMoss {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if !self.can_stay(level, pos) {
            level.schedule_tick(pos, bid(st), 1, 0);
        }
        let below_same = bid(level.block(dn(pos))) == bid(st);
        with_flag(st, "tip", !below_same)
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        self.can_stay(level, pos)
    }

    fn tick(&self, level: &mut dyn Level, _st: u32, pos: Pos) {
        if !self.can_stay(level, pos) {
            destroy(level, pos);
        }
    }
}

static HANGING_MOSS: HangingMoss = HangingMoss;

// Carpet of pale moss with its low and tall sides.
struct PaleCarpet;

const SIDES: [&str; 4] = ["north", "east", "south", "west"];

fn pale(st: u32) -> bool {
    state::is(st, "pale_moss_carpet")
}

fn pale_has_faces(st: u32) -> bool {
    flag(st, "bottom") || SIDES.iter().any(|s| prop(st, s) != Some("none"))
}

fn pale_updated(level: &dyn Level, st: u32, pos: Pos, create_sides: bool) -> u32 {
    let create = create_sides || flag(st, "bottom");
    let mut s = st;
    for (d, name) in Dir::PLANE.iter().zip(SIDES) {
        let supported = d.is_horizontal() && can_attach_face(level.block(offset(pos, *d)), *d);
        let mut side = if !supported {
            "none"
        } else if create {
            "low"
        } else {
            prop(s, name).unwrap_or("none")
        };
        if side == "low" {
            let above = level.block(up(pos));
            if pale(above) && prop(above, name) != Some("none") && !flag(above, "bottom") {
                side = "tall";
            }
            if !flag(s, "bottom") {
                let below = level.block(dn(pos));
                if pale(below) && prop(below, name) == Some("none") {
                    side = "none";
                }
            }
        }
        s = with(s, name, side);
    }
    s
}

// Topper carpet above a base.
fn pale_topper(level: &mut dyn Level, pos: Pos, random: bool) -> u32 {
    let a = up(pos);
    let prev = level.block(a);
    let moss = pale(prev);
    if (moss && flag(prev, "bottom")) || (!moss && !state::is_replaceable(prev)) {
        return 0;
    }
    let no_base = with_flag(dflt!("minecraft:pale_moss_carpet"), "bottom", false);
    let mut s = pale_updated(level, no_base, a, true);
    for name in SIDES {
        if prop(s, name) != Some("none") && random && level.next_int(2) == 0 {
            s = with(s, name, "none");
        }
    }
    if pale_has_faces(s) && s != prev { s } else { 0 }
}

impl Behaviour for PaleCarpet {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(pale_updated(level, default, ctx.pos, true))
    }

    fn placed_by(&self, level: &mut dyn Level, _st: u32, pos: Pos, _player: Option<i32>) {
        let topper = pale_topper(level, pos, true);
        if !is_air(topper) {
            set(level, up(pos), topper);
        }
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if !self.can_survive(level, st, pos) {
            return 0;
        }
        let s = pale_updated(level, st, pos, false);
        if pale_has_faces(s) { s } else { 0 }
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        let below = level.block(dn(pos));
        if flag(st, "bottom") {
            !is_air(below)
        } else {
            pale(below) && flag(below, "bottom")
        }
    }
}

static PALE_CARPET: PaleCarpet = PaleCarpet;

// Plain moss carpet.
struct MossCarpet;

impl Behaviour for MossCarpet {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if self.can_survive(level, st, pos) {
            st
        } else {
            0
        }
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        !is_air(level.block(dn(pos)))
    }
}

static MOSS_CARPET: MossCarpet = MossCarpet;

// Leaf litter and flower beds that stack up to four pieces.
struct Segments {
    prop_name: &'static str,
    litter: bool,
}

impl Behaviour for Segments {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let here = level.block(ctx.pos);
        if bid(here) == bid(default) {
            let n = (int(here, self.prop_name) + 1).min(4);
            return Some(with_int(here, self.prop_name, n));
        }
        Some(with(
            default,
            "facing",
            ctx.horizontal_facing().opposite().name(),
        ))
    }

    fn can_be_replaced(&self, st: u32, ctx: &PlaceContext) -> bool {
        if !ctx.sneaking && same_item(ctx, st) && int(st, self.prop_name) < 4 {
            true
        } else {
            replace_default(st, ctx)
        }
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        _d: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if self.can_survive(level, st, pos) {
            st
        } else {
            0
        }
    }

    fn can_survive(&self, level: &dyn Level, _st: u32, pos: Pos) -> bool {
        let b = dn(pos);
        if self.litter {
            face_sturdy(level.block(b), Dir::Up)
        } else {
            may_place_on(
                Sup::Tag("minecraft:supports_vegetation"),
                level,
                level.block(b),
                b,
            )
        }
    }
}

static LEAF_LITTER: Segments = Segments {
    prop_name: "segment_amount",
    litter: true,
};
static FLOWER_BED: Segments = Segments {
    prop_name: "flower_amount",
    litter: false,
};

// Shelf mushrooms.
struct ShelfMushroom;

impl Behaviour for ShelfMushroom {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        for d in ctx.nearest_looking_directions() {
            if d.is_horizontal() {
                let s = with(default, "facing", d.opposite().name());
                if self.can_survive(level, s, ctx.pos) {
                    return Some(s);
                }
            }
        }
        None
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        st: u32,
        pos: Pos,
        dir: Dir,
        _p: Pos,
        _n: u32,
    ) -> u32 {
        if dir.opposite() == wall_facing(st) && !self.can_survive(level, st, pos) {
            0
        } else {
            st
        }
    }

    fn can_survive(&self, level: &dyn Level, st: u32, pos: Pos) -> bool {
        let f = wall_facing(st);
        face_sturdy(level.block(offset(pos, f.opposite())), f)
    }
}

static SHELF_MUSHROOM: ShelfMushroom = ShelfMushroom;

pub(super) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    if let Some(c) = coral_of(short) {
        return Some(c);
    }
    Some(match short {
        "vine" => &VINE,
        "glow_lichen" | "resin_clump" => &MULTI,
        "sea_pickle" => &PICKLE,
        "seagrass" => &SEAGRASS,
        "frogspawn" => &FROGSPAWN,
        "small_dripleaf" => &SMALL_DRIPLEAF,
        "big_dripleaf" => &BIG_DRIPLEAF,
        "big_dripleaf_stem" => &BIG_DRIPLEAF_STEM,
        "spore_blossom" => &SPORE_BLOSSOM,
        "hanging_roots" => &HANGING_ROOTS,
        "pale_hanging_moss" => &HANGING_MOSS,
        "pale_moss_carpet" => &PALE_CARPET,
        "moss_carpet" => &MOSS_CARPET,
        "leaf_litter" => &LEAF_LITTER,
        "pink_petals" | "wildflowers" => &FLOWER_BED,
        "shelf_mushroom" => &SHELF_MUSHROOM,
        _ => return None,
    })
}

pub(super) fn bonemeal(level: &mut dyn Level, pos: Pos, st: u32) -> Option<bool> {
    Some(match short(st) {
        "glow_lichen" => lichen_bonemeal(level, pos, st),
        "sea_pickle" => pickle_bonemeal(level, pos, st),
        "seagrass" => {
            let valid = state::is(level.block(up(pos)), "water");
            if valid {
                place_double(level, dflt!("minecraft:tall_seagrass"), pos, flags::CLIENTS);
            }
            valid
        }
        "small_dripleaf" => {
            let bottom = prop(st, "half") == Some("lower");
            let lower = if bottom { pos } else { dn(pos) };
            let other = level.block(if bottom { up(pos) } else { lower });
            let half = if bottom { "upper" } else { "lower" };
            if !state::is(other, "small_dripleaf") || prop(other, "half") != Some(half) {
                return Some(false);
            }
            let ls = level.block(lower);
            let facing = wall_facing(ls);
            let a = up(lower);
            let remainder = if water_source_at(level, a) {
                dflt!("minecraft:water")
            } else {
                0
            };
            set_block(level, a, remainder, flags::CLIENTS | flags::KNOWN_SHAPE);
            big_place_random_height(level, lower, facing);
            true
        }
        "big_dripleaf" => {
            let a = up(pos);
            let valid = big_can_grow_into(level, a);
            if valid {
                let facing = wall_facing(st);
                big_place_stem(level, pos, facing);
                big_place_leaf(level, a, facing);
            }
            valid
        }
        "big_dripleaf_stem" => {
            let mut p = pos;
            loop {
                p = up(p);
                if !state::is(level.block(p), "big_dripleaf_stem") {
                    break;
                }
            }
            let head = state::is(level.block(p), "big_dripleaf");
            let valid = head && big_can_grow_into(level, up(p));
            if valid {
                let facing = wall_facing(st);
                big_place_stem(level, p, facing);
                big_place_leaf(level, up(p), facing);
            }
            valid
        }
        "pale_hanging_moss" => {
            let mut p = pos;
            while state::is(level.block(dn(p)), "pale_hanging_moss") {
                p = dn(p);
            }
            let grow = dn(p);
            let valid = air_at(level, grow) && inside_build(level, grow);
            if valid {
                set(level, grow, with_flag(st, "tip", true));
            }
            valid
        }
        "pale_moss_carpet" => {
            let valid = flag(st, "bottom") && !is_air(pale_topper(level, pos, false));
            if valid {
                let t = pale_topper(level, pos, false);
                set(level, up(pos), t);
            }
            valid
        }
        "pink_petals" | "wildflowers" => {
            let n = int(st, "flower_amount");
            if n < 4 {
                set_block(
                    level,
                    pos,
                    with_int(st, "flower_amount", n + 1),
                    flags::CLIENTS,
                );
            } else if let Some(item) = magnetite_data::block_data::item(st) {
                pop(level, pos, stack(item, 1));
            }
            true
        }
        "shelf_mushroom" => {
            let age = int(st, "age");
            if age < 1 {
                set_block(level, pos, with_int(st, "age", age + 1), flags::CLIENTS);
            }
            age < 1
        }
        "rooted_dirt" => {
            let valid = air_at(level, dn(pos)) && inside_build(level, dn(pos));
            if valid {
                let roots = dflt!("minecraft:hanging_roots");
                spread_if(level, dn(pos), pos, roots, flags::ALL);
            }
            valid
        }
        _ => return None,
    })
}
