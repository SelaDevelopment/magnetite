// Command blocks with redstone edge, condition and comparator output, like vanilla CommandBlock.

use super::simple::{Facing, FacingBlock};
use crate::behaviour::{Behaviour, PlaceContext, UseAction, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, offset};
use crate::redstone::has_neighbor_signal;
use crate::state;
use magnetite_nbt::{Compound, Tag};
use magnetite_world::BlockEntity;

/// Block entity type of the three command blocks.
pub const COMMAND_BLOCK: &str = "minecraft:command_block";

/// How a command block runs, like CommandBlockEntity Mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandMode {
    /// A chain block, run by the block behind it.
    Sequence,
    /// A repeating block, every tick while active.
    Auto,
    /// An impulse block, once per activation.
    Redstone,
}

impl CommandMode {
    /// Mode id of the set command block packet.
    pub fn from_id(id: i32) -> CommandMode {
        match id {
            0 => CommandMode::Sequence,
            1 => CommandMode::Auto,
            _ => CommandMode::Redstone,
        }
    }

    /// Block of the mode.
    pub fn block(self) -> &'static str {
        match self {
            CommandMode::Sequence => "minecraft:chain_command_block",
            CommandMode::Auto => "minecraft:repeating_command_block",
            CommandMode::Redstone => COMMAND_BLOCK,
        }
    }
}

/// The mode of a command block state, none for other blocks.
pub fn command_mode(s: u32) -> Option<CommandMode> {
    Some(match state::name(s) {
        "minecraft:command_block" => CommandMode::Redstone,
        "minecraft:repeating_command_block" => CommandMode::Auto,
        "minecraft:chain_command_block" => CommandMode::Sequence,
        _ => return None,
    })
}

