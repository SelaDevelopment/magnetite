// Tab list headers and footers of plugins.

use magnetite_data::packets::play::clientbound as cb;
use magnetite_protocol::{Encode, write_varint};
use magnetite_text::Component;
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::sync::Arc;

const KEPT: usize = 64;

/// A header or footer as plugins sent it and as clients read it.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct TabText {
    json: Vec<u8>,
    wire: Vec<u8>,
}

impl TabText {
    fn new(json: &[u8]) -> Self {
        let mut wire = Vec::new();
        crate::ui::text(json).encode(&mut wire);
        Self {
            json: json.to_vec(),
            wire,
        }
    }
}

/// The texts plugins sent last. Players mostly share them.
#[derive(Default)]
pub(crate) struct TabTexts(Vec<Option<Arc<TabText>>>);

impl TabTexts {
    /// The text of a JSON component.
    pub fn get(&mut self, json: &[u8]) -> Arc<TabText> {
        self.0.resize(KEPT, None);
        let hash = BuildHasherDefault::<DefaultHasher>::default().hash_one(json);
        let slot = &mut self.0[hash as usize % KEPT];
        match slot {
            Some(known) if known.json == json => known.clone(),
            _ => slot.insert(Arc::new(TabText::new(json))).clone(),
        }
    }
}

/// The header and footer of one player.
#[derive(Clone)]
pub(crate) struct Tab {
    pub header: Arc<TabText>,
    pub footer: Arc<TabText>,
}

impl Default for Tab {
    fn default() -> Self {
        let mut wire = Vec::new();
        Component::text("").encode(&mut wire);
        let empty = Arc::new(TabText {
            json: Vec::new(),
            wire,
        });
        Self {
            header: empty.clone(),
            footer: empty,
        }
    }
}

impl Tab {
    /// The packet that shows both texts.
    pub fn packet(&self) -> Vec<u8> {
        let (header, footer) = (&self.header.wire, &self.footer.wire);
        let mut out = Vec::with_capacity(header.len() + footer.len() + 5);
        write_varint(&mut out, cb::TAB_LIST);
        out.extend_from_slice(header);
        out.extend_from_slice(footer);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magnetite_protocol::Packet;
    use magnetite_protocol::packets::play::TabList;

    #[test]
    fn the_packet_is_the_one_of_both_texts() {
        let mut texts = TabTexts::default();
        let (head, foot) = (br#"{"text":"up","color":"red"}"#, br#""down""#);
        let tab = Tab {
            header: texts.get(head),
            footer: texts.get(foot),
        };
        let whole = TabList {
            header: crate::ui::text(head),
            footer: crate::ui::text(foot),
        };
        assert_eq!(tab.packet(), whole.to_bytes());
        let none = TabList {
            header: Component::text(""),
            footer: Component::text(""),
        };
        assert_eq!(Tab::default().packet(), none.to_bytes());
    }

    #[test]
    fn equal_texts_are_read_once() {
        let mut texts = TabTexts::default();
        let first = texts.get(br#""a""#);
        assert!(Arc::ptr_eq(&first, &texts.get(br#""a""#)));
        for i in 0..200 {
            let json = format!("\"{i}\"");
            assert_eq!(texts.get(json.as_bytes()).json, json.as_bytes());
        }
    }
}
