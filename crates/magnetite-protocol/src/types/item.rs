use super::component::ComponentPatch;
use crate::{Decode, DecodeResult, Encode, read_varint, write_varint};

/// An item stack as sent on the wire. A count of zero is the empty stack.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ItemStack {
    /// Stack size, zero for empty.
    pub count: i32,
    /// Item registry id.
    pub item: i32,
    /// Component changes from the item defaults.
    pub components: ComponentPatch,
}

impl ItemStack {
    /// The empty stack.
    pub fn empty() -> Self {
        Self::default()
    }

    /// A stack with default components.
    pub fn new(item: i32, count: i32) -> Self {
        Self {
            count,
            item,
            components: ComponentPatch::default(),
        }
    }

    /// True for the empty stack.
    pub fn is_empty(&self) -> bool {
        self.count <= 0
    }
}

impl Encode for ItemStack {
    fn encode(&self, w: &mut Vec<u8>) {
        if self.is_empty() {
            write_varint(w, 0);
            return;
        }
        write_varint(w, self.count);
        write_varint(w, self.item);
        self.components.encode(w);
    }
}

impl Decode for ItemStack {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let count = read_varint(r)?;
        if count <= 0 {
            return Ok(Self::empty());
        }
        Ok(Self {
            count,
            item: read_varint(r)?,
            components: ComponentPatch::decode(r)?,
        })
    }
}
