// Ways of mobs that walk and of those that walk and swim.

use super::kind::{Blocks, PathKind};
use super::search::{Nodes, Steps, key};
use super::walker::Walker;
use crate::IdBuild;
use crate::math::{Aabb, Vec3, mth};
use crate::mob::control::in_block_tag;
use crate::physics::{self, BlockView};
use PathKind::*;
use magnetite_data::blocks::{self, Fluid};
use magnetite_data::entity_facts::PathStyle;
use std::collections::HashMap;

// Highest step up that a jump reaches.
const JUMP: f64 = 1.125;
// Squared distance a creaking goes away from its heart.
const HEART_RANGE: f64 = 1024.0;
// South, west, north and east with their steps.
const SIDES: [[i32; 2]; 4] = [[0, 1], [-1, 0], [0, -1], [1, 0]];
// Order the sides are looked at.
const ORDER: [usize; 4] = [2, 3, 0, 1];

fn water(state: u32) -> bool {
    blocks::fluid(state) == Fluid::Water
}

/// Height of the floor at a block.
pub(crate) fn floor_level(view: &impl BlockView, at: [i32; 3]) -> f64 {
    let below = view.block(at[0], at[1] - 1, at[2]);
    let tops = blocks::collision_boxes(below).iter().map(|b| b[4]);
    f64::from(at[1] - 1) + tops.fold(0.0, f64::max)
}

/// Reads kinds of blocks for walking mobs.
pub(super) struct Ground<'a, V> {
    pub blocks: Blocks<'a, V>,
    pub mob: &'a Walker,
    // Kinds of blocks for the whole body of the mob.
    body: HashMap<u64, PathKind, IdBuild>,
}

/// The kind of a block with the floor and the blocks around it.
pub(super) fn plain_kind<V: BlockView>(
    blocks: &mut Blocks<'_, V>,
    at: [i32; 3],
    min_y: i32,
) -> PathKind {
    let kind = blocks.at(at);
    if kind != Open || at[1] <= min_y {
        return kind;
    }
    match blocks.at([at[0], at[1] - 1, at[2]]) {
        Open | Water | Lava | Walkable => Open,
        Fire => Fire,
        Damaging => Damaging,
        Sticky => Sticky,
        PowderSnow => OnTopOfPowderSnow,
        DamageCautious => DamageCautious,
        DropDown => OnTopOfDropDown,
        _ => beside(blocks, at, Walkable),
    }
}

/// What the blocks around one make of it.
pub(super) fn beside<V: BlockView>(
    blocks: &mut Blocks<'_, V>,
    at: [i32; 3],
    kind: PathKind,
) -> PathKind {
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                if dx == 0 && dz == 0 {
                    continue;
                }
                match blocks.at([at[0] + dx, at[1] + dy, at[2] + dz]) {
                    Damaging => return DamagingInNeighbor,
                    Fire | Lava => return FireInNeighbor,
                    Water => return WaterBorder,
                    DamageCautious => return DamageCautious,
                    _ => {}
                }
            }
        }
    }
    kind
}

impl<'a, V: BlockView> Ground<'a, V> {
    pub fn new(view: &'a V, mob: &'a Walker) -> Self {
        Self {
            blocks: Blocks::new(view),
            mob,
            body: HashMap::default(),
        }
    }

    fn amphibious(&self) -> bool {
        matches!(self.mob.style, PathStyle::Amphibious | PathStyle::Frog)
    }

    fn state(&self, at: [i32; 3]) -> u32 {
        self.blocks.view.block(at[0], at[1], at[2])
    }

    // True for a block too far from the heart of a creaking.
    fn astray(&self, at: [i32; 3]) -> bool {
        let Some(home) = self.mob.home else {
            return false;
        };
        let far = |p: [i32; 3]| -> f64 {
            (0..3)
                .map(|i| f64::from(p[i] - home[i]).powi(2))
                .sum::<f64>()
        };
        let away = far(at);
        away > HEART_RANGE && away >= far(self.mob.block)
    }

