// Ways of mobs that only swim.

use super::kind::PathKind;
use super::search::{Nodes, Steps, key};
use super::walker::Walker;
use crate::IdBuild;
use crate::math::mth;
use crate::physics::BlockView;
use magnetite_data::blocks::{self, Fluid};
use std::collections::HashMap;

// Extra cost of a block without water.
const DRY: f32 = 8.0;
// Down, up, north, south, west and east.
const STEPS: [[i32; 3]; 6] = [
    [0, -1, 0],
    [0, 1, 0],
    [0, 0, -1],
    [0, 0, 1],
    [-1, 0, 0],
    [1, 0, 0],
];
// Pairs of sides in the order north, east, south and west.
const CORNERS: [[usize; 2]; 4] = [[2, 5], [5, 3], [3, 4], [4, 2]];

/// Finds ways through water.
pub(super) struct Dive<'a, V> {
    view: &'a V,
    mob: &'a Walker,
    // Dolphins jump out of the water.
    breaches: bool,
    seen: HashMap<u64, PathKind, IdBuild>,
}

impl<'a, V: BlockView> Dive<'a, V> {
    pub fn new(view: &'a V, mob: &'a Walker) -> Self {
        Self {
            view,
            mob,
            breaches: mob.name == "minecraft:dolphin",
            seen: HashMap::default(),
        }
    }

    fn state(&self, at: [i32; 3]) -> u32 {
        self.view.block(at[0], at[1], at[2])
    }

    fn kind(&mut self, at: [i32; 3]) -> PathKind {
        let key = key(at);
        if let Some(kind) = self.seen.get(&key) {
            return *kind;
        }
        let kind = self.read(at);
        self.seen.insert(key, kind);
        kind
    }

    fn read(&self, at: [i32; 3]) -> PathKind {
        let [w, h, d] = self.mob.size;
        for x in at[0]..at[0] + w {
            for y in at[1]..at[1] + h {
                for z in at[2]..at[2] + d {
                    let state = self.state([x, y, z]);
                    let fluid = blocks::fluid(state);
                    if fluid == Fluid::None
                        && blocks::swims_through(self.state([x, y - 1, z]))
                        && blocks::is_air_state(state)
                    {
                        return PathKind::Breach;
                    }
                    if fluid != Fluid::Water {
                        return PathKind::Blocked;
                    }
                }
            }
        }
        let last = [at[0] + w - 1, at[1] + h - 1, at[2] + d - 1];
        if blocks::swims_through(self.state(last)) {
            PathKind::Water
        } else {
            PathKind::Blocked
        }
    }

    fn accept(&mut self, nodes: &mut Nodes, at: [i32; 3]) -> Option<usize> {
        let kind = self.kind(at);
        if kind != PathKind::Water && !(self.breaches && kind == PathKind::Breach) {
            return None;
        }
        let cost = self.mob.cost(kind);
        if cost < 0.0 {
            return None;
        }
        let dry = blocks::fluid(self.state(at)) == Fluid::None;
        let i = nodes.of(at);
        let node = nodes.get_mut(i);
        (node.kind, node.cost) = (kind, node.cost.max(cost));
        if dry {
            node.cost += DRY;
        }
        Some(i)
    }
}

impl<V: BlockView> Steps for Dive<'_, V> {
    fn start(&mut self, nodes: &mut Nodes) -> usize {
        let low = self.mob.bbox.min;
        nodes.of([low.x, low.y + 0.5, low.z].map(mth::floor))
    }

    fn next(&mut self, nodes: &mut Nodes, from: usize, out: &mut Vec<usize>) {
        let at = nodes.get(from).at;
        let to = |d: [i32; 3]| [at[0] + d[0], at[1] + d[1], at[2] + d[2]];
        let sides = STEPS.map(|d| self.accept(nodes, to(d)));
        out.extend(sides.iter().flatten().filter(|i| !nodes.get(**i).closed));
        for [a, b] in CORNERS {
            if sides[a].is_none() || sides[b].is_none() {
                continue;
            }
            let d = [0, 1, 2].map(|i| STEPS[a][i] + STEPS[b][i]);
            let corner = self.accept(nodes, to(d));
            out.extend(corner.filter(|i| !nodes.get(*i).closed));
        }
    }
}
