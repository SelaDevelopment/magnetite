use crate::lang::text;
use magnetite_nbt::{Compound, Tag};
use magnetite_text::{Component, NamedColor};

/// Parses a whole text as one tag.
pub fn parse(s: &str) -> Result<Tag, String> {
    let mut p = Parser { s, i: 0 };
    let t = p.value()?;
    p.ws();
    if p.i < s.len() {
        return Err(format!("Trailing data at {}", p.i));
    }
    Ok(t)
}

/// Parses a whole text as a compound.
pub fn parse_compound(s: &str) -> Result<Compound, String> {
    match parse(s)? {
        Tag::Compound(c) => Ok(c),
        _ => Err("Expected compound".into()),
    }
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
}

fn unquoted_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+')
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s[self.i..].chars().next()
    }

    fn ws(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: char) -> bool {
        self.ws();
        if self.peek() == Some(c) {
            self.i += c.len_utf8();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, c: char) -> Result<(), String> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(format!("Expected '{c}' at {}", self.i))
        }
    }

    fn value(&mut self) -> Result<Tag, String> {
        self.ws();
        match self.peek() {
            Some('{') => self.compound().map(Tag::Compound),
            Some('[') => self.list(),
            Some('"' | '\'') => self.quoted().map(Tag::String),
            Some(_) => {
                let start = self.i;
                while self.peek().is_some_and(unquoted_char) {
                    self.i += 1;
                }
                if start == self.i {
                    return Err(format!("Unexpected character at {}", self.i));
                }
                Ok(scalar(&self.s[start..self.i]))
            }
            None => Err("Expected value".into()),
        }
    }

    fn quoted(&mut self) -> Result<String, String> {
        let q = self.peek().unwrap_or('"');
        self.i += 1;
        let mut out = String::new();
        loop {
            let c = self.peek().ok_or("Unclosed string")?;
            self.i += c.len_utf8();
            if c == q {
                return Ok(out);
            }
            if c != '\\' {
                out.push(c);
                continue;
            }
            let e = self.peek().ok_or("Unclosed string")?;
            self.i += e.len_utf8();
            match e {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                's' => out.push(' '),
                'x' | 'u' | 'U' => {
                    let n = match e {
                        'x' => 2,
                        'u' => 4,
                        _ => 8,
                    };
                    let hex = self.s.get(self.i..self.i + n).ok_or("Bad escape")?;
                    let v = u32::from_str_radix(hex, 16).map_err(|_| "Bad escape")?;
                    out.push(char::from_u32(v).ok_or("Bad escape")?);
                    self.i += n;
                }
                '\\' | '"' | '\'' => out.push(e),
                _ => return Err(format!("Invalid escape '{e}'")),
            }
        }
    }

    fn key(&mut self) -> Result<String, String> {
        self.ws();
        match self.peek() {
            Some('"' | '\'') => self.quoted(),
            _ => {
                let start = self.i;
                while self.peek().is_some_and(unquoted_char) {
                    self.i += 1;
                }
                if start == self.i {
                    return Err(format!("Expected key at {}", self.i));
                }
                Ok(self.s[start..self.i].to_owned())
            }
        }
    }

    fn compound(&mut self) -> Result<Compound, String> {
        self.expect('{')?;
        let mut out = Compound::new();
        if self.eat('}') {
            return Ok(out);
        }
        loop {
            let k = self.key()?;
            self.expect(':')?;
            let v = self.value()?;
            out.insert(k, v);
            if self.eat(',') {
                if self.eat('}') {
                    return Ok(out);
                }
                continue;
            }
            self.expect('}')?;
            return Ok(out);
        }
    }

    fn list(&mut self) -> Result<Tag, String> {
        self.expect('[')?;
        let save = self.i;
        self.ws();
        let kind = match self.s[self.i..].chars().next() {
            Some(c @ ('B' | 'I' | 'L')) if self.s[self.i + 1..].trim_start().starts_with(';') => {
                Some(c)
            }
            _ => None,
        };
        if let Some(k) = kind {
            self.i += 1;
            self.expect(';')?;
            let mut items = Vec::new();
            if !self.eat(']') {
                loop {
                    items.push(self.value()?);
                    if self.eat(',') {
                        if self.eat(']') {
                            break;
                        }
                        continue;
                    }
                    self.expect(']')?;
                    break;
                }
            }
            let bad = || "Invalid array element".to_owned();
            return match k {
                'B' => items
                    .iter()
                    .map(|t| t.as_i64().map(|v| v as i8).ok_or_else(bad))
                    .collect::<Result<_, _>>()
                    .map(Tag::ByteArray),
                'I' => items
                    .iter()
                    .map(|t| t.as_i64().map(|v| v as i32).ok_or_else(bad))
                    .collect::<Result<_, _>>()
                    .map(Tag::IntArray),
                _ => items
                    .iter()
                    .map(|t| t.as_i64().ok_or_else(bad))
                    .collect::<Result<_, _>>()
                    .map(Tag::LongArray),
            };
        }
        self.i = save;
        let mut items = Vec::new();
        if self.eat(']') {
            return Ok(Tag::List(items));
        }
        loop {
            items.push(self.value()?);
            if self.eat(',') {
                if self.eat(']') {
                    break;
                }
                continue;
            }
            self.expect(']')?;
            break;
        }
        Ok(Tag::List(items))
    }
}

