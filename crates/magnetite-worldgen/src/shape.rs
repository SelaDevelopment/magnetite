// Shape updates and scheduled ticks of generated blocks, with the block behaviours the game itself runs.

use crate::generator::Dimension;
use magnetite_block::ticking::fluid::fluid_of;
use magnetite_block::{Dir, Level, Pos, behaviour, offset};
use magnetite_data::registries::{BLOCK, FLUID};
use magnetite_protocol::types::ItemStack;
use magnetite_world::BlockEntity;
use std::collections::HashSet;

/// A block or fluid tick scheduled while blocks are generated, which a new chunk runs as soon as it ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenTick {
    /// Block position.
    pub pos: [i32; 3],
    /// True for a fluid tick.
    pub fluid: bool,
    /// Registry id of the block or the fluid.
    pub kind: u32,
    /// Game ticks to wait in a world that runs already, a new chunk waits for none.
    pub delay: i32,
    /// Priority among ticks due at the same time.
    pub priority: i8,
}

impl GenTick {
    /// Tick of the block of a state.
    pub fn block(pos: [i32; 3], state: u32) -> GenTick {
        GenTick {
            pos,
            fluid: false,
            kind: magnetite_block::state::block_id(state),
            delay: 0,
            priority: 0,
        }
    }

    /// The tick with a delay for a world that runs already.
    pub fn after(self, delay: i32) -> GenTick {
        GenTick { delay, ..self }
    }

    /// True for a tick of the same block or fluid at the same position, which waits only once.
    pub fn is_same(&self, other: &GenTick) -> bool {
        self.key() == other.key()
    }

    fn key(&self) -> ([i32; 3], bool, u32) {
        (self.pos, self.fluid, self.kind)
    }

    /// Tick of the fluid a state holds, none without fluid.
    pub fn fluid(pos: [i32; 3], state: u32) -> Option<GenTick> {
        Some(GenTick {
            pos,
            fluid: true,
            kind: fluid_of(state)?.type_id(),
            delay: 0,
            priority: 0,
        })
    }

    /// Registry name of the block or the fluid.
    pub fn name(&self) -> &'static str {
        let names = if self.fluid { &FLUID } else { &BLOCK };
        names.name(self.kind).unwrap_or("minecraft:air")
    }
}

/// Ticks of one chunk in the order they were asked for, each one once like vanilla.
#[derive(Debug, Clone, Default)]
pub struct GenTicks {
    list: Vec<GenTick>,
    seen: HashSet<([i32; 3], bool, u32)>,
}

impl GenTicks {
    /// Adds a tick unless the same one waits already.
    pub fn push(&mut self, tick: GenTick) {
        if self.seen.insert(tick.key()) {
            self.list.push(tick);
        }
    }

    /// True when the tick waits already.
    pub fn contains(&self, tick: &GenTick) -> bool {
        self.seen.contains(&tick.key())
    }

    /// The ticks in order.
    pub fn into_vec(self) -> Vec<GenTick> {
        self.list
    }
}

/// The blocks around a shape update, which also takes the ticks the update asks for.
pub trait ShapeWorld {
    /// Block state at a position.
    fn block_at(&self, pos: [i32; 3]) -> u32;
    /// Writes a state its neighbours gave it, which keeps the block entity.
    fn reshape(&mut self, pos: [i32; 3], state: u32);
    /// Schedules a tick.
    fn schedule(&mut self, tick: GenTick);
    /// True when the tick waits already.
    fn is_scheduled(&self, tick: &GenTick) -> bool;
    /// Integer below a bound from the random of the region.
    fn random_below(&mut self, bound: i32) -> i32;
    /// Dimension being generated.
    fn dimension(&self) -> Dimension;
}

// Gives the block behaviours the part of a level a shape update touches, everything else does nothing.
struct Updated<'a>(&'a mut dyn ShapeWorld);

