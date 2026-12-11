use std::io;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Tells a pre 1.7 server list ping from a modern handshake without consuming bytes.
pub(crate) async fn is_legacy_ping(stream: &TcpStream) -> io::Result<bool> {
    let mut buf = [0u8; 3];
    let mut n = stream.peek(&mut buf).await?;
    if buf[0] != 0xFE {
        return Ok(false);
    }
    if n < 3 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        n = stream.peek(&mut buf).await?;
    }
    Ok(match n {
        1 => true,
        2 => buf[1] == 1,
        _ => buf[1] == 1 && buf[2] == 0xFA,
    })
}

/// What an old client asked, read from its ping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    /// Only the beta form, which takes the message, the online count and the most players.
    pub beta: bool,
    /// Protocol of a 1.6 client, 127 like vanilla otherwise.
    pub protocol: i32,
    /// Host a 1.6 client typed, empty otherwise.
    pub host: String,
    /// Port of that host, zero otherwise.
    pub port: u16,
}

/// Reads the ping of an old client.
pub(crate) async fn read(stream: &mut TcpStream) -> io::Result<Asked> {
    let mut buf = [0u8; 512];
    let n = stream.read(&mut buf).await?;
    Ok(parse(&buf[..n]))
}

// The ping bytes, with the 1.6 host block after the plugin channel name when present.
fn parse(b: &[u8]) -> Asked {
    let mut asked = Asked {
        beta: b.len() <= 1,
        protocol: 127,
        host: String::new(),
        port: 0,
    };
    // The 1.6 form is FE 01 FA, the channel name, the data length, then its fields.
    let at = 3 + 2 + 22 + 2;
    if b.get(2) != Some(&0xFA) || b.len() < at + 3 {
        return asked;
    }
    asked.protocol = i32::from(b[at]);
    let len = usize::from(u16::from_be_bytes([b[at + 1], b[at + 2]]));
    let start = at + 3;
    if let Some(raw) = b.get(start..start + len * 2) {
        let units: Vec<u16> = raw
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        asked.host = String::from_utf16_lossy(&units);
        if let Some(p) = b.get(start + len * 2..start + len * 2 + 4) {
            asked.port = u32::from_be_bytes([p[0], p[1], p[2], p[3]]) as u16;
        }
    }
    asked
}

/// What the old kick packet answer says.
#[derive(Debug, Clone)]
pub(crate) struct Answer<'a> {
    /// Server list message with section codes.
    pub motd: &'a str,
    /// Players online.
    pub online: i32,
    /// Most players.
    pub max: i32,
    /// Version name.
    pub version: &'a str,
    /// Protocol number.
    pub protocol: i32,
}

/// Answers a ping in the old kick packet format.
pub(crate) async fn answer(mut stream: TcpStream, asked: &Asked, a: &Answer<'_>) -> io::Result<()> {
    let text = if asked.beta {
        format!("{}\u{a7}{}\u{a7}{}", strip_codes(a.motd), a.online, a.max)
    } else {
        format!(
            "\u{a7}1\0{}\0{}\0{}\0{}\0{}",
            a.protocol, a.version, a.motd, a.online, a.max
        )
    };
    stream.write_all(&reply(&text)).await?;
    stream.shutdown().await
}

// Legacy text without its section codes, for the beta form.
fn strip_codes(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\u{a7}' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// Section coded text of a text component in JSON, like the legacy serializer of Paper.
pub(crate) fn legacy_text(json: &str) -> String {
    let mut out = String::new();
    match serde_json::from_str::<serde_json::Value>(json) {
        Ok(v) => write_legacy(&v, &mut out),
        Err(_) => out.push_str(json),
    }
    out
}

fn write_legacy(v: &serde_json::Value, out: &mut String) {
    use serde_json::Value;
    match v {
        Value::String(s) => out.push_str(s),
        Value::Array(a) => a.iter().for_each(|c| write_legacy(c, out)),
        Value::Object(o) => {
            if let Some(c) = o
                .get("color")
                .and_then(Value::as_str)
                .and_then(magnetite_text::NamedColor::from_name)
            {
                out.push('\u{a7}');
                out.push(c.code());
            }
            for (key, code) in [
                ("obfuscated", 'k'),
                ("bold", 'l'),
                ("strikethrough", 'm'),
                ("underlined", 'n'),
                ("italic", 'o'),
            ] {
                if o.get(key).and_then(Value::as_bool) == Some(true) {
                    out.push('\u{a7}');
                    out.push(code);
                }
            }
            if let Some(t) = o.get("text").and_then(Value::as_str) {
                out.push_str(t);
            }
            if let Some(extra) = o.get("extra") {
                write_legacy(extra, out);
            }
        }
        _ => {}
    }
}

/// Kick packet 0xFF with a UTF 16 string.
pub(crate) fn reply(text: &str) -> Vec<u8> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut out = vec![0xFF];
    out.extend_from_slice(&(units.len() as u16).to_be_bytes());
    for u in units {
        out.extend_from_slice(&u.to_be_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{legacy_text, parse, reply};

    #[test]
    fn reply_is_utf16_with_length() {
        assert_eq!(reply("ab"), vec![0xFF, 0, 2, 0, b'a', 0, b'b']);
    }

    #[test]
    fn pings_name_their_form_host_and_port() {
        assert!(parse(&[0xFE]).beta);
        let old = parse(&[0xFE, 0x01]);
        assert_eq!((old.beta, old.protocol, old.port), (false, 127, 0));
        let mut b = vec![0xFE, 0x01, 0xFA, 0, 11];
        for u in "MC|PingHost".encode_utf16() {
            b.extend_from_slice(&u.to_be_bytes());
        }
        let host: Vec<u16> = "ab".encode_utf16().collect();
        b.extend_from_slice(&(7u16 + 4 + 4).to_be_bytes());
        b.push(78);
        b.extend_from_slice(&(host.len() as u16).to_be_bytes());
        for u in host {
            b.extend_from_slice(&u.to_be_bytes());
        }
        b.extend_from_slice(&25565u32.to_be_bytes());
        let new = parse(&b);
        assert_eq!(
            (new.protocol, new.host.as_str(), new.port),
            (78, "ab", 25565)
        );
    }

    #[test]
    fn json_messages_turn_into_section_codes() {
        let json = r#"{"text":"","extra":[{"text":"Hi","color":"red","bold":true}," there"]}"#;
        assert_eq!(legacy_text(json), "\u{a7}c\u{a7}lHi there");
    }
}
