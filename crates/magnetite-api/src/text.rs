use std::fmt;

use crate::key::Key;

/// One of the 16 named chat colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedColor {
    /// Legacy code 0.
    Black,
    /// Legacy code 1.
    DarkBlue,
    /// Legacy code 2.
    DarkGreen,
    /// Legacy code 3.
    DarkAqua,
    /// Legacy code 4.
    DarkRed,
    /// Legacy code 5.
    DarkPurple,
    /// Legacy code 6.
    Gold,
    /// Legacy code 7.
    Gray,
    /// Legacy code 8.
    DarkGray,
    /// Legacy code 9.
    Blue,
    /// Legacy code a.
    Green,
    /// Legacy code b.
    Aqua,
    /// Legacy code c.
    Red,
    /// Legacy code d.
    LightPurple,
    /// Legacy code e.
    Yellow,
    /// Legacy code f.
    White,
}

impl NamedColor {
    /// All named colors in legacy code order.
    pub const ALL: [NamedColor; 16] = [
        NamedColor::Black,
        NamedColor::DarkBlue,
        NamedColor::DarkGreen,
        NamedColor::DarkAqua,
        NamedColor::DarkRed,
        NamedColor::DarkPurple,
        NamedColor::Gold,
        NamedColor::Gray,
        NamedColor::DarkGray,
        NamedColor::Blue,
        NamedColor::Green,
        NamedColor::Aqua,
        NamedColor::Red,
        NamedColor::LightPurple,
        NamedColor::Yellow,
        NamedColor::White,
    ];

    /// Name used in the JSON text format.
    pub const fn name(self) -> &'static str {
        match self {
            NamedColor::Black => "black",
            NamedColor::DarkBlue => "dark_blue",
            NamedColor::DarkGreen => "dark_green",
            NamedColor::DarkAqua => "dark_aqua",
            NamedColor::DarkRed => "dark_red",
            NamedColor::DarkPurple => "dark_purple",
            NamedColor::Gold => "gold",
            NamedColor::Gray => "gray",
            NamedColor::DarkGray => "dark_gray",
            NamedColor::Blue => "blue",
            NamedColor::Green => "green",
            NamedColor::Aqua => "aqua",
            NamedColor::Red => "red",
            NamedColor::LightPurple => "light_purple",
            NamedColor::Yellow => "yellow",
            NamedColor::White => "white",
        }
    }

    /// RGB value packed into the low 24 bits.
    pub const fn rgb(self) -> u32 {
        match self {
            NamedColor::Black => 0x000000,
            NamedColor::DarkBlue => 0x0000AA,
            NamedColor::DarkGreen => 0x00AA00,
            NamedColor::DarkAqua => 0x00AAAA,
            NamedColor::DarkRed => 0xAA0000,
            NamedColor::DarkPurple => 0xAA00AA,
            NamedColor::Gold => 0xFFAA00,
            NamedColor::Gray => 0xAAAAAA,
            NamedColor::DarkGray => 0x555555,
            NamedColor::Blue => 0x5555FF,
            NamedColor::Green => 0x55FF55,
            NamedColor::Aqua => 0x55FFFF,
            NamedColor::Red => 0xFF5555,
            NamedColor::LightPurple => 0xFF55FF,
            NamedColor::Yellow => 0xFFFF55,
            NamedColor::White => 0xFFFFFF,
        }
    }

    /// Legacy formatting code character.
    pub const fn legacy_code(self) -> char {
        const CODES: [char; 16] = [
            '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
        ];
        CODES[self as usize]
    }

    /// Looks up a color by its JSON name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }
}

/// A text color, either named or arbitrary RGB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextColor {
    /// One of the 16 named colors.
    Named(NamedColor),
    /// RGB packed into the low 24 bits.
    Rgb(u32),
}

impl TextColor {
    /// Builds an RGB color.
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        TextColor::Rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32)
    }

    /// Parses a hex color with a leading hash.
    pub fn parse(input: &str) -> Option<Self> {
        if let Some(hex) = input.strip_prefix('#') {
            if hex.len() != 6 {
                return None;
            }
            return u32::from_str_radix(hex, 16).ok().map(TextColor::Rgb);
        }
        NamedColor::from_name(input).map(TextColor::Named)
    }

    /// Packed RGB value.
    pub const fn to_rgb(self) -> u32 {
        match self {
            TextColor::Named(c) => c.rgb(),
            TextColor::Rgb(v) => v & 0xFF_FFFF,
        }
    }
}

impl From<NamedColor> for TextColor {
    fn from(c: NamedColor) -> Self {
        TextColor::Named(c)
    }
}

/// Action run when text is clicked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClickEvent {
    /// Opens a URL after confirmation.
    OpenUrl(String),
    /// Runs a command as the clicking player.
    RunCommand(String),
    /// Puts text into the chat box.
    SuggestCommand(String),
    /// Copies text to the clipboard.
    CopyToClipboard(String),
    /// Turns to a page in a book.
    ChangePage(u32),
}

/// Content shown on hover.
#[derive(Debug, Clone, PartialEq)]
pub enum HoverEvent {
    /// Shows a text tooltip.
    ShowText(Box<Component>),
}

/// Style of a component. Unset fields inherit from the parent.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Style {
    /// Text color.
    pub color: Option<TextColor>,
    /// Bold weight.
    pub bold: Option<bool>,
    /// Slanted glyphs.
    pub italic: Option<bool>,
    /// Line under the text.
    pub underlined: Option<bool>,
    /// Struck through.
    pub strikethrough: Option<bool>,
    /// Randomly changing glyphs.
    pub obfuscated: Option<bool>,
    /// Font key.
    pub font: Option<Key>,
    /// Text inserted into chat on shift click.
    pub insertion: Option<String>,
    /// Click action.
    pub click: Option<ClickEvent>,
    /// Hover action.
    pub hover: Option<HoverEvent>,
}

