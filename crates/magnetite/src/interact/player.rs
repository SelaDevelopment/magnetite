// Shared helpers for the interaction code.

use crate::blocks::{BlockOut, GameLevel};
use crate::game::{GameEntity, Shared};
use crate::host::{flag, given, right};
use crate::packets::PlayerCtx;
use magnetite_block::{Clicker, Dir, Level, Pos, UseContext};
use magnetite_command::GameMode;
use magnetite_entity::Effect;
use magnetite_lattice::TileLease;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{BlockUpdate, SetPlayerInventory};
use magnetite_protocol::types::{BlockPos, ItemStack};
use std::sync::atomic::Ordering;

/// Level over the lease of the player.
pub(super) fn level<'a, 'l>(
    lease: &'a mut TileLease<'l>,
    shared: &Shared<'_>,
    id: i32,
    out: &'a mut BlockOut,
) -> GameLevel<'a, TileLease<'l>> {
    let seed = shared
        .tick
        .wrapping_mul(0x9e37_79b9)
        .wrapping_add(id as u64);
    GameLevel::new(lease, shared.world, seed, out)
}

/// Facts about a player the interaction code reads.
#[derive(Debug, Clone)]
pub(crate) struct Me {
    pub id: i32,
    pub uuid: uuid::Uuid,
    pub pos: [f64; 3],
    pub eye: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub mode: GameMode,
    pub sneaking: bool,
    pub on_ground: bool,
    pub selected: usize,
    /// Block interaction range.
    pub reach: f64,
    /// Rights by permission.
    pub rights: u32,
}

impl Me {
    pub fn creative(&self) -> bool {
        self.mode == GameMode::Creative
    }

    /// True in the modes that change blocks with any item.
    pub fn may_build(&self) -> bool {
        matches!(self.mode, GameMode::Survival | GameMode::Creative)
    }

    pub fn spectator(&self) -> bool {
        self.mode == GameMode::Spectator
    }

    /// True for a creative operator with the gamemaster level.
    pub fn game_master(&self, shared: &Shared<'_>) -> bool {
        self.creative() && shared.lists.lock().level(self.uuid) >= 2
    }

    /// True for a game master or a creative player with a right.
    pub fn trusted(&self, shared: &Shared<'_>, right: u32) -> bool {
        self.creative() && given(self.rights, right, false) || self.game_master(shared)
    }

    /// True when the player may use the debug stick.
    pub fn debugs(&self, shared: &Shared<'_>) -> bool {
        given(self.rights, right::DEBUG_STICK_ALWAYS, false)
            || self.trusted(shared, right::DEBUG_STICK)
    }

    /// True when a block is within reach plus the extra leeway.
    pub fn in_reach(&self, pos: Pos, extra: f64) -> bool {
        let r = self.reach + extra;
        let d2: f64 = pos
            .iter()
            .zip(self.eye)
            .map(|(&p, e)| {
                let lo = p as f64;
                let d = (lo - e).max(0.0).max(e - (lo + 1.0));
                d * d
            })
            .sum();
        d2 < r * r
    }
}

/// Reads the facts of a player entity.
pub(super) fn me(e: &GameEntity) -> Option<Me> {
    let p = e.player()?;
    Some(Me {
        id: e.id,
        uuid: e.uuid,
        pos: e.pos.to_array(),
        eye: [e.pos.x, e.pos.y + e.eye_height(), e.pos.z],
        yaw: e.yaw,
        pitch: e.pitch,
        mode: p.game_mode,
        sneaking: p.host.flags.load(Ordering::Relaxed) & flag::SNEAKING != 0,
        on_ground: e.on_ground,
        selected: p.inventory.selected,
        reach: crate::combat::click_reach(e).0,
        rights: p.host.rights.load(Ordering::Relaxed),
    })
}

/// Inventory index of a hand.
pub(super) fn hand_slot(selected: usize, hand: u8) -> usize {
    if hand == 0 {
        selected
    } else {
        magnetite_inventory::menu::OFFHAND
    }
}

/// Stack in a hand.
pub(crate) fn held(e: &GameEntity, hand: u8) -> ItemStack {
    e.player()
        .map(|p| p.inventory.slots[hand_slot(p.inventory.selected, hand)].clone())
        .unwrap_or_default()
}

