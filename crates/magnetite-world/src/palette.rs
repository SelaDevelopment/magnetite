use magnetite_protocol::write_varint;

/// Which values a container holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// 4096 block states.
    Blocks,
    /// 4096 biomes, one per block.
    Biomes,
    /// 64 noise biomes, one per four blocks along each axis.
    NoiseBiomes,
}

impl Kind {
    fn entries(self) -> usize {
        match self {
            Kind::Blocks | Kind::Biomes => 4096,
            Kind::NoiseBiomes => 64,
        }
    }

    fn global_bits(self) -> u8 {
        let n = match self {
            Kind::Blocks => magnetite_data::blocks::STATE_COUNT as usize,
            Kind::Biomes | Kind::NoiseBiomes => crate::biome_count(),
        };
        (usize::BITS - (n - 1).leading_zeros()) as u8
    }

    /// Storage bits for a requested bit count, matching vanilla strategies.
    fn storage_bits(self, requested: u8) -> u8 {
        match (self, requested) {
            (_, 0) => 0,
            (Kind::Blocks, 1..=4) => 4,
            (Kind::Blocks, 5..=8) => requested,
            (Kind::Biomes, 1..=8) | (Kind::NoiseBiomes, 1..=3) => requested,
            _ => self.global_bits(),
        }
    }

    fn is_global(self, bits: u8) -> bool {
        match self {
            Kind::Blocks | Kind::Biomes => bits > 8,
            Kind::NoiseBiomes => bits > 3,
        }
    }
}

/// Palette plus packed indices, encoded like vanilla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PalettedContainer {
    kind: Kind,
    bits: u8,
    palette: Vec<u32>,
    data: Vec<u64>,
}

impl PalettedContainer {
    /// Container filled with one value.
    pub fn single(kind: Kind, value: u32) -> Self {
        Self {
            kind,
            bits: 0,
            palette: vec![value],
            data: Vec::new(),
        }
    }

    /// Container holding one value with room for a requested bit count, like a vanilla recreate.
    pub fn with_bits(kind: Kind, value: u32, requested: u8) -> Self {
        let bits = kind.storage_bits(requested);
        if bits == 0 {
            return Self::single(kind, value);
        }
        let global = kind.is_global(bits);
        let mut out = Self {
            kind,
            bits,
            palette: if global { Vec::new() } else { vec![value] },
            data: vec![0; Self::longs(kind, bits)],
        };
        if global {
            (0..kind.entries()).for_each(|i| out.set_raw(i, value));
        }
        out
    }

    /// Which values the container holds.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Distinct values the palette lists, or none for a global container.
    pub fn palette(&self) -> Option<&[u32]> {
        (!self.kind.is_global(self.bits)).then_some(&self.palette[..])
    }

    /// Sets every entry in a box of x, y and z ranges, indexed by y, then z, then x on the given axis size.
    pub fn fill_box(&mut self, axis: usize, from: [usize; 3], to: [usize; 3], value: u32) {
        let idx = self.index_for(value);
        let shift = axis.trailing_zeros() as usize;
        for y in from[1]..=to[1] {
            for z in from[2]..=to[2] {
                for x in from[0]..=to[0] {
                    let i = (((y << shift) | z) << shift) | x;
                    if self.bits != 0 {
                        self.set_raw(i, idx);
                    }
                }
            }
        }
    }

    /// Container from every entry in index order, used when loading saved data.
    pub fn from_values(kind: Kind, values: &[u32]) -> Self {
        let mut palette: Vec<u32> = Vec::new();
        let mut at: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
        let idx: Vec<u32> = values
            .iter()
            .map(|&v| {
                *at.entry(v).or_insert_with(|| {
                    palette.push(v);
                    (palette.len() - 1) as u32
                })
            })
            .collect();
        if palette.len() <= 1 {
            return Self::single(kind, palette.first().copied().unwrap_or(0));
        }
        let requested = (usize::BITS - (palette.len() - 1).leading_zeros()) as u8;
        let bits = kind.storage_bits(requested);
        let global = kind.is_global(bits);
        let mut out = Self {
            kind,
            bits,
            palette: if global { Vec::new() } else { palette },
            data: vec![0; Self::longs(kind, bits)],
        };
        for (i, (&v, &p)) in values.iter().zip(&idx).enumerate() {
            out.set_raw(i, if global { v } else { p });
        }
        out
    }

    fn per_long(bits: u8) -> usize {
        64 / bits as usize
    }

    fn longs(kind: Kind, bits: u8) -> usize {
        if bits == 0 {
            0
        } else {
            kind.entries().div_ceil(Self::per_long(bits))
        }
    }

    fn raw(&self, i: usize) -> u32 {
        if self.bits == 0 {
            return 0;
        }
        let per = Self::per_long(self.bits);
        let shift = (i % per) * self.bits as usize;
        ((self.data[i / per] >> shift) & ((1u64 << self.bits) - 1)) as u32
    }

