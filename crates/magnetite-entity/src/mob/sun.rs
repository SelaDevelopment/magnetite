// Skeletons stay in the shade and run for cover when they burn.

use super::drowned::bright_outside;
use super::{equip, nav};
use crate::entity::{Entity, Level};
use crate::math::{Vec3, mth};

const TRIES: usize = 10;
// A place this bright counts as bad for monsters.
const BRIGHT: f32 = 0.5;

/// What a mob does about the sun.
#[derive(Debug, Clone)]
pub(crate) enum SunGoal {
    /// Its paths end where the shade ends.
    Avoid,
    /// Runs under a roof while it burns.
    Flee { speed: f64, to: Vec3 },
}

fn bare_by_day<P>(e: &mut Entity<P>, level: &impl Level) -> bool {
    bright_outside(e.dim, level) && e.equipment(equip::HEAD).is_empty()
}

/// A spot out of the sun that the mob dislikes.
pub(super) fn cover<P>(
    e: &mut Entity<P>,
    level: &impl Level,
    dislikes: impl Fn([i32; 3]) -> bool,
) -> Option<Vec3> {
    let [x, y, z] = e.block_pos();
    (0..TRIES).find_map(|_| {
        let p = [
            x + e.rng.next_int(20) - 10,
            y + e.rng.next_int(6) - 3,
            z + e.rng.next_int(20) - 10,
        ];
        let good = !level.sees_sky(p[0], p[1], p[2]) && dislikes(p);
        good.then(|| {
            Vec3::new(
                f64::from(p[0]) + 0.5,
                f64::from(p[1]),
                f64::from(p[2]) + 0.5,
            )
        })
    })
}

impl SunGoal {
    pub(super) fn flee(speed: f64) -> Self {
        let to = Vec3::ZERO;
        Self::Flee { speed, to }
    }

    pub(super) fn paper_key(&self) -> &'static str {
        match self {
            Self::Avoid => "restrict_sun",
            Self::Flee { .. } => "flee_sun",
        }
    }

    pub(super) fn debug_name(&self) -> &'static str {
        match self {
            Self::Avoid => "RestrictSunGoal",
            Self::Flee { .. } => "FleeSunGoal",
        }
    }

    pub(super) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        let Self::Flee { to, .. } = self else {
            return bare_by_day(e, level);
        };
        let [x, y, z] = e.block_pos();
        let burning = e.m().x.fire_ticks > 0 && e.m().x.target.is_none();
        if !burning || !bare_by_day(e, level) || !level.sees_sky(x, y, z) {
            return false;
        }
        let lit = |p: [i32; 3]| level.brightness(p[0], p[1], p[2]) > BRIGHT;
        let Some(found) = cover(e, level, lit) else {
            return false;
        };
        *to = found;
        true
    }

    pub(super) fn can_continue<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        match self {
            Self::Avoid => bare_by_day(e, level),
            Self::Flee { .. } => !e.m().nav.is_done(),
        }
    }

    pub(super) fn start<P>(&self, e: &mut Entity<P>, level: &impl Level) {
        match self {
            Self::Avoid => e.m().nav.shuns_sun = true,
            Self::Flee { speed, to } => {
                nav::move_to(e, level, *to, *speed);
            }
        }
    }

    pub(super) fn stop<P>(&self, e: &mut Entity<P>) {
        if matches!(self, Self::Avoid) {
            e.m().nav.shuns_sun = false;
        }
    }
}

/// Ends the path of a shaded mob before the first sunny node.
pub(super) fn keep_shaded<P>(e: &mut Entity<P>, level: &impl Level) {
    if !e.m().nav.shuns_sun {
        return;
    }
    let up = Vec3::new(e.pos.x, e.pos.y + 0.5, e.pos.z);
    if level.sees_sky(mth::floor(up.x), mth::floor(up.y), mth::floor(up.z)) {
        return;
    }
    e.m().nav.cut_where(|n| level.sees_sky(n[0], n[1], n[2]));
}

#[cfg(test)]
#[path = "sun_tests.rs"]
mod tests;
