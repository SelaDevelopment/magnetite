// A square of chunks the engine reads blocks from and writes light into.

use crate::props::{Info, air, bedrock, info};
use magnetite_world::{BitMask, ChunkLight, ChunkPos, Nibbles, Section};

/// Which light a call works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layer {
    Sky,
    Block,
}

/// One loaded chunk in a region, its light split into the parts the engine uses.
pub(crate) struct Slot<'a> {
    pub blocks: &'a [Section],
    /// Sky layers per light section.
    pub sky: &'a mut [Option<Nibbles>],
    /// Block layers per light section.
    pub block: &'a mut [Option<Nibbles>],
    /// Lowest sky source per column in raw form, empty until computed.
    pub sources: &'a [i32],
    /// True once light sources are on.
    pub lit: &'a mut bool,
    /// One past the highest sky layer index, zero without layers.
    pub top: usize,
    /// Changed light sections for sky and block.
    pub changed: [BitMask; 2],
}

impl<'a> Slot<'a> {
    pub fn new(blocks: &'a [Section], light: &'a mut ChunkLight) -> Self {
        let top = light
            .sky
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |i| i + 1);
        let ChunkLight {
            sky,
            block,
            sources,
            lit,
            ..
        } = light;
        Self {
            blocks,
            sky: &mut sky[..],
            block: &mut block[..],
            sources,
            lit,
            top,
            changed: [BitMask::EMPTY; 2],
        }
    }

    #[inline]
    fn layers(&self, layer: Layer) -> &[Option<Nibbles>] {
        match layer {
            Layer::Sky => self.sky,
            Layer::Block => self.block,
        }
    }

    #[inline]
    pub fn layers_mut(&mut self, layer: Layer) -> &mut [Option<Nibbles>] {
        match layer {
            Layer::Sky => self.sky,
            Layer::Block => self.block,
        }
    }
}

#[inline]
pub(crate) fn nibble_index(x: i32, y: i32, z: i32) -> usize {
    (((y & 15) << 8) | ((z & 15) << 4) | (x & 15)) as usize
}

/// A square of chunk slots.
pub(crate) struct Region<'a> {
    pub min_cx: i32,
    pub min_cz: i32,
    pub size: i32,
    /// Loaded chunks, filled only through put so every slot spans the light sections.
    pub slots: Vec<Option<Slot<'a>>>,
    /// Records changed sections for light updates.
    pub track: bool,
    /// Block bounds of the only chunk whose light matters, for pruning.
    pub target: Option<[i32; 4]>,
    /// Lowest block y of the world, every chunk of a region shares the build height.
    pub min_y: i32,
    /// Section y of the lowest light section.
    pub min_light: i32,
    /// Number of light sections.
    pub light_count: i32,
}

impl<'a> Region<'a> {
    /// A region of chunks whose blocks start at min_y and span a number of block sections.
    pub fn new(min: ChunkPos, size: i32, min_y: i32, sections: usize) -> Self {
        Self {
            min_cx: min.x,
            min_cz: min.z,
            size,
            slots: (0..size * size).map(|_| None).collect(),
            track: false,
            target: None,
            min_y,
            min_light: (min_y >> 4) - 1,
            light_count: sections as i32 + 2,
        }
    }

    /// Light section index of a section y, if inside the light range.
    #[inline]
    pub fn light_index(&self, sy: i32) -> Option<usize> {
        // One unsigned compare covers both ends.
        let i = sy.wrapping_sub(self.min_light) as u32;
        (i < self.light_count as u32).then_some(i as usize)
    }

    /// Puts a chunk into a slot. Its light must span the light sections of the region.
    pub fn put(&mut self, i: usize, slot: Slot<'a>) {
        let n = self.light_count as usize;
        assert!(
            slot.sky.len() == n && slot.block.len() == n,
            "a chunk of another build height in a light region"
        );
        self.slots[i] = Some(slot);
    }

    // The layer at a light index from light_index.
    #[inline]
    fn layer<'s>(s: &'s Slot<'_>, layer: Layer, i: usize) -> &'s Option<Nibbles> {
        // Safe because put lets in only slots with light_count layers and light_index keeps i below it.
        unsafe { s.layers(layer).get_unchecked(i) }
    }

