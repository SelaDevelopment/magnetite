// Block entities as plugins see them and what they do at once.

use crate::game::Game;
use crate::host::GameHost;
use crate::host_ops::{NOT_NOW, Pending, chest_partner};
use crate::host_world::read_chunk;
use crate::world_access;
use magnetite_block::blocks::{self, item_container_size, put_container_slot, slot_count};
use magnetite_block::redstone;
use magnetite_block::redstone::container::container_size;
use magnetite_block::state::{block_id, prop};
use magnetite_block::{Dir, Level, Pos};
use magnetite_jvm::wire::{WireReader, WireWriter};
use magnetite_nbt::Tag;
use magnetite_world::{BlockEntity, local_key};
use std::sync::atomic::Ordering;

/// Kinds of the block entity action.
mod act {
    pub const BELL: i32 = 0;
    pub const BELL_TICKS: i32 = 1;
    pub const LID: i32 = 2;
    pub const LID_OPEN: i32 = 3;
    pub const SONG: i32 = 4;
    pub const SONG_PLAYS: i32 = 5;
    pub const DISPENSE: i32 = 6;
    pub const HIVE_EMPTY: i32 = 7;
    pub const HIVE_SEDATED: i32 = 8;
    pub const BLOOM: i32 = 9;
    pub const SHRIEK: i32 = 10;
    pub const HEART_BIND: i32 = 11;
    pub const HEART_SPAWN: i32 = 12;
    pub const HEART_RESIN: i32 = 13;
    pub const WOBBLE: i32 = 14;
    pub const PAGE: i32 = 15;
    pub const EDITOR: i32 = 16;
    pub const EDITOR_SET: i32 = 17;
    pub const TRIAL_CONFIG: i32 = 18;
}

/// What a jukebox does.
mod song {
    pub const START: i32 = 0;
    pub const STOP: i32 = 1;
    pub const EJECT: i32 = 2;
    pub const RELOAD: i32 = 3;
}

/// One block entity action with its arguments.
#[derive(Debug, Clone, Copy)]
pub(crate) struct TileCall {
    kind: i32,
    pos: Pos,
    a: i32,
    at: Pos,
    uuid: Option<u128>,
}

impl TileCall {
    fn read(r: &mut WireReader<'_>) -> Option<TileCall> {
        let kind = r.int()?;
        let pos = [r.int()?, r.int()?, r.int()?];
        let mut call = TileCall {
            kind,
            pos,
            a: r.int().unwrap_or(0),
            at: pos,
            uuid: None,
        };
        match kind {
            act::BLOOM => call.at = [r.int()?, r.int()?, r.int()?],
            act::HEART_BIND | act::EDITOR_SET if call.a != 0 => {
                let (hi, lo) = (r.long()? as u64, r.long()? as u64);
                call.uuid = Some((u128::from(hi) << 64) | u128::from(lo));
            }
            _ => {}
        }
        Some(call)
    }

    // The answer of a look that needs no game.
    fn look(&self, dim: u8, w: &mut WireWriter) -> Option<()> {
        let yes = match self.kind {
            act::LID_OPEN => crate::containers::lid_held(crate::dimension::name(dim), self.pos),
            act::SONG_PLAYS => {
                world_access::read_level(dim, |l| blocks::jukebox_playing(l, self.pos))
            }
            act::HIVE_SEDATED => {
                world_access::read_level(dim, |l| crate::hives::smoked(self.pos, |p| l.block(p)))
            }
            _ => return None,
        };
        w.int(i32::from(yes));
        Some(())
    }
}

fn uuid_out(w: &mut WireWriter, uuid: Option<u128>) {
    w.int(i32::from(uuid.is_some()));
    if let Some(u) = uuid {
        w.long((u >> 64) as i64).long(u as i64);
    }
}