impl Level for Updated<'_> {
    fn block(&self, pos: Pos) -> u32 {
        self.0.block_at(pos)
    }
    fn write(&mut self, _pos: Pos, _state: u32) -> Option<u32> {
        None
    }
    fn is_loaded(&self, _pos: Pos) -> bool {
        true
    }
    fn block_entity(&self, _pos: Pos) -> Option<&BlockEntity> {
        None
    }
    fn block_entity_mut(&mut self, _pos: Pos) -> Option<&mut BlockEntity> {
        None
    }
    fn set_block_entity(&mut self, _pos: Pos, _be: BlockEntity) {}
    fn remove_block_entity(&mut self, _pos: Pos) -> Option<BlockEntity> {
        None
    }
    fn game_time(&self) -> i64 {
        0
    }
    fn next_int(&mut self, bound: i32) -> i32 {
        self.0.random_below(bound)
    }
    fn next_float(&mut self) -> f32 {
        0.0
    }
    fn next_double(&mut self) -> f64 {
        0.0
    }
    fn schedule_tick(&mut self, pos: Pos, block: u32, delay: i32, priority: i8) {
        self.0.schedule(GenTick {
            pos,
            fluid: false,
            kind: block,
            delay,
            priority,
        });
    }
    fn schedule_fluid_tick(&mut self, pos: Pos, fluid: u32, delay: i32) {
        self.0.schedule(GenTick {
            pos,
            fluid: true,
            kind: fluid,
            delay,
            priority: 0,
        });
    }
    fn has_scheduled_tick(&self, pos: Pos, block: u32) -> bool {
        self.0.is_scheduled(&GenTick {
            pos,
            fluid: false,
            kind: block,
            delay: 0,
            priority: 0,
        })
    }
    fn level_event(&mut self, _event: i32, _pos: Pos, _data: i32) {}
    fn block_event(&mut self, _pos: Pos, _block: u32, _b0: u8, _b1: u8) {}
    fn sound(&mut self, _pos: [f64; 3], _sound: &str, _volume: f32, _pitch: f32) {}
    fn spawn_item(&mut self, _pos: [f64; 3], _item: ItemStack) {}
    fn spawn_entity(&mut self, _kind: &str, _pos: [f64; 3], _data: magnetite_nbt::Compound) {}
    fn place_feature(&mut self, _feature: &str, _pos: Pos) -> bool {
        false
    }
    fn raw_brightness(&self, _pos: Pos) -> i32 {
        0
    }
    fn is_raining_at(&self, _pos: Pos) -> bool {
        false
    }
    fn dimension(&self) -> &str {
        match self.0.dimension() {
            Dimension::Overworld => "minecraft:overworld",
            Dimension::Nether => "minecraft:the_nether",
            Dimension::End => "minecraft:the_end",
        }
    }
}

/// The state a block takes next to a changed neighbour, like vanilla updateShape.
pub fn updated(
    world: &mut dyn ShapeWorld,
    state: u32,
    pos: [i32; 3],
    dir: Dir,
    neighbour: u32,
) -> u32 {
    let at = offset(pos, dir);
    behaviour(state).update_shape(&mut Updated(world), state, pos, dir, at, neighbour)
}

/// Updates a block from all its neighbours in the vanilla order.
pub fn update_from_neighbours(world: &mut dyn ShapeWorld, pos: [i32; 3]) {
    let old = world.block_at(pos);
    let mut state = old;
    for dir in Dir::SHAPE_ORDER {
        let neighbour = world.block_at(offset(pos, dir));
        state = updated(world, state, pos, dir, neighbour);
    }
    if state != old {
        world.reshape(pos, state);
    }
}

/// Filled cells of a box in world coordinates.
pub struct Cells {
    min: [i32; 3],
    size: [i32; 3],
    bits: Vec<bool>,
}

impl Cells {
    /// Empty cells between two corners, both included.
    pub fn new(min: [i32; 3], max: [i32; 3]) -> Cells {
        let size = [0, 1, 2].map(|i| max[i] - min[i] + 1);
        Cells {
            min,
            size,
            bits: vec![false; size.iter().product::<i32>() as usize],
        }
    }

    /// Empty cells around positions, none without any.
    pub fn around(all: impl Iterator<Item = [i32; 3]>) -> Option<Cells> {
        let (min, max) = all.fold(None, |bounds, at| {
            let (min, max) = bounds.unwrap_or((at, at));
            let low = [0, 1, 2].map(|i: usize| at[i].min(min[i]));
            let high = [0, 1, 2].map(|i: usize| at[i].max(max[i]));
            Some((low, high))
        })?;
        Some(Cells::new(min, max))
    }

    fn index(&self, at: [i32; 3]) -> Option<usize> {
        let [x, y, z] = [0, 1, 2].map(|i| at[i] - self.min[i]);
        let [sx, sy, sz] = self.size;
        let inside = (0..sx).contains(&x) && (0..sy).contains(&y) && (0..sz).contains(&z);
        inside.then(|| ((x * sy + y) * sz + z) as usize)
    }

    /// True when a position lies in the box.
    pub fn covers(&self, at: [i32; 3]) -> bool {
        self.index(at).is_some()
    }

    /// Fills a cell, nothing outside the box.
    pub fn fill(&mut self, at: [i32; 3]) {
        if let Some(i) = self.index(at) {
            self.bits[i] = true;
        }
    }

