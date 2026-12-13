use anyhow::{Context, Result, bail, ensure};
use magnetite_protocol::types::{ByteArray, GameProfile, Property};
use magnetite_protocol::{Decode, read_varint};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use uuid::Uuid;

/// Login plugin channel used by Velocity.
pub const VELOCITY_CHANNEL: &str = "velocity:player_info";
/// Newest Velocity forwarding version understood, the lazy session one.
pub const VELOCITY_MAX_VERSION: i32 = 4;
/// BungeeGuard stores its token in this property.
pub const BUNGEEGUARD_PROPERTY: &str = "bungeeguard-token";

/// Which proxy sits in front of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    /// No proxy, players connect directly.
    #[default]
    None,
    /// Velocity modern forwarding.
    Velocity,
    /// BungeeCord legacy forwarding.
    #[serde(alias = "bungee")]
    Bungeecord,
}

/// Proxy settings.
#[derive(Debug, Clone)]
pub struct ProxyConfig {
    /// Forwarding mode.
    pub mode: ProxyMode,
    /// Velocity shared secret.
    pub secret: Vec<u8>,
    /// Accepted BungeeGuard tokens, empty disables the check.
    pub bungeeguard_tokens: Vec<String>,
    /// Expect a HAProxy PROXY protocol header on every connection.
    pub haproxy: bool,
    /// Sources that may connect and send PROXY headers, loopback by default.
    pub haproxy_trusted: Vec<Cidr>,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            mode: ProxyMode::None,
            secret: Vec::new(),
            bungeeguard_tokens: Vec::new(),
            haproxy: false,
            haproxy_trusted: Cidr::loopback(),
        }
    }
}

impl ProxyConfig {
    /// True when this peer may send a PROXY header.
    pub fn trusts(&self, ip: IpAddr) -> bool {
        self.haproxy_trusted.iter().any(|c| c.contains(ip))
    }
}

/// An address or a CIDR range such as 10.0.0.0/8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cidr {
    addr: IpAddr,
    prefix: u8,
}

impl Cidr {
    /// The loopback ranges of IPv4 and IPv6.
    pub fn loopback() -> Vec<Cidr> {
        vec![
            Cidr {
                addr: Ipv4Addr::LOCALHOST.into(),
                prefix: 8,
            },
            Cidr {
                addr: Ipv6Addr::LOCALHOST.into(),
                prefix: 128,
            },
        ]
    }

    /// True when the address is inside the range. Mapped IPv4 addresses count as IPv4.
    pub fn contains(&self, ip: IpAddr) -> bool {
        let same = |diff: u128, width: u32| {
            diff.checked_shr(width - u32::from(self.prefix))
                .unwrap_or(0)
                == 0
        };
        match (self.addr, ip.to_canonical()) {
            (IpAddr::V4(net), IpAddr::V4(ip)) => {
                same(u128::from(u32::from(net) ^ u32::from(ip)), 32)
            }
            (IpAddr::V6(net), IpAddr::V6(ip)) => same(u128::from(net) ^ u128::from(ip), 128),
            _ => false,
        }
    }
}

impl std::str::FromStr for Cidr {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        let s = s.trim();
        let (addr, prefix) = match s.split_once('/') {
            Some((a, p)) => (a, Some(p)),
            None => (s, None),
        };
        let addr: IpAddr = addr
            .parse()
            .with_context(|| format!("bad address in {s:?}"))?;
        let max = if addr.is_ipv4() { 32 } else { 128 };
        let prefix = match prefix {
            Some(p) => p
                .parse::<u8>()
                .ok()
                .filter(|&n| n <= max)
                .with_context(|| format!("bad prefix length in {s:?}"))?,
            None => max,
        };
        Ok(Self { addr, prefix })
    }
}

/// Chat key data Velocity forwards for 1.19 to 1.19.2 clients.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForwardedKey {
    /// Expiry in epoch milliseconds.
    pub expires_at: i64,
    /// DER public key.
    pub key: Vec<u8>,
    /// Signature of the key by Mojang.
    pub signature: Vec<u8>,
    /// Account the key was issued to, the forwarded player unless the proxy names another.
    pub holder: Uuid,
    /// Version 2 data, signed in the 1.19 format that later servers cannot check.
    pub legacy: bool,
}

