// Logins that plugins settle in the pipeline of their connection.

use crate::conn::Got;
use crate::proxy::Forwarded;
use crate::{Reader, pipe};
use magnetite_protocol::decode_exact;
use magnetite_protocol::packets::login::LoginHello;
use magnetite_protocol::types::GameProfile;
use std::io;
use std::net::{IpAddr, SocketAddr};

/// A plugin vouches for the player and nobody asks for the account.
const VOUCHED: i64 = 1;
/// The name may hold characters clients cannot type.
const ANY_NAME: i64 = 2;
const LONGEST_NAME: usize = 16;

/// What a plugin settled about a login.
#[derive(Debug, Default)]
pub(crate) struct Terms {
    /// The plugin takes the place of the account check.
    pub vouched: bool,
    any_name: bool,
    /// Address of the player.
    pub addr: Option<SocketAddr>,
    profile: Option<GameProfile>,
}

impl Terms {
    /// Reads the address and the profile of a login signal. None when it makes no sense.
    pub(crate) fn read(flags: i64, data: &[u8]) -> Option<Self> {
        let mut parts = pipe::frames(data);
        let (addr, profile) = (parts.next()?, parts.next()?);
        let addr = if addr.is_empty() {
            None
        } else {
            Some(address(addr)?)
        };
        let profile = if profile.is_empty() {
            None
        } else {
            Some(decode_exact::<GameProfile>(profile).ok()?)
        };
        let vouched = flags & VOUCHED != 0;
        if vouched && profile.is_none() || profile.as_ref().is_some_and(|p| !sound(&p.name)) {
            return None;
        }
        Some(Self {
            vouched,
            any_name: flags & ANY_NAME != 0,
            addr,
            profile,
        })
    }

    /// True when a plugin allows a name that clients cannot type.
    pub(crate) fn allows(&self, name: &str) -> bool {
        self.any_name && sound(name)
    }

    /// The first packet a vouched player would send.
    fn hello(&self) -> Option<LoginHello> {
        let profile = self.profile.as_ref().filter(|_| self.vouched)?;
        Some(LoginHello {
            name: profile.name.clone(),
            uuid: profile.id,
        })
    }

    /// Settles who the player is. The profile of a plugin that does not vouch only counts offline.
    pub(crate) fn settle(
        self,
        authenticate: bool,
        ip: IpAddr,
        forwarded: Option<Forwarded>,
    ) -> Option<Forwarded> {
        let counts = self.vouched || !authenticate && forwarded.is_none();
        let Some(profile) = self.profile.filter(|_| counts) else {
            return forwarded;
        };
        Some(Forwarded {
            ip: forwarded.map_or(ip, |f| f.ip),
            profile,
            key: None,
        })
    }
}

/// How a login starts.
pub(crate) enum Start {
    /// The first packet of the client.
    Packet(i32, Vec<u8>),
    /// A plugin vouched for this player.
    Vouched(LoginHello),
}

/// Waits for the first packet of a login or the plugin that takes its place.
pub(crate) async fn start(r: &mut Reader) -> io::Result<(Start, Terms)> {
    let mut terms = Terms::default();
    loop {
        match r.get().await? {
            Got::Packet(id, body) => return Ok((Start::Packet(id, body), terms)),
            Got::Terms(given) => terms = *given,
        }
        if let Some(hello) = terms.hello() {
            return Ok((Start::Vouched(hello), terms));
        }
    }
}

// The raw IP bytes followed by the port in two big endian bytes.
fn address(bytes: &[u8]) -> Option<SocketAddr> {
    let (ip, port) = bytes.split_last_chunk::<2>()?;
    let ip = match ip.len() {
        4 => IpAddr::from(<[u8; 4]>::try_from(ip).ok()?),
        _ => IpAddr::from(<[u8; 16]>::try_from(ip).ok()?),
    };
    Some(SocketAddr::new(
        ip.to_canonical(),
        u16::from_be_bytes(*port),
    ))
}

// A name every client can read.
fn sound(name: &str) -> bool {
    let length = name.encode_utf16().count();
    (1..=LONGEST_NAME).contains(&length) && !name.contains(char::is_control)
}
