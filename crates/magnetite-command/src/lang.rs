use magnetite_text::{Component, Content};
use serde_json::{Map, Value};
use std::sync::OnceLock;

static LANG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/lang.json"));

fn table() -> &'static Map<String, Value> {
    static T: OnceLock<Map<String, Value>> = OnceLock::new();
    T.get_or_init(|| serde_json::from_slice(LANG).unwrap_or_default())
}

/// English text for a translation key.
pub fn english(key: &str) -> Option<&'static str> {
    table().get(key).and_then(Value::as_str)
}

/// Translatable component with an English fallback.
pub fn tr(key: &str, args: Vec<Component>) -> Component {
    Component::translate(key, args)
}

/// Literal text component.
pub fn text(s: impl Into<String>) -> Component {
    Component::text(s)
}

/// Plain English text of a component, for the console.
pub fn render(c: &Component) -> String {
    let mut out = String::new();
    render_into(c, &mut out);
    out
}

fn render_into(c: &Component, out: &mut String) {
    match &c.content {
        Content::Text(t) => out.push_str(t),
        Content::Translate {
            key,
            args,
            fallback,
        } => {
            let template = english(key).or(fallback.as_deref()).unwrap_or(key);
            format_template(template, args, out);
        }
        Content::Keybind(k) => out.push_str(k),
        Content::Other(_) => {}
    }
    for e in &c.extra {
        render_into(e, out);
    }
}

// Fills percent s and numbered placeholders.
fn format_template(t: &str, args: &[Component], out: &mut String) {
    let mut next = 0;
    let mut chars = t.char_indices().peekable();
    while let Some((_, ch)) = chars.next() {
        if ch != '%' {
            out.push(ch);
            continue;
        }
        let mut digits = String::new();
        while let Some(&(_, d)) = chars.peek() {
            if d.is_ascii_digit() {
                digits.push(d);
                chars.next();
            } else {
                break;
            }
        }
        match chars.next() {
            Some((_, 's')) => {
                if let Some(a) = args.get(next) {
                    render_into(a, out);
                }
                next += 1;
            }
            Some((_, '$')) => {
                chars.next();
                let i: usize = digits.parse().unwrap_or(1);
                if let Some(a) = args.get(i.saturating_sub(1)) {
                    render_into(a, out);
                }
            }
            Some((_, '%')) => out.push('%'),
            Some((_, other)) => {
                out.push('%');
                out.push(other);
            }
            None => out.push('%'),
        }
    }
}
