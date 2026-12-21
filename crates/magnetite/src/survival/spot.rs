// Where players appear around the world spawn and their own respawn point.

use super::SpawnPoint;
use crate::game::Game;
use crate::gameevents::MapView;
use magnetite_command::GameMode;
use magnetite_command::border::WorldBorder;
use magnetite_command::rules::id;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entities::EntityTypeInfo;
use magnetite_entity::standing::Standing;
use magnetite_entity::{Aabb, BlockView, Vec3, collect_boxes, entity_rng, mth, player_type};
use magnetite_world::ChunkPos;

/// Most columns looked at around the world spawn.
const MOST_COLUMNS: i64 = 1024;

/// A place and the view direction of a player who appears there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spot {
    /// Feet position.
    pub pos: [f64; 3],
    /// Yaw.
    pub yaw: f32,
    /// Pitch.
    pub pitch: f32,
}

fn bottom_center([x, y, z]: [i32; 3]) -> [f64; 3] {
    [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5]
}

// Yaw of somebody at a position who looks at a block.
fn look_at(pos: Vec3, block: [i32; 3]) -> f32 {
    let (dx, dz) = (
        f64::from(block[0]) + 0.5 - pos.x,
        f64::from(block[2]) + 0.5 - pos.z,
    );
    mth::wrap_degrees((dz.atan2(dx) * 57.295_776_367_187_5 - 90.0) as f32)
}

// Whether a respawning player may stand inside a block.
fn passable(state: u32) -> bool {
    let data = magnetite_data::block_data::of_state(state);
    ["AbstractBannerBlock", "BasePressurePlateBlock", "SignBlock"]
        .iter()
        .any(|class| data.is_a(class))
        || (!blocks::is_solid(state) && blocks::fluid(state) == Fluid::None)
}

// A block or the middle of a border when the block lies outside of it.
fn held_by(border: &WorldBorder, pos: [i32; 3]) -> [i32; 3] {
    if border.within(f64::from(pos[0]), f64::from(pos[2]), 0.0) {
        return pos;
    }
    let [x, z] = [border.center_x, border.center_z].map(mth::floor);
    [x, pos[1], z]
}

impl Game {
    // Loads the chunks that cover a square of blocks.
    fn load_around(&mut self, [x, _, z]: [i32; 3], reach: i32) {
        for cx in (x - reach) >> 4..=(x + reach) >> 4 {
            for cz in (z - reach) >> 4..=(z + reach) >> 4 {
                self.ensure_chunk(ChunkPos::new(cx, cz));
            }
        }
    }

    /// Finds a free place with player size near a block of the active world.
    pub(crate) fn find_standing<R>(
        &self,
        kind: &EntityTypeInfo,
        f: impl FnOnce(&Standing<'_, MapView<'_>>) -> R,
    ) -> R {
        let border = &self.world.cmd.border;
        let inside = |b: &Aabb| {
            border.within(b.min.x, b.min.z, 0.0)
                && border.within(b.max.x - 1.0e-5, b.max.z - 1.0e-5, 0.0)
        };
        self.view_blocks(|view| {
            f(&Standing {
                view,
                kind,
                inside: &inside,
            })
        })
    }

    /// Where the respawn point of a player leads in the active world. None when it was lost.
    pub(crate) fn own_spot(&mut self, point: &SpawnPoint) -> Option<Spot> {
        let dim = self.dims.active;
        if point.dim != dim {
            return None;
        }
        let pos = point.pos;
        self.load_around(pos, 3);
        let state = self.bs(pos);
        let name = magnetite_block::state::name(state);
        if name == "minecraft:respawn_anchor"
            && (point.forced || magnetite_block::state::int(state, "charges") > 0)
            && magnetite_data::dims::type_of(dim)
                .attribute_flag("minecraft:gameplay/respawn_anchor_works", false)
        {
            let at = self.find_standing(player_type(), |s| s.beside_anchor(pos))?;
            return Some(beside(at, pos));
        }
        if magnetite_block::blocks::is_bed(state)
            && super::sleep::keeps_spawn(dim, state, self.world_info().sky_darken)
        {
            let facing = magnetite_block::state::prop(state, "facing").unwrap_or("north");
            let at =
                self.find_standing(player_type(), |s| s.beside_bed(pos, facing, point.angle))?;
            return Some(beside(at, pos));
        }
        let free = passable(state) && passable(self.bs([pos[0], pos[1] + 1, pos[2]]));
        (point.forced && free).then(|| {
            let [x, y, z] = bottom_center(pos);
            Spot {
                pos: [x, y + 0.1, z],
                yaw: point.angle,
                pitch: point.pitch,
            }
        })
    }

    /// A place around the world spawn for a player without a respawn point.
    pub(crate) fn world_spot(&mut self) -> Spot {
        self.spot_around(self.spawn.map(|v| v.floor() as i32), self.world.spawn_rot)
    }

    /// The spawn block of the active world inside its border.
    pub(crate) fn spawn_block(&self) -> [i32; 3] {
        self.inside_border(self.spawn.map(|v| v.floor() as i32))
    }

    // Moves a block outside the border onto the ground in its middle.
    fn inside_border(&self, pos: [i32; 3]) -> [i32; 3] {
        let at @ [x, y, z] = held_by(&self.world.cmd.border, pos);
        if at == pos {
            return pos;
        }
        let top = self.cmd_height("motion_blocking", x, z);
        [x, top.unwrap_or(y), z]
    }

