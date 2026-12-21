// Pointed dripstone, sulfur spikes and icicles.

use super::{evaporates, inside_height, is_water_source};
use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::{self, is_air, prop, with, with_flag};
use crate::ticking::fluid::{FluidState, Kind as FluidKind, fluid_at, fluid_of};
use crate::ticking::util::{above, below, bid, in_tag, shift};
use magnetite_data::blocks::{collision_boxes, is_solid_render};
use magnetite_nbt::{Compound, Tag};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Dripstone,
    Sulfur,
    Icicle,
}

struct Speleothem {
    kind: Kind,
}

static DRIPSTONE: Speleothem = Speleothem {
    kind: Kind::Dripstone,
};
static SULFUR: Speleothem = Speleothem { kind: Kind::Sulfur };
static ICICLE: Speleothem = Speleothem { kind: Kind::Icicle };

pub(super) fn lookup(short: &str) -> Option<&'static dyn Behaviour> {
    match short {
        "pointed_dripstone" => Some(&DRIPSTONE),
        "sulfur_spike" => Some(&SULFUR),
        "icicle" => Some(&ICICLE),
        _ => None,
    }
}

/// Level event a stalactite plays when it breaks after a fall.
pub(crate) fn landing_event(state: u32) -> Option<i32> {
    if !speleothem(state) {
        return None;
    }
    match state::name(state) {
        "minecraft:pointed_dripstone" => Some(1045),
        "minecraft:sulfur_spike" => Some(1052),
        "minecraft:icicle" => Some(1055),
        _ => None,
    }
}

// A speleothem block in the speleothems tag.
fn speleothem(state: u32) -> bool {
    in_tag(state, "minecraft:speleothems")
        && magnetite_data::block_data::is_a(state, "SpeleothemBlock")
}

fn tip_dir(state: u32) -> Dir {
    prop(state, "vertical_direction")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::Up)
}

fn with_dir(state: u32, dir: Dir) -> bool {
    speleothem(state) && tip_dir(state) == dir
}

fn is_stalactite(state: u32) -> bool {
    with_dir(state, Dir::Down)
}

fn is_stalagmite(state: u32) -> bool {
    with_dir(state, Dir::Up)
}

fn is_tip(state: u32, merged: bool) -> bool {
    if !speleothem(state) {
        return false;
    }
    let t = prop(state, "thickness");
    t == Some("tip") || (merged && t == Some("tip_merge"))
}

fn free_hanging(state: u32) -> bool {
    is_stalactite(state)
        && prop(state, "thickness") == Some("tip")
        && !state::flag(state, "waterlogged")
}

fn outside(level: &dyn Level, y: i32) -> bool {
    !inside_height(level, y)
}

// Walks up or down from a position.
fn find_vertical(
    level: &dyn Level,
    pos: Pos,
    up: bool,
    path: &dyn Fn(u32) -> bool,
    target: &dyn Fn(u32) -> bool,
    steps: i32,
) -> Option<Pos> {
    let mut p = pos;
    for _ in 1..steps {
        p[1] += if up { 1 } else { -1 };
        let s = level.block(p);
        if target(s) {
            return Some(p);
        }
        if outside(level, p[1]) || !path(s) {
            return None;
        }
    }
    None
}

// True when a falling drip passes through the block.
fn can_drip_through(state: u32) -> bool {
    if is_air(state) {
        return true;
    }
    if is_solid_render(state) || fluid_of(state).is_some() {
        return false;
    }
    !collision_boxes(state).iter().any(|b| {
        b[0] < 0.625 && b[3] > 0.375 && b[2] < 0.625 && b[5] > 0.375 && b[1] < 1.0 && b[4] > 0.0
    })
}

// Fluid found above the root of a stalactite.
struct Above {
    pos: Pos,
    water: bool,
    lava: bool,
    mud: bool,
}

fn fluid_above(level: &dyn Level, pos: Pos, state: u32) -> Option<Above> {
    if !is_stalactite(state) {
        return None;
    }
    let me = bid(state);
    let root = find_vertical(
        level,
        pos,
        true,
        &|s| bid(s) == me && tip_dir(s) == Dir::Down,
        &|s| bid(s) != me,
        11,
    )?;
    let ap = above(root);
    let a = level.block(ap);
    let mud = state::is(a, "mud");
    let f = fluid_of(a);
    let mud_water = mud && !evaporates(level);
    Some(Above {
        pos: ap,
        water: mud_water || f.is_some_and(|f| f.is_water() && f.source),
        lava: !mud_water && f.is_some_and(|f| !f.is_water() && f.source),
        mud,
    })
}

