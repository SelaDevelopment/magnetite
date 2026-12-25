use crate::Claim;
use crate::proxy::hmac_sha256;
use anyhow::{Context, Result, bail};
use magnetite_protocol::crypto::{StreamKey, parse_x509_x25519, x509_x25519};
use magnetite_protocol::types::{GameProfile, Property};
use md5::{Digest as _, Md5};
use rand::{Rng as _, RngExt as _};
use reqwest::StatusCode;
use serde::Deserialize;
use uuid::Uuid;
use x25519_dalek::{PublicKey, StaticSecret};

/// Name of the server side of the key exchange.
pub const SERVER_NAME: &str = "server";

// Salt vanilla mixes into every derived key after the per connection salt.
const KEY_SALT: [i64; 3] = [
    3_195_254_534_265_565_831,
    8_302_438_179_253_405_948,
    6_794_457_759_077_931_664,
];

// Byte vanilla puts between the fields of a digest.
const SEPARATOR: u8 = b'+';

/// The server half of the key exchange of one online mode login.
pub struct KeyExchange {
    secret: StaticSecret,
    /// X.509 encoded X25519 public key sent to the client.
    pub public_key: Vec<u8>,
    /// Per connection salt.
    pub salt: i64,
}

impl Default for KeyExchange {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyExchange {
    /// A fresh key pair and salt.
    pub fn new() -> Self {
        let mut rng = rand::rng();
        let mut bytes = [0u8; 32];
        rng.fill_bytes(&mut bytes);
        Self::from_secret(bytes, rng.random())
    }

    // The exchange of a known private key and salt.
    fn from_secret(bytes: [u8; 32], salt: i64) -> Self {
        let secret = StaticSecret::from(bytes);
        let public_key = x509_x25519(PublicKey::from(&secret).as_bytes());
        Self {
            secret,
            public_key,
            salt,
        }
    }

    /// Derives the keys of a session.
    pub fn session(
        &self,
        client_key: &[u8],
        client_name: &str,
        protocol: i32,
        authenticate: bool,
    ) -> Option<SessionKeys> {
        let peer = parse_x509_x25519(client_key)?;
        let shared = self.secret.diffie_hellman(&PublicKey::from(peer));
        if !shared.was_contributory() {
            return None;
        }
        let client = (client_name, &x509_x25519(&peer)[..]);
        let server_key = &self.public_key;
        let shared = shared.as_bytes();
        Some(derive(
            shared,
            self.salt,
            server_key,
            client,
            protocol,
            authenticate,
        ))
    }
}

// The keys behind a shared secret. The client goes in with its name and its key.
fn derive(
    shared: &[u8; 32],
    salt: i64,
    server_key: &[u8],
    (client_name, client_key): (&str, &[u8]),
    protocol: i32,
    authenticate: bool,
) -> SessionKeys {
    let mut mixed = salt.to_be_bytes().to_vec();
    for part in KEY_SALT {
        mixed.extend_from_slice(&part.to_be_bytes());
    }
    let prk = hmac_sha256(&mixed, shared);
    let connection = format!("a={SERVER_NAME};b={client_name};protocol={protocol}");
    let names = format!("a={SERVER_NAME};b={client_name}");
    let server_to_client = expand(&prk, &format!("a_to_b;{connection}"));
    let client_to_server = expand(&prk, &format!("b_to_a;{connection}"));
    let auth_key = expand(&prk, &format!("authenticate;{names}"));
    let verify_key = expand(&prk, &format!("verify;{names}"));
    let mut info = Vec::with_capacity(160);
    info.extend_from_slice(&protocol.to_be_bytes());
    info.push(SEPARATOR);
    info.extend_from_slice(&salt.to_be_bytes());
    info.push(SEPARATOR);
    info.push(if authenticate { 1 } else { 2 });
    for (name, key) in [(SERVER_NAME, server_key), (client_name, client_key)] {
        info.push(SEPARATOR);
        info.extend_from_slice(name.as_bytes());
        info.push(SEPARATOR);
        info.extend_from_slice(key);
    }
    let integrity = hmac_sha256(&verify_key, &info);
    let mut both = server_key.to_vec();
    both.push(SEPARATOR);
    both.extend_from_slice(client_key);
    let auth = hmac_sha256(&auth_key, &both);
    let ivs = java_random_bytes::<32>(java_hash(&integrity));
    let half = |key: &[u8; 32], iv: &[u8]| StreamKey {
        key: key[..16].try_into().unwrap(),
        iv: iv.try_into().unwrap(),
    };
    SessionKeys {
        integrity,
        server_id: base32_hex(&auth[..25]),
        inbound: half(&client_to_server, &ivs[16..]),
        outbound: half(&server_to_client, &ivs[..16]),
    }
}

/// Keys both sides derive from a finished key exchange.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionKeys {
    /// Digest the client must send back to prove it derived the same keys.
    pub integrity: [u8; 32],
    /// Server id both sides give the session server.
    pub server_id: String,
    /// Key for what the client sends.
    pub inbound: StreamKey,
    /// Key for what the server sends.
    pub outbound: StreamKey,
}