/// Writes an inventory slot, mirrors it for plugins and tells the client.
pub(super) fn set_slot(e: &mut GameEntity, slot: usize, mut stack: ItemStack) {
    let Some(p) = e.player_mut() else {
        return;
    };
    if slot >= p.inventory.slots.len() {
        return;
    }
    if stack.count <= 0 {
        stack = ItemStack::empty();
    }
    p.inventory.slots[slot] = stack.clone();
    if let Some(m) = p.host.inventory.lock().get_mut(slot) {
        *m = stack.clone();
    }
    p.link.send(&SetPlayerInventory {
        slot: slot as i32,
        item: stack,
    });
}

/// Writes the stack of a hand.
pub(crate) fn set_hand(e: &mut GameEntity, hand: u8, stack: ItemStack) {
    let selected = e.player().map_or(0, |p| p.inventory.selected);
    set_slot(e, hand_slot(selected, hand), stack);
}

/// Sends the real state of a block to one player.
pub(super) fn send_block(e: &GameEntity, level: &dyn Level, pos: Pos) {
    let Some(p) = e.player() else {
        return;
    };
    p.link.send(&BlockUpdate {
        pos: BlockPos {
            x: pos[0],
            y: pos[1],
            z: pos[2],
        },
        state: level.block(pos) as i32,
    });
}

/// A use of a hand in the air as blocks see it.
pub(super) fn air_use(
    ctx: &PlayerCtx<'_, '_, '_>,
    m: &Me,
    hand: u8,
    item: ItemStack,
) -> UseContext {
    UseContext {
        player: m.id,
        hand,
        item,
        creative: m.creative(),
        may_build: m.may_build(),
        sneaking: m.sneaking,
        face: Dir::Up,
        hit: m.eye,
        inside: false,
        yaw: m.yaw,
        pitch: m.pitch,
        eye: m.eye,
        reach: m.reach,
        actions: Vec::new(),
        clicker: clicker(ctx, m, hand),
    }
}

// What blocks may ask about a player.
fn clicker(ctx: &PlayerCtx<'_, '_, '_>, m: &Me, hand: u8) -> Clicker {
    let Some(p) = ctx.player.player() else {
        return Clicker::default();
    };
    let here = |s: &&crate::survival::SpawnPoint| s.dim == ctx.player.dim;
    let slots = p.inventory.slots.iter().take(9).enumerate();
    Clicker {
        other: held(ctx.player, 1 - hand.min(1)),
        sated: !p.creative && p.survival.food >= 20,
        master: m.game_master(ctx.shared),
        debugs: m.debugs(ctx.shared),
        respawn: p.survival.spawn.as_ref().filter(here).map(|s| s.pos),
        hotbar: slots.fold(0, |bits, (i, s)| bits | u16::from(!s.is_empty()) << i),
        feet: ctx.player.pos.to_array(),
    }
}

/// Center of a block.
pub(super) fn center(pos: Pos) -> [f64; 3] {
    [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 0.5,
        pos[2] as f64 + 0.5,
    ]
}

/// Block position of the protocol type.
pub(super) fn pos_of(p: BlockPos) -> Pos {
    [p.x, p.y, p.z]
}

/// Protocol block position.
pub(super) fn bpos(p: Pos) -> BlockPos {
    BlockPos {
        x: p[0],
        y: p[1],
        z: p[2],
    }
}

/// Encodes a packet for tracking players.
pub(super) fn tracking<P: Packet>(id: i32, p: &P) -> Effect {
    Effect::Tracking {
        id,
        packet: std::sync::Arc::new(p.to_bytes()),
    }
}

/// True when the player may change the block.
pub(super) fn may_interact(ctx: &crate::packets::PlayerCtx<'_, '_, '_>, pos: Pos) -> bool {
    !ctx.shared.world.outside_border(pos) && !under_spawn_protection(ctx, pos)
}

/// True when a non operator touches a block near spawn while operators exist.
pub(super) fn under_spawn_protection(
    ctx: &crate::packets::PlayerCtx<'_, '_, '_>,
    pos: Pos,
) -> bool {
    shielded(ctx.shared, ctx.player.uuid, pos)
}

/// True when the spawn protection keeps a player from a block.
pub(crate) fn shielded(shared: &Shared<'_>, player: uuid::Uuid, pos: Pos) -> bool {
    let w = shared.world;
    if w.spawn_protection <= 0 {
        return false;
    }
    let lists = shared.lists.lock();
    if lists.ops.is_empty() || lists.level(player) > 0 {
        return false;
    }
    let d = (pos[0] - w.spawn_xz[0])
        .abs()
        .max((pos[2] - w.spawn_xz[1]).abs());
    d <= w.spawn_protection
}
