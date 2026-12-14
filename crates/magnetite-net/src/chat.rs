use anyhow::{Context, Result};
use magnetite_protocol::packets::play::{
    BoundChatType, ChatFilterMask, LastSeenUpdate, MessageSignature, PackedLastSeen,
    PackedSignature, PlayerChat,
};
use magnetite_protocol::{Encode, Packet, write_varint};
use magnetite_text::Component;
use rsa::pkcs8::DecodePublicKey;
use rsa::{Pkcs1v15Sign, PublicKey};
use serde::Deserialize;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::collections::{HashSet, VecDeque};
use uuid::Uuid;

/// A 256 byte message signature.
pub type Sig = [u8; 256];

const SHA1_PREFIX: [u8; 15] = [
    0x30, 0x21, 0x30, 0x09, 0x06, 0x05, 0x2b, 0x0e, 0x03, 0x02, 0x1a, 0x05, 0x00, 0x04, 0x14,
];
const SHA256_PREFIX: [u8; 19] = [
    0x30, 0x31, 0x30, 0x0d, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, 0x01, 0x05,
    0x00, 0x04, 0x20,
];

fn verify_sha1(key: &PublicKey, data: &[u8], sig: &[u8]) -> bool {
    let scheme = Pkcs1v15Sign {
        hash_len: Some(20),
        prefix: SHA1_PREFIX.to_vec().into_boxed_slice(),
    };
    key.verify(scheme, &Sha1::digest(data), sig).is_ok()
}

fn verify_sha256(key: &PublicKey, data: &[u8], sig: &[u8]) -> bool {
    let scheme = Pkcs1v15Sign {
        hash_len: Some(32),
        prefix: SHA256_PREFIX.to_vec().into_boxed_slice(),
    };
    key.verify(scheme, &Sha256::digest(data), sig).is_ok()
}

#[derive(Deserialize)]
struct ServiceKeys {
    #[serde(rename = "playerCertificateKeys", default)]
    player_certificate_keys: Vec<ServiceKey>,
}

#[derive(Deserialize)]
struct ServiceKey {
    #[serde(rename = "publicKey")]
    public_key: String,
}

/// Parses the Mojang services key list into the keys that sign player certificates.
pub fn parse_service_keys(json: &str) -> Result<Vec<PublicKey>> {
    use base64::Engine;
    let keys: ServiceKeys = serde_json::from_str(json)?;
    keys.player_certificate_keys
        .iter()
        .map(|k| {
            let der = base64::engine::general_purpose::STANDARD.decode(&k.public_key)?;
            PublicKey::from_public_key_der(&der).context("bad services key")
        })
        .collect()
}

/// True when Mojang signed this chat key for the given account.
pub fn key_signed_for(
    services: &[PublicKey],
    holder: Uuid,
    expires_at: i64,
    key: &[u8],
    signature: &[u8],
) -> bool {
    let mut payload = Vec::with_capacity(24 + key.len());
    payload.extend_from_slice(holder.as_bytes());
    payload.extend_from_slice(&expires_at.to_be_bytes());
    payload.extend_from_slice(key);
    services.iter().any(|k| verify_sha1(k, &payload, signature))
}

/// Fetches the keys Mojang uses to sign profile public keys.
pub async fn fetch_service_keys(http: &reqwest::Client) -> Result<Vec<PublicKey>> {
    let text = http
        .get("https://api.minecraftservices.com/publickeys")
        .send()
        .await?
        .error_for_status()?
        .text()
        .await?;
    parse_service_keys(&text)
}

/// Chat session data as the client sends it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionData {
    /// Session id.
    pub id: Uuid,
    /// Expiry in epoch milliseconds.
    pub expires_at: i64,
    /// DER public key.
    pub key: Vec<u8>,
    /// Signature of the key by Mojang.
    pub key_signature: Vec<u8>,
}

/// Timestamp, salt and seen messages shared by every signature of one signed command.
#[derive(Debug, Clone, Copy)]
pub struct SignedStamp<'a> {
    /// Timestamp in epoch milliseconds.
    pub timestamp: i64,
    pub salt: i64,
    /// Messages the sender had seen.
    pub last_seen: &'a [Sig],
}

