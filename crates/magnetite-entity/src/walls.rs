// Entities that pass through blocks and entities stuck inside them.

use crate::entity::Entity;
use crate::math::{Aabb, Vec3, mth};
use crate::physics::{self, BlockView, MoveResult};
use magnetite_data::entity_data::living_entity::SLEEPING_POS_ID;
use magnetite_data::{blocks, entity_facts};
use magnetite_protocol::types::MetaValue;

// Share of the width that the check around the eyes covers.
const EYE_SHARE: f32 = 0.8;
// Height of the check around the eyes.
const EYE_HEIGHT: f64 = 1.0e-6;

impl<P> Entity<P> {
    /// True when the entity passes through blocks and other entities.
    pub fn no_physics(&self) -> bool {
        self.plugin_state()
            .and_then(|p| p.no_physics)
            .unwrap_or_else(|| entity_facts::of(self.kind.id).no_physics)
    }

    /// True when a move of its own tick ignores blocks.
    pub(crate) fn passes_blocks(&self) -> bool {
        self.kind.name == "minecraft:vex" || self.no_physics()
    }

    /// Moves without looking at any block.
    pub(crate) fn drift(&mut self, delta: Vec3) -> (MoveResult, f64) {
        self.pos = self.pos + delta;
        self.horizontal_collision = false;
        self.vertical_collision = false;
        self.on_ground = false;
        let result = MoveResult {
            movement: delta,
            x_collision: false,
            z_collision: false,
        };
        (result, 0.0)
    }

    // True while it lies in a bed.
    fn lies_in_bed(&self) -> bool {
        matches!(
            self.meta.get(SLEEPING_POS_ID.index),
            Some(MetaValue::OptionalBlockPos(Some(_)))
        )
    }

    /// True when a block that suffocates covers the eyes. Sleepers are safe.
    pub fn in_wall(&self, view: &impl BlockView, suffocates: impl Fn(u32) -> bool) -> bool {
        if self.no_physics() || self.lies_in_bed() {
            return false;
        }
        let size = self.size();
        let half = f64::from(size.width * EYE_SHARE) / 2.0;
        let eye = self.pos + Vec3::new(0.0, f64::from(size.eye), 0.0);
        let reach = Vec3::new(half, EYE_HEIGHT / 2.0, half);
        let area = Aabb::new(eye - reach, eye + reach);
        let shaper = self.shaper();
        for x in mth::floor(area.min.x)..=mth::floor(area.max.x) {
            for y in mth::floor(area.min.y)..=mth::floor(area.max.y) {
                for z in mth::floor(area.min.z)..=mth::floor(area.max.z) {
                    let state = view.block(x, y, z);
                    if blocks::is_air_state(state) || !suffocates(state) {
                        continue;
                    }
                    let at = Vec3::new(f64::from(x), f64::from(y), f64::from(z));
                    let covered = physics::shaped_boxes(view, state, [x, y, z], &shaper)
                        .iter()
                        .map(|b| {
                            Aabb::new(Vec3::new(b[0], b[1], b[2]), Vec3::new(b[3], b[4], b[5]))
                        })
                        .any(|b| b.move_by(at).intersects(&area));
                    if covered {
                        return true;
                    }
                }
            }
        }
        false
    }
}

#[cfg(test)]
#[path = "walls_tests.rs"]
mod tests;
