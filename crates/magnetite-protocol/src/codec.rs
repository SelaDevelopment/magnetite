use magnetite_nbt::{Quota, Tag};
use magnetite_text::Component;
use std::cell::Cell;
use thiserror::Error;
use uuid::Uuid;

/// Default max string length in chars.
pub const MAX_STRING: usize = 32767;

/// Most bytes one tag of a packet may count.
const MAX_TAG_BYTES: usize = 2 << 20;

/// Most memory the lists and tags of one packet may take.
const MAX_PACKET_MEMORY: usize = 32 << 20;

/// Most entries of a list in an item from a client.
const MAX_CLIENT_LIST: usize = 4096;

/// Most levels of a tag in an item from a client. Files around it need levels too.
const MAX_CLIENT_DEPTH: usize = 256;

/// Most levels of a text in an item from a client. Saved lists of texts take twice as many.
const MAX_CLIENT_TEXT_DEPTH: usize = MAX_CLIENT_DEPTH / 2;

/// Most values of a kind that may hold each other.
const MAX_NESTED: usize = 32;

thread_local! {
    static NESTED: Cell<usize> = const { Cell::new(0) };
    // Memory the packet that is read may still take. None outside of packets.
    static MEMORY: Cell<Option<usize>> = const { Cell::new(None) };
    // Whether a client made the item that is read.
    static FROM_CLIENT: Cell<bool> = const { Cell::new(false) };
}

/// Reads a value whose lists and tags share the memory of one packet.
pub fn as_packet<T>(decode: impl FnOnce() -> T) -> T {
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            MEMORY.set(None);
        }
    }
    if MEMORY.get().is_some() {
        return decode();
    }
    MEMORY.set(Some(MAX_PACKET_MEMORY));
    let _leave = Leave;
    decode()
}

/// Reads an item that a client made. Its lists get a bound.
pub(crate) fn from_client<T>(decode: impl FnOnce() -> T) -> T {
    struct Leave(bool);
    impl Drop for Leave {
        fn drop(&mut self) {
            FROM_CLIENT.set(self.0);
        }
    }
    let _leave = Leave(FROM_CLIENT.replace(true));
    as_packet(decode)
}

/// A bound that only holds for clients.
pub(crate) fn most_from_client(bound: usize) -> usize {
    if FROM_CLIENT.get() { bound } else { usize::MAX }
}

/// Takes memory from what the packet has left.
pub(crate) fn hold(bytes: usize) -> DecodeResult<()> {
    if let Some(left) = MEMORY.get() {
        let left = left.checked_sub(bytes).ok_or(DecodeError::TooLarge)?;
        MEMORY.set(Some(left));
    }
    Ok(())
}

/// Reads so many values.
pub(crate) fn read_many<T>(
    r: &mut &[u8],
    n: usize,
    mut decode: impl FnMut(&mut &[u8]) -> DecodeResult<T>,
) -> DecodeResult<Vec<T>> {
    hold(n.saturating_mul(size_of::<T>()))?;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        out.push(decode(r)?);
    }
    Ok(out)
}

/// Reads a list of at most so many values.
pub fn read_list<T: Decode>(r: &mut &[u8], most: usize) -> DecodeResult<Vec<T>> {
    let n = read_len(r, usize::MAX)?;
    if n > most {
        return Err(DecodeError::TooMany(n, most));
    }
    // Each element takes at least one byte.
    if n > r.len() {
        return Err(DecodeError::BadLength(n as i64));
    }
    read_many(r, n, T::decode)
}

/// Reads a tag that takes its memory from the packet.
pub(crate) fn read_tag(r: &mut &[u8], size: usize, depth: usize) -> DecodeResult<Option<Tag>> {
    let left = MEMORY.get();
    let mut quota = Quota {
        size,
        memory: left.unwrap_or(usize::MAX),
        depth,
    };
    let tag = magnetite_nbt::read_limited(r, &mut quota)?;
    MEMORY.set(left.map(|_| quota.memory));
    Ok(tag)
}

/// Decodes a value that may hold others of its kind. Fails when too many hold each other.
pub(crate) fn nested<T>(decode: impl FnOnce() -> DecodeResult<T>) -> DecodeResult<T> {
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            NESTED.with(|n| n.set(n.get() - 1));
        }
    }
    let now = NESTED.with(|n| {
        n.set(n.get() + 1);
        n.get()
    });
    let _leave = Leave;
    if now > MAX_NESTED {
        return Err(DecodeError::Invalid("nested too deeply"));
    }
    decode()
}