// HKDF expand to at most one SHA-256 block.
fn expand(prk: &[u8; 32], info: &str) -> [u8; 32] {
    let mut data = info.as_bytes().to_vec();
    data.push(1);
    hmac_sha256(prk, &data)
}

// Java Arrays.hashCode of a byte array.
fn java_hash(bytes: &[u8]) -> i32 {
    bytes.iter().fold(1i32, |h, &b| {
        h.wrapping_mul(31).wrapping_add(i32::from(b as i8))
    })
}

// Bytes from java.util.Random seeded.
fn java_random_bytes<const N: usize>(seed: i32) -> [u8; N] {
    const MULTIPLIER: i64 = 0x5_DEEC_E66D;
    const MASK: i64 = (1 << 48) - 1;
    let mut state = (i64::from(seed) ^ MULTIPLIER) & MASK;
    let mut out = [0u8; N];
    for chunk in out.chunks_mut(4) {
        state = (state.wrapping_mul(MULTIPLIER).wrapping_add(0xB)) & MASK;
        let mut value = (state >> 16) as i32;
        for b in chunk {
            *b = value as u8;
            value >>= 8;
        }
    }
    out
}

// Base32 with the extended hex alphabet and no padding.
fn base32_hex(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHIJKLMNOPQRSTUV";
    let mut out = String::with_capacity(bytes.len() * 8 / 5);
    for group in bytes.chunks(5) {
        let mut padded = [0u8; 8];
        padded[3..3 + group.len()].copy_from_slice(group);
        let bits = u64::from_be_bytes(padded);
        for i in (0..8).rev() {
            out.push(ALPHABET[(bits >> (i * 5)) as usize & 31] as char);
        }
    }
    out
}

/// Offline UUID.
pub fn offline_uuid(name: &str) -> Uuid {
    name_uuid(format!("OfflinePlayer:{name}").as_bytes())
}

/// Java UUID.nameUUIDFromBytes.
pub fn name_uuid(bytes: &[u8]) -> Uuid {
    uuid::Builder::from_md5_bytes(Md5::digest(bytes).into()).into_uuid()
}

#[derive(Deserialize)]
struct MojangProfile {
    id: String,
    name: String,
    #[serde(default)]
    properties: Vec<MojangProperty>,
}

#[derive(Deserialize)]
struct MojangProperty {
    name: String,
    value: String,
    signature: Option<String>,
}

/// Asks the session server whether the player joined. None means the session is not valid.
pub(crate) async fn has_joined(
    http: &reqwest::Client,
    claim: &Claim,
) -> Result<Option<GameProfile>> {
    let url = "https://sessionserver.mojang.com/session/minecraft/hasJoined";
    let ip = claim.ip.map(|ip| ip.to_string());
    let mut query = vec![
        ("username", claim.name.as_str()),
        ("serverId", claim.digest.as_str()),
    ];
    if let Some(ip) = &ip {
        query.push(("ip", ip));
    }
    let resp = http.get(url).query(&query).send().await?;
    let status = resp.status();
    if !found(status)? {
        return Ok(None);
    }
    let p: MojangProfile = resp.json().await.context("bad session server reply")?;
    Ok(Some(GameProfile {
        id: Uuid::parse_str(&p.id)?,
        name: p.name,
        properties: p
            .properties
            .into_iter()
            .map(|x| Property {
                name: x.name,
                value: x.value,
                signature: x.signature,
            })
            .collect(),
    }))
}

