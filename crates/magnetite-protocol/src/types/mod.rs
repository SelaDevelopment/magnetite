mod component;
mod item;
mod particle;
mod sound;

pub use component::*;
pub use item::*;
pub use particle::*;
pub use sound::*;

mod hashed_stack;
mod merchant;
pub use hashed_stack::*;
pub use merchant::*;
mod metadata;
pub use metadata::*;
pub mod advancement;
pub mod command;
pub mod recipe;

use crate::{
    Decode, DecodeError, DecodeResult, Encode, read_bytes, read_string, read_varint, take,
    write_bytes, write_varint,
};
use magnetite_nbt::Tag;
use magnetite_text::{Component, Content};
use uuid::Uuid;

/// A VarInt value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VarInt(pub i32);

impl Encode for VarInt {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.0);
    }
}

impl Decode for VarInt {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        read_varint(r).map(VarInt)
    }
}

/// Length-prefixed bytes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ByteArray(pub Vec<u8>);

impl Encode for ByteArray {
    fn encode(&self, w: &mut Vec<u8>) {
        write_bytes(w, &self.0);
    }
}

impl Decode for ByteArray {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        read_bytes(r, r.len()).map(ByteArray)
    }
}

/// Pre-encoded bytes written as is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Raw(pub Vec<u8>);

impl Encode for Raw {
    fn encode(&self, w: &mut Vec<u8>) {
        w.extend_from_slice(&self.0);
    }
}

/// Block position packed into one long.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Encode for BlockPos {
    fn encode(&self, w: &mut Vec<u8>) {
        let v = ((self.x as i64 & 0x3FF_FFFF) << 38)
            | ((self.z as i64 & 0x3FF_FFFF) << 12)
            | (self.y as i64 & 0xFFF);
        v.encode(w);
    }
}

impl Decode for BlockPos {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let v = i64::decode(r)?;
        Ok(Self {
            x: (v >> 38) as i32,
            y: ((v << 52) >> 52) as i32,
            z: ((v << 26) >> 38) as i32,
        })
    }
}

/// Dimension plus block position.
#[derive(Debug, Clone, PartialEq, Eq, crate::Encode, crate::Decode)]
pub struct GlobalPos {
    /// Dimension id.
    pub dimension: String,
    /// Position.
    pub pos: BlockPos,
}

/// Rotation stored in one byte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Angle(pub u8);

impl Angle {
    pub fn from_degrees(deg: f32) -> Self {
        Angle((deg * 256.0 / 360.0).floor() as i32 as u8)
    }

    /// To degrees.
    pub fn degrees(self) -> f32 {
        self.0 as i8 as f32 * 360.0 / 256.0
    }
}

impl Encode for Angle {
    fn encode(&self, w: &mut Vec<u8>) {
        w.push(self.0);
    }
}

impl Decode for Angle {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        u8::decode(r).map(Angle)
    }
}

/// Low precision velocity vector.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LpVec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

const LP_MAX: f64 = 1.7179869183e10;
const LP_MIN: f64 = 3.051944088384301e-5;

fn lp_pack(v: f64, scale: f64) -> i64 {
    ((v / scale * 0.5 + 0.5) * 32766.0 + 0.5).floor() as i64
}

fn lp_unpack(v: i64) -> f64 {
    ((v & 0x7FFF).min(32766) as f64) * 2.0 / 32766.0 - 1.0
}

impl Encode for LpVec3 {
    fn encode(&self, w: &mut Vec<u8>) {
        let s = |v: f64| {
            if v.is_nan() {
                0.0
            } else {
                v.clamp(-LP_MAX, LP_MAX)
            }
        };
        let (x, y, z) = (s(self.x), s(self.y), s(self.z));
        let m = x.abs().max(y.abs()).max(z.abs());
        if m < LP_MIN {
            w.push(0);
            return;
        }
        let scale = m.ceil() as i64;
        let partial = (scale & 3) != scale;
        let markers = if partial { (scale & 3) | 4 } else { scale };
        let sf = scale as f64;
        let buf = markers | lp_pack(x, sf) << 3 | lp_pack(y, sf) << 18 | lp_pack(z, sf) << 33;
        w.push(buf as u8);
        w.push((buf >> 8) as u8);
        ((buf >> 16) as i32).encode(w);
        if partial {
            write_varint(w, (scale >> 2) as i32);
        }
    }
}

