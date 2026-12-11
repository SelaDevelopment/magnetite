#![doc = "Per block data from the vanilla classes, hardness, sounds, items and block entities."]
use crate::blocks::BLOCKS;

/// Sound events of a sound type.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SoundData {
    /// Volume multiplier.
    pub volume: f32,
    /// Pitch multiplier.
    pub pitch: f32,
    /// Break sound event name.
    pub break_sound: &'static str,
    /// Step sound event name.
    pub step: &'static str,
    /// Place sound event name.
    pub place: &'static str,
    /// Hit sound event name.
    pub hit: &'static str,
    /// Fall sound event name.
    pub fall: &'static str,
}

/// Data shared by all states of a block.
#[derive(Debug, Clone, Copy)]
pub struct BlockData {
    chain: &'static [u16],
    /// Time to break by hand, negative for unbreakable.
    pub destroy_time: f32,
    pub explosion_resistance: f32,
    /// Drops need the right tool.
    pub requires_tool: bool,
    sound: u16,
    item: &'static str,
    block_entity: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/block_data.rs"));

impl BlockData {
    /// Simple Java class name.
    pub fn class(&self) -> &'static str {
        CLASSES[self.chain[0] as usize]
    }
    /// Superclass names from the direct parent up to BlockBehaviour.
    pub fn supers(&self) -> impl Iterator<Item = &'static str> {
        self.chain[1..].iter().map(|&c| CLASSES[c as usize])
    }
    /// True when the class or any superclass has this simple name.
    pub fn is_a(&self, class: &str) -> bool {
        self.chain.iter().any(|&c| CLASSES[c as usize] == class)
    }
    /// Sound type.
    pub fn sound(&self) -> &'static SoundData {
        &SOUNDS[self.sound as usize]
    }
    /// Item registry name of the block, none for blocks without an item.
    pub fn item(&self) -> Option<&'static str> {
        (!self.item.is_empty()).then_some(self.item)
    }
    /// Block entity type name, none when the block has no block entity.
    pub fn block_entity(&self) -> Option<&'static str> {
        (!self.block_entity.is_empty()).then_some(self.block_entity)
    }
}

/// Data of the block owning a state.
pub fn of_state(state: u32) -> &'static BlockData {
    let i = BLOCKS.partition_point(|b| b.first_state <= state);
    &BLOCK_DATA[i.saturating_sub(1)]
}

/// Data of a block by name.
pub fn of_name(name: &str) -> Option<&'static BlockData> {
    crate::blocks::by_name(name).map(|b| of_state(b.first_state))
}

/// Simple Java class name of the block owning a state.
pub fn class(state: u32) -> &'static str {
    of_state(state).class()
}

/// True when the block class or a superclass has this simple name.
pub fn is_a(state: u32, class: &str) -> bool {
    of_state(state).is_a(class)
}

/// Break time by hand, negative for unbreakable.
pub fn destroy_time(state: u32) -> f32 {
    of_state(state).destroy_time
}

pub fn explosion_resistance(state: u32) -> f32 {
    of_state(state).explosion_resistance
}

/// True when drops need the right tool.
pub fn requires_tool(state: u32) -> bool {
    of_state(state).requires_tool
}

/// Sound type of the block.
pub fn sound(state: u32) -> &'static SoundData {
    of_state(state).sound()
}

/// Item registry name of the block.
pub fn item(state: u32) -> Option<&'static str> {
    of_state(state).item()
}

/// Block entity type name of the block.
pub fn block_entity(state: u32) -> Option<&'static str> {
    of_state(state).block_entity()
}

/// True when the state receives random ticks.
pub fn is_randomly_ticking(state: u32) -> bool {
    STATE_FLAGS.get(state as usize).is_some_and(|f| f & 1 != 0)
}

/// True when the state is a redstone conductor.
pub fn is_redstone_conductor(state: u32) -> bool {
    STATE_FLAGS.get(state as usize).is_some_and(|f| f & 2 != 0)
}
