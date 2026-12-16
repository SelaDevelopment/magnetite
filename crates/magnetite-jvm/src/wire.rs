// Little endian records shared with Java.

/// Builds a record buffer.
#[derive(Debug, Default, Clone)]
pub struct WireWriter {
    buf: Vec<u8>,
}

impl WireWriter {
    /// Empty buffer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a 32 bit int.
    pub fn int(&mut self, v: i32) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }

    /// Appends a 64 bit long.
    pub fn long(&mut self, v: i64) -> &mut Self {
        self.buf.extend_from_slice(&v.to_le_bytes());
        self
    }

    /// Appends a 64 bit double as its bits.
    pub fn double(&mut self, v: f64) -> &mut Self {
        self.long(v.to_bits() as i64)
    }

    /// Appends bytes with an int length in front.
    pub fn bytes(&mut self, v: &[u8]) -> &mut Self {
        self.int(v.len() as i32);
        self.buf.extend_from_slice(v);
        self
    }

    /// Appends UTF-8 text with an int length in front.
    pub fn str(&mut self, v: &str) -> &mut Self {
        self.bytes(v.as_bytes())
    }

    /// Appends bytes as they are.
    pub fn raw(&mut self, v: &[u8]) -> &mut Self {
        self.buf.extend_from_slice(v);
        self
    }

    /// The finished buffer.
    pub fn finish(self) -> Vec<u8> {
        self.buf
    }
}

/// Reads a record buffer. Every read returns None past the end.
#[derive(Debug, Clone)]
pub struct WireReader<'a> {
    buf: &'a [u8],
}

impl<'a> WireReader<'a> {
    /// Reader over a buffer.
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf }
    }

    /// True when nothing is left.
    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        if self.buf.len() < n {
            return None;
        }
        let (head, rest) = self.buf.split_at(n);
        self.buf = rest;
        Some(head)
    }

    /// One byte.
    pub fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    /// A 32 bit int.
    pub fn int(&mut self) -> Option<i32> {
        self.take(4)
            .map(|b| i32::from_le_bytes(b.try_into().unwrap_or_default()))
    }

    /// A 64 bit long.
    pub fn long(&mut self) -> Option<i64> {
        self.take(8)
            .map(|b| i64::from_le_bytes(b.try_into().unwrap_or_default()))
    }

    /// A 32 bit float.
    pub fn float(&mut self) -> Option<f32> {
        self.int().map(|v| f32::from_bits(v as u32))
    }

    /// A 64 bit double.
    pub fn double(&mut self) -> Option<f64> {
        self.long().map(|v| f64::from_bits(v as u64))
    }

    /// Bytes with an int length in front.
    pub fn bytes(&mut self) -> Option<&'a [u8]> {
        let n = self.int()?;
        self.take(usize::try_from(n).ok()?)
    }

    /// UTF-8 text with an int length in front.
    pub fn str(&mut self) -> Option<&'a str> {
        std::str::from_utf8(self.bytes()?).ok()
    }

    /// Everything that is left.
    pub fn rest(&mut self) -> &'a [u8] {
        std::mem::take(&mut self.buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut w = WireWriter::new();
        w.int(-5).long(1 << 40).str("hé").bytes(&[1, 2]);
        let buf = w.finish();
        let mut r = WireReader::new(&buf);
        assert_eq!(r.int(), Some(-5));
        assert_eq!(r.long(), Some(1 << 40));
        assert_eq!(r.str(), Some("hé"));
        assert_eq!(r.bytes(), Some(&[1u8, 2][..]));
        assert!(r.is_empty());
        assert_eq!(r.int(), None);
    }
}
