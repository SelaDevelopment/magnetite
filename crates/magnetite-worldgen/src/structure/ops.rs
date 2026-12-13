// Block placement helpers of hand written pieces, the vanilla StructurePiece methods.

use super::geom::{BoundingBox, Direction, Mirror, Pos, Rotation};
use super::level::{BlockEntity, Level};
use super::{Piece, states};
use crate::generator::HeightmapKind;
use crate::random::RandomSource;

/// Orientation dependent coordinates and block writes of one piece inside one chunk box.
#[derive(Debug, Clone)]
pub struct Frame {
    /// Bounding box of the piece.
    pub bbox: BoundingBox,
    /// Orientation of the piece.
    pub orientation: Option<Direction>,
    /// Rotation derived from the orientation.
    pub rotation: Rotation,
    /// Mirror derived from the orientation.
    pub mirror: Mirror,
    /// Writable box of the chunk.
    pub chunk_box: BoundingBox,
}

/// True for the blocks vanilla StructurePiece marks for a shape update once the chunk ticks.
fn shape_check(state: u32) -> bool {
    matches!(
        states::block_name(state),
        "minecraft:nether_brick_fence"
            | "minecraft:torch"
            | "minecraft:wall_torch"
            | "minecraft:oak_fence"
            | "minecraft:spruce_fence"
            | "minecraft:dark_oak_fence"
            | "minecraft:pale_oak_fence"
            | "minecraft:acacia_fence"
            | "minecraft:birch_fence"
            | "minecraft:jungle_fence"
            | "minecraft:ladder"
            | "minecraft:iron_bars"
    )
}

/// Rotation and mirror a piece uses for an orientation.
pub fn orientation_transform(o: Option<Direction>) -> (Rotation, Mirror) {
    match o {
        Some(Direction::South) => (Rotation::None, Mirror::LeftRight),
        Some(Direction::West) => (Rotation::Cw90, Mirror::LeftRight),
        Some(Direction::East) => (Rotation::Cw90, Mirror::None),
        _ => (Rotation::None, Mirror::None),
    }
}

impl Frame {
    /// Frame of a piece.
    pub fn new(piece: &Piece, chunk_box: &BoundingBox) -> Frame {
        Frame::with(piece.bbox, piece.orientation, chunk_box)
    }

    /// Frame from a box and an orientation.
    pub fn with(
        bbox: BoundingBox,
        orientation: Option<Direction>,
        chunk_box: &BoundingBox,
    ) -> Frame {
        let (rotation, mirror) = orientation_transform(orientation);
        Frame {
            bbox,
            orientation,
            rotation,
            mirror,
            chunk_box: *chunk_box,
        }
    }

    /// World x of a piece local coordinate.
    pub fn world_x(&self, x: i32, z: i32) -> i32 {
        match self.orientation {
            Some(Direction::North | Direction::South) => self.bbox.min_x + x,
            Some(Direction::West) => self.bbox.max_x - z,
            Some(Direction::East) => self.bbox.min_x + z,
            _ => x,
        }
    }

    /// World y of a piece local coordinate.
    pub fn world_y(&self, y: i32) -> i32 {
        if self.orientation.is_none() {
            y
        } else {
            y + self.bbox.min_y
        }
    }

    /// World z of a piece local coordinate.
    pub fn world_z(&self, x: i32, z: i32) -> i32 {
        match self.orientation {
            Some(Direction::North) => self.bbox.max_z - z,
            Some(Direction::South) => self.bbox.min_z + z,
            Some(Direction::West | Direction::East) => self.bbox.min_z + x,
            _ => z,
        }
    }

    /// World position of a piece local coordinate.
    pub fn world_pos(&self, x: i32, y: i32, z: i32) -> Pos {
        (self.world_x(x, z), self.world_y(y), self.world_z(x, z))
    }

    /// Places a block with the piece rotation and mirror, inside the chunk box only.
    pub fn place_block(&self, level: &mut Level<'_, '_>, state: u32, x: i32, y: i32, z: i32) {
        self.place_block_with(level, state, x, y, z, |_, _, _, _| true);
    }

    /// Like place_block with a replace check called with the level and the local coordinates.
    pub fn place_block_with(
        &self,
        level: &mut Level<'_, '_>,
        state: u32,
        x: i32,
        y: i32,
        z: i32,
        can_replace: impl Fn(&Level<'_, '_>, i32, i32, i32) -> bool,
    ) {
        let p = self.world_pos(x, y, z);
        if !self.chunk_box.is_inside(p.0, p.1, p.2) || !can_replace(level, x, y, z) {
            return;
        }
        let state = states::rotate(states::mirror(state, self.mirror), self.rotation);
        level.set(p.0, p.1, p.2, state);
        level.schedule_fluid(p.0, p.1, p.2);
        if shape_check(state) {
            level.mark(p.0, p.1, p.2);
        }
    }