/// Fluid that drips on a cauldron from a tip above it.
pub(crate) fn drips_on(level: &dyn Level, cauldron: Pos) -> Option<FluidState> {
    let tip = find_vertical(level, cauldron, true, &can_drip_through, &free_hanging, 11)?;
    let above = fluid_above(level, tip, level.block(tip))?;
    if above.water {
        Some(FluidState::source(FluidKind::Water))
    } else {
        above.lava.then(|| FluidState::source(FluidKind::Lava))
    }
}

fn cauldron_accepts(state: u32, water: bool) -> bool {
    state::is(state, "cauldron") || (water && state::is(state, "water_cauldron"))
}

fn transfer_fluid(level: &mut dyn Level, state: u32, pos: Pos, roll: f32) {
    if roll > 0.17578125 || !is_stalactite_start(level, state, pos) {
        return;
    }
    let Some(fa) = fluid_above(level, pos, state) else {
        return;
    };
    let chance = if fa.water {
        0.17578125
    } else if fa.lava {
        0.05859375
    } else {
        return;
    };
    if roll >= chance {
        return;
    }
    let Some(tip) = find_tip(level, state, pos, 11, false) else {
        return;
    };
    if fa.mud && fa.water {
        let clay = crate::dflt!("minecraft:clay");
        let mud = level.block(fa.pos);
        let forms = crate::plugin::kinds::BLOCK_FORM;
        if !crate::plugin::set_if(level, forms, fa.pos, clay, flags::ALL) {
            return;
        }
        level.push_entities_up(fa.pos, mud, clay);
        crate::game_event(
            level,
            crate::GameEvent::BlockChange,
            fa.pos,
            None,
            Some(clay),
        );
        level.level_event(1504, tip, 0);
        return;
    }
    let cauldron = find_vertical(
        level,
        tip,
        false,
        &can_drip_through,
        &|s| cauldron_accepts(s, fa.water),
        11,
    );
    if let Some(c) = cauldron {
        level.level_event(1504, tip, 0);
        let delay = 50 + tip[1] - c[1];
        let id = bid(level.block(c));
        level.schedule_tick(c, id, delay, 0);
    }
}

fn is_stalactite_start(level: &dyn Level, state: u32, pos: Pos) -> bool {
    is_stalactite(state) && bid(level.block(above(pos))) != bid(state)
}

fn is_stalagmite_start(level: &dyn Level, state: u32, pos: Pos) -> bool {
    is_stalagmite(state) && bid(level.block(below(pos))) != bid(state)
}

// True when an icicle melts here from heat, block light or a melting block below.
fn icicle_would_melt(level: &dyn Level, pos: Pos) -> bool {
    let melts = |p: Pos| in_tag(level.block(p), "minecraft:melts_icicle_above");
    evaporates(level)
        || level.block_light(pos) > 4
        || melts(below(pos))
        || melts(shift(pos, [0, -2, 0]))
}

fn find_tip(level: &dyn Level, state: u32, pos: Pos, max: i32, merged: bool) -> Option<Pos> {
    if is_tip(state, merged) {
        return Some(pos);
    }
    let dir = tip_dir(state);
    let me = bid(state);
    find_vertical(
        level,
        pos,
        dir == Dir::Up,
        &|s| bid(s) == me && tip_dir(s) == dir,
        &|s| is_tip(s, merged),
        max,
    )
}

impl Speleothem {
    fn id(&self) -> u32 {
        match self.kind {
            Kind::Dripstone => crate::bkid!("minecraft:pointed_dripstone"),
            Kind::Sulfur => crate::bkid!("minecraft:sulfur_spike"),
            Kind::Icicle => crate::bkid!("minecraft:icicle"),
        }
    }

    fn default_state(&self) -> u32 {
        match self.kind {
            Kind::Dripstone => crate::dflt!("minecraft:pointed_dripstone"),
            Kind::Sulfur => crate::dflt!("minecraft:sulfur_spike"),
            Kind::Icicle => crate::dflt!("minecraft:icicle"),
        }
    }

