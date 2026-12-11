use anyhow::bail;
use magnetite_protocol::types::{GameProfile, Property};
use serde::Deserialize;
use std::time::Duration;
use uuid::Uuid;

/// The profile by name endpoint the services discovery names as getByName, as authlib uses it.
pub const PROFILE_BY_NAME_URL: &str = "https://api.mojang.com/users/profiles/minecraft/{name}";

/// The session server profile endpoint the services discovery names as getProfileById.
pub const PROFILE_BY_ID_URL: &str =
    "https://sessionserver.mojang.com/session/minecraft/profile/{profileId}";

/// Connect and read timeout of each request, like the authlib MinecraftClient.
const TIMEOUT: Duration = Duration::from_millis(5000);

#[derive(Deserialize)]
struct NameAndId {
    id: String,
    name: String,
}

#[derive(Deserialize)]
struct ProfileProperty {
    name: String,
    value: String,
    signature: Option<String>,
}

#[derive(Deserialize)]
struct PropertiesReply {
    id: String,
    name: String,
    #[serde(default)]
    properties: Vec<ProfileProperty>,
}

#[derive(Deserialize)]
struct ErrorReply {
    #[serde(rename = "errorMessage")]
    error_message: Option<String>,
}

/// Finds accounts by name and their signed properties like authlib, by unauthenticated GET.
#[derive(Clone)]
pub struct ProfileRepository {
    http: reqwest::Client,
    url: String,
    session_url: String,
}

impl ProfileRepository {
    /// The Mojang profile service.
    pub fn mojang() -> Self {
        Self::at(PROFILE_BY_NAME_URL)
    }

    /// A service at a URL whose name placeholder is filled in, for tests with a local responder.
    pub fn at(url: &str) -> Self {
        let http = reqwest::Client::builder()
            .user_agent("magnetite")
            .connect_timeout(TIMEOUT)
            .read_timeout(TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            url: url.to_owned(),
            session_url: PROFILE_BY_ID_URL.to_owned(),
        }
    }

    /// The same service with the session server at a URL with its profileId filled in, for tests.
    pub fn with_session(mut self, url: &str) -> Self {
        self.session_url = url.to_owned();
        self
    }

    /// The account of a UUID with signed properties, like fetchProfile. None if missing or failed.
    pub async fn fetch_profile(&self, id: Uuid) -> Option<GameProfile> {
        match self.fetch_by_id(id).await {
            Ok(found) => found,
            Err(e) => {
                tracing::warn!("Couldn't look up profile properties for {id}: {e:#}");
                None
            }
        }
    }

