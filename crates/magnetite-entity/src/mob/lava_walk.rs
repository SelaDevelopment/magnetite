// Striders on land look for lava close by.

use super::grief::{MoveTo, Walk};
use super::nav;
use crate::entity::{Entity, Level};
use magnetite_data::blocks::{self, Fluid};

const TO_LAVA: Walk = Walk {
    speed: 1.0,
    range: 8,
    vertical_start: 0,
    vertical: 2,
    lift: 0,
    accepted: 1.0,
    repath: 20,
};

/// The walk of a strider to lava.
#[derive(Debug, Clone, Default)]
pub(crate) struct LavaWalk(MoveTo);

fn open_lava(level: &impl Level, p: [i32; 3]) -> bool {
    let above = level.block(p[0], p[1] + 1, p[2]);
    blocks::fluid(level.block(p[0], p[1], p[2])) == Fluid::Lava
        && blocks::fluid(above) != Fluid::Lava
        && !nav::blocked(above)
}

impl LavaWalk {
    pub(super) fn can_use<P>(&mut self, e: &mut Entity<P>, level: &impl Level) -> bool {
        !e.in_lava && self.0.can_use(e, &TO_LAVA, |p| open_lava(level, p))
    }

    pub(super) fn can_continue<P>(&self, e: &Entity<P>, level: &impl Level) -> bool {
        !e.in_lava && open_lava(level, self.0.target())
    }

    pub(super) fn start<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        self.0.start(e, level, &TO_LAVA);
    }

    pub(super) fn tick<P>(&mut self, e: &mut Entity<P>, level: &impl Level) {
        self.0.tick(e, level, &TO_LAVA);
    }
}
