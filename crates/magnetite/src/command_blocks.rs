// Command blocks and minecarts on the main thread, like CommandBlock tick and performCommand.

use crate::blocks::{BlockOut, GameLevel, WorldInfo};
use crate::game::Game;
use crate::packets::PlayerCtx;
use magnetite_block::blocks::{self as cb, COMMAND_BLOCK, CommandMode};
use magnetite_block::{Dir, Level, Pos, offset};
use magnetite_command::Source;
use magnetite_command::exec::BlockOutput;
use magnetite_command::lang::{text, tr};
use magnetite_command::rules::id as rule;
use magnetite_entity::{CartKind, Ext};
use magnetite_lattice::ChunkMap;
use magnetite_nbt::{Compound, Tag};
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{
    BlockEntityData, SetCommandBlock, SetCommandMinecart, SystemChat,
};
use magnetite_protocol::types::BlockPos;
use magnetite_text::Component;
use magnetite_world::{BlockEntity, Chunk, ChunkPos};
use std::cell::RefCell;
use std::rc::Rc;

/// Command block work the stages hand to the main thread, where commands may run.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Work {
    /// The scheduled tick of a command block.
    Tick(Pos),
    /// A player set a command block, like handleSetCommandBlock.
    Edit(i32, SetCommandBlock),
    /// A player set a command block minecart, like handleSetCommandMinecart.
    EditCart(i32, SetCommandMinecart),
}

/// The command part of a command block or minecart under the vanilla keys, like BaseCommandBlock.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct BaseCommand {
    /// The command line.
    pub command: String,
    /// Successes of the last run.
    pub success: i32,
    /// Messages are kept as the last output.
    pub track: bool,
    /// The last message with its time.
    pub last_output: Option<Component>,
    /// The last run is remembered, so a block runs once a tick at most.
    pub update_last_execution: bool,
    /// Game time of the last run, minus one for none.
    pub last_execution: i64,
}

fn flag(c: &Compound, key: &str, default: bool) -> bool {
    c.get(key).and_then(Tag::as_i64).map_or(default, |v| v != 0)
}

impl BaseCommand {
    /// The command from saved data, like BaseCommandBlock load.
    pub fn load(c: &Compound) -> BaseCommand {
        let track = flag(c, "TrackOutput", true);
        let update = flag(c, "UpdateLastExecution", true);
        let last_execution = match c.get("LastExecution").and_then(Tag::as_i64) {
            Some(t) if update => t,
            _ => -1,
        };
        BaseCommand {
            command: c
                .get("Command")
                .and_then(Tag::as_str)
                .unwrap_or_default()
                .to_owned(),
            success: c
                .get("SuccessCount")
                .and_then(Tag::as_i64)
                .map_or(0, |v| v as i32),
            track,
            last_output: c
                .get("LastOutput")
                .filter(|_| track)
                .map(magnetite_command::util::component_from_nbt),
            update_last_execution: update,
            last_execution,
        }
    }

    /// Writes the vanilla keys, like BaseCommandBlock save. A custom name stays as it is.
    pub fn save(&self, c: &mut Compound) {
        c.insert("Command".into(), Tag::String(self.command.clone()));
        c.insert("SuccessCount".into(), Tag::Int(self.success));
        c.insert("TrackOutput".into(), Tag::Byte(i8::from(self.track)));
        match (&self.last_output, self.track) {
            (Some(o), true) => {
                c.insert("LastOutput".into(), o.to_nbt());
            }
            _ => {
                c.shift_remove("LastOutput");
            }
        }
        let update = self.update_last_execution;
        c.insert("UpdateLastExecution".into(), Tag::Byte(i8::from(update)));
        if update && self.last_execution != -1 {
            c.insert("LastExecution".into(), Tag::Long(self.last_execution));
        } else {
            c.shift_remove("LastExecution");
        }
    }

    /// A new command, which resets the success count, like setCommand.
    fn set_command(&mut self, command: &str, track: bool) {
        self.command = command.to_owned();
        self.success = 0;
        self.track = track;
        if !track {
            self.last_output = None;
        }
    }
}

/// Who runs a command block command, which plugins see as the sender.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sender {
    /// A command block at a position.
    Block(Pos),
    /// A command block minecart by id.
    Cart(i32),
}

fn chunk(game: &Game, pos: Pos) -> Option<&Chunk> {
    let cell = game.chunks.get(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))?;
    // Safe because this runs on the tick thread outside the stages.
    Some(unsafe { cell.get() })
}

fn state_at(game: &Game, pos: Pos) -> u32 {
    chunk(game, pos).map_or(0, |c| {
        c.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize)
    })
}

