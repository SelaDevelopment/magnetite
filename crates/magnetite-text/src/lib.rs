use magnetite_nbt::{Compound, Tag};
use serde_json::{Map, Value, json};

/// A text component.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Component {
    /// Main content.
    pub content: Content,
    /// Style applied to this component and its children.
    pub style: Style,
    /// Child components.
    pub extra: Vec<Component>,
}

/// Component content.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// Literal text.
    Text(String),
    /// Translation key with arguments.
    Translate {
        /// Translation key.
        key: String,
        /// Arguments.
        args: Vec<Component>,
        /// Fallback text.
        fallback: Option<String>,
    },
    /// Key binding name.
    Keybind(String),
}

impl Default for Content {
    fn default() -> Self {
        Content::Text(String::new())
    }
}

/// Text style; None fields inherit from the parent.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Style {
    /// Text color.
    pub color: Option<Color>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underlined: Option<bool>,
    pub strikethrough: Option<bool>,
    pub obfuscated: Option<bool>,
    /// Font id.
    pub font: Option<String>,
    /// Shift-click insertion text.
    pub insertion: Option<String>,
    /// Text shown on hover.
    pub hover_text: Option<Box<Component>>,
    /// What clicking the text does, boxed since most text has none.
    pub click: Option<Box<ClickEvent>>,
}

/// What clicking text does, in the form clients since 1.21.5 read.
#[derive(Debug, Clone, PartialEq)]
pub enum ClickEvent {
    /// Opens an http or https link after the client asks.
    OpenUrl(String),
    /// Opens a file, only screenshots clients made themselves.
    OpenFile(String),
    /// Runs a command as the player.
    RunCommand(String),
    /// Puts a command in the chat box.
    SuggestCommand(String),
    /// Turns a book to a page, counted from one.
    ChangePage(i32),
    /// Copies text to the clipboard.
    CopyToClipboard(String),
    /// Shows a dialog, an id or a dialog in JSON form.
    ShowDialog(Value),
    /// Sends an id and an optional payload back to the server.
    Custom {
        /// The namespaced id.
        id: String,
        /// The payload in JSON form.
        payload: Option<Value>,
    },
}

impl ClickEvent {
    /// Reads a click event in either form, dropping events clients would reject.
    pub fn from_json(v: &Value) -> Option<Self> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let text = |k: &str| s(k).or_else(|| s("value"));
        let event = match v.get("action")?.as_str()? {
            "open_url" => Self::OpenUrl(text("url").filter(|u| untrusted_link(u))?),
            "open_file" => Self::OpenFile(text("path")?),
            "run_command" => Self::RunCommand(text("command").filter(|c| chat_text(c))?),
            "suggest_command" => Self::SuggestCommand(text("command").filter(|c| chat_text(c))?),
            "change_page" => {
                let page = v.get("page").or_else(|| v.get("value"))?;
                let page = match page {
                    Value::String(p) => p.trim().parse().ok()?,
                    p => i32::try_from(p.as_i64()?).ok()?,
                };
                Self::ChangePage(page).into_valid()?
            }
            "copy_to_clipboard" => Self::CopyToClipboard(s("value")?),
            "show_dialog" => Self::ShowDialog(v.get("dialog")?.clone()),
            "custom" => Self::Custom {
                id: s("id").filter(|i| identifier(i))?,
                payload: v.get("payload").cloned(),
            },
            _ => return None,
        };
        Some(event)
    }

    fn into_valid(self) -> Option<Self> {
        match self {
            Self::ChangePage(p) if p < 1 => None,
            e => Some(e),
        }
    }

    fn action(&self) -> &'static str {
        match self {
            Self::OpenUrl(_) => "open_url",
            Self::OpenFile(_) => "open_file",
            Self::RunCommand(_) => "run_command",
            Self::SuggestCommand(_) => "suggest_command",
            Self::ChangePage(_) => "change_page",
            Self::CopyToClipboard(_) => "copy_to_clipboard",
            Self::ShowDialog(_) => "show_dialog",
            Self::Custom { .. } => "custom",
        }
    }

    /// The JSON form clients since 1.21.5 read.
    pub fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("action".into(), json!(self.action()));
        let (key, value) = match self {
            Self::OpenUrl(u) => ("url", json!(u)),
            Self::OpenFile(p) => ("path", json!(p)),
            Self::RunCommand(c) | Self::SuggestCommand(c) => ("command", json!(c)),
            Self::ChangePage(p) => ("page", json!(p)),
            Self::CopyToClipboard(t) => ("value", json!(t)),
            Self::ShowDialog(d) => ("dialog", d.clone()),
            Self::Custom { id, payload } => {
                if let Some(p) = payload {
                    m.insert("payload".into(), p.clone());
                }
                ("id", json!(id))
            }
        };
        m.insert(key.into(), value);
        Value::Object(m)
    }

    /// The network NBT form.
    pub fn to_nbt(&self) -> Tag {
        json_to_nbt(&self.to_json())
    }
}

