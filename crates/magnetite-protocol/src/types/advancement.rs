// Advancement structures sent in update advancements.

use super::recipe::SlotStackTemplate;
use crate::{Decode, DecodeResult, Encode, read_varint, write_varint};
use magnetite_text::Component;

/// Advancement display data.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayInfo {
    pub title: Component,
    pub description: Component,
    pub icon: SlotStackTemplate,
    /// Frame, 0 task, 1 challenge, 2 goal.
    pub frame: i32,
    /// Background texture, root advancements only.
    pub background: Option<String>,
    /// Show a toast on completion.
    pub show_toast: bool,
    /// Hidden until completed.
    pub hidden: bool,
}

impl Encode for DisplayInfo {
    fn encode(&self, w: &mut Vec<u8>) {
        self.title.encode(w);
        self.description.encode(w);
        self.icon.encode(w);
        write_varint(w, self.frame);
        let flags = self.background.is_some() as i32
            | (self.show_toast as i32) << 1
            | (self.hidden as i32) << 2;
        flags.encode(w);
        if let Some(bg) = &self.background {
            bg.encode(w);
        }
    }
}

impl Decode for DisplayInfo {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        let title = Component::decode(r)?;
        let description = Component::decode(r)?;
        let icon = SlotStackTemplate::decode(r)?;
        let frame = read_varint(r)?;
        let flags = i32::decode(r)?;
        let background = if flags & 1 != 0 {
            Some(String::decode(r)?)
        } else {
            None
        };
        Ok(Self {
            title,
            description,
            icon,
            frame,
            background,
            show_toast: flags & 2 != 0,
            hidden: flags & 4 != 0,
        })
    }
}

/// Advancement as sent to the client.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct AdvancementData {
    /// Parent advancement id.
    pub parent: Option<String>,
    /// Display, if shown.
    pub display: Option<DisplayInfo>,
    /// Criteria groups, any group is enough.
    pub requirements: Vec<Vec<String>>,
    /// Telemetry flag.
    pub sends_telemetry_event: bool,
}

/// Advancement with its id.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct AdvancementHolder {
    /// Advancement id.
    pub id: String,
    /// Advancement.
    pub value: AdvancementData,
}

/// Advancement with its tree position.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct PositionedAdvancement {
    pub advancement: AdvancementHolder,
    /// X in the tab.
    pub x: f32,
    /// Y in the tab.
    pub y: f32,
}

/// Progress of one advancement.
#[derive(Debug, Clone, PartialEq, Default, Encode, Decode)]
pub struct AdvancementProgress {
    /// Criterion name with obtained time in epoch milliseconds.
    pub criteria: Vec<(String, Option<i64>)>,
}
