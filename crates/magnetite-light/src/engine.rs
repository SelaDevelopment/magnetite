// Port of the vanilla sky and block light engines over a region.

use crate::props::{
    DIRS, DOWN, EAST, Info, NORTH, SOUTH, UP, WEST, air, emission, empty_shape, opacity, opposite,
    shape_occludes,
};
use crate::region::{Layer, Region};
use magnetite_world::Nibbles;
use std::collections::VecDeque;

// Queue entry bits, laid out like vanilla.
const LEVEL_MASK: u16 = 15;
const DIRECTIONS_MASK: u16 = 0b11_1111 << 4;
const FROM_EMPTY_SHAPE: u16 = 1 << 10;
const FROM_EMISSION: u16 = 1 << 11;

#[inline]
fn dir_bit(d: usize) -> u16 {
    1 << (d + 4)
}

#[inline]
fn with_level(e: u16, level: i32) -> u16 {
    (e & !LEVEL_MASK) | (level as u16 & LEVEL_MASK)
}

#[inline]
fn level_of(e: u16) -> i32 {
    (e & LEVEL_MASK) as i32
}

#[inline]
fn has_dir(e: u16, d: usize) -> bool {
    e & dir_bit(d) != 0
}

fn decrease_skip_one(old: i32, skip: usize) -> u16 {
    with_level(DIRECTIONS_MASK & !dir_bit(skip), old)
}

fn decrease_all(old: i32) -> u16 {
    with_level(DIRECTIONS_MASK, old)
}

fn increase_from_emission(level: i32, from_empty: bool) -> u16 {
    let e = DIRECTIONS_MASK | FROM_EMISSION | if from_empty { FROM_EMPTY_SHAPE } else { 0 };
    with_level(e, level)
}

fn increase_skip_one(level: i32, from_empty: bool, skip: usize) -> u16 {
    let e = (DIRECTIONS_MASK & !dir_bit(skip)) | if from_empty { FROM_EMPTY_SHAPE } else { 0 };
    with_level(e, level)
}

fn increase_only_one(level: i32, from_empty: bool, dir: usize) -> u16 {
    with_level(
        dir_bit(dir) | if from_empty { FROM_EMPTY_SHAPE } else { 0 },
        level,
    )
}

fn increase_sky_source(down: bool, n: bool, s: bool, w: bool, e: bool) -> u16 {
    let mut v = 15;
    for (on, d) in [(down, DOWN), (n, NORTH), (s, SOUTH), (w, WEST), (e, EAST)] {
        if on {
            v |= dir_bit(d);
        }
    }
    v
}

const PULL_LIGHT_IN: u16 = DIRECTIONS_MASK | 1;
const REMOVE_TOP_SKY_SOURCE: u16 = DIRECTIONS_MASK | 15;

fn remove_sky_source() -> u16 {
    decrease_skip_one(15, UP)
}

fn add_sky_source() -> u16 {
    increase_skip_one(15, false, UP)
}

/// Block position.
pub(crate) type Node = (i32, i32, i32);

/// Light queues for one layer.
#[derive(Default)]
pub(crate) struct Queues {
    increase: VecDeque<(Node, u16)>,
    decrease: VecDeque<(Node, u16)>,
}

/// Runs vanilla light propagation for one layer of a region.
pub(crate) struct Engine<'r, 'a> {
    pub region: &'r mut Region<'a>,
    pub layer: Layer,
    q: Queues,
}

impl<'r, 'a> Engine<'r, 'a> {
    pub fn new(region: &'r mut Region<'a>, layer: Layer) -> Self {
        Self {
            region,
            layer,
            q: Queues::default(),
        }
    }

    /// Engine that reuses the queue memory of an earlier run.
    pub fn with_queues(region: &'r mut Region<'a>, layer: Layer, q: Queues) -> Self {
        Self { region, layer, q }
    }

    /// Hands back the queue memory, empty after a run.
    pub fn into_queues(self) -> Queues {
        self.q
    }

    #[inline]
    fn level(&self, n: Node) -> i32 {
        self.region.level(self.layer, n.0, n.1, n.2)
    }

    #[inline]
    fn set(&mut self, n: Node, v: i32) {
        self.region.set_level(self.layer, n.0, n.1, n.2, v);
    }

    #[inline]
    fn storing(&self, n: Node) -> bool {
        self.region.storing_block(self.layer, n.0, n.1, n.2)
    }

    #[inline]
    fn enqueue_increase(&mut self, n: Node, data: u16) {
        self.q.increase.push_back((n, data));
    }

    #[inline]
    fn enqueue_decrease(&mut self, n: Node, data: u16) {
        self.q.decrease.push_back((n, data));
    }

