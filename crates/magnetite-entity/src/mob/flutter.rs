// How parrots and bees fly and where they go.

use super::control::{in_block_tag, rotlerp};
use super::nav;
use super::random_pos::{HALF_PI, bottom_center, direction_within, walk_value};
use crate::entity::{Effect, Entity, Level};
use crate::gameevent::containing;
use crate::math::{Vec3, mth};
use magnetite_data::blocks;
use magnetite_data::dims::y_range;

/// Movement mode of a mob that flies between places to sit.
pub(super) const FLUTTERS: u8 = 3;

impl<P> Entity<P> {
    /// Carries a flying mob along its path.
    pub(super) fn flutter(&mut self, level: &impl Level, tick: u64, fx: &mut Vec<Effect>) {
        let aim = self.m().x.fly_to.take();
        let aim = aim.filter(|_| self.is_alive() && !self.is_sitting());
        let parrot = self.kind.name == "minecraft:parrot";
        if aim.is_some() && !parrot {
            self.float_bee();
        }
        let usual = self.m().gravity;
        let mut input = Vec3::ZERO;
        if let Some(to) = aim {
            self.m().gravity = 0.0;
            let way = to - self.pos;
            if way.length_sqr() >= 2.500000277905201e-7 {
                let turn = (way.z.atan2(way.x) * 57.2957763671875) as f32 - 90.0;
                self.yaw = rotlerp(self.yaw, turn, 90.0);
                let pace = if self.on_ground {
                    self.m().movement_speed()
                } else {
                    self.flying_speed()
                };
                let speed = self.m().nav.speed() * pace;
                self.m().speed = speed as f32;
                let up = if way.y > 0.0 { speed } else { -speed };
                input = Vec3::new(0.0, up, speed) * 0.98;
            }
        }
        self.handle_jump(level);
        self.travel(level, input, tick, fx);
        self.m().gravity = usual;
        if parrot && !self.on_ground && self.vel.y < 0.0 {
            self.vel.y *= 0.6;
        }
    }

    fn flying_speed(&self) -> f64 {
        let own = self.mob().and_then(|m| m.attrs.as_ref());
        own.map(|a| a.value("flying_speed"))
            .or_else(|| self.kind.attribute("flying_speed"))
            .unwrap_or(0.4)
    }
}

/// Where a parrot flies next.
pub(super) fn next_spot<P>(e: &mut Entity<P>, level: &impl Level) -> Option<Vec3> {
    let mut spot = None;
    if e.in_water {
        spot = nav::random_pos(e, level, 15, 15, true);
    }
    if e.rng.next_float() >= 0.001 {
        spot = tree_spot(e, level);
    }
    spot.or_else(|| hover_spot(e, level))
        .or_else(|| air_spot(e, level))
}

/// A free place above the ground or in the air ahead.
pub(super) fn open_spot<P>(e: &mut Entity<P>, level: &impl Level) -> Option<Vec3> {
    hover_spot(e, level).or_else(|| air_spot(e, level))
}

/// A place a bee flies to in a direction.
pub(super) fn bee_spot<P>(e: &mut Entity<P>, level: &impl Level, way: Vec3) -> Option<Vec3> {
    let stable = |p: [i32; 3]| !blocks::is_air_state(level.block(p[0], p[1] - 1, p[2]));
    hover_over(e, level, way, stable).or_else(|| air_ahead(e, level, way, (8, 4, -2), HALF_PI))
}

/// A dry place in the air toward a point.
pub(super) fn air_toward<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    way: Vec3,
    reach: (i32, i32, i32),
    turn: f64,
) -> Option<Vec3> {
    let wet = |p: &Vec3| {
        let [x, y, z] = containing(p.to_array());
        blocks::fluid(level.block(x, y, z)) == blocks::Fluid::Water
    };
    air_ahead(e, level, way, reach, turn).filter(|p| !wet(p))
}