    /// The kind of a single block for this mob.
    pub fn kind(&mut self, at: [i32; 3]) -> PathKind {
        match self.mob.style {
            PathStyle::Fly => super::fly::kind(self, at),
            _ if self.astray(at) => Blocked,
            PathStyle::Frog
                if in_block_tag(
                    self.state([at[0], at[1] - 1, at[2]]),
                    "minecraft:frog_prefer_jump_to",
                ) =>
            {
                Open
            }
            _ if self.amphibious() && self.blocks.at(at) == Water => {
                let around = [
                    [0, -1, 0],
                    [0, 1, 0],
                    [0, 0, -1],
                    [0, 0, 1],
                    [-1, 0, 0],
                    [1, 0, 0],
                ];
                let walled = |d: [i32; 3]| {
                    self.blocks.at([at[0] + d[0], at[1] + d[1], at[2] + d[2]]) == Blocked
                };
                if around.into_iter().any(walled) {
                    WaterBorder
                } else {
                    Water
                }
            }
            _ => plain_kind(&mut self.blocks, at, self.mob.min_y),
        }
    }

    /// The kind of a block for the whole body with its low corner there.
    pub fn body_kind(&mut self, at: [i32; 3]) -> PathKind {
        let key = key(at);
        if let Some(kind) = self.body.get(&key) {
            return *kind;
        }
        let kind = self.read_body(at);
        self.body.insert(key, kind);
        kind
    }

    // Every kind of block the body would touch as a bit set.
    fn touched(&mut self, at: [i32; 3]) -> u32 {
        let mut set = 0u32;
        for dx in 0..self.mob.size[0] {
            for dy in 0..self.mob.size[1] {
                for dz in 0..self.mob.size[2] {
                    let mut kind = self.kind([at[0] + dx, at[1] + dy, at[2] + dz]);
                    let passes = self.mob.passes_doors;
                    if kind == DoorWoodClosed && self.mob.opens_doors && passes {
                        kind = WalkableDoor;
                    }
                    if kind == DoorOpen && !passes {
                        kind = Blocked;
                    }
                    if kind == Rail {
                        let [x, y, z] = self.mob.block;
                        if self.kind([x, y, z]) != Rail && self.kind([x, y - 1, z]) != Rail {
                            kind = UnpassableRail;
                        }
                    }
                    set |= 1 << kind as u32;
                }
            }
        }
        set
    }

    fn read_body(&mut self, at: [i32; 3]) -> PathKind {
        let set = self.touched(at);
        let has = |k: PathKind| set & 1 << k as u32 != 0;
        if let (1, Some(only)) = (set.count_ones(), Walker::kinds(set).next()) {
            return only;
        }
        if has(Fence) {
            return Fence;
        }
        if has(UnpassableRail) {
            return UnpassableRail;
        }
        let mut worst = Blocked;
        let mut most = self.mob.cost(Blocked);
        for kind in Walker::kinds(set) {
            let cost = self.mob.cost(kind);
            if cost < 0.0 {
                return kind;
            }
            if cost >= most {
                (worst, most) = (kind, cost);
            }
        }
        let here = self.kind(at);
        if self.mob.size[0] > 1 {
            let cheaper = self.mob.cost(here) < most && self.mob.cost(BigMobsCloseToDanger) < most;
            return if cheaper { BigMobsCloseToDanger } else { worst };
        }
        if here == Open && worst != Open && most == 0.0 {
            Open
        } else {
            worst
        }
    }

    /// The first node of a way at a block.
    pub fn start_at(&mut self, nodes: &mut Nodes, at: [i32; 3]) -> usize {
        let i = nodes.of(at);
        let kind = self.body_kind(at);
        let node = nodes.get_mut(i);
        (node.kind, node.cost) = (kind, self.mob.cost(kind));
        i
    }

    // True when a block holds the mob up.
    fn holds(&mut self, at: [i32; 3]) -> bool {
        let kind = self.body_kind(at);
        kind != Open && self.mob.cost(kind) >= 0.0
    }

    // Fluid the mob stands on.
    fn stands_on(&self, state: u32) -> bool {
        self.mob.lava_walker && blocks::fluid(state) == Fluid::Lava
    }

