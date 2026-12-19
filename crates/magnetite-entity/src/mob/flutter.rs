// Where flying mobs go.

use super::control::in_block_tag;
use super::nav;
use super::random_pos::{HALF_PI, bottom_center, direction_within, walk_value};
use crate::entity::{Entity, Level};
use crate::gameevent::containing;
use crate::math::{Vec3, mth};
use magnetite_data::blocks;
use magnetite_data::dims::y_range;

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
    hover_over(e, level, way).or_else(|| air_ahead(e, level, way, (8, 4, -2), HALF_PI))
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

// A random block in a direction inside the world and the home.
fn ahead<P>(
    e: &mut Entity<P>,
    way: Vec3,
    (h, v, rise): (i32, i32, i32),
    turn: f64,
) -> Option<[i32; 3]> {
    let d = direction_within(&mut e.rng, (0.0, f64::from(h)), v, way, turn)?;
    let p = e.step_to(f64::from(h), [d[0], d[1] + rise, d[2]]);
    let (low, high) = y_range(e.dim);
    let outside = e.home_limits(f64::from(h)) && !e.within_home(p);
    (!outside && (low..=high).contains(&p[1])).then_some(p)
}

// A place a little above the ground ahead.
fn hover_spot<P>(e: &mut Entity<P>, level: &impl Level) -> Option<Vec3> {
    let way = mth::view_vector(e.yaw, e.pitch);
    hover_over(e, level, way)
}

// A place a little above the ground in a direction.
fn hover_over<P>(e: &mut Entity<P>, level: &impl Level, way: Vec3) -> Option<Vec3> {
    let (_, high) = y_range(e.dim);
    best_of_ten(e, level, |e| {
        let mut p = ahead(e, way, (8, 7, 0), HALF_PI)?;
        if !nav::stable(e, level, p) {
            return None;
        }
        let above = e.rng.next_int(3) + 1;
        while p[1] <= high && nav::is_solid(level, p) {
            p[1] += 1;
        }
        let free = (1..=above)
            .take_while(|i| !nav::is_solid(level, [p[0], p[1] + i, p[2]]))
            .last();
        p[1] += free.unwrap_or(0);
        (!nav::has_malus(e, level, p)).then_some(p)
    })
}

// A place in the air ahead.
fn air_spot<P>(e: &mut Entity<P>, level: &impl Level) -> Option<Vec3> {
    let way = mth::view_vector(e.yaw, e.pitch);
    air_ahead(e, level, way, (8, 4, -2), HALF_PI)
}

/// A free place in the air in a direction.
pub(super) fn air_ahead<P>(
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
        (!nav::has_malus(e, level, p)).then_some(p)
    })
}

#[cfg(test)]
#[path = "flutter_tests.rs"]
mod tests;