// Number with suffix, boolean, or plain string for an unquoted token.
fn scalar(t: &str) -> Tag {
    match t {
        "true" => return Tag::Byte(1),
        "false" => return Tag::Byte(0),
        _ => {}
    }
    number(t).unwrap_or_else(|| Tag::String(t.to_owned()))
}

fn number(t: &str) -> Option<Tag> {
    let clean: String = t.chars().filter(|&c| c != '_').collect();
    let (sign, body) = match clean.strip_prefix('-') {
        Some(r) => (-1i64, r),
        None => (1, clean.strip_prefix('+').unwrap_or(&clean)),
    };
    if !body.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let last = body.chars().last()?;
    let (main, suffix) = if "bBsSlLfFdD".contains(last) && body.len() > 1 {
        (&body[..body.len() - 1], Some(last.to_ascii_lowercase()))
    } else {
        (body, None)
    };
    let is_float = main.contains('.') || main.contains(['e', 'E']);
    if is_float || matches!(suffix, Some('f' | 'd')) {
        let v: f64 = main.parse().ok()?;
        let v = v * sign as f64;
        return match suffix {
            Some('f') => Some(Tag::Float(v as f32)),
            Some('d') | None => Some(Tag::Double(v)),
            _ => None,
        };
    }
    let (digits, radix) = if let Some(h) = main.strip_prefix("0x").or(main.strip_prefix("0X")) {
        (h, 16)
    } else if let Some(b) = main.strip_prefix("0b").or(main.strip_prefix("0B")) {
        (b, 2)
    } else {
        (main, 10)
    };
    let v = i64::from_str_radix(digits, radix).ok()?.checked_mul(sign)?;
    match suffix {
        Some('b') => i8::try_from(v).ok().map(Tag::Byte),
        Some('s') => i16::try_from(v).ok().map(Tag::Short),
        Some('l') => Some(Tag::Long(v)),
        None => i32::try_from(v).ok().map(Tag::Int),
        _ => None,
    }
}

/// Partial compare like vanilla, a pattern matches when all its entries are in the value.
pub fn matches(pattern: &Tag, actual: Option<&Tag>) -> bool {
    let Some(actual) = actual else {
        return false;
    };
    if std::mem::discriminant(pattern) != std::mem::discriminant(actual) {
        return false;
    }
    match (pattern, actual) {
        (Tag::Compound(p), Tag::Compound(a)) => {
            a.len() >= p.len() && p.iter().all(|(k, v)| matches(v, a.get(k)))
        }
        (Tag::List(p), Tag::List(a)) => {
            if p.is_empty() {
                return a.is_empty();
            }
            a.len() >= p.len() && p.iter().all(|e| a.iter().any(|x| matches(e, Some(x))))
        }
        _ => pattern == actual,
    }
}

/// Recursive merge of a compound into another, like vanilla CompoundTag merge.
pub fn merge(into: &mut Compound, other: &Compound) {
    for (k, v) in other {
        match (v, into.get_mut(k)) {
            (Tag::Compound(o), Some(Tag::Compound(t))) => merge(t, o),
            _ => {
                into.insert(k.clone(), v.clone());
            }
        }
    }
}

/// Whether a tag nests deeper than vanilla allows.
pub fn too_deep(t: &Tag, depth: usize) -> bool {
    if depth >= 512 {
        return true;
    }
    match t {
        Tag::Compound(c) => c.values().any(|v| too_deep(v, depth + 1)),
        Tag::List(l) => l.iter().any(|v| too_deep(v, depth + 1)),
        _ => false,
    }
}