// The first free place on leaves or logs around.
fn tree_spot<P>(e: &Entity<P>, level: &impl Level) -> Option<Vec3> {
    let range = |at: f64, r: f64| mth::floor(at - r)..=mth::floor(at + r);
    let empty = |p: [i32; 3]| blocks::is_air_state(level.block(p[0], p[1], p[2]));
    let seat = |p: [i32; 3]| {
        let below = level.block(p[0], p[1] - 1, p[2]);
        (nav::is_leaves(below) || in_block_tag(below, "minecraft:logs"))
            && empty(p)
            && empty([p[0], p[1] + 1, p[2]])
    };
    let here = e.block_pos();
    for z in range(e.pos.z, 3.0) {
        for y in range(e.pos.y, 6.0) {
            for x in range(e.pos.x, 3.0) {
                if [x, y, z] != here && seat([x, y, z]) {
                    return Some(bottom_center([x, y, z]));
                }
            }
        }
    }
    None
}

// The block a mob likes best out of ten tries.
fn best_of_ten<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    mut find: impl FnMut(&mut Entity<P>) -> Option<[i32; 3]>,
) -> Option<Vec3> {
    let mut best = (f64::NEG_INFINITY, None);
    for _ in 0..10 {
        if let Some(p) = find(e) {
            let value = walk_value(e, level, p);
            if value > best.0 {
                best = (value, Some(p));
            }
        }
    }
    best.1.map(bottom_center)
}

// A random block in a direction within the height of the world.
fn ahead<P>(
    e: &mut Entity<P>,
    way: Vec3,
    (h, v, rise): (i32, i32, i32),
    turn: f64,
) -> Option<[i32; 3]> {
    let d = direction_within(&mut e.rng, (0.0, f64::from(h)), v, way, turn)?;
    let off = Vec3::new(f64::from(d[0]), f64::from(d[1] + rise), f64::from(d[2]));
    let p = containing((e.pos + off).to_array());
    let (low, high) = y_range(e.dim);
    (low..=high).contains(&p[1]).then_some(p)
}

// A place a little above the ground ahead.
fn hover_spot<P>(e: &mut Entity<P>, level: &impl Level) -> Option<Vec3> {
    let way = mth::view_vector(e.yaw, e.pitch);
    hover_over(e, level, way, |p| nav::is_solid(level, p))
}

// A place a little above the ground in a direction.
fn hover_over<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    way: Vec3,
    stable: impl Fn([i32; 3]) -> bool,
) -> Option<Vec3> {
    let (_, high) = y_range(e.dim);
    best_of_ten(e, level, |e| {
        let mut p = ahead(e, way, (8, 7, 0), HALF_PI).filter(|p| stable(*p))?;
        let above = e.rng.next_int(3) + 1;
        while p[1] <= high && nav::is_solid(level, p) {
            p[1] += 1;
        }
        let free = (1..=above)
            .take_while(|i| !nav::is_solid(level, [p[0], p[1] + i, p[2]]))
            .last();
        p[1] += free.unwrap_or(0);
        (!nav::has_malus(level, p)).then_some(p)
    })
}

// A place in the air ahead.
fn air_spot<P>(e: &mut Entity<P>, level: &impl Level) -> Option<Vec3> {
    let way = mth::view_vector(e.yaw, e.pitch);
    air_ahead(e, level, way, (8, 4, -2), HALF_PI)
}

// A free place in the air in a direction.
fn air_ahead<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    way: Vec3,
    reach: (i32, i32, i32),
    turn: f64,
) -> Option<Vec3> {
    let (_, high) = y_range(e.dim);
    best_of_ten(e, level, |e| {
        let mut p = ahead(e, way, reach, turn)?;
        while p[1] <= high && nav::is_solid(level, p) {
            p[1] += 1;
        }
        (!nav::has_malus(level, p)).then_some(p)
    })
}

#[cfg(test)]
#[path = "flutter_tests.rs"]
mod tests;
