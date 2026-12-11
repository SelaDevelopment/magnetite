use crate::Tag;
use std::fmt::{self, Display, Formatter, Write};

fn bare(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+'))
}

fn quoted(f: &mut Formatter<'_>, s: &str) -> fmt::Result {
    f.write_char('"')?;
    for c in s.chars() {
        match c {
            '"' => f.write_str("\\\"")?,
            '\\' => f.write_str("\\\\")?,
            '\n' => f.write_str("\\n")?,
            _ => f.write_char(c)?,
        }
    }
    f.write_char('"')
}

fn join<T>(
    f: &mut Formatter<'_>,
    items: &[T],
    mut each: impl FnMut(&mut Formatter<'_>, &T) -> fmt::Result,
) -> fmt::Result {
    for (i, it) in items.iter().enumerate() {
        if i > 0 {
            f.write_char(',')?;
        }
        each(f, it)?;
    }
    Ok(())
}

impl Display for Tag {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Tag::Byte(v) => write!(f, "{v}b"),
            Tag::Short(v) => write!(f, "{v}s"),
            Tag::Int(v) => write!(f, "{v}"),
            Tag::Long(v) => write!(f, "{v}L"),
            Tag::Float(v) => write!(f, "{v}f"),
            Tag::Double(v) => write!(f, "{v}d"),
            Tag::String(s) => quoted(f, s),
            Tag::ByteArray(v) => {
                f.write_str("[B;")?;
                join(f, v, |f, x| write!(f, "{x}B"))?;
                f.write_char(']')
            }
            Tag::IntArray(v) => {
                f.write_str("[I;")?;
                join(f, v, |f, x| write!(f, "{x}"))?;
                f.write_char(']')
            }
            Tag::LongArray(v) => {
                f.write_str("[L;")?;
                join(f, v, |f, x| write!(f, "{x}L"))?;
                f.write_char(']')
            }
            Tag::List(v) => {
                f.write_char('[')?;
                join(f, v, |f, x| write!(f, "{x}"))?;
                f.write_char(']')
            }
            Tag::Compound(c) => {
                f.write_char('{')?;
                for (i, (k, v)) in c.iter().enumerate() {
                    if i > 0 {
                        f.write_char(',')?;
                    }
                    if bare(k) {
                        f.write_str(k)?;
                    } else {
                        quoted(f, k)?;
                    }
                    write!(f, ":{v}")?;
                }
                f.write_char('}')
            }
        }
    }
}
