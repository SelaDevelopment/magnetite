// Shared helpers for the interaction code, levels, player facts and inventory writes.

use crate::blocks::{BlockOut, GameLevel};
use crate::game::{GameEntity, Shared};
use crate::host::flag;
use magnetite_block::{Level, Pos};
use magnetite_command::GameMode;
use magnetite_entity::Effect;
use magnetite_lattice::TileLease;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::{BlockUpdate, SetPlayerInventory};
use magnetite_protocol::types::{BlockPos, ItemStack};
use std::sync::atomic::Ordering;

/// Block interaction range of a survival player.
pub(super) const REACH: f64 = 4.5;

/// Level over the lease of the player, the side effects go to the out block.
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
pub(super) struct Me {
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
}

impl Me {
    pub fn creative(&self) -> bool {
        self.mode == GameMode::Creative
    }

    pub fn spectator(&self) -> bool {
        self.mode == GameMode::Spectator
    }

    /// True for a creative operator with the gamemaster level, like canUseGameMasterBlocks.
    pub fn game_master(&self, shared: &Shared<'_>) -> bool {
        self.creative() && shared.lists.lock().level(self.uuid) >= 2
    }

    /// Block interaction range, creative players reach half a block further.
    pub fn reach(&self) -> f64 {
        if self.creative() { REACH + 0.5 } else { REACH }
    }

    /// True when a block is within reach plus the extra leeway, like isWithinBlockInteractionRange.
    pub fn in_reach(&self, pos: Pos, extra: f64) -> bool {
        let r = self.reach() + extra;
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
    })
}

/// Inventory index of a hand, zero main and one off.
pub(super) fn hand_slot(selected: usize, hand: u8) -> usize {
    if hand == 0 {
        selected
    } else {
        magnetite_inventory::menu::OFFHAND
    }
}

/// Stack in a hand.
pub(super) fn held(e: &GameEntity, hand: u8) -> ItemStack {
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
pub(super) fn set_hand(e: &mut GameEntity, hand: u8, stack: ItemStack) {
    let selected = e.player().map_or(0, |p| p.inventory.selected);
    set_slot(e, hand_slot(selected, hand), stack);
}

/// Sends the real state of a block to one player, which also corrects client predictions.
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

/// Moves sounds a block action queued to everyone but the actor, whose client plays its own.
pub(super) fn redirect_sounds(out: &mut crate::entities::TileOut, from: usize, actor: i32) {
    let moved: Vec<_> = out.blocks.sounds.drain(from..).collect();
    for (at, name, volume, pitch) in moved {
        // Picking berries plays only on the server in vanilla, so the picker hears it too.
        if name.ends_with(".pick_berries") {
            out.blocks.sounds.push((at, name, volume, pitch));
        } else {
            out.blocks
                .sounds_except
                .push((at, name, volume, pitch, actor));
        }
    }
}

/// Moves level events to everyone but the actor, except those vanilla sends the actor too.
pub(super) fn redirect_events(out: &mut crate::entities::TileOut, from: usize, actor: i32) {
    let moved: Vec<_> = out.blocks.level_events.drain(from..).collect();
    for (kind, pos, data) in moved {
        // Wax and scrape particles and jukebox songs are sent without an excluded player in vanilla.
        if matches!(kind, 3003..=3005 | 1010 | 1011) {
            out.blocks.level_events.push((kind, pos, data));
        } else {
            out.blocks.events_except.push((kind, pos, data, actor));
        }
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

/// True when the player may change the block, outside spawn protection and inside the border.
pub(super) fn may_interact(ctx: &crate::packets::PlayerCtx<'_, '_, '_>, pos: Pos) -> bool {
    !ctx.shared.world.outside_border(pos) && !under_spawn_protection(ctx, pos)
}

/// True when a non operator touches a block near spawn while operators exist, like isUnderSpawnProtection.
pub(super) fn under_spawn_protection(
    ctx: &crate::packets::PlayerCtx<'_, '_, '_>,
    pos: Pos,
) -> bool {
    let w = ctx.shared.world;
    if w.spawn_protection <= 0 {
        return false;
    }
    let lists = ctx.shared.lists.lock();
    if lists.ops.is_empty() || lists.level(ctx.player.uuid) > 0 {
        return false;
    }
    let d = (pos[0] - w.spawn_xz[0])
        .abs()
        .max((pos[2] - w.spawn_xz[1]).abs());
    d <= w.spawn_protection
}
