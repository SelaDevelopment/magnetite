// Random walk targets of mobs.

use super::nav;
use crate::entity::{Entity, Level};
use crate::gameevent::containing;
use crate::math::{Rng, Vec3};
use magnetite_data::blocks::{self, Fluid};

/// Half a turn to either side of a direction.
pub(crate) const HALF_PI: f64 = 1.5707963705062866;

/// Blocks a search may settle on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ground {
    /// Dry land on a solid block.
    Land,
    /// Any safe block above a solid one.
    Solid,
    /// Land or water with anything but air below.
    Amphibious,
}

/// A random offset in a box.
pub(crate) fn direction(rng: &mut Rng, h: i32, v: i32) -> [i32; 3] {
    let x = rng.next_int(2 * h + 1) - h;
    let y = rng.next_int(2 * v + 1) - v;
    let z = rng.next_int(2 * h + 1) - h;
    [x, y, z]
}

/// A random offset around a direction between two distances.
pub(crate) fn direction_within(
    rng: &mut Rng,
    (min, max): (f64, f64),
    v: i32,
    dir: Vec3,
    max_rad: f64,
) -> Option<[i32; 3]> {
    let mid = dir.z.atan2(dir.x) - HALF_PI;
    let rad = mid + (2.0 * rng.next_float() - 1.0) as f64 * max_rad;
    let part = rng.next_double().sqrt();
    let dist = (min + part * (max - min)) * std::f32::consts::SQRT_2 as f64;
    let (xt, zt) = (-dist * rad.sin(), dist * rad.cos());
    // A negative longest distance finds nothing.
    if xt.abs() > max || zt.abs() > max {
        return None;
    }
    let yt = rng.next_int(2 * v + 1) - v;
    Some(containing([xt, f64::from(yt), zt]))
}

// The block a mob may stand at for a picked one.
fn settle(level: &impl Level, dim: u8, mut p: [i32; 3], ground: Ground) -> Option<[i32; 3]> {
    let (min_y, max_y) = magnetite_data::dims::y_range(dim);
    if p[1] < min_y || p[1] > max_y {
        return None;
    }
    let below = level.block(p[0], p[1] - 1, p[2]);
    match ground {
        Ground::Land => {
            if !blocks::is_solid_render(below) {
                return None;
            }
            while p[1] <= max_y && nav::is_solid(level, p) {
                p[1] += 1;
            }
            (!nav::has_malus(level, p)).then_some(p)
        }
        Ground::Solid => {
            let safe = blocks::is_solid_render(below) && !nav::has_malus(level, p);
            safe.then_some(p)
        }
        Ground::Amphibious => {
            let here = level.block(p[0], p[1], p[2]);
            let bad = blocks::is_air_state(below) || nav::blocked(here) || nav::dangerous(here);
            (!bad).then_some(p)
        }
    }
}

/// The best of ten random positions.
pub(crate) fn pick<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    ground: Ground,
    mut direction: impl FnMut(&mut Rng) -> Option<[i32; 3]>,
    mut weight: impl FnMut([i32; 3]) -> f64,
) -> Option<Vec3> {
    let mut best: Option<[i32; 3]> = None;
    let mut best_weight = f64::NEG_INFINITY;
    for _ in 0..10 {
        let Some(d) = direction(&mut e.rng) else {
            continue;
        };
        let at = containing([
            f64::from(d[0]) + e.pos.x,
            f64::from(d[1]) + e.pos.y,
            f64::from(d[2]) + e.pos.z,
        ]);
        let Some(p) = settle(level, e.dim, at, ground) else {
            continue;
        };
        let w = weight(p);
        if w > best_weight {
            best_weight = w;
            best = Some(p);
        }
    }
    best.map(bottom_center)
}

/// How much a monster likes a block.
pub(crate) fn monster_value(level: &impl Level, p: [i32; 3]) -> f64 {
    0.5 - f64::from(level.brightness(p[0], p[1], p[2]))
}

/// How much a mob likes to walk to a block.
pub(crate) fn walk_value<P>(e: &Entity<P>, level: &impl Level, p: [i32; 3]) -> f64 {
    let here = level.block(p[0], p[1], p[2]);
    let below = level.block(p[0], p[1] - 1, p[2]);
    let on = |name: &str| blocks::block_of_state(below).is_some_and(|b| b.name == name);
    let loves = |yes: bool, other: f64| if yes { 10.0 } else { other };
    let dark = || monster_value(level, p);
    let name = e.kind.name.trim_start_matches("minecraft:");
    match (name, e.kind.category) {
        ("strider", _) if blocks::fluid(here) == Fluid::Lava => 10.0,
        ("strider", _) if e.in_lava => f64::NEG_INFINITY,
        ("bee", _) => loves(blocks::is_air_state(here), 0.0),
        ("hoglin", _) => loves(on("minecraft:crimson_nylium"), 0.0),
        ("mooshroom", _) => loves(on("minecraft:mycelium"), -dark()),
        ("silverfish", _) => loves(super::grief::infested_by_host(below).is_some(), dark()),
        ("guardian" | "elder_guardian", _) if blocks::fluid(here) == Fluid::Water => 10.0 - dark(),
        ("giant", _) => -dark(),
        ("strider" | "allay" | "tadpole" | "happy_ghast" | "wandering_trader", _)
        | ("enderman" | "creaking" | "pillager" | "zombie_nautilus", _) => 0.0,
        ("camel_husk" | "zombie_horse", _) | (_, "creature") => {
            loves(on("minecraft:grass_block"), -dark())
        }
        (_, "monster") => dark(),
        _ => 0.0,
    }
}

/// A dry spot away from a point between two distances.
pub(crate) fn land_away<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    range: (f64, f64),
    v: i32,
    from: Vec3,
) -> Option<Vec3> {
    let mut away = e.pos - from;
    if away.length_sqr() == 0.0 {
        let x = e.rng.next_double() - 0.5;
        away = Vec3::new(x, 0.0, e.rng.next_double() - 0.5);
    }
    pick(
        e,
        level,
        Ground::Land,
        |r| direction_within(r, range, v, away, HALF_PI),
        |p| monster_value(level, p),
    )
}

/// The middle of the bottom of a block.
pub(crate) fn bottom_center(p: [i32; 3]) -> Vec3 {
    Vec3::new(
        f64::from(p[0]) + 0.5,
        f64::from(p[1]),
        f64::from(p[2]) + 0.5,
    )
}