/// What a proxy told the server about the player.
#[derive(Debug, Clone)]
pub struct Forwarded {
    /// Real client address.
    pub ip: IpAddr,
    /// Player UUID, name and skin properties.
    pub profile: GameProfile,
    /// Chat key from forwarding versions 2 and 3.
    pub key: Option<ForwardedKey>,
}

/// HMAC with SHA 256.
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    inner.update(data);
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner.finalize());
    outer.finalize().into()
}

pub(crate) fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Checks the signature in front of a Velocity payload and returns the signed data.
pub fn verify_velocity<'a>(secret: &[u8], payload: &'a [u8]) -> Option<&'a [u8]> {
    if payload.len() < 32 {
        return None;
    }
    let (sig, data) = payload.split_at(32);
    ct_eq(sig, &hmac_sha256(secret, data)).then_some(data)
}

/// Parses verified Velocity data for forwarding versions 1 to 4.
pub fn parse_velocity(data: &[u8]) -> Result<Forwarded> {
    let mut r = data;
    let version = read_varint(&mut r)?;
    ensure!(
        (1..=VELOCITY_MAX_VERSION).contains(&version),
        "unsupported forwarding version {version}"
    );
    let ip: IpAddr = magnetite_protocol::read_string(&mut r, 45)?
        .parse()
        .context("bad forwarded address")?;
    let profile = GameProfile::decode(&mut r)?;
    // Versions 2 and 3 carry the player chat key, version 3 also the account it belongs to.
    let key = if version == 2 || version == 3 {
        let expires_at = i64::decode(&mut r)?;
        let key = ByteArray::decode(&mut r)?.0;
        let signature = ByteArray::decode(&mut r)?.0;
        let holder = if version == 3 && bool::decode(&mut r)? {
            Uuid::decode(&mut r)?
        } else {
            profile.id
        };
        Some(ForwardedKey {
            expires_at,
            key,
            signature,
            holder,
            legacy: version == 2,
        })
    } else {
        None
    };
    Ok(Forwarded { ip, profile, key })
}

#[derive(Deserialize)]
struct BungeeProperty {
    name: String,
    value: String,
    #[serde(default)]
    signature: Option<String>,
}

/// Splits a handshake host into the real host and the BungeeCord fields.
pub fn bungee_fields(host: &str) -> (&str, Vec<&str>) {
    let mut parts = host.split('\0');
    let first = parts.next().unwrap_or("");
    (first, parts.collect())
}

/// Parses BungeeCord forwarding from the handshake host fields after the host name.
pub fn parse_bungee(name: &str, fields: &[&str], tokens: &[String]) -> Result<Forwarded> {
    ensure!(
        fields.len() == 2 || fields.len() == 3,
        "no BungeeCord forwarding data"
    );
    let ip: IpAddr = fields[0].parse().context("bad forwarded address")?;
    let id = Uuid::parse_str(fields[1]).context("bad forwarded uuid")?;
    let mut properties: Vec<Property> = match fields.get(2) {
        Some(json) => serde_json::from_str::<Vec<BungeeProperty>>(json)
            .context("bad forwarded properties")?
            .into_iter()
            .map(|p| Property {
                name: p.name,
                value: p.value,
                signature: p.signature,
            })
            .collect(),
        None => Vec::new(),
    };
    if !tokens.is_empty() {
        let ok = properties.iter().any(|p| {
            p.name == BUNGEEGUARD_PROPERTY
                && tokens
                    .iter()
                    .any(|t| ct_eq(t.as_bytes(), p.value.as_bytes()))
        });
        ensure!(ok, "missing or wrong BungeeGuard token");
    }
    properties.retain(|p| p.name != BUNGEEGUARD_PROPERTY);
    Ok(Forwarded {
        ip,
        profile: GameProfile {
            id,
            name: name.to_owned(),
            properties,
        },
        key: None,
    })
}

/// Signature that starts every PROXY protocol v2 header.
pub const V2_SIGNATURE: [u8; 12] = *b"\r\n\r\n\0\r\nQUIT\n";

/// Addresses a PROXY protocol header names, the player and the proxy it connected to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProxyHeader {
    /// Address of the player.
    pub source: SocketAddr,
    /// Address of the proxy the player connected to.
    pub destination: SocketAddr,
}