    /// The common respawn block inside the border of its world.
    pub(crate) fn common_spawn(&self) -> (&str, [i32; 3], [f32; 2]) {
        let (dim, pos, rot) = match &self.world.respawn {
            Some(r) => (r.dim.as_str(), r.pos, r.rot),
            None => (
                crate::dimension::name(crate::dimension::OVERWORLD),
                self.world.spawn,
                self.world.spawn_rot,
            ),
        };
        let border = self.world.cmd.border_of(dim);
        (dim, border.map_or(pos, |b| held_by(b, pos)), rot)
    }

    /// Radius and middle of the spawn protection of the active world.
    pub(crate) fn spawn_shield(&self) -> (i32, [i32; 2]) {
        let (dim, [x, _, z], _) = self.common_spawn();
        let radius = match dim == crate::dimension::name(self.dims.active) {
            true => self.config.spawn_protection,
            false => 0,
        };
        (radius, [x, z])
    }

    /// A place around a spawn block of the active world.
    pub(crate) fn spot_around(&mut self, spawn: [i32; 3], [yaw, pitch]: [f32; 2]) -> Spot {
        let spawn = self.inside_border(spawn);
        let pos = match self.world.default_game_mode {
            GameMode::Spectator => bottom_center(spawn),
            GameMode::Adventure => self.fixed_height(spawn),
            _ => self.spread(spawn),
        };
        Spot { pos, yaw, pitch }
    }

    /// Where an entity that is no player appears at the world spawn.
    pub(crate) fn mob_spot(&mut self) -> [f64; 3] {
        let [x, y, z] = self.spawn_block();
        self.ensure_chunk(ChunkPos::new(x >> 4, z >> 4));
        let top = self.cmd_height("motion_blocking_no_leaves", x, z);
        bottom_center([x, top.unwrap_or(y), z])
    }

    // Tries the columns around the spawn in a scattered order.
    fn spread(&mut self, spawn: [i32; 3]) -> [f64; 3] {
        let [x, _, z] = spawn;
        let edge = self
            .world
            .cmd
            .border
            .distance_to_border(f64::from(x), f64::from(z));
        let edge = mth::floor(edge);
        let mut radius = self
            .world
            .cmd
            .rules
            .int(id::RESPAWN_RADIUS)
            .max(0)
            .min(edge);
        if edge <= 1 {
            radius = 1;
        }
        let side = i64::from(radius) * 2 + 1;
        let count = (side * side).min(MOST_COLUMNS);
        let step = if count <= 16 { count - 1 } else { 17 };
        let start = i64::from(entity_rng().next_int(count as i32));
        for i in 0..count {
            let v = (start + step * i) % count;
            let (tx, tz) = (
                x + (v % side) as i32 - radius,
                z + (v / side) as i32 - radius,
            );
            if let Some(at) = self.column_spot(tx, tz)
                && self.has_room(at)
            {
                return bottom_center(at);
            }
        }
        self.fixed_height(spawn)
    }

    // The block above the highest floor of a column. None over water and the void.
    fn column_spot(&mut self, x: i32, z: i32) -> Option<[i32; 3]> {
        self.ensure_chunk(ChunkPos::new(x >> 4, z >> 4));
        let dim = self.dims.active;
        let (bottom, _) = magnetite_data::dims::y_range(dim);
        let height = |map: &str| self.cmd_height(map, x, z).map(|h| h - 1);
        let top = if magnetite_data::dims::type_of(dim).has_ceiling {
            64
        } else {
            height("motion_blocking")?
        };
        if top < bottom {
            return None;
        }
        let surface = height("world_surface")?;
        if surface <= top && surface > height("ocean_floor")? {
            return None;
        }
        for y in (bottom..=top + 1).rev() {
            let state = self.bs([x, y, z]);
            if blocks::fluid(state) != Fluid::None {
                return None;
            }
            if blocks::face_full(state, 1) {
                return Some([x, y + 1, z]);
            }
        }
        None
    }

    // Whether a player fits at a block without touching blocks or fluids.
    fn has_room(&self, [x, y, z]: [i32; 3]) -> bool {
        let feet = Vec3::from_array(bottom_center([x, y, z]));
        let kind = player_type();
        let body = Aabb::of_entity(feet, kind.width, kind.height);
        self.view_blocks(|view| {
            [y, y + 1]
                .iter()
                .all(|&y| blocks::fluid(view.block(x, y, z)) == Fluid::None)
                && collect_boxes(view, &body).is_empty()
        })
    }

    // Moves a place up out of blocks and then down to the floor.
    fn fixed_height(&mut self, [x, y, z]: [i32; 3]) -> [f64; 3] {
        self.load_around([x, y, z], 1);
        let (bottom, top) = magnetite_data::dims::y_range(self.dims.active);
        let mut y = y;
        while !self.has_room([x, y, z]) && y < top {
            y += 1;
        }
        y -= 1;
        while self.has_room([x, y, z]) && y > bottom {
            y -= 1;
        }
        bottom_center([x, y + 1, z])
    }
}

fn beside(at: Vec3, block: [i32; 3]) -> Spot {
    Spot {
        pos: at.to_array(),
        yaw: look_at(at, block),
        pitch: 0.0,
    }
}

#[cfg(test)]
#[path = "spot_tests.rs"]
mod tests;