// Saved data of the command block entity at a position.
fn data(game: &Game, pos: Pos) -> Option<&Compound> {
    chunk(game, pos)?
        .block_entity(pos[0] & 15, pos[1], pos[2] & 15)
        .filter(|b| b.kind == COMMAND_BLOCK)
        .map(|b| &b.data)
}

// Saved data to change quietly, command blocks send clients nothing.
fn data_mut(game: &mut Game, pos: Pos) -> Option<&mut Compound> {
    let c = game
        .chunks
        .get_mut(&ChunkPos::new(pos[0] >> 4, pos[2] >> 4))?
        .inner_mut();
    c.block_entity_mut(pos[0] & 15, pos[1], pos[2] & 15)
        .filter(|b| b.kind == COMMAND_BLOCK)
        .map(|b| &mut b.data)
}

fn write(game: &mut Game, pos: Pos, base: &BaseCommand) {
    if let Some(d) = data_mut(game, pos) {
        base.save(d);
    }
}

// Block code on the whole world with facts read once, then its effects.
fn with<R>(
    game: &mut Game,
    info: WorldInfo,
    f: impl FnOnce(&mut GameLevel<'_, ChunkMap>) -> R,
) -> R {
    let mut out = BlockOut::default();
    let r = {
        let mut level = GameLevel::new(&mut game.chunks, info, game.tick, &mut out)
            .with_entities(&game.entities);
        f(&mut level)
    };
    game.apply_block_out(out);
    r
}

fn set_success(game: &mut Game, pos: Pos, n: i32) {
    if let Some(d) = data_mut(game, pos) {
        d.insert("SuccessCount".into(), Tag::Int(n));
    }
}

// Yaw of a facing, like Direction toYRot, up and down give the east value.
fn yaw(d: Dir) -> f32 {
    match d {
        Dir::South => 0.0,
        Dir::West => 90.0,
        Dir::North => 180.0,
        _ => 270.0,
    }
}

/// Runs main thread command block work from a stage.
pub(crate) fn apply(game: &mut Game, w: Work) {
    match w {
        Work::Tick(pos) => tick(game, pos),
        Work::Edit(player, p) => edit(game, player, p),
        Work::EditCart(player, p) => edit_cart(game, player, p),
    }
}

/// The scheduled tick of a command block, like CommandBlock tick.
pub(crate) fn tick(game: &mut Game, pos: Pos) {
    let state = state_at(game, pos);
    let Some(mode) = cb::command_mode(state) else {
        return;
    };
    let Some(d) = data(game, pos) else {
        return;
    };
    let command_set = !BaseCommand::load(d).command.is_empty();
    let was_met = flag(d, "conditionMet", false);
    let block = magnetite_block::state::block_id(state);
    let info = game.world_info();
    match mode {
        CommandMode::Auto => {
            with(game, info, |l| cb::mark_condition_met(l, pos));
            if was_met {
                execute(game, info, pos, state, command_set);
            } else if cb::command_conditional(state_at(game, pos)) {
                set_success(game, pos, 0);
            }
            let again = data(game, pos)
                .is_some_and(|d| flag(d, "powered", false) || flag(d, "auto", false));
            if again {
                with(game, info, |l| l.schedule_tick(pos, block, 1, 0));
            }
        }
        CommandMode::Redstone => {
            if was_met {
                execute(game, info, pos, state, command_set);
            } else if cb::command_conditional(state_at(game, pos)) {
                set_success(game, pos, 0);
            }
        }
        CommandMode::Sequence => {}
    }
    with(game, info, |l| {
        magnetite_block::update_neighbour_for_output_signal(l, pos, block)
    });
}

// Runs the block, then the chain in front of it, like CommandBlock execute.
fn execute(game: &mut Game, info: WorldInfo, pos: Pos, state: u32, command_set: bool) {
    if command_set {
        perform_block(game, pos);
    } else {
        set_success(game, pos, 0);
    }
    execute_chain(game, info, pos, cb::command_facing(state));
}

// Chain blocks in a row run one after another in the same tick, like executeChain.
fn execute_chain(game: &mut Game, info: WorldInfo, from: Pos, dir: Dir) {
    let max = game.world.cmd.rules.int(rule::MAX_COMMAND_SEQUENCE_LENGTH);
    let (mut left, mut pos, mut dir) = (max, from, dir);
    loop {
        let go = left > 0;
        left -= 1;
        if !go {
            break;
        }
        pos = offset(pos, dir);
        let s = state_at(game, pos);
        let Some(d) = data(game, pos) else {
            break;
        };
        if cb::command_mode(s) != Some(CommandMode::Sequence) {
            break;
        }
        if flag(d, "powered", false) || flag(d, "auto", false) {
            if with(game, info, |l| cb::mark_condition_met(l, pos)) {
                if !perform_block(game, pos) {
                    break;
                }
                let block = magnetite_block::state::block_id(s);
                with(game, info, |l| {
                    magnetite_block::update_neighbour_for_output_signal(l, pos, block)
                });
            } else if cb::command_conditional(s) {
                set_success(game, pos, 0);
            }
        }
        dir = cb::command_facing(s);
    }
    if left <= 0 {
        tracing::warn!(
            "Command Block chain tried to execute more than {} steps!",
            max.max(0)
        );
    }
}

// Hours, minutes and seconds of the local time of the server, like ZonedDateTime now.
fn local_clock() -> [u32; 3] {
    let t = crate::logs::local_now();
    [t.hour, t.minute, t.second]
}

// Where the messages of one run go, stamped with the local time.
fn output(track: bool) -> Rc<RefCell<BlockOutput>> {
    Rc::new(RefCell::new(BlockOutput {
        track,
        clock: Some(local_clock),
        ..Default::default()
    }))
}

// The plain text of a saved custom name, the at sign without one, like getName.
fn name_of(d: &Compound) -> String {
    d.get("CustomName")
        .map(|t| magnetite_command::util::component_from_nbt(t).plain_text())
        .unwrap_or_else(|| "@".to_owned())
}

// Runs the command of a block once a game tick at most, like BaseCommandBlock performCommand.
fn perform_block(game: &mut Game, pos: Pos) -> bool {
    let now = game.world.game_time;
    let Some(d) = data(game, pos) else {
        return false;
    };
    let name = name_of(d);
    let mut base = BaseCommand::load(d);
    if now == base.last_execution {
        return false;
    }
    if base.command.eq_ignore_ascii_case("Searge") {
        base.last_output = Some(Component::text("#itzlipofutzli"));
        base.success = 1;
        write(game, pos, &base);
        return true;
    }
    base.success = 0;
    let enabled = game.world.cmd.rules.bool(rule::COMMAND_BLOCKS_WORK);
    if enabled && !base.command.is_empty() {
        base.last_output = None;
        write(game, pos, &base);
        let facing = cb::command_facing(state_at(game, pos));
        let source = Source {
            player: None,
            name,
            uuid: None,
            level: 2,
            pos: [
                pos[0] as f64 + 0.5,
                pos[1] as f64 + 0.5,
                pos[2] as f64 + 0.5,
            ],
            rot: [yaw(facing), 0.0],
        };
        let out = output(base.track);
        let n = run(game, Sender::Block(pos), source, &base.command, &out);
        // The command may have changed or removed the block, the block as it is now counts.
        let Some(d) = data(game, pos) else {
            return true;
        };
        base = BaseCommand::load(d);
        base.success += n;
        let out = out.borrow();
        if out.count > 0 {
            base.last_output.clone_from(&out.last);
        }
    }
    base.last_execution = if base.update_last_execution { now } else { -1 };
    write(game, pos, &base);
    true
}

/// A command block minecart on a powered activator rail runs its command, like activateMinecart.
pub(crate) fn perform_cart(game: &mut Game, cart: i32) {
    let now = game.world.game_time;
    let Some(e) = game.entities.get(cart) else {
        return;
    };
    let Some(Ext::Cart(c)) = e.ext() else {
        return;
    };
    if c.kind != CartKind::CommandBlock || e.removed {
        return;
    }
    let mut base = BaseCommand::load(&c.command_block);
    let (at, rot, uuid) = ([e.pos.x, e.pos.y, e.pos.z], [e.yaw, e.pitch], e.uuid);
    if now == base.last_execution {
        return;
    }
    // Searge answers without a run, so the time of the last run stays.
    if base.command.eq_ignore_ascii_case("Searge") {
        base.last_output = Some(Component::text("#itzlipofutzli"));
        base.success = 1;
        save_cart(game, cart, &base);
        return;
    }
    let mut said = false;
    base.success = 0;
    let enabled = game.world.cmd.rules.bool(rule::COMMAND_BLOCKS_WORK);
    if enabled && !base.command.is_empty() {
        base.last_output = None;
        save_cart(game, cart, &base);
        let name = game
            .command_target(cart)
            .map_or_else(|| "Minecart with Command Block".to_owned(), |t| t.name);
        let source = Source {
            player: Some(cart),
            name,
            uuid: Some(uuid),
            level: 2,
            pos: at,
            rot,
        };
        let out = output(base.track);
        let n = run(game, Sender::Cart(cart), source, &base.command, &out);
        if let Some(Ext::Cart(c)) = game.entities.get(cart).and_then(|e| e.ext()) {
            base = BaseCommand::load(&c.command_block);
        }
        base.success += n;
        let out = out.borrow();
        if out.count > 0 {
            base.last_output.clone_from(&out.last);
            said = true;
        }
    }
    base.last_execution = if base.update_last_execution { now } else { -1 };
    save_cart(game, cart, &base);
    // Like onUpdated, which only messages call.
    if said && let Some(e) = game.entities.get_mut(cart) {
        e.sync_command_cart();
    }
}

fn save_cart(game: &mut Game, cart: i32, base: &BaseCommand) {
    if let Some(Ext::Cart(c)) = game.entities.get_mut(cart).and_then(|e| e.ext_mut()) {
        base.save(&mut c.command_block);
    }
}

// Runs a line for a command block sender, native then Java plugins, then vanilla like Paper.
fn run(
    game: &mut Game,
    sender: Sender,
    source: Source,
    line: &str,
    out: &Rc<RefCell<BlockOutput>>,
) -> i32 {
    let mut line = line.strip_prefix('/').unwrap_or(line).to_owned();
    if game.native.is_active() {
        let dim = game.dims.active;
        let at = magnetite_api::world::Location {
            world: magnetite_api::world::WorldId::from_raw(u32::from(dim)),
            position: magnetite_api::world::Vec3::new(source.pos[0], source.pos[1], source.pos[2]),
            yaw: source.rot[0],
            pitch: source.rot[1],
        };
        if let Some((n, said)) = game.native.run_block_command(&source.name, at, &line) {
            for m in said {
                out.borrow_mut().record(m);
            }
            return n;
        }
    }
    // A minecart sends its block position and id, so Java makes it the sender.
    let (pos, cart) = match sender {
        Sender::Block(pos) => (pos, None),
        Sender::Cart(id) => (source.pos.map(|c| c.floor() as i32), Some(id)),
    };
    if let Some(v) =
        crate::plugin_events::block_command(game.dims.active, pos, cart, &source.name, &line)
    {
        let mut r = v.reader();
        let rewritten = r.str().map(str::to_owned);
        for _ in 0..r.int().unwrap_or(0) {
            if let Some(json) = r.str() {
                out.borrow_mut().record(Component::from_json_str(json));
            }
        }
        if v.cancelled() {
            return 0;
        }
        if v.has(crate::plugin_events::HANDLED) {
            return i32::from(v.has(crate::plugin_events::SUCCEEDED));
        }
        if let Some(l) = rewritten {
            line = l.strip_prefix('/').unwrap_or(&l).to_owned();
        }
    }
    game.run_block_command(source, &line, out.clone())
}

/// A loaded block entity starts a command block that turned automatic, like setAutomatic.
pub(crate) fn loaded(game: &mut Game, pos: Pos, old: &Compound) {
    let state = state_at(game, pos);
    let Some(mode) = cb::command_mode(state) else {
        return;
    };
    let Some(d) = data(game, pos) else {
        return;
    };
    let was = flag(old, "auto", false);
    let start = !was && flag(d, "auto", false) && !flag(d, "powered", false);
    if start && mode != CommandMode::Sequence {
        let info = game.world_info();
        with(game, info, |l| cb::schedule_command_block(l, pos));
    }
}

// True for an operator in creative, like canUseGameMasterBlocks.
fn game_master(game: &mut Game, player: i32) -> bool {
    let Some(e) = game.entities.get(player) else {
        return false;
    };
    e.player().is_some_and(|p| p.creative) && game.lists.lock().level(e.uuid) >= 2
}

fn tell(game: &Game, player: i32, message: Component) {
    if let Some(v) = game.views.get(&player) {
        v.link.send(&SystemChat {
            message,
            overlay: false,
        });
    }
}

// The answer to a set command, success or disabled.
fn set_message(game: &Game, player: i32, command: &str) {
    if command.is_empty() {
        return;
    }
    let key = if game.world.cmd.rules.bool(rule::COMMAND_BLOCKS_WORK) {
        "advMode.setCommand.success"
    } else {
        "advMode.setCommand.disabled"
    };
    tell(game, player, tr(key, vec![text(command)]));
}

// A player set a command block, like handleSetCommandBlock.
fn edit(game: &mut Game, player: i32, p: SetCommandBlock) {
    if !game_master(game, player) {
        tell(game, player, tr("advMode.notAllowed", vec![]));
        return;
    }
    let pos = [p.pos.x, p.pos.y, p.pos.z];
    let state = state_at(game, pos);
    let Some(old_mode) = cb::command_mode(state) else {
        return;
    };
    let Some(saved) = data(game, pos).cloned() else {
        return;
    };
    let mode = CommandMode::from_id(p.mode);
    let (track, conditional, auto) = (p.flags & 1 != 0, p.flags & 2 != 0, p.flags & 4 != 0);
    let facing = cb::command_facing(state);
    let target = magnetite_data::blocks::default_state(mode.block()).map(|s| {
        let s = magnetite_block::state::with(s, "facing", facing.name());
        magnetite_block::state::with(s, "conditional", if conditional { "true" } else { "false" })
    });
    let info = game.world_info();
    if let Some(target) = target.filter(|t| *t != state) {
        with(game, info, |l| {
            magnetite_block::set_block(l, pos, target, magnetite_block::flags::CLIENTS);
            // The block keeps its block entity, like the vanilla handler puts it back.
            l.set_block_entity(
                pos,
                BlockEntity {
                    kind: COMMAND_BLOCK.into(),
                    data: saved.clone(),
                },
            );
        });
    }
    let mut base = BaseCommand::load(&saved);
    base.set_command(&p.command, track);
    write(game, pos, &base);
    with(game, info, |l| {
        cb::set_command_auto(l, pos, auto);
        if old_mode != mode {
            cb::command_mode_switched(l, pos);
        }
    });
    set_message(game, player, &p.command);
}

// A player set a command block minecart, like handleSetCommandMinecart.
fn edit_cart(game: &mut Game, player: i32, p: SetCommandMinecart) {
    if !game_master(game, player) {
        tell(game, player, tr("advMode.notAllowed", vec![]));
        return;
    }
    let enabled = game.world.cmd.rules.bool(rule::COMMAND_BLOCKS_WORK);
    let Some(e) = game.entities.get_mut(p.entity) else {
        return;
    };
    let Some(Ext::Cart(c)) = e.ext_mut() else {
        return;
    };
    if c.kind != CartKind::CommandBlock {
        return;
    }
    let mut base = BaseCommand::load(&c.command_block);
    base.set_command(&p.command, p.track_output);
    base.save(&mut c.command_block);
    if enabled {
        e.sync_command_cart();
    }
    set_message(game, player, &p.command);
}

/// Queues the set command packets for the main thread.
pub(crate) fn packet(ctx: &mut PlayerCtx<'_, '_, '_>, id: i32, body: &[u8]) {
    use magnetite_data::packets::play::serverbound as sb;
    let work = match id {
        sb::SET_COMMAND_BLOCK => SetCommandBlock::decode(&mut &body[..])
            .ok()
            .map(|p| Work::Edit(ctx.id, p)),
        sb::SET_COMMAND_MINECART => SetCommandMinecart::decode(&mut &body[..])
            .ok()
            .map(|p| Work::EditCart(ctx.id, p)),
        _ => None,
    };
    if let Some(w) = work {
        ctx.out.blocks.command_blocks.push(w);
    }
}

/// Sends the full data of a command block to a creative operator, like openCommandBlock.
pub(crate) fn open_editor(ctx: &mut PlayerCtx<'_, '_, '_>, pos: Pos) {
    let Some(p) = ctx.player.player() else {
        return;
    };
    let op = ctx.shared.lists.lock().level(ctx.player.uuid) >= 2;
    if !p.creative || !op {
        return;
    }
    let Ok(Some(c)) = ctx.lease.chunk(ChunkPos::new(pos[0] >> 4, pos[2] >> 4)) else {
        return;
    };
    let Some(be) = c
        .block_entity(pos[0] & 15, pos[1], pos[2] & 15)
        .filter(|b| b.kind == COMMAND_BLOCK)
    else {
        return;
    };
    let Some(kind) = magnetite_data::registries::BLOCK_ENTITY_TYPE.id(COMMAND_BLOCK) else {
        return;
    };
    // Only what the block entity saves, like saveCustomOnly.
    let mut tag = Compound::new();
    if let Some(name) = be.data.get("CustomName") {
        tag.insert("CustomName".into(), name.clone());
    }
    BaseCommand::load(&be.data).save(&mut tag);
    for k in ["powered", "conditionMet", "auto"] {
        let on = flag(&be.data, k, false);
        tag.insert(k.into(), Tag::Byte(i8::from(on)));
    }
    p.link.send(&BlockEntityData {
        pos: BlockPos {
            x: pos[0],
            y: pos[1],
            z: pos[2],
        },
        kind: kind as i32,
        tag: Tag::Compound(tag),
    });
}

#[cfg(test)]
#[path = "command_blocks_tests.rs"]
mod tests;
