use crate::lang::text;
use crate::reader::{ParseError, ReadResult, Reader, unquoted_char};
use magnetite_nbt::{Compound, Tag};

const MAX_DEPTH: usize = 512;

/// Reads one tag and leaves the cursor behind it.
pub fn read(r: &mut Reader) -> ReadResult<Tag> {
    let mut g = Grammar {
        s: r.s,
        i: r.pos,
        depth: 0,
        far: None,
    };
    let tag = g.literal();
    match tag {
        Some(t) => {
            r.pos = g.i;
            Ok(t)
        }
        None => Err(g.problem()),
    }
}

enum Arg {
    None,
    Fixed(&'static str),
    Text(String),
}

// The first error at the furthest place the grammar reached.
struct Problem {
    at: usize,
    key: &'static str,
    arg: Arg,
}

struct Grammar<'a> {
    s: &'a str,
    i: usize,
    depth: usize,
    far: Option<Problem>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Byte,
    Short,
    Int,
    Long,
}

struct Int<'a> {
    minus: bool,
    radix: u32,
    digits: &'a str,
    signed: Option<bool>,
    kind: Option<Kind>,
}

fn starts_number(c: char) -> bool {
    c.is_ascii_digit() || matches!(c, '+' | '-' | '.')
}

fn clean(minus: bool, digits: &str) -> String {
    let sign = minus.then_some('-');
    sign.into_iter()
        .chain(digits.chars().filter(|&c| c != '_'))
        .collect()
}

impl<'a> Grammar<'a> {
    fn problem(self) -> ParseError {
        let Some(p) = self.far else {
            return ParseError::new(self.i, "argument.nbt.expected.value", vec![]);
        };
        let args = match p.arg {
            Arg::None => vec![],
            Arg::Fixed(t) => vec![text(t)],
            Arg::Text(t) => vec![text(t)],
        };
        ParseError::new(p.at, p.key, args)
    }

    fn fail<T>(&mut self, at: usize, key: &'static str, arg: Arg) -> Option<T> {
        if self.far.as_ref().is_none_or(|p| at > p.at) {
            self.far = Some(Problem { at, key, arg });
        }
        None
    }

    fn bad<T>(&mut self, key: &'static str) -> Option<T> {
        self.fail(self.i, key, Arg::None)
    }

    fn peek(&self) -> Option<char> {
        self.s[self.i..].chars().next()
    }

    fn ws(&mut self) {
        while let Some(c) = self.peek().filter(|c| c.is_whitespace()) {
            self.i += c.len_utf8();
        }
    }

    // Reads one of some chars after white space.
    fn one(&mut self, any: &[char], shown: &'static str) -> Option<char> {
        let start = self.i;
        self.ws();
        match self.peek().filter(|c| any.contains(c)) {
            Some(c) => {
                self.i += c.len_utf8();
                Some(c)
            }
            None => {
                let at = self.i;
                self.i = start;
                self.fail(at, "argument.literal.incorrect", Arg::Fixed(shown))
            }
        }
    }

    // Runs a step and goes back when it fails.
    fn attempt<T>(&mut self, step: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let start = self.i;
        let found = step(self);
        if found.is_none() {
            self.i = start;
        }
        found
    }

    fn literal(&mut self) -> Option<Tag> {
        if self.depth > MAX_DEPTH {
            return self.bad("arguments.nbtpath.too_deep");
        }
        self.ws();
        match self.peek() {
            Some(c) if starts_number(c) => {
                if let Some(t) = self.attempt(Self::float) {
                    return Some(t);
                }
                if let Some(n) = self.attempt(Self::integer) {
                    let kind = n.kind.unwrap_or(Kind::Int);
                    return self.make(&n, kind);
                }
                self.attempt(Self::word)
            }
            Some('"' | '\'') => self.quoted().map(Tag::String),
            Some('{') => self.nested(Self::compound),
            Some('[') => self.nested(Self::list),
            _ => self.attempt(Self::word),
        }
    }

    fn nested<T>(&mut self, step: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        self.depth += 1;
        let found = step(self);
        self.depth -= 1;
        found
    }

    fn sign(&mut self) -> Option<bool> {
        let plus = self.one(&['+'], "+").map(|_| false);
        plus.or_else(|| self.one(&['-'], "-").map(|_| true))
    }