/// A chat message after validation, or an unsigned one.
#[derive(Debug, Clone)]
pub struct Verified {
    /// Message text.
    pub content: String,
    /// Timestamp in epoch milliseconds.
    pub timestamp: i64,
    pub salt: i64,
    /// Signature, none for unsigned messages.
    pub signature: Option<Box<Sig>>,
    /// Index in the sender chain.
    pub index: i32,
    /// Messages the sender had seen.
    pub last_seen: Vec<Sig>,
}

/// The parts of a chat packet that are the same for every receiver, encoded once.
pub struct SharedChat {
    // The sender, the signature and the signed body up to the last seen messages.
    start: Vec<u8>,
    chat_type: Vec<u8>,
}

impl SharedChat {
    /// Encodes the shared parts of a message.
    pub fn new(v: &Verified, sender: Uuid, chat_type: &BoundChatType) -> Self {
        let mut start = Vec::with_capacity(v.content.len() + 64);
        sender.encode(&mut start);
        write_varint(&mut start, v.index);
        let signature = v.signature.as_ref().map(|s| MessageSignature(**s));
        signature.encode(&mut start);
        v.content.encode(&mut start);
        v.timestamp.encode(&mut start);
        v.salt.encode(&mut start);
        let mut bytes = Vec::with_capacity(128);
        chat_type.encode(&mut bytes);
        Self {
            start,
            chat_type: bytes,
        }
    }
}

impl Verified {
    /// An unsigned message made now.
    pub fn unsigned(content: &str) -> Self {
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as i64);
        Self {
            content: content.to_owned(),
            timestamp,
            salt: 0,
            signature: None,
            index: 0,
            last_seen: Vec::new(),
        }
    }
}

/// Why a chat message was refused. The text is a translation key shown to the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No signature while a profile key is needed.
    MissingProfileKey,
    /// The chain is broken.
    ChainBroken,
    /// The key expired.
    ExpiredProfileKey,
    /// The signature does not match.
    InvalidSignature,
    /// A message is older than the one before.
    OutOfOrder,
}

impl Refusal {
    /// The vanilla translation key.
    pub fn key(self) -> &'static str {
        match self {
            Self::MissingProfileKey => "chat.disabled.missingProfileKey",
            Self::ChainBroken => "chat.disabled.chain_broken",
            Self::ExpiredProfileKey => "chat.disabled.expiredProfileKey",
            Self::InvalidSignature => "chat.disabled.invalid_signature",
            Self::OutOfOrder => "chat.disabled.out_of_order_chat",
        }
    }

    /// The message for the player.
    pub fn component(self) -> Component {
        Component::translate(self.key(), vec![])
    }
}

struct Tracked {
    sig: Sig,
    pending: bool,
}

/// Messages sent to a player that the player has to acknowledge.
struct Validator {
    tracked: VecDeque<Option<Tracked>>,
    last_pending: Option<Sig>,
}

const LAST_SEEN: usize = 20;

fn sig_checksum(sig: &Sig) -> i32 {
    sig.iter().fold(1i32, |h, &b| {
        h.wrapping_mul(31).wrapping_add(b as i8 as i32)
    })
}

/// Checksum of a last seen list as the client computes it.
pub fn last_seen_checksum(entries: &[Sig]) -> i8 {
    let c = entries.iter().fold(1i32, |c, s| {
        c.wrapping_mul(31).wrapping_add(sig_checksum(s))
    });
    let b = c as i8;
    if b == 0 { 1 } else { b }
}

impl Validator {
    fn new() -> Self {
        Self {
            tracked: (0..LAST_SEEN).map(|_| None).collect(),
            last_pending: None,
        }
    }

    fn add_pending(&mut self, sig: Sig) {
        if self.last_pending.as_ref() != Some(&sig) {
            self.tracked.push_back(Some(Tracked { sig, pending: true }));
            self.last_pending = Some(sig);
        }
    }

    fn apply_offset(&mut self, offset: i32) -> Result<(), String> {
        let max = self.tracked.len() - LAST_SEEN;
        if offset < 0 || offset as usize > max {
            return Err(format!(
                "Advanced last seen window by {offset} messages, but expected at most {max}"
            ));
        }
        self.tracked.drain(..offset as usize);
        Ok(())
    }

