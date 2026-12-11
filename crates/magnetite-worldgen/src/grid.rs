// Block grid of one chunk column used by the terrain stages.

use magnetite_world::{has_fluid, is_air};
use serde_json::Value;
use std::sync::OnceLock;

fn collect_tag(name: &str, out: &mut Vec<bool>, depth: u32) {
    if depth > 16 {
        return;
    }
    let short = name.strip_prefix("minecraft:").unwrap_or(name);
    let Some(v) = magnetite_data::files::data_json(&format!("tags/block/{short}.json")) else {
        return;
    };
    let Some(values) = v.get("values").and_then(Value::as_array) else {
        return;
    };
    for e in values {
        let id = match e {
            Value::String(s) => s.as_str(),
            Value::Object(o) => o.get("id").and_then(Value::as_str).unwrap_or(""),
            _ => "",
        };
        if let Some(tag) = id.strip_prefix('#') {
            collect_tag(tag, out, depth + 1);
        } else if let Some(b) = magnetite_data::blocks::by_name(id) {
            for s in 0..b.state_count {
                out[(b.first_state + s) as usize] = true;
            }
        }
    }
}

/// Block state set of a block tag.
pub(crate) fn tag_states(name: &str) -> Vec<bool> {
    let mut out = vec![false; magnetite_data::blocks::STATE_COUNT as usize];
    collect_tag(name, &mut out, 0);
    out
}

/// Shared block state sets.
pub(crate) struct BlockSets {
    pub motion_in_heightmap: Vec<bool>,
    pub uncarvable: Vec<bool>,
}

impl BlockSets {
    pub fn get() -> &'static BlockSets {
        static S: OnceLock<BlockSets> = OnceLock::new();
        S.get_or_init(|| BlockSets {
            motion_in_heightmap: tag_states("blocks_motion_in_heightmap"),
            uncarvable: tag_states("uncarvable"),
        })
    }
}

/// Block states of a chunk column with the two world generation heightmaps.
pub(crate) struct BlockGrid {
    pub min_y: i32,
    pub height: i32,
    pub states: Vec<u32>,
    // First free y above the highest matching block per column.
    ws: [i32; 256],
    of: [i32; 256],
    motion: &'static [bool],
}

impl BlockGrid {
    pub fn new(min_y: i32, height: i32) -> Self {
        Self {
            min_y,
            height,
            states: crate::pool::take_zeroed((height * 256) as usize),
            ws: [min_y; 256],
            of: [min_y; 256],
            motion: &BlockSets::get().motion_in_heightmap,
        }
    }

    fn index(&self, x: i32, y: i32, z: i32) -> usize {
        (((y - self.min_y) * 16 + z) * 16 + x) as usize
    }

    /// True when y is inside the grid.
    pub fn contains_y(&self, y: i32) -> bool {
        y >= self.min_y && y < self.min_y + self.height
    }

    /// State at a position, air outside the grid.
    pub fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        if self.contains_y(y) {
            self.states[self.index(x, y, z)]
        } else {
            0
        }
    }

    /// First free y of the world surface heightmap.
    pub fn surface_first_free(&self, x: i32, z: i32) -> i32 {
        self.ws[(z * 16 + x) as usize]
    }

    /// First free y of the ocean floor heightmap.
    pub fn floor_first_free(&self, x: i32, z: i32) -> i32 {
        self.of[(z * 16 + x) as usize]
    }

    /// Writes a state during the fill without heightmap upkeep.
    pub fn fill(&mut self, x: i32, y: i32, z: i32, state: u32) {
        let i = self.index(x, y, z);
        self.states[i] = state;
        if state != 0 {
            let c = (z * 16 + x) as usize;
            if self.ws[c] < y + 1 {
                self.ws[c] = y + 1;
            }
            if self.motion[state as usize] && self.of[c] < y + 1 {
                self.of[c] = y + 1;
            }
        }
    }

    // Heightmap update with the vanilla rules.
    fn update(
        &self,
        first: i32,
        y: i32,
        x: i32,
        z: i32,
        opaque: bool,
        test: impl Fn(u32) -> bool,
    ) -> i32 {
        if y <= first - 2 {
            return first;
        }
        if opaque {
            if y >= first {
                return y + 1;
            }
        } else if first - 1 == y {
            for yy in (self.min_y..y).rev() {
                if test(self.states[self.index(x, yy, z)]) {
                    return yy + 1;
                }
            }
            return self.min_y;
        }
        first
    }

    /// Sets a state like a proto chunk does, keeping both heightmaps.
    pub fn set(&mut self, x: i32, y: i32, z: i32, state: u32) {
        if !self.contains_y(y) {
            return;
        }
        let i = self.index(x, y, z);
        self.states[i] = state;
        let c = (z * 16 + x) as usize;
        let motion = self.motion;
        let ws = self.update(self.ws[c], y, x, z, !is_air(state), |s| !is_air(s));
        let of = self.update(self.of[c], y, x, z, motion[state as usize], |s| {
            motion[s as usize]
        });
        self.ws[c] = ws;
        self.of[c] = of;
    }

    /// Builds both heightmaps again from the states, after a plugin wrote them directly.
    pub fn rescan(&mut self) {
        for c in 0..256usize {
            let (x, z) = ((c & 15) as i32, (c >> 4) as i32);
            let column = |test: &dyn Fn(u32) -> bool| {
                (self.min_y..self.min_y + self.height)
                    .rev()
                    .find(|&y| test(self.states[self.index(x, y, z)]))
                    .map_or(self.min_y, |y| y + 1)
            };
            let motion = self.motion;
            let ws = column(&|s| !is_air(s));
            let of = column(&|s| motion.get(s as usize).copied().unwrap_or(false));
            self.ws[c] = ws;
            self.of[c] = of;
        }
    }

    /// Highest y holding a non air block or none when empty.
    pub fn highest_non_air(&self) -> Option<i32> {
        let last = self.states.iter().rposition(|&s| !is_air(s))?;
        Some(last as i32 / 256 + self.min_y)
    }
}

/// True for blocks that are neither air nor fluid.
pub(crate) fn is_stone_like(state: u32) -> bool {
    !is_air(state) && !has_fluid(state)
}