    fn max_growth(&self) -> i32 {
        match self.kind {
            Kind::Dripstone => 7,
            Kind::Sulfur => 2,
            Kind::Icicle => 4,
        }
    }

    fn valid_placement(&self, level: &dyn Level, pos: Pos, tip: Dir) -> bool {
        let b = level.block(offset(pos, tip.opposite()));
        crate::ticking::util::face_sturdy(b, tip) || (with_dir(b, tip) && bid(b) == self.id())
    }

    fn thickness(&self, level: &dyn Level, pos: Pos, tip: Dir, merge: bool) -> &'static str {
        let base = tip.opposite();
        let front = level.block(offset(pos, tip));
        if with_dir(front, base) && bid(front) == self.id() {
            if !merge && prop(front, "thickness") != Some("tip_merge") {
                "tip"
            } else {
                "tip_merge"
            }
        } else if !with_dir(front, tip) {
            "tip"
        } else if matches!(prop(front, "thickness"), Some("tip" | "tip_merge")) {
            "frustum"
        } else if !with_dir(level.block(offset(pos, base)), tip) {
            "base"
        } else {
            "middle"
        }
    }

    fn unmerged_tip(&self, state: u32, dir: Dir) -> bool {
        is_tip(state, false) && tip_dir(state) == dir && bid(state) == self.id()
    }

    fn can_grow(&self, level: &dyn Level, pos: Pos) -> bool {
        let a = level.block(above(pos));
        match self.kind {
            Kind::Dripstone => {
                state::is(a, "dripstone_block")
                    && is_water_source(level.block(shift(pos, [0, 2, 0])))
            }
            Kind::Sulfur => state::is(a, "sulfur"),
            Kind::Icicle => {
                state::is(a, "packed_ice")
                    && !icicle_would_melt(level, pos)
                    && is_stalactite(level.block(pos))
            }
        }
    }

    fn can_tip_grow(&self, level: &dyn Level, tip_state: u32, tip: Pos) -> bool {
        let dir = tip_dir(tip_state);
        let s = level.block(offset(tip, dir));
        if fluid_of(s).is_some() {
            return false;
        }
        is_air(s) || self.unmerged_tip(s, dir.opposite())
    }

    // A new tip is a spread from the growing tip in Paper.
    fn create(&self, level: &mut dyn Level, pos: Pos, dir: Dir, thickness: &str, source: Pos) {
        let water = is_water_source(level.block(pos));
        let s = with(self.default_state(), "vertical_direction", dir.name());
        let s = with(s, "thickness", thickness);
        let s = with_flag(s, "waterlogged", water);
        crate::plugin::spread_if(level, pos, source, s, crate::level::flags::ALL);
    }

    fn grow(&self, level: &mut dyn Level, from: Pos, to: Dir) {
        let target = offset(from, to);
        let existing = level.block(target);
        // Icicles never merge their tips.
        if self.unmerged_tip(existing, to.opposite()) && self.kind != Kind::Icicle {
            let (stalactite, stalagmite) = if tip_dir(existing) == Dir::Up {
                (above(target), target)
            } else {
                (target, offset(target, Dir::Down))
            };
            self.create(level, stalactite, Dir::Down, "tip_merge", from);
            self.create(level, stalagmite, Dir::Up, "tip_merge", from);
        } else if is_air(existing) || state::is(existing, "water") {
            self.create(level, target, to, "tip", from);
        }
    }

    fn grow_stalagmite_below(&self, level: &mut dyn Level, start: Pos) {
        let mut pos = start;
        for _ in 0..10 {
            pos[1] -= 1;
            let s = level.block(pos);
            if fluid_of(s).is_some() {
                return;
            }
            if self.unmerged_tip(s, Dir::Up) && self.can_tip_grow(level, s, pos) {
                self.grow(level, pos, Dir::Up);
                return;
            }
            let under = offset(pos, Dir::Down);
            if self.valid_placement(level, pos, Dir::Up)
                && !fluid_at(level, under).is_some_and(|f| f.is_water())
            {
                self.grow(level, under, Dir::Up);
                return;
            }
            if self.kind == Kind::Dripstone && !can_drip_through(s) {
                return;
            }
        }
    }

    fn grow_if_possible(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if !self.can_grow(level, pos) {
            return;
        }
        let Some(tip) = find_tip(level, state, pos, self.max_growth(), false) else {
            return;
        };
        let ts = level.block(tip);
        if free_hanging(ts) && self.can_tip_grow(level, ts, tip) {
            // The roll picks a natural growth direction.
            let down = if self.kind == Kind::Icicle {
                level.next_int(1) == 0
            } else {
                level.next_int(2) != 0
            };
            if down {
                self.grow(level, tip, Dir::Down);
            } else {
                self.grow_stalagmite_below(level, tip);
            }
        }
    }

    // A melting icicle that hangs falls and any other breaks.
    fn icicle_melt(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if !is_stalagmite(state) && (!is_tip(state, true) || is_air(level.block(below(pos)))) {
            fall_stalactite(level, state, pos);
        } else {
            crate::ticking::util::destroy(level, pos);
        }
    }
}