// A block and the type of its block entity with the block plugins set earlier in this tick.
fn placed(host: &GameHost, dim: u8, pos: Pos) -> Result<(u32, Option<BlockEntity>), i32> {
    let (state, be) = read_chunk(dim, [pos[0] >> 4, pos[2] >> 4], |c| {
        let state = c.block((pos[0] & 15) as usize, pos[1], (pos[2] & 15) as usize);
        let be = c.block_entities.get(&local_key(pos[0], pos[1], pos[2]));
        (state, be.cloned())
    })?;
    let new = host.block_overlay[dim].lock().get(&pos).copied();
    let (state, be) = match new {
        Some(new) if !magnetite_block::keeps_block_entity(state, new) => {
            (new, magnetite_block::behaviour(new).new_block_entity(new))
        }
        Some(new) => (new, be),
        None => (state, be),
    };
    // A block type without behaviour has no block entity of its own yet and starts with an empty one.
    let be = be.or_else(|| magnetite_data::block_data::block_entity(state).map(BlockEntity::new));
    Ok((state, be))
}

impl GameHost {
    /// The state and the block entity type at a position with the writes plugins queued.
    pub(crate) fn tile_kind(&self, dim: u8, pos: Pos) -> Result<Option<(u32, String)>, i32> {
        let (state, be) = placed(self, dim, pos)?;
        Ok(be.map(|be| (state, be.kind)))
    }

    /// The state and the block entity at a position with the writes plugins queued.
    pub(crate) fn tile_now(&self, dim: u8, pos: Pos) -> Result<Option<(u32, BlockEntity)>, i32> {
        let (state, Some(mut be)) = placed(self, dim, pos)? else {
            return Ok(None);
        };
        // A queued slot of a double chest counts through both halves.
        let pair = be
            .kind
            .ends_with("chest")
            .then(|| chest_partner(state, pos))
            .flatten()
            .filter(|&p| {
                placed(self, dim, p)
                    .is_ok_and(|(s, be)| be.is_some() && block_id(s) == block_id(state))
            });
        let half = slot_count(&be.kind).unwrap_or(0);
        let skip = if pair.is_some() && prop(state, "type") == Some("left") {
            half
        } else {
            0
        };
        for p in &self.ops.lock().pending {
            match p {
                Pending::BlockEntity {
                    dim: d,
                    pos: at,
                    be: new,
                } if *d == dim && *at == pos && new.kind == be.kind => be = new.clone(),
                Pending::Slot {
                    dim: d,
                    pos: at,
                    slot,
                    item,
                } if *d == dim && (*at == pos || Some(*at) == pair) => {
                    if let Some(i) = slot.checked_sub(skip)
                        && i < half
                    {
                        put_container_slot(&mut be, i, item);
                    }
                }
                _ => {}
            }
        }
        Ok(Some((state, be)))
    }

    /// An action of a block entity right now.
    pub(crate) fn tile_act(
        &self,
        dim: u8,
        r: &mut WireReader<'_>,
        w: &mut WireWriter,
    ) -> Result<(), i32> {
        if r.clone().int() == Some(act::TRIAL_CONFIG) {
            r.int();
            let config = blocks::trial_config(r.str().ok_or(-1)?);
            let mut bytes = Vec::new();
            magnetite_nbt::write_network(&mut bytes, Some(&Tag::Compound(config)));
            w.bytes(&bytes);
            return Ok(());
        }
        let call = TileCall::read(r).ok_or(-1)?;
        if let Some(out) = world_access::game_mut(|g| {
            g.land_tiles();
            let next = self.entity_ids.load(Ordering::Relaxed);
            let out = g.with_dim(dim, |g| g.tile_act(&call));
            g.show_entities_since(next);
            out
        }) {
            *w = out.ok_or(-1)?;
            return Ok(());
        }
        match call.kind {
            act::BELL_TICKS | act::EDITOR => return Err(NOT_NOW),
            _ if call.look(dim, w).is_some() => {}
            // These answer with what they made.
            act::HIVE_EMPTY | act::HEART_SPAWN | act::HEART_RESIN => {
                self.queue_tile(dim, call);
                w.int(0);
            }
            _ => {
                self.queue_tile(dim, call);
                w.int(1);
            }
        }
        Ok(())
    }
}

fn has_bees(p: &Pending) -> bool {
    matches!(p, Pending::BlockEntity { be, .. }
        if be.kind == "minecraft:beehive" && !crate::hives::bees_of(be).is_empty())
}