    // The layer at a light index from light_index, for writing.
    #[inline]
    fn layer_mut<'s>(s: &'s mut Slot<'_>, layer: Layer, i: usize) -> &'s mut Option<Nibbles> {
        // Safe for the same reason as layer.
        unsafe { s.layers_mut(layer).get_unchecked_mut(i) }
    }

    #[inline]
    pub fn index(&self, cx: i32, cz: i32) -> Option<usize> {
        let (dx, dz) = (cx - self.min_cx, cz - self.min_cz);
        (dx >= 0 && dz >= 0 && dx < self.size && dz < self.size)
            .then_some((dz * self.size + dx) as usize)
    }

    #[inline]
    pub fn slot(&self, cx: i32, cz: i32) -> Option<&Slot<'a>> {
        self.index(cx, cz).and_then(|i| self.slots[i].as_ref())
    }

    #[inline]
    pub fn slot_mut(&mut self, cx: i32, cz: i32) -> Option<&mut Slot<'a>> {
        self.index(cx, cz).and_then(|i| self.slots[i].as_mut())
    }

    /// Chunk position of a slot index.
    pub fn pos_of(&self, i: usize) -> ChunkPos {
        ChunkPos::new(
            self.min_cx + i as i32 % self.size,
            self.min_cz + i as i32 / self.size,
        )
    }

    /// Light info of a block, bedrock in missing chunks like vanilla.
    #[inline]
    pub fn state(&self, x: i32, y: i32, z: i32) -> Info {
        let Some(s) = self.slot(x >> 4, z >> 4) else {
            return bedrock();
        };
        let sy = y - self.min_y;
        if sy < 0 || sy >= s.blocks.len() as i32 * 16 {
            return air();
        }
        info(s.blocks[(sy >> 4) as usize].get(
            (x & 15) as usize,
            (sy & 15) as usize,
            (z & 15) as usize,
        ))
    }

    /// True if the section holds light of this kind.
    #[inline]
    pub fn storing(&self, layer: Layer, cx: i32, sy: i32, cz: i32) -> bool {
        match (self.slot(cx, cz), self.light_index(sy)) {
            (Some(s), Some(i)) => Self::layer(s, layer, i).is_some(),
            _ => false,
        }
    }

    /// True if the block is in a stored section.
    #[inline]
    pub fn storing_block(&self, layer: Layer, x: i32, y: i32, z: i32) -> bool {
        self.storing(layer, x >> 4, y >> 4, z >> 4)
    }

    /// Stored level, zero without storage.
    #[inline]
    pub fn level(&self, layer: Layer, x: i32, y: i32, z: i32) -> i32 {
        match (self.slot(x >> 4, z >> 4), self.light_index(y >> 4)) {
            (Some(s), Some(i)) => Self::layer(s, layer, i)
                .as_ref()
                .map_or(0, |n| n.get(nibble_index(x, y, z)) as i32),
            _ => 0,
        }
    }

    /// Writes a level into stored sections.
    #[inline]
    pub fn set_level(&mut self, layer: Layer, x: i32, y: i32, z: i32, level: i32) {
        let track = self.track;
        let Some(i) = self.light_index(y >> 4) else {
            return;
        };
        if let Some(s) = self.slot_mut(x >> 4, z >> 4)
            && let Some(n) = Self::layer_mut(s, layer, i)
        {
            n.set(nibble_index(x, y, z), level as u8);
        }
        if track {
            self.mark_around(layer, x, y, z);
        }
    }

    // Marks the sections around a block whose light changed.
    fn mark_around(&mut self, layer: Layer, x: i32, y: i32, z: i32) {
        let bit = layer as usize;
        // Word and bit of the one or two light sections, set straight into the masks.
        let at = |i: Option<usize>| i.map_or((0, 0), |i| (i >> 6, 1u64 << (i & 63)));
        let (lo, hi) = ((y - 1) >> 4, (y + 1) >> 4);
        let (w0, b0) = at(self.light_index(lo));
        let (w1, b1) = if hi == lo {
            (w0, 0)
        } else {
            at(self.light_index(hi))
        };
        for cz in (z - 1) >> 4..=(z + 1) >> 4 {
            for cx in (x - 1) >> 4..=(x + 1) >> 4 {
                if let Some(s) = self.slot_mut(cx, cz) {
                    let m = &mut s.changed[bit].0;
                    m[w0 & 3] |= b0;
                    m[w1 & 3] |= b1;
                }
            }
        }
    }

    /// Marks a section and its neighbours for both layers.
    pub fn mark_section_and_neighbours(&mut self, cx: i32, sy: i32, cz: i32) {
        let ids = [sy - 1, sy, sy + 1].map(|y| self.light_index(y));
        for dz in -1..=1 {
            for dx in -1..=1 {
                if let Some(s) = self.slot_mut(cx + dx, cz + dz) {
                    for i in ids.into_iter().flatten() {
                        s.changed[0].set(i);
                        s.changed[1].set(i);
                    }
                }
            }
        }
    }

    /// True if light sources are enabled for the chunk.
    #[inline]
    pub fn light_on(&self, cx: i32, cz: i32) -> bool {
        self.slot(cx, cz).is_some_and(|s| *s.lit)
    }

    /// Lowest sky source of a column, or the default in missing chunks.
    #[inline]
    pub fn lowest_source(&self, x: i32, z: i32, default: i32) -> i32 {
        match self.slot(x >> 4, z >> 4) {
            // The raw value one below the world means open all the way down.
            Some(s) => match s.sources.get(((z & 15) * 16 + (x & 15)) as usize) {
                Some(&v) if v != self.min_y - 1 => v,
                _ => i32::MIN,
            },
            None => default,
        }
    }

    /// Section y one above the highest sky layer, none without sky layers.
    #[inline]
    pub fn top_section(&self, cx: i32, cz: i32) -> Option<i32> {
        self.slot(cx, cz)
            .filter(|s| s.top > 0)
            .map(|s| s.top as i32 + self.min_light)
    }

    /// True if the section is at or above the top sky layer of its column.
    #[inline]
    pub fn is_above_data(&self, cx: i32, sy: i32, cz: i32) -> bool {
        self.top_section(cx, cz).is_none_or(|t| sy >= t)
    }

    /// Horizontal steps from a block to the target chunk, zero inside or without a target.
    #[inline]
    pub fn reach(&self, x: i32, z: i32) -> i32 {
        match self.target {
            Some([x0, x1, z0, z1]) => (x0 - x).max(x - x1).max(0) + (z0 - z).max(z - z1).max(0),
            None => 0,
        }
    }

    /// Creates a missing layer the way vanilla does and marks it.
    pub fn create_layer(&mut self, layer: Layer, cx: i32, sy: i32, cz: i32) {
        let Some(li) = self.light_index(sy) else {
            return;
        };
        let lit = self.light_on(cx, cz);
        let Some(s) = self.slot_mut(cx, cz) else {
            return;
        };
        if s.layers(layer)[li].is_some() {
            return;
        }
        let made = match layer {
            Layer::Block => Nibbles::Uniform(0),
            Layer::Sky if li < s.top => {
                let above = s.sky[li + 1..]
                    .iter()
                    .flatten()
                    .next()
                    .expect("a layer below the top");
                repeat_bottom_row(above)
            }
            Layer::Sky if lit => Nibbles::Uniform(15),
            Layer::Sky => Nibbles::Uniform(0),
        };
        s.layers_mut(layer)[li] = Some(made);
        if layer == Layer::Sky {
            s.top = s.top.max(li + 1);
        }
        if self.track {
            self.mark_section_and_neighbours(cx, sy, cz);
        }
    }
}

impl Region<'_> {
    /// Drops both layers of a section, like vanilla when no blocks remain around it.
    pub fn remove_layers(&mut self, cx: i32, sy: i32, cz: i32) {
        let Some(li) = self.light_index(sy) else {
            return;
        };
        if let Some(s) = self.slot_mut(cx, cz)
            && s.sky[li].is_some()
        {
            s.sky[li] = None;
            s.block[li] = None;
            s.top = s.sky.iter().rposition(Option::is_some).map_or(0, |i| i + 1);
        }
    }
}

// Copies the bottom row of a layer into every row.
fn repeat_bottom_row(n: &Nibbles) -> Nibbles {
    match n {
        Nibbles::Uniform(v) => Nibbles::Uniform(*v),
        Nibbles::Data(d) => {
            let mut out = Box::new([0u8; 2048]);
            for row in out.chunks_exact_mut(128) {
                row.copy_from_slice(&d[..128]);
            }
            Nibbles::Data(out)
        }
    }
}
