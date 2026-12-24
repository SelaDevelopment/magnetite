use crate::{Compound, Tag, decode_mutf8, encode_mutf8, id};
use thiserror::Error;

/// Max nesting depth.
pub const MAX_DEPTH: usize = 512;

/// NBT decode error.
#[derive(Debug, Error)]
pub enum NbtError {
    /// Input ended early.
    #[error("unexpected end of NBT data")]
    Eof,
    /// Unknown tag type id.
    #[error("invalid NBT tag id {0}")]
    BadId(u8),
    /// More data than a client may send.
    #[error("NBT too large")]
    TooLarge,
    /// Nesting deeper than the max depth.
    #[error("NBT nested too deeply")]
    TooDeep,
    /// Invalid modified UTF-8.
    #[error("invalid modified UTF-8 string")]
    BadString,
    /// Negative array/list length.
    #[error("negative NBT length")]
    NegativeLength,
    /// Named root was not a compound.
    #[error("root tag is not a compound")]
    RootNotCompound,
}

type R<T> = Result<T, NbtError>;

/// Writes network NBT with a type byte and an unnamed payload.
pub fn write_network(out: &mut Vec<u8>, tag: Option<&Tag>) {
    match tag {
        None => out.push(id::END),
        Some(t) => {
            out.push(t.id());
            write_payload(out, t);
        }
    }
}

/// Reads network NBT; None means TAG_End.
pub fn read_network(input: &mut &[u8]) -> R<Option<Tag>> {
    read_limited(input, &mut Quota::none())
}

/// Reads network NBT and takes what it needs from the quota.
pub fn read_limited(input: &mut &[u8], quota: &mut Quota) -> R<Option<Tag>> {
    let ty = u8(input)?;
    if ty == id::END {
        return Ok(None);
    }
    read_payload(input, ty, 0, quota).map(Some)
}

/// What one tag tree may still take.
#[derive(Debug, Clone, Copy)]
pub struct Quota {
    /// Size as the vanilla accounter counts it.
    pub size: usize,
    /// Bytes the tags take in memory.
    pub memory: usize,
    /// Levels of tags in tags.
    pub depth: usize,
}

impl Quota {
    /// The quota of trusted data.
    pub fn none() -> Self {
        Self {
            size: usize::MAX,
            memory: usize::MAX,
            depth: MAX_DEPTH,
        }
    }

    // Counts a tag with its elements the way the vanilla accounter does.
    fn count(&mut self, tag: usize, each: usize, n: usize) -> R<()> {
        let size = each.saturating_mul(n).saturating_add(tag);
        self.size = self.size.checked_sub(size).ok_or(NbtError::TooLarge)?;
        Ok(())
    }

    // Takes the memory of so many values.
    fn hold(&mut self, each: usize, n: usize) -> R<()> {
        let bytes = each.saturating_mul(n);
        self.memory = self.memory.checked_sub(bytes).ok_or(NbtError::TooLarge)?;
        Ok(())
    }
}

// Lists start with room for at most this many tags.
const FIRST_ROOM: usize = 256;
// Memory of one entry of a compound with its hash and its place in the table.
const ENTRY_BYTES: usize = size_of::<(usize, String, Tag)>() + 2 * size_of::<usize>();

/// Writes file form NBT with a named root compound.
pub fn write_named(out: &mut Vec<u8>, name: &str, root: &Compound) {
    out.push(id::COMPOUND);
    write_str(out, name);
    write_compound(out, root);
}

/// Reads file-form NBT and returns the root name and compound.
pub fn read_named(input: &mut &[u8]) -> R<(String, Compound)> {
    if u8(input)? != id::COMPOUND {
        return Err(NbtError::RootNotCompound);
    }
    let name = read_str(input)?;
    match read_payload(input, id::COMPOUND, 0, &mut Quota::none())? {
        Tag::Compound(c) => Ok((name, c)),
        _ => unreachable!(),
    }
}

// Writes a string. One that is too long for its length field becomes empty.
fn write_str(out: &mut Vec<u8>, s: &str) {
    let start = out.len();
    out.extend_from_slice(&[0; 2]);
    let body = out.len();
    encode_mutf8(s, out);
    match u16::try_from(out.len() - body) {
        Ok(len) => out[start..body].copy_from_slice(&len.to_be_bytes()),
        Err(_) => out.truncate(body),
    }
}

fn write_compound(out: &mut Vec<u8>, c: &Compound) {
    for (k, v) in c {
        out.push(v.id());
        write_str(out, k);
        write_payload(out, v);
    }
    out.push(id::END);
}