/// Facing of a command block state.
pub fn command_facing(s: u32) -> Dir {
    state::prop(s, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

/// True for a conditional command block state.
pub fn command_conditional(s: u32) -> bool {
    state::prop(s, "conditional") == Some("true")
}

fn flag(data: &Compound, key: &str, default: bool) -> bool {
    data.get(key)
        .and_then(Tag::as_i64)
        .map_or(default, |v| v != 0)
}

/// Successes of the last run, like getSuccessCount.
pub fn command_success(be: &BlockEntity) -> i32 {
    be.data
        .get("SuccessCount")
        .and_then(Tag::as_i64)
        .map_or(0, |v| v as i32)
}

/// The data of a new command block entity, automatic only for chain blocks.
pub fn fresh_command_data(s: u32) -> Compound {
    let mut c = Compound::new();
    c.insert("Command".into(), Tag::String(String::new()));
    c.insert("SuccessCount".into(), Tag::Int(0));
    c.insert("TrackOutput".into(), Tag::Byte(1));
    c.insert("UpdateLastExecution".into(), Tag::Byte(1));
    c.insert("powered".into(), Tag::Byte(0));
    c.insert("conditionMet".into(), Tag::Byte(0));
    let auto = command_mode(s) == Some(CommandMode::Sequence);
    c.insert("auto".into(), Tag::Byte(i8::from(auto)));
    c
}

/// Powered, automatic and condition met flags of a command block entity.
pub fn command_flags(level: &dyn Level, pos: Pos) -> Option<(bool, bool, bool)> {
    let be = level
        .block_entity(pos)
        .filter(|b| b.kind == COMMAND_BLOCK)?;
    let d = &be.data;
    Some((
        flag(d, "powered", false),
        flag(d, "auto", false),
        flag(d, "conditionMet", false),
    ))
}

// Writes a flag that clients never see.
fn set_flag(level: &mut dyn Level, pos: Pos, key: &str, on: bool) {
    if let Some(be) = level.block_entity_quiet(pos) {
        be.data.insert(key.into(), Tag::Byte(i8::from(on)));
    }
}

/// Sets the success count quietly, like setSuccessCount.
pub fn set_command_success(level: &mut dyn Level, pos: Pos, n: i32) {
    if let Some(be) = level.block_entity_quiet(pos) {
        be.data.insert("SuccessCount".into(), Tag::Int(n));
    }
}

/// Stores whether the condition holds like markConditionMet. A conditional block needs a success.
pub fn mark_condition_met(level: &mut dyn Level, pos: Pos) -> bool {
    let s = level.block(pos);
    let met = if command_conditional(s) {
        let behind = offset(pos, command_facing(s).opposite());
        command_mode(level.block(behind)).is_some()
            && level
                .block_entity(behind)
                .is_some_and(|b| b.kind == COMMAND_BLOCK && command_success(b) > 0)
    } else {
        true
    };
    set_flag(level, pos, "conditionMet", met);
    met
}

/// Marks the condition and ticks the block after one game tick, like scheduleTick.
pub fn schedule_command_block(level: &mut dyn Level, pos: Pos) {
    let s = level.block(pos);
    if command_mode(s).is_none() {
        return;
    }
    mark_condition_met(level, pos);
    level.schedule_tick(pos, state::block_id(s), 1, 0);
}

/// Sets the automatic flag and starts a block that just turned automatic, like setAutomatic.
pub fn set_command_auto(level: &mut dyn Level, pos: Pos, auto: bool) {
    let Some((powered, was, _)) = command_flags(level, pos) else {
        return;
    };
    set_flag(level, pos, "auto", auto);
    let sequence = command_mode(level.block(pos)) == Some(CommandMode::Sequence);
    if !was && auto && !powered && !sequence {
        schedule_command_block(level, pos);
    }
}

/// A new mode starts a repeating block that is powered or automatic, like onModeSwitch.
pub fn command_mode_switched(level: &mut dyn Level, pos: Pos) {
    let Some((powered, auto, _)) = command_flags(level, pos) else {
        return;
    };
    if command_mode(level.block(pos)) == Some(CommandMode::Auto) && (powered || auto) {
        schedule_command_block(level, pos);
    }
}

// The rising edge of power starts an impulse or repeating block one tick later.
fn set_powered_and_update(level: &mut dyn Level, pos: Pos, powered: bool) {
    let Some((was, auto, _)) = command_flags(level, pos) else {
        return;
    };
    if powered == was {
        return;
    }
    set_flag(level, pos, "powered", powered);
    if !powered || auto || command_mode(level.block(pos)) == Some(CommandMode::Sequence) {
        return;
    }
    schedule_command_block(level, pos);
}

/// Impulse, chain and repeating command blocks.
pub struct CommandBlock;

impl Behaviour for CommandBlock {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        FacingBlock(Facing::LookOpposite).placement_state(level, ctx, default)
    }

    fn new_block_entity(&self, s: u32) -> Option<BlockEntity> {
        Some(BlockEntity {
            kind: COMMAND_BLOCK.into(),
            data: fresh_command_data(s),
        })
    }

    fn neighbor_changed(&self, level: &mut dyn Level, _s: u32, pos: Pos, _src: u32, _moved: bool) {
        let powered = has_neighbor_signal(level, pos);
        set_powered_and_update(level, pos, powered);
    }

    fn placed_by(&self, level: &mut dyn Level, s: u32, pos: Pos, _player: Option<i32>) {
        // An item without block entity data leaves the fresh data, which then follows the rules.
        let fresh = level
            .block_entity(pos)
            .is_some_and(|b| b.data == fresh_command_data(s));
        if fresh {
            let track = level.rule("send_command_feedback") != 0;
            set_flag(level, pos, "TrackOutput", track);
        }
        let powered = has_neighbor_signal(level, pos);
        set_powered_and_update(level, pos, powered);
    }

    fn tick(&self, level: &mut dyn Level, _s: u32, pos: Pos) {
        if command_flags(level, pos).is_some() {
            level.run_command_block(pos);
        }
    }

    fn analog_output(&self, level: &dyn Level, _s: u32, pos: Pos) -> Option<i32> {
        Some(
            level
                .block_entity(pos)
                .filter(|b| b.kind == COMMAND_BLOCK)
                .map_or(0, command_success),
        )
    }

    fn use_without_item(
        &self,
        level: &mut dyn Level,
        _s: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        // Only an operator in creative may edit, like canUseGameMasterBlocks.
        if !ctx.creative || command_flags(level, pos).is_none() {
            return UseResult::Pass;
        }
        ctx.actions.push(UseAction::OpenCommandBlock { pos });
        UseResult::Success
    }
}

/// Mob spawner blocks, whose block entity ticks in the game, like SpawnerBlock.
pub struct SpawnerBlock;

impl Behaviour for SpawnerBlock {
    fn new_block_entity(&self, s: u32) -> Option<BlockEntity> {
        super::attached::default_entity(s)
    }

    fn triggered_event(&self, _l: &mut dyn Level, _s: u32, _p: Pos, b0: u8, _b1: u8) -> bool {
        // Event one tells clients to restart the delay, like onEventTriggered.
        b0 == 1
    }
}