// Links clients open, an http or https URI that java.net.URI parses.
fn untrusted_link(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    if host.is_empty() || url.matches('#').count() > 1 {
        return false;
    }
    let bytes = url.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b <= b' ' || b == 0x7f || b"\"<>\\^`{|}[]".contains(&b) {
            return false;
        }
        if b == b'%'
            && !(bytes.get(i + 1).is_some_and(u8::is_ascii_hexdigit)
                && bytes.get(i + 2).is_some_and(u8::is_ascii_hexdigit))
        {
            return false;
        }
    }
    true
}

// Text clients allow in chat and commands, no section sign or control characters.
fn chat_text(text: &str) -> bool {
    text.chars().all(|c| c != '§' && c >= ' ' && c != '\u{7f}')
}

// A namespaced id clients accept.
fn identifier(id: &str) -> bool {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let ok = |s: &str, slash: bool| {
        !s.is_empty()
            && s.bytes().all(|b| {
                b.is_ascii_lowercase()
                    || b.is_ascii_digit()
                    || matches!(b, b'_' | b'-' | b'.')
                    || (slash && b == b'/')
            })
    };
    ok(ns, false) && ok(path, true)
}

/// JSON as NBT, like converting with JsonOps into NbtOps.
pub fn json_to_nbt(v: &Value) -> Tag {
    match v {
        Value::Null => Tag::Compound(Compound::new()),
        Value::Bool(b) => Tag::Byte(i8::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) if i32::try_from(i).is_ok() => Tag::Int(i as i32),
            Some(i) => Tag::Long(i),
            None => Tag::Double(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => Tag::String(s.clone()),
        Value::Array(a) => Tag::List(a.iter().map(json_to_nbt).collect()),
        Value::Object(o) => Tag::Compound(
            o.iter()
                .map(|(k, v)| (k.clone(), json_to_nbt(v)))
                .collect::<Compound>(),
        ),
    }
}

impl Style {
    fn is_empty(&self) -> bool {
        *self == Style::default()
    }
}

/// Text color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    /// One of the 16 named colors.
    Named(NamedColor),
    /// RGB color.
    Rgb(u32),
}

macro_rules! named_colors {
    ($($v:ident = $name:literal, $code:literal, $rgb:literal;)*) => {
        /// The 16 legacy colors.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum NamedColor { $($v,)* }
        impl NamedColor {
            /// Wire name.
            pub fn name(self) -> &'static str { match self { $(Self::$v => $name,)* } }
            /// Legacy § code.
            pub fn code(self) -> char { match self { $(Self::$v => $code,)* } }
            /// RGB value.
            pub fn rgb(self) -> u32 { match self { $(Self::$v => $rgb,)* } }
            /// Color for a legacy code.
            pub fn from_code(c: char) -> Option<Self> {
                match c.to_ascii_lowercase() { $($code => Some(Self::$v),)* _ => None }
            }
            /// Color for a wire name.
            pub fn from_name(n: &str) -> Option<Self> {
                match n { $($name => Some(Self::$v),)* _ => None }
            }
        }
    };
}