/// Decode failure.
#[derive(Debug, Error)]
pub enum DecodeError {
    /// Packet ended early.
    #[error("unexpected end of packet")]
    Eof,
    /// VarInt longer than allowed.
    #[error("varint too long")]
    VarIntTooLong,
    /// String over its limit or invalid UTF-8.
    #[error("bad string: {0}")]
    BadString(&'static str),
    /// Collection over its limit.
    #[error("length {0} out of range")]
    BadLength(i64),
    /// More memory than one packet may take.
    #[error("packet takes too much memory")]
    TooLarge,
    /// More values than a list may hold.
    #[error("{0} elements exceeded max size of: {1}")]
    TooMany(usize, usize),
    /// Invalid enum or flag value.
    #[error("invalid value: {0}")]
    Invalid(&'static str),
    /// Invalid NBT.
    #[error("nbt: {0}")]
    Nbt(#[from] magnetite_nbt::NbtError),
    /// Bytes left over after decoding.
    #[error("{0} trailing bytes")]
    Trailing(usize),
}

/// Result alias.
pub type DecodeResult<T> = Result<T, DecodeError>;

/// Writes a value to a buffer.
pub trait Encode {
    /// Appends the encoded value.
    fn encode(&self, w: &mut Vec<u8>);
}

/// Reads a value from a byte slice.
pub trait Decode: Sized {
    /// Decodes one value.
    fn decode(r: &mut &[u8]) -> DecodeResult<Self>;
}

/// Decodes a full body and rejects trailing bytes.
pub fn decode_exact<T: Decode>(mut body: &[u8]) -> DecodeResult<T> {
    let v = as_packet(|| T::decode(&mut body))?;
    if !body.is_empty() {
        return Err(DecodeError::Trailing(body.len()));
    }
    Ok(v)
}

/// Takes n bytes.
pub fn take<'a>(r: &mut &'a [u8], n: usize) -> DecodeResult<&'a [u8]> {
    if r.len() < n {
        return Err(DecodeError::Eof);
    }
    let (a, b) = r.split_at(n);
    *r = b;
    Ok(a)
}

fn arr<const N: usize>(r: &mut &[u8]) -> DecodeResult<[u8; N]> {
    Ok(take(r, N)?.try_into().unwrap())
}

/// Writes a VarInt.
pub fn write_varint(w: &mut Vec<u8>, v: i32) {
    let mut v = v as u32;
    loop {
        if v & !0x7F == 0 {
            w.push(v as u8);
            return;
        }
        w.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
}

/// Encoded size of a VarInt.
pub fn varint_len(v: i32) -> usize {
    match v as u32 {
        0..=0x7F => 1,
        0x80..=0x3FFF => 2,
        0x4000..=0x1F_FFFF => 3,
        0x20_0000..=0xFFF_FFFF => 4,
        _ => 5,
    }
}

/// Reads a VarInt.
pub fn read_varint(r: &mut &[u8]) -> DecodeResult<i32> {
    let mut out = 0u32;
    for i in 0..5 {
        let b = arr::<1>(r)?[0];
        out |= ((b & 0x7F) as u32) << (7 * i);
        if b & 0x80 == 0 {
            return Ok(out as i32);
        }
    }
    Err(DecodeError::VarIntTooLong)
}

/// Writes a VarLong.
pub fn write_varlong(w: &mut Vec<u8>, v: i64) {
    let mut v = v as u64;
    loop {
        if v & !0x7F == 0 {
            w.push(v as u8);
            return;
        }
        w.push((v as u8 & 0x7F) | 0x80);
        v >>= 7;
    }
}

/// Reads a VarLong.
pub fn read_varlong(r: &mut &[u8]) -> DecodeResult<i64> {
    let mut out = 0u64;
    for i in 0..10 {
        let b = arr::<1>(r)?[0];
        out |= ((b & 0x7F) as u64) << (7 * i);
        if b & 0x80 == 0 {
            return Ok(out as i64);
        }
    }
    Err(DecodeError::VarIntTooLong)
}

/// Reads a length prefix bounded by max.
pub fn read_len(r: &mut &[u8], max: usize) -> DecodeResult<usize> {
    let n = read_varint(r)?;
    if n < 0 || n as usize > max {
        return Err(DecodeError::BadLength(n as i64));
    }
    Ok(n as usize)
}

/// Writes a string.
pub fn write_string(w: &mut Vec<u8>, s: &str) {
    write_varint(w, s.len() as i32);
    w.extend_from_slice(s.as_bytes());
}

/// Reads a string of at most max chars.
pub fn read_string(r: &mut &[u8], max: usize) -> DecodeResult<String> {
    let n = read_varint(r)?;
    if n < 0 || n as usize > max * 3 {
        return Err(DecodeError::BadString("too long"));
    }
    let s = std::str::from_utf8(take(r, n as usize)?)
        .map_err(|_| DecodeError::BadString("not utf-8"))?;
    if s.encode_utf16().count() > max {
        return Err(DecodeError::BadString("too many chars"));
    }
    Ok(s.to_owned())
}

/// Writes a length-prefixed byte array.
pub fn write_bytes(w: &mut Vec<u8>, b: &[u8]) {
    write_varint(w, b.len() as i32);
    w.extend_from_slice(b);
}

/// Reads a length-prefixed byte array.
pub fn read_bytes(r: &mut &[u8], max: usize) -> DecodeResult<Vec<u8>> {
    let n = read_len(r, max)?;
    Ok(take(r, n)?.to_vec())
}

macro_rules! num {
    ($($t:ty),*) => {$(
        impl Encode for $t {
            fn encode(&self, w: &mut Vec<u8>) { w.extend_from_slice(&self.to_be_bytes()); }
        }
        impl Decode for $t {
            fn decode(r: &mut &[u8]) -> DecodeResult<Self> { Ok(<$t>::from_be_bytes(arr(r)?)) }
        }
    )*};
}
num!(u8, i8, u16, i16, i32, i64, u64, f32, f64);

impl Encode for bool {
    fn encode(&self, w: &mut Vec<u8>) {
        w.push(*self as u8);
    }
}

impl Decode for bool {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        match arr::<1>(r)?[0] {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(DecodeError::Invalid("bool")),
        }
    }
}

impl Encode for String {
    fn encode(&self, w: &mut Vec<u8>) {
        write_string(w, self);
    }
}

impl Decode for String {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        read_string(r, MAX_STRING)
    }
}

