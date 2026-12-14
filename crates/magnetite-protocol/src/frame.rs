use crate::{DecodeError, read_varint, varint_len, write_varint};
use bytes::{Buf, BytesMut};
use flate2::{Compress, Compression, FlushCompress, Status, read::ZlibDecoder};
use std::cell::RefCell;
use std::io::Read;

/// Bytes a frame length VarInt may take.
const MAX_LENGTH_BYTES: usize = 3;
/// Max decompressed packet size.
pub const MAX_DECOMPRESSED: usize = 8_388_608;
/// Largest output buffer a thread keeps between packets.
const MAX_KEPT_OUTPUT: usize = 1 << 20;

thread_local! {
    // The compressor and output buffer of this thread, reused by every packet it compresses.
    static DEFLATE: RefCell<(Compress, Vec<u8>)> =
        RefCell::new((Compress::new(Compression::fast(), true), Vec::new()));
}

// Calls f with the zlib stream of the packet bytes.
fn deflated<R>(packet: &[u8], f: impl FnOnce(&[u8]) -> R) -> R {
    DEFLATE.with_borrow_mut(|(z, data)| {
        z.reset();
        data.clear();
        data.reserve(packet.len() / 2 + 64);
        loop {
            let read = z.total_in() as usize;
            let status = z
                .compress_vec(&packet[read..], data, FlushCompress::Finish)
                .expect("in-memory deflate");
            if status == Status::StreamEnd {
                break;
            }
            data.reserve(packet.len() / 2 + 64);
        }
        let out = f(data);
        if data.capacity() > MAX_KEPT_OUTPUT {
            *data = Vec::new();
        }
        out
    })
}

/// Builds a full frame from packet bytes, compressing when threshold is set.
pub fn encode_frame(packet: &[u8], threshold: Option<usize>, out: &mut Vec<u8>) {
    match threshold {
        None => {
            write_varint(out, packet.len() as i32);
            out.extend_from_slice(packet);
        }
        Some(t) if packet.len() < t => {
            write_varint(out, packet.len() as i32 + 1);
            out.push(0);
            out.extend_from_slice(packet);
        }
        Some(_) => deflated(packet, |data| {
            let inner = varint_len(packet.len() as i32) + data.len();
            write_varint(out, inner as i32);
            write_varint(out, packet.len() as i32);
            out.extend_from_slice(data);
        }),
    }
}

/// Splits a byte stream into packets.
#[derive(Default)]
pub struct FrameDecoder {
    buf: BytesMut,
    threshold: Option<usize>,
}

impl FrameDecoder {
    /// Enables compression.
    pub fn set_threshold(&mut self, t: Option<usize>) {
        self.threshold = t;
    }

    /// Buffer to read socket data into.
    pub fn buffer(&mut self) -> &mut BytesMut {
        &mut self.buf
    }

    /// Next packet as id plus body, if a whole frame is buffered.
    pub fn next_packet(&mut self) -> Result<Option<Vec<u8>>, DecodeError> {
        // The length takes at most three bytes and is never zero.
        let head = &self.buf[..self.buf.len().min(MAX_LENGTH_BYTES)];
        let mut r = head;
        let len = match read_varint(&mut r) {
            Ok(n) => n,
            Err(DecodeError::Eof) if head.len() < MAX_LENGTH_BYTES => return Ok(None),
            Err(_) => return Err(DecodeError::Invalid("length wider than 21-bit")),
        };
        if len == 0 {
            return Err(DecodeError::Invalid("Frame length cannot be zero"));
        }
        let header = head.len() - r.len();
        let r = &self.buf[header..];
        if r.len() < len as usize {
            return Ok(None);
        }
        self.buf.advance(header);
        let frame = self.buf.split_to(len as usize);
        let Some(threshold) = self.threshold else {
            return Ok(Some(frame.to_vec()));
        };
        let mut r = &frame[..];
        let data_len = read_varint(&mut r)?;
        if data_len == 0 {
            return Ok(Some(r.to_vec()));
        }
        if (data_len as usize) < threshold || data_len as usize > MAX_DECOMPRESSED {
            return Err(DecodeError::BadLength(data_len as i64));
        }
        let mut out = Vec::with_capacity(data_len as usize);
        ZlibDecoder::new(r)
            .take(data_len as u64 + 1)
            .read_to_end(&mut out)
            .map_err(|_| DecodeError::Invalid("zlib"))?;
        if out.len() != data_len as usize {
            return Err(DecodeError::Invalid("decompressed size mismatch"));
        }
        Ok(Some(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(threshold: Option<usize>, payload: &[u8]) {
        let mut out = Vec::new();
        encode_frame(payload, threshold, &mut out);
        encode_frame(payload, threshold, &mut out);
        let mut d = FrameDecoder::default();
        d.set_threshold(threshold);
        // Feed byte by byte to exercise partial frames.
        let mut got = Vec::new();
        for b in out {
            d.buffer().extend_from_slice(&[b]);
            while let Some(p) = d.next_packet().unwrap() {
                got.push(p);
            }
        }
        assert_eq!(got, vec![payload.to_vec(), payload.to_vec()]);
    }

    #[test]
    fn frames() {
        roundtrip(None, b"\x00hello");
        roundtrip(Some(256), b"\x00small");
        roundtrip(Some(16), &vec![42u8; 5000]);
    }

    #[test]
    fn a_reused_compressor_gives_the_same_stream() {
        // Data that shrinks well, data that does not shrink and one larger than the kept buffer.
        let mut seed = 1u32;
        let mut noise = |n: usize| -> Vec<u8> {
            (0..n)
                .map(|_| {
                    seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (seed >> 24) as u8
                })
                .collect()
        };
        let packets = [
            vec![7; 300],
            noise(70_000),
            noise(3 << 19),
            vec![1; 5000],
            noise(256),
        ];
        for p in packets {
            roundtrip(Some(256), &p);
            let used = deflated(&p, <[u8]>::to_vec);
            // A new thread starts with a new compressor.
            let fresh = std::thread::spawn(move || deflated(&p, <[u8]>::to_vec));
            assert!(used == fresh.join().unwrap());
        }
    }

    #[test]
    fn bad_lengths_like_vanilla() {
        let next = |bytes: &[u8]| {
            let mut d = FrameDecoder::default();
            d.buffer().extend_from_slice(bytes);
            d.next_packet()
        };
        assert!(matches!(next(&[0x80, 0x80]), Ok(None)));
        assert!(next(&[0x80, 0x80, 0x80]).is_err());
        assert!(next(&[0x81, 0x80, 0x80, 0x00, 0x00]).is_err());
        assert!(next(&[0x00]).is_err());
        assert!(matches!(next(&[0xff, 0xff, 0x7f]), Ok(None)));
    }
}