    // Increase entries are pruned when they can not reach the target chunk.
    #[inline]
    fn reaches(&self, n: Node, level: i32) -> bool {
        level > self.region.reach(n.0, n.2)
    }

    /// Runs queued checks and propagation to completion.
    pub fn run(&mut self) {
        while let Some((n, data)) = self.q.decrease.pop_front() {
            match self.layer {
                Layer::Block => self.block_decrease(n, data),
                Layer::Sky => self.sky_decrease(n, data),
            }
        }
        while let Some((n, data)) = self.q.increase.pop_front() {
            let mut from_level = self.level(n);
            let target = level_of(data);
            if data & FROM_EMISSION != 0 && from_level < target {
                self.set(n, target);
                from_level = target;
            }
            if from_level == target {
                self.increase(n, data, from_level);
            }
        }
    }

    /// Queues a vanilla light check of one block.
    pub fn check(&mut self, n: Node) {
        match self.layer {
            Layer::Block => self.block_check(n),
            Layer::Sky => self.sky_check(n),
        }
    }

    fn source_state(&self, n: Node, data: u16) -> Info {
        if data & FROM_EMPTY_SHAPE != 0 {
            air()
        } else {
            self.region.state(n.0, n.1, n.2)
        }
    }

    // Shared increase step of both engines.
    fn increase(&mut self, from: Node, data: u16, from_level: i32) {
        let sky = self.layer == Layer::Sky;
        let empty_below = if sky {
            self.empty_sections_below_at_border(from)
        } else {
            0
        };
        let mut from_state = None;
        for (d, &(dx, dy, dz)) in DIRS.iter().enumerate() {
            if !has_dir(data, d) {
                continue;
            }
            let to = (from.0 + dx, from.1 + dy, from.2 + dz);
            if !self.storing(to) {
                continue;
            }
            let to_level = self.level(to);
            if from_level <= to_level + 1 {
                continue;
            }
            let to_state = self.region.state(to.0, to.1, to.2);
            let new_level = from_level - opacity(to_state);
            if new_level <= to_level {
                continue;
            }
            let fs = *from_state.get_or_insert_with(|| self.source_state(from, data));
            if shape_occludes(fs, to_state, d) {
                continue;
            }
            self.set(to, new_level);
            if new_level > 1 && self.reaches(to, new_level) {
                self.enqueue_increase(
                    to,
                    increase_skip_one(new_level, empty_shape(to_state), opposite(d)),
                );
            }
            if sky {
                self.spread_below_empty(to, d, new_level, true, empty_below);
            }
        }
    }

    fn block_emission(&self, n: Node, state: Info) -> i32 {
        let e = emission(state);
        if e > 0 && self.region.light_on(n.0 >> 4, n.2 >> 4) {
            e
        } else {
            0
        }
    }

    fn block_check(&mut self, n: Node) {
        if !self.storing(n) {
            return;
        }
        let state = self.region.state(n.0, n.1, n.2);
        let e = self.block_emission(n, state);
        let old = self.level(n);
        if e < old {
            self.set(n, 0);
            self.enqueue_decrease(n, decrease_all(old));
        } else {
            self.enqueue_decrease(n, PULL_LIGHT_IN);
        }
        if e > 0 {
            self.enqueue_increase(n, increase_from_emission(e, empty_shape(state)));
        }
    }

    fn block_decrease(&mut self, from: Node, data: u16) {
        let old_from = level_of(data);
        for (d, &(dx, dy, dz)) in DIRS.iter().enumerate() {
            if !has_dir(data, d) {
                continue;
            }
            let to = (from.0 + dx, from.1 + dy, from.2 + dz);
            if !self.storing(to) {
                continue;
            }
            let to_level = self.level(to);
            if to_level == 0 {
                continue;
            }
            if to_level < old_from {
                let to_state = self.region.state(to.0, to.1, to.2);
                let e = self.block_emission(to, to_state);
                self.set(to, 0);
                if e < to_level {
                    self.enqueue_decrease(to, decrease_skip_one(to_level, opposite(d)));
                }
                if e > 0 {
                    self.enqueue_increase(to, increase_from_emission(e, empty_shape(to_state)));
                }
            } else {
                self.enqueue_increase(to, increase_only_one(to_level, false, opposite(d)));
            }
        }
    }