// Drops the stalactite from the given block down to its tip.
fn fall_stalactite(level: &mut dyn Level, state: u32, pos: Pos) {
    let mut fp = pos;
    let mut fs = state;
    while is_stalactite(fs) {
        let mut extra = Compound::new();
        let tip = is_tip(fs, true);
        if tip {
            let size = (1 + pos[1] - fp[1]).max(6);
            extra.insert("HurtEntities".into(), Tag::Byte(1));
            extra.insert("FallHurtAmount".into(), Tag::Float(size as f32));
            extra.insert("FallHurtMax".into(), Tag::Int(40));
        }
        crate::ticking::falling::fall_with(level, fp, fs, extra);
        if tip {
            break;
        }
        fp[1] -= 1;
        fs = level.block(fp);
    }
}

impl Behaviour for Speleothem {
    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        shot: &crate::Shot<'_>,
    ) {
        // Only a fast thrown trident breaks it.
        if shot.kind == "minecraft:trident" && shot.speed > 0.6 && shot.breaks(pos, state) {
            crate::ticking::util::destroy(level, pos);
        }
    }

    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let wanted = if ctx.nearest_looking_vertical() == Dir::Up {
            Dir::Down
        } else {
            Dir::Up
        };
        let tip = if self.valid_placement(level, ctx.pos, wanted) {
            wanted
        } else if self.valid_placement(level, ctx.pos, wanted.opposite()) {
            wanted.opposite()
        } else {
            return None;
        };
        let th = self.thickness(level, ctx.pos, tip, !ctx.sneaking);
        let water = is_water_source(level.block(ctx.pos));
        let s = with(
            with(default, "vertical_direction", tip.name()),
            "thickness",
            th,
        );
        let s = with_flag(s, "waterlogged", water);
        if self.kind != Kind::Icicle {
            return Some(s);
        }
        // An icicle that starts a column is attached.
        let attached =
            is_stalactite_start(level, s, ctx.pos) || is_stalagmite_start(level, s, ctx.pos);
        Some(with_flag(s, "attached", attached))
    }

    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        self.valid_placement(level, pos, tip_dir(state))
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
        if dir.is_horizontal() {
            return state;
        }
        let tip = tip_dir(state);
        let id = bid(state);
        if tip == Dir::Down && level.has_scheduled_tick(pos, id) {
            return state;
        }
        if dir == tip.opposite() && !self.can_survive(level, state, pos) {
            level.schedule_tick(pos, id, if tip == Dir::Down { 2 } else { 1 }, 0);
            return state;
        }
        let merge = prop(state, "thickness") == Some("tip_merge");
        with(state, "thickness", self.thickness(level, pos, tip, merge))
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        if is_stalagmite(state) && !self.can_survive(level, state, pos) {
            crate::ticking::util::destroy(level, pos);
        } else {
            fall_stalactite(level, state, pos);
        }
    }

    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }

    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        match self.kind {
            Kind::Dripstone => {
                let roll = level.next_float();
                transfer_fluid(level, state, pos, roll);
            }
            Kind::Icicle => {
                let start = is_stalactite_start(level, state, pos)
                    || is_stalagmite_start(level, state, pos);
                if !start && icicle_would_melt(level, pos) {
                    self.icicle_melt(level, state, pos);
                    return;
                }
            }
            Kind::Sulfur => {}
        }
        if level.next_float() < 0.011_377_778 && is_stalactite_start(level, state, pos) {
            self.grow_if_possible(level, state, pos);
        }
    }
}
