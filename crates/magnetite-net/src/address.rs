// Clients may add properties after the host name of an address, like a URL query.

/// Splits a handshake host into the host name and the query after the question mark.
pub fn split(host: &str) -> (&str, &str) {
    host.split_once('?').unwrap_or((host, ""))
}

/// The value of a query key, the last one when it repeats, like vanilla.
pub fn get(query: &str, key: &str) -> Option<String> {
    let mut found = None;
    for part in query.split('&') {
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        if decode(k).as_deref() == Some(key) {
            found = decode(v);
        }
    }
    found
}

/// True when the connection id is one of the allowed ones, or when none are set.
pub fn allowed(query: &str, ids: &[String]) -> bool {
    if ids.is_empty() {
        return true;
    }
    get(query, "_id").is_some_and(|id| ids.contains(&id))
}

/// Splits the allowed-connection-ids property on commas, dropping empty entries.
pub fn parse_ids(list: &str) -> Vec<String> {
    list.split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

// Undoes URL form encoding, None for a broken escape like the Java decoder throws for.
fn decode(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        match b {
            b'+' => out.push(b' '),
            b'%' => {
                let hi = char::from(bytes.next()?).to_digit(16)?;
                let lo = char::from(bytes.next()?).to_digit(16)?;
                out.push((hi * 16 + lo) as u8);
            }
            _ => out.push(b),
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_reads_properties() {
        assert_eq!(split("play.example"), ("play.example", ""));
        let (host, query) = split("play.example?_id=a%20b&x&_o=other:25565&_id=c+d");
        assert_eq!(host, "play.example");
        assert_eq!(get(query, "_id").as_deref(), Some("c d"));
        assert_eq!(get(query, "x").as_deref(), Some(""));
        assert_eq!(get(query, "_o").as_deref(), Some("other:25565"));
        assert_eq!(get(query, "missing"), None);
        assert_eq!(get("_id=%zz", "_id"), None);
    }

    #[test]
    fn ids_gate_connections() {
        let ids = parse_ids("lobby,,survival");
        assert_eq!(ids, ["lobby", "survival"]);
        assert!(allowed("", &[]));
        assert!(allowed("_id=survival", &ids));
        assert!(!allowed("_id=creative", &ids));
        assert!(!allowed("", &ids));
    }
}