impl Encode for str {
    fn encode(&self, w: &mut Vec<u8>) {
        write_string(w, self);
    }
}

impl Encode for Uuid {
    fn encode(&self, w: &mut Vec<u8>) {
        w.extend_from_slice(self.as_bytes());
    }
}

impl Decode for Uuid {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(Uuid::from_bytes(arr(r)?))
    }
}

impl<T: Encode> Encode for Option<T> {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Some(v) => {
                w.push(1);
                v.encode(w);
            }
            None => w.push(0),
        }
    }
}

impl<T: Decode> Decode for Option<T> {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok(if bool::decode(r)? {
            Some(T::decode(r)?)
        } else {
            None
        })
    }
}

impl<T: Encode> Encode for Box<T> {
    fn encode(&self, w: &mut Vec<u8>) {
        (**self).encode(w);
    }
}

impl<T: Decode> Decode for Box<T> {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        T::decode(r).map(Box::new)
    }
}

impl<T: Encode> Encode for Vec<T> {
    fn encode(&self, w: &mut Vec<u8>) {
        write_varint(w, self.len() as i32);
        self.iter().for_each(|v| v.encode(w));
    }
}

impl<T: Decode> Decode for Vec<T> {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        read_list(r, most_from_client(MAX_CLIENT_LIST))
    }
}

impl<T: Encode + ?Sized> Encode for &T {
    fn encode(&self, w: &mut Vec<u8>) {
        (**self).encode(w);
    }
}

impl<A: Encode, B: Encode> Encode for (A, B) {
    fn encode(&self, w: &mut Vec<u8>) {
        self.0.encode(w);
        self.1.encode(w);
    }
}

impl<A: Decode, B: Decode> Decode for (A, B) {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        Ok((A::decode(r)?, B::decode(r)?))
    }
}

