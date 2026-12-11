use super::{ComponentPatch, ItemStack};
use crate::{Decode, DecodeResult, Encode, read_len, read_varint, write_varint};

/// An item stack from an untrusted client, with every component value length prefixed.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UntrustedItemStack(pub ItemStack);

impl Encode for UntrustedItemStack {
    fn encode(&self, w: &mut Vec<u8>) {
        let s = &self.0;
        if s.is_empty() {
            write_varint(w, 0);
            return;
        }
        write_varint(w, s.count);
        write_varint(w, s.item);
        s.components.encode_delimited(w);
    }
}

impl Decode for UntrustedItemStack {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let count = read_varint(r)?;
        if count <= 0 {
            return Ok(Self(ItemStack::empty()));
        }
        Ok(Self(ItemStack {
            count,
            item: read_varint(r)?,
            components: ComponentPatch::decode_delimited(r)?,
        }))
    }
}

/// Component hashes of a hashed stack.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HashedPatchMap {
    /// Added component type ids with their hashes.
    pub added: Vec<(i32, i32)>,
    /// Removed component type ids.
    pub removed: Vec<i32>,
}

impl Encode for HashedPatchMap {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.added.len() as i32);
        for (kind, hash) in &self.added {
            write_varint(w, *kind);
            hash.encode(w);
        }
        write_varint(w, self.removed.len() as i32);
        self.removed.iter().for_each(|&k| write_varint(w, k));
    }
}

impl Decode for HashedPatchMap {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let n = read_len(r, 256)?;
        let added = (0..n)
            .map(|_| Ok((read_varint(r)?, i32::decode(r)?)))
            .collect::<DecodeResult<_>>()?;
        let n = read_len(r, 256)?;
        let removed = (0..n)
            .map(|_| read_varint(r))
            .collect::<DecodeResult<_>>()?;
        Ok(Self { added, removed })
    }
}

/// An item stack as the client hashes it for container clicks.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum HashedStack {
    /// No item.
    #[default]
    Empty,
    /// An item with hashed components.
    Item {
        /// Item registry id.
        item: i32,
        count: i32,
        /// Component hashes.
        components: HashedPatchMap,
    },
}

impl Encode for HashedStack {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::Empty => w.push(0),
            Self::Item {
                item,
                count,
                components,
            } => {
                w.push(1);
                write_varint(w, *item);
                write_varint(w, *count);
                components.encode(w);
            }
        }
    }
}

impl Decode for HashedStack {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        if !bool::decode(r)? {
            return Ok(Self::Empty);
        }
        Ok(Self::Item {
            item: read_varint(r)?,
            count: read_varint(r)?,
            components: HashedPatchMap::decode(r)?,
        })
    }
}
