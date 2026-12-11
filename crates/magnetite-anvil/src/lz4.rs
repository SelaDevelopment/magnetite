// The LZ4 block stream that vanilla reads and writes for region compression type 4.

use std::io::{Error, ErrorKind, Result};

const MAGIC: &[u8; 8] = b"LZ4Block";
const METHOD_RAW: u8 = 0x10;
const METHOD_LZ4: u8 = 0x20;
const LEVEL: u8 = 6;
const SEED: u32 = 0x9747_b28c;

fn bad(msg: &str) -> Error {
    Error::new(ErrorKind::InvalidData, msg.to_owned())
}

fn xxh32(data: &[u8], seed: u32) -> u32 {
    const P1: u32 = 2_654_435_761;
    const P2: u32 = 2_246_822_519;
    const P3: u32 = 3_266_489_917;
    const P4: u32 = 668_265_263;
    const P5: u32 = 374_761_393;
    let rd = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let round = |acc: u32, v: u32| {
        acc.wrapping_add(v.wrapping_mul(P2))
            .rotate_left(13)
            .wrapping_mul(P1)
    };
    let mut rest = data;
    let mut h = if data.len() >= 16 {
        let mut v = [
            seed.wrapping_add(P1).wrapping_add(P2),
            seed.wrapping_add(P2),
            seed,
            seed.wrapping_sub(P1),
        ];
        while rest.len() >= 16 {
            for (i, a) in v.iter_mut().enumerate() {
                *a = round(*a, rd(&rest[i * 4..]));
            }
            rest = &rest[16..];
        }
        v[0].rotate_left(1)
            .wrapping_add(v[1].rotate_left(7))
            .wrapping_add(v[2].rotate_left(12))
            .wrapping_add(v[3].rotate_left(18))
    } else {
        seed.wrapping_add(P5)
    };
    h = h.wrapping_add(data.len() as u32);
    while rest.len() >= 4 {
        h = h
            .wrapping_add(rd(rest).wrapping_mul(P3))
            .rotate_left(17)
            .wrapping_mul(P4);
        rest = &rest[4..];
    }
    for &b in rest {
        h = h
            .wrapping_add((b as u32).wrapping_mul(P5))
            .rotate_left(11)
            .wrapping_mul(P1);
    }
    h ^= h >> 15;
    h = h.wrapping_mul(P2);
    h ^= h >> 13;
    h = h.wrapping_mul(P3);
    h ^ (h >> 16)
}

fn block_decompress(src: &[u8], out_len: usize) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(out_len);
    let mut i = 0;
    let len = |src: &[u8], i: &mut usize, mut n: usize| -> Result<usize> {
        if n == 15 {
            loop {
                let b = *src.get(*i).ok_or_else(|| bad("lz4 length"))?;
                *i += 1;
                n += b as usize;
                if b != 255 {
                    break;
                }
            }
        }
        Ok(n)
    };
    while i < src.len() {
        let token = src[i];
        i += 1;
        let lit = len(src, &mut i, (token >> 4) as usize)?;
        let lits = src.get(i..i + lit).ok_or_else(|| bad("lz4 literals"))?;
        out.extend_from_slice(lits);
        i += lit;
        if i >= src.len() {
            break;
        }
        let off = u16::from_le_bytes([
            *src.get(i).ok_or_else(|| bad("lz4 offset"))?,
            *src.get(i + 1).ok_or_else(|| bad("lz4 offset"))?,
        ]) as usize;
        i += 2;
        let m = len(src, &mut i, (token & 15) as usize)? + 4;
        if off == 0 || off > out.len() {
            return Err(bad("lz4 match offset"));
        }
        let start = out.len() - off;
        for k in 0..m {
            out.push(out[start + k]);
        }
    }
    if out.len() != out_len {
        return Err(bad("lz4 block size"));
    }
    Ok(out)
}

/// Decodes a stream of LZ4 blocks.
pub fn decompress(mut data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        if data.len() < 21 {
            return Err(bad("lz4 header"));
        }
        if &data[..8] != MAGIC {
            return Err(bad("lz4 magic"));
        }
        let token = data[8];
        let rd = |o: usize| u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
        let (clen, olen, check) = (rd(9) as usize, rd(13) as usize, rd(17));
        data = &data[21..];
        if olen == 0 {
            return Ok(out);
        }
        let body = data.get(..clen).ok_or_else(|| bad("lz4 truncated"))?;
        data = &data[clen..];
        let block = match token & 0xf0 {
            METHOD_RAW => body.to_vec(),
            METHOD_LZ4 => block_decompress(body, olen)?,
            _ => return Err(bad("lz4 method")),
        };
        if xxh32(&block, SEED) & 0x0fff_ffff != check {
            return Err(bad("lz4 checksum"));
        }
        out.extend_from_slice(&block);
    }
}

/// Encodes data as stored LZ4 blocks.
pub fn compress(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 64);
    for chunk in data.chunks(1 << (10 + LEVEL as usize)) {
        out.extend_from_slice(MAGIC);
        out.push(METHOD_RAW | LEVEL);
        out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(&(xxh32(chunk, SEED) & 0x0fff_ffff).to_le_bytes());
        out.extend_from_slice(chunk);
    }
    out.extend_from_slice(MAGIC);
    out.push(METHOD_RAW | LEVEL);
    out.extend_from_slice(&[0; 12]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_roundtrip() {
        let data: Vec<u8> = (0..200_000u32).map(|i| (i * 7 % 251) as u8).collect();
        assert_eq!(decompress(&compress(&data)).unwrap(), data);
        assert!(decompress(&compress(&[])).unwrap().is_empty());
    }

    #[test]
    fn decodes_matches() {
        // Literal a, then a match of offset 1 and length 8, then literal b.
        let src = [0x14, b'a', 1, 0, 0x10, b'b'];
        assert_eq!(block_decompress(&src, 10).unwrap(), b"aaaaaaaaab".to_vec());
    }

    #[test]
    fn xxh32_known() {
        assert_eq!(xxh32(b"", 0), 0x02cc_5d05);
        assert_eq!(xxh32(b"abc", 0), 0x32d1_53ff);
    }
}
