// Beds, two blocks long.

use super::attached::default_entity;
use super::util::*;
use crate::behaviour::{Behaviour, PlaceContext, UseAction, UseContext, UseResult, behaviour};
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::state::{flag, prop, with, with_flag};
use magnetite_world::BlockEntity;

/// Beds, two blocks long.
pub struct Bed;

fn bed_dir(state: u32) -> Dir {
    let f = facing(state);
    if prop(state, "part") == Some("foot") {
        f
    } else {
        f.opposite()
    }
}

/// True for every kind of bed.
pub fn is_bed(state: u32) -> bool {
    magnetite_data::block_data::of_state(state).is_a("AbstractBedBlock")
}

/// True for straw beds, which fall apart after one night.
pub fn is_straw_bed(state: u32) -> bool {
    crate::state::name(state) == "minecraft:straw_bed"
}

/// Removes both halves of a bed and explodes in its place, straw beds only fall apart.
pub fn blow_up_bed(level: &mut dyn Level, head_pos: Pos, head: u32) {
    if is_straw_bed(head) {
        break_straw_bed(level, head_pos);
        return;
    }
    let foot = offset(head_pos, facing(head).opposite());
    crate::update::remove_block(level, head_pos, false);
    if same_block(level.block(foot), head) {
        crate::update::remove_block(level, foot, false);
    }
    let c = head_pos.map(|v| f64::from(v) + 0.5);
    let gone = (head_pos, head);
    level.explode(c, 5.0, true, "minecraft:bad_respawn_point", None, gone);
}

/// Takes a straw bed apart with its sound.
pub fn break_straw_bed(level: &mut dyn Level, pos: Pos) {
    if !is_straw_bed(level.block(pos)) {
        return;
    }
    let c = pos.map(|v| f64::from(v) + 0.5);
    level.sound(c, "minecraft:block.straw_bed.break_leave", 1.0, 1.0);
    crate::update::set_block(level, pos, 0, flags::ALL);
}

impl Behaviour for Bed {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let f = ctx.horizontal_facing();
        let other = level.block(offset(ctx.pos, f));
        behaviour(other)
            .can_be_replaced(other, ctx)
            .then(|| with_dir(default, "facing", f))
    }
    fn placed_by(&self, level: &mut dyn Level, state: u32, pos: Pos, _p: Option<i32>) {
        let other = offset(pos, facing(state));
        crate::update::set_block(level, other, with(state, "part", "head"), flags::ALL);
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
        if dir == bed_dir(state) {
            if same_block(n, state) && prop(n, "part") != prop(state, "part") {
                with_flag(state, "occupied", flag(n, "occupied"))
            } else {
                0
            }
        } else {
            state
        }
    }
    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _player: i32,
        creative: bool,
    ) {
        if creative && prop(state, "part") == Some("foot") {
            let head = offset(pos, bed_dir(state));
            let h = level.block(head);
            if same_block(h, state) && prop(h, "part") == Some("head") {
                crate::update::set_block(level, head, 0, 35);
                level.level_event(2001, head, h as i32);
            }
        }
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        let part = prop(state, "part");
        let other = level.block(offset(pos, bed_dir(state)));
        if !(same_block(other, state) && prop(other, "part") != part) {
            return UseResult::Consume;
        }
        let (head_pos, head) = if part == Some("head") {
            (pos, state)
        } else {
            (offset(pos, facing(state)), other)
        };
        // The game knows the bed rule of the dimension.
        ctx.actions.push(if flag(head, "occupied") {
            UseAction::BedTaken { pos: head_pos }
        } else {
            UseAction::Sleep { pos: head_pos }
        });
        UseResult::Success
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        default_entity(state)
    }
}