impl Decode for LpVec3 {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let b0 = u8::decode(r)? as i64;
        if b0 == 0 {
            return Ok(Self::default());
        }
        let b1 = u8::decode(r)? as i64;
        let hi = i32::decode(r)? as u32 as i64;
        let buf = hi << 16 | b1 << 8 | b0;
        let mut scale = b0 & 3;
        if b0 & 4 != 0 {
            scale |= (read_varint(r)? as u32 as i64) << 2;
        }
        let sf = scale as f64;
        Ok(Self {
            x: lp_unpack(buf >> 3) * sf,
            y: lp_unpack(buf >> 18) * sf,
            z: lp_unpack(buf >> 33) * sf,
        })
    }
}

/// Section bit mask as little endian bytes with trailing zeros dropped, up to 256 bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct BitMask(pub [u64; 4]);

impl BitMask {
    /// Number of bits a mask holds.
    pub const BITS: usize = 256;
    /// Mask with no bit set.
    pub const EMPTY: BitMask = BitMask([0; 4]);

    /// Mask of the low 64 bits.
    pub const fn from_u64(v: u64) -> Self {
        Self([v, 0, 0, 0])
    }

    /// Mask with the lowest n bits set.
    pub fn low(n: usize) -> Self {
        let mut m = Self::EMPTY;
        for (i, w) in m.0.iter_mut().enumerate() {
            let left = n.saturating_sub(i * 64);
            *w = if left >= 64 {
                u64::MAX
            } else {
                (1u64 << left) - 1
            };
        }
        m
    }

    /// True when bit i is set.
    #[inline]
    pub fn get(&self, i: usize) -> bool {
        i < Self::BITS && self.0[i >> 6] >> (i & 63) & 1 != 0
    }

    /// Sets bit i, ignoring bits past the end.
    #[inline]
    pub fn set(&mut self, i: usize) {
        if i < Self::BITS {
            self.0[i >> 6] |= 1 << (i & 63);
        }
    }

    /// True when no bit is set.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.0 == [0; 4]
    }

    /// Number of set bits.
    pub fn count_ones(&self) -> u32 {
        self.0.iter().map(|w| w.count_ones()).sum()
    }

    /// Indices of the set bits from the lowest.
    pub fn ones(self) -> impl Iterator<Item = usize> {
        (0..4).flat_map(move |w| {
            let mut v = self.0[w];
            std::iter::from_fn(move || {
                (v != 0).then(|| {
                    let b = v.trailing_zeros() as usize;
                    v &= v - 1;
                    w * 64 + b
                })
            })
        })
    }
}

impl std::ops::Shr<usize> for BitMask {
    type Output = Self;

    /// The bits moved n places towards bit zero.
    fn shr(self, n: usize) -> Self {
        let (words, bits) = (n / 64, n % 64);
        let mut out = Self::EMPTY;
        for i in 0..4 {
            let src = i + words;
            if src >= 4 {
                break;
            }
            let mut v = self.0[src] >> bits;
            if bits > 0 && src + 1 < 4 {
                v |= self.0[src + 1] << (64 - bits);
            }
            out.0[i] = v;
        }
        out
    }
}

impl std::ops::Shl<usize> for BitMask {
    type Output = Self;

    /// The bits moved n places away from bit zero, dropping those past the end.
    fn shl(self, n: usize) -> Self {
        let (words, bits) = (n / 64, n % 64);
        let mut out = Self::EMPTY;
        for i in words.min(4)..4 {
            let src = i - words;
            let mut v = self.0[src] << bits;
            if bits > 0 && src > 0 {
                v |= self.0[src - 1] >> (64 - bits);
            }
            out.0[i] = v;
        }
        out
    }
}

