use crate::dispatch::CommandError;
use crate::lang::{render, text, tr};
use magnetite_text::Component;
use std::fmt;
use std::str::FromStr;

/// Why a text can't be read.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    /// What is wrong.
    pub message: Component,
    /// Byte offset of the problem or nothing for errors without a place.
    pub at: Option<usize>,
}

/// What a reading step gives.
pub type ReadResult<T> = Result<T, ParseError>;

impl ParseError {
    /// An error with a translated message.
    pub fn new(at: usize, key: &str, args: Vec<Component>) -> Self {
        Self {
            message: tr(key, args),
            at: Some(at),
        }
    }

    /// An error without a place.
    pub fn plain(key: &str, args: Vec<Component>) -> Self {
        Self {
            message: tr(key, args),
            at: None,
        }
    }

    /// Plain text with the input around the problem.
    pub fn line(&self, input: &str) -> String {
        let Some(at) = self.at.map(|at| at.min(input.len())) else {
            return self.to_string();
        };
        let (cut, before) = before(input, at);
        let dots = if cut { "..." } else { "" };
        format!("{self} at position {at}: {dots}{before}<--[HERE]")
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&render(&self.message))
    }
}

impl From<ParseError> for CommandError {
    fn from(e: ParseError) -> Self {
        e.message.into()
    }
}

/// The last ten characters before an offset and whether more came before them.
pub fn before(input: &str, at: usize) -> (bool, &str) {
    let head = &input[..at];
    let from = head.char_indices().rev().nth(9).map_or(0, |(i, _)| i);
    (from > 0, &head[from..])
}

/// Cursor over a command line.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    /// Full input.
    pub s: &'a str,
    /// Byte offset of the cursor.
    pub pos: usize,
}

/// Whether a char may be in an unquoted string.
pub fn unquoted_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+')
}

/// Whether a char may be in an identifier.
pub fn ident_char(c: char) -> bool {
    c.is_ascii_digit() || c.is_ascii_lowercase() || matches!(c, '_' | ':' | '/' | '.' | '-')
}

/// Whether text is a valid identifier.
pub fn valid_identifier(raw: &str) -> bool {
    let (ns, path) = raw.split_once(':').unwrap_or(("minecraft", raw));
    let ns_ok =
        |c: char| c.is_ascii_digit() || c.is_ascii_lowercase() || matches!(c, '_' | '.' | '-');
    ns.chars().all(ns_ok) && path.chars().all(|c| ns_ok(c) || c == '/')
}

impl<'a> Reader<'a> {
    /// Reader at an offset.
    pub fn new(s: &'a str, pos: usize) -> Self {
        Self { s, pos }
    }

    /// Text after the cursor.
    pub fn rest(&self) -> &'a str {
        &self.s[self.pos..]
    }

    /// Whether input remains.
    pub fn can_read(&self) -> bool {
        self.pos < self.s.len()
    }

    /// Next char without moving.
    pub fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    /// Moves past one char.
    pub fn skip(&mut self) {
        if let Some(c) = self.peek() {
            self.pos += c.len_utf8();
        }
    }

    /// Moves past a char if it comes next.
    pub fn eat(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        if found {
            self.skip();
        }
        found
    }

    /// Moves past white space.
    pub fn skip_ws(&mut self) {
        self.read_while(char::is_whitespace);
    }

    /// Reads chars as long as a test holds.
    pub fn read_while(&mut self, test: impl Fn(char) -> bool) -> &'a str {
        let start = self.pos;
        while self.peek().is_some_and(&test) {
            self.skip();
        }
        &self.s[start..self.pos]
    }

    /// Reads chars allowed in unquoted strings.
    pub fn unquoted(&mut self) -> &'a str {
        self.read_while(unquoted_char)
    }

    /// Reads up to the next space.
    pub fn word(&mut self) -> &'a str {
        self.read_while(|c| c != ' ')
    }

    /// An error at the cursor.
    pub fn error(&self, key: &str) -> ParseError {
        ParseError::new(self.pos, key, vec![])
    }

    /// An error at the cursor about a value.
    pub fn error_with(&self, key: &str, value: impl Into<String>) -> ParseError {
        ParseError::new(self.pos, key, vec![text(value)])
    }

    /// An error at an earlier place about a value.
    pub fn error_at(&mut self, start: usize, key: &str, value: impl Into<String>) -> ParseError {
        self.pos = start;
        self.error_with(key, value)
    }

    /// Moves past a char that has to come next.
    pub fn expect(&mut self, c: char) -> ReadResult<()> {
        if self.eat(c) {
            Ok(())
        } else {
            Err(self.error_with("parsing.expected", c))
        }
    }

    fn quoted(&mut self, quote: char) -> ReadResult<String> {
        let mut out = String::new();
        let mut escaped = false;
        while let Some(c) = self.peek() {
            let at = self.pos;
            self.skip();
            if escaped {
                if c != quote && c != '\\' {
                    return Err(self.error_at(at, "parsing.quote.escape", c));
                }
                out.push(c);
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == quote {
                return Ok(out);
            } else {
                out.push(c);
            }
        }
        Err(self.error("parsing.quote.expected.end"))
    }

    /// Reads a quoted or unquoted string.
    pub fn string(&mut self) -> ReadResult<String> {
        match self.peek() {
            Some(q @ ('"' | '\'')) => {
                self.skip();
                self.quoted(q)
            }
            _ => Ok(self.unquoted().to_owned()),
        }
    }

    /// Reads a number such as an int or a double by the name of its kind.
    pub fn number<T: FromStr>(&mut self, kind: &str) -> ReadResult<T> {
        let start = self.pos;
        let t = self.read_while(|c| c.is_ascii_digit() || matches!(c, '-' | '.'));
        if t.is_empty() {
            return Err(self.error(&format!("parsing.{kind}.expected")));
        }
        t.parse()
            .map_err(|_| self.error_at(start, &format!("parsing.{kind}.invalid"), t))
    }

    /// Reads true or false.
    pub fn bool(&mut self) -> ReadResult<bool> {
        let start = self.pos;
        let t = self.string()?;
        match t.as_str() {
            "" => Err(self.error("parsing.bool.expected")),
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(self.error_at(start, "parsing.bool.invalid", t)),
        }
    }

    /// Reads an identifier and adds the default namespace.
    pub fn identifier(&mut self) -> ReadResult<String> {
        let start = self.pos;
        let raw = self.read_while(ident_char);
        if !valid_identifier(raw) {
            self.pos = start;
            return Err(self.error("argument.id.invalid"));
        }
        Ok(match raw.split_once(':') {
            Some(("", path)) => format!("minecraft:{path}"),
            Some(_) => raw.to_owned(),
            None => format!("minecraft:{raw}"),
        })
    }

    /// Reads a bracketed section with the brackets and strings inside it.
    pub fn balanced(&mut self) -> bool {
        let mut open = Vec::new();
        while let Some(c) = self.peek() {
            match c {
                '"' | '\'' => {
                    if self.string().is_err() {
                        return false;
                    }
                    continue;
                }
                '[' => open.push(']'),
                '{' => open.push('}'),
                '(' => open.push(')'),
                ']' | '}' | ')' => {
                    if open.pop() != Some(c) {
                        return false;
                    }
                }
                _ => {}
            }
            self.skip();
            if open.is_empty() {
                return true;
            }
        }
        false
    }

    /// Reads everything left.
    pub fn take_rest(&mut self) -> &'a str {
        let r = self.rest();
        self.pos = self.s.len();
        r
    }
}

