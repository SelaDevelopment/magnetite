use aes::Aes128;
use aes::cipher::{BlockCipherEncrypt, KeyInit};

/// Key and initial vector of one direction of an encrypted connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamKey {
    /// AES key.
    pub key: [u8; 16],
    /// Initial CFB8 register.
    pub iv: [u8; 16],
}

/// One direction of a CFB8 stream.
pub struct Cfb8 {
    aes: Aes128,
    iv: [u8; 16],
}

impl Cfb8 {
    /// New stream from the key of its direction.
    pub fn new(key: &StreamKey) -> Self {
        Self {
            aes: Aes128::new((&key.key).into()),
            iv: key.iv,
        }
    }

    #[inline]
    fn keystream_byte(&self) -> u8 {
        let mut block = self.iv;
        self.aes.encrypt_block((&mut block).into());
        block[0]
    }

    #[inline]
    fn shift(&mut self, c: u8) {
        self.iv.copy_within(1.., 0);
        self.iv[15] = c;
    }

    /// Encrypts in place.
    pub fn encrypt(&mut self, data: &mut [u8]) {
        for b in data {
            let c = *b ^ self.keystream_byte();
            *b = c;
            self.shift(c);
        }
    }

    /// Decrypts in place.
    pub fn decrypt(&mut self, data: &mut [u8]) {
        for b in data {
            let c = *b;
            *b = c ^ self.keystream_byte();
            self.shift(c);
        }
    }
}

// DER prefix of an X.509 SubjectPublicKeyInfo holding an X25519 key.
const X25519_X509_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x03, 0x21, 0x00,
];

/// X.509 form of an X25519 public key, as Java encodes it.
pub fn x509_x25519(key: &[u8; 32]) -> Vec<u8> {
    let mut out = X25519_X509_PREFIX.to_vec();
    out.extend_from_slice(key);
    out
}

/// The raw X25519 key in an X.509 encoded public key, None for any other key.
pub fn parse_x509_x25519(der: &[u8]) -> Option<[u8; 32]> {
    der.strip_prefix(&X25519_X509_PREFIX[..])?.try_into().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_split() {
        let key = StreamKey {
            key: [7; 16],
            iv: [3; 16],
        };
        let msg = b"magnetite cfb8 stream test, longer than one block".to_vec();
        let mut enc = Cfb8::new(&key);
        let mut ct = msg.clone();
        let (a, b) = ct.split_at_mut(10);
        enc.encrypt(a);
        enc.encrypt(b);
        let mut dec = Cfb8::new(&key);
        let mut pt = ct.clone();
        dec.decrypt(&mut pt);
        assert_eq!(pt, msg);
        assert_ne!(ct, msg);
    }
}
