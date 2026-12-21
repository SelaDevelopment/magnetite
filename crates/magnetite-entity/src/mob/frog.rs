// Frogs carry their spawn to water and lay it there.

use super::nav;
use super::random_pos::bottom_center;
use crate::entity::{Effect, Entity, GameOp, Level};
use crate::entity_events::{Who, change_block};
use crate::gameevent::{GameEvent, center};
use crate::math::Vec3;
use magnetite_data::blocks::{self, Fluid, collision_boxes, fluid};
use magnetite_nbt::{Compound, Tag};

const SIDES: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];
const RANGE: i32 = 8;
/// Ticks between two searches for a shore.
const SEARCH_EVERY: u64 = 40;
const MEMORY: &str = "minecraft:is_pregnant";
/// Sound source of blocks.
const BLOCKS: i32 = 4;

/// A pregnant frog walks to land next to water.
#[derive(Debug, Clone, Copy, Default)]
pub struct FindShore {
    next: u64,
    target: [i32; 3],
}

fn still_water(state: u32) -> bool {
    fluid(state) == Fluid::Water
        && blocks::block_of_state(state)
            .is_none_or(|b| b.name != "minecraft:water" || b.first_state == state)
}

fn air(state: u32) -> bool {
    blocks::block_of_state(state).is_some_and(|b| b.name.ends_with("air"))
}

// The closest land with open water at one side.
fn shore(level: &impl Level, me: [i32; 3]) -> Option<[i32; 3]> {
    let around = || -RANGE..=RANGE;
    let mut best: Option<(i32, [i32; 3])> = None;
    for (x, z) in around().flat_map(|x| around().map(move |z| (x, z))) {
        for y in around().filter(|_| x != 0 || z != 0) {
            let far = x.abs() + y.abs() + z.abs();
            if best.is_some_and(|b| b.0 <= far) {
                continue;
            }
            let at = [me[0] + x, me[1] + y, me[2] + z];
            let stands = collision_boxes(level.block(at[0], at[1], at[2])).is_empty()
                && !collision_boxes(level.block(at[0], at[1] - 1, at[2])).is_empty();
            let wet = |s: &[i32; 2]| {
                air(level.block(at[0] + s[0], at[1], at[2] + s[1]))
                    && still_water(level.block(at[0] + s[0], at[1] - 1, at[2] + s[1]))
            };
            if stands && SIDES.iter().any(wet) {
                best = Some((far, at));
            }
        }
    }
    best.map(|b| b.1)
}

impl FindShore {
    pub(crate) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        let at = e.block_pos();
        let busy = !e.pregnant() || e.m().x.target.is_some() || !e.m().nav.is_done();
        if busy || still_water(level.block(at[0], at[1], at[2])) || level.tick() < self.next {
            return false;
        }
        self.next = level.tick() + SEARCH_EVERY;
        match shore(level, at) {
            Some(p) => {
                self.target = p;
                true
            }
            None => false,
        }
    }

    pub(crate) fn can_continue<P>(&self, e: &mut Entity<P>) -> bool {
        e.pregnant() && e.m().x.target.is_none() && !e.m().nav.is_done()
    }

    pub(crate) fn start<P>(&self, e: &mut Entity<P>, level: &impl Level) {
        nav::move_to(e, level, bottom_center(self.target), 1.0);
    }
}

impl<P> Entity<P> {
    /// True for a frog that carries spawn.
    pub fn pregnant(&self) -> bool {
        self.mob().is_some_and(|m| m.x.pregnant)
    }

    /// Makes a frog carry spawn or forget it.
    pub fn set_pregnant(&mut self, on: bool) {
        if let Some(m) = self.mob_mut() {
            m.x.pregnant = on;
        }
    }

    /// Lays frogspawn on water beside the frog.
    pub(crate) fn lay_spawn(&mut self, level: &impl Level, fx: &mut Vec<Effect>) {
        if !self.pregnant() || self.in_water || !self.on_ground || self.m().x.target.is_some() {
            return;
        }
        // It only lays on its way somewhere.
        if self.m().nav.is_done() {
            return;
        }
        let at = self.block_pos();
        let spot = SIDES
            .iter()
            .map(|s| [at[0] + s[0], at[1], at[2] + s[1]])
            .find(|p| {
                let below = level.block(p[0], p[1] - 1, p[2]);
                still_water(below)
                    && collision_boxes(below).is_empty()
                    && air(level.block(p[0], p[1], p[2]))
            });
        let Some(pos) = spot else { return };
        self.set_pregnant(false);
        let Some(to) = blocks::default_state("frogspawn") else {
            return;
        };
        if change_block(Who::of(self), pos, to) {
            return;
        }
        fx.push(Effect::Game(GameOp::SetBlock {
            pos,
            from: level.block(pos[0], pos[1], pos[2]),
            to,
        }));
        self.game_event_at(GameEvent::BlockPlace, center(pos), Some(to), fx);
        let seed = self.rng.next_long();
        let here = Vec3::new(self.pos.x, self.pos.y, self.pos.z);
        let sound = "minecraft:entity.frog.lay_spawn";
        if let Some(packet) = crate::sound::sound_packet(sound, BLOCKS, here, 1.0, 1.0, seed) {
            fx.push(Effect::Sound { pos: here, packet });
        }
    }

    /// Writes that a frog carries spawn.
    pub(crate) fn save_frog(&self, tag: &mut Compound) {
        if !self.pregnant() {
            return;
        }
        let wrap = |key: &str, inner: Compound| {
            let mut c = Compound::new();
            c.insert(key.into(), Tag::Compound(inner));
            c
        };
        let memory = wrap("value", Compound::new());
        super::memories::remember(tag, wrap(MEMORY, memory));
    }

    /// Reads what save_frog wrote.
    pub(crate) fn load_frog(&mut self, tag: &Compound) {
        let on = tag
            .get("Brain")
            .and_then(Tag::as_compound)
            .and_then(|b| b.get("memories"))
            .and_then(Tag::as_compound)
            .is_some_and(|m| m.contains_key(MEMORY));
        self.set_pregnant(on);
    }
}

#[cfg(test)]
#[path = "frog_tests.rs"]
mod tests;
