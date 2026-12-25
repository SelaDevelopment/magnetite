use crate::lang::text;
use crate::reader::{ReadResult, Reader};
use crate::snbt_grammar;
use magnetite_nbt::{Compound, Tag};
use magnetite_text::{Component, NamedColor};

/// Parses a whole text as one tag.
pub fn parse(s: &str) -> ReadResult<Tag> {
    let mut r = Reader::new(s, 0);
    let tag = snbt_grammar::read(&mut r)?;
    r.skip_ws();
    if r.can_read() {
        return Err(r.error("argument.nbt.trailing"));
    }
    Ok(tag)
}

/// Parses a whole text as a compound.
pub fn parse_compound(s: &str) -> ReadResult<Compound> {
    match parse(s)? {
        Tag::Compound(c) => Ok(c),
        _ => Err(Reader::new(s, s.len()).error("argument.nbt.expected.compound")),
    }
}

/// Reads a compound and leaves the cursor behind it.
pub fn read_compound(r: &mut Reader) -> ReadResult<Compound> {
    match snbt_grammar::read(r)? {
        Tag::Compound(c) => Ok(c),
        _ => Err(r.error("argument.nbt.expected.compound")),
    }
}

/// Lets item definitions outside this crate read the snbt text inside them.
pub fn share_parser() {
    magnetite_entity::item_sub::set_snbt_parser(|s| parse_compound(s).ok());
}

/// A pattern matches when all its entries are in the value.
pub use magnetite_entity::item_sub::nbt_matches as matches;

/// Recursive merge of a compound into another.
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
    fn deep_nesting_is_an_error() {
        let deep = |n: usize| format!("{}{}", "[".repeat(n), "]".repeat(n));
        assert!(parse(&deep(500)).is_ok());
        assert!(parse(&deep(100_000)).is_err());
    }

    #[test]
    fn partial_matching() {
        let a = parse("{a:1,b:[{x:1},{x:2}]}").unwrap();
        assert!(matches(&parse("{b:[{x:2}]}").unwrap(), Some(&a)));
        assert!(!matches(&parse("{a:1b}").unwrap(), Some(&a)));
    }
}