    fn apply_update(&mut self, u: &LastSeenUpdate) -> Result<Vec<Sig>, String> {
        self.apply_offset(u.offset)?;
        let mut seen = Vec::new();
        for i in 0..LAST_SEEN {
            let ack = u.acknowledged >> i & 1 == 1;
            let slot = &mut self.tracked[i];
            if ack {
                let Some(t) = slot else {
                    return Err(format!(
                        "Last seen update acknowledged unknown or previously ignored message at index {i}"
                    ));
                };
                t.pending = false;
                seen.push(t.sig);
            } else {
                if slot.as_ref().is_some_and(|t| !t.pending) {
                    return Err(format!(
                        "Last seen update ignored previously acknowledged message at index {i}"
                    ));
                }
                *slot = None;
            }
        }
        if u.checksum != 0 && u.checksum != last_seen_checksum(&seen) {
            return Err(
                "Checksum mismatch on last seen update: the client and server must have desynced"
                    .into(),
            );
        }
        Ok(seen)
    }
}

/// Signatures the client already knows.
struct SigCache {
    entries: Vec<Option<Sig>>,
}

impl SigCache {
    fn new() -> Self {
        Self {
            entries: vec![None; 128],
        }
    }

    fn pack(&self, sig: &Sig) -> Option<usize> {
        self.entries.iter().position(|e| e.as_ref() == Some(sig))
    }

    fn push(&mut self, last_seen: &[Sig], sig: Option<&Sig>) {
        let mut queue: VecDeque<Sig> = last_seen.iter().copied().collect();
        if let Some(s) = sig {
            queue.push_back(*s);
        }
        let fresh: HashSet<Sig> = queue.iter().copied().collect();
        for i in 0..self.entries.len() {
            if queue.is_empty() {
                break;
            }
            let old = self.entries[i].take();
            self.entries[i] = queue.pop_back();
            if let Some(e) = old
                && !fresh.contains(&e)
            {
                queue.push_front(e);
            }
        }
    }

    fn pack_sig(&self, sig: &Sig) -> PackedSignature {
        match self.pack(sig) {
            Some(i) => PackedSignature::Cached(i as i32),
            None => PackedSignature::Full(Box::new(MessageSignature(*sig))),
        }
    }
}

struct Session {
    data: SessionData,
    key: PublicKey,
}

/// All chat state of one connection.
pub struct ChatState {
    profile: Uuid,
    session: Option<Session>,
    forwarded: Option<crate::proxy::ForwardedKey>,
    next_index: Option<i32>,
    last_ts: i64,
    validator: Validator,
    cache: SigCache,
    next_global: i32,
    verified: VecDeque<Verified>,
    chat_spam: (f64, Option<std::time::Instant>),
    command_spam: (f64, Option<std::time::Instant>),
    /// Signed arguments of the last command unpacked.
    unpacked: Vec<(String, Verified)>,
    /// Signed commands waiting to run, with their verified arguments by name.
    commands: VecDeque<(String, Vec<(String, Verified)>)>,
}

/// Why a signed command was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandRefusal {
    /// A chat chain problem.
    Chat(Refusal),
    /// The argument signatures do not match the command.
    Signature,
}

/// Result of a session update.
pub enum SessionChange {
    /// The same key as before.
    Unchanged,
    /// A new session was accepted.
    Accepted,
    /// The player must be kicked for this translation key.
    Kick(&'static str),
}

impl ChatState {
    /// Fresh state for a player.
    pub fn new(profile: Uuid) -> Self {
        Self {
            profile,
            session: None,
            forwarded: None,
            next_index: None,
            last_ts: 0,
            validator: Validator::new(),
            cache: SigCache::new(),
            next_global: 0,
            verified: VecDeque::new(),
            chat_spam: (0.0, None),
            command_spam: (0.0, None),
            unpacked: Vec::new(),
            commands: VecDeque::new(),
        }
    }

    /// The accepted session, if any.
    pub fn session(&self) -> Option<&SessionData> {
        self.session.as_ref().map(|s| &s.data)
    }

    /// Remembers the chat key a trusted proxy forwarded.
    pub fn set_forwarded_key(&mut self, key: crate::proxy::ForwardedKey) {
        self.forwarded = Some(key);
    }

    /// The chat key the proxy forwarded, if any.
    pub fn forwarded_key(&self) -> Option<&crate::proxy::ForwardedKey> {
        self.forwarded.as_ref()
    }

