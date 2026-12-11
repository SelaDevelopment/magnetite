// WebSocket transport of the management server, the HTTP upgrade with its token checks and the frame codec.

use sha1::{Digest as _, Sha1};
use std::collections::HashSet;
use std::io;
use tokio::io::{AsyncRead, AsyncReadExt};

/// The subprotocol a browser names before its token, echoed on success.
pub const SUBPROTOCOL: &str = "minecraft-v1";
const SUBPROTOCOL_PREFIX: &str = "minecraft-v1,";
const BEARER_PREFIX: &str = "Bearer ";
/// Largest frame payload and largest message after continuations, like the vanilla pipeline.
pub const MAX_MESSAGE: usize = 65536;
// Request line and header limits of the netty HTTP decoder.
const MAX_HEAD: usize = 4096 + 8192;
const ACCEPT_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Close code for a broken frame.
pub const PROTOCOL_ERROR: u16 = 1002;
/// Close code for text that is not UTF-8.
pub const INVALID_DATA: u16 = 1007;
/// Close code for a frame over the size limit.
pub const TOO_BIG: u16 = 1009;

/// An HTTP request head.
#[derive(Debug, Clone, Default)]
pub struct Request {
    /// Method like GET.
    pub method: String,
    /// Request target.
    pub uri: String,
    /// Headers in arrival order.
    pub headers: Vec<(String, String)>,
}

impl Request {
    /// Parses a request head, none when the request line is broken.
    pub fn parse(head: &[u8]) -> Option<Request> {
        let text = std::str::from_utf8(head).ok()?;
        let mut lines = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l));
        let mut first = lines.next()?.split_whitespace();
        let method = first.next()?.to_owned();
        let uri = first.next()?.to_owned();
        if !first.next()?.starts_with("HTTP/") {
            return None;
        }
        let mut headers = Vec::new();
        for line in lines {
            if line.is_empty() {
                break;
            }
            let (name, value) = line.split_once(':')?;
            headers.push((name.trim().to_owned(), value.trim().to_owned()));
        }
        Some(Request {
            method,
            uri,
            headers,
        })
    }

    /// The first value of a header, names compare without case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    // Whether a header lists a comma separated token, like netty containsValue with ignoreCase.
    fn has_token(&self, name: &str, token: &str) -> bool {
        self.headers
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case(name))
            .any(|(_, v)| v.split(',').any(|t| t.trim().eq_ignore_ascii_case(token)))
    }

    fn content_length(&self) -> Option<usize> {
        self.header("Content-Length").and_then(|v| v.parse().ok())
    }
}

/// Why reading a request head failed.
#[derive(Debug)]
pub enum HttpError {
    /// The socket failed or closed early.
    Io(io::Error),
    /// The head was not HTTP or too large.
    BadRequest,
    /// The body was over the aggregation limit.
    TooLarge,
}

/// One WebSocket message after continuations are joined.
#[derive(Debug, PartialEq)]
pub enum Message {
    /// A text message.
    Text(String),
    /// A binary message, which the management server ignores.
    Binary(Vec<u8>),
    /// A ping with its payload.
    Ping(Vec<u8>),
    Pong(Vec<u8>),
    /// A close request with its raw payload.
    Close(Vec<u8>),
}

/// Why reading a message failed.
#[derive(Debug)]
pub enum WsError {
    /// The socket failed or closed.
    Io(io::Error),
    /// A broken frame, answered with a close frame of this code and reason.
    Protocol(u16, String),
    /// A message over the limit after continuations, the connection just closes.
    TooLong,
}

fn violation(code: u16, reason: impl Into<String>) -> WsError {
    WsError::Protocol(code, reason.into())
}

/// Reads an HTTP head and then WebSocket frames from one stream, keeping unread bytes.
pub struct Reader<R> {
    inner: R,
    buf: Vec<u8>,
    // Kind and bytes of a fragmented message so far, true for text.
    partial: Option<(bool, Vec<u8>)>,
}

