use super::Holder;
use crate::{Decode, DecodeResult, Encode};

/// A sound defined inline.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundDef {
    /// Sound id.
    pub id: String,
    /// Fixed hearing range.
    pub fixed_range: Option<f32>,
}

impl Encode for SoundDef {
    fn encode(&self, w: &mut Vec<u8>) {
        self.id.encode(w);
        self.fixed_range.encode(w);
    }
}

impl Decode for SoundDef {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            id: String::decode(r)?,
            fixed_range: Option::decode(r)?,
        })
    }
}

/// A sound event by registry id or inline.
pub type SoundEvent = Holder<SoundDef>;