    /// Block at a piece local coordinate, air outside the chunk box.
    pub fn get_block(&self, level: &Level<'_, '_>, x: i32, y: i32, z: i32) -> u32 {
        let p = self.world_pos(x, y, z);
        if self.chunk_box.is_inside(p.0, p.1, p.2) {
            level.get(p.0, p.1, p.2)
        } else {
            0
        }
    }

    /// True when the block lies below the ocean floor surface.
    pub fn is_interior(&self, level: &Level<'_, '_>, x: i32, y: i32, z: i32) -> bool {
        let p = self.world_pos(x, y + 1, z);
        self.chunk_box.is_inside(p.0, p.1, p.2)
            && p.1 < level.height(HeightmapKind::OceanFloorWg, p.0, p.2)
    }

    /// Fills a box with air.
    #[allow(clippy::too_many_arguments)]
    pub fn generate_air_box(
        &self,
        level: &mut Level<'_, '_>,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    self.place_block(level, 0, x, y, z);
                }
            }
        }
    }

    /// Fills a box with an edge and a fill block.
    #[allow(clippy::too_many_arguments)]
    pub fn generate_box(
        &self,
        level: &mut Level<'_, '_>,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        edge: u32,
        fill: u32,
        skip_air: bool,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if !skip_air || !states::is_air(self.get_block(level, x, y, z)) {
                        let inner = y != y0 && y != y1 && x != x0 && x != x1 && z != z0 && z != z1;
                        self.place_block(level, if inner { fill } else { edge }, x, y, z);
                    }
                }
            }
        }
    }

    /// Fills a box choosing every block with a selector called with random, world position and edge flag.
    #[allow(clippy::too_many_arguments)]
    pub fn generate_box_select<R: RandomSource>(
        &self,
        level: &mut Level<'_, '_>,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        skip_air: bool,
        random: &mut R,
        mut selector: impl FnMut(&mut R, i32, i32, i32, bool) -> u32,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if !skip_air || !states::is_air(self.get_block(level, x, y, z)) {
                        let edge = y == y0 || y == y1 || x == x0 || x == x1 || z == z0 || z == z1;
                        let next = selector(random, x, y, z, edge);
                        self.place_block(level, next, x, y, z);
                    }
                }
            }
        }
    }

    /// Fills a box where each block is placed with a probability.
    #[allow(clippy::too_many_arguments)]
    pub fn generate_maybe_box(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut impl RandomSource,
        probability: f32,
        x0: i32,
        y0: i32,
        z0: i32,
        x1: i32,
        y1: i32,
        z1: i32,
        edge: u32,
        fill: u32,
        skip_air: bool,
        has_to_be_inside: bool,
    ) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                for z in z0..=z1 {
                    if random.next_float() > probability {
                        continue;
                    }
                    if skip_air && states::is_air(self.get_block(level, x, y, z)) {
                        continue;
                    }
                    if has_to_be_inside && !self.is_interior(level, x, y, z) {
                        continue;
                    }
                    let inner = y != y0 && y != y1 && x != x0 && x != x1 && z != z0 && z != z1;
                    self.place_block(level, if inner { fill } else { edge }, x, y, z);
                }
            }
        }
    }

    /// Places one block with a probability.
    #[allow(clippy::too_many_arguments)]
    pub fn maybe_generate_block(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut impl RandomSource,
        probability: f32,
        x: i32,
        y: i32,
        z: i32,
        state: u32,
    ) {
        if random.next_float() < probability {
            self.place_block(level, state, x, y, z);
        }
    }

    /// Fills downward from a position while the blocks are replaceable.
    pub fn fill_column_down(
        &self,
        level: &mut Level<'_, '_>,
        state: u32,
        x: i32,
        start_y: i32,
        z: i32,
    ) {
        let (wx, mut wy, wz) = self.world_pos(x, start_y, z);
        if !self.chunk_box.is_inside(wx, wy, wz) {
            return;
        }
        while is_replaceable_by_structures(level.get(wx, wy, wz)) && wy > level.min_y() + 1 {
            level.set(wx, wy, wz, state);
            wy -= 1;
        }
    }

    /// Places a chest with a loot table at a local coordinate, consuming a loot seed.
    pub fn create_chest(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut impl RandomSource,
        x: i32,
        y: i32,
        z: i32,
        loot: &str,
    ) -> bool {
        let p = self.world_pos(x, y, z);
        create_chest_at(level, &self.chunk_box, random, p, loot, None)
    }

    /// Places a dispenser with a loot table at a local coordinate, consuming a loot seed.
    #[allow(clippy::too_many_arguments)]
    pub fn create_dispenser(
        &self,
        level: &mut Level<'_, '_>,
        random: &mut impl RandomSource,
        x: i32,
        y: i32,
        z: i32,
        facing: Direction,
        loot: &str,
    ) -> bool {
        let p = self.world_pos(x, y, z);
        if self.chunk_box.is_inside(p.0, p.1, p.2)
            && !states::is_block(level.get(p.0, p.1, p.2), "dispenser")
        {
            let s = states::state_with("minecraft:dispenser", &[("facing", facing.name())]);
            self.place_block(level, s, x, y, z);
            // A refused write leaves no container to fill, like vanilla.
            if states::is_block(level.get(p.0, p.1, p.2), "dispenser") {
                let mut be = BlockEntity::new(p, "minecraft:dispenser");
                be.set_loot(loot, random.next_long());
                level.out.put_block_entity(be);
            }
            true
        } else {
            false
        }
    }

    /// Places a spawner at a local coordinate, inside the chunk box only.
    pub fn create_spawner(
        &self,
        level: &mut Level<'_, '_>,
        x: i32,
        y: i32,
        z: i32,
        entity: &str,
    ) -> bool {
        let p = self.world_pos(x, y, z);
        if !self.chunk_box.is_inside(p.0, p.1, p.2) {
            return false;
        }
        self.place_block(level, states::state("minecraft:spawner"), x, y, z);
        if states::is_block(level.get(p.0, p.1, p.2), "spawner") {
            let mut be = BlockEntity::new(p, "minecraft:mob_spawner");
            be.set_spawner_entity(entity);
            level.out.put_block_entity(be);
        }
        true
    }
}