    fn set_raw(&mut self, i: usize, v: u32) {
        let per = Self::per_long(self.bits);
        let shift = (i % per) * self.bits as usize;
        let mask = ((1u64 << self.bits) - 1) << shift;
        let word = &mut self.data[i / per];
        *word = (*word & !mask) | ((v as u64) << shift);
    }

    /// Value at an index.
    pub fn get(&self, i: usize) -> u32 {
        let r = self.raw(i);
        if self.kind.is_global(self.bits) {
            r
        } else {
            self.palette[r as usize]
        }
    }

    /// False when no stored value can match, true when one might.
    pub fn maybe_has(&self, f: impl Fn(u32) -> bool) -> bool {
        self.kind.is_global(self.bits) || self.palette.iter().any(|&v| f(v))
    }

    /// Calls the visitor with the index and value of every entry the filter keeps.
    pub fn for_each_where(&self, keep: impl Fn(u32) -> bool, mut visit: impl FnMut(usize, u32)) {
        let n = self.kind.entries();
        if self.bits == 0 {
            let v = self.palette[0];
            if keep(v) {
                (0..n).for_each(|i| visit(i, v));
            }
            return;
        }
        let global = self.kind.is_global(self.bits);
        let kept: Vec<bool> = self.palette.iter().map(|&v| keep(v)).collect();
        if !global && !kept.contains(&true) {
            return;
        }
        let bits = self.bits as usize;
        let per = Self::per_long(self.bits);
        let mask = (1u64 << bits) - 1;
        for (w, &word) in self.data.iter().enumerate() {
            for j in 0..per {
                let i = w * per + j;
                if i >= n {
                    break;
                }
                let raw = ((word >> (j * bits)) & mask) as u32;
                if global {
                    if keep(raw) {
                        visit(i, raw);
                    }
                } else if kept[raw as usize] {
                    visit(i, self.palette[raw as usize]);
                }
            }
        }
    }

    /// Sets a value and returns the previous one.
    pub fn set(&mut self, i: usize, value: u32) -> u32 {
        let old = self.get(i);
        if old == value {
            return old;
        }
        let idx = self.index_for(value);
        self.set_raw(i, idx);
        old
    }

    fn capacity(&self) -> usize {
        if self.bits == 0 { 1 } else { 1 << self.bits }
    }

    fn index_for(&mut self, value: u32) -> u32 {
        if self.kind.is_global(self.bits) {
            return value;
        }
        if let Some(p) = self.palette.iter().position(|&v| v == value) {
            return p as u32;
        }
        if self.palette.len() < self.capacity() {
            self.palette.push(value);
            return (self.palette.len() - 1) as u32;
        }
        let requested = if self.bits == 0 { 1 } else { self.bits + 1 };
        self.resize(requested);
        self.index_for(value)
    }

    // Rebuilds storage, adding palette entries in storage order like vanilla.
    fn resize(&mut self, requested: u8) {
        let bits = self.kind.storage_bits(requested);
        let values: Vec<u32> = (0..self.kind.entries()).map(|i| self.get(i)).collect();
        let mut next = Self {
            kind: self.kind,
            bits,
            palette: Vec::new(),
            data: vec![0; Self::longs(self.kind, bits)],
        };
        for (i, v) in values.into_iter().enumerate() {
            let idx = next.index_for(v);
            next.set_raw(i, idx);
        }
        *self = next;
    }

    /// Writes the network form.
    pub fn write(&self, w: &mut Vec<u8>) {
        w.push(self.bits);
        if self.bits == 0 {
            write_varint(w, self.palette[0] as i32);
        } else if !self.kind.is_global(self.bits) {
            write_varint(w, self.palette.len() as i32);
            self.palette.iter().for_each(|&v| write_varint(w, v as i32));
        }
        self.data
            .iter()
            .for_each(|l| w.extend_from_slice(&l.to_be_bytes()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_through_strategies() {
        let mut c = PalettedContainer::single(Kind::Blocks, 0);
        for i in 0..4096 {
            c.set(i, (i % 300) as u32);
        }
        assert!(c.bits > 8, "went global");
        for i in 0..4096 {
            assert_eq!(c.get(i), (i % 300) as u32);
        }
        let mut b = PalettedContainer::single(Kind::NoiseBiomes, 5);
        b.set(3, 9);
        assert_eq!(b.bits, 1);
        assert_eq!((b.get(3), b.get(4)), (9, 5));
        let mut b = PalettedContainer::single(Kind::Biomes, 5);
        for v in 0..20 {
            b.set(v as usize * 7, v);
        }
        assert_eq!(
            b.bits, 5,
            "block biomes keep a hashmap palette up to eight bits"
        );
        assert_eq!((b.get(7), b.get(8)), (1, 5));
    }
}