/// Puts one queued slot or block entity write into a level. True when it landed.
pub(crate) fn land_in(level: &mut dyn Level, p: Pending) -> bool {
    match p {
        Pending::Slot {
            pos, slot, item, ..
        } => {
            let kind = level.block_entity(pos).map(|be| be.kind.clone());
            // The small holders take one stack with the effects of their setItem.
            if kind.is_some_and(|k| container_size(&k).is_none()) {
                blocks::set_container_slot(level, pos, slot, item);
                return true;
            }
            let Some(mut cont) = magnetite_block::container_loot::opened_at(level, pos, slot)
                .filter(|c| slot < c.size())
            else {
                return false;
            };
            cont.items[slot] = item;
            cont.touch();
            cont.store(level);
            true
        }
        Pending::BlockEntity { pos, mut be, .. } => {
            // Data lands only on a block of the matching type.
            let state = level.block(pos);
            if magnetite_data::block_data::block_entity(state) != Some(be.kind.as_str()) {
                return false;
            }
            let holds = item_container_size(&be.kind).is_some();
            // New lines leave the player at the editor of a sign.
            let key = crate::interact::SIGN_EDITOR;
            let editor = level.block_entity(pos).and_then(|old| old.data.get(key));
            match editor.cloned() {
                Some(id) => be.data.insert(key.into(), id),
                None => be.data.shift_remove(key),
            };
            level.set_block_entity(pos, be);
            if holds {
                magnetite_block::update_neighbour_for_output_signal(level, pos, block_id(state));
            }
            true
        }
        _ => false,
    }
}

impl GameHost {
    /// Takes what plugins queued for the data of one block. Hives wait for the server.
    pub(crate) fn written_tiles(&self, dim: u8, pos: [i32; 3]) -> Vec<Pending> {
        let mine = |p: &mut Pending| {
            let (Pending::Slot {
                dim: d, pos: at, ..
            }
            | Pending::BlockEntity {
                dim: d, pos: at, ..
            }) = &*p
            else {
                return false;
            };
            *d == dim && *at == pos && !has_bees(p)
        };
        self.ops.lock().pending.extract_if(.., mine).collect()
    }
}

impl Game {
    // Puts the block changes plugins queued so far into the world.
    fn land_tiles(&mut self) {
        self.apply_block_writes();
        let mine: Vec<Pending> = {
            let mut ops = self.host.ops.lock();
            let (mine, rest) = std::mem::take(&mut ops.pending)
                .into_iter()
                .partition(|p| matches!(p, Pending::Slot { .. } | Pending::BlockEntity { .. }));
            ops.pending = rest;
            mine
        };
        for p in mine {
            self.land_tile(p);
        }
    }

    /// Puts one queued slot or block entity write into the world.
    pub(crate) fn land_tile(&mut self, p: Pending) {
        let (Pending::Slot { dim, pos, .. } | Pending::BlockEntity { dim, pos, .. }) = p else {
            return;
        };
        let bees = has_bees(&p);
        self.with_dim(dim, |g| {
            g.ensure_chunk(crate::dimension::chunk_of(pos));
            if g.with_level(|level| land_in(level, p)) && bees {
                g.dims.cur.spawners.hives.insert(pos);
            }
        });
    }

    /// Runs a block entity action plugins queued outside the main window.
    pub(crate) fn run_queued_tile(&mut self, dim: u8, call: &TileCall) {
        self.with_dim(dim, |g| g.tile_act(call));
    }