    fn digits(&mut self, radix: u32, missing: &'static str) -> Option<&'a str> {
        self.ws();
        let start = self.i;
        while self.peek().is_some_and(|c| c == '_' || c.is_digit(radix)) {
            self.i += 1;
        }
        let t = &self.s[start..self.i];
        if !t.is_empty() && !t.starts_with('_') && !t.ends_with('_') {
            return Some(t);
        }
        self.i = start;
        self.bad(if t.is_empty() {
            missing
        } else {
            "snbt.parser.underscore_not_allowed"
        })
    }

    fn decimal(&mut self) -> Option<&'a str> {
        self.attempt(|g| g.digits(10, "snbt.parser.expected_decimal_numeral"))
    }

    fn exponent(&mut self) -> Option<String> {
        self.attempt(|g| {
            g.one(&['e', 'E'], "e|E")?;
            let minus = g.sign().unwrap_or(false);
            Some(clean(minus, g.decimal()?))
        })
    }

    fn float_kind(&mut self) -> Option<char> {
        let single = self.one(&['f', 'F'], "f|F").map(|_| 'f');
        single.or_else(|| self.one(&['d', 'D'], "d|D").map(|_| 'd'))
    }

    fn float(&mut self) -> Option<Tag> {
        let minus = self.sign().unwrap_or(false);
        let whole = self.decimal();
        let (fraction, exponent, kind);
        if self.one(&['.'], ".").is_some() {
            fraction = self.decimal();
            if whole.is_none() && fraction.is_none() {
                return None;
            }
            exponent = self.exponent();
            kind = self.float_kind();
        } else {
            whole?;
            fraction = None;
            exponent = self.exponent();
            kind = self.float_kind();
            if exponent.is_none() && kind.is_none() {
                return None;
            }
        }
        let mut t = clean(minus, whole.unwrap_or("0"));
        t.push('.');
        t.push_str(&clean(false, fraction.unwrap_or("0")));
        if let Some(e) = exponent {
            t.push('e');
            t.push_str(&e);
        }
        let tag = if kind == Some('f') {
            t.parse()
                .ok()
                .filter(|v: &f32| v.is_finite())
                .map(Tag::Float)
        } else {
            t.parse()
                .ok()
                .filter(|v: &f64| v.is_finite())
                .map(Tag::Double)
        };
        tag.or_else(|| self.bad("snbt.parser.infinity_not_allowed"))
    }

