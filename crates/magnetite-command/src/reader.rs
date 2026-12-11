/// Cursor over a command line.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    /// Full input.
    pub s: &'a str,
    /// Byte offset of the cursor.
    pub pos: usize,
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

    /// Reads chars allowed in unquoted strings.
    pub fn unquoted(&mut self) -> &'a str {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+') {
                self.skip();
            } else {
                break;
            }
        }
        &self.s[start..self.pos]
    }

    /// Reads a quoted or unquoted string.
    pub fn string(&mut self) -> Option<String> {
        match self.peek() {
            Some(q @ ('"' | '\'')) => {
                self.skip();
                let mut out = String::new();
                let mut escaped = false;
                while let Some(c) = self.peek() {
                    self.skip();
                    if escaped {
                        out.push(c);
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == q {
                        return Some(out);
                    } else {
                        out.push(c);
                    }
                }
                None
            }
            _ => Some(self.unquoted().to_owned()),
        }
    }

    /// Reads up to the next space, keeping brackets and quotes together.
    pub fn token(&mut self) -> &'a str {
        let start = self.pos;
        let mut depth = 0i32;
        let mut quote: Option<char> = None;
        let mut escaped = false;
        while let Some(c) = self.peek() {
            if let Some(q) = quote {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == q {
                    quote = None;
                }
            } else {
                match c {
                    ' ' if depth <= 0 => break,
                    '"' | '\'' => quote = Some(c),
                    '[' | '{' | '(' => depth += 1,
                    ']' | '}' | ')' => depth -= 1,
                    _ => {}
                }
            }
            self.skip();
        }
        &self.s[start..self.pos]
    }

    /// Reads a number token.
    pub fn number(&mut self) -> &'a str {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || matches!(c, '-' | '.' | 'e' | 'E' | '+') {
                self.skip();
            } else {
                break;
            }
        }
        &self.s[start..self.pos]
    }

    /// Reads everything left.
    pub fn take_rest(&mut self) -> &'a str {
        let r = self.rest();
        self.pos = self.s.len();
        r
    }
}