    async fn fetch_by_id(&self, id: Uuid) -> anyhow::Result<Option<GameProfile>> {
        let base = self
            .session_url
            .replace("{profileId}", &id.simple().to_string());
        // Signed properties, like concatenateURL with unsigned set to false.
        let join = if base.contains('?') { '&' } else { '?' };
        let url = format!("{base}{join}unsigned=false");
        let resp = self.http.get(&url).send().await?;
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            return Ok(None);
        }
        let body = resp.text().await?;
        if status.as_u16() >= 400 {
            let detail = serde_json::from_str::<ErrorReply>(&body)
                .ok()
                .and_then(|e| e.error_message)
                .unwrap_or_default();
            bail!("status {} from {url} {detail}", status.as_u16());
        }
        if body.is_empty() {
            tracing::debug!(
                "Couldn't fetch profile properties for {id} as the profile does not exist"
            );
            return Ok(None);
        }
        let found: PropertiesReply = serde_json::from_str(&body)?;
        Ok(Some(GameProfile {
            id: Uuid::parse_str(&found.id)?,
            name: found.name,
            properties: found
                .properties
                .into_iter()
                .map(|p| Property {
                    name: p.name,
                    value: p.value,
                    signature: p.signature,
                })
                .collect(),
        }))
    }

    /// The UUID and canonical name of an account by name. None when missing or failed, and logged.
    pub async fn find_profile_by_name(&self, name: &str) -> Option<(Uuid, String)> {
        match self.fetch(name).await {
            Ok(found) => found,
            Err(e) => {
                tracing::warn!("Couldn't find profile with name: {name}: {e:#}");
                None
            }
        }
    }

    async fn fetch(&self, name: &str) -> anyhow::Result<Option<(Uuid, String)>> {
        // Like normalizeName the name goes in lower case, put in as it is.
        let url = self.url.replace("{name}", &name.to_lowercase());
        let resp = self.http.get(&url).send().await?;
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            return Ok(None);
        }
        let body = resp.text().await?;
        if status.as_u16() >= 400 {
            let detail = serde_json::from_str::<ErrorReply>(&body)
                .ok()
                .and_then(|e| e.error_message)
                .unwrap_or_default();
            bail!("status {} from {url} {detail}", status.as_u16());
        }
        if body.is_empty() {
            return Ok(None);
        }
        let found: NameAndId = serde_json::from_str(&body)?;
        Ok(Some((Uuid::parse_str(&found.id)?, found.name)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    // A local responder that answers each request path with a canned status and body.
    async fn responder(answer: fn(&str) -> (u16, String)) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("address");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = listener.accept().await {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 1024];
                while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    match s.read(&mut chunk).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&chunk[..n]),
                    }
                }
                let head = String::from_utf8_lossy(&buf).to_string();
                let line = head.lines().next().unwrap_or("").to_owned();
                log.lock().expect("log").push(head.clone());
                let path = line.split(' ').nth(1).unwrap_or("").to_owned();
                let (code, body) = answer(&path);
                let reply = format!(
                    "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = s.write_all(reply.as_bytes()).await;
                let _ = s.shutdown().await;
            }
        });
        (
            format!("http://{addr}/users/profiles/minecraft/{{name}}"),
            seen,
        )
    }

    fn mojang_like(path: &str) -> (u16, String) {
        match path {
            "/users/profiles/minecraft/itsrishon" => (
                200,
                r#"{"id":"0f1e2d3c4b5a69788796a5b4c3d2e1f0","name":"ItsRishon"}"#.into(),
            ),
            "/users/profiles/minecraft/empty" => (204, String::new()),
            "/users/profiles/minecraft/broken" => (200, "{\"name\":\"x\"}".into()),
            "/users/profiles/minecraft/down" => (503, String::new()),
            "/session/minecraft/profile/0f1e2d3c4b5a69788796a5b4c3d2e1f0?unsigned=false" => (
                200,
                r#"{"id":"0f1e2d3c4b5a69788796a5b4c3d2e1f0","name":"ItsRishon","properties":[{"name":"textures","value":"dGV4","signature":"c2ln"}],"profileActions":[]}"#.into(),
            ),
            "/session/minecraft/profile/00000000000000000000000000000001?unsigned=false" => {
                (204, String::new())
            }
            p => (
                404,
                format!(r#"{{"path":"{p}","errorMessage":"Couldn't find any profile with name"}}"#),
            ),
        }
    }

    #[tokio::test]
    async fn answers_like_authlib() {
        let (url, seen) = responder(mojang_like).await;
        let repo = ProfileRepository::at(&url);
        let found = repo.find_profile_by_name("ItsRishon").await;
        assert_eq!(
            found,
            Some((
                Uuid::parse_str("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0").expect("uuid"),
                "ItsRishon".to_owned()
            ))
        );
        assert_eq!(repo.find_profile_by_name("Nobody").await, None);
        assert_eq!(repo.find_profile_by_name("empty").await, None);
        assert_eq!(repo.find_profile_by_name("broken").await, None);
        assert_eq!(repo.find_profile_by_name("down").await, None);
        let heads = seen.lock().expect("log").clone();
        assert_eq!(heads.len(), 5);
        // The name goes in lower case, as a plain GET with nothing about the server.
        assert!(heads[0].starts_with("GET /users/profiles/minecraft/itsrishon HTTP/1.1\r\n"));
        for h in &heads {
            let lower = h.to_ascii_lowercase();
            assert!(!lower.contains("authorization"));
            assert!(!lower.contains("content-length"));
            assert!(!lower.contains("cookie"));
        }
    }

    #[tokio::test]
    async fn fetches_signed_properties_like_the_session_service() {
        let (url, seen) = responder(mojang_like).await;
        let session = url.replace(
            "/users/profiles/minecraft/{name}",
            "/session/minecraft/profile/{profileId}",
        );
        let repo = ProfileRepository::at(&url).with_session(&session);
        let id = Uuid::parse_str("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0").expect("uuid");
        let found = repo.fetch_profile(id).await.expect("profile");
        assert_eq!((found.id, found.name.as_str()), (id, "ItsRishon"));
        assert_eq!(
            found.properties,
            [Property {
                name: "textures".into(),
                value: "dGV4".into(),
                signature: Some("c2ln".into()),
            }]
        );
        assert_eq!(repo.fetch_profile(Uuid::from_u128(1)).await, None);
        assert_eq!(repo.fetch_profile(Uuid::from_u128(2)).await, None);
        let heads = seen.lock().expect("log").clone();
        assert!(heads[0].starts_with(
            "GET /session/minecraft/profile/0f1e2d3c4b5a69788796a5b4c3d2e1f0?unsigned=false HTTP/1.1\r\n"
        ));
    }

    #[tokio::test]
    async fn an_unreachable_service_finds_nothing() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("address");
        drop(listener);
        let repo = ProfileRepository::at(&format!("http://{addr}/{{name}}"));
        assert_eq!(repo.find_profile_by_name("Notch").await, None);
    }
}