impl<R: AsyncRead + Unpin> Reader<R> {
    /// Wraps a stream.
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            buf: Vec::new(),
            partial: None,
        }
    }

    async fn fill(&mut self) -> io::Result<()> {
        let mut chunk = [0u8; 4096];
        let n = self.inner.read(&mut chunk).await?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.buf.extend_from_slice(&chunk[..n]);
        Ok(())
    }

    async fn need(&mut self, n: usize) -> io::Result<()> {
        while self.buf.len() < n {
            self.fill().await?;
        }
        Ok(())
    }

    /// Reads a request head and skips its body.
    pub async fn request(&mut self) -> Result<Request, HttpError> {
        let end = loop {
            if let Some(i) = find_head_end(&self.buf) {
                break i;
            }
            if self.buf.len() > MAX_HEAD {
                return Err(HttpError::BadRequest);
            }
            self.fill().await.map_err(HttpError::Io)?;
        };
        let head: Vec<u8> = self.buf.drain(..end).collect();
        let req = Request::parse(&head).ok_or(HttpError::BadRequest)?;
        let body = req.content_length().unwrap_or(0);
        if body > MAX_MESSAGE {
            return Err(HttpError::TooLarge);
        }
        self.need(body).await.map_err(HttpError::Io)?;
        self.buf.drain(..body);
        Ok(req)
    }

    /// Reads the next whole message, control frames come back as they arrive.
    pub async fn message(&mut self) -> Result<Message, WsError> {
        loop {
            let (fin, opcode, payload) = self.frame().await?;
            match opcode {
                0x8 => {
                    check_close(&payload)?;
                    return Ok(Message::Close(payload));
                }
                0x9 => return Ok(Message::Ping(payload)),
                0xA => return Ok(Message::Pong(payload)),
                _ => {}
            }
            let (text, mut data) = match (opcode, self.partial.take()) {
                (0, Some(p)) => p,
                (1, None) => (true, Vec::new()),
                (2, None) => (false, Vec::new()),
                _ => unreachable!("checked in frame"),
            };
            if data.len() + payload.len() > MAX_MESSAGE {
                return Err(WsError::TooLong);
            }
            data.extend_from_slice(&payload);
            if !fin {
                self.partial = Some((text, data));
                continue;
            }
            if !text {
                return Ok(Message::Binary(data));
            }
            return match String::from_utf8(data) {
                Ok(s) => Ok(Message::Text(s)),
                Err(_) => Err(violation(INVALID_DATA, "bytes are not UTF-8")),
            };
        }
    }

    // One frame unmasked, checked like the netty WebSocket08FrameDecoder of a server.
    async fn frame(&mut self) -> Result<(bool, u8, Vec<u8>), WsError> {
        self.need(2).await.map_err(WsError::Io)?;
        let (b0, b1) = (self.buf[0], self.buf[1]);
        let fin = b0 & 0x80 != 0;
        let rsv = (b0 >> 4) & 0x7;
        let opcode = b0 & 0x0f;
        let masked = b1 & 0x80 != 0;
        let len7 = (b1 & 0x7f) as usize;
        if rsv != 0 {
            return Err(violation(
                PROTOCOL_ERROR,
                format!("RSV != 0 and no extension negotiated, RSV:{rsv}"),
            ));
        }
        if !masked {
            return Err(violation(
                PROTOCOL_ERROR,
                "received a frame that is not masked as expected",
            ));
        }
        if opcode > 7 {
            if !fin {
                return Err(violation(PROTOCOL_ERROR, "fragmented control frame"));
            }
            if len7 > 125 {
                return Err(violation(
                    PROTOCOL_ERROR,
                    "control frame with payload length > 125 octets",
                ));
            }
            if !matches!(opcode, 0x8..=0xA) {
                return Err(violation(
                    PROTOCOL_ERROR,
                    format!("control frame using reserved opcode {opcode}"),
                ));
            }
            if opcode == 0x8 && len7 == 1 {
                return Err(violation(
                    PROTOCOL_ERROR,
                    "received close control frame with payload len 1",
                ));
            }
        } else {
            if opcode > 2 {
                return Err(violation(
                    PROTOCOL_ERROR,
                    format!("data frame using reserved opcode {opcode}"),
                ));
            }
            if self.partial.is_none() && opcode == 0 {
                return Err(violation(
                    PROTOCOL_ERROR,
                    "received continuation data frame outside fragmented message",
                ));
            }
            if self.partial.is_some() && opcode != 0 {
                return Err(violation(
                    PROTOCOL_ERROR,
                    "received non-continuation data frame while inside fragmented message",
                ));
            }
        }
        let (len, header) = match len7 {
            126 => {
                self.need(4).await.map_err(WsError::Io)?;
                let n = u16::from_be_bytes([self.buf[2], self.buf[3]]) as usize;
                if n < 126 {
                    return Err(violation(
                        PROTOCOL_ERROR,
                        "invalid data frame length (not using minimal length encoding)",
                    ));
                }
                (n, 4)
            }
            127 => {
                self.need(10).await.map_err(WsError::Io)?;
                let mut b = [0u8; 8];
                b.copy_from_slice(&self.buf[2..10]);
                let n = u64::from_be_bytes(b);
                if n < 65536 {
                    return Err(violation(
                        PROTOCOL_ERROR,
                        "invalid data frame length (not using minimal length encoding)",
                    ));
                }
                (usize::try_from(n).unwrap_or(usize::MAX), 10)
            }
            n => (n, 2),
        };
        if len > MAX_MESSAGE {
            return Err(violation(
                TOO_BIG,
                format!("Max frame length of {MAX_MESSAGE} has been exceeded."),
            ));
        }
        self.need(header + 4 + len).await.map_err(WsError::Io)?;
        let mask = [
            self.buf[header],
            self.buf[header + 1],
            self.buf[header + 2],
            self.buf[header + 3],
        ];
        let mut payload: Vec<u8> = self
            .buf
            .drain(..header + 4 + len)
            .skip(header + 4)
            .collect();
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i & 3];
        }
        Ok((fin, opcode, payload))
    }
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    let crlf = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4);
    let lf = buf.windows(2).position(|w| w == b"\n\n").map(|i| i + 2);
    match (crlf, lf) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

