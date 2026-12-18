// Mobs on ladders and vines and walls and in powder snow.

use crate::entity::Entity;
use crate::ext::prop;
use crate::gameevent::{climbable, containing};
use crate::math::{Aabb, Vec3, mth};
use crate::physics::BlockView;
use magnetite_data::blocks;
use magnetite_data::entity_data::spider::DATA_FLAGS_ID;
use magnetite_protocol::types::MetaValue;

/// Speed of a mob that climbs up.
const CLIMB: f64 = 0.2;
/// Most speed of a mob that holds on to something.
const GRIP: f64 = 0.15000000596046448;

fn spider(kind: &str) -> bool {
    matches!(kind, "minecraft:spider" | "minecraft:cave_spider")
}

// Mobs that never hold on to a block.
fn slips(kind: &str) -> bool {
    matches!(
        kind,
        "minecraft:ghast"
            | "minecraft:happy_ghast"
            | "minecraft:phantom"
            | "minecraft:horse"
            | "minecraft:donkey"
            | "minecraft:mule"
            | "minecraft:skeleton_horse"
            | "minecraft:zombie_horse"
            | "minecraft:llama"
            | "minecraft:trader_llama"
            | "minecraft:camel"
            | "minecraft:camel_husk"
    )
}

fn short_name(state: u32) -> &'static str {
    blocks::block_of_state(state).map_or("air", |b| {
        b.name.strip_prefix("minecraft:").unwrap_or(b.name)
    })
}

// True for a ladder or a vine or an open trapdoor that goes on from a ladder.
fn holds(level: &impl BlockView, [x, y, z]: [i32; 3]) -> bool {
    let state = level.block(x, y, z);
    if state == 0 {
        return false;
    }
    if climbable(state) {
        return !super::convert::powder_snow().contains(&state);
    }
    if !short_name(state).ends_with("trapdoor") || prop(state, "open") != Some("true") {
        return false;
    }
    let below = level.block(x, y - 1, z);
    short_name(below) == "ladder" && prop(below, "facing") == prop(state, "facing")
}

impl<P> Entity<P> {
    /// True when a mob holds on to a block or a wall.
    pub(crate) fn on_climbable(&self, level: &impl BlockView) -> bool {
        let kind = self.kind.name;
        if spider(kind) {
            return self.on_wall();
        }
        !slips(kind) && holds(level, containing(self.pos.to_array()))
    }

    // True for a spider that climbs.
    fn on_wall(&self) -> bool {
        matches!(self.meta.get(DATA_FLAGS_ID.index), Some(MetaValue::Byte(b)) if b & 1 != 0)
    }

    /// A spider that bumped into a wall climbs it.
    pub(super) fn feel_wall(&mut self) {
        if !spider(self.kind.name) || self.on_wall() == self.horizontal_collision {
            return;
        }
        let flags = match self.meta.get(DATA_FLAGS_ID.index) {
            Some(MetaValue::Byte(b)) => *b,
            _ => 0,
        };
        let flags = if self.horizontal_collision {
            flags | 1
        } else {
            flags & !1
        };
        self.meta.set(DATA_FLAGS_ID.index, MetaValue::Byte(flags));
    }

    /// A mob that holds on does not fall fast.
    pub(super) fn hold_on(&mut self, level: &impl BlockView) {
        if !self.on_climbable(level) {
            return;
        }
        self.fall_distance = 0.0;
        self.vel = Vec3::new(
            self.vel.x.clamp(-GRIP, GRIP),
            self.vel.y.max(-GRIP),
            self.vel.z.clamp(-GRIP, GRIP),
        );
    }

    /// A mob that pushes or jumps goes up what it holds on to.
    pub(super) fn climb_up(&mut self, level: &impl BlockView, from: &Aabb) {
        let pushes = self.horizontal_collision || self.m().jumping;
        if pushes && (self.on_climbable(level) || self.wades_up(level, from)) {
            self.vel.y = CLIMB;
        }
    }

    /// A swimming mob goes up what it bumps into.
    pub(super) fn climb_from_water(&mut self, level: &impl BlockView) {
        if self.horizontal_collision && self.on_climbable(level) {
            self.vel.y = CLIMB;
        }
    }

    // True for a mob with its body in powder snow that can also walk on it.
    fn wades_up(&self, level: &impl BlockView, body: &Aabb) -> bool {
        let snow = super::convert::powder_snow();
        let b = body.deflate(1.0e-5);
        let cells = |lo: f64, hi: f64| mth::floor(lo)..=mth::floor(hi);
        let inside = cells(b.min.x, b.max.x).any(|x| {
            cells(b.min.y, b.max.y)
                .any(|y| cells(b.min.z, b.max.z).any(|z| snow.contains(&level.block(x, y, z))))
        });
        inside && crate::ext::in_entity_tag(self.kind.id, "minecraft:powder_snow_walkable_mobs")
    }

    /// True when a mob should jump to get on top of powder snow.
    pub(super) fn may_leave_snow(&self, level: &impl BlockView) -> bool {
        if !self.wades_up(level, &self.bbox()) {
            return false;
        }
        let [x, y, z] = containing(self.pos.to_array());
        let above = level.block(x, y + 1, z);
        super::convert::powder_snow().contains(&above) || blocks::collision_boxes(above).is_empty()
    }
}

#[cfg(test)]
#[path = "climb_tests.rs"]
mod tests;
