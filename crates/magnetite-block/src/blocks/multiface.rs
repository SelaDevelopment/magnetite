// Blocks with a flag per face.

use super::util::*;
use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, flag, with_flag};

const FACES: [Dir; 6] = Dir::ALL;

fn can_attach(level: &dyn Level, pos: Pos, dir: Dir) -> bool {
    can_attach_state(level.block(offset(pos, dir)), dir)
}

fn can_attach_state(n: u32, dir: Dir) -> bool {
    face_sturdy(n, dir.opposite()) || face_covers_part(n, dir.opposite(), 0, 0, 16, 16)
}

fn has_face(state: u32, dir: Dir) -> bool {
    flag(state, dir.name())
}

fn any_face(state: u32) -> bool {
    FACES.into_iter().any(|d| has_face(state, d))
}

/// Sculk veins and other blocks with a flag per face.
pub struct Multiface;

impl Behaviour for Multiface {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let old = level.block(ctx.pos);
        for d in ctx.nearest_looking_directions() {
            if !state::has(default, d.name()) || (same_block(old, default) && has_face(old, d)) {
                continue;
            }
            if !can_attach_state(level.block(offset(ctx.pos, d)), d) {
                continue;
            }
            let base = if same_block(old, default) {
                old
            } else if is_water_source(old) {
                with_flag(default, "waterlogged", true)
            } else {
                default
            };
            return Some(with_flag(base, d.name(), true));
        }
        None
    }
    fn can_be_replaced(&self, state: u32, ctx: &PlaceContext) -> bool {
        let same = magnetite_data::block_data::item(state) == Some(item_name(&ctx.item));
        if !same {
            return state::is_replaceable(state);
        }
        FACES
            .into_iter()
            .any(|d| state::has(state, d.name()) && !has_face(state, d))
    }
    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        let mut any = false;
        for d in FACES {
            if has_face(state, d) {
                if !can_attach(level, pos, d) {
                    return false;
                }
                any = true;
            }
        }
        any
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        if !any_face(state) {
            return 0;
        }
        if has_face(state, dir) && !can_attach_state(n, dir) {
            let s = with_flag(state, dir.name(), false);
            return if any_face(s) { s } else { 0 };
        }
        state
    }
}