    /// Handles a session update after checking the key against the services keys.
    pub fn update_session(&mut self, data: SessionData, services: &[PublicKey]) -> SessionChange {
        if let Some(old) = &self.session {
            if old.data == data {
                return SessionChange::Unchanged;
            }
            if data.expires_at < old.data.expires_at {
                return SessionChange::Kick("multiplayer.disconnect.expired_public_key");
            }
        }
        // The forwarded key is checked for the account the proxy named, which may differ.
        let holder = match &self.forwarded {
            Some(f)
                if !f.legacy
                    && f.key == data.key
                    && f.expires_at == data.expires_at
                    && f.signature == data.key_signature =>
            {
                f.holder
            }
            _ => self.profile,
        };
        if !key_signed_for(
            services,
            holder,
            data.expires_at,
            &data.key,
            &data.key_signature,
        ) {
            return SessionChange::Kick("multiplayer.disconnect.invalid_public_key_signature");
        }
        let Ok(key) = PublicKey::from_public_key_der(&data.key) else {
            return SessionChange::Kick("multiplayer.disconnect.invalid_public_key_signature");
        };
        self.session = Some(Session { data, key });
        self.next_index = Some(0);
        self.last_ts = 0;
        SessionChange::Accepted
    }

    /// Applies a client acknowledgement offset.
    pub fn apply_offset(&mut self, offset: i32) -> Result<(), String> {
        self.validator.apply_offset(offset)
    }

    /// Applies a last seen update and returns the messages the sender has seen.
    pub fn apply_update(&mut self, u: &LastSeenUpdate) -> Result<Vec<Sig>, String> {
        self.validator.apply_update(u)
    }

    fn advance(&mut self) {
        self.next_index = self.next_index.and_then(|i| i.checked_add(1));
    }

    /// Checks one signed body against the chain.
    pub fn unpack(
        &mut self,
        content: &str,
        timestamp: i64,
        salt: i64,
        signature: Option<&Sig>,
        last_seen: &[Sig],
        now_ms: i64,
    ) -> Result<Verified, Refusal> {
        let Some(session) = &self.session else {
            return Err(Refusal::MissingProfileKey);
        };
        let Some(sig) = signature else {
            return Err(Refusal::MissingProfileKey);
        };
        if session.data.expires_at < now_ms {
            return Err(Refusal::ExpiredProfileKey);
        }
        let Some(index) = self.next_index else {
            return Err(Refusal::ChainBroken);
        };
        if timestamp < self.last_ts {
            self.next_index = None;
            return Err(Refusal::OutOfOrder);
        }
        self.last_ts = timestamp;
        let mut data = Vec::with_capacity(96 + content.len() + last_seen.len() * 256);
        data.extend_from_slice(&1i32.to_be_bytes());
        data.extend_from_slice(self.profile.as_bytes());
        data.extend_from_slice(session.data.id.as_bytes());
        data.extend_from_slice(&index.to_be_bytes());
        data.extend_from_slice(&salt.to_be_bytes());
        data.extend_from_slice(&timestamp.div_euclid(1000).to_be_bytes());
        data.extend_from_slice(&(content.len() as i32).to_be_bytes());
        data.extend_from_slice(content.as_bytes());
        data.extend_from_slice(&(last_seen.len() as i32).to_be_bytes());
        for s in last_seen {
            data.extend_from_slice(s);
        }
        if !verify_sha256(&session.key, &data, sig) {
            self.next_index = None;
            return Err(Refusal::InvalidSignature);
        }
        self.advance();
        Ok(Verified {
            content: content.to_owned(),
            timestamp,
            salt,
            signature: Some(Box::new(*sig)),
            index,
            last_seen: last_seen.to_vec(),
        })
    }

    /// Checks the argument signatures of a signed command.
    pub fn unpack_command(
        &mut self,
        signable: &[(String, String)],
        sigs: &[(String, Sig)],
        stamp: SignedStamp,
        enforce: bool,
        now_ms: i64,
    ) -> Result<(), CommandRefusal> {
        self.unpacked.clear();
        if self.session.is_none() {
            return if enforce && !signable.is_empty() {
                Err(CommandRefusal::Chat(Refusal::MissingProfileKey))
            } else {
                Ok(())
            };
        }
        if sigs.is_empty() {
            return if signable.is_empty() {
                Ok(())
            } else {
                Err(CommandRefusal::Chat(Refusal::MissingProfileKey))
            };
        }
        let mut got = HashSet::new();
        for (name, sig) in sigs {
            let Some((_, value)) = signable.iter().find(|(n, _)| n == name) else {
                self.next_index = None;
                return Err(CommandRefusal::Signature);
            };
            let v = self
                .unpack(
                    value,
                    stamp.timestamp,
                    stamp.salt,
                    Some(sig),
                    stamp.last_seen,
                    now_ms,
                )
                .map_err(CommandRefusal::Chat)?;
            self.unpacked.push((name.clone(), v));
            got.insert(name.as_str());
        }
        if signable.iter().any(|(n, _)| !got.contains(n.as_str())) {
            return Err(CommandRefusal::Signature);
        }
        Ok(())
    }

