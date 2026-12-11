#![doc = "A client that holds a chat key and signs messages like the vanilla client."]

use magnetite_net::chat::{Sig, last_seen_checksum};
use magnetite_protocol::packets::play::{
    ArgumentSignature, ArgumentSignatures, ChatCommandSigned, ChatIn, ChatSessionUpdate,
    LastSeenUpdate, MessageSignature, PlayerChat,
};
use rsa::pkcs8::EncodePublicKey;
use rsa::{Pkcs1v15Sign, RsaPrivateKey, RsaPublicKey};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use uuid::Uuid;

const SHA1_PREFIX: [u8; 15] = [
    0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04, 0x14,
];
const SHA256_PREFIX: [u8; 19] = [
    0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05,
    0x00, 0x04, 0x20,
];

/// DER public key of a private key.
pub fn public_der(key: &RsaPrivateKey) -> Vec<u8> {
    RsaPublicKey::from(key)
        .to_public_key_der()
        .expect("encodes")
        .as_bytes()
        .to_vec()
}

fn sign_sha1(key: &RsaPrivateKey, data: &[u8]) -> Vec<u8> {
    let scheme = Pkcs1v15Sign {
        hash_len: Some(20),
        prefix: SHA1_PREFIX.to_vec().into_boxed_slice(),
    };
    key.sign(scheme, &Sha1::digest(data)).expect("signs")
}

fn sign_sha256(key: &RsaPrivateKey, data: &[u8]) -> Vec<u8> {
    let scheme = Pkcs1v15Sign {
        hash_len: Some(32),
        prefix: SHA256_PREFIX.to_vec().into_boxed_slice(),
    };
    key.sign(scheme, &Sha256::digest(data)).expect("signs")
}

// The client side of the last seen window, like vanilla LastSeenMessagesTracker.
#[derive(Default)]
struct Tracker {
    entries: [Option<Sig>; 20],
    tail: usize,
    offset: i32,
    last: Option<Sig>,
}

impl Tracker {
    fn add(&mut self, sig: Sig) {
        if self.last == Some(sig) {
            return;
        }
        self.last = Some(sig);
        self.entries[self.tail] = Some(sig);
        self.tail = (self.tail + 1) % 20;
        self.offset += 1;
    }

    fn update(&mut self) -> (LastSeenUpdate, Vec<Sig>) {
        let offset = std::mem::take(&mut self.offset);
        let mut acknowledged = 0u32;
        let mut seen = Vec::new();
        for i in 0..20 {
            if let Some(s) = self.entries[(self.tail + i) % 20] {
                acknowledged |= 1 << i;
                seen.push(s);
            }
        }
        let checksum = last_seen_checksum(&seen);
        (
            LastSeenUpdate {
                offset,
                acknowledged,
                checksum,
            },
            seen,
        )
    }
}

/// A player with a chat key signed by a services key.
pub struct SignedClient {
    key: RsaPrivateKey,
    profile: Uuid,
    session: Uuid,
    expires_at: i64,
    der: Vec<u8>,
    key_signature: Vec<u8>,
    index: i32,
    tracker: Tracker,
}

impl SignedClient {
    /// Makes a fresh 2048 bit key and has the services key sign it.
    pub fn new(services: &RsaPrivateKey, profile: Uuid) -> Self {
        let key = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).expect("key");
        let der = public_der(&key);
        let expires_at = 4_000_000_000_000i64;
        let mut payload = profile.as_bytes().to_vec();
        payload.extend_from_slice(&expires_at.to_be_bytes());
        payload.extend_from_slice(&der);
        Self {
            key,
            profile,
            session: Uuid::new_v4(),
            expires_at,
            der,
            key_signature: sign_sha1(services, &payload),
            index: 0,
            tracker: Tracker::default(),
        }
    }

    /// The packet that announces the chat key.
    pub fn session_packet(&self) -> ChatSessionUpdate {
        ChatSessionUpdate {
            session_id: self.session,
            expires_at: self.expires_at,
            public_key: self.der.clone(),
            key_signature: self.key_signature.clone(),
        }
    }

    /// Remembers a received message so the next one acknowledges it.
    pub fn received(&mut self, p: &PlayerChat) {
        if let Some(sig) = &p.signature {
            self.tracker.add(sig.0);
        }
    }

    /// A signed chat packet. A bad one carries a signature made for other text.
    pub fn chat(&mut self, text: &str, timestamp: i64, bad: bool) -> ChatIn {
        let (update, seen) = self.tracker.update();
        let salt = 12345i64;
        let signed_text = if bad { "something else" } else { text };
        let mut d = 1i32.to_be_bytes().to_vec();
        d.extend_from_slice(self.profile.as_bytes());
        d.extend_from_slice(self.session.as_bytes());
        d.extend_from_slice(&self.index.to_be_bytes());
        d.extend_from_slice(&salt.to_be_bytes());
        d.extend_from_slice(&(timestamp / 1000).to_be_bytes());
        d.extend_from_slice(&(signed_text.len() as i32).to_be_bytes());
        d.extend_from_slice(signed_text.as_bytes());
        d.extend_from_slice(&(seen.len() as i32).to_be_bytes());
        for s in &seen {
            d.extend_from_slice(s);
        }
        self.index += 1;
        let sig: Sig = sign_sha256(&self.key, &d).try_into().expect("256 bytes");
        ChatIn {
            message: text.into(),
            timestamp,
            salt,
            signature: Some(MessageSignature(sig)),
            last_seen: update,
        }
    }

    /// A signed command. Each pair is an argument name and the text it signs, and bad forges the first.
    pub fn command(
        &mut self,
        command: &str,
        args: &[(&str, &str)],
        timestamp: i64,
        bad: bool,
    ) -> ChatCommandSigned {
        let (update, seen) = self.tracker.update();
        let salt = 777i64;
        let mut arguments = Vec::new();
        for (n, (name, text)) in args.iter().enumerate() {
            let signed_text = if bad && n == 0 {
                "something else"
            } else {
                text
            };
            let mut d = 1i32.to_be_bytes().to_vec();
            d.extend_from_slice(self.profile.as_bytes());
            d.extend_from_slice(self.session.as_bytes());
            d.extend_from_slice(&self.index.to_be_bytes());
            d.extend_from_slice(&salt.to_be_bytes());
            d.extend_from_slice(&(timestamp / 1000).to_be_bytes());
            d.extend_from_slice(&(signed_text.len() as i32).to_be_bytes());
            d.extend_from_slice(signed_text.as_bytes());
            d.extend_from_slice(&(seen.len() as i32).to_be_bytes());
            for s in &seen {
                d.extend_from_slice(s);
            }
            self.index += 1;
            let sig: Sig = sign_sha256(&self.key, &d).try_into().expect("256 bytes");
            arguments.push(ArgumentSignature {
                name: (*name).into(),
                signature: MessageSignature(sig),
            });
        }
        ChatCommandSigned {
            command: command.into(),
            timestamp,
            salt,
            arguments: ArgumentSignatures(arguments),
            last_seen: update,
        }
    }
}
