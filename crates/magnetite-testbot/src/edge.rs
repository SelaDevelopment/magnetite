#![doc = "Raw protocol clients for proxy forwarding, PROXY protocol, status and legacy pings."]

use anyhow::{Result, bail};
use magnetite_data::packets::{configuration, login, status};
use magnetite_data::version::PROTOCOL_VERSION;
use magnetite_net::{Reader, Writer, hmac_sha256, split};
use magnetite_protocol::packets::config::{FinishConfigurationIn, SelectKnownPacksIn};
use magnetite_protocol::packets::login::{LoginAcknowledged, LoginCompression, LoginHello};
use magnetite_protocol::packets::status::{PingRequest, StatusResponse};
use magnetite_protocol::packets::{CustomQuery, CustomQueryAnswer};
use magnetite_protocol::types::{ByteArray, GameProfile};
use magnetite_protocol::{Decode, Encode, decode_exact, write_string, write_varint};
use std::net::SocketAddr;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use uuid::Uuid;

/// How the client answers a Velocity login query.
pub enum Velocity {
    /// Not behind a proxy, no query is expected.
    Off,
    /// Answer that the query is not understood.
    Refuse,
    /// Answer with data signed by this secret.
    Sign(Vec<u8>, Vec<u8>),
}

/// Connection options for a raw login.
pub struct Opts {
    /// Bytes sent before the handshake, such as a PROXY header.
    pub prefix: Vec<u8>,
    /// Host field of the handshake.
    pub host: String,
    /// Handshake intent, 2 login and 3 transfer.
    pub intent: i32,
    /// Player name.
    pub name: String,
    /// Velocity behaviour.
    pub velocity: Velocity,
}

impl Opts {
    /// Plain login options.
    pub fn new(name: &str) -> Self {
        Self {
            prefix: Vec::new(),
            host: "localhost".into(),
            intent: 2,
            name: name.into(),
            velocity: Velocity::Off,
        }
    }
}

/// End of the login phase.
#[derive(Debug)]
pub enum Outcome {
    /// The server accepted the player with this profile.
    Finished(GameProfile),
    /// The server kicked with this reason JSON.
    Kicked(String),
}

fn handshake(host: &str, intent: i32) -> Vec<u8> {
    let mut b = Vec::new();
    write_varint(&mut b, 0);
    write_varint(&mut b, PROTOCOL_VERSION);
    write_string(&mut b, host);
    25565u16.encode(&mut b);
    write_varint(&mut b, intent);
    b
}

/// Velocity forwarding data for the given version.
pub fn velocity_data(version: i32, ip: &str, profile: &GameProfile) -> Vec<u8> {
    let mut d = Vec::new();
    write_varint(&mut d, version);
    write_string(&mut d, ip);
    profile.encode(&mut d);
    if version == 2 || version == 3 {
        99i64.encode(&mut d);
        ByteArray(vec![1; 8]).encode(&mut d);
        ByteArray(vec![2; 8]).encode(&mut d);
        if version == 3 {
            false.encode(&mut d);
        }
    }
    d
}

/// A PROXY protocol v2 header for an IPv4 TCP connection.
pub fn proxy_v2(src: [u8; 4], port: u16) -> Vec<u8> {
    let mut h = b"\r\n\r\n\0\r\nQUIT\n".to_vec();
    h.extend_from_slice(&[0x21, 0x11, 0, 12]);
    h.extend_from_slice(&src);
    h.extend_from_slice(&[10, 0, 0, 1]);
    h.extend_from_slice(&port.to_be_bytes());
    h.extend_from_slice(&25565u16.to_be_bytes());
    h
}

/// Logs in up to the login result, returning the open halves.
pub async fn login(addr: SocketAddr, o: Opts) -> Result<(Outcome, Reader, Writer)> {
    let mut sock = TcpStream::connect(addr).await?;
    sock.write_all(&o.prefix).await?;
    let (mut r, mut w) = split(sock);
    w.push_raw(&handshake(&o.host, o.intent));
    w.send(&LoginHello {
        name: o.name.clone(),
        uuid: Uuid::nil(),
    })
    .await?;
    loop {
        let (id, body) = r.next().await?;
        match id {
            login::clientbound::CUSTOM_QUERY => {
                let q: CustomQuery = decode_exact(&body)?;
                let payload = match &o.velocity {
                    Velocity::Off => bail!("unexpected query {}", q.channel),
                    Velocity::Refuse => None,
                    Velocity::Sign(secret, data) => {
                        let mut p = hmac_sha256(secret, data).to_vec();
                        p.extend_from_slice(data);
                        Some(p)
                    }
                };
                w.send(&CustomQueryAnswer {
                    transaction_id: q.transaction_id,
                    payload,
                })
                .await?;
            }
            login::clientbound::LOGIN_COMPRESSION => {
                let c: LoginCompression = decode_exact(&body)?;
                r.set_threshold(Some(c.threshold as usize));
                w.set_threshold(Some(c.threshold as usize));
            }
            login::clientbound::LOGIN_FINISHED => {
                let f: magnetite_protocol::packets::login::LoginFinished = decode_exact(&body)?;
                w.send(&LoginAcknowledged).await?;
                return Ok((Outcome::Finished(f.profile), r, w));
            }
            login::clientbound::LOGIN_DISCONNECT => {
                let d: magnetite_protocol::packets::login::LoginDisconnect = decode_exact(&body)?;
                return Ok((Outcome::Kicked(d.reason_json), r, w));
            }
            login::clientbound::HELLO => bail!("server is in online mode"),
            _ => {}
        }
    }
}

/// Runs configuration to the end so the server enters the play phase.
pub async fn finish_config(r: &mut Reader, w: &mut Writer) -> Result<()> {
    loop {
        let (id, body) = r.next().await?;
        match id {
            configuration::clientbound::SELECT_KNOWN_PACKS => {
                let _ = Vec::<magnetite_protocol::types::KnownPack>::decode(&mut body.as_slice())?;
                w.send(&SelectKnownPacksIn { packs: Vec::new() }).await?;
            }
            configuration::clientbound::FINISH_CONFIGURATION => {
                w.send(&FinishConfigurationIn).await?;
                return Ok(());
            }
            _ => {}
        }
    }
}

/// Asks for the server list JSON, optionally after raw prefix bytes.
pub async fn status(addr: SocketAddr, prefix: &[u8]) -> Result<String> {
    let mut sock = TcpStream::connect(addr).await?;
    sock.write_all(prefix).await?;
    let (mut r, mut w) = split(sock);
    w.push_raw(&handshake("localhost", 1));
    let mut req = Vec::new();
    write_varint(&mut req, status::serverbound::STATUS_REQUEST);
    w.push_raw(&req);
    w.flush().await?;
    let (id, body) = r.next().await?;
    if id != status::clientbound::STATUS_RESPONSE {
        bail!("unexpected status packet {id}");
    }
    let resp: StatusResponse = decode_exact(&body)?;
    w.send(&PingRequest { time: 7 }).await?;
    Ok(resp.json)
}

/// Sends a pre 1.7 ping and returns the decoded kick string.
pub async fn legacy_ping(addr: SocketAddr, request: &[u8]) -> Result<String> {
    let mut sock = TcpStream::connect(addr).await?;
    sock.write_all(request).await?;
    let mut all = Vec::new();
    sock.read_to_end(&mut all).await?;
    if all.len() < 3 || all[0] != 0xFF {
        bail!("not a legacy kick reply");
    }
    let units: Vec<u16> = all[3..]
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    Ok(String::from_utf16_lossy(&units))
}
