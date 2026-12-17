// Ways of mobs that fly.

use super::kind::PathKind;
use super::search::{Nodes, Steps};
use super::walk::{Ground, beside};
use crate::math::{Rng, mth};
use crate::physics::BlockView;
use PathKind::*;
use magnetite_data::blocks;

// Box a small mob looks for a start in.
const START_BOX: f64 = 1.100000023841858;
const START_TRIES: i32 = 10;

// The sides first and then the corners in the order they are tried.
const STEPS: [[i32; 3]; 26] = [
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
    [0, 0, -1],
    [0, 1, 0],
    [0, -1, 0],
    [0, 1, 1],
    [-1, 1, 0],
    [1, 1, 0],
    [0, 1, -1],
    [0, -1, 1],
    [-1, -1, 0],
    [1, -1, 0],
    [0, -1, -1],
    [1, 0, -1],
    [1, 0, 1],
    [-1, 0, -1],
    [-1, 0, 1],
    [1, 1, -1],
    [1, 1, 1],
    [-1, 1, -1],
    [-1, 1, 1],
    [1, -1, -1],
    [1, -1, 1],
    [-1, -1, -1],
    [-1, -1, 1],
];

/// The kind of a single block for a mob in the air.
pub(super) fn kind<V: BlockView>(g: &mut Ground<'_, V>, at: [i32; 3]) -> PathKind {
    let mut kind = g.blocks.at(at);
    if kind == Open && at[1] > g.mob.min_y {
        let below = [at[0], at[1] - 1, at[2]];
        kind = match g.blocks.at(below) {
            Fire | Lava => Fire,
            Damaging => Damaging,
            AvoidInAir => AvoidInAir,
            Fence if below == g.mob.block => Open,
            Fence => Fence,
            Walkable | Open | Water => Open,
            _ => Walkable,
        };
    }
    if matches!(kind, Walkable | Open) {
        kind = beside(&mut g.blocks, at, kind);
    }
    kind
}

/// Finds ways through the air.
pub(super) struct Flight<'a, V> {
    pub ground: Ground<'a, V>,
    pub rng: Rng,
}

impl<V: BlockView> Flight<'_, V> {
    fn clear(&mut self, at: [i32; 3]) -> bool {
        let kind = self.ground.body_kind(at);
        self.ground.mob.cost(kind) >= 0.0
    }

    // Other blocks the mob may start at.
    fn second_start(&mut self) -> Option<[i32; 3]> {
        let mob = self.ground.mob;
        let b = mob.bbox;
        let size = b.max - b.min;
        if (size.x + size.y + size.z) / 3.0 >= 1.0 {
            let y = mob.block[1];
            let corners = [
                (b.min.x, b.min.z),
                (b.min.x, b.max.z),
                (b.max.x, b.min.z),
                (b.max.x, b.max.z),
            ];
            let mut at = corners
                .into_iter()
                .map(|(x, z)| [mth::floor(x), y, mth::floor(z)]);
            return at.find(|p| self.clear(*p));
        }
        let pad = |s: f64| (START_BOX - s).max(0.0);
        let b = b.inflate(pad(size.x), pad(size.y), pad(size.z));
        let low = [b.min.x, b.min.y, b.min.z].map(mth::floor);
        let high = [b.max.x, b.max.y, b.max.z].map(mth::floor);
        for _ in 0..START_TRIES {
            let at = [0, 1, 2].map(|i| low[i] + self.rng.next_int(high[i] - low[i] + 1));
            if self.clear(at) {
                return Some(at);
            }
        }
        None
    }

    fn accept(&mut self, nodes: &mut Nodes, at: [i32; 3]) -> Option<usize> {
        let kind = self.ground.body_kind(at);
        let cost = self.ground.mob.cost(kind);
        if cost < 0.0 {
            return None;
        }
        let i = nodes.of(at);
        let node = nodes.get_mut(i);
        (node.kind, node.cost) = (kind, node.cost.max(cost));
        if kind == Walkable {
            node.cost += 1.0;
        }
        Some(i)
    }
}

fn is_water(state: u32) -> bool {
    blocks::block_of_state(state).is_some_and(|b| b.name == "minecraft:water")
}

impl<V: BlockView> Steps for Flight<'_, V> {
    fn start(&mut self, nodes: &mut Nodes) -> usize {
        let mob = self.ground.mob;
        let (x, z) = (mob.block[0], mob.block[2]);
        let mut y = mth::floor(mob.pos.y + 0.5);
        if mob.floats && mob.in_water {
            y = mob.block[1];
            while is_water(self.ground.blocks.view.block(x, y, z)) {
                y += 1;
            }
        }
        let mut at = [x, y, z];
        if !self.clear(at)
            && let Some(other) = self.second_start()
        {
            at = other;
        }
        self.ground.start_at(nodes, at)
    }

    fn next(&mut self, nodes: &mut Nodes, from: usize, out: &mut Vec<usize>) {
        let at = nodes.get(from).at;
        let bit = |d: [i32; 3]| 1u32 << ((d[0] + 1) + (d[1] + 1) * 3 + (d[2] + 1) * 9);
        let mut free = 0u32;
        for d in STEPS {
            let to = [at[0] + d[0], at[1] + d[1], at[2] + d[2]];
            let Some(i) = self.accept(nodes, to) else {
                continue;
            };
            free |= bit(d);
            // Every block beside the step has to be free too.
            let clear = (1..7).all(|mask| {
                let part = [0, 1, 2].map(|i| if mask >> i & 1 != 0 { d[i] } else { 0 });
                part == [0, 0, 0] || part == d || free & bit(part) != 0
            });
            if clear && !nodes.get(i).closed {
                out.push(i);
            }
        }
    }
}
