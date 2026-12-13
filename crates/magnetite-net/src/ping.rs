// The server list answer and the plugin hook that may change it, like the Paper ping event.

use serde_json::json;
use std::net::SocketAddr;
use uuid::Uuid;

/// Plugin hook for server list pings, called on a network thread.
pub trait PingHook: Send + Sync {
    /// True when a plugin listens to pings, checked before any payload is built.
    fn listening(&self) -> bool;
    /// Fires the ping event. None when nobody could answer, else the answer, flags first.
    fn ping(&self, payload: &[u8]) -> Option<Vec<u8>>;
}

/// Result flag of a ping, a listener cancelled it and the client gets no answer.
pub const CANCELLED: u8 = 1;
/// Result flag of a ping, the player list is hidden.
pub const HIDE_PLAYERS: u8 = 2;

/// What a status answer says.
#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    /// Server list message as text component JSON.
    pub motd: String,
    /// Players online.
    pub online: i32,
    /// Most players.
    pub max: i32,
    /// Version name.
    pub version: String,
    /// Protocol number.
    pub protocol: i32,
    /// Server icon as a data URL, empty for none.
    pub favicon: String,
    /// How to reach the server owner, empty for none.
    pub contact: String,
    /// Listed names with their ids.
    pub sample: Vec<(String, Uuid)>,
    /// The players part is left out.
    pub hide_players: bool,
}

/// Who asked, from the connection and its handshake.
#[derive(Debug, Clone)]
pub struct Client<'a> {
    /// Remote address.
    pub addr: SocketAddr,
    /// Host the client typed, empty when unknown.
    pub host: &'a str,
    /// Port the client typed.
    pub port: u16,
    /// Protocol of the client.
    pub protocol: i32,
}

struct Out(Vec<u8>);

impl Out {
    fn int(&mut self, v: i32) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }

    fn long(&mut self, v: i64) -> &mut Self {
        self.0.extend_from_slice(&v.to_le_bytes());
        self
    }

    fn bytes(&mut self, v: &[u8]) -> &mut Self {
        self.int(v.len() as i32);
        self.0.extend_from_slice(v);
        self
    }

    fn str(&mut self, v: &str) -> &mut Self {
        self.bytes(v.as_bytes())
    }
}

struct In<'a>(&'a [u8]);

