// Extracted per block redstone data, note block instruments and piston push reactions.

use crate::state;
use std::collections::HashMap;
use std::sync::OnceLock;

include!(concat!(env!("OUT_DIR"), "/redstone_data.rs"));

fn table() -> &'static HashMap<&'static str, (&'static str, &'static str)> {
    static T: OnceLock<HashMap<&'static str, (&'static str, &'static str)>> = OnceLock::new();
    T.get_or_init(|| BLOCK_DATA.iter().map(|&(n, i, p)| (n, (i, p))).collect())
}

/// How a block reacts to a piston, like vanilla PushReaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Push {
    /// Pushed and pulled.
    PushPull,
    /// Pushed but not pulled.
    Push,
    /// Breaks when pushed.
    Popped,
    /// Cannot move.
    Immovable,
    /// Moves without pushing entities.
    IgnoreEntity,
}

/// Piston push reaction of a state.
pub fn push_reaction(s: u32) -> Push {
    match table().get(state::name(s)).map(|e| e.1) {
        Some("PUSH") => Push::Push,
        Some("POPPED") => Push::Popped,
        Some("IMMOVEABLE") => Push::Immovable,
        Some("IGNORE_ENTITY") => Push::IgnoreEntity,
        _ => Push::PushPull,
    }
}

/// Note block instrument name of a state, harp when unknown.
pub fn instrument(s: u32) -> &'static str {
    table().get(state::name(s)).map_or("harp", |e| e.0)
}

/// True when the instrument plays from a note block below its block.
pub fn instrument_works_above(name: &str) -> bool {
    !matches!(
        name,
        "harp"
            | "basedrum"
            | "snare"
            | "hat"
            | "bass"
            | "flute"
            | "bell"
            | "guitar"
            | "chime"
            | "xylophone"
            | "iron_xylophone"
            | "cow_bell"
            | "didgeridoo"
            | "bit"
            | "banjo"
            | "pling"
            | "trumpet"
            | "trumpet_exposed"
            | "trumpet_oxidized"
            | "trumpet_weathered"
    )
}