// Validates a close payload like netty checkCloseFrameBody.
fn check_close(payload: &[u8]) -> Result<(), WsError> {
    if payload.is_empty() {
        return Ok(());
    }
    let code = i16::from_be_bytes([payload[0], payload[1]]);
    if !valid_close_code(code) {
        return Err(violation(
            PROTOCOL_ERROR,
            format!("Invalid close frame getStatus code: {code}"),
        ));
    }
    if std::str::from_utf8(&payload[2..]).is_err() {
        return Err(violation(INVALID_DATA, "bytes are not UTF-8"));
    }
    Ok(())
}

fn valid_close_code(code: i16) -> bool {
    code < 0 || (1000..=1003).contains(&code) || (1007..=1014).contains(&code) || code >= 3000
}

/// An unmasked server frame with the final bit set.
pub fn frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 10);
    out.push(0x80 | opcode);
    match payload.len() {
        n if n < 126 => out.push(n as u8),
        n if n <= 0xffff => {
            out.push(126);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
        n => {
            out.push(127);
            out.extend_from_slice(&(n as u64).to_be_bytes());
        }
    }
    out.extend_from_slice(payload);
    out
}

pub fn text_frame(text: &str) -> Vec<u8> {
    frame(0x1, text.as_bytes())
}

/// A close frame with a code and reason.
pub fn close_frame(code: u16, reason: &str) -> Vec<u8> {
    let mut payload = code.to_be_bytes().to_vec();
    payload.extend_from_slice(reason.as_bytes());
    frame(0x8, &payload)
}

/// Whether a secret has the vanilla form of 40 letters and digits.
pub fn valid_secret(secret: &str) -> bool {
    secret.len() == 40 && secret.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// The token check of the vanilla AuthenticationHandler.
pub struct Auth {
    secret: String,
    origins: HashSet<String>,
}

impl Auth {
    /// A check for one secret and a comma separated origin list.
    pub fn new(secret: &str, allowed_origins: &str) -> Self {
        Self {
            secret: secret.to_owned(),
            origins: allowed_origins.split(',').map(str::to_owned).collect(),
        }
    }

    /// Whether the token came in the subprotocol header, or the reason it is refused.
    pub fn check(&self, req: &Request) -> Result<bool, &'static str> {
        if let Some(token) = req
            .header("Authorization")
            .and_then(|h| h.strip_prefix(BEARER_PREFIX))
        {
            return if self.valid_key(token.trim()) {
                Ok(false)
            } else {
                Err("Invalid API key")
            };
        }
        let Some(token) = req
            .header("Sec-WebSocket-Protocol")
            .and_then(|h| h.strip_prefix(SUBPROTOCOL_PREFIX))
        else {
            return Err("Missing API key");
        };
        let origin = req.header("Origin").unwrap_or("");
        if origin.is_empty() || !self.origins.contains(origin) {
            return Err("Origin Not Allowed");
        }
        if self.valid_key(token.trim()) {
            Ok(true)
        } else {
            Err("Invalid API key")
        }
    }

    /// Compares a key in time that depends only on its length, like MessageDigest.isEqual.
    pub fn valid_key(&self, supplied: &str) -> bool {
        let (a, b) = (supplied.as_bytes(), self.secret.as_bytes());
        if a.is_empty() || b.is_empty() {
            return false;
        }
        let mut diff = a.len() ^ b.len();
        for (i, x) in a.iter().enumerate() {
            let y = b[if i < b.len() { i } else { 0 }];
            diff |= usize::from(x ^ y);
        }
        diff == 0
    }
}