    // Height of the first block of a way.
    fn start_height(&self) -> i32 {
        let mob = self.mob;
        let (x, z) = (mob.block[0], mob.block[2]);
        let mut y = mob.block[1];
        let mut state = self.state([x, y, z]);
        if self.stands_on(state) {
            while self.stands_on(state) {
                y += 1;
                state = self.state([x, y, z]);
            }
            return y - 1;
        }
        if mob.floats && mob.in_water {
            while water(state) {
                y += 1;
                state = self.state([x, y, z]);
            }
            return y - 1;
        }
        if mob.on_ground {
            return mth::floor(mob.pos.y + 0.5);
        }
        // Falling mobs start where they land.
        let mut below = mth::floor(mob.pos.y + 1.0);
        while below > mob.min_y {
            y = below;
            below -= 1;
            let state = self.state([x, below, z]);
            if !blocks::is_air_state(state) && !blocks::walks_through(state) {
                break;
            }
        }
        y
    }

    fn ground_start(&mut self, nodes: &mut Nodes) -> usize {
        let y = self.start_height();
        let (block, b) = (self.mob.block, self.mob.bbox);
        let middle = [block[0], y, block[2]];
        if !self.holds(middle) {
            let corners = [
                (b.min.x, b.min.z),
                (b.min.x, b.max.z),
                (b.max.x, b.min.z),
                (b.max.x, b.max.z),
            ];
            for (x, z) in corners {
                let at = [mth::floor(x), y, mth::floor(z)];
                if self.holds(at) {
                    return self.start_at(nodes, at);
                }
            }
        }
        self.start_at(nodes, middle)
    }

    // Height a mob stands at in a block.
    fn floor(&self, at: [i32; 3]) -> f64 {
        if (self.mob.floats || self.amphibious()) && water(self.state(at)) {
            return f64::from(at[1]) + 0.5;
        }
        floor_level(self.blocks.view, at)
    }

    fn collides(&self, b: &Aabb) -> bool {
        let view = self.blocks.view;
        let at = self.mob.pos;
        if view.border().is_some_and(|e| e.stops(at.x, at.z, b))
            || !physics::collect_boxes_for(view, b, &self.mob.shaper).is_empty()
        {
            return true;
        }
        let mut solid = Vec::new();
        view.solids(b, &self.mob.shaper, &mut solid);
        solid.iter().any(|s| s.intersects(b))
    }

    // True when nothing is between the mob and a node.
    fn reaches(&self, at: [i32; 3]) -> bool {
        let mut b = self.mob.bbox;
        let size = b.max - b.min;
        let way = Vec3::new(
            f64::from(at[0]) - self.mob.pos.x + size.x / 2.0,
            f64::from(at[1]) - self.mob.pos.y + size.y / 2.0,
            f64::from(at[2]) - self.mob.pos.z + size.z / 2.0,
        );
        let steps = (way.length() / ((size.x + size.y + size.z) / 3.0)).ceil() as i32;
        let step = way * f64::from(1.0 / steps as f32);
        (0..steps).all(|_| {
            b = b.move_by(step);
            !self.collides(&b)
        })
    }

    // Enters a node that the mob may stand on.
    fn enter(&self, nodes: &mut Nodes, at: [i32; 3], kind: PathKind) -> usize {
        let i = nodes.of(at);
        let node = nodes.get_mut(i);
        (node.kind, node.cost) = (kind, node.cost.max(self.mob.cost(kind)));
        i
    }

    fn shut(nodes: &mut Nodes, at: [i32; 3]) -> usize {
        let i = nodes.of(at);
        let node = nodes.get_mut(i);
        (node.kind, node.cost) = (Blocked, -1.0);
        i
    }

