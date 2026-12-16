// Places beside beds and respawn anchors where an entity may stand.

use crate::ext::prop;
use crate::mob::control::in_block_tag;
use crate::{Aabb, BlockView, Vec3, collect_boxes};
use magnetite_data::blocks;
use magnetite_data::entities::EntityTypeInfo;

/// The entity that looks for a place and the area it may use.
pub struct Standing<'a, V> {
    /// Blocks of the world.
    pub view: &'a V,
    /// Type of the entity.
    pub kind: &'a EntityTypeInfo,
    /// Whether a box lies inside the world border.
    pub inside: &'a dyn Fn(&Aabb) -> bool,
}

fn short_name(state: u32) -> &'static str {
    blocks::block_of_state(state).map_or("air", |b| {
        b.name.strip_prefix("minecraft:").unwrap_or(b.name)
    })
}

// Blocks that burn whatever stands in them.
fn burning(state: u32) -> bool {
    let name = short_name(state);
    matches!(
        name,
        "fire" | "soul_fire" | "lava" | "magma_block" | "lava_cauldron"
    ) || (name.ends_with("campfire") && prop(state, "lit") == Some("true"))
}

/// Blocks that hurt an entity type standing in them.
pub fn dangerous(state: u32, kind: &EntityTypeInfo) -> bool {
    let immune = match kind.name.strip_prefix("minecraft:").unwrap_or(kind.name) {
        "fox" => Some("minecraft:fox_immune_to"),
        "polar_bear" => Some("minecraft:polar_bear_immune_to"),
        "snow_golem" => Some("minecraft:snow_golem_immune_to"),
        "stray" => Some("minecraft:stray_immune_to"),
        "wither" => Some("minecraft:wither_immune_to"),
        "wither_skeleton" => Some("minecraft:wither_skeleton_immune_to"),
        _ => None,
    };
    if immune.is_some_and(|tag| in_block_tag(state, tag)) {
        return false;
    }
    if !kind.fire_immune && burning(state) {
        return true;
    }
    matches!(
        short_name(state),
        "wither_rose" | "sweet_berry_bush" | "cactus" | "powder_snow"
    )
}

fn is_bed(state: u32) -> bool {
    magnetite_data::block_data::of_state(state).is_a("AbstractBedBlock")
}

// Horizontal steps around a respawn anchor.
const AROUND: [[i32; 2]; 8] = [
    [0, -1],
    [-1, 0],
    [0, 1],
    [1, 0],
    [-1, -1],
    [1, -1],
    [-1, 1],
    [1, 1],
];

impl<V: BlockView> Standing<'_, V> {
    // Top of the collision shape of a block nobody climbs.
    fn top(&self, [x, y, z]: [i32; 3]) -> Option<f64> {
        let state = self.view.block(x, y, z);
        let open_trapdoor =
            short_name(state).ends_with("trapdoor") && prop(state, "open") == Some("true");
        if open_trapdoor || in_block_tag(state, "minecraft:climbable") {
            return None;
        }
        blocks::collision_boxes(state)
            .iter()
            .map(|b| b[4])
            .reduce(f64::max)
    }

    // Height of the floor in a cell.
    fn floor(&self, at: [i32; 3]) -> Option<f64> {
        let height = match self.top(at) {
            Some(top) => top,
            None => {
                self.top([at[0], at[1] - 1, at[2]])
                    .filter(|top| *top >= 1.0)?
                    - 1.0
            }
        };
        (height < 1.0).then_some(height)
    }

    /// Feet position in a cell with a floor and room above it.
    pub fn spot(&self, at: [i32; 3], safe: bool) -> Option<Vec3> {
        let [x, y, z] = at;
        if safe && dangerous(self.view.block(x, y, z), self.kind) {
            return None;
        }
        let height = self.floor(at)?;
        if safe && height <= 0.0 && dangerous(self.view.block(x, y - 1, z), self.kind) {
            return None;
        }
        let feet = Vec3::new(
            f64::from(x) + 0.5,
            f64::from(y) + height,
            f64::from(z) + 0.5,
        );
        let body = Aabb::of_entity(feet, self.kind.width, self.kind.height);
        if !collect_boxes(self.view, &body).is_empty() {
            return None;
        }
        let blocked =
            |y: i32| in_block_tag(self.view.block(x, y, z), "minecraft:invalid_spawn_inside");
        if self.kind.name == "minecraft:player" && (blocked(y) || blocked(y + 1)) {
            return None;
        }
        (self.inside)(&body).then_some(feet)
    }

    fn first(&self, at: [i32; 3], steps: &[[i32; 2]], safe: bool) -> Option<Vec3> {
        steps
            .iter()
            .find_map(|s| self.spot([at[0] + s[0], at[1], at[2] + s[1]], safe))
    }

    /// Where a sleeper gets up beside the head of a bed.
    pub fn beside_bed(&self, bed: [i32; 3], facing: &str, yaw: f32) -> Option<Vec3> {
        let f = crate::mob::brain::step(facing);
        let right = [-f[1], f[0]];
        let turn = yaw * 0.017_453_292;
        let looks_right = right[0] as f32 * -turn.sin() + right[1] as f32 * turn.cos() > 0.0;
        let side = if looks_right {
            [-right[0], -right[1]]
        } else {
            right
        };
        let around = [
            [side[0], side[1]],
            [side[0] - f[0], side[1] - f[1]],
            [side[0] - f[0] * 2, side[1] - f[1] * 2],
            [-f[0] * 2, -f[1] * 2],
            [-side[0] - f[0] * 2, -side[1] - f[1] * 2],
            [-side[0] - f[0], -side[1] - f[1]],
            [-side[0], -side[1]],
            [-side[0] + f[0], -side[1] + f[1]],
            [f[0], f[1]],
            [side[0] + f[0], side[1] + f[1]],
        ];
        let above = [[0, 0], [-f[0], -f[1]]];
        let below = [bed[0], bed[1] - 1, bed[2]];
        let bunk = is_bed(self.view.block(below[0], below[1], below[2]));
        [true, false].into_iter().find_map(|safe| {
            self.first(bed, &around, safe)
                .or_else(|| bunk.then(|| self.first(below, &around, safe)).flatten())
                .or_else(|| self.first(bed, &above, safe))
        })
    }

    /// Where a player appears beside a respawn anchor.
    pub fn beside_anchor(&self, anchor: [i32; 3]) -> Option<Vec3> {
        let [x, y, z] = anchor;
        [true, false].into_iter().find_map(|safe| {
            [y, y - 1, y + 1]
                .into_iter()
                .find_map(|y| self.first([x, y, z], &AROUND, safe))
                .or_else(|| self.spot([x, y + 1, z], safe))
        })
    }
}

#[cfg(test)]
#[path = "standing_tests.rs"]
mod tests;