impl Style {
    /// True if no field is set.
    pub fn is_empty(&self) -> bool {
        *self == Style::default()
    }
}

/// What a component displays.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// Literal text.
    Text(String),
    /// Text translated by the client.
    Translatable {
        /// Translation key.
        key: String,
        /// Text used when the client lacks the key.
        fallback: Option<String>,
        /// Arguments inserted into the translation.
        args: Vec<Component>,
    },
    /// The key bound to a control.
    Keybind(String),
}

impl Default for Content {
    fn default() -> Self {
        Content::Text(String::new())
    }
}

/// A chat component made of content, style and children that the server converts for the network.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Component {
    content: Content,
    style: Style,
    children: Vec<Component>,
}

impl Component {
    /// Literal text.
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: Content::Text(text.into()),
            ..Self::default()
        }
    }

    /// Translated text with arguments.
    pub fn translatable(key: impl Into<String>, args: Vec<Component>) -> Self {
        Self {
            content: Content::Translatable {
                key: key.into(),
                fallback: None,
                args,
            },
            ..Self::default()
        }
    }

    /// Translated text with arguments and a text for clients that lack the key.
    pub fn translatable_or(
        key: impl Into<String>,
        fallback: impl Into<String>,
        args: Vec<Component>,
    ) -> Self {
        Self {
            content: Content::Translatable {
                key: key.into(),
                fallback: Some(fallback.into()),
                args,
            },
            ..Self::default()
        }
    }

    /// The key bound to a control.
    pub fn keybind(key: impl Into<String>) -> Self {
        Self {
            content: Content::Keybind(key.into()),
            ..Self::default()
        }
    }

    /// Empty text.
    pub fn empty() -> Self {
        Self::default()
    }

    /// A line break.
    pub fn newline() -> Self {
        Self::text("\n")
    }

    /// Sets the color.
    pub fn color(mut self, color: impl Into<TextColor>) -> Self {
        self.style.color = Some(color.into());
        self
    }

    /// Sets bold.
    pub fn bold(mut self, on: bool) -> Self {
        self.style.bold = Some(on);
        self
    }

    /// Sets italic.
    pub fn italic(mut self, on: bool) -> Self {
        self.style.italic = Some(on);
        self
    }

    /// Sets underline.
    pub fn underlined(mut self, on: bool) -> Self {
        self.style.underlined = Some(on);
        self
    }

    /// Sets strikethrough.
    pub fn strikethrough(mut self, on: bool) -> Self {
        self.style.strikethrough = Some(on);
        self
    }

    /// Sets obfuscation.
    pub fn obfuscated(mut self, on: bool) -> Self {
        self.style.obfuscated = Some(on);
        self
    }

    /// Sets the click action.
    pub fn click(mut self, event: ClickEvent) -> Self {
        self.style.click = Some(event);
        self
    }

    /// Sets the hover action.
    pub fn hover(mut self, event: HoverEvent) -> Self {
        self.style.hover = Some(event);
        self
    }

    /// Sets the shift click insertion.
    pub fn insertion(mut self, text: impl Into<String>) -> Self {
        self.style.insertion = Some(text.into());
        self
    }

    /// Appends a child and returns self.
    pub fn append(mut self, child: impl Into<Component>) -> Self {
        self.children.push(child.into());
        self
    }

    /// Appends a child in place.
    pub fn push(&mut self, child: impl Into<Component>) {
        self.children.push(child.into());
    }

    /// The content.
    pub fn content(&self) -> &Content {
        &self.content
    }

    /// The style.
    pub fn style(&self) -> &Style {
        &self.style
    }

    /// Mutable style.
    pub fn style_mut(&mut self) -> &mut Style {
        &mut self.style
    }

    /// The children.
    pub fn children(&self) -> &[Component] {
        &self.children
    }

    /// Text without styling. Translations show their fallback or key.
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        self.write_plain(&mut out);
        out
    }

    fn write_plain(&self, out: &mut String) {
        match &self.content {
            Content::Text(t) => out.push_str(t),
            Content::Translatable { key, fallback, .. } => {
                out.push_str(fallback.as_deref().unwrap_or(key))
            }
            Content::Keybind(k) => out.push_str(k),
        }
        for child in &self.children {
            child.write_plain(out);
        }
    }

    /// True if this and all children show no text.
    pub fn is_empty(&self) -> bool {
        self.plain_text().is_empty()
    }
}

impl fmt::Display for Component {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.plain_text())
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
    fn builds_and_flattens() {
        let c = Component::text("Hello ")
            .color(NamedColor::Gold)
            .bold(true)
            .append(Component::text("world").color(TextColor::rgb(1, 2, 3)));
        assert_eq!(c.plain_text(), "Hello world");
        assert_eq!(c.style().color, Some(TextColor::Named(NamedColor::Gold)));
        assert_eq!(
            c.children()[0].style().color,
            Some(TextColor::Rgb(0x010203))
        );
        assert!(Component::empty().is_empty());
        assert!(Component::empty().style().is_empty());
        let named = Component::translatable_or("item.my.sword", "Sword", vec![]);
        assert_eq!(named.plain_text(), "Sword");
    }

    #[test]
    fn parses_colors() {
        assert_eq!(TextColor::parse("#ff8800"), Some(TextColor::Rgb(0xFF8800)));
        assert_eq!(
            TextColor::parse("dark_red"),
            Some(TextColor::Named(NamedColor::DarkRed))
        );
        assert_eq!(TextColor::parse("#fff"), None);
        assert_eq!(NamedColor::White.legacy_code(), 'f');
        assert_eq!(NamedColor::Gold.legacy_code(), '6');
    }
}