// Whether the session server knows the login. A busy session server says nothing about it.
fn found(status: StatusCode) -> Result<bool> {
    match status {
        StatusCode::OK => Ok(true),
        StatusCode::NO_CONTENT => Ok(false),
        StatusCode::TOO_MANY_REQUESTS => bail!("the session server gets too many logins"),
        s if s.is_client_error() => Ok(false),
        s => bail!("session server answered with status {s}"),
    }
}

/// What a client answers to a key request and the keys it goes on with.
#[cfg(test)]
pub(crate) fn answer(server_key: &[u8], salt: i64, name: &str) -> (Vec<u8>, SessionKeys) {
    let secret = StaticSecret::from([9; 32]);
    let own = x509_x25519(PublicKey::from(&secret).as_bytes());
    let peer = PublicKey::from(parse_x509_x25519(server_key).unwrap());
    let shared = secret.diffie_hellman(&peer);
    let protocol = magnetite_data::version::PROTOCOL_VERSION;
    let keys = derive(
        shared.as_bytes(),
        salt,
        server_key,
        (name, &own),
        protocol,
        true,
    );
    (own, keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_session_server_does_not_make_a_session_invalid() {
        assert!(found(StatusCode::OK).unwrap());
        assert!(!found(StatusCode::NO_CONTENT).unwrap());
        assert!(!found(StatusCode::FORBIDDEN).unwrap());
        assert!(found(StatusCode::TOO_MANY_REQUESTS).is_err());
        assert!(found(StatusCode::SERVICE_UNAVAILABLE).is_err());
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    // Expected values come from the vanilla 26.4 SessionKeyExchange run on the same keys.
    #[test]
    fn keys_match_vanilla() {
        let server =
            KeyExchange::from_secret(std::array::from_fn(|i| i as u8 + 1), 0x0123_4567_89AB_CDEF);
        let client = StaticSecret::from(std::array::from_fn::<u8, 32, _>(|i| 0x80 + i as u8));
        let client_key = x509_x25519(PublicKey::from(&client).as_bytes());
        assert_eq!(
            hex(&server.public_key),
            "302a300506032b656e03210007a37cbc142093c8b755dc1b10e86cb426374ad16aa853ed0bdfc0b2b86d1c7c"
        );
        assert_eq!(
            hex(&client_key),
            "302a300506032b656e032100493e82fc74464a59268817623d2053c5eb8e2cc4a988b4fee179ec6b010d531d"
        );
        let keys = server.session(&client_key, "Notch", 778, true).unwrap();
        assert_eq!(
            hex(&keys.integrity),
            "b3c5d7f79fc04255bf56b5cc8a1ab883074a519a3f8efcb321a83e39321de168"
        );
        assert_eq!(keys.server_id, "QAPPIGMASCG3RG8UKSGETDUNUO68QKSD132SFS2A");
        assert_eq!(hex(&keys.outbound.key), "6e76b75b261dbcde09b9e20334b6bc2e");
        assert_eq!(hex(&keys.inbound.key), "88b0fe9b868f89855d19b05f717722ce");
        assert_eq!(hex(&keys.outbound.iv), "20b6ccf88f7776aa1e9d5de2d8dd8601");
        assert_eq!(hex(&keys.inbound.iv), "791ff902ea5c06d275790b959be15a13");
    }

    #[test]
    fn offline() {
        assert_eq!(
            offline_uuid("Notch").to_string(),
            "b50ad385-829d-3141-a216-7e7d7539ba7f"
        );
    }
}
