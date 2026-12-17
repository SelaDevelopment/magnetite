// The search for the cheapest way from block to block.

use super::kind::PathKind;
use crate::IdBuild;
use std::collections::HashMap;

// Weight of the distance that is left.
const FUDGE: f32 = 1.5;
const NONE: u32 = u32::MAX;

/// A block on the way.
#[derive(Debug, Clone)]
pub(super) struct Node {
    pub at: [i32; 3],
    pub kind: PathKind,
    /// Extra cost of entering it.
    pub cost: f32,
    pub closed: bool,
    // Cost from the start.
    spent: f32,
    // Guess of the whole way.
    total: f32,
    walked: f32,
    // Place in the heap.
    place: u32,
    from: u32,
}

/// All blocks one search looked at.
#[derive(Debug, Default)]
pub(super) struct Nodes {
    list: Vec<Node>,
    index: HashMap<u64, u32, IdBuild>,
    // Open nodes with the cheapest one first.
    heap: Vec<u32>,
}

// Any odd number that spreads its factors over all bits.
const SPREAD: u64 = 0x9e37_79b9_7f4a_7c15;

/// A position as one number whose low bits differ for blocks side by side.
pub(super) fn key(at: [i32; 3]) -> u64 {
    let [x, y, z] = at.map(|v| v as u32 as u64);
    let k = (x & 0x3ff_ffff) | (z & 0x3ff_ffff) << 26 | (y & 0xfff) << 52;
    let k = k.wrapping_mul(SPREAD);
    k ^ k >> 32
}

fn length(a: [i32; 3], b: [i32; 3]) -> f32 {
    let d = [0, 1, 2].map(|i| (b[i] - a[i]) as f32);
    f64::from(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() as f32
}

fn manhattan(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).map(|i| (a[i] - b[i]).abs()).sum()
}

impl Nodes {
    /// The node of a block.
    pub fn of(&mut self, at: [i32; 3]) -> usize {
        let list = &mut self.list;
        let i = *self.index.entry(key(at)).or_insert_with(|| {
            list.push(Node {
                at,
                kind: PathKind::Blocked,
                cost: 0.0,
                closed: false,
                spent: 0.0,
                total: 0.0,
                walked: 0.0,
                place: NONE,
                from: NONE,
            });
            list.len() as u32 - 1
        });
        i as usize
    }

    pub fn get(&self, i: usize) -> &Node {
        &self.list[i]
    }

    pub fn get_mut(&mut self, i: usize) -> &mut Node {
        &mut self.list[i]
    }

    fn total(&self, place: usize) -> f32 {
        self.heap
            .get(place)
            .map_or(f32::INFINITY, |&n| self.list[n as usize].total)
    }

    fn put(&mut self, place: usize, node: u32) {
        self.heap[place] = node;
        self.list[node as usize].place = place as u32;
    }

    fn rise(&mut self, mut place: usize) {
        let node = self.heap[place];
        let total = self.list[node as usize].total;
        while place > 0 {
            let parent = (place - 1) >> 1;
            if total >= self.total(parent) {
                break;
            }
            self.put(place, self.heap[parent]);
            place = parent;
        }
        self.put(place, node);
    }

    fn sink(&mut self, mut place: usize) {
        let node = self.heap[place];
        let total = self.list[node as usize].total;
        loop {
            let left = 2 * place + 1;
            if left >= self.heap.len() {
                break;
            }
            let (a, b) = (self.total(left), self.total(left + 1));
            let (child, cost) = if a < b { (left, a) } else { (left + 1, b) };
            if cost >= total {
                break;
            }
            self.put(place, self.heap[child]);
            place = child;
        }
        self.put(place, node);
    }

    fn insert(&mut self, node: usize) {
        self.heap.push(node as u32);
        self.rise(self.heap.len() - 1);
    }

    fn pop(&mut self) -> Option<usize> {
        let first = *self.heap.first()?;
        let last = self.heap.pop()?;
        if !self.heap.is_empty() {
            self.heap[0] = last;
            self.sink(0);
        }
        self.list[first as usize].place = NONE;
        Some(first as usize)
    }

    fn change(&mut self, node: usize, total: f32) {
        let n = &mut self.list[node];
        let place = n.place as usize;
        if total < std::mem::replace(&mut n.total, total) {
            self.rise(place);
        } else {
            self.sink(place);
        }
    }
}

