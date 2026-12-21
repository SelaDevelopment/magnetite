// Shulkers that cling to blocks and open their shells.

use crate::ADD_VALUE;
use crate::attributes::Modifier;
use crate::entity::{DamageSource, Effect, Entity, GameOp, Level};
use crate::gameevent::{GameEvent, containing};
use crate::math::{Aabb, Vec3, mth};
use magnetite_data::blocks;
use magnetite_data::entity_data::shulker;
use magnetite_protocol::types::MetaValue;
use std::f64::consts::PI;

/// Armor a closed shell adds.
const COVERED: &str = "minecraft:covered";
const COVER: f64 = 20.0;
/// How far a shell moves in one tick.
const STEP: f32 = 0.05;
/// Down, up, north, south, west and east.
pub(super) const STEPS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];

/// The shell of a shulker.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shell {
    /// How far it stands open from zero to one.
    open: f32,
    /// The block the shulker was in last tick.
    pub(super) cell: Option<[i32; 3]>,
}

// How far an open shell reaches out of its block.
fn reach(open: f32) -> f32 {
    0.5 - mth::sin(f64::from(0.5 + open) * PI) * 0.5
}

/// A vector of a length in a direction.
pub fn along(dir: u8, by: f64) -> Vec3 {
    let [x, y, z] = STEPS[usize::from(dir) % 6].map(f64::from);
    Vec3::new(x * by, y * by, z * by)
}

/// The slab a lid sweeps through between two reaches.
pub fn lid_sweep(feet: Vec3, scale: f64, dir: u8, from: f64, to: f64) -> Aabb {
    let cube = Aabb::of_entity(feet, scale as f32, scale as f32);
    let (mut lo, mut hi) = (cube.min.to_array(), cube.max.to_array());
    let axis = [1, 1, 2, 2, 0, 0][usize::from(dir) % 6];
    let (near, far) = ((1.0 + from) * scale, (1.0 + to) * scale);
    if dir & 1 == 1 {
        let base = lo[axis];
        (lo[axis], hi[axis]) = (base + near, base + far);
    } else {
        let base = hi[axis];
        (lo[axis], hi[axis]) = (base - far, base - near);
    }
    Aabb::new(Vec3::from_array(lo), Vec3::from_array(hi))
}

impl<P> Entity<P> {
    /// How far the shell of a shulker is told to open.
    pub(super) fn peek(&self) -> i8 {
        match self.meta.get(shulker::DATA_PEEK_ID.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        }
    }

    // Arrows and tridents bounce off a closed shell.
    pub(super) fn shell_stops(&self, src: &DamageSource) -> bool {
        self.kind.name == "minecraft:shulker"
            && self.peek() == 0
            && matches!(src.type_name(), "minecraft:arrow" | "minecraft:trident")
    }

    /// The side a shulker holds on to.
    pub(super) fn attach_face(&self) -> u8 {
        match self.meta.get(shulker::DATA_ATTACH_FACE_ID.index) {
            Some(MetaValue::Direction(d)) => *d as u8,
            _ => 0,
        }
    }

    /// Holds on to the ground below.
    pub fn cling_to_ground(&mut self) {
        self.set_attach_face(0);
    }

    pub(super) fn set_attach_face(&mut self, face: u8) {
        let face = MetaValue::Direction(i32::from(face));
        self.meta.set(shulker::DATA_ATTACH_FACE_ID.index, face);
    }

    /// Where the shell of a shulker opens to and how far it reaches.
    pub(crate) fn shell_reach(&self) -> (u8, f32) {
        let open = self.mob().map_or(0.0, |m| m.x.shell.open);
        (self.attach_face() ^ 1, reach(open))
    }

    /// How much taller an open shell makes a shulker on the ground.
    pub(crate) fn shell_height(&self) -> f32 {
        let open = self.mob().map_or(0.0, |m| m.x.shell.open);
        if self.attach_face() == 0 {
            1.0 + open
        } else {
            1.0
        }
    }