    /// Keeps the signed arguments of the command just unpacked until the command runs.
    pub fn keep_command(&mut self, command: &str) {
        let args = std::mem::take(&mut self.unpacked);
        if args.is_empty() {
            return;
        }
        // A client that floods commands loses the oldest signatures, the commands still run.
        if self.commands.len() >= 16 {
            self.commands.pop_front();
        }
        self.commands.push_back((command.to_owned(), args));
    }

    /// Drops the signed arguments of commands queued before this one, which already ran.
    pub fn begin_command(&mut self, command: &str) {
        while self
            .commands
            .front()
            .is_some_and(|(c, _)| c != command && self.commands.iter().any(|(o, _)| o == command))
        {
            self.commands.pop_front();
        }
    }

    /// Takes the verified argument of a queued command with this name and text.
    pub fn command_argument(&mut self, name: &str, content: &str) -> Option<Verified> {
        let (at, i) = self
            .commands
            .iter()
            .enumerate()
            .find_map(|(at, (_, args))| {
                args.iter()
                    .position(|(n, v)| n == name && v.content == content)
                    .map(|i| (at, i))
            })?;
        let args = &mut self.commands[at].1;
        let (_, v) = args.remove(i);
        if args.is_empty() {
            self.commands.remove(at);
        }
        Some(v)
    }

    /// Counts a chat line or command for the spam kick. True when the limit is passed.
    pub fn spam(&mut self, command: bool, now: std::time::Instant, seconds: u32) -> bool {
        let t = if command {
            &mut self.command_spam
        } else {
            &mut self.chat_spam
        };
        // Vanilla adds 20 per message and removes one per tick.
        if let Some(last) = t.1 {
            t.0 = (t.0 - now.duration_since(last).as_secs_f64() * 20.0).max(0.0);
        }
        t.1 = Some(now);
        t.0 += 20.0;
        seconds > 0 && t.0 >= f64::from(seconds) * 20.0
    }

    /// Queues a validated message for the game thread.
    pub fn push_verified(&mut self, v: Verified) {
        self.verified.push_back(v);
    }

    /// Takes the validated message that belongs to this chat line, if there is one.
    pub fn take_verified(&mut self, content: &str) -> Option<Verified> {
        if self.verified.front().is_some_and(|v| v.content == content) {
            self.verified.pop_front()
        } else {
            None
        }
    }