    /// Enables block light for a chunk and queues its emitters.
    pub fn block_sources(&mut self, cx: i32, cz: i32) {
        let Some(slot) = self.region.slot_mut(cx, cz) else {
            return;
        };
        *slot.lit = true;
        let blocks = slot.blocks;
        let min_y = self.region.min_y;
        let mut found = Vec::new();
        for (si, s) in blocks.iter().enumerate() {
            if s.is_empty() {
                continue;
            }
            let y0 = min_y + si as i32 * 16;
            s.blocks.for_each_where(
                |v| emission(crate::props::info(v)) > 0,
                |i, v| {
                    let n = (
                        cx * 16 + (i & 15) as i32,
                        y0 + (i >> 8) as i32,
                        cz * 16 + ((i >> 4) & 15) as i32,
                    );
                    found.push((n, crate::props::info(v)));
                },
            );
        }
        for (n, st) in found {
            let e = emission(st);
            if self.reaches(n, e) {
                self.enqueue_increase(n, increase_from_emission(e, empty_shape(st)));
            }
        }
    }

    // Sky engine.

    fn sky_check(&mut self, n: Node) {
        let (x, y, z) = n;
        let lowest = if self.region.light_on(x >> 4, z >> 4) {
            self.region.lowest_source(x, z, i32::MAX)
        } else {
            i32::MAX
        };
        if lowest != i32::MAX {
            self.update_sources_in_column(x, z, lowest);
        }
        if !self.storing(n) {
            return;
        }
        if y >= lowest {
            self.enqueue_decrease(n, remove_sky_source());
            self.enqueue_increase(n, add_sky_source());
        } else {
            let old = self.level(n);
            if old > 0 {
                self.set(n, 0);
                self.enqueue_decrease(n, decrease_all(old));
            } else {
                self.enqueue_decrease(n, PULL_LIGHT_IN);
            }
        }
    }

    fn update_sources_in_column(&mut self, x: i32, z: i32, lowest: i32) {
        let bottom = self.region.min_light * 16;
        self.remove_sources_below(x, z, lowest, bottom);
        self.add_sources_above(x, z, lowest, bottom);
    }

    fn remove_sources_below(&mut self, x: i32, z: i32, lowest: i32, bottom: i32) {
        if lowest <= bottom {
            return;
        }
        let start = lowest - 1;
        let mut sy = start >> 4;
        while sy >= self.region.min_light {
            if self.region.storing(Layer::Sky, x >> 4, sy, z >> 4) {
                let section_bottom = sy * 16;
                let mut y = (section_bottom + 15).min(start);
                while y >= section_bottom {
                    let n = (x, y, z);
                    if self.level(n) != 15 {
                        return;
                    }
                    self.set(n, 0);
                    let data = if y == lowest - 1 {
                        REMOVE_TOP_SKY_SOURCE
                    } else {
                        remove_sky_source()
                    };
                    self.enqueue_decrease(n, data);
                    y -= 1;
                }
            }
            sy -= 1;
        }
    }

    fn add_sources_above(&mut self, x: i32, z: i32, lowest: i32, bottom: i32) {
        let r = &*self.region;
        let neighbour = r
            .lowest_source(x - 1, z, i32::MIN)
            .max(r.lowest_source(x + 1, z, i32::MIN))
            .max(
                r.lowest_source(x, z - 1, i32::MIN)
                    .max(r.lowest_source(x, z + 1, i32::MIN)),
            );
        let start = lowest.max(bottom);
        let mut sy = start >> 4;
        while !self.region.is_above_data(x >> 4, sy, z >> 4) {
            if self.region.storing(Layer::Sky, x >> 4, sy, z >> 4) {
                let section_bottom = sy * 16;
                for y in section_bottom.max(start)..=section_bottom + 15 {
                    let n = (x, y, z);
                    if self.level(n) == 15 {
                        return;
                    }
                    self.set(n, 15);
                    if y < neighbour || y == lowest {
                        self.enqueue_increase(n, add_sky_source());
                    }
                }
            }
            sy += 1;
        }
    }

    fn sky_decrease(&mut self, from: Node, data: u16) {
        let empty_below = self.empty_sections_below_at_border(from);
        let old_from = level_of(data);
        for (d, &(dx, dy, dz)) in DIRS.iter().enumerate() {
            if !has_dir(data, d) {
                continue;
            }
            let to = (from.0 + dx, from.1 + dy, from.2 + dz);
            if !self.storing(to) {
                continue;
            }
            let to_level = self.level(to);
            if to_level == 0 {
                continue;
            }
            if to_level < old_from {
                self.set(to, 0);
                self.enqueue_decrease(to, decrease_skip_one(to_level, opposite(d)));
                self.spread_below_empty(to, d, to_level, false, empty_below);
            } else {
                self.enqueue_increase(to, increase_only_one(to_level, false, opposite(d)));
            }
        }
    }