fn response(status: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\n");
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str(&format!("content-length: {}\r\n\r\n", body.len()));
    let mut out = out.into_bytes();
    out.extend_from_slice(body);
    out
}

/// The 401 answer of a refused token, after which the connection closes.
pub fn unauthorized(reason: &str) -> Vec<u8> {
    let body = format!("{{\"error\":\"Unauthorized\",\"message\":\"{reason}\"}}");
    response(
        "401 Unauthorized",
        &[
            ("content-type", "application/json"),
            ("connection", "close"),
        ],
        body.as_bytes(),
    )
}

/// The answer to a request head over the size limits.
pub fn bad_request() -> Vec<u8> {
    response("400 Bad Request", &[], b"")
}

/// The answer to a request body over the aggregation limit.
pub fn too_large() -> Vec<u8> {
    response("413 Request Entity Too Large", &[], b"")
}

/// The accept key of a client key.
pub fn accept_key(key: &str) -> String {
    use base64::Engine;
    let mut h = Sha1::new();
    h.update(key.as_bytes());
    h.update(ACCEPT_GUID.as_bytes());
    base64::engine::general_purpose::STANDARD.encode(h.finalize())
}

/// Upgrades an authenticated request on path slash, or the refusal after which the connection closes.
pub fn handshake(req: &Request, echo_protocol: bool) -> Result<Vec<u8>, Vec<u8>> {
    if req.uri != "/" {
        return Err(response("404 Not Found", &[], b""));
    }
    if req.method != "GET" {
        return Err(response("403 Forbidden", &[], b""));
    }
    if !matches!(req.header("Sec-WebSocket-Version"), Some("13" | "8" | "7")) {
        return Err(response(
            "426 Upgrade Required",
            &[("sec-websocket-version", "13")],
            b"",
        ));
    }
    let refuse = |why: &str| Err(response("400 Bad Request", &[], why.as_bytes()));
    if !req.has_token("Connection", "upgrade") {
        return refuse(
            "not a WebSocket request: a |Connection| header must includes a token 'Upgrade'",
        );
    }
    if !req.has_token("Upgrade", "websocket") {
        return refuse(
            "not a WebSocket request: a |Upgrade| header must containing the value 'websocket'",
        );
    }
    let Some(key) = req.header("Sec-WebSocket-Key") else {
        return refuse("not a WebSocket request: missing key");
    };
    let accept = accept_key(key);
    let mut out = format!(
        "HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nconnection: upgrade\r\nsec-websocket-accept: {accept}\r\n"
    );
    if echo_protocol {
        out.push_str(&format!("sec-websocket-protocol: {SUBPROTOCOL}\r\n"));
    }
    out.push_str("\r\n");
    Ok(out.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECRET: &str = "abcdefghijABCDEFGHIJ0123456789abcdefghij";

    fn req(lines: &[&str]) -> Request {
        let mut head = String::from("GET / HTTP/1.1\r\n");
        for l in lines {
            head.push_str(l);
            head.push_str("\r\n");
        }
        head.push_str("\r\n");
        Request::parse(head.as_bytes()).expect("head")
    }

    fn masked(fin: bool, opcode: u8, payload: &[u8]) -> Vec<u8> {
        let mask = [1u8, 2, 3, 4];
        let mut out = vec![if fin { 0x80 } else { 0 } | opcode];
        match payload.len() {
            n if n < 126 => out.push(0x80 | n as u8),
            n if n <= 0xffff => {
                out.push(0x80 | 126);
                out.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                out.push(0x80 | 127);
                out.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        out.extend_from_slice(&mask);
        out.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i & 3]));
        out
    }

    fn read(bytes: Vec<u8>) -> Vec<Result<Message, String>> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        rt.block_on(async move {
            let mut r = Reader::new(&bytes[..]);
            let mut out = Vec::new();
            loop {
                match r.message().await {
                    Ok(m) => out.push(Ok(m)),
                    Err(WsError::Io(_)) => return out,
                    Err(WsError::Protocol(code, why)) => {
                        out.push(Err(format!("{code} {why}")));
                        return out;
                    }
                    Err(WsError::TooLong) => {
                        out.push(Err("too long".into()));
                        return out;
                    }
                }
            }
        })
    }

    #[test]
    fn secret_shape_like_vanilla() {
        assert!(valid_secret(SECRET));
        assert!(!valid_secret(""));
        assert!(!valid_secret(&SECRET[1..]));
        assert!(!valid_secret(&format!("{}-", &SECRET[1..])));
    }

    #[test]
    fn bearer_and_subprotocol_tokens() {
        let auth = Auth::new(SECRET, "https://panel.example,http://localhost:3000");
        let bearer = format!("Authorization: Bearer {SECRET}");
        assert_eq!(auth.check(&req(&[&bearer])), Ok(false));
        assert_eq!(
            auth.check(&req(&["Authorization: Bearer nope"])),
            Err("Invalid API key")
        );
        assert_eq!(auth.check(&req(&[])), Err("Missing API key"));
        assert_eq!(
            auth.check(&req(&["Authorization: Basic abc"])),
            Err("Missing API key")
        );
        let proto = format!("Sec-WebSocket-Protocol: minecraft-v1, {SECRET}");
        assert_eq!(
            auth.check(&req(&[&proto, "Origin: https://panel.example"])),
            Ok(true)
        );
        assert_eq!(auth.check(&req(&[&proto])), Err("Origin Not Allowed"));
        assert_eq!(
            auth.check(&req(&[&proto, "Origin: https://evil.example"])),
            Err("Origin Not Allowed")
        );
        assert_eq!(
            auth.check(&req(&[
                "Sec-WebSocket-Protocol: minecraft-v1,bad",
                "Origin: http://localhost:3000"
            ])),
            Err("Invalid API key")
        );
        // The header token wins over the subprotocol one.
        assert_eq!(
            auth.check(&req(&["Authorization: Bearer x", &proto])),
            Err("Invalid API key")
        );
        assert!(!auth.valid_key(""));
        assert!(!auth.valid_key(&SECRET[..39]));
        assert!(!auth.valid_key(&format!("{SECRET}a")));
    }

    #[test]
    fn unauthorized_body_like_vanilla() {
        let r = String::from_utf8(unauthorized("Missing API key")).expect("utf8");
        assert!(r.starts_with("HTTP/1.1 401 Unauthorized\r\n"));
        assert!(r.contains("content-type: application/json\r\n"));
        assert!(r.contains("connection: close\r\n"));
        assert!(
            r.ends_with("\r\n\r\n{\"error\":\"Unauthorized\",\"message\":\"Missing API key\"}")
        );
    }

    #[test]
    fn handshake_accepts_and_refuses() {
        // The sample key of RFC 6455.
        assert_eq!(
            accept_key("dGhlIHNhbXBsZSBub25jZQ=="),
            "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
        );
        let good = [
            "Upgrade: websocket",
            "Connection: keep-alive, Upgrade",
            "Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==",
            "Sec-WebSocket-Version: 13",
        ];
        let ok = String::from_utf8(handshake(&req(&good), true).expect("upgrade")).expect("utf8");
        assert!(ok.starts_with("HTTP/1.1 101 Switching Protocols\r\n"));
        assert!(ok.contains("sec-websocket-accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n"));
        assert!(ok.contains("sec-websocket-protocol: minecraft-v1\r\n"));
        let plain =
            String::from_utf8(handshake(&req(&good), false).expect("upgrade")).expect("utf8");
        assert!(!plain.contains("sec-websocket-protocol"));
        let status = |r: Result<Vec<u8>, Vec<u8>>| {
            let b = r.expect_err("refused");
            String::from_utf8(b).expect("utf8")[9..12].to_owned()
        };
        assert_eq!(status(handshake(&req(&good[1..]), false)), "400");
        assert_eq!(
            status(handshake(&req(&[good[0], good[2], good[3]]), false)),
            "400"
        );
        assert_eq!(status(handshake(&req(&good[..3]), false)), "426");
        assert_eq!(
            status(handshake(&req(&[good[0], good[1], good[3]]), false)),
            "400"
        );
        let mut post = req(&good);
        post.method = "POST".into();
        assert_eq!(status(handshake(&post, false)), "403");
        let mut path = req(&good);
        path.uri = "/x".into();
        assert_eq!(status(handshake(&path, false)), "404");
    }

    #[test]
    fn frames_and_continuations() {
        let mut bytes = masked(true, 1, b"{\"a\":1}");
        bytes.extend(masked(false, 1, b"hel"));
        bytes.extend(masked(true, 9, b"p"));
        bytes.extend(masked(true, 0, b"lo"));
        bytes.extend(masked(true, 2, &[1, 2]));
        bytes.extend(masked(true, 8, &1000u16.to_be_bytes()));
        let got = read(bytes);
        assert_eq!(
            got,
            vec![
                Ok(Message::Text("{\"a\":1}".into())),
                Ok(Message::Ping(b"p".to_vec())),
                Ok(Message::Text("hello".into())),
                Ok(Message::Binary(vec![1, 2])),
                Ok(Message::Close(1000u16.to_be_bytes().to_vec())),
            ]
        );
        let big = "x".repeat(70000);
        let got = read(masked(true, 1, big.as_bytes()));
        assert_eq!(
            got,
            vec![Err(
                "1009 Max frame length of 65536 has been exceeded.".into()
            )]
        );
        let mut two = masked(false, 1, &[b'a'; 40000]);
        two.extend(masked(true, 0, &[b'a'; 40000]));
        assert_eq!(read(two), vec![Err("too long".into())]);
    }

    #[test]
    fn broken_frames_close_like_netty() {
        let first = |b: Vec<u8>| read(b).pop().expect("one").expect_err("broken");
        let mut unmasked = masked(true, 1, b"x");
        unmasked[1] &= 0x7f;
        unmasked.drain(2..6);
        assert!(first(unmasked).starts_with("1002 received a frame that is not masked"));
        assert!(first(masked(true, 0, b"x")).contains("outside fragmented message"));
        assert!(first(masked(true, 3, b"x")).contains("reserved opcode 3"));
        assert!(first(masked(false, 9, b"x")).contains("fragmented control frame"));
        assert!(first(masked(true, 1, &[0xff, 0xfe])).starts_with("1007"));
        assert!(first(masked(true, 8, &999u16.to_be_bytes())).contains("getStatus code: 999"));
        let mut rsv = masked(true, 1, b"x");
        rsv[0] |= 0x40;
        assert!(first(rsv).contains("RSV:4"));
        let mut a = masked(false, 1, b"a");
        a.extend(masked(true, 1, b"b"));
        assert!(first(a).contains("non-continuation"));
    }

    #[test]
    fn request_head_and_body() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("runtime");
        rt.block_on(async {
            let mut bytes = b"GET / HTTP/1.1\r\nHost: x\r\nContent-Length: 3\r\n\r\nabc".to_vec();
            bytes.extend(masked(true, 1, b"hi"));
            let mut r = Reader::new(&bytes[..]);
            let req = r.request().await.expect("request");
            assert_eq!(req.header("host"), Some("x"));
            assert_eq!(
                r.message().await.expect("message"),
                Message::Text("hi".into())
            );
            let big = b"POST / HTTP/1.1\r\nContent-Length: 70000\r\n\r\n".to_vec();
            assert!(matches!(
                Reader::new(&big[..]).request().await,
                Err(HttpError::TooLarge)
            ));
            let junk = vec![b'a'; MAX_HEAD + 10];
            assert!(matches!(
                Reader::new(&junk[..]).request().await,
                Err(HttpError::BadRequest)
            ));
        });
    }
}
