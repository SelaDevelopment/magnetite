// Observers.

use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, block_id};
use crate::update::{neighbor_changed, set_block, update_neighbors_except};

struct Observer;

pub(super) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    (name == "observer").then_some(&Observer as &dyn Behaviour)
}

fn facing(s: u32) -> Dir {
    state::prop(s, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::South)
}

fn update_neighbors_in_front(level: &mut dyn Level, pos: Pos, s: u32) {
    let f = facing(s);
    let behind = offset(pos, f.opposite());
    let id = block_id(s);
    neighbor_changed(level, behind, id);
    update_neighbors_except(level, behind, id, f);
}

impl Behaviour for Observer {
    fn placement_state(&self, _level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(state::with(
            default,
            "facing",
            ctx.nearest_looking_direction().name(),
        ))
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        if !crate::plugin::switches_fully(pos, !state::flag(s, "powered")) {
            return;
        }
        if state::flag(s, "powered") {
            set_block(level, pos, state::with_flag(s, "powered", false), 2);
        } else {
            set_block(level, pos, state::with_flag(s, "powered", true), 2);
            level.schedule_tick(pos, block_id(s), 2, 0);
        }
        update_neighbors_in_front(level, pos, s);
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        dir: Dir,
        _neighbor_pos: Pos,
        _neighbor: u32,
    ) -> u32 {
        if facing(s) == dir && !state::flag(s, "powered") {
            let id = block_id(s);
            if !level.has_scheduled_tick(pos, id) {
                level.schedule_tick(pos, id, 2, 0);
            }
        }
        s
    }

    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, old: u32, _moved: bool) {
        if block_id(old) != block_id(s)
            && state::flag(s, "powered")
            && !level.has_scheduled_tick(pos, block_id(s))
        {
            let new = state::with_flag(s, "powered", false);
            set_block(level, pos, new, 18);
            update_neighbors_in_front(level, pos, new);
        }
    }

    fn affect_neighbors_after_removal(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _moved: bool,
    ) {
        if state::flag(s, "powered") && level.has_scheduled_tick(pos, block_id(s)) {
            update_neighbors_in_front(level, pos, state::with_flag(s, "powered", false));
        }
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn wire_connects(&self, s: u32, dir: Option<Dir>) -> bool {
        dir == Some(facing(s))
    }

    fn signal(&self, _level: &dyn Level, s: u32, _pos: Pos, dir: Dir) -> i32 {
        if facing(s) == dir && state::flag(s, "powered") {
            15
        } else {
            0
        }
    }

    fn direct_signal(&self, level: &dyn Level, s: u32, pos: Pos, dir: Dir) -> i32 {
        self.signal(level, s, pos, dir)
    }
}
