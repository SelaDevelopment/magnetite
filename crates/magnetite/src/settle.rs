// Lands plugin changes at once while plugin code runs that no game code waits for.

use crate::dimension::OVERWORLD;
use crate::entities::TileOut;
use crate::game::{Game, Shared};
use crate::host::{BlockWrite, GameHost};
use crate::packets::PlayerCtx;
use crate::world_access;
use magnetite_lattice::TilePos;
use magnetite_light::BlockChange;
use magnetite_protocol::types::ItemStack;
use std::collections::BTreeMap;

/// Rounds of further changes the event handlers of one call may cause.
const ROUNDS: usize = 16;

/// Slot number of inventory writes that go to the cursor.
pub(crate) const CURSOR: usize = 43;

/// Block changes of one world that still need light and packets.
#[derive(Default)]
pub(crate) struct Unsent {
    pub changes: Vec<BlockChange>,
    /// Block entities with new client data.
    pub tiles: Vec<[i32; 3]>,
}

/// Block changes plugins made since the last send.
#[derive(Default)]
pub(crate) struct Gathered {
    /// True while the changes are kept back.
    pub on: bool,
    /// Players with menu work or actions that run before their next tick.
    pub players: Vec<i32>,
    pub worlds: BTreeMap<u8, Unsent>,
}

impl GameHost {
    /// Takes the inventory slots plugins wrote for one player.
    pub(crate) fn written_slots(&self, id: i32) -> Vec<(usize, ItemStack)> {
        let mut all = self.inventory_writes.lock();
        let mut mine = Vec::new();
        if !all.is_empty() {
            all.retain_mut(|(who, slot, stack)| {
                if *who == id {
                    mine.push((*slot, std::mem::take(stack)));
                }
                *who != id
            });
        }
        mine
    }

    /// The state of a block while a change of it waits.
    pub(crate) fn shown_block(&self, dim: u8, pos: [i32; 3]) -> Option<u32> {
        self.block_overlay[dim].lock().get(&pos).copied()
    }

    /// Shows blocks that are about to land while the closure asks plugins about them.
    pub(crate) fn show_blocks<R>(
        &self,
        dim: u8,
        blocks: &[([i32; 3], u32)],
        ask: impl FnOnce() -> R,
    ) -> R {
        self.block_overlay[dim]
            .lock()
            .extend(blocks.iter().copied());
        let r = ask();
        let writes = self.block_writes.lock();
        let mut overlay = self.block_overlay[dim].lock();
        for (pos, _) in blocks {
            if !writes.iter().any(|w| w.dim == dim && w.pos == *pos) {
                overlay.remove(pos);
            }
        }
        r
    }

    /// Takes the changes plugins queued for one block.
    pub(crate) fn written_blocks(&self, dim: u8, pos: [i32; 3]) -> Vec<BlockWrite> {
        let mut writes = self.block_writes.lock();
        let mine: Vec<_> = writes
            .extract_if(.., |w| w.dim == dim && w.pos == pos)
            .collect();
        if !mine.is_empty() {
            self.block_overlay[dim].lock().remove(&pos);
        }
        mine
    }

    /// Breaks a block for a plugin. True when it gives its drops.
    pub(crate) fn break_block(
        &self,
        dim: u8,
        pos: [i32; 3],
        how: magnetite_block::Breaking,
    ) -> Result<bool, i32> {
        let mut old = self.shown_block(dim, pos);
        if old.is_none() {
            world_access::load_chunks(dim, &[crate::dimension::chunk_of(pos)]);
            world_access::read_blocks_dim(dim, &[pos], |_, r| {
                if let world_access::Read::State(s) = r {
                    old = Some(s);
                }
            });
        }
        let old = old.ok_or(-3)?;
        let pays = how.pays(old);
        let state = magnetite_block::fluid_remainder(old);
        self.block_writes.lock().push(BlockWrite {
            dim,
            pos,
            state,
            flags: Some(magnetite_block::flags::ALL),
            breaking: Some(Box::new(how)),
        });
        self.block_overlay[dim].lock().insert(pos, state);
        Ok(pays)
    }

    // True when some plugin change still waits.
    fn waits(&self) -> bool {
        let held = self.held();
        let ops = {
            let o = self.ops.lock();
            o.ready() || !o.world.biomes.is_empty() || o.level.waits() || o.world_queries.waits()
        };
        ops || self.loose_blocks()
            || !self.pending.lock().is_empty()
            || !self.state_writes.lock().is_empty()
            || !self.inventory_writes.lock().is_empty()
            || !self.world_writes.lock().is_empty()
            || !self.spawn_writes.lock().is_empty()
            || !self.menu_ops.lock().is_empty()
            || !self.plugin_commands.lock().is_empty()
            || self.entity_ops.lock().waits(&held)
            || self.player_ops.lock().waits()
            || self.entity_api.lock().waits(&held)
            || self.server_ops.lock().waits()
            || self.signed.lock().waits()
    }

    // True when block writes wait.
    fn loose_blocks(&self) -> bool {
        !self.block_writes.lock().is_empty()
    }

    /// Lands what a plugin call changed.
    pub(crate) fn settle(&self) {
        if world_access::free() && self.waits() {
            world_access::game_mut(Game::settle_plugins);
        }
    }

    /// Lands block writes that were kept together before anything else looks at the world.
    pub(crate) fn settle_blocks(&self) {
        if world_access::free() && self.loose_blocks() {
            world_access::game_mut(Game::settle_plugins);
        }
    }
}