    // Runs a block entity action in the active world and writes its answer.
    fn tile_act(&mut self, call: &TileCall) -> WireWriter {
        let mut w = WireWriter::new();
        let pos = call.pos;
        self.ensure_chunk(crate::dimension::chunk_of(pos));
        match call.kind {
            act::BELL => {
                let face = usize::try_from(call.a)
                    .ok()
                    .and_then(|i| Dir::ALL.get(i).copied());
                let rung = self.with_level(|l| redstone::ring_bell(l, pos, face, None));
                w.int(i32::from(rung));
            }
            act::BELL_TICKS => {
                let ticks = self.with_level(|l| redstone::bell_shaking(l, pos));
                w.int(ticks.unwrap_or(-1));
            }
            act::LID => {
                self.with_level(|l| {
                    if l.block_entity(pos).is_some() {
                        crate::containers::hold_lid(l, pos, call.a != 0);
                    }
                });
                w.int(1);
            }
            act::SONG => {
                let done = self.with_level(|l| match call.a {
                    song::START => blocks::jukebox_start(l, pos),
                    song::EJECT => blocks::jukebox_eject(l, pos),
                    song::STOP => {
                        blocks::jukebox_stop(l, pos);
                        true
                    }
                    song::RELOAD => {
                        blocks::jukebox_reload(l, pos);
                        true
                    }
                    _ => false,
                });
                w.int(i32::from(done));
            }
            act::DISPENSE => {
                let done = self.with_level(|l| redstone::dispense_now(l, pos, call.a != 0));
                w.int(i32::from(done));
            }
            act::HIVE_EMPTY => {
                let ids = self.empty_hive(pos);
                w.int(ids.len() as i32);
                for id in ids {
                    w.int(id);
                }
            }
            act::BLOOM => {
                let done = self.with_level(|l| {
                    magnetite_block::sculk::catalyst_bloom(l, pos, call.at, call.a)
                });
                w.int(i32::from(done));
            }
            act::SHRIEK => {
                // Without a player nothing answers the shrieker.
                if call.a >= 0 {
                    self.try_shriek(pos, call.a);
                }
                w.int(1);
            }
            act::HEART_BIND => {
                self.with_level(|l| blocks::set_creaking(l, pos, call.uuid));
                w.int(1);
            }
            act::HEART_SPAWN => {
                let uuid = self.with_level(|l| {
                    let heart =
                        magnetite_block::state::is(l.block(pos), "minecraft:creaking_heart");
                    heart.then(|| blocks::spawn_creaking(l, pos)).flatten()
                });
                uuid_out(&mut w, uuid);
            }
            act::HEART_RESIN => {
                let at = self.with_level(|l| blocks::spread_resin(l, pos));
                w.int(i32::from(at.is_some()));
                for v in at.unwrap_or(pos) {
                    w.int(v);
                }
            }
            act::WOBBLE => {
                self.with_level(|l| {
                    let s = l.block(pos);
                    if magnetite_block::state::is(s, "minecraft:decorated_pot") {
                        l.block_event(pos, block_id(s), 1, call.a.clamp(0, 1) as u8);
                    }
                });
                w.int(1);
            }
            act::PAGE => {
                self.with_level(|l| blocks::lectern_turned(l, pos));
                w.int(1);
            }
            act::EDITOR => uuid_out(&mut w, self.sign_editor(pos)),
            act::EDITOR_SET => {
                self.set_sign_editor(pos, call.uuid);
                w.int(1);
            }
            _ => {
                let dim = self.dims.active;
                if call.look(dim, &mut w).is_none() {
                    w.int(0);
                }
            }
        }
        w
    }

    // The player who may edit a sign now.
    fn sign_editor(&self, pos: Pos) -> Option<u128> {
        let ids: Vec<i32> = self.world_views().map(|(id, _)| *id).collect();
        ids.into_iter().find_map(|id| {
            let e = self.ent(id)?;
            (e.player()?.actions.sign == Some(pos)).then(|| e.uuid.as_u128())
        })
    }

    // Lets one player edit a sign and nobody else.
    fn set_sign_editor(&mut self, pos: Pos, who: Option<u128>) {
        let ids: Vec<i32> = self.world_views().map(|(id, _)| *id).collect();
        let mut editor = None;
        for id in ids {
            let Some(e) = self.entities.get_mut(id) else {
                continue;
            };
            let chosen = Some(e.uuid.as_u128()) == who;
            if chosen {
                editor = Some(id);
            }
            if let Some(p) = e.player_mut() {
                if chosen {
                    p.actions.sign = Some(pos);
                } else if p.actions.sign == Some(pos) {
                    p.actions.sign = None;
                }
            }
        }
        self.with_level(|l| {
            let Some(be) = l.block_entity_quiet(pos) else {
                return;
            };
            let key = crate::interact::SIGN_EDITOR;
            match editor {
                Some(id) => be.data.insert(key.into(), Tag::Int(id)),
                None => be.data.shift_remove(key),
            };
        });
    }
}