impl std::ops::BitOr for BitMask {
    type Output = Self;
    fn bitor(self, o: Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] | o.0[i]))
    }
}

impl std::ops::BitOrAssign for BitMask {
    fn bitor_assign(&mut self, o: Self) {
        for (a, b) in self.0.iter_mut().zip(o.0) {
            *a |= b;
        }
    }
}

impl std::ops::BitAnd for BitMask {
    type Output = Self;
    fn bitand(self, o: Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] & o.0[i]))
    }
}

impl Encode for BitMask {
    fn encode(&self, w: &mut Vec<u8>) {
        let mut bytes = [0u8; 32];
        for (i, v) in self.0.iter().enumerate() {
            bytes[i * 8..i * 8 + 8].copy_from_slice(&v.to_le_bytes());
        }
        let n = bytes.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
        write_bytes(w, &bytes[..n]);
    }
}

impl Decode for BitMask {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let b = read_bytes(r, 32)?;
        let mut m = Self::EMPTY;
        for (i, &v) in b.iter().enumerate() {
            m.0[i >> 3] |= (v as u64) << ((i & 7) * 8);
        }
        Ok(m)
    }
}

/// Profile property such as a skin texture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Property {
    pub name: String,
    pub value: String,
    pub signature: Option<String>,
}

impl Encode for Property {
    fn encode(&self, w: &mut Vec<u8>) {
        self.name.encode(w);
        self.value.encode(w);
        self.signature.encode(w);
    }
}

impl Decode for Property {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Self {
            name: read_string(r, 64)?,
            value: read_string(r, 32767)?,
            signature: if bool::decode(r)? {
                Some(read_string(r, 1024)?)
            } else {
                None
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameProfile {
    /// Player UUID.
    pub id: Uuid,
    /// Player name.
    pub name: String,
    pub properties: Vec<Property>,
}

impl Encode for GameProfile {
    fn encode(&self, w: &mut Vec<u8>) {
        self.id.encode(w);
        self.name.encode(w);
        self.properties.encode(w);
    }
}

impl Decode for GameProfile {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let id = Uuid::decode(r)?;
        let name = read_string(r, 16)?;
        let n = crate::read_len(r, 16)?;
        let properties = (0..n)
            .map(|_| Property::decode(r))
            .collect::<DecodeResult<_>>()?;
        Ok(Self {
            id,
            name,
            properties,
        })
    }
}

/// Data pack the client may already have.
#[derive(Debug, Clone, PartialEq, Eq, crate::Encode, crate::Decode)]
pub struct KnownPack {
    pub namespace: String,
    /// Pack id.
    pub id: String,
    pub version: String,
}

/// Position, velocity and rotation.
#[derive(Debug, Clone, Copy, PartialEq, Default, crate::Encode, crate::Decode)]
pub struct PosMoveRot {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Velocity X.
    pub dx: f64,
    /// Velocity Y.
    pub dy: f64,
    /// Velocity Z.
    pub dz: f64,
    pub yaw: f32,
    pub pitch: f32,
}

/// Lossy component decode used by the test client.
impl Decode for Component {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        fn conv(t: &Tag) -> Component {
            match t {
                Tag::String(s) => Component::text(s.clone()),
                Tag::Int(v) => Component::text(v.to_string()),
                Tag::Long(v) => Component::text(v.to_string()),
                Tag::Double(v) => Component::text(v.to_string()),
                Tag::Compound(c) => {
                    let mut out = Component::default();
                    if let Some(Tag::String(s)) = c.get("text") {
                        out.content = Content::Text(s.clone());
                    } else if let Some(Tag::String(k)) = c.get("translate") {
                        let args = match c.get("with") {
                            Some(Tag::List(l)) => l.iter().map(conv).collect(),
                            _ => vec![],
                        };
                        let fallback = match c.get("fallback") {
                            Some(Tag::String(f)) => Some(f.clone()),
                            _ => None,
                        };
                        out.content = Content::Translate {
                            key: k.clone(),
                            args,
                            fallback,
                        };
                    } else if let Some(inner) = c.get("") {
                        return conv(inner);
                    }
                    if let Some(Tag::List(l)) = c.get("extra") {
                        out.extra = l.iter().map(conv).collect();
                    }
                    out
                }
                _ => Component::default(),
            }
        }
        Ok(conv(&Tag::decode(r)?))
    }
}

/// A registry reference or an inline value. References are sent as id plus one.
#[derive(Debug, Clone, PartialEq)]
pub enum Holder<T> {
    /// Registry id.
    Reference(i32),
    /// Inline value.
    Direct(T),
}

impl<T: Encode> Encode for Holder<T> {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Holder::Reference(id) => write_varint(w, id + 1),
            Holder::Direct(v) => {
                write_varint(w, 0);
                v.encode(w);
            }
        }
    }
}