type Bounds<T> = (Option<T>, Option<T>);

impl Reader<'_> {
    /// Reads a range with two dots or a single number.
    pub fn range<T: FromStr + PartialOrd + Copy>(&mut self, kind: &str) -> ReadResult<Bounds<T>> {
        let start = self.pos;
        let at_start = |mut e: ParseError| {
            e.at = Some(start);
            e
        };
        let lo = self.range_end(kind).map_err(at_start)?;
        let hi = if self.rest().starts_with("..") {
            self.pos += 2;
            self.range_end(kind).map_err(at_start)?
        } else {
            lo
        };
        if lo.is_none() && hi.is_none() {
            return Err(at_start(self.error("argument.range.empty")));
        }
        Ok((lo, hi))
    }

    /// Reads a range whose ends are in order.
    pub fn ordered_range<T: FromStr + PartialOrd + Copy>(
        &mut self,
        kind: &str,
    ) -> ReadResult<Bounds<T>> {
        let start = self.pos;
        let found = self.range(kind)?;
        if matches!(found, (Some(a), Some(b)) if a > b) {
            self.pos = start;
            return Err(self.error("argument.range.swapped"));
        }
        Ok(found)
    }

    fn range_end<T: FromStr>(&mut self, kind: &str) -> ReadResult<Option<T>> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            let dot = c == '.' && !self.rest().starts_with("..");
            if !c.is_ascii_digit() && c != '-' && !dot {
                break;
            }
            self.skip();
        }
        let t = &self.s[start..self.pos];
        if t.is_empty() {
            return Ok(None);
        }
        t.parse()
            .map(Some)
            .map_err(|_| self.error_with(&format!("parsing.{kind}.invalid"), t))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fails<T: fmt::Debug>(r: ReadResult<T>) -> (String, Option<usize>) {
        let e = r.unwrap_err();
        (e.to_string(), e.at)
    }

    #[test]
    fn numbers_tell_what_is_wrong_with_them() {
        let int = |s: &str| Reader::new(s, 0).number::<i32>("int");
        assert_eq!(int("-12 x").unwrap(), -12);
        assert_eq!(fails(int("x")), ("Expected integer".into(), Some(0)));
        assert_eq!(fails(int("1.5")), ("Invalid integer '1.5'".into(), Some(0)));
    }

    #[test]
    fn strings_only_escape_quotes_and_backslashes() {
        let read = |s: &str| Reader::new(s, 0).string();
        assert_eq!(read("'a \\' b' c").unwrap(), "a ' b");
        assert_eq!(read("a-b c").unwrap(), "a-b");
        assert_eq!(fails(read("\"a\\n\"")).1, Some(3));
        assert_eq!(
            fails(read("\"a")),
            ("Unclosed quoted string".into(), Some(2))
        );
    }

    #[test]
    fn ranges_have_to_be_in_order() {
        let read = |s: &str| Reader::new(s, 0).ordered_range::<i32>("int");
        assert_eq!(read("1..5").unwrap(), (Some(1), Some(5)));
        assert_eq!(read("..5").unwrap(), (None, Some(5)));
        assert_eq!(read("3").unwrap(), (Some(3), Some(3)));
        assert!(read("..").is_err());
        assert!(read("5..1").is_err());
        assert!(read("1.5").is_err());
    }

    #[test]
    fn errors_show_the_text_before_them() {
        let e = ParseError::new(14, "parsing.int.expected", vec![]);
        let line = e.line("effect give @s speed");
        assert!(
            line.ends_with("at position 14: ...ct give @s<--[HERE]"),
            "{line}"
        );
    }
}
