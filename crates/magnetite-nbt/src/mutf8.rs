/// Encodes a string as modified UTF-8 without a length prefix.
pub fn encode_mutf8(s: &str, out: &mut Vec<u8>) {
    // Plain ASCII without NUL is identical in both encodings.
    if s.bytes().all(|b| b != 0 && b < 0x80) {
        out.extend_from_slice(s.as_bytes());
        return;
    }
    for unit in s.encode_utf16() {
        match unit {
            0x0001..=0x007F => out.push(unit as u8),
            0x0000 | 0x0080..=0x07FF => {
                out.push(0xC0 | ((unit >> 6) & 0x1F) as u8);
                out.push(0x80 | (unit & 0x3F) as u8);
            }
            _ => {
                out.push(0xE0 | ((unit >> 12) & 0x0F) as u8);
                out.push(0x80 | ((unit >> 6) & 0x3F) as u8);
                out.push(0x80 | (unit & 0x3F) as u8);
            }
        }
    }
}

/// Decodes modified UTF-8. None when the bytes are malformed and half characters become a mark.
pub fn decode_mutf8(bytes: &[u8]) -> Option<String> {
    if bytes.iter().all(|&b| b != 0 && b < 0x80) {
        return String::from_utf8(bytes.to_vec()).ok();
    }
    let mut units = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let a = bytes[i] as u16;
        if a & 0x80 == 0 {
            units.push(a);
            i += 1;
        } else if a & 0xE0 == 0xC0 {
            let b = *bytes.get(i + 1)? as u16;
            units.push(((a & 0x1F) << 6) | (b & 0x3F));
            i += 2;
        } else if a & 0xF0 == 0xE0 {
            let b = *bytes.get(i + 1)? as u16;
            let c = *bytes.get(i + 2)? as u16;
            units.push(((a & 0x0F) << 12) | ((b & 0x3F) << 6) | (c & 0x3F));
            i += 3;
        } else {
            return None;
        }
    }
    Some(String::from_utf16_lossy(&units))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        for s in ["", "abc", "nul\0x", "héllo", "🦀 rust", "日本"] {
            let mut v = Vec::new();
            encode_mutf8(s, &mut v);
            assert_eq!(decode_mutf8(&v).as_deref(), Some(s));
        }
        let mut v = Vec::new();
        encode_mutf8("\0", &mut v);
        assert_eq!(v, [0xC0, 0x80]);
    }

    #[test]
    fn half_a_character_does_not_lose_the_text() {
        assert_eq!(
            decode_mutf8(&[b'a', 0xED, 0xA0, 0xBD, b'b']).as_deref(),
            Some("a\u{FFFD}b")
        );
        assert_eq!(decode_mutf8(&[b'a', 0xF0, 0x9F, 0xA6, 0x80]), None);
    }
}