named_colors! {
    Black = "black", '0', 0x000000;
    DarkBlue = "dark_blue", '1', 0x0000AA;
    DarkGreen = "dark_green", '2', 0x00AA00;
    DarkAqua = "dark_aqua", '3', 0x00AAAA;
    DarkRed = "dark_red", '4', 0xAA0000;
    DarkPurple = "dark_purple", '5', 0xAA00AA;
    Gold = "gold", '6', 0xFFAA00;
    Gray = "gray", '7', 0xAAAAAA;
    DarkGray = "dark_gray", '8', 0x555555;
    Blue = "blue", '9', 0x5555FF;
    Green = "green", 'a', 0x55FF55;
    Aqua = "aqua", 'b', 0x55FFFF;
    Red = "red", 'c', 0xFF5555;
    LightPurple = "light_purple", 'd', 0xFF55FF;
    Yellow = "yellow", 'e', 0xFFFF55;
    White = "white", 'f', 0xFFFFFF;
}

impl Color {
    fn wire(self) -> String {
        match self {
            Color::Named(n) => n.name().to_owned(),
            Color::Rgb(v) => format!("#{:06X}", v & 0xFFFFFF),
        }
    }
}

impl From<NamedColor> for Color {
    fn from(c: NamedColor) -> Self {
        Color::Named(c)
    }
}

impl Component {
    /// Literal text component.
    pub fn text(s: impl Into<String>) -> Self {
        Self {
            content: Content::Text(s.into()),
            ..Default::default()
        }
    }

    /// Translatable component.
    pub fn translate(key: impl Into<String>, args: Vec<Component>) -> Self {
        Self {
            content: Content::Translate {
                key: key.into(),
                args,
                fallback: None,
            },
            ..Default::default()
        }
    }

    /// Sets the color.
    pub fn color(mut self, c: impl Into<Color>) -> Self {
        self.style.color = Some(c.into());
        self
    }

    /// Sets bold.
    pub fn bold(mut self, v: bool) -> Self {
        self.style.bold = Some(v);
        self
    }

    /// Sets italic.
    pub fn italic(mut self, v: bool) -> Self {
        self.style.italic = Some(v);
        self
    }

    /// Appends a child.
    pub fn append(mut self, c: Component) -> Self {
        self.extra.push(c);
        self
    }

    /// Unstyled text of this component and its children.
    pub fn plain_text(&self) -> String {
        let mut s = String::new();
        self.collect_plain(&mut s);
        s
    }

    fn collect_plain(&self, s: &mut String) {
        match &self.content {
            Content::Text(t) => s.push_str(t),
            Content::Translate { key, fallback, .. } => {
                s.push_str(fallback.as_deref().unwrap_or(key))
            }
            Content::Keybind(k) => s.push_str(k),
        }
        self.extra.iter().for_each(|c| c.collect_plain(s));
    }

    fn is_plain(&self) -> bool {
        matches!(self.content, Content::Text(_)) && self.style.is_empty() && self.extra.is_empty()
    }

    /// Parses legacy §-coded text.
    pub fn from_legacy(s: &str) -> Self {
        let mut root = Component::text("");
        let mut cur = Component::text("");
        let mut buf = String::new();
        let mut chars = s.chars();
        let flush = |root: &mut Component, cur: &mut Component, buf: &mut String| {
            if !buf.is_empty() {
                let mut c = cur.clone();
                c.content = Content::Text(std::mem::take(buf));
                root.extra.push(c);
            }
        };
        while let Some(ch) = chars.next() {
            if ch != '§' {
                buf.push(ch);
                continue;
            }
            let Some(code) = chars.next() else { break };
            flush(&mut root, &mut cur, &mut buf);
            if let Some(n) = NamedColor::from_code(code) {
                cur = Component::text("").color(n);
                continue;
            }
            match code.to_ascii_lowercase() {
                'l' => cur.style.bold = Some(true),
                'o' => cur.style.italic = Some(true),
                'n' => cur.style.underlined = Some(true),
                'm' => cur.style.strikethrough = Some(true),
                'k' => cur.style.obfuscated = Some(true),
                'r' => cur = Component::text(""),
                _ => {}
            }
        }
        flush(&mut root, &mut cur, &mut buf);
        if root.extra.len() == 1 {
            return root.extra.pop().unwrap();
        }
        root
    }