/// Parses a PROXY protocol v1 line without the CRLF. None means the address is unknown.
pub fn parse_proxy_v1(line: &str) -> Result<Option<ProxyHeader>> {
    let mut it = line.split(' ');
    ensure!(it.next() == Some("PROXY"), "not a PROXY header");
    match it.next() {
        Some("TCP4") | Some("TCP6") => {}
        Some("UNKNOWN") => return Ok(None),
        _ => bail!("bad PROXY protocol"),
    }
    let src: IpAddr = it.next().context("missing source")?.parse()?;
    let dst: IpAddr = it.next().context("missing destination")?.parse()?;
    let port: u16 = it.next().context("missing source port")?.parse()?;
    let dst_port: u16 = it.next().context("missing destination port")?.parse()?;
    Ok(Some(ProxyHeader {
        source: SocketAddr::new(src, port),
        destination: SocketAddr::new(dst, dst_port),
    }))
}

/// Parses a PROXY protocol v2 header after its 16 fixed bytes. None means local or unknown.
pub fn parse_proxy_v2(ver_cmd: u8, family: u8, payload: &[u8]) -> Result<Option<ProxyHeader>> {
    ensure!(ver_cmd >> 4 == 2, "bad PROXY version");
    match ver_cmd & 0x0f {
        0 => return Ok(None),
        1 => {}
        _ => bail!("bad PROXY command"),
    }
    match family {
        // TCP over IPv4 and UDP over IPv4.
        0x11 | 0x12 => {
            ensure!(payload.len() >= 12, "short PROXY address block");
            let ip = Ipv4Addr::new(payload[0], payload[1], payload[2], payload[3]);
            let dst = Ipv4Addr::new(payload[4], payload[5], payload[6], payload[7]);
            let port = u16::from_be_bytes([payload[8], payload[9]]);
            let dst_port = u16::from_be_bytes([payload[10], payload[11]]);
            Ok(Some(ProxyHeader {
                source: SocketAddr::new(ip.into(), port),
                destination: SocketAddr::new(dst.into(), dst_port),
            }))
        }
        0x21 | 0x22 => {
            ensure!(payload.len() >= 36, "short PROXY address block");
            let mut b = [0u8; 16];
            b.copy_from_slice(&payload[..16]);
            let mut d = [0u8; 16];
            d.copy_from_slice(&payload[16..32]);
            let port = u16::from_be_bytes([payload[32], payload[33]]);
            let dst_port = u16::from_be_bytes([payload[34], payload[35]]);
            Ok(Some(ProxyHeader {
                source: SocketAddr::new(Ipv6Addr::from(b).into(), port),
                destination: SocketAddr::new(Ipv6Addr::from(d).into(), dst_port),
            }))
        }
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_protocol::{Encode, write_string, write_varint};

    #[test]
    fn hmac_matches_rfc4231() {
        let key = [0x0b; 20];
        let mac = hmac_sha256(&key, b"Hi There");
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "b0344c61d8db38535ca8afceaf0bf12b881dc200c9833da726e9376c2e32cff7"
        );
        // A key longer than the block size is hashed first.
        let mac = hmac_sha256(
            &[0xaa; 131],
            b"Test Using Larger Than Block-Size Key - Hash Key First",
        );
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    fn velocity_data(version: i32) -> Vec<u8> {
        let mut d = Vec::new();
        write_varint(&mut d, version);
        write_string(&mut d, "203.0.113.7");
        GameProfile {
            id: uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5"),
            name: "Steve".into(),
            properties: vec![Property {
                name: "textures".into(),
                value: "abc".into(),
                signature: Some("sig".into()),
            }],
        }
        .encode(&mut d);
        if version == 2 || version == 3 {
            1234i64.encode(&mut d);
            ByteArray(vec![1, 2, 3]).encode(&mut d);
            ByteArray(vec![4, 5]).encode(&mut d);
            if version == 3 {
                true.encode(&mut d);
                Uuid::nil().encode(&mut d);
            }
        }
        d
    }

    fn signed(secret: &[u8], data: &[u8]) -> Vec<u8> {
        let mut p = hmac_sha256(secret, data).to_vec();
        p.extend_from_slice(data);
        p
    }

    #[test]
    fn velocity_all_versions() {
        for v in 1..=4 {
            let payload = signed(b"secret", &velocity_data(v));
            let data = verify_velocity(b"secret", &payload).expect("signature");
            let f = parse_velocity(data).unwrap();
            assert_eq!(f.ip.to_string(), "203.0.113.7");
            assert_eq!(f.profile.name, "Steve");
            assert_eq!(f.profile.properties[0].value, "abc");
            match v {
                2 | 3 => {
                    let k = f.key.expect("key kept");
                    assert_eq!(
                        (k.expires_at, k.key, k.signature),
                        (1234, vec![1, 2, 3], vec![4, 5])
                    );
                    assert_eq!(k.legacy, v == 2);
                    let holder = if v == 3 { Uuid::nil() } else { f.profile.id };
                    assert_eq!(k.holder, holder);
                }
                _ => assert!(f.key.is_none()),
            }
        }
    }

    #[test]
    fn trusted_ranges() {
        let c: Vec<Cidr> = ["10.0.0.0/8", "192.0.2.7", "fd00::/8", "0.0.0.0/0"]
            .iter()
            .map(|s| s.parse().unwrap())
            .collect();
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert!(c[0].contains(ip("10.200.1.1")));
        assert!(!c[0].contains(ip("11.0.0.1")));
        assert!(c[0].contains(ip("::ffff:10.1.2.3")));
        assert!(c[1].contains(ip("192.0.2.7")) && !c[1].contains(ip("192.0.2.8")));
        assert!(c[2].contains(ip("fd12::1")) && !c[2].contains(ip("fe80::1")));
        assert!(c[3].contains(ip("203.0.113.9")) && !c[3].contains(ip("::2")));
        assert!("10.0.0.0/33".parse::<Cidr>().is_err());
        assert!("host.example".parse::<Cidr>().is_err());
        let p = ProxyConfig::default();
        assert!(p.trusts(ip("127.0.0.1")) && p.trusts(ip("::1")));
        assert!(!p.trusts(ip("192.0.2.1")));
    }

    #[test]
    fn velocity_rejects_bad_secret_and_version() {
        let payload = signed(b"secret", &velocity_data(1));
        assert!(verify_velocity(b"other", &payload).is_none());
        assert!(verify_velocity(b"secret", &payload[..20]).is_none());
        let mut tampered = payload.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(verify_velocity(b"secret", &tampered).is_none());
        assert!(parse_velocity(&velocity_data(9)).is_err());
    }

    #[test]
    fn bungee_fields_and_guard() {
        let host = "play.example.com\x00198.51.100.4\x00069a79f444e947 26a5befca90e38aaf5\0[]"
            .replace(' ', "");
        let (h, fields) = bungee_fields(&host);
        assert_eq!(h, "play.example.com");
        let f = parse_bungee("Steve", &fields, &[]).unwrap();
        assert_eq!(f.ip.to_string(), "198.51.100.4");
        assert_eq!(
            f.profile.id.to_string(),
            "069a79f4-44e9-4726-a5be-fca90e38aaf5"
        );

        let json = r#"[{"name":"textures","value":"v","signature":"s"},{"name":"bungeeguard-token","value":"tok"}]"#;
        let host = format!("h\x00198.51.100.4\x00069a79f444e947 26a5befca90e38aaf5\0{json}")
            .replace(' ', "");
        let (_, fields) = bungee_fields(&host);
        let ok = parse_bungee("Steve", &fields, &["tok".into()]).unwrap();
        assert_eq!(ok.profile.properties.len(), 1);
        assert!(parse_bungee("Steve", &fields, &["nope".into()]).is_err());
        assert!(parse_bungee("Steve", &["only-one"], &[]).is_err());
    }

    #[test]
    fn proxy_headers() {
        let a = parse_proxy_v1("PROXY TCP4 192.0.2.1 10.0.0.1 5555 25565")
            .unwrap()
            .unwrap();
        assert_eq!(a.source, "192.0.2.1:5555".parse().unwrap());
        assert_eq!(a.destination, "10.0.0.1:25565".parse().unwrap());
        assert_eq!(parse_proxy_v1("PROXY UNKNOWN").unwrap(), None);
        assert!(parse_proxy_v1("GET / HTTP/1.1").is_err());

        let mut v4 = vec![192, 0, 2, 9, 10, 0, 0, 1];
        v4.extend_from_slice(&4000u16.to_be_bytes());
        v4.extend_from_slice(&25565u16.to_be_bytes());
        let h = parse_proxy_v2(0x21, 0x11, &v4).unwrap().unwrap();
        assert_eq!(h.source, "192.0.2.9:4000".parse().unwrap());
        assert_eq!(h.destination, "10.0.0.1:25565".parse().unwrap());
        assert_eq!(parse_proxy_v2(0x20, 0x00, &[]).unwrap(), None);
        assert!(parse_proxy_v2(0x21, 0x11, &v4[..5]).is_err());
    }
}
