// Advancement packets.

use super::stack;
use crate::samples::{Sample, add};
use crate::types::advancement::{AdvancementProgress, PositionedAdvancement};
use crate::{Decode, DecodeError, DecodeResult, Encode, packet, read_varint, write_varint};
use magnetite_data::packets::play::{clientbound as cb, serverbound as sb};
use magnetite_text::Component;

/// Advancement updates.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct UpdateAdvancements {
    /// Clear the client state first.
    pub reset: bool,
    /// Added or changed advancements.
    pub added: Vec<PositionedAdvancement>,
    /// Removed advancement ids.
    pub removed: Vec<String>,
    /// Progress by advancement id.
    pub progress: Vec<(String, AdvancementProgress)>,
    /// Show the advancement screen toasts.
    pub show_advancements: bool,
}
packet!(
    UpdateAdvancements,
    Play,
    Clientbound,
    cb::UPDATE_ADVANCEMENTS
);

/// Selects an advancement tab.
#[derive(Debug, Clone, PartialEq, Encode, Decode)]
pub struct SelectAdvancementsTab {
    /// Tab id, none to close.
    pub tab: Option<String>,
}
packet!(
    SelectAdvancementsTab,
    Play,
    Clientbound,
    cb::SELECT_ADVANCEMENTS_TAB
);

/// Client opened a tab or closed the screen.
#[derive(Debug, Clone, PartialEq)]
pub enum SeenAdvancements {
    /// Opened the tab with this id.
    OpenedTab(String),
    /// Closed the screen.
    ClosedScreen,
}

impl Encode for SeenAdvancements {
    fn encode(&self, w: &mut Vec<u8>) {
        match self {
            Self::OpenedTab(tab) => {
                write_varint(w, 0);
                tab.encode(w);
            }
            Self::ClosedScreen => write_varint(w, 1),
        }
    }
}

impl Decode for SeenAdvancements {
    fn decode(r: &mut &[u8]) -> DecodeResult<Self> {
        match read_varint(r)? {
            0 => Ok(Self::OpenedTab(String::decode(r)?)),
            1 => Ok(Self::ClosedScreen),
            _ => Err(DecodeError::Invalid("advancement action")),
        }
    }
}
packet!(SeenAdvancements, Play, Serverbound, sb::SEEN_ADVANCEMENTS);

pub(crate) fn samples(out: &mut Vec<Sample>) {
    use crate::types::advancement::{AdvancementData, AdvancementHolder, DisplayInfo};

    let _id = uuid::uuid!("069a79f4-44e9-4726-a5be-fca90e38aaf5");

    let root = AdvancementHolder {
        id: "minecraft:story/root".into(),
        value: AdvancementData {
            parent: None,
            display: Some(DisplayInfo {
                title: Component::text("Minecraft"),
                description: Component::text("The beginning"),
                icon: stack("minecraft:grass_block", 1),
                frame: 0,
                background: Some("minecraft:gui/advancements/backgrounds/stone".into()),
                show_toast: false,
                hidden: false,
            }),
            requirements: vec![vec!["crafting_table".into()]],
            sends_telemetry_event: true,
        },
    };
    let child = AdvancementHolder {
        id: "minecraft:story/mine_stone".into(),
        value: AdvancementData {
            parent: Some("minecraft:story/root".into()),
            display: Some(DisplayInfo {
                title: Component::text("Stone Age"),
                description: Component::text("Mine stone"),
                icon: stack("minecraft:wooden_pickaxe", 1),
                frame: 2,
                background: None,
                show_toast: true,
                hidden: true,
            }),
            requirements: vec![vec!["a".into(), "b".into()], vec!["c".into()]],
            sends_telemetry_event: false,
        },
    };
    let hidden = AdvancementHolder {
        id: "minecraft:story/bare".into(),
        value: AdvancementData {
            parent: None,
            display: None,
            requirements: vec![],
            sends_telemetry_event: false,
        },
    };
    add(
        out,
        "play/update_advancements",
        UpdateAdvancements {
            reset: true,
            added: vec![
                PositionedAdvancement {
                    advancement: root,
                    x: 0.0,
                    y: 0.5,
                },
                PositionedAdvancement {
                    advancement: child,
                    x: 1.0,
                    y: 0.0,
                },
                PositionedAdvancement {
                    advancement: hidden,
                    x: 2.0,
                    y: 1.0,
                },
            ],
            removed: vec!["minecraft:story/old".into()],
            progress: vec![(
                "minecraft:story/root".into(),
                AdvancementProgress {
                    criteria: vec![
                        ("crafting_table".into(), Some(1_700_000_000_000)),
                        ("pending".into(), None),
                    ],
                },
            )],
            show_advancements: true,
        },
    );
    add(
        out,
        "play/update_advancements_empty",
        UpdateAdvancements {
            reset: false,
            added: vec![],
            removed: vec![],
            progress: vec![],
            show_advancements: false,
        },
    );
    add(
        out,
        "play/select_advancements_tab",
        SelectAdvancementsTab {
            tab: Some("minecraft:story/root".into()),
        },
    );
    add(
        out,
        "play/select_advancements_tab_none",
        SelectAdvancementsTab { tab: None },
    );
    add(
        out,
        "play/seen_advancements_opened",
        SeenAdvancements::OpenedTab("minecraft:story/root".into()),
    );
    add(
        out,
        "play/seen_advancements_closed",
        SeenAdvancements::ClosedScreen,
    );
}
