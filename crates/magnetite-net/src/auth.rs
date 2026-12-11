use anyhow::{Context, Result, bail};
use magnetite_protocol::types::{GameProfile, Property};
use md5::{Digest as _, Md5};
use num_bigint::BigInt;
use rsa::pkcs8::EncodePublicKey;
use rsa::{Pkcs1v15Encrypt, RsaPrivateKey, RsaPublicKey};
use serde::Deserialize;
use sha1::Sha1;
use uuid::Uuid;

/// Server RSA key pair used for the login handshake.
pub struct Keys {
    private: RsaPrivateKey,
    /// Public key in DER form.
    pub public_der: Vec<u8>,
}

impl Keys {
    /// Generates a 1024 bit key pair like vanilla.
    pub fn generate() -> Result<Self> {
        let private = RsaPrivateKey::new(&mut rand::thread_rng(), 1024)?;
        let public_der = RsaPublicKey::from(&private)
            .to_public_key_der()?
            .as_bytes()
            .to_vec();
        Ok(Self {
            private,
            public_der,
        })
    }

    /// Decrypts a client payload.
    pub fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>> {
        Ok(self.private.decrypt(Pkcs1v15Encrypt, data)?)
    }
}

/// Hash sent to the session server, in Java signed hex form.
pub fn server_hash(server_id: &str, secret: &[u8], public_der: &[u8]) -> String {
    let mut h = Sha1::new();
    h.update(server_id.as_bytes());
    h.update(secret);
    h.update(public_der);
    BigInt::from_signed_bytes_be(&h.finalize()).to_str_radix(16)
}

/// Offline UUID, the same as Java nameUUIDFromBytes.
pub fn offline_uuid(name: &str) -> Uuid {
    name_uuid(format!("OfflinePlayer:{name}").as_bytes())
}

/// Java UUID.nameUUIDFromBytes, a version 3 UUID of the MD5 of the bytes.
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
pub async fn has_joined(
    http: &reqwest::Client,
    name: &str,
    hash: &str,
    ip: Option<&str>,
) -> Result<Option<GameProfile>> {
    let url = "https://sessionserver.mojang.com/session/minecraft/hasJoined";
    let mut query = vec![("username", name), ("serverId", hash)];
    if let Some(ip) = ip {
        query.push(("ip", ip));
    }
    let resp = http.get(url).query(&query).send().await?;
    let status = resp.status();
    // Like authlib, no content or a client error means not joined, anything else is an outage.
    if status == reqwest::StatusCode::NO_CONTENT || status.is_client_error() {
        return Ok(None);
    }
    if status != reqwest::StatusCode::OK {
        bail!("session server answered with status {status}");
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_hashes() {
        // Reference values published on the protocol wiki.
        let h = |s: &str| {
            let mut d = Sha1::new();
            d.update(s.as_bytes());
            BigInt::from_signed_bytes_be(&d.finalize()).to_str_radix(16)
        };
        assert_eq!(h("Notch"), "4ed1f46bbe04bc756bcb17c0c7ce3e4632f06a48");
        assert_eq!(h("jeb_"), "-7c9d5b0044c130109a5d7b5fb5c317c02b4e28c1");
        assert_eq!(h("simon"), "88e16a1019277b15d58faf0541e11910eb756f6");
    }

    #[test]
    fn offline() {
        assert_eq!(
            offline_uuid("Notch").to_string(),
            "b50ad385-829d-3141-a216-7e7d7539ba7f"
        );
    }
}