    /// Encodes the chat packet for this player and tracks it. The flag tells that too many are pending.
    pub fn outgoing(
        &mut self,
        v: &Verified,
        shared: &SharedChat,
        unsigned_content: &Option<Component>,
        mask: &ChatFilterMask,
    ) -> (Vec<u8>, bool) {
        let mut packet = Vec::with_capacity(shared.start.len() + shared.chat_type.len() + 32);
        write_varint(&mut packet, PlayerChat::ID);
        write_varint(&mut packet, self.next_global);
        packet.extend_from_slice(&shared.start);
        let last_seen = v.last_seen.iter().map(|s| self.cache.pack_sig(s));
        PackedLastSeen(last_seen.collect()).encode(&mut packet);
        unsigned_content.encode(&mut packet);
        mask.encode(&mut packet);
        packet.extend_from_slice(&shared.chat_type);
        self.next_global = self.next_global.wrapping_add(1);
        let mut too_many = false;
        if let Some(sig) = &v.signature {
            self.cache.push(&v.last_seen, Some(sig));
            self.validator.add_pending(**sig);
            too_many = self.validator.tracked.len() > 4096;
        }
        (packet, too_many)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsa::PrivateKey;
    use rsa::pkcs8::EncodePublicKey;

    #[test]
    fn chat_bytes_match_the_whole_packet() {
        use magnetite_protocol::packets::play::PackedMessageBody;
        use magnetite_protocol::types::Holder;
        let signed = Verified {
            content: "hello".into(),
            timestamp: 12,
            salt: -7,
            signature: Some(Box::new([5; 256])),
            index: 4,
            last_seen: vec![[3; 256], [4; 256]],
        };
        let plain = Verified {
            signature: None,
            last_seen: Vec::new(),
            ..signed.clone()
        };
        let sender = Uuid::from_u128(9);
        let chat_type = BoundChatType {
            chat_type: Holder::Reference(2),
            name: Component::text("Ann"),
            target_name: Some(Component::text("Bob")),
        };
        let mut st = ChatState::new(Uuid::from_u128(1));
        let shown = Some(Component::text("hidden"));
        // The second signed message refers to signatures the first one taught the client.
        for (global_index, v, unsigned_content, filter_mask) in [
            (0, &signed, None, ChatFilterMask::PassThrough),
            (1, &signed, shown, ChatFilterMask::FullyFiltered),
            (2, &plain, None, ChatFilterMask::PassThrough),
        ] {
            let packet = PlayerChat {
                global_index,
                sender,
                index: v.index,
                signature: v.signature.as_ref().map(|s| MessageSignature(**s)),
                body: PackedMessageBody {
                    content: v.content.clone(),
                    timestamp: v.timestamp,
                    salt: v.salt,
                    last_seen: PackedLastSeen(
                        v.last_seen.iter().map(|s| st.cache.pack_sig(s)).collect(),
                    ),
                },
                unsigned_content,
                filter_mask,
                chat_type: chat_type.clone(),
            };
            let shared = SharedChat::new(v, sender, &chat_type);
            let (bytes, _) = st.outgoing(v, &shared, &packet.unsigned_content, &packet.filter_mask);
            assert_eq!(bytes, packet.to_bytes());
        }
        assert!(matches!(
            st.cache.pack_sig(&[5; 256]),
            PackedSignature::Cached(_)
        ));
    }

    fn sign(key: &PrivateKey, data: &[u8], sha1: bool) -> Vec<u8> {
        let scheme = Pkcs1v15Sign {
            hash_len: Some(if sha1 { 20 } else { 32 }),
            prefix: if sha1 {
                SHA1_PREFIX.to_vec()
            } else {
                SHA256_PREFIX.to_vec()
            }
            .into_boxed_slice(),
        };
        let digest = if sha1 {
            Sha1::digest(data).to_vec()
        } else {
            Sha256::digest(data).to_vec()
        };
        key.sign(scheme, &digest).unwrap()
    }

    fn player_session(services: &PrivateKey, profile: Uuid) -> (PrivateKey, SessionData) {
        let mut rng = rand::rng();
        let key = PrivateKey::new(&mut rng, 2048).unwrap();
        let der = PublicKey::from(&key)
            .to_public_key_der()
            .unwrap()
            .as_bytes()
            .to_vec();
        let expires_at = 4_000_000_000_000i64;
        let mut payload = profile.as_bytes().to_vec();
        payload.extend_from_slice(&expires_at.to_be_bytes());
        payload.extend_from_slice(&der);
        let key_signature = sign(services, &payload, true);
        let data = SessionData {
            id: Uuid::new_v4(),
            expires_at,
            key: der,
            key_signature,
        };
        (key, data)
    }

    fn message_bytes(
        profile: Uuid,
        session: Uuid,
        index: i32,
        text: &str,
        ts: i64,
        salt: i64,
        seen: &[Sig],
    ) -> Vec<u8> {
        let mut d = 1i32.to_be_bytes().to_vec();
        d.extend_from_slice(profile.as_bytes());
        d.extend_from_slice(session.as_bytes());
        d.extend_from_slice(&index.to_be_bytes());
        d.extend_from_slice(&salt.to_be_bytes());
        d.extend_from_slice(&(ts / 1000).to_be_bytes());
        d.extend_from_slice(&(text.len() as i32).to_be_bytes());
        d.extend_from_slice(text.as_bytes());
        d.extend_from_slice(&(seen.len() as i32).to_be_bytes());
        for s in seen {
            d.extend_from_slice(s);
        }
        d
    }

    #[test]
    fn session_and_chain() {
        let mut rng = rand::rng();
        let services = PrivateKey::new(&mut rng, 1024).unwrap();
        let services_pub = vec![PublicKey::from(&services)];
        let profile = Uuid::new_v4();
        let (key, data) = player_session(&services, profile);
        let mut st = ChatState::new(profile);
        assert!(matches!(
            st.update_session(data.clone(), &services_pub),
            SessionChange::Accepted
        ));
        assert!(matches!(
            st.update_session(data.clone(), &services_pub),
            SessionChange::Unchanged
        ));

        // A session signed by another key is refused.
        let other = PrivateKey::new(&mut rng, 1024).unwrap();
        let mut bad = ChatState::new(profile);
        let (_, d2) = player_session(&other, profile);
        assert!(matches!(
            bad.update_session(d2, &services_pub),
            SessionChange::Kick(_)
        ));

        let now = 1_700_000_000_000i64;
        let mut sigs = Vec::new();
        for (i, text) in ["hello", "second"].iter().enumerate() {
            let bytes = message_bytes(profile, data.id, i as i32, text, now + i as i64, 7, &[]);
            let s: Sig = sign(&key, &bytes, false).try_into().unwrap();
            let v = st
                .unpack(text, now + i as i64, 7, Some(&s), &[], now)
                .unwrap();
            assert_eq!(v.index, i as i32);
            sigs.push(s);
        }
        // Replaying the first signature fails and breaks the chain.
        assert_eq!(
            st.unpack("hello", now + 5, 7, Some(&sigs[0]), &[], now)
                .unwrap_err(),
            Refusal::InvalidSignature
        );
        assert_eq!(
            st.unpack("again", now + 6, 7, Some(&sigs[1]), &[], now)
                .unwrap_err(),
            Refusal::ChainBroken
        );
    }

    #[test]
    fn forwarded_key_names_its_account() {
        let mut rng = rand::rng();
        let services = PrivateKey::new(&mut rng, 1024).unwrap();
        let services_pub = vec![PublicKey::from(&services)];
        let (player, holder) = (Uuid::new_v4(), Uuid::new_v4());
        let (_, data) = player_session(&services, holder);
        let mut plain = ChatState::new(player);
        assert!(matches!(
            plain.update_session(data.clone(), &services_pub),
            SessionChange::Kick(_)
        ));
        let forwarded = crate::proxy::ForwardedKey {
            expires_at: data.expires_at,
            key: data.key.clone(),
            signature: data.key_signature.clone(),
            holder,
            legacy: false,
        };
        assert!(key_signed_for(
            &services_pub,
            holder,
            data.expires_at,
            &data.key,
            &data.key_signature
        ));
        let mut st = ChatState::new(player);
        st.set_forwarded_key(forwarded.clone());
        assert!(matches!(
            st.update_session(data.clone(), &services_pub),
            SessionChange::Accepted
        ));
        // Version 2 keys use the old signing format and are not trusted.
        let mut legacy = ChatState::new(player);
        legacy.set_forwarded_key(crate::proxy::ForwardedKey {
            legacy: true,
            ..forwarded
        });
        assert!(matches!(
            legacy.update_session(data, &services_pub),
            SessionChange::Kick(_)
        ));
    }

    #[test]
    fn signed_command_arguments() {
        let mut rng = rand::rng();
        let services = PrivateKey::new(&mut rng, 1024).unwrap();
        let services_pub = vec![PublicKey::from(&services)];
        let profile = Uuid::new_v4();
        let (key, data) = player_session(&services, profile);
        let mut st = ChatState::new(profile);
        assert!(matches!(
            st.update_session(data.clone(), &services_pub),
            SessionChange::Accepted
        ));
        let now = 1_700_000_000_000i64;
        let signable = vec![("message".to_owned(), "hi all".to_owned())];
        let bytes = message_bytes(profile, data.id, 0, "hi all", now, 5, &[]);
        let sig: Sig = sign(&key, &bytes, false).try_into().unwrap();
        let sigs = vec![("message".to_owned(), sig)];
        assert!(
            st.unpack_command(
                &signable,
                &sigs,
                SignedStamp {
                    timestamp: now,
                    salt: 5,
                    last_seen: &[]
                },
                true,
                now
            )
            .is_ok()
        );
        // The chain moved on, so a chat line with index one verifies.
        let bytes = message_bytes(profile, data.id, 1, "next", now + 1, 6, &[]);
        let sig: Sig = sign(&key, &bytes, false).try_into().unwrap();
        assert!(st.unpack("next", now + 1, 6, Some(&sig), &[], now).is_ok());
        // An argument the command does not have breaks the chain.
        let wrong = vec![("other".to_owned(), sig)];
        assert_eq!(
            st.unpack_command(
                &signable,
                &wrong,
                SignedStamp {
                    timestamp: now + 2,
                    salt: 5,
                    last_seen: &[]
                },
                true,
                now
            ),
            Err(CommandRefusal::Signature)
        );
        assert_eq!(
            st.unpack("again", now + 3, 6, Some(&sig), &[], now)
                .unwrap_err(),
            Refusal::ChainBroken
        );
        // Without a session only enforcement refuses signable commands.
        let mut bare = ChatState::new(profile);
        assert_eq!(
            bare.unpack_command(
                &signable,
                &[],
                SignedStamp {
                    timestamp: now,
                    salt: 0,
                    last_seen: &[]
                },
                true,
                now
            ),
            Err(CommandRefusal::Chat(Refusal::MissingProfileKey))
        );
        assert!(
            bare.unpack_command(
                &signable,
                &[],
                SignedStamp {
                    timestamp: now,
                    salt: 0,
                    last_seen: &[]
                },
                false,
                now
            )
            .is_ok()
        );
        assert!(
            bare.unpack_command(
                &[],
                &[],
                SignedStamp {
                    timestamp: now,
                    salt: 0,
                    last_seen: &[]
                },
                true,
                now
            )
            .is_ok()
        );
    }

    #[test]
    fn spam_throttle_matches_vanilla() {
        let mut st = ChatState::new(Uuid::new_v4());
        let t0 = std::time::Instant::now();
        // Ten messages at once reach 200 with a ten second threshold.
        for _ in 0..9 {
            assert!(!st.spam(false, t0, 10));
        }
        assert!(st.spam(false, t0, 10));
        // Two seconds later 40 points have decayed, so one message is fine again.
        let later = t0 + std::time::Duration::from_secs(2);
        assert!(!st.spam(false, later, 10));
        // Commands count separately and zero disables the check.
        assert!(!st.spam(true, t0, 10));
        assert!(!st.spam(false, t0, 0));
    }

    #[test]
    fn unsigned_and_expired_are_refused() {
        let mut st = ChatState::new(Uuid::new_v4());
        assert_eq!(
            st.unpack("hi", 1, 0, None, &[], 5).unwrap_err(),
            Refusal::MissingProfileKey
        );
    }

    #[test]
    fn last_seen_window() {
        let mut v = Validator::new();
        let a: Sig = [1; 256];
        let b: Sig = [2; 256];
        v.add_pending(a);
        v.add_pending(a);
        v.add_pending(b);
        assert_eq!(v.tracked.len(), 22);
        // The window shifts by two, then acknowledges the last two of twenty.
        let update = LastSeenUpdate {
            offset: 2,
            acknowledged: 0b11 << 18,
            checksum: last_seen_checksum(&[a, b]),
        };
        let seen = v.apply_update(&update).unwrap();
        assert_eq!(seen, vec![a, b]);
        // Ignoring an acknowledged message is an error.
        let again = LastSeenUpdate {
            offset: 0,
            acknowledged: 0,
            checksum: 0,
        };
        assert!(v.apply_update(&again).is_err());
        assert!(v.apply_offset(99).is_err());
        // A wrong checksum is an error.
        let mut w = Validator::new();
        w.add_pending(a);
        let bad = LastSeenUpdate {
            offset: 1,
            acknowledged: 1 << 19,
            checksum: last_seen_checksum(&[a]).wrapping_add(1),
        };
        assert!(w.apply_update(&bad).is_err());
    }

    #[test]
    fn cache_packs_known_signatures() {
        let mut c = SigCache::new();
        let a: Sig = [1; 256];
        let b: Sig = [2; 256];
        assert!(c.pack(&a).is_none());
        c.push(&[a], Some(&b));
        assert!(c.pack(&a).is_some() && c.pack(&b).is_some());
        assert!(matches!(c.pack_sig(&[9; 256]), PackedSignature::Full(_)));
    }

    #[test]
    fn service_key_json() {
        let mut rng = rand::rng();
        let key = PrivateKey::new(&mut rng, 2048).unwrap();
        let der = PublicKey::from(&key).to_public_key_der().unwrap();
        use base64::Engine;
        let b64 = base64::engine::general_purpose::STANDARD.encode(der.as_bytes());
        let json = format!(
            r#"{{"profilePropertyKeys":[],"playerCertificateKeys":[{{"publicKey":"{b64}"}}]}}"#
        );
        assert_eq!(parse_service_keys(&json).unwrap().len(), 1);
    }
}
