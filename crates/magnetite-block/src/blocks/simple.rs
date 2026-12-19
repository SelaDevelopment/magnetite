// Pillars, facing blocks, slabs, stairs, snow, carpets and other shape only blocks.

use super::util::*;
use crate::behaviour::{Behaviour, PlaceContext, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, prop, with, with_flag};

/// How a facing block picks its direction.
#[derive(Clone, Copy)]
pub enum Facing {
    /// Opposite of the horizontal look direction.
    HorizontalOpposite,
    /// Opposite of the nearest look direction.
    LookOpposite,
}

/// Blocks that only take a facing and optionally water.
pub struct FacingBlock(pub Facing);

impl Behaviour for FacingBlock {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let h = ctx.horizontal_facing();
        let dir = match self.0 {
            Facing::HorizontalOpposite => h.opposite(),
            Facing::LookOpposite => ctx.nearest_looking_direction().opposite(),
        };
        let s = with_dir(default, "facing", dir);
        Some(waterlog_from(level, ctx.pos, s))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        state
    }
}

/// Rotated pillars take the axis of the clicked face.
pub struct Pillar;

impl Behaviour for Pillar {
    fn placement_state(&self, _l: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(with(default, "axis", ctx.face.axis()))
    }
}

/// Blocks with only a waterlogged flag.
pub struct Waterlogged;

impl Behaviour for Waterlogged {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(waterlog_from(level, ctx.pos, default))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        state
    }
}

/// Light blocks of game masters.
pub struct Light;

impl Behaviour for Light {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Waterlogged.placement_state(level, ctx, default)
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        npos: Pos,
        n: u32,
    ) -> u32 {
        Waterlogged.update_shape(level, state, pos, dir, npos, n)
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if !ctx.clicker.master {
            return UseResult::Consume;
        }
        let next = (state::int(state, "level") + 1) % 16;
        let new = state::with_int(state, "level", next);
        crate::update::set_block(level, pos, new, crate::level::flags::CLIENTS);
        UseResult::Success
    }
}

/// Conduits.
pub struct Conduit;

impl Behaviour for Conduit {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Waterlogged.placement_state(level, ctx, default)
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        npos: Pos,
        n: u32,
    ) -> u32 {
        Waterlogged.update_shape(level, state, pos, dir, npos, n)
    }
    fn new_block_entity(&self, state: u32) -> Option<magnetite_world::BlockEntity> {
        super::attached::default_entity(state)
    }
}

/// Slabs.
pub struct Slab;

impl Behaviour for Slab {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let old = level.block(ctx.pos);
        if same_block(old, default) {
            return Some(with_flag(with(old, "type", "double"), "waterlogged", false));
        }
        let s = with_flag(
            with(default, "type", "bottom"),
            "waterlogged",
            water_at(level, ctx.pos),
        );
        let top =
            ctx.face == Dir::Down || (ctx.face != Dir::Up && ctx.hit[1] - ctx.pos[1] as f64 > 0.5);
        Some(if top { with(s, "type", "top") } else { s })
    }
    fn can_be_replaced(&self, state: u32, ctx: &PlaceContext) -> bool {
        let t = prop(state, "type");
        if t == Some("double")
            || magnetite_data::block_data::item(state) != Some(item_name(&ctx.item))
        {
            return false;
        }
        if ctx.replacing_clicked {
            let above = ctx.hit[1] - ctx.pos[1] as f64 > 0.5;
            if t == Some("bottom") {
                ctx.face == Dir::Up || (above && ctx.face.is_horizontal())
            } else {
                ctx.face == Dir::Down || (!above && ctx.face.is_horizontal())
            }
        } else {
            true
        }
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        state
    }
}

pub struct Stairs;

fn is_stairs(state: u32) -> bool {
    magnetite_data::block_data::is_a(state, "StairBlock")
}

fn stairs_shape(state: u32, level: &dyn Level, pos: Pos) -> &'static str {
    let facing = facing(state);
    let half = prop(state, "half");
    let behind = level.block(offset(pos, facing));
    if is_stairs(behind) && prop(behind, "half") == half {
        let bf = self::facing(behind);
        if bf.axis() != facing.axis() && can_take_shape(state, level, pos, bf.opposite()) {
            return if bf == facing.counter_clockwise() {
                "outer_left"
            } else {
                "outer_right"
            };
        }
    }
    let front = level.block(offset(pos, facing.opposite()));
    if is_stairs(front) && prop(front, "half") == half {
        let ff = self::facing(front);
        if ff.axis() != facing.axis() && can_take_shape(state, level, pos, ff) {
            return if ff == facing.counter_clockwise() {
                "inner_left"
            } else {
                "inner_right"
            };
        }
    }
    "straight"
}

fn can_take_shape(state: u32, level: &dyn Level, pos: Pos, neighbour: Dir) -> bool {
    let n = level.block(offset(pos, neighbour));
    !is_stairs(n) || facing(n) != facing(state) || prop(n, "half") != prop(state, "half")
}

impl Behaviour for Stairs {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let top =
            ctx.face == Dir::Down || (ctx.face != Dir::Up && ctx.hit[1] - ctx.pos[1] as f64 > 0.5);
        let mut s = with_dir(default, "facing", ctx.horizontal_facing());
        s = with(s, "half", if top { "top" } else { "bottom" });
        s = with_flag(s, "waterlogged", water_at(level, ctx.pos));
        Some(with(s, "shape", stairs_shape(s, level, ctx.pos)))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        if dir.is_horizontal() {
            with(state, "shape", stairs_shape(state, level, pos))
        } else {
            state
        }
    }
}

/// Carpets need any block below.
pub struct Carpet;

impl Behaviour for Carpet {
    fn can_survive(&self, level: &dyn Level, _state: u32, pos: Pos) -> bool {
        !state::is_air(level.block(offset(pos, Dir::Down)))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        if self.can_survive(level, state, pos) {
            state
        } else {
            0
        }
    }
}

/// Blocks with a snowy flag that follows the block above.
pub struct Snowy;

impl Behaviour for Snowy {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let above = level.block(offset(ctx.pos, Dir::Up));
        Some(with_flag(default, "snowy", in_tag(above, "minecraft:snow")))
    }
    fn update_shape(
        &self,
        _level: &mut dyn Level,
        state: u32,
        _pos: Pos,
        dir: Dir,
        _npos: Pos,
        n: u32,
    ) -> u32 {
        if dir == Dir::Up {
            with_flag(state, "snowy", in_tag(n, "minecraft:snow"))
        } else {
            state
        }
    }
}

/// End rods turn around when placed against another rod facing the same way.
pub struct EndRod;

impl Behaviour for EndRod {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let behind = level.block(offset(ctx.pos, ctx.face.opposite()));
        let dir = if same_block(behind, default) && facing(behind) == ctx.face {
            ctx.face.opposite()
        } else {
            ctx.face
        };
        Some(with_dir(default, "facing", dir))
    }
}
