// Downloads of public files such as libraries from Mojang's library server, checked by SHA1.

use anyhow::{Result, bail};
use sha1::{Digest, Sha1};
use std::time::Duration;

/// Lower case hex SHA1 of some bytes, the form version manifests list.
pub fn sha1_hex(data: &[u8]) -> String {
    Sha1::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Downloads a file whole. A status other than 200 is an error.
pub async fn download(url: &str, timeout: Duration) -> Result<Vec<u8>> {
    let http = reqwest::Client::builder()
        .user_agent("magnetite")
        .connect_timeout(timeout)
        .timeout(timeout)
        .build()?;
    let resp = http.get(url).send().await?;
    let status = resp.status();
    if status != reqwest::StatusCode::OK {
        bail!("{url} answered with status {status}");
    }
    Ok(resp.bytes().await?.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_matches_known_values() {
        assert_eq!(sha1_hex(b""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }
}