    /// Network NBT form. Plain text becomes a string tag.
    pub fn to_nbt(&self) -> Tag {
        if self.is_plain()
            && let Content::Text(t) = &self.content
        {
            return Tag::String(t.clone());
        }
        let mut c = Compound::new();
        match &self.content {
            Content::Text(t) => {
                c.insert("text".into(), Tag::String(t.clone()));
            }
            Content::Translate {
                key,
                args,
                fallback,
            } => {
                c.insert("translate".into(), Tag::String(key.clone()));
                if let Some(f) = fallback {
                    c.insert("fallback".into(), Tag::String(f.clone()));
                }
                if !args.is_empty() {
                    c.insert(
                        "with".into(),
                        Tag::List(args.iter().map(Component::to_nbt).collect()),
                    );
                }
            }
            Content::Keybind(k) => {
                c.insert("keybind".into(), Tag::String(k.clone()));
            }
        }
        let s = &self.style;
        if let Some(col) = s.color {
            c.insert("color".into(), Tag::String(col.wire()));
        }
        for (k, v) in [
            ("bold", s.bold),
            ("italic", s.italic),
            ("underlined", s.underlined),
            ("strikethrough", s.strikethrough),
            ("obfuscated", s.obfuscated),
        ] {
            if let Some(v) = v {
                c.insert(k.into(), Tag::from(v));
            }
        }
        if let Some(f) = &s.font {
            c.insert("font".into(), Tag::String(f.clone()));
        }
        if let Some(i) = &s.insertion {
            c.insert("insertion".into(), Tag::String(i.clone()));
        }
        if let Some(h) = &s.hover_text {
            let mut e = Compound::new();
            e.insert("action".into(), Tag::String("show_text".into()));
            e.insert("value".into(), h.to_nbt());
            c.insert("hover_event".into(), Tag::Compound(e));
        }
        if let Some(click) = &s.click {
            c.insert("click_event".into(), click.to_nbt());
        }
        if !self.extra.is_empty() {
            c.insert(
                "extra".into(),
                Tag::List(self.extra.iter().map(Component::to_nbt).collect()),
            );
        }
        Tag::Compound(c)
    }