impl Encode for Tag {
    fn encode(&self, w: &mut Vec<u8>) {
        magnetite_nbt::write_network(w, Some(self));
    }
}

// Reads a tag with at most so many levels when a client made it.
fn read_level_tag(r: &mut &[u8], levels: usize) -> DecodeResult<Tag> {
    let depth = most_from_client(levels).min(magnetite_nbt::MAX_DEPTH);
    read_tag(r, MAX_TAG_BYTES, depth)?.ok_or(DecodeError::Invalid("empty nbt"))
}

/// Reads the tag of a text.
pub(crate) fn read_text_tag(r: &mut &[u8]) -> DecodeResult<Tag> {
    read_level_tag(r, MAX_CLIENT_TEXT_DEPTH)
}

impl Decode for Tag {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        read_level_tag(r, MAX_CLIENT_DEPTH)
    }
}

/// Components travel as network NBT.
impl Encode for Component {
    fn encode(&self, w: &mut Vec<u8>) {
        self.to_nbt().encode(w);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn varints() {
        for (v, bytes) in [
            (0, vec![0x00]),
            (1, vec![0x01]),
            (127, vec![0x7f]),
            (128, vec![0x80, 0x01]),
            (255, vec![0xff, 0x01]),
            (25565, vec![0xdd, 0xc7, 0x01]),
            (2097151, vec![0xff, 0xff, 0x7f]),
            (i32::MAX, vec![0xff, 0xff, 0xff, 0xff, 0x07]),
            (-1, vec![0xff, 0xff, 0xff, 0xff, 0x0f]),
            (i32::MIN, vec![0x80, 0x80, 0x80, 0x80, 0x08]),
        ] {
            let mut w = Vec::new();
            write_varint(&mut w, v);
            assert_eq!(w, bytes);
            assert_eq!(varint_len(v), bytes.len());
            assert_eq!(read_varint(&mut bytes.as_slice()).unwrap(), v);
        }
        let mut w = Vec::new();
        write_varlong(&mut w, -1);
        assert_eq!(w.len(), 10);
        assert_eq!(read_varlong(&mut w.as_slice()).unwrap(), -1);
    }

    #[test]
    fn strings() {
        let mut w = Vec::new();
        write_string(&mut w, "héllo");
        assert_eq!(read_string(&mut w.as_slice(), 16).unwrap(), "héllo");
        assert!(read_string(&mut w.as_slice(), 2).is_err());
    }

    #[test]
    fn the_lists_and_tags_of_a_packet_share_its_memory() {
        let bytes = |v: &dyn Encode| {
            let mut w = Vec::new();
            v.encode(&mut w);
            w
        };
        // One tag may use the whole vanilla quota.
        let tag = |n: usize| Tag::List(vec![Tag::Byte(0); n]);
        let most = (MAX_TAG_BYTES - 36) / 13;
        assert!(decode_exact::<Tag>(&bytes(&tag(most))).is_ok());
        assert!(decode_exact::<Tag>(&bytes(&tag(most + 1))).is_err());
        // Tags that fit alone do not fit together.
        let many = bytes(&vec![tag(most); 4]);
        let full = decode_exact::<Vec<Tag>>(&many);
        assert!(matches!(
            full,
            Err(DecodeError::TooLarge | DecodeError::Nbt(_))
        ));
        // Trusted data has no such limit.
        assert_eq!(Vec::<Tag>::decode(&mut many.as_slice()).unwrap().len(), 4);

        let fits = MAX_PACKET_MEMORY / size_of::<String>();
        let words = |n: usize| {
            let mut w = Vec::new();
            write_varint(&mut w, n as i32);
            w.resize(w.len() + n, 0);
            decode_exact::<Vec<String>>(&w)
        };
        assert!(matches!(words(fits + 1), Err(DecodeError::TooLarge)));
        // The next packet starts with all of its memory again.
        for _ in 0..3 {
            assert_eq!(words(fits).unwrap().len(), fits);
        }
    }

    #[test]
    fn texts_pay_for_what_their_tags_turn_into() {
        let mut w = Vec::new();
        let all = Tag::List(vec![Tag::String("a".into()); 20_000]);
        vec![all; 8].encode(&mut w);
        assert!(decode_exact::<Vec<Tag>>(&w).is_ok());
        assert!(decode_exact::<Vec<Component>>(&w).is_err());
    }
}
