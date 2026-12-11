// Structure, jigsaw, test and test instance blocks, the game master blocks an operator edits.

use crate::behaviour::{Behaviour, PlaceContext, UseContext, UseResult};
use crate::level::{Dir, Level, Pos};
use crate::redstone::has_neighbor_signal;
use crate::state;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::types::ComponentValue;
use magnetite_world::BlockEntity;

/// Work a game master block asks of the game, which sees the whole world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MasterCall {
    /// A structure block got a rising redstone edge and runs its mode.
    StructureTrigger(Pos),
    /// A player placed a structure block and becomes its author.
    StructureAuthor(Pos, i32),
    /// A test block writes its message to the server log.
    TestLog(Pos),
}

/// Vanilla names of the structure block modes in protocol order.
pub const STRUCTURE_MODES: [&str; 4] = ["SAVE", "LOAD", "CORNER", "DATA"];

/// Vanilla names of the test block modes in protocol order.
pub const TEST_MODES: [&str; 4] = ["start", "log", "fail", "accept"];

fn byte(on: bool) -> Tag {
    Tag::Byte(on as i8)
}

/// Saved data of a new structure block, every field at its vanilla default.
pub fn structure_defaults(mode: &str) -> Compound {
    let mut c = Compound::new();
    for k in ["name", "author", "metadata"] {
        c.insert(k.into(), Tag::String(String::new()));
    }
    for (k, v) in [
        ("posX", 0),
        ("posY", 1),
        ("posZ", 0),
        ("sizeX", 0),
        ("sizeY", 0),
        ("sizeZ", 0),
    ] {
        c.insert(k.into(), Tag::Int(v));
    }
    c.insert("rotation".into(), Tag::String("NONE".into()));
    c.insert("mirror".into(), Tag::String("NONE".into()));
    c.insert("mode".into(), Tag::String(mode.to_ascii_uppercase()));
    c.insert("ignoreEntities".into(), byte(true));
    c.insert("strict".into(), byte(false));
    c.insert("powered".into(), byte(false));
    c.insert("showair".into(), byte(false));
    c.insert("showboundingbox".into(), byte(true));
    c.insert("integrity".into(), Tag::Float(1.0));
    c.insert("seed".into(), Tag::Long(0));
    c
}

/// Saved data of a new jigsaw block.
pub fn jigsaw_defaults() -> Compound {
    let mut c = Compound::new();
    for k in ["name", "target", "pool"] {
        c.insert(k.into(), Tag::String("minecraft:empty".into()));
    }
    c.insert("final_state".into(), Tag::String("minecraft:air".into()));
    c.insert("joint".into(), Tag::String("rollable".into()));
    c.insert("placement_priority".into(), Tag::Int(0));
    c.insert("selection_priority".into(), Tag::Int(0));
    c
}

/// Saved data of a new test block in a mode.
pub fn test_defaults(mode: &str) -> Compound {
    let mut c = Compound::new();
    c.insert("mode".into(), Tag::String(mode.to_owned()));
    c.insert("message".into(), Tag::String(String::new()));
    c.insert("powered".into(), byte(false));
    c
}

/// Saved data of a new test instance block, no test and a cleared status.
pub fn test_instance_defaults() -> Compound {
    let mut d = Compound::new();
    d.insert("size".into(), Tag::IntArray(vec![0, 0, 0]));
    d.insert("rotation".into(), Tag::String("none".into()));
    d.insert("ignore_entities".into(), byte(false));
    d.insert("status".into(), Tag::String("cleared".into()));
    let mut c = Compound::new();
    c.insert("data".into(), Tag::Compound(d));
    c
}

fn powered(level: &dyn Level, pos: Pos) -> bool {
    level
        .block_entity(pos)
        .and_then(|be| be.data.get("powered"))
        .and_then(Tag::as_i64)
        .is_some_and(|v| v != 0)
}

// Writes the powered flag, vanilla setPowered sends nothing to clients.
fn set_powered(level: &mut dyn Level, pos: Pos, on: bool) {
    if let Some(be) = level.block_entity_quiet(pos) {
        be.data.insert("powered".into(), byte(on));
    }
}

fn has_entity(level: &dyn Level, pos: Pos, kind: &str) -> bool {
    level.block_entity(pos).is_some_and(|be| be.kind == kind)
}

// The server side of useWithoutItem, the client opens the screen itself.
fn open(level: &dyn Level, pos: Pos, ctx: &UseContext, kind: &str) -> UseResult {
    if has_entity(level, pos, kind) && ctx.creative {
        UseResult::Success
    } else {
        UseResult::Pass
    }
}