    /// Parses JSON text such as plugins send. Unknown keys are ignored.
    pub fn from_json(v: &Value) -> Self {
        match v {
            Value::String(s) => Component::text(s.clone()),
            Value::Array(items) => {
                let mut it = items.iter().map(Component::from_json);
                let mut root = it.next().unwrap_or_default();
                root.extra.extend(it);
                root
            }
            Value::Object(m) => {
                let s = |k: &str| m.get(k).and_then(Value::as_str).map(str::to_owned);
                let b = |k: &str| m.get(k).and_then(Value::as_bool);
                let content = if let Some(key) = s("translate") {
                    let args = m
                        .get("with")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().map(Component::from_json).collect())
                        .unwrap_or_default();
                    Content::Translate {
                        key,
                        args,
                        fallback: s("fallback"),
                    }
                } else if let Some(k) = s("keybind") {
                    Content::Keybind(k)
                } else {
                    Content::Text(s("text").unwrap_or_default())
                };
                let color = s("color").and_then(|c| match c.strip_prefix('#') {
                    Some(hex) => u32::from_str_radix(hex, 16).ok().map(Color::Rgb),
                    None => NamedColor::from_name(&c).map(Color::Named),
                });
                Component {
                    content,
                    style: Style {
                        color,
                        bold: b("bold"),
                        italic: b("italic"),
                        underlined: b("underlined"),
                        strikethrough: b("strikethrough"),
                        obfuscated: b("obfuscated"),
                        font: s("font"),
                        insertion: s("insertion"),
                        // The older form names it hoverEvent with contents or value.
                        hover_text: m
                            .get("hover_event")
                            .or_else(|| m.get("hoverEvent"))
                            .filter(|h| {
                                h.get("action").and_then(Value::as_str) == Some("show_text")
                            })
                            .and_then(|h| h.get("value").or_else(|| h.get("contents")))
                            .map(|v| Box::new(Component::from_json(v))),
                        click: m
                            .get("click_event")
                            .or_else(|| m.get("clickEvent"))
                            .and_then(ClickEvent::from_json)
                            .map(Box::new),
                    },
                    extra: m
                        .get("extra")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().map(Component::from_json).collect())
                        .unwrap_or_default(),
                }
            }
            other => Component::text(other.to_string()),
        }
    }

    /// Parses JSON text, falling back to the raw string.
    pub fn from_json_str(s: &str) -> Self {
        serde_json::from_str(s).map_or_else(|_| Component::text(s), |v| Component::from_json(&v))
    }

    /// JSON form, used by the status response and login disconnect.
    pub fn to_json(&self) -> Value {
        if self.is_plain()
            && let Content::Text(t) = &self.content
        {
            return Value::String(t.clone());
        }
        let mut m = Map::new();
        match &self.content {
            Content::Text(t) => {
                m.insert("text".into(), json!(t));
            }
            Content::Translate {
                key,
                args,
                fallback,
            } => {
                m.insert("translate".into(), json!(key));
                if let Some(f) = fallback {
                    m.insert("fallback".into(), json!(f));
                }
                if !args.is_empty() {
                    m.insert(
                        "with".into(),
                        Value::Array(args.iter().map(Component::to_json).collect()),
                    );
                }
            }
            Content::Keybind(k) => {
                m.insert("keybind".into(), json!(k));
            }
        }
        let s = &self.style;
        if let Some(col) = s.color {
            m.insert("color".into(), json!(col.wire()));
        }
        for (k, v) in [
            ("bold", s.bold),
            ("italic", s.italic),
            ("underlined", s.underlined),
            ("strikethrough", s.strikethrough),
            ("obfuscated", s.obfuscated),
        ] {
            if let Some(v) = v {
                m.insert(k.into(), json!(v));
            }
        }
        if let Some(f) = &s.font {
            m.insert("font".into(), json!(f));
        }
        if let Some(i) = &s.insertion {
            m.insert("insertion".into(), json!(i));
        }
        if let Some(h) = &s.hover_text {
            m.insert(
                "hover_event".into(),
                json!({"action": "show_text", "value": h.to_json()}),
            );
        }
        if let Some(click) = &s.click {
            m.insert("click_event".into(), click.to_json());
        }
        if !self.extra.is_empty() {
            m.insert(
                "extra".into(),
                Value::Array(self.extra.iter().map(Component::to_json).collect()),
            );
        }
        Value::Object(m)
    }
}

impl From<&str> for Component {
    fn from(s: &str) -> Self {
        Component::text(s)
    }
}

