use aes::Aes128;
use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockEncrypt, KeyInit};

/// One direction of a CFB8 stream. Key and IV are the shared secret.
pub struct Cfb8 {
    aes: Aes128,
    iv: [u8; 16],
}

impl Cfb8 {
    /// New stream from the 16 byte shared secret.
    pub fn new(secret: &[u8; 16]) -> Self {
        Self {
            aes: Aes128::new(GenericArray::from_slice(secret)),
            iv: *secret,
        }
    }

    #[inline]
    fn keystream_byte(&self) -> u8 {
        let mut block = GenericArray::clone_from_slice(&self.iv);
        self.aes.encrypt_block(&mut block);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_split() {
        let key = [7u8; 16];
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