impl In<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (head, rest) = self.0.split_at(n);
        self.0 = rest;
        Some(head)
    }

    fn int(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn long(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn str(&mut self) -> Option<String> {
        let n = usize::try_from(self.int()?).ok()?;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
}

/// The ping event payload, the client then the answer the server would give.
pub fn payload(client: &Client<'_>, s: &Status) -> Vec<u8> {
    let mut o = Out(Vec::new());
    let ip = match client.addr.ip() {
        std::net::IpAddr::V4(v4) => v4.octets().to_vec(),
        std::net::IpAddr::V6(v6) => v6.octets().to_vec(),
    };
    o.bytes(&ip).int(i32::from(client.addr.port()));
    o.str(client.host).int(i32::from(client.port));
    o.int(client.protocol).str(&s.motd).int(s.online).int(s.max);
    o.str(&s.version)
        .int(s.protocol)
        .str(&s.favicon)
        .str(&s.contact);
    o.int(s.sample.len() as i32);
    for (name, id) in &s.sample {
        let (hi, lo) = id.as_u64_pair();
        o.str(name).long(hi as i64).long(lo as i64);
    }
    o.0
}

/// Applies a ping answer. False when a listener cancelled the ping.
pub fn apply(answer: &[u8], s: &mut Status) -> bool {
    let Some((&flags, rest)) = answer.split_first() else {
        return true;
    };
    if flags & CANCELLED != 0 {
        return false;
    }
    s.hide_players = flags & HIDE_PLAYERS != 0;
    let mut r = In(rest);
    let read = |r: &mut In<'_>, s: &mut Status| -> Option<()> {
        s.motd = r.str()?;
        s.online = r.int()?;
        s.max = r.int()?;
        s.version = r.str()?;
        s.protocol = r.int()?;
        s.favicon = r.str()?;
        s.contact = r.str()?;
        let n = r.int()?.clamp(0, 4096);
        let mut sample = Vec::new();
        for _ in 0..n {
            let name = r.str()?;
            let (hi, lo) = (r.long()?, r.long()?);
            sample.push((name, Uuid::from_u64_pair(hi as u64, lo as u64)));
        }
        s.sample = sample;
        Some(())
    };
    let _ = read(&mut r, s);
    true
}

/// The status JSON a client gets.
pub fn json(s: &Status, secure_chat: bool) -> serde_json::Value {
    let description: serde_json::Value =
        serde_json::from_str(&s.motd).unwrap_or_else(|_| json!({ "text": s.motd }));
    let mut out = json!({
        "version": { "name": s.version, "protocol": s.protocol },
        "description": description,
        "enforcesSecureChat": secure_chat,
    });
    if !s.hide_players {
        let sample: Vec<serde_json::Value> = s
            .sample
            .iter()
            .map(|(name, id)| json!({ "name": name, "id": id.to_string() }))
            .collect();
        out["players"] = json!({ "max": s.max, "online": s.online, "sample": sample });
    }
    if !s.favicon.is_empty() {
        out["favicon"] = json!(s.favicon);
    }
    if !s.contact.is_empty() {
        out["contact"] = json!(s.contact);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> Status {
        Status {
            motd: r#"{"text":"hi"}"#.into(),
            online: 2,
            max: 20,
            version: "Magnetite 26.4".into(),
            protocol: 778,
            favicon: String::new(),
            contact: "owner@example.com".into(),
            sample: vec![("Ann".into(), Uuid::from_u128(5))],
            hide_players: false,
        }
    }

    #[test]
    fn payload_carries_client_and_answer() {
        let client = Client {
            addr: "10.0.0.2:5000".parse().unwrap(),
            host: "play.example",
            port: 25565,
            protocol: 778,
        };
        let p = payload(&client, &status());
        let mut r = In(&p);
        assert_eq!(r.int(), Some(4));
        assert_eq!(r.take(4), Some(&[10, 0, 0, 2][..]));
        assert_eq!(r.int(), Some(5000));
        assert_eq!(r.str().as_deref(), Some("play.example"));
        assert_eq!(r.int(), Some(25565));
        assert_eq!(r.int(), Some(778));
        assert_eq!(r.str().as_deref(), Some(r#"{"text":"hi"}"#));
        assert_eq!((r.int(), r.int()), (Some(2), Some(20)));
        assert_eq!(r.str().as_deref(), Some("Magnetite 26.4"));
        assert_eq!(r.int(), Some(778));
        assert_eq!(r.str().as_deref(), Some(""));
        assert_eq!(r.str().as_deref(), Some("owner@example.com"));
        assert_eq!(r.int(), Some(1));
        assert_eq!(r.str().as_deref(), Some("Ann"));
        assert_eq!((r.long(), r.long()), (Some(0), Some(5)));
        assert!(r.0.is_empty());
    }

    #[test]
    fn answers_change_cancel_or_hide() {
        let mut s = status();
        assert!(!apply(&[CANCELLED], &mut s));
        let mut o = Out(vec![HIDE_PLAYERS]);
        o.str(r#"{"text":"bye"}"#)
            .int(7)
            .int(9)
            .str("Custom")
            .int(5);
        o.str("data:image/png;base64,AA").str("").int(0);
        assert!(apply(&o.0, &mut s));
        assert!(s.hide_players);
        assert_eq!((s.online, s.max, s.protocol), (7, 9, 5));
        assert!(s.sample.is_empty());
        let j = json(&s, false);
        assert!(j.get("players").is_none());
        assert_eq!(j["version"]["name"], "Custom");
        assert_eq!(j["description"]["text"], "bye");
        assert_eq!(j["favicon"], "data:image/png;base64,AA");
        assert!(j.get("contact").is_none(), "a plugin cleared the contact");
        assert!(apply(&[], &mut s), "no answer keeps the status");
        let shown = json(&status(), true);
        assert_eq!(shown["players"]["sample"][0]["name"], "Ann");
        assert_eq!(shown["contact"], "owner@example.com");
    }
}