/// Knows which blocks a mob gets to from a block.
pub(super) trait Steps {
    /// The block the search starts at.
    fn start(&mut self, nodes: &mut Nodes) -> usize;
    /// Nodes next to one that the mob may go to.
    fn next(&mut self, nodes: &mut Nodes, from: usize, out: &mut Vec<usize>);
    /// Length of a step.
    fn step(&self, a: [i32; 3], b: [i32; 3]) -> f32 {
        length(a, b)
    }
}

/// A way for a mob.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Path {
    /// Blocks to walk through.
    pub nodes: Vec<[i32; 3]>,
    /// What each of them is.
    pub kinds: Vec<PathKind>,
    /// Where it was meant to lead.
    pub target: [i32; 3],
    /// It gets close enough to the target.
    pub reached: bool,
}

impl Path {
    /// Blocks between its end and the target along the axes.
    pub fn misses_by(&self) -> i32 {
        let end = self.nodes.last();
        end.map_or(i32::MAX, |n| manhattan(*n, self.target))
    }

    /// Drops the nodes from one on.
    pub fn cut(&mut self, at: usize) {
        self.nodes.truncate(at);
        self.kinds.truncate(at);
    }
}

/// What a search is after.
pub(super) struct Wish<'a> {
    pub targets: &'a [[i32; 3]],
    /// Blocks along the axes that count as arrived.
    pub reach: i32,
    /// Longest way.
    pub length: f32,
    /// Most blocks to look at.
    pub visits: i32,
}

// The block closest to a target so far.
struct Goal {
    at: [i32; 3],
    left: f32,
    closest: usize,
}

fn left(goals: &mut [Goal], node: usize, at: [i32; 3]) -> f32 {
    let mut best = f32::MAX;
    for g in goals {
        let d = length(at, g.at);
        if d < g.left {
            (g.left, g.closest) = (d, node);
        }
        best = best.min(d);
    }
    best
}

fn rebuild(nodes: &Nodes, goal: &Goal, reached: bool) -> Path {
    let mut path = Path {
        target: goal.at,
        reached,
        ..Path::default()
    };
    let mut at = goal.closest as u32;
    while at != NONE {
        let n = nodes.get(at as usize);
        path.nodes.push(n.at);
        path.kinds.push(n.kind);
        at = n.from;
    }
    path.nodes.reverse();
    path.kinds.reverse();
    path
}

/// The way to the target that is reached first or else the one that ends closest.
pub(super) fn search(steps: &mut impl Steps, wish: &Wish<'_>) -> Option<Path> {
    let mut nodes = Nodes::default();
    let start = steps.start(&mut nodes);
    let first = nodes.get(start).at;
    let mut goals: Vec<Goal> = wish
        .targets
        .iter()
        .map(|&at| Goal {
            at,
            left: f32::MAX,
            closest: start,
        })
        .collect();
    nodes.get_mut(start).total = left(&mut goals, start, first);
    nodes.insert(start);
    let mut reached: Vec<usize> = Vec::new();
    let mut next = Vec::new();
    for _ in 1..wish.visits {
        let Some(i) = nodes.pop() else {
            break;
        };
        nodes.get_mut(i).closed = true;
        let at = nodes.get(i).at;
        let there = |g: &Goal| manhattan(at, g.at) <= wish.reach;
        reached.extend((0..goals.len()).filter(|&g| there(&goals[g])));
        if !reached.is_empty() {
            break;
        }
        if length(at, first) >= wish.length {
            continue;
        }
        next.clear();
        steps.next(&mut nodes, i, &mut next);
        let (spent, walked) = (nodes.get(i).spent, nodes.get(i).walked);
        for &n in &next {
            let to = nodes.get(n).at;
            let step = steps.step(at, to);
            let node = nodes.get_mut(n);
            node.walked = walked + step;
            let cost = spent + step + node.cost;
            let open = node.place != NONE;
            if node.walked >= wish.length || open && cost >= node.spent {
                continue;
            }
            (node.from, node.spent) = (i as u32, cost);
            let total = cost + left(&mut goals, n, to) * FUDGE;
            if open {
                nodes.change(n, total);
            } else {
                nodes.get_mut(n).total = total;
                nodes.insert(n);
            }
        }
    }
    if !reached.is_empty() {
        let ways = reached.iter().map(|&g| rebuild(&nodes, &goals[g], true));
        return ways.min_by_key(|p| p.nodes.len());
    }
    let ways = goals.iter().map(|g| rebuild(&nodes, g, false));
    ways.min_by_key(|p| (p.misses_by(), p.nodes.len()))
}