    fn integer(&mut self) -> Option<Int<'a>> {
        let minus = self.sign().unwrap_or(false);
        let zero = self.i;
        let (radix, digits) = if self.one(&['0'], "0").is_some() {
            let zero = &self.s[zero..self.i];
            if self.one(&['x', 'X'], "x|X").is_some() {
                (16, self.digits(16, "snbt.parser.expected_hex_numeral")?)
            } else if let Some(bits) = self.attempt(|g| {
                g.one(&['b', 'B'], "b|B")?;
                g.digits(2, "snbt.parser.expected_binary_numeral")
            }) {
                (2, bits)
            } else if self.decimal().is_some() {
                return self.bad("snbt.parser.leading_zero_not_allowed");
            } else {
                (10, zero.trim_start())
            }
        } else {
            (10, self.decimal()?)
        };
        let (signed, kind) = match self.attempt(Self::suffix) {
            Some((signed, kind)) => (signed, Some(kind)),
            None => (None, None),
        };
        Some(Int {
            minus,
            radix,
            digits,
            signed,
            kind,
        })
    }

    fn suffix(&mut self) -> Option<(Option<bool>, Kind)> {
        let marked = |g: &mut Self, any: &[char], shown, signed| {
            g.attempt(|g| {
                g.one(any, shown)?;
                Some((Some(signed), g.int_kind()?))
            })
        };
        marked(self, &['u', 'U'], "u|U", false)
            .or_else(|| marked(self, &['s', 'S'], "s|S", true))
            .or_else(|| Some((None, self.int_kind()?)))
    }

    fn int_kind(&mut self) -> Option<Kind> {
        let byte = self.one(&['b', 'B'], "b|B").map(|_| Kind::Byte);
        byte.or_else(|| self.one(&['s', 'S'], "s|S").map(|_| Kind::Short))
            .or_else(|| self.one(&['i', 'I'], "i|I").map(|_| Kind::Int))
            .or_else(|| self.one(&['l', 'L'], "l|L").map(|_| Kind::Long))
    }

    fn make(&mut self, n: &Int, kind: Kind) -> Option<Tag> {
        let signed = n.signed.unwrap_or(n.radix == 10);
        if !signed && n.minus {
            return self.bad("snbt.parser.expected_non_negative_number");
        }
        let t = clean(n.minus, n.digits);
        let found = if signed {
            let v = i64::from_str_radix(&t, n.radix).ok();
            v.and_then(|v| match kind {
                Kind::Byte => v.try_into().ok().map(Tag::Byte),
                Kind::Short => v.try_into().ok().map(Tag::Short),
                Kind::Int => v.try_into().ok().map(Tag::Int),
                Kind::Long => Some(Tag::Long(v)),
            })
        } else {
            let v = u64::from_str_radix(&t, n.radix).ok();
            v.and_then(|v| match kind {
                Kind::Byte => u8::try_from(v).ok().map(|v| Tag::Byte(v as i8)),
                Kind::Short => u16::try_from(v).ok().map(|v| Tag::Short(v as i16)),
                Kind::Int => u32::try_from(v).ok().map(|v| Tag::Int(v as i32)),
                Kind::Long => Some(Tag::Long(v as i64)),
            })
        };
        let at = self.i;
        found.or_else(|| self.fail(at, "snbt.parser.number_parse_failure", Arg::Text(t)))
    }

    fn word(&mut self) -> Option<Tag> {
        let name = self.unquoted()?;
        let args = self.attempt(|g| {
            g.one(&['('], "(")?;
            let args = g.nested(|g| Some(g.separated(Self::literal)));
            g.one(&[')'], ")")?;
            args
        });
        if name.starts_with(starts_number) {
            return self.bad("snbt.parser.invalid_unquoted_start");
        }
        let Some(args) = args else {
            return Some(if name.eq_ignore_ascii_case("true") {
                Tag::Byte(1)
            } else if name.eq_ignore_ascii_case("false") {
                Tag::Byte(0)
            } else {
                Tag::String(name.to_owned())
            });
        };
        match (name, &args[..]) {
            ("bool", [v]) => {
                let on = match v {
                    Tag::Float(v) => Some(*v != 0.0),
                    Tag::Double(v) => Some(*v != 0.0),
                    v => v.as_i64().map(|v| v != 0),
                };
                match on {
                    Some(on) => Some(Tag::Byte(i8::from(on))),
                    None => self.bad("snbt.parser.expected_number_or_boolean"),
                }
            }
            ("uuid", [v]) => {
                let id = v.as_str().and_then(crate::args::uuid);
                match id.map(|id| id.as_u64_pair()) {
                    Some((hi, lo)) => Some(Tag::IntArray(vec![
                        (hi >> 32) as i32,
                        hi as i32,
                        (lo >> 32) as i32,
                        lo as i32,
                    ])),
                    None => self.bad("snbt.parser.expected_string_uuid"),
                }
            }
            _ => {
                let call = format!("{name}/{}", args.len());
                let at = self.i;
                self.fail(at, "snbt.parser.no_such_operation", Arg::Text(call))
            }
        }
    }

    fn unquoted(&mut self) -> Option<&'a str> {
        self.ws();
        let start = self.i;
        while self.peek().is_some_and(unquoted_char) {
            self.i += 1;
        }
        if start == self.i {
            return self.bad("snbt.parser.expected_unquoted_string");
        }
        Some(&self.s[start..self.i])
    }

    fn quoted(&mut self) -> Option<String> {
        self.attempt(|g| {
            let quote = match g.one(&['"'], "\"") {
                Some(q) => q,
                None => g.one(&['\''], "'")?,
            };
            let mut out = String::new();
            while g.attempt(|g| g.chunk(quote, &mut out)).is_some() {}
            g.one(&[quote], if quote == '"' { "\"" } else { "'" })?;
            Some(out)
        })
    }

    fn chunk(&mut self, quote: char, out: &mut String) -> Option<()> {
        let start = self.i;
        while let Some(c) = self.peek().filter(|c| !matches!(c, '"' | '\'' | '\\')) {
            self.i += c.len_utf8();
        }
        if self.i > start {
            out.push_str(&self.s[start..self.i]);
            return Some(());
        }
        self.bad::<()>("snbt.parser.invalid_string_contents");
        if self.one(&['\\'], "\\").is_some() {
            out.push(self.escape()?);
            return Some(());
        }
        let other = if quote == '"' { '\'' } else { '"' };
        self.one(&[other], if other == '"' { "\"" } else { "'" })?;
        out.push(other);
        Some(())
    }

    fn escape(&mut self) -> Option<char> {
        const PLAIN: [(char, &str, char); 9] = [
            ('b', "b", '\u{8}'),
            ('s', "s", ' '),
            ('t', "t", '\t'),
            ('n', "n", '\n'),
            ('f', "f", '\u{c}'),
            ('r', "r", '\r'),
            ('\\', "\\", '\\'),
            ('\'', "'", '\''),
            ('"', "\"", '"'),
        ];
        for (c, shown, meant) in PLAIN {
            if self.one(&[c], shown).is_some() {
                return Some(meant);
            }
        }
        for (c, shown, size, length) in [('x', "x", 2, "2"), ('u', "u", 4, "4"), ('U', "U", 8, "8")]
        {
            if self.one(&[c], shown).is_none() {
                continue;
            }
            let start = self.i;
            while self.i - start < size && self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                self.i += 1;
            }
            if self.i - start < size {
                return self.fail(start, "snbt.parser.expected_hex_escape", Arg::Fixed(length));
            }
            let code = u32::from_str_radix(&self.s[start..self.i], 16).unwrap_or(u32::MAX);
            let at = self.i;
            return char::from_u32(code).or_else(|| {
                let shown = format!("U+{code:08X}");
                self.fail(at, "snbt.parser.invalid_codepoint", Arg::Text(shown))
            });
        }
        self.one(&['N'], "N")?;
        self.bad("snbt.parser.invalid_character_name")
    }

    // Reads entries split by commas.
    fn separated<T>(&mut self, entry: impl Fn(&mut Self) -> Option<T>) -> Vec<T> {
        let mut out = Vec::new();
        loop {
            if !out.is_empty() && self.one(&[','], ",").is_none() {
                return out;
            }
            match self.attempt(&entry) {
                Some(v) => out.push(v),
                None => return out,
            }
        }
    }

    fn compound(&mut self) -> Option<Tag> {
        self.one(&['{'], "{")?;
        let entries = self.separated(|g| {
            let key = match g.quoted() {
                Some(k) => k,
                None => g.unquoted()?.to_owned(),
            };
            g.one(&[':'], ":")?;
            let value = g.literal()?;
            if key.is_empty() {
                return g.bad("snbt.parser.empty_key");
            }
            Some((key, value))
        });
        self.one(&['}'], "}")?;
        Some(Tag::Compound(entries.into_iter().collect::<Compound>()))
    }

    fn list(&mut self) -> Option<Tag> {
        self.one(&['['], "[")?;
        let typed = self.attempt(|g| {
            let kind = g
                .one(&['B'], "B")
                .map(|_| Kind::Byte)
                .or_else(|| g.one(&['L'], "L").map(|_| Kind::Long))
                .or_else(|| g.one(&['I'], "I").map(|_| Kind::Int))?;
            g.one(&[';'], ";")?;
            Some(kind)
        });
        let Some(kind) = typed else {
            let entries = self.separated(Self::literal);
            self.one(&[']'], "]")?;
            return Some(Tag::List(entries));
        };
        let entries = self.separated(Self::integer);
        self.one(&[']'], "]")?;
        let mut numbers = Vec::with_capacity(entries.len());
        for n in &entries {
            let own = n.kind.unwrap_or(kind);
            let fits = match kind {
                Kind::Byte => own == Kind::Byte,
                Kind::Long => true,
                _ => own != Kind::Long,
            };
            if !fits {
                return self.bad("snbt.parser.invalid_array_element_type");
            }
            numbers.push(self.make(n, own)?.as_i64()?);
        }
        Some(match kind {
            Kind::Byte => Tag::ByteArray(numbers.iter().map(|&v| v as i8).collect()),
            Kind::Long => Tag::LongArray(numbers),
            _ => Tag::IntArray(numbers.iter().map(|&v| v as i32).collect()),
        })
    }
}