impl GameHost {
    /// Forgets an entity a plugin call was still making.
    pub(crate) fn drop_spawn(&self, id: i32) {
        use crate::host_ops::Pending;
        let mut ops = self.ops.lock();
        ops.pending.retain(|p| match p {
            Pending::Spawn(_, e) => e.id != id,
            Pending::Away(of, _)
            | Pending::Mob(of, _)
            | Pending::MobState(of, ..)
            | Pending::Thing(of, ..)
            | Pending::Company { of, .. } => *of != id,
            Pending::Riders { vehicle, .. } => *vehicle != id,
            _ => true,
        });
        ops.mobs.remove(id);
        ops.asking.retain(|a| *a != id);
        ops.kept.remove(&id);
        ops.twins.remove(&id);
        drop(ops);
        self.entity_ops.lock().forget(id);
        self.entity_api.lock().forget(id);
    }

    /// The inventory of a player as it is now. None outside the main window.
    pub(crate) fn live_slots(&self, id: i32) -> Option<Vec<magnetite_protocol::types::ItemStack>> {
        if !world_access::in_main_window() {
            return None;
        }
        let mut slots: Vec<_> = world_access::entity(id, |_, e| {
            e.player().map(|p| {
                let worn = p.menus.worn_extra.iter();
                p.inventory.slots.iter().chain(worn).cloned().collect()
            })
        })???;
        // Writes of a running event handler still wait.
        for (who, slot, stack) in self.inventory_writes.lock().iter() {
            if *who == id
                && let Some(s) = slots.get_mut(*slot)
            {
                s.clone_from(stack);
            }
        }
        Some(slots)
    }

    /// The stack on the cursor of a player as it is now. None outside the main window.
    pub(crate) fn live_cursor(&self, id: i32) -> Option<magnetite_protocol::types::ItemStack> {
        if !world_access::in_main_window() {
            return None;
        }
        let writes = self.inventory_writes.lock();
        let set = writes.iter().rev().find(|w| w.0 == id && w.1 == CURSOR);
        if let Some((_, _, stack)) = set {
            return Some(stack.clone());
        }
        drop(writes);
        world_access::entity(id, |_, e| e.player().map(crate::containers::carried))??
    }
}

impl Game {
    /// Lands every plugin change and what the handlers of its events change.
    pub(crate) fn settle_plugins(&mut self) {
        let before = self.dims.active;
        self.enter(OVERWORLD);
        let outer = std::mem::replace(&mut self.gathered.on, true);
        for _ in 0..ROUNDS {
            if !self.host.waits() {
                break;
            }
            self.apply_teleports();
            self.land_changes();
            self.land_player_work();
            self.land_commands();
            self.publish_worlds();
            self.publish_world();
        }
        self.gathered.on = outer;
        self.enter(before);
    }

    // Runs the menu work and actions plugins gave players.
    fn land_player_work(&mut self) {
        let mut ids = std::mem::take(&mut self.gathered.players);
        ids.dedup();
        for id in ids {
            self.as_player(id, |ctx| {
                crate::containers::run_plugin_ops(ctx);
                crate::plugin_player::run_actions(ctx);
            });
        }
    }

    /// Lights and sends the blocks plugins changed.
    pub(crate) fn send_gathered(&mut self) {
        if self.gathered.worlds.is_empty() {
            return;
        }
        let before = self.dims.active;
        for (dim, unsent) in std::mem::take(&mut self.gathered.worlds) {
            if self.worlds.contains(dim) && self.enter(dim) {
                self.show_block_changes(&unsent.changes);
                self.send_block_entities(&unsent.tiles);
            }
        }
        self.enter(before);
    }

    /// Runs work for one player at once like its tile would.
    pub(crate) fn as_player<R: Send>(
        &mut self,
        id: i32,
        f: impl FnOnce(&mut PlayerCtx<'_, '_, '_>) -> R,
    ) -> Option<R> {
        let dim = self.dim_of(id);
        self.with_dim(dim, |g| {
            let chunk = g.entities.get(id)?.chunk;
            g.ensure_chunk(chunk);
            let tile = TilePos::of_chunk(chunk);
            let shared = Shared {
                entities: &g.entities,
                tick: g.tick,
                chat_in: &g.chat_in,
                commands: &g.commands,
                suggestions: &g.suggestions,
                bridge: g.bridge.as_ref(),
                lending: &g.lending,
                out: &g.tile_out,
                world: g.world_info(),
                spawn: &g.mob_spawn,
                maps: &g.maps,
                lists: &g.lists,
                sim: &g.sim_set,
                pois: &g.dims.cur.pois,
                lids: &g.dims.cur.lids,
                scoreboard: &g.world.cmd.scoreboard,
                host: &g.host,
                dragons: &g.dragons,
            };
            let mut out = TileOut::new(2, tile);
            let done = g.lattice.alone(&mut g.chunks, tile, |lease| {
                let _tile = crate::loot_world::enter(&shared, lease);
                // Safe because no stage runs and the context is the only user of the player.
                let player = unsafe { shared.entities.get_unchecked(id) }?;
                Some(f(&mut PlayerCtx {
                    lease,
                    shared: &shared,
                    id,
                    player,
                    out: &mut out,
                }))
            });
            g.lattice.commit(&mut g.chunks);
            g.tile_out.lock().push(out);
            g.apply_tile_work();
            done
        })
        .flatten()
    }
}

#[cfg(test)]
#[path = "settle_tests.rs"]
mod tests;