    // The node a step to a block leads to.
    fn accept(
        &mut self,
        nodes: &mut Nodes,
        at: [i32; 3],
        jump: i32,
        from: &From,
        side: [i32; 2],
    ) -> Option<usize> {
        if self.floor(at) - from.floor > JUMP.max(f64::from(self.mob.step)) {
            return None;
        }
        let kind = self.body_kind(at);
        let mut best = (self.mob.cost(kind) >= 0.0).then(|| self.enter(nodes, at, kind));
        if partial(from.kind)
            && let Some(i) = best
            && nodes.get(i).cost >= 0.0
            && !self.reaches(at)
        {
            best = None;
        }
        if kind == Walkable || self.amphibious() && kind == Water {
            return best;
        }
        let bad = best.is_none_or(|i| nodes.get(i).cost < 0.0);
        if bad
            && jump > 0
            && (kind != Fence || self.mob.over_fences)
            && !matches!(kind, UnpassableRail | DropDown | PowderSnow)
        {
            return self.jump_on(nodes, at, jump, from, side);
        }
        if !self.amphibious() && kind == Water && !self.mob.floats {
            return self.sink(nodes, at, best);
        }
        if kind == Open {
            return Some(self.fall(nodes, at));
        }
        if partial(kind) && best.is_none() {
            let i = nodes.of(at);
            let node = nodes.get_mut(i);
            (node.closed, node.kind, node.cost) = (true, kind, -1.0);
            return Some(i);
        }
        best
    }

    // The block above one with room for the jump.
    fn jump_on(
        &mut self,
        nodes: &mut Nodes,
        at: [i32; 3],
        jump: i32,
        from: &From,
        side: [i32; 2],
    ) -> Option<usize> {
        let above = self.accept(nodes, [at[0], at[1] + 1, at[2]], jump - 1, from, side)?;
        let node = nodes.get(above);
        if self.mob.width >= 1.0 || !matches!(node.kind, Open | Walkable) {
            return Some(above);
        }
        let back = [at[0] - side[0], at[1] + 1, at[2] - side[1]];
        let (x, z) = (f64::from(back[0]) + 0.5, f64::from(back[2]) + 0.5);
        let half = f64::from(self.mob.width) / 2.0;
        let top = f64::from(self.mob.height) + self.floor(node.at) - 0.002;
        // The way down from a tall block turns the box around.
        let feet = self.floor(back) + 0.001;
        let room = Aabb::new(
            Vec3::new(x - half, feet.min(top), z - half),
            Vec3::new(x + half, feet.max(top), z + half),
        );
        (!self.collides(&room)).then_some(above)
    }

    // The bottom of the water below a block.
    fn sink(&mut self, nodes: &mut Nodes, at: [i32; 3], best: Option<usize>) -> Option<usize> {
        let mut best = best;
        let mut y = at[1] - 1;
        while y > self.mob.min_y {
            let below = [at[0], y, at[2]];
            if self.body_kind(below) != Water {
                return best;
            }
            best = Some(self.enter(nodes, below, Water));
            y -= 1;
        }
        best
    }

    // The ground below a block.
    fn fall(&mut self, nodes: &mut Nodes, at: [i32; 3]) -> usize {
        for y in (self.mob.min_y..at[1]).rev() {
            let below = [at[0], y, at[2]];
            if at[1] - y > self.mob.fall {
                return Self::shut(nodes, below);
            }
            let kind = self.body_kind(below);
            if kind == Open {
                continue;
            }
            return if self.mob.cost(kind) >= 0.0 {
                self.enter(nodes, below, kind)
            } else {
                Self::shut(nodes, below)
            };
        }
        Self::shut(nodes, at)
    }

    // True for a node a step may lead to.
    fn open(nodes: &Nodes, to: Option<usize>, from: usize) -> Option<usize> {
        let i = to?;
        let node = nodes.get(i);
        (!node.closed && (node.cost >= 0.0 || nodes.get(from).cost < 0.0)).then_some(i)
    }

    // True when the corner between two sides is free.
    fn corner(&self, nodes: &Nodes, y: i32, a: Option<usize>, b: Option<usize>) -> bool {
        let (Some(a), Some(b)) = (a.map(|i| nodes.get(i)), b.map(|i| nodes.get(i))) else {
            return false;
        };
        if a.at[1] > y || b.at[1] > y || a.kind == WalkableDoor || b.kind == WalkableDoor {
            return false;
        }
        if self.mob.width > 1.0 && (a.cost > 0.0 || b.cost > 0.0) {
            return false;
        }
        let posts = a.kind == Fence && b.kind == Fence && self.mob.width < 0.5;
        let free = |n: &super::search::Node| n.at[1] < y || n.cost >= 0.0 || posts;
        free(a) && free(b)
    }