/// Structure blocks.
pub struct StructureBlock;

impl Behaviour for StructureBlock {
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        let mode = state::prop(state, "mode").unwrap_or("load");
        Some(BlockEntity {
            kind: "minecraft:structure_block".into(),
            data: structure_defaults(mode),
        })
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        open(level, pos, ctx, "minecraft:structure_block")
    }
    fn placed_by(&self, level: &mut dyn Level, _state: u32, pos: Pos, player: Option<i32>) {
        if let Some(p) = player
            && has_entity(level, pos, "minecraft:structure_block")
        {
            level.master(MasterCall::StructureAuthor(pos, p));
        }
    }
    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        if !has_entity(level, pos, "minecraft:structure_block") {
            return;
        }
        let signal = has_neighbor_signal(level, pos);
        let was = powered(level, pos);
        if signal && !was {
            set_powered(level, pos, true);
            level.master(MasterCall::StructureTrigger(pos));
        } else if !signal && was {
            set_powered(level, pos, false);
        }
    }
}

/// Orientation a jigsaw block gets from the clicked face, like JigsawBlock getStateForPlacement.
pub fn jigsaw_orientation(face: Dir, horizontal: Dir) -> String {
    let top = if face.is_horizontal() {
        Dir::Up
    } else {
        horizontal.opposite()
    };
    format!("{}_{}", face.name(), top.name())
}

/// Jigsaw blocks.
pub struct JigsawBlock;

impl Behaviour for JigsawBlock {
    fn placement_state(&self, _level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let o = jigsaw_orientation(ctx.face, ctx.horizontal_facing());
        Some(state::with(default, "orientation", &o))
    }
    fn new_block_entity(&self, _state: u32) -> Option<BlockEntity> {
        Some(BlockEntity {
            kind: "minecraft:jigsaw".into(),
            data: jigsaw_defaults(),
        })
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        open(level, pos, ctx, "minecraft:jigsaw")
    }
}

fn test_mode(level: &dyn Level, pos: Pos) -> Option<String> {
    let be = level.block_entity(pos)?;
    if be.kind != "minecraft:test_block" {
        return None;
    }
    Some(
        be.data
            .get("mode")
            .and_then(Tag::as_str)
            .filter(|m| TEST_MODES.contains(m))
            .unwrap_or("fail")
            .to_owned(),
    )
}

/// Test blocks of block based game tests.
pub struct TestBlock;

impl Behaviour for TestBlock {
    fn placement_state(&self, _level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let mut s = default;
        if let Some(ComponentValue::BlockState(props)) =
            crate::items::stack::patched(&ctx.item, "minecraft:block_state")
            && let Some((_, mode)) = props.iter().find(|(k, _)| k == "mode")
        {
            s = state::with(s, "mode", mode);
        }
        Some(s)
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        let mode = state::prop(state, "mode").unwrap_or("start");
        Some(BlockEntity {
            kind: "minecraft:test_block".into(),
            data: test_defaults(mode),
        })
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        open(level, pos, ctx, "minecraft:test_block")
    }
    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        // Like TestBlockEntity reset, a start block lets its signal go.
        if test_mode(level, pos).as_deref() == Some("start") {
            set_powered(level, pos, false);
            crate::update::update_neighbors_at(level, pos, state::block_id(state));
        }
    }
    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        let Some(mode) = test_mode(level, pos) else {
            return;
        };
        if mode == "start" {
            return;
        }
        let signal = has_neighbor_signal(level, pos);
        let was = powered(level, pos);
        if signal && !was {
            set_powered(level, pos, true);
            // Only a log block does something outside a running game test.
            if mode == "log" {
                level.master(MasterCall::TestLog(pos));
            }
        } else if !signal && was {
            set_powered(level, pos, false);
        }
    }
    fn signal(&self, level: &dyn Level, state: u32, pos: Pos, _dir: Dir) -> i32 {
        // Like ownSignal, a powered start block gives weak power on every side.
        if state::prop(state, "mode") == Some("start") && powered(level, pos) {
            15
        } else {
            0
        }
    }
}

/// Test instance blocks that hold one game test.
pub struct TestInstanceBlock;

impl Behaviour for TestInstanceBlock {
    fn new_block_entity(&self, _state: u32) -> Option<BlockEntity> {
        Some(BlockEntity {
            kind: "minecraft:test_instance_block".into(),
            data: test_instance_defaults(),
        })
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        _state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        open(level, pos, ctx, "minecraft:test_instance_block")
    }
}

#[cfg(test)]
#[path = "game_master_tests.rs"]
mod tests;
