// Repeaters and comparators.

use super::{control_input_signal, face_rigid, is_conductor, is_diode, priority, signal};
use crate::behaviour::{Behaviour, PlaceContext, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, block_id};
use crate::update::{
    drop_resources, neighbor_changed, remove_block, set_block, update_neighbors_at,
    update_neighbors_except,
};
use magnetite_nbt::Tag;
use magnetite_world::BlockEntity;

struct Diode {
    comparator: bool,
}

static REPEATER: Diode = Diode { comparator: false };
static COMPARATOR: Diode = Diode { comparator: true };

pub(super) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    match name {
        "repeater" => Some(&REPEATER),
        "comparator" => Some(&COMPARATOR),
        _ => None,
    }
}

fn facing(s: u32) -> Dir {
    state::prop(s, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

fn output_signal(level: &dyn Level, pos: Pos) -> i32 {
    level
        .block_entity(pos)
        .and_then(|be| be.data.get("OutputSignal"))
        .and_then(Tag::as_i64)
        .unwrap_or(0) as i32
}

fn set_output_signal(level: &mut dyn Level, pos: Pos, value: i32) {
    if level.block_entity(pos).is_none() {
        level.set_block_entity(pos, BlockEntity::new("minecraft:comparator"));
    }
    if let Some(be) = level.block_entity_mut(pos) {
        be.data.insert("OutputSignal".into(), Tag::Int(value));
    }
}

impl Diode {
    fn delay(&self, s: u32) -> i32 {
        if self.comparator {
            2
        } else {
            state::int(s, "delay") * 2
        }
    }

    fn can_survive_on(&self, level: &dyn Level, pos: Pos) -> bool {
        face_rigid(level, pos, Dir::Up)
    }

    fn is_locked(&self, level: &dyn Level, pos: Pos, s: u32) -> bool {
        !self.comparator && self.alternate_signal(level, pos, s) > 0
    }

    fn alternate_signal(&self, level: &dyn Level, pos: Pos, s: u32) -> i32 {
        let f = facing(s);
        let cw = f.clockwise();
        let ccw = f.counter_clockwise();
        let only = !self.comparator;
        control_input_signal(level, offset(pos, cw), cw, only).max(control_input_signal(
            level,
            offset(pos, ccw),
            ccw,
            only,
        ))
    }

    fn base_input(&self, level: &dyn Level, pos: Pos, s: u32) -> i32 {
        let f = facing(s);
        let target = offset(pos, f);
        let input = signal(level, target, f);
        if input >= 15 {
            return input;
        }
        let ts = level.block(target);
        input.max(if state::is(ts, "minecraft:redstone_wire") {
            state::int(ts, "power")
        } else {
            0
        })
    }

    fn input_signal(&self, level: &dyn Level, pos: Pos, s: u32) -> i32 {
        let mut result = self.base_input(level, pos, s);
        if !self.comparator {
            return result;
        }
        let f = facing(s);
        let mut target = offset(pos, f);
        let ts = level.block(target);
        if let Some(a) = super::analog_output_toward(level, ts, target, f.opposite()) {
            result = a;
        } else if result < 15 && is_conductor(ts) {
            target = offset(target, f);
            let ts = level.block(target);
            let block = super::analog_output_toward(level, ts, target, f.opposite());
            // An item frame on the far side counts as well.
            if let Some(a) = level.item_frame_signal(target, f).max(block) {
                result = a;
            }
        }
        result
    }

    fn should_turn_on(&self, level: &dyn Level, pos: Pos, s: u32) -> bool {
        let input = self.input_signal(level, pos, s);
        if !self.comparator {
            return input > 0;
        }
        if input == 0 {
            return false;
        }
        let side = self.alternate_signal(level, pos, s);
        input > side || (input == side && state::prop(s, "mode") == Some("compare"))
    }

    fn calculate_output(&self, level: &dyn Level, pos: Pos, s: u32) -> i32 {
        let input = self.input_signal(level, pos, s);
        if input == 0 {
            return 0;
        }
        let side = self.alternate_signal(level, pos, s);
        if side > input {
            0
        } else if state::prop(s, "mode") == Some("subtract") {
            input - side
        } else {
            input
        }
    }

    fn output_signal(&self, level: &dyn Level, pos: Pos, _s: u32) -> i32 {
        if self.comparator {
            output_signal(level, pos)
        } else {
            15
        }
    }

    fn should_prioritize(&self, level: &dyn Level, pos: Pos, s: u32) -> bool {
        let d = facing(s).opposite();
        let opp = level.block(offset(pos, d));
        is_diode(opp) && facing(opp) != d
    }

    fn update_neighbors_in_front(&self, level: &mut dyn Level, pos: Pos, s: u32) {
        let f = facing(s);
        let behind = offset(pos, f.opposite());
        let id = block_id(s);
        neighbor_changed(level, behind, id);
        update_neighbors_except(level, behind, id, f);
    }

    fn check_tick_on_neighbor(&self, level: &mut dyn Level, pos: Pos, s: u32) {
        let id = block_id(s);
        if self.comparator {
            if !level.will_tick_this_tick(pos, id) {
                crate::container_loot::unpack_behind(level, pos, facing(s));
                let out = self.calculate_output(level, pos, s);
                let old = output_signal(level, pos);
                if out != old || state::flag(s, "powered") != self.should_turn_on(level, pos, s) {
                    let p = if self.should_prioritize(level, pos, s) {
                        priority::HIGH
                    } else {
                        priority::NORMAL
                    };
                    level.schedule_tick(pos, id, 2, p);
                }
            }
            return;
        }
        if self.is_locked(level, pos, s) {
            return;
        }
        let on = state::flag(s, "powered");
        let turn_on = self.should_turn_on(level, pos, s);
        if on != turn_on && !level.will_tick_this_tick(pos, id) {
            let mut p = priority::HIGH;
            if self.should_prioritize(level, pos, s) {
                p = priority::EXTREMELY_HIGH;
            } else if on {
                p = priority::VERY_HIGH;
            }
            level.schedule_tick(pos, id, self.delay(s), p);
        }
    }

    fn refresh_output_state(&self, level: &mut dyn Level, pos: Pos, s: u32) {
        crate::container_loot::unpack_behind(level, pos, facing(s));
        let out = self.calculate_output(level, pos, s);
        let old = output_signal(level, pos);
        set_output_signal(level, pos, out);
        if old != out || state::prop(s, "mode") == Some("compare") {
            let source_on = self.should_turn_on(level, pos, s);
            let is_on = state::flag(s, "powered");
            if is_on != source_on && !crate::plugin::switches_fully(pos, source_on) {
                return;
            }
            if is_on && !source_on {
                set_block(level, pos, state::with_flag(s, "powered", false), 2);
            } else if !is_on && source_on {
                set_block(level, pos, state::with_flag(s, "powered", true), 2);
            }
            self.update_neighbors_in_front(level, pos, s);
        }
    }
}

impl Behaviour for Diode {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let s = state::with(default, "facing", ctx.horizontal_facing().opposite().name());
        if self.comparator {
            Some(s)
        } else {
            let locked = self.is_locked(level, ctx.pos, s);
            Some(state::with_flag(s, "locked", locked))
        }
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        dir: Dir,
        neighbor_pos: Pos,
        _neighbor: u32,
    ) -> u32 {
        if dir == Dir::Down && !self.can_survive_on(level, neighbor_pos) {
            return 0;
        }
        if !self.comparator && dir.axis() != facing(s).axis() {
            return state::with_flag(s, "locked", self.is_locked(level, pos, s));
        }
        s
    }

    fn can_survive(&self, level: &dyn Level, _s: u32, pos: Pos) -> bool {
        self.can_survive_on(level, offset(pos, Dir::Down))
    }

    fn placed_by(&self, level: &mut dyn Level, s: u32, pos: Pos, _player: Option<i32>) {
        if self.comparator {
            crate::container_loot::unpack_behind(level, pos, facing(s));
        }
        if self.should_turn_on(level, pos, s) {
            level.schedule_tick(pos, block_id(s), 1, 0);
        }
    }

    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, _old: u32, _moved: bool) {
        self.update_neighbors_in_front(level, pos, s);
    }

    fn affect_neighbors_after_removal(&self, level: &mut dyn Level, s: u32, pos: Pos, moved: bool) {
        if !moved {
            self.update_neighbors_in_front(level, pos, s);
        }
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        if self.comparator {
            self.refresh_output_state(level, pos, s);
            return;
        }
        if self.is_locked(level, pos, s) {
            return;
        }
        let on = state::flag(s, "powered");
        let turn_on = self.should_turn_on(level, pos, s);
        if (!on || !turn_on) && !crate::plugin::switches_fully(pos, !on) {
            return;
        }
        if on && !turn_on {
            set_block(level, pos, state::with_flag(s, "powered", false), 2);
        } else if !on {
            set_block(level, pos, state::with_flag(s, "powered", true), 2);
            if !turn_on {
                level.schedule_tick(pos, block_id(s), self.delay(s), priority::VERY_HIGH);
            }
        }
    }

    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        let id = block_id(s);
        if block_id(level.block(pos)) != id {
            return;
        }
        if self.can_survive(level, s, pos) {
            self.check_tick_on_neighbor(level, pos, s);
        } else {
            drop_resources(level, s, pos);
            remove_block(level, pos, false);
            for d in Dir::ALL {
                update_neighbors_at(level, offset(pos, d), id);
            }
        }
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn signal(&self, level: &dyn Level, s: u32, pos: Pos, dir: Dir) -> i32 {
        if facing(s) == dir && state::flag(s, "powered") {
            self.output_signal(level, pos, s)
        } else {
            0
        }
    }

    fn direct_signal(&self, level: &dyn Level, s: u32, pos: Pos, dir: Dir) -> i32 {
        self.signal(level, s, pos, dir)
    }

    fn wire_connects(&self, s: u32, dir: Option<Dir>) -> bool {
        if self.comparator {
            return dir.is_some();
        }
        let f = facing(s);
        dir.is_some_and(|d| d == f || d == f.opposite())
    }

    fn use_without_item(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if self.comparator {
            let subtract = state::prop(s, "mode") != Some("subtract");
            let new = state::with(s, "mode", if subtract { "subtract" } else { "compare" });
            let pitch = if subtract { 0.55 } else { 0.5 };
            level.sound_by(
                Some(ctx.player),
                [
                    pos[0] as f64 + 0.5,
                    pos[1] as f64 + 0.5,
                    pos[2] as f64 + 0.5,
                ],
                "minecraft:block.comparator.click",
                0.3,
                pitch,
            );
            set_block(level, pos, new, 2);
            if block_id(level.block(pos)) == block_id(s) {
                self.refresh_output_state(level, pos, new);
            }
        } else {
            let delay = state::int(s, "delay") % 4 + 1;
            set_block(level, pos, state::with_int(s, "delay", delay), 3);
        }
        UseResult::Success
    }

    fn new_block_entity(&self, _s: u32) -> Option<BlockEntity> {
        self.comparator.then(|| {
            let mut be = BlockEntity::new("minecraft:comparator");
            be.data.insert("OutputSignal".into(), Tag::Int(0));
            be
        })
    }
}