impl From<String> for Component {
    fn from(s: String) -> Self {
        Component::text(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_is_string() {
        assert_eq!(Component::text("hi").to_nbt(), Tag::String("hi".into()));
        assert_eq!(Component::text("hi").to_json(), json!("hi"));
    }

    #[test]
    fn styled() {
        let c = Component::text("x").color(NamedColor::Gold).bold(true);
        assert_eq!(c.to_json(), json!({"text":"x","color":"gold","bold":true}));
        let Tag::Compound(n) = c.to_nbt() else {
            panic!()
        };
        assert_eq!(n.get("bold"), Some(&Tag::Byte(1)));
    }

    #[test]
    fn json_roundtrip() {
        let c = Component::text("x")
            .color(NamedColor::Gold)
            .bold(true)
            .append(Component::text("y"));
        assert_eq!(Component::from_json(&c.to_json()), c);
        let hex = Component::from_json_str(r##"{"text":"a","color":"#FF0000"}"##);
        assert_eq!(hex.style.color, Some(Color::Rgb(0xFF0000)));
        assert_eq!(Component::from_json_str("plain"), Component::text("plain"));
    }

    #[test]
    fn click_events_reach_clients_in_the_new_form() {
        // Adventure and Bungee send the 1.21.5 form, older serializers clickEvent and value.
        let new = Component::from_json_str(
            r#"{"text":"site","click_event":{"action":"open_url","url":"https://example.com/a?b=c"}}"#,
        );
        let old = Component::from_json_str(
            r#"{"text":"site","clickEvent":{"action":"open_url","value":"https://example.com/a?b=c"}}"#,
        );
        assert_eq!(new, old);
        assert_eq!(
            new.style.click.as_deref(),
            Some(&ClickEvent::OpenUrl("https://example.com/a?b=c".into()))
        );
        let Tag::Compound(n) = new.to_nbt() else {
            panic!()
        };
        let Some(Tag::Compound(e)) = n.get("click_event") else {
            panic!("no click event in {n:?}")
        };
        assert_eq!(e.get("action"), Some(&Tag::String("open_url".into())));
        assert_eq!(
            e.get("url"),
            Some(&Tag::String("https://example.com/a?b=c".into()))
        );
        assert_eq!(Component::from_json(&new.to_json()), new);

        let run = Component::from_json_str(
            r#"{"text":"x","clickEvent":{"action":"run_command","value":"/spawn"}}"#,
        );
        let Tag::Compound(n) = run.to_nbt() else {
            panic!()
        };
        let Some(Tag::Compound(e)) = n.get("click_event") else {
            panic!()
        };
        assert_eq!(e.get("command"), Some(&Tag::String("/spawn".into())));
        let page = Component::from_json_str(
            r#"{"text":"x","clickEvent":{"action":"change_page","value":"3"}}"#,
        );
        assert_eq!(
            page.style.click.as_deref(),
            Some(&ClickEvent::ChangePage(3))
        );
        let hover = Component::from_json_str(
            r#"{"text":"x","hoverEvent":{"action":"show_text","contents":"tip"}}"#,
        );
        assert_eq!(
            hover.style.hover_text,
            Some(Box::new(Component::text("tip")))
        );
    }

    #[test]
    fn click_events_clients_reject_are_dropped() {
        for bad in [
            r#"{"action":"open_url","url":"example.com"}"#,
            r#"{"action":"open_url","url":"javascript:alert(1)"}"#,
            r#"{"action":"open_url","url":"https://"}"#,
            r#"{"action":"open_url","url":"https://a b.com"}"#,
            r#"{"action":"open_url","url":"https://a.com/%zz"}"#,
            r#"{"action":"run_command","command":"say §cx"}"#,
            r#"{"action":"change_page","page":0}"#,
            r#"{"action":"custom","id":"Bad Id"}"#,
            r#"{"action":"nope","value":"x"}"#,
        ] {
            let v: Value = serde_json::from_str(bad).unwrap();
            assert_eq!(ClickEvent::from_json(&v), None, "{bad}");
        }
    }

    #[test]
    fn legacy() {
        let c = Component::from_legacy("§aHello §lWorld");
        assert_eq!(c.plain_text(), "Hello World");
        assert_eq!(
            c.extra[0].style.color,
            Some(Color::Named(NamedColor::Green))
        );
        assert_eq!(c.extra[1].style.bold, Some(true));
    }
}