fn quote(s: &str) -> String {
    let q = if s.contains('"') && !s.contains('\'') {
        '\''
    } else {
        '"'
    };
    let mut out = String::new();
    out.push(q);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

fn colored(s: impl Into<String>, c: NamedColor) -> Component {
    text(s).color(c)
}

/// Colored single line form of a tag like data get prints.
pub fn pretty(t: &Tag) -> Component {
    let mut out = text("");
    visit(t, &mut out, 0);
    out
}

fn num(out: &mut Component, v: String, suffix: &str) {
    out.extra.push(colored(v, NamedColor::Gold));
    if !suffix.is_empty() {
        out.extra.push(colored(suffix, NamedColor::Red));
    }
}

fn array<T>(
    out: &mut Component,
    prefix: &str,
    data: &[T],
    f: impl Fn(&T) -> (String, &'static str),
) {
    out.extra.push(text("["));
    out.extra.push(colored(prefix, NamedColor::Red));
    out.extra.push(text(";"));
    for (i, v) in data.iter().take(128).enumerate() {
        out.extra.push(text(" "));
        let (s, suffix) = f(v);
        num(out, s, suffix);
        if i != data.len() - 1 {
            out.extra.push(text(","));
        }
    }
    if data.len() > 128 {
        out.extra.push(colored("<...>", NamedColor::Gray));
    }
    out.extra.push(text("]"));
}

fn visit(t: &Tag, out: &mut Component, depth: usize) {
    match t {
        Tag::Byte(v) => num(out, v.to_string(), "b"),
        Tag::Short(v) => num(out, v.to_string(), "s"),
        Tag::Int(v) => num(out, v.to_string(), ""),
        Tag::Long(v) => num(out, v.to_string(), "L"),
        Tag::Float(v) => num(out, java_float(*v as f64, true), "f"),
        Tag::Double(v) => num(out, java_float(*v, false), "d"),
        Tag::String(s) => {
            let q = quote(s);
            let inner = &q[1..q.len() - 1];
            out.extra.push(text(&q[..1]));
            out.extra.push(colored(inner, NamedColor::Green));
            out.extra.push(text(&q[..1]));
        }
        Tag::ByteArray(a) => array(out, "B", a, |v| (v.to_string(), "b")),
        Tag::IntArray(a) => array(out, "I", a, |v| (v.to_string(), "")),
        Tag::LongArray(a) => array(out, "L", a, |v| (v.to_string(), "L")),
        Tag::List(l) => {
            out.extra.push(text("["));
            if depth >= 64 && !l.is_empty() {
                out.extra.push(colored("<...>", NamedColor::Gray));
            } else {
                for (i, e) in l.iter().enumerate() {
                    if i != 0 {
                        out.extra.push(text(", "));
                    }
                    visit(e, out, depth + 1);
                }
            }
            out.extra.push(text("]"));
        }
        Tag::Compound(c) => {
            out.extra.push(text("{"));
            if depth >= 64 && !c.is_empty() {
                out.extra.push(colored("<...>", NamedColor::Gray));
            } else {
                for (i, (k, v)) in c.iter().enumerate() {
                    if i != 0 {
                        out.extra.push(text(", "));
                    }
                    let simple = !k.is_empty()
                        && k.chars().all(|c| {
                            c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-')
                        });
                    if simple {
                        out.extra.push(colored(k.as_str(), NamedColor::Aqua));
                    } else {
                        let q = quote(k);
                        out.extra.push(text(&q[..1]));
                        out.extra
                            .push(colored(&q[1..q.len() - 1], NamedColor::Aqua));
                        out.extra.push(text(&q[..1]));
                    }
                    out.extra.push(text(": "));
                    visit(v, out, depth + 1);
                }
            }
            out.extra.push(text("}"));
        }
    }
}

/// Java style Double and Float to string.
pub fn java_float(v: f64, single: bool) -> String {
    if v.is_nan() {
        return "NaN".into();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let s = if single {
        format!("{:?}", v as f32)
    } else {
        format!("{v:?}")
    };
    if s.contains('e') || s.contains('E') {
        return s;
    }
    let a = v.abs();
    if a != 0.0 && !(1e-3..1e7).contains(&a) {
        let e = if single {
            format!("{:e}", v as f32)
        } else {
            format!("{v:e}")
        };
        return match e.split_once('e') {
            Some((m, x)) => {
                let m = if m.contains('.') {
                    m.to_owned()
                } else {
                    format!("{m}.0")
                };
                format!("{m}E{x}")
            }
            None => e,
        };
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_values() {
        let c = parse_compound(
            "{a:1,b:2b,c:3s,d:4L,e:1.5f,f:2.5,g:\"x y\",h:[1,2],i:[I;1,2],j:true,k:{}}",
        )
        .unwrap();
        assert_eq!(c["a"], Tag::Int(1));
        assert_eq!(c["b"], Tag::Byte(2));
        assert_eq!(c["c"], Tag::Short(3));
        assert_eq!(c["d"], Tag::Long(4));
        assert_eq!(c["e"], Tag::Float(1.5));
        assert_eq!(c["f"], Tag::Double(2.5));
        assert_eq!(c["g"], Tag::String("x y".into()));
        assert_eq!(c["i"], Tag::IntArray(vec![1, 2]));
        assert_eq!(c["j"], Tag::Byte(1));
        assert!(parse("{a:").is_err());
        assert_eq!(parse("hello").unwrap(), Tag::String("hello".into()));
    }

    #[test]
    fn partial_matching() {
        let a = parse("{a:1,b:[{x:1},{x:2}]}").unwrap();
        assert!(matches(&parse("{b:[{x:2}]}").unwrap(), Some(&a)));
        assert!(!matches(&parse("{a:1b}").unwrap(), Some(&a)));
    }

    #[test]
    fn floats_print_like_java() {
        assert_eq!(java_float(1.0, false), "1.0");
        assert_eq!(java_float(1.5, true), "1.5");
        assert_eq!(java_float(1e10, false), "1.0E10");
    }
}