    fn ground_next(&mut self, nodes: &mut Nodes, i: usize, out: &mut Vec<usize>) {
        let at = nodes.get(i).at;
        let above = self.body_kind([at[0], at[1] + 1, at[2]]);
        let from = From {
            kind: self.body_kind(at),
            floor: self.floor(at),
        };
        let jump = if self.mob.cost(above) >= 0.0 && from.kind != Sticky {
            mth::floor(f64::from(self.mob.step.max(1.0)))
        } else {
            0
        };
        let mut sides = [None; 4];
        for s in ORDER {
            let d = SIDES[s];
            let to = [at[0] + d[0], at[1], at[2] + d[1]];
            sides[s] = self.accept(nodes, to, jump, &from, d);
            out.extend(Self::open(nodes, sides[s], i));
        }
        for s in ORDER {
            let turn = (s + 1) % 4;
            if !self.corner(nodes, at[1], sides[s], sides[turn]) {
                continue;
            }
            let (a, b) = (SIDES[s], SIDES[turn]);
            let to = [at[0] + a[0] + b[0], at[1], at[2] + a[1] + b[1]];
            let Some(i) = self.accept(nodes, to, jump, &from, a) else {
                continue;
            };
            let node = nodes.get(i);
            if !node.closed && node.kind != WalkableDoor && node.cost >= 0.0 {
                out.push(i);
            }
        }
        if self.amphibious() {
            self.rise_and_dive(nodes, i, jump, &from, out);
        }
    }

    fn rise_and_dive(
        &mut self,
        nodes: &mut Nodes,
        i: usize,
        jump: i32,
        from: &From,
        out: &mut Vec<usize>,
    ) {
        let [x, y, z] = nodes.get(i).at;
        let up = self.accept(nodes, [x, y + 1, z], (jump - 1).max(0), from, [0, 0]);
        let down = self.accept(nodes, [x, y - 1, z], jump, from, [0, 0]);
        let wet = |n: &usize| nodes.get(*n).kind == Water;
        let up = Self::open(nodes, up, i).filter(wet);
        let down = Self::open(nodes, down, i).filter(wet);
        out.extend(up);
        out.extend(down.filter(|_| from.kind != DropDown));
        // Frogs like to stay close to the surface.
        if self.mob.style == PathStyle::Frog {
            for &n in out.iter() {
                let node = nodes.get_mut(n);
                if node.kind == Water && node.at[1] < self.mob.sea - 10 {
                    node.cost += 1.0;
                }
            }
        }
    }
}

// The block a step starts at.
struct From {
    kind: PathKind,
    floor: f64,
}

// True for blocks with a shape a mob may stand beside.
fn partial(kind: PathKind) -> bool {
    matches!(kind, Fence | DoorWoodClosed | DoorIronClosed)
}

impl<V: BlockView> Steps for Ground<'_, V> {
    fn start(&mut self, nodes: &mut Nodes) -> usize {
        if !self.amphibious() || !self.mob.in_water {
            return self.ground_start(nodes);
        }
        let low = self.mob.bbox.min;
        let rise = if self.mob.style == PathStyle::Frog {
            0.0
        } else {
            0.5
        };
        self.start_at(nodes, [low.x, low.y + rise, low.z].map(mth::floor))
    }

    fn next(&mut self, nodes: &mut Nodes, from: usize, out: &mut Vec<usize>) {
        self.ground_next(nodes, from, out);
    }

    fn step(&self, a: [i32; 3], b: [i32; 3]) -> f32 {
        // Wardens do not mind heights.
        let up = if self.mob.name == "minecraft:warden" {
            0
        } else {
            b[1] - a[1]
        };
        let d = [b[0] - a[0], up, b[2] - a[2]].map(|v| v as f32);
        f64::from(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() as f32
    }
}