    /// Opens or closes a shulker shell.
    pub(crate) fn set_peek(&mut self, amount: i32, fx: &mut Vec<Effect>) {
        self.remove_mob_modifier("armor", COVERED);
        let (sound, event) = if amount == 0 {
            let cover = Modifier {
                id: COVERED.into(),
                amount: COVER,
                op: ADD_VALUE,
            };
            self.add_mob_permanent_modifier("armor", cover);
            ("minecraft:entity.shulker.close", GameEvent::ContainerClose)
        } else {
            ("minecraft:entity.shulker.open", GameEvent::ContainerOpen)
        };
        self.play_sound(sound, 1.0, 1.0, fx);
        self.game_event(event, fx);
        let peek = MetaValue::Byte(amount as i8);
        self.meta.set(shulker::DATA_PEEK_ID.index, peek);
    }

    // True when a shulker may hold on to a side of a block.
    fn can_cling(&self, level: &impl Level, at: [i32; 3], face: u8) -> bool {
        let state = level.block(at[0], at[1], at[2]);
        let own = containing(self.pos.to_array()) == at;
        let piston =
            |s| blocks::block_of_state(s).is_some_and(|b| b.name == "minecraft:moving_piston");
        let pushed = own && piston(state);
        if !blocks::is_air_state(state) && !pushed {
            return false;
        }
        let d = STEPS[usize::from(face)];
        let wall = level.block(at[0] + d[0], at[1] + d[1], at[2] + d[2]);
        if !blocks::face_full(wall, face ^ 1) {
            return false;
        }
        let feet = Vec3::new(
            f64::from(at[0]) + 0.5,
            f64::from(at[1]),
            f64::from(at[2]) + 0.5,
        );
        // An open shell needs room.
        let scale = self.size().width;
        let cube = Aabb::of_entity(feet, scale, scale);
        let open = cube.expand_towards(along(face ^ 1, f64::from(scale)));
        self.no_collision(level, &open.deflate(1.0e-6))
    }

    /// True while a shulker may stay where it is.
    pub(super) fn clings(&self, level: &impl Level) -> bool {
        self.can_cling(level, containing(self.pos.to_array()), self.attach_face())
    }

    /// The first side of a block a shulker may hold on to.
    pub(super) fn cling_side(&self, level: &impl Level, at: [i32; 3]) -> Option<u8> {
        (0..6).find(|&face| self.can_cling(level, at, face))
    }

    /// Keeps a shulker in its block and moves its shell.
    pub(super) fn tick_shulker(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        self.vel = Vec3::ZERO;
        let riding = self.vehicle.is_some();
        if riding {
            self.set_attach_face(0);
        } else {
            let p = self.pos;
            let at = Vec3::new(p.x.floor() + 0.5, (p.y + 0.5).floor(), p.z.floor() + 0.5);
            if at != p {
                self.pos = at;
                self.needs_sync = true;
            }
        }
        let here = containing(self.pos.to_array());
        let before = self.m().x.shell.cell.replace(here);
        if before.is_some_and(|b| b != here) {
            let shut = MetaValue::Byte(0);
            self.meta.set(shulker::DATA_PEEK_ID.index, shut);
        }
        if !riding && !self.can_cling(level, here, self.attach_face()) {
            match self.cling_side(level, here) {
                Some(face) => self.set_attach_face(face),
                None => {
                    self.shulker_teleport(level, fx);
                }
            }
        }
        let goal = f32::from(self.peek()) * 0.01;
        let open = self.m().x.shell.open;
        if open != goal {
            let next = if open < goal {
                (open + STEP).min(goal)
            } else {
                (open - STEP).max(goal)
            };
            self.m().x.shell.open = next;
            self.shell_push(reach(open), reach(next), fx);
        }
    }

    // Pushes away what stands in front of an opening shell.
    fn shell_push(&mut self, from: f32, to: f32, fx: &mut Vec<Effect>) {
        if to <= from {
            return;
        }
        let scale = f64::from(self.size().width);
        let dir = self.attach_face() ^ 1;
        let (from, to) = (f64::from(from), f64::from(to));
        fx.push(Effect::Game(GameOp::Shove {
            by: self.id,
            area: lid_sweep(self.pos, scale, dir, from, to),
            step: along(dir, (to - from) * scale),
        }));
    }
}

#[cfg(test)]
#[path = "shulker_tests.rs"]
mod tests;