    /// True for a filled cell.
    pub fn is_full(&self, at: [i32; 3]) -> bool {
        self.index(at).is_some_and(|i| self.bits[i])
    }

    /// Faces between a filled and an empty cell in the order vanilla walks them, with the filled cell.
    pub fn faces(&self) -> Vec<([i32; 3], Dir)> {
        let mut out = Vec::new();
        // Axes of the two outer loops and of the walked line, with the directions back and forth along it.
        let walks = [
            ([0, 1, 2], Dir::North, Dir::South),
            ([2, 0, 1], Dir::Down, Dir::Up),
            ([1, 2, 0], Dir::West, Dir::East),
        ];
        for (axes, back, forth) in walks {
            for a in 0..self.size[axes[0]] {
                for b in 0..self.size[axes[1]] {
                    let at = |c: i32| {
                        let mut p = self.min;
                        p[axes[0]] += a;
                        p[axes[1]] += b;
                        p[axes[2]] += c;
                        p
                    };
                    let mut last = false;
                    for c in 0..=self.size[axes[2]] {
                        let full = self.is_full(at(c));
                        if full && !last {
                            out.push((at(c), back));
                        }
                        if last && !full {
                            out.push((at(c - 1), forth));
                        }
                        last = full;
                    }
                }
            }
        }
        out
    }
}

/// Updates the blocks on both sides of every face of the cells, like vanilla updateShapeAtEdge.
pub fn update_edges(world: &mut dyn ShapeWorld, cells: &Cells) {
    for (pos, dir) in cells.faces() {
        let beside = offset(pos, dir);
        let state = world.block_at(pos);
        let neighbour = world.block_at(beside);
        let new = updated(world, state, pos, dir, neighbour);
        if new != state {
            world.reshape(pos, new);
        }
        let answer = updated(world, neighbour, beside, dir.opposite(), new);
        if answer != neighbour {
            world.reshape(beside, answer);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_data::blocks::default_state;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Blocks {
        states: HashMap<[i32; 3], u32>,
        ticks: GenTicks,
    }

    impl ShapeWorld for Blocks {
        fn block_at(&self, pos: [i32; 3]) -> u32 {
            self.states.get(&pos).copied().unwrap_or(0)
        }
        fn reshape(&mut self, pos: [i32; 3], state: u32) {
            self.states.insert(pos, state);
        }
        fn schedule(&mut self, tick: GenTick) {
            self.ticks.push(tick);
        }
        fn is_scheduled(&self, tick: &GenTick) -> bool {
            self.ticks.contains(tick)
        }
        fn random_below(&mut self, _bound: i32) -> i32 {
            0
        }
        fn dimension(&self) -> Dimension {
            Dimension::Overworld
        }
    }

    #[test]
    fn faces_follow_the_three_axis_walks() {
        let mut cells = Cells::new([4, 5, 6], [5, 5, 6]);
        cells.fill([4, 5, 6]);
        cells.fill([5, 5, 6]);
        let want = [
            ([4, 5, 6], Dir::North),
            ([4, 5, 6], Dir::South),
            ([5, 5, 6], Dir::North),
            ([5, 5, 6], Dir::South),
            ([4, 5, 6], Dir::Down),
            ([4, 5, 6], Dir::Up),
            ([5, 5, 6], Dir::Down),
            ([5, 5, 6], Dir::Up),
            ([4, 5, 6], Dir::West),
            ([5, 5, 6], Dir::East),
        ];
        assert_eq!(cells.faces(), want);
    }

    #[test]
    fn edges_join_fences_and_schedule_each_tick_once() {
        let state = |n: &str| default_state(n).expect("known block");
        let mut world = Blocks::default();
        world.states.insert([0, 0, 0], state("minecraft:oak_log"));
        world.states.insert([1, 0, 0], state("minecraft:oak_fence"));
        world.states.insert([0, -1, 0], state("minecraft:sand"));
        world.states.insert([0, 0, 1], state("minecraft:water"));
        let mut cells = Cells::new([0, 0, 0], [0, 0, 0]);
        cells.fill([0, 0, 0]);
        update_edges(&mut world, &cells);
        update_edges(&mut world, &cells);
        let fence = world.block_at([1, 0, 0]);
        assert_eq!(magnetite_block::state::prop(fence, "west"), Some("true"));
        let ticks: Vec<_> = world.ticks.into_vec();
        let named: Vec<_> = ticks.iter().map(|t| (t.pos, t.fluid, t.name())).collect();
        assert_eq!(
            named,
            [
                ([0, 0, 1], true, "minecraft:water"),
                ([0, -1, 0], false, "minecraft:sand"),
            ]
        );
    }
}