impl<T: Decode> Decode for Holder<T> {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        match read_varint(r)? {
            0 => Ok(Holder::Direct(T::decode(r)?)),
            n => Ok(Holder::Reference(n - 1)),
        }
    }
}

/// Skips n bytes.
pub fn skip(r: &mut &[u8], n: usize) -> DecodeResult<()> {
    take(r, n).map(|_| ())
}

impl From<DecodeError> for std::io::Error {
    fn from(e: DecodeError) -> Self {
        std::io::Error::new(std::io::ErrorKind::InvalidData, e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_masks_encode_like_java_bit_sets() {
        let enc = |m: BitMask| {
            let mut w = Vec::new();
            m.encode(&mut w);
            assert_eq!(BitMask::decode(&mut w.as_slice()).unwrap(), m);
            w
        };
        assert_eq!(enc(BitMask::EMPTY), vec![0]);
        assert_eq!(enc(BitMask::from_u64(0b110)), vec![1, 6]);
        assert_eq!(enc(BitMask::low(26)), vec![4, 255, 255, 255, 3]);
        let mut tall = BitMask::EMPTY;
        tall.set(255);
        tall.set(70);
        let w = enc(tall);
        assert_eq!((w[0], w.len(), w[32]), (32, 33, 0x80));
        assert_eq!(tall.ones().collect::<Vec<_>>(), vec![70, 255]);
        assert_eq!((tall >> 70).ones().collect::<Vec<_>>(), vec![0, 185]);
        assert_eq!((tall << 1).ones().collect::<Vec<_>>(), vec![71]);
        assert_eq!(BitMask::low(256).count_ones(), 256);
        assert_eq!(
            BitMask::low(130) & tall,
            ((BitMask::low(130) >> 70) << 70) & tall
        );
    }

    #[test]
    fn block_pos() {
        for p in [
            BlockPos {
                x: 1,
                y: -64,
                z: -1,
            },
            BlockPos {
                x: -30_000_000,
                y: 319,
                z: 29_999_999,
            },
        ] {
            let mut w = Vec::new();
            p.encode(&mut w);
            assert_eq!(BlockPos::decode(&mut w.as_slice()).unwrap(), p);
        }
    }

    #[test]
    fn lp_vec3() {
        let mut w = Vec::new();
        LpVec3::default().encode(&mut w);
        assert_eq!(w, [0]);
        for v in [
            LpVec3 {
                x: 0.5,
                y: -0.25,
                z: 0.1,
            },
            LpVec3 {
                x: 12.0,
                y: -3.0,
                z: 7.5,
            },
        ] {
            let mut w = Vec::new();
            v.encode(&mut w);
            let d = LpVec3::decode(&mut w.as_slice()).unwrap();
            assert!(
                (d.x - v.x).abs() < 0.01 && (d.y - v.y).abs() < 0.01 && (d.z - v.z).abs() < 0.01,
                "{d:?}"
            );
        }
    }

    #[test]
    fn bitmask() {
        let mut w = Vec::new();
        BitMask::EMPTY.encode(&mut w);
        assert_eq!(w, [0]);
        let mut w = Vec::new();
        BitMask::from_u64(0x1_0001).encode(&mut w);
        assert_eq!(w, [3, 1, 0, 1]);
    }
}
