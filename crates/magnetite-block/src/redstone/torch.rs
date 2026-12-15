// Redstone torches with burnout.

use super::{face_center, face_sturdy, has_signal};
use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{self, block_id};
use crate::update::{set_block, update_neighbors_at};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

struct Torch {
    wall: bool,
}

static STANDING: Torch = Torch { wall: false };
static WALL: Torch = Torch { wall: true };

pub(super) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    match name {
        "redstone_torch" => Some(&STANDING),
        "redstone_wall_torch" => Some(&WALL),
        _ => None,
    }
}

type Toggles = HashMap<(String, Pos), Vec<i64>>;

fn toggles() -> &'static Mutex<Toggles> {
    static T: OnceLock<Mutex<Toggles>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}

// Records a toggle and tells when the torch toggled eight times in sixty ticks.
fn toggled_too_frequently(level: &dyn Level, pos: Pos, add: bool) -> bool {
    let now = level.game_time();
    let mut map = toggles().lock().unwrap_or_else(|e| e.into_inner());
    let key = (level.dimension().to_owned(), pos);
    let list = map.entry(key.clone()).or_default();
    list.retain(|&t| now - t <= 60);
    if add {
        list.push(now);
    }
    let result = list.len() >= 8;
    if list.is_empty() {
        map.remove(&key);
    }
    result
}

impl Torch {
    fn has_neighbor_signal(&self, level: &dyn Level, s: u32, pos: Pos) -> bool {
        if self.wall {
            let opposite = facing(s).opposite();
            has_signal(level, offset(pos, opposite), opposite)
        } else {
            has_signal(level, offset(pos, Dir::Down), Dir::Down)
        }
    }

    fn notify_neighbors(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        let id = block_id(s);
        for d in Dir::ALL {
            update_neighbors_at(level, offset(pos, d), id);
        }
    }
}

fn facing(s: u32) -> Dir {
    state::prop(s, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

impl Behaviour for Torch {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        if !self.wall {
            return Some(default);
        }
        for d in ctx.nearest_looking_directions() {
            if d.is_horizontal() {
                let s = state::with(default, "facing", d.opposite().name());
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
        s: u32,
        pos: Pos,
        dir: Dir,
        _neighbor_pos: Pos,
        _neighbor: u32,
    ) -> u32 {
        let lost = if self.wall {
            dir.opposite() == facing(s)
        } else {
            dir == Dir::Down
        };
        if lost && !self.can_survive(level, s, pos) {
            0
        } else {
            s
        }
    }

    fn can_survive(&self, level: &dyn Level, s: u32, pos: Pos) -> bool {
        if self.wall {
            let f = facing(s);
            face_sturdy(level, offset(pos, f.opposite()), f)
        } else {
            face_center(level, offset(pos, Dir::Down), Dir::Up)
        }
    }

    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, _old: u32, _moved: bool) {
        self.notify_neighbors(level, s, pos);
    }

    fn affect_neighbors_after_removal(&self, level: &mut dyn Level, s: u32, pos: Pos, moved: bool) {
        if !moved {
            self.notify_neighbors(level, s, pos);
        }
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        let signal = self.has_neighbor_signal(level, s, pos);
        if state::flag(s, "lit") {
            if signal && crate::plugin::switches_fully(pos, false) {
                set_block(level, pos, state::with_flag(s, "lit", false), 3);
                if toggled_too_frequently(level, pos, true) {
                    level.level_event(1502, pos, 0);
                    let id = block_id(level.block(pos));
                    level.schedule_tick(pos, id, 160, 0);
                }
            }
        } else if !signal
            && !toggled_too_frequently(level, pos, false)
            && crate::plugin::switches_fully(pos, true)
        {
            set_block(level, pos, state::with_flag(s, "lit", true), 3);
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
        if state::flag(s, "lit") == self.has_neighbor_signal(level, s, pos)
            && !level.will_tick_this_tick(pos, id)
        {
            level.schedule_tick(pos, id, 2, 0);
        }
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn direct_signal(&self, level: &dyn Level, s: u32, pos: Pos, dir: Dir) -> i32 {
        if dir == Dir::Down {
            self.signal(level, s, pos, dir)
        } else {
            0
        }
    }

    fn signal(&self, _level: &dyn Level, s: u32, _pos: Pos, dir: Dir) -> i32 {
        let blocked = if self.wall {
            facing(s) == dir
        } else {
            dir == Dir::Up
        };
        if !blocked && state::flag(s, "lit") {
            15
        } else {
            0
        }
    }
}