/// True for blocks structures may fill over such as air, liquids and seagrass.
pub fn is_replaceable_by_structures(s: u32) -> bool {
    states::is_air(s)
        || magnetite_data::blocks::fluid(s) != magnetite_data::blocks::Fluid::None
        || matches!(
            states::block_name(s),
            "minecraft:glow_lichen" | "minecraft:seagrass" | "minecraft:tall_seagrass"
        )
}

/// Chest orientation against solid neighbours, the vanilla reorient helper.
pub fn reorient_chest(level: &Level<'_, '_>, p: Pos, state: u32) -> u32 {
    let mut solid: Option<Direction> = None;
    for d in Direction::HORIZONTAL {
        let n = (p.0 + d.step_x(), p.1, p.2 + d.step_z());
        let s = level.get(n.0, n.1, n.2);
        if states::is_block(s, "chest") {
            return state;
        }
        if magnetite_data::blocks::is_solid_render(s) {
            if solid.is_some() {
                solid = None;
                break;
            }
            solid = Some(d);
        }
    }
    if let Some(d) = solid {
        return states::set(state, "facing", d.opposite().name());
    }
    let mut lock = Direction::from_name(states::get(state, "facing").unwrap_or("north"))
        .unwrap_or(Direction::North);
    let at = |d: Direction| level.get(p.0 + d.step_x(), p.1, p.2 + d.step_z());
    if magnetite_data::blocks::is_solid_render(at(lock)) {
        lock = lock.opposite();
    }
    if magnetite_data::blocks::is_solid_render(at(lock)) {
        lock = lock.clockwise();
    }
    if magnetite_data::blocks::is_solid_render(at(lock)) {
        lock = lock.opposite();
    }
    states::set(state, "facing", lock.name())
}

/// Places a chest at a world position when inside the box, consuming a loot seed.
pub fn create_chest_at(
    level: &mut Level<'_, '_>,
    chunk_box: &BoundingBox,
    random: &mut impl RandomSource,
    p: Pos,
    loot: &str,
    state: Option<u32>,
) -> bool {
    if chunk_box.is_inside(p.0, p.1, p.2) && !states::is_block(level.get(p.0, p.1, p.2), "chest") {
        let s = state.unwrap_or_else(|| reorient_chest(level, p, states::state("minecraft:chest")));
        if level.set(p.0, p.1, p.2, s) {
            let mut be = BlockEntity::new(p, "minecraft:chest");
            be.set_loot(loot, random.next_long());
            level.out.put_block_entity(be);
        }
        true
    } else {
        false
    }
}