fn write_payload(out: &mut Vec<u8>, tag: &Tag) {
    match tag {
        Tag::Byte(v) => out.push(*v as u8),
        Tag::Short(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Int(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Long(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Float(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::Double(v) => out.extend_from_slice(&v.to_be_bytes()),
        Tag::ByteArray(v) => {
            out.extend_from_slice(&(v.len() as i32).to_be_bytes());
            out.extend(v.iter().map(|b| *b as u8));
        }
        Tag::String(s) => write_str(out, s),
        Tag::List(items) => write_list(out, items),
        Tag::Compound(c) => write_compound(out, c),
        Tag::IntArray(v) => {
            out.extend_from_slice(&(v.len() as i32).to_be_bytes());
            v.iter()
                .for_each(|x| out.extend_from_slice(&x.to_be_bytes()));
        }
        Tag::LongArray(v) => {
            out.extend_from_slice(&(v.len() as i32).to_be_bytes());
            v.iter()
                .for_each(|x| out.extend_from_slice(&x.to_be_bytes()));
        }
    }
}

fn write_list(out: &mut Vec<u8>, items: &[Tag]) {
    let first = items.first().map(Tag::id).unwrap_or(id::END);
    let uniform = items.iter().all(|t| t.id() == first);
    if uniform {
        out.push(first);
        out.extend_from_slice(&(items.len() as i32).to_be_bytes());
        items.iter().for_each(|t| write_payload(out, t));
    } else {
        // Mixed lists wrap each element in a compound with an empty key.
        out.push(id::COMPOUND);
        out.extend_from_slice(&(items.len() as i32).to_be_bytes());
        for t in items {
            match t {
                Tag::Compound(c) if !is_wrapper(c) => write_compound(out, c),
                other => {
                    let mut w = Compound::new();
                    w.insert(String::new(), other.clone());
                    write_compound(out, &w);
                }
            }
        }
    }
}

fn is_wrapper(c: &Compound) -> bool {
    c.len() == 1 && c.contains_key("")
}

fn u8(input: &mut &[u8]) -> R<u8> {
    let (&b, rest) = input.split_first().ok_or(NbtError::Eof)?;
    *input = rest;
    Ok(b)
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> R<&'a [u8]> {
    if input.len() < n {
        return Err(NbtError::Eof);
    }
    let (a, b) = input.split_at(n);
    *input = b;
    Ok(a)
}

fn arr<const N: usize>(input: &mut &[u8]) -> R<[u8; N]> {
    Ok(take(input, N)?.try_into().unwrap())
}

fn len(input: &mut &[u8]) -> R<usize> {
    let n = i32::from_be_bytes(arr(input)?);
    if n < 0 {
        return Err(NbtError::NegativeLength);
    }
    // Guard against absurd lengths before allocating.
    if n as usize > input.len() {
        return Err(NbtError::Eof);
    }
    Ok(n as usize)
}

fn read_str(input: &mut &[u8]) -> R<String> {
    let n = u16::from_be_bytes(arr(input)?) as usize;
    decode_mutf8(take(input, n)?).ok_or(NbtError::BadString)
}

fn read_payload(input: &mut &[u8], ty: u8, depth: usize, limit: &mut Quota) -> R<Tag> {
    if depth > limit.depth {
        return Err(NbtError::TooDeep);
    }
    let own = match ty {
        id::BYTE => 9,
        id::SHORT => 10,
        id::INT | id::FLOAT => 12,
        id::LONG | id::DOUBLE => 16,
        id::STRING | id::LIST => 36,
        id::COMPOUND => 48,
        _ => 24,
    };
    limit.count(own, 0, 0)?;
    Ok(match ty {
        id::BYTE => Tag::Byte(u8(input)? as i8),
        id::SHORT => Tag::Short(i16::from_be_bytes(arr(input)?)),
        id::INT => Tag::Int(i32::from_be_bytes(arr(input)?)),
        id::LONG => Tag::Long(i64::from_be_bytes(arr(input)?)),
        id::FLOAT => Tag::Float(f32::from_be_bytes(arr(input)?)),
        id::DOUBLE => Tag::Double(f64::from_be_bytes(arr(input)?)),
        id::BYTE_ARRAY => {
            let n = len(input)?;
            limit.count(0, 1, n)?;
            limit.hold(1, n)?;
            Tag::ByteArray(take(input, n)?.iter().map(|b| *b as i8).collect())
        }
        id::STRING => {
            let s = read_str(input)?;
            limit.count(0, 2, s.len())?;
            limit.hold(1, s.len())?;
            Tag::String(s)
        }
        id::LIST => {
            let et = u8(input)?;
            let n = i32::from_be_bytes(arr(input)?);
            let n = n.max(0) as usize;
            if n > input.len() {
                return Err(NbtError::Eof);
            }
            limit.count(0, 4, n)?;
            limit.hold(size_of::<Tag>(), n)?;
            let mut items = Vec::with_capacity(n.min(FIRST_ROOM));
            for i in 0..n {
                if i == FIRST_ROOM {
                    items.reserve_exact(n - i);
                }
                let t = read_payload(input, et, depth + 1, limit)?;
                // Unwrap elements of mixed lists.
                items.push(match t {
                    Tag::Compound(mut c) if is_wrapper(&c) => c.swap_remove("").unwrap(),
                    other => other,
                });
            }
            Tag::List(items)
        }
        id::COMPOUND => {
            let mut c = Compound::new();
            let mut room = 0;
            loop {
                let et = u8(input)?;
                if et == id::END {
                    break;
                }
                let k = read_str(input)?;
                limit.count(28 + 36, 2, k.len())?;
                limit.hold(1, k.len())?;
                let v = read_payload(input, et, depth + 1, limit)?;
                c.insert(k, v);
                // Compounds grow in steps.
                limit.hold(ENTRY_BYTES, c.capacity() - room)?;
                room = c.capacity();
            }
            Tag::Compound(c)
        }
        id::INT_ARRAY => {
            let n = len(input)?;
            limit.count(0, 4, n)?;
            limit.hold(4, n)?;
            let b = take(input, n.checked_mul(4).ok_or(NbtError::Eof)?)?;
            Tag::IntArray(
                b.chunks_exact(4)
                    .map(|c| i32::from_be_bytes(c.try_into().unwrap()))
                    .collect(),
            )
        }
        id::LONG_ARRAY => {
            let n = len(input)?;
            limit.count(0, 8, n)?;
            limit.hold(8, n)?;
            let b = take(input, n.checked_mul(8).ok_or(NbtError::Eof)?)?;
            Tag::LongArray(
                b.chunks_exact(8)
                    .map(|c| i64::from_be_bytes(c.try_into().unwrap()))
                    .collect(),
            )
        }
        other => return Err(NbtError::BadId(other)),
    })
}
