use crate::{HEIGHT, MIN_Y};
use magnetite_protocol::packets::play::LightData;
use magnetite_protocol::types::{BitMask, ByteArray};

/// Light values of one section, like a vanilla data layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Nibbles {
    /// One value everywhere with nothing allocated.
    Uniform(u8),
    /// Two values per byte in y, z, x order.
    Data(Box<[u8; 2048]>),
}

impl Nibbles {
    /// Index of a local position.
    #[inline]
    pub fn index(x: usize, y: usize, z: usize) -> usize {
        (y << 8) | (z << 4) | x
    }

    /// Value at an index.
    #[inline]
    pub fn get(&self, i: usize) -> u8 {
        match self {
            Nibbles::Uniform(v) => *v,
            Nibbles::Data(d) => (d[i >> 1] >> ((i & 1) << 2)) & 15,
        }
    }

    /// Sets a value, allocating storage on the first write like vanilla.
    #[inline]
    pub fn set(&mut self, i: usize, v: u8) {
        if let Nibbles::Uniform(u) = *self {
            *self = Nibbles::Data(Box::new([u * 17; 2048]));
        }
        if let Nibbles::Data(d) = self {
            let shift = (i & 1) << 2;
            let b = &mut d[i >> 1];
            *b = (*b & !(15 << shift)) | (v << shift);
        }
    }

    /// True for an unallocated zero layer, which vanilla sends as empty.
    pub fn is_empty(&self) -> bool {
        matches!(self, Nibbles::Uniform(0))
    }

    /// The packed network bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        match self {
            Nibbles::Uniform(v) => vec![v * 17; 2048],
            Nibbles::Data(d) => d.to_vec(),
        }
    }
}

// Light sections a chunk holds in place, the count of the overworld.
const INLINE: usize = 26;

/// Light layers of a chunk, one per light section, kept in place up to overworld height.
#[derive(Debug, Clone)]
pub struct Layers {
    // Number of layers held in place, zero when they are on the heap.
    len: usize,
    inline: [Option<Nibbles>; INLINE],
    heap: Vec<Option<Nibbles>>,
}

impl Layers {
    /// A count of missing layers.
    pub fn new(n: usize) -> Self {
        let inline = n <= INLINE;
        Self {
            len: if inline { n } else { 0 },
            inline: std::array::from_fn(|_| None),
            heap: if inline { Vec::new() } else { vec![None; n] },
        }
    }
}

impl PartialEq for Layers {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for Layers {}

impl std::ops::Deref for Layers {
    type Target = [Option<Nibbles>];

    #[inline]
    fn deref(&self) -> &Self::Target {
        if self.heap.is_empty() {
            &self.inline[..self.len]
        } else {
            &self.heap
        }
    }
}

impl std::ops::DerefMut for Layers {
    #[inline]
    fn deref_mut(&mut self) -> &mut Self::Target {
        if self.heap.is_empty() {
            &mut self.inline[..self.len]
        } else {
            &mut self.heap
        }
    }
}

/// Sky and block light of a chunk, reaching one section past each end of the blocks like vanilla.
#[derive(Debug, Clone)]
pub struct ChunkLight {
    /// Sky light per light section from the bottom, none where vanilla keeps no layer.
    pub sky: Layers,
    /// Block light per light section from the bottom, none where vanilla keeps no layer.
    pub block: Layers,
    /// Lowest sky source y per column in raw vanilla form, empty until computed.
    pub sources: Vec<i32>,
    /// True once light was computed for this chunk.
    pub lit: bool,
    /// True once a block changed in game after lighting.
    pub edited: bool,
    // Section y of the lowest light section.
    bottom: i32,
}

impl Default for ChunkLight {
    fn default() -> Self {
        Self::new(MIN_Y, HEIGHT)
    }
}

impl ChunkLight {
    /// Empty light for a build height, min_y and height in blocks and multiples of sixteen.
    pub fn new(min_y: i32, height: i32) -> Self {
        let n = (height >> 4) as usize + 2;
        Self {
            sky: Layers::new(n),
            block: Layers::new(n),
            sources: Vec::new(),
            lit: false,
            edited: false,
            bottom: (min_y >> 4) - 1,
        }
    }

    /// Section y of the lowest light section, one below the lowest block section.
    #[inline]
    pub fn min_section(&self) -> i32 {
        self.bottom
    }