    fn empty_sections_below_at_border(&self, n: Node) -> i32 {
        let (x, y, z) = n;
        if y & 15 != 0 {
            return 0;
        }
        let (lx, lz) = (x & 15, z & 15);
        if lx != 0 && lx != 15 && lz != 0 && lz != 15 {
            return 0;
        }
        let (cx, sy, cz) = (x >> 4, y >> 4, z >> 4);
        let mut count = 0;
        while !self.region.storing(Layer::Sky, cx, sy - count - 1, cz)
            && sy - count > self.region.min_light
        {
            count += 1;
        }
        count
    }

    fn spread_below_empty(&mut self, to: Node, d: usize, level: i32, increase: bool, below: i32) {
        if below == 0 {
            return;
        }
        let (x, y, z) = to;
        let crossed = match d {
            NORTH => z & 15 == 15,
            SOUTH => z & 15 == 0,
            WEST => x & 15 == 15,
            EAST => x & 15 == 0,
            _ => false,
        };
        if !crossed {
            return;
        }
        let (cx, cz) = (x >> 4, z >> 4);
        let mut sy = (y >> 4) - 1;
        let bottom = sy - below + 1;
        while sy >= bottom {
            if self.region.storing(Layer::Sky, cx, sy, cz) {
                let min_y = sy * 16;
                for ly in (0..16).rev() {
                    let n = (x, min_y + ly, z);
                    if increase {
                        self.set(n, level);
                        if level > 1 && self.reaches(n, level) {
                            self.enqueue_increase(n, increase_skip_one(level, true, opposite(d)));
                        }
                    } else {
                        self.set(n, 0);
                        self.enqueue_decrease(n, decrease_skip_one(level, opposite(d)));
                    }
                }
            }
            sy -= 1;
        }
    }

    /// Enables sky light for a chunk and fills its sources.
    pub fn sky_sources(&mut self, cx: i32, cz: i32) {
        let Some(slot) = self.region.slot_mut(cx, cz) else {
            return;
        };
        *slot.lit = true;
        let Some(top) = self.region.top_section(cx, cz) else {
            return;
        };
        let r = &*self.region;
        let (x0, z0) = (cx * 16, cz * 16);
        // Sources of this chunk and the four neighbour columns of each column.
        let mut src = [[0i32; 5]; 256];
        let mut reach = [0i32; 256];
        for z in 0..16 {
            for x in 0..16 {
                let (wx, wz) = (x0 + x, z0 + z);
                let at = |dx: i32, dz: i32| r.lowest_source(wx + dx, wz + dz, i32::MIN);
                src[(z * 16 + x) as usize] = [at(0, 0), at(0, -1), at(0, 1), at(-1, 0), at(1, 0)];
                reach[(z * 16 + x) as usize] = r.reach(wx, wz);
            }
        }
        let mut sy = top - 1;
        while sy >= self.region.min_light {
            let li = self.region.light_index(sy).expect("light section");
            let has_layer = self
                .region
                .slot(cx, cz)
                .is_some_and(|s| s.sky[li].is_some());
            if has_layer {
                let (min_y, max_y) = (sy * 16, sy * 16 + 15);
                let full = src
                    .iter()
                    .zip(&reach)
                    .all(|(s, &r)| s[0] <= min_y && r < 15);
                let mut sources_below = false;
                if full {
                    self.fill_section(cx, cz, li);
                }
                for i in 0..256 {
                    let [lowest, n, s, w, e] = src[i];
                    if lowest > max_y || reach[i] >= 15 {
                        continue;
                    }
                    let nl = n.max(s).max(w.max(e));
                    let (x, z) = (x0 + (i & 15) as i32, z0 + (i >> 4) as i32);
                    for y in (min_y.max(lowest)..=max_y).rev() {
                        if !full {
                            self.set((x, y, z), 15);
                        }
                        if y == lowest || y < nl {
                            let data = increase_sky_source(y == lowest, y < n, y < s, y < w, y < e);
                            self.enqueue_increase((x, y, z), data);
                        }
                    }
                    if lowest < min_y {
                        sources_below = true;
                    }
                }
                if !sources_below {
                    break;
                }
            }
            sy -= 1;
        }
    }

    // A section where every block is a source holds fifteen everywhere, the same bytes vanilla sends.
    fn fill_section(&mut self, cx: i32, cz: i32, li: usize) {
        let track = self.region.track;
        if let Some(s) = self.region.slot_mut(cx, cz) {
            s.sky[li] = Some(Nibbles::Uniform(15));
            if track {
                s.changed[0].set(li);
            }
        }
        if track {
            let sy = li as i32 + self.region.min_light;
            self.region.mark_section_and_neighbours(cx, sy, cz);
        }
    }
}