    /// Number of light sections.
    #[inline]
    pub fn sections(&self) -> usize {
        self.sky.len()
    }

    /// Light section index of a section y, none outside the light sections.
    #[inline]
    pub fn index(&self, sy: i32) -> Option<usize> {
        // One unsigned compare covers both ends.
        let i = sy.wrapping_sub(self.bottom) as u32 as usize;
        (i < self.sky.len()).then_some(i)
    }

    /// Raw sky source value that means open down to below the world.
    #[inline]
    pub fn source_below_world(&self) -> i32 {
        (self.bottom + 1) * 16 - 1
    }

    /// Mask with every light section set.
    pub fn all_sections(&self) -> BitMask {
        BitMask::low(self.sky.len())
    }

    /// Lowest sky source y of a column, the minimum integer when open below the world.
    pub fn lowest_source(&self, x: usize, z: usize) -> i32 {
        match self.sources.get(z * 16 + x) {
            Some(&v) if v != self.source_below_world() => v,
            _ => i32::MIN,
        }
    }

    /// Sky light at a block, reading missing layers like vanilla.
    pub fn sky_at(&self, x: usize, y: i32, z: usize) -> u8 {
        let s = (y >> 4) - self.bottom;
        let top = self.sky.iter().rposition(Option::is_some);
        let Some(top) = top.filter(|&t| s >= 0 && s <= t as i32) else {
            return 15;
        };
        let i = Nibbles::index(x, (y & 15) as usize, z);
        // A missing layer below the top repeats the bottom row of the next layer above.
        let mut si = s as usize;
        loop {
            match &self.sky[si] {
                Some(n) if si == s as usize => return n.get(i),
                Some(n) => return n.get(i & 255),
                None if si < top => si += 1,
                None => return 15,
            }
        }
    }

    /// Block light at a block.
    pub fn block_at(&self, x: usize, y: i32, z: usize) -> u8 {
        let Some(s) = self.index(y >> 4) else {
            return 0;
        };
        self.block[s]
            .as_ref()
            .map_or(0, |n| n.get(Nibbles::index(x, (y & 15) as usize, z)))
    }

    /// Network light data for the sections in the two filters.
    pub fn data(&self, sky_filter: BitMask, block_filter: BitMask) -> LightData {
        let mut light = LightData::default();
        for i in 0..self.sky.len() {
            if sky_filter.get(i)
                && let Some(n) = &self.sky[i]
            {
                if n.is_empty() {
                    light.empty_sky_mask.set(i);
                } else {
                    light.sky_mask.set(i);
                    light.sky.push(ByteArray(n.to_bytes()));
                }
            }
            if block_filter.get(i)
                && let Some(n) = &self.block[i]
            {
                if n.is_empty() {
                    light.empty_block_mask.set(i);
                } else {
                    light.block_mask.set(i);
                    light.block.push(ByteArray(n.to_bytes()));
                }
            }
        }
        light
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nibbles_allocate_on_write() {
        let mut n = Nibbles::Uniform(15);
        assert_eq!(n.get(77), 15);
        n.set(3, 4);
        assert!(matches!(n, Nibbles::Data(_)));
        assert_eq!((n.get(2), n.get(3), n.get(4)), (15, 4, 15));
        let mut z = Nibbles::Uniform(0);
        assert!(z.is_empty());
        z.set(0, 0);
        assert!(!z.is_empty());
    }

    #[test]
    fn missing_sky_layers_read_like_vanilla() {
        let mut l = ChunkLight::default();
        let mut top = Nibbles::Uniform(0);
        top.set(Nibbles::index(1, 0, 2), 9);
        l.sky[10] = Some(top);
        l.sky[8] = Some(Nibbles::Uniform(3));
        let y = |s: i32, ly: i32| (s + l.min_section()) * 16 + ly;
        assert_eq!(
            l.sky_at(1, y(9, 7), 2),
            9,
            "gap repeats the bottom row above"
        );
        assert_eq!(l.sky_at(1, y(11, 0), 2), 15, "above the top");
        assert_eq!(l.sky_at(0, y(8, 5), 0), 3);
        let d = l.data(l.all_sections(), l.all_sections());
        assert_eq!(d.sky_mask, BitMask::from_u64((1 << 10) | (1 << 8)));
        assert_eq!(d.sky.len(), 2);
    }
}
