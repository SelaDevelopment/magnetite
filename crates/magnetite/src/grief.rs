// World side of mobs that change blocks, endermen, silverfish, rabbits and foxes, and crystal fire.

use crate::game::Game;
use magnetite_block::{Dir, Level, flags, offset};
use magnetite_entity::entity_events::{Who, break_door, change_block, listening_change_block};
use magnetite_entity::gameevent::GameEvent;
use magnetite_entity::mob::grief::{
    Grief, carried_block, has_glow_berries, host_by_infested, infested_by_host, is_infestable,
    is_infested, set_carried_block,
};
use magnetite_entity::{Aabb, Effect, Vec3};
use magnetite_protocol::types::ItemStack;

// The block a removed block leaves, the fluid it held or air, like createLegacyBlock.
fn fluid_left(state: u32) -> u32 {
    use magnetite_data::blocks::{Fluid, fluid};
    let name = match fluid(state) {
        Fluid::Water => "minecraft:water",
        Fluid::Lava => "minecraft:lava",
        Fluid::None => "minecraft:air",
    };
    magnetite_block::state::default_of(name)
}

fn item(name: &str, count: i32) -> ItemStack {
    let id = magnetite_data::registries::ITEM.id(name).unwrap_or(0);
    ItemStack::new(id as i32, count)
}

// No chunks at all, for a loot roll that needs a level but reads nothing of the world.
struct NoChunks;

impl crate::blocks::ChunkAccess for NoChunks {
    fn chunk(&self, _pos: magnetite_world::ChunkPos) -> Option<&magnetite_world::Chunk> {
        None
    }

    fn chunk_mut(
        &mut self,
        _pos: magnetite_world::ChunkPos,
    ) -> Option<&mut magnetite_world::Chunk> {
        None
    }
}

// The drops of the block a dead enderman carried, on any thread, with every write dropped.
fn carried_drops(
    (dim, pos): (u8, [i32; 3]),
    state: u32,
    tool: &ItemStack,
    holder: magnetite_entity::loot::KillerGear,
    seed: i64,
) -> Vec<ItemStack> {
    let info = crate::blocks::WorldInfo {
        dim,
        ..Default::default()
    };
    let (mut chunks, mut out) = (NoChunks, crate::blocks::BlockOut::default());
    let entity = Some(holder.entity.id);
    let mut level =
        crate::blocks::GameLevel::new(&mut chunks, info, seed as u64, &mut out).with_acting(holder);
    let params = magnetite_block::loot::LootParams {
        tool: Some(tool),
        entity,
        ..Default::default()
    };
    magnetite_block::loot::drops_with(&mut level, state, pos, &params)
}

/// Lets the entity crate roll the drops of the block a dead enderman carried, once per process.
pub(crate) fn install() {
    magnetite_entity::mob::grief::set_block_drops(carried_drops);
}

// Shape updates of a state against its neighbours, like Block updateFromNeighbourShapes.
fn from_neighbour_shapes(level: &mut dyn Level, s: u32, pos: [i32; 3]) -> u32 {
    let mut new = s;
    for d in Dir::SHAPE_ORDER {
        let n = offset(pos, d);
        let ns = level.block(n);
        new = magnetite_block::behaviour(new).update_shape(level, new, pos, d, n, ns);
    }
    new
}

impl Game {
    /// Carries out the block work of a mob from the entity stage.
    pub(crate) fn grief(&mut self, op: Grief) {
        match op {
            Grief::Take {
                enderman,
                pos,
                state,
            } => self.enderman_take(enderman, pos, state),
            Grief::Place { enderman, pos } => self.enderman_place(enderman, pos),
            Grief::Merge {
                silverfish,
                pos,
                host,
            } => self.silverfish_merge(silverfish, pos, host),
            Grief::Wake { silverfish } => self.silverfish_wake(silverfish),
            Grief::Nibble { pos, from, to } => {
                if self.bs(pos) == from {
                    self.with_level(|l| magnetite_block::set_block(l, pos, to, flags::CLIENTS));
                }
            }
            Grief::Berries { fox, pos } => self.fox_berries(fox, pos),
            Grief::Kindle { crystal, pos } => self.crystal_fire(crystal, pos),
            Grief::BreakDoor { mob, pos, from } => self.break_door(mob, pos, from),
            Grief::RemoveBlock { pos, from } => {
                // Turtle eggs hold no fluid, so removing them leaves air, like Level removeBlock.
                if self.bs(pos) == from {
                    let air = magnetite_data::blocks::default_state("air").unwrap_or(0);
                    self.with_level(|l| magnetite_block::set_block(l, pos, air, flags::ALL));
                }
            }
        }
    }

    // The mob a change block event names, none when nobody listens or the mob is gone.
    fn griefer(&mut self, id: i32) -> Option<Who<'static>> {
        if !listening_change_block() {
            return None;
        }
        self.entities.get(id).map(Who::of)
    }

    // True when a plugin forbids a mob to change a block into a state.
    fn grief_cancelled(&mut self, id: i32, pos: [i32; 3], to: u32) -> bool {
        self.griefer(id)
            .is_some_and(|who| change_block(who, pos, to))
    }

    fn live_mob(&mut self, id: i32) -> bool {
        self.entities
            .get(id)
            .is_some_and(|e| !e.removed && e.is_alive())
    }

    // The end of vanilla BreakDoorGoal, the upper half goes and the lower one falls with it and drops.
    fn break_door(&mut self, id: i32, pos: [i32; 3], from: u32) {
        if self.bs(pos) != from || !self.live_mob(id) {
            return;
        }
        // Like Paper, a zombie whose door a plugin kept starts over.
        if self.griefer(id).is_some_and(|who| break_door(who, pos)) {
            if let Some(e) = self.entities.get_mut(id) {
                e.restart_break_door();
            }
            return;
        }
        let air = magnetite_data::blocks::default_state("air").unwrap_or(0);
        self.with_level(|l| magnetite_block::set_block(l, pos, air, flags::ALL));
        let silent = self.entities.get(id).is_some_and(|e| e.is_silent());
        if !silent {
            self.entity_level_event(1021, pos, 0);
        }
        // Vanilla reads the block again for the break effect, which is air by now.
        self.entity_level_event(if silent { 2014 } else { 2001 }, pos, 0);
    }

    // Vanilla EndermanTakeBlockGoal, the block goes and the enderman holds it.
    fn enderman_take(&mut self, id: i32, pos: [i32; 3], state: u32) {
        if self.bs(pos) != state
            || !self.live_mob(id)
            || self.entities.get(id).is_some_and(|e| carried_block(e) != 0)
        {
            return;
        }
        // Like Paper, plugins see the block turn to air first.
        if self.grief_cancelled(id, pos, 0) {
            return;
        }
        let left = fluid_left(state);
        self.with_level(|l| {
            magnetite_block::set_block(l, pos, left, flags::ALL);
            magnetite_block::game_event(l, GameEvent::BlockDestroy, pos, Some(id), Some(state));
        });
        let held = magnetite_block::state::default_state(state);
        if let Some(e) = self.entities.get_mut(id) {
            set_carried_block(e, held);
        }
    }

    // True when no entity but the enderman and spectators touches the block, like canPlaceBlock.
    fn room_for_block(&self, id: i32, pos: [i32; 3]) -> bool {
        let lo = Vec3::new(f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2]));
        let area = Aabb::new(lo, lo + Vec3::new(1.0, 1.0, 1.0));
        self.ids_in(&area)
            .into_iter()
            .all(|other| other == id || self.ent(other).is_some_and(crate::survival::is_spectator))
    }

    // Vanilla EndermanLeaveBlockGoal tick, the carried block goes down where it may stay.
    fn enderman_place(&mut self, id: i32, pos: [i32; 3]) {
        if !self.live_mob(id) {
            return;
        }
        let Some(carried) = self.entities.get(id).map(carried_block) else {
            return;
        };
        let below = [pos[0], pos[1] - 1, pos[2]];
        let (target, under) = (self.bs(pos), self.bs(below));
        if carried == 0
            || !magnetite_data::blocks::is_air_state(target)
            || magnetite_data::blocks::is_air_state(under)
            || magnetite_block::state::is(under, "minecraft:bedrock")
            || !crate::spawning::rules::full_block(under)
        {
            return;
        }
        let placed = self.with_level(|l| {
            let s = from_neighbour_shapes(l, carried, pos);
            magnetite_block::behaviour(s)
                .can_survive(l, s, pos)
                .then_some(s)
        });
        let Some(placed) = placed else {
            return;
        };
        if !self.room_for_block(id, pos) || self.grief_cancelled(id, pos, placed) {
            return;
        }
        self.with_level(|l| {
            magnetite_block::set_block(l, pos, placed, flags::ALL);
            magnetite_block::game_event(l, GameEvent::BlockPlace, pos, Some(id), Some(placed));
        });
        if let Some(e) = self.entities.get_mut(id) {
            set_carried_block(e, 0);
        }
    }

    // Vanilla SilverfishMergeWithStoneGoal start, the silverfish turns into an infested block.
    fn silverfish_merge(&mut self, id: i32, pos: [i32; 3], host: u32) {
        if self.bs(pos) != host || !is_infestable(host) || !self.live_mob(id) {
            return;
        }
        let Some(infested) = infested_by_host(host) else {
            return;
        };
        if self.grief_cancelled(id, pos, infested) {
            return;
        }
        self.with_level(|l| magnetite_block::set_block(l, pos, infested, flags::ALL));
        let mut fx = Vec::new();
        if let Some(e) = self.entities.get_mut(id) {
            // Entity event twenty puffs the spawn smoke, like spawnAnim.
            e.broadcast_status(20, &mut fx);
            e.discard(&mut fx);
        }
        self.apply_effects(fx);
    }

    // Vanilla SilverfishWakeUpFriendsGoal tick, infested blocks around break out or turn back.
    fn silverfish_wake(&mut self, id: i32) {
        let Some(base) = self.entities.get(id).map(|e| {
            [
                e.pos.x.floor() as i32,
                e.pos.y.floor() as i32,
                e.pos.z.floor() as i32,
            ]
        }) else {
            return;
        };
        let griefing = self.world_info().rules.is_none_or(|r| r.mob_griefing);
        // Offsets from the middle outward, like the vanilla loops.
        let order = |n: i32| {
            let mut v = Vec::with_capacity((2 * n + 1) as usize);
            let mut o = 0;
            while o <= n && o >= -n {
                v.push(o);
                o = i32::from(o <= 0) - o;
            }
            v
        };
        let (ys, xzs) = (order(5), order(10));
        for &dy in &ys {
            for &dx in &xzs {
                for &dz in &xzs {
                    let p = [base[0] + dx, base[1] + dy, base[2] + dz];
                    let state = self.bs(p);
                    if !is_infested(state) {
                        continue;
                    }
                    let host = host_by_infested(state).unwrap_or(0);
                    let after = if griefing { fluid_left(state) } else { host };
                    // Like Paper, a block plugins keep is skipped.
                    if self.grief_cancelled(id, p, after) {
                        continue;
                    }
                    self.with_level(|l| {
                        if griefing {
                            magnetite_block::destroy_block_by(l, p, true, Some(id), flags::LIMIT);
                        } else {
                            magnetite_block::set_block(l, p, host, flags::ALL);
                        }
                    });
                    let stop = self.entities.get_mut(id).is_none_or(|e| e.rng.next_bool());
                    if stop {
                        return;
                    }
                }
            }
        }
    }

    // Vanilla FoxEatBerriesGoal onReachedTarget, a bush gives berries and a cave vine glow berries.
    fn fox_berries(&mut self, id: i32, pos: [i32; 3]) {
        if !self.live_mob(id) {
            return;
        }
        let state = self.bs(pos);
        if magnetite_block::state::is(state, "minecraft:sweet_berry_bush") {
            let age = magnetite_block::state::int(state, "age");
            let picked = magnetite_block::state::with_int(state, "age", 1);
            if self.grief_cancelled(id, pos, picked) {
                return;
            }
            let mut count = 1 + self.with_level(|l| l.next_int(2)) + i32::from(age == 3);
            let mut fx = Vec::new();
            if let Some(e) = self.entities.get_mut(id) {
                if e.equipment(0).is_empty() {
                    e.set_equipment(0, item("minecraft:sweet_berries", 1));
                    count -= 1;
                }
                let seed = e.rng.next_long();
                if let Some(packet) = magnetite_entity::sound_packet(
                    "minecraft:block.sweet_berry_bush.pick_berries",
                    magnetite_entity::NEUTRAL,
                    e.pos,
                    1.0,
                    1.0,
                    seed,
                ) {
                    fx.push(Effect::Sound { pos: e.pos, packet });
                }
            }
            self.with_level(|l| {
                if count > 0 {
                    magnetite_block::pop_resource(l, pos, item("minecraft:sweet_berries", count));
                }
                magnetite_block::set_block(l, pos, picked, flags::CLIENTS);
                magnetite_block::game_event(l, GameEvent::BlockChange, pos, Some(id), None);
            });
            self.apply_effects(fx);
        } else if has_glow_berries(state) {
            let picked = magnetite_block::state::with_flag(state, "berries", false);
            if self.grief_cancelled(id, pos, picked) {
                return;
            }
            // CaveVines use with the fox in place of a player.
            let mut ctx = magnetite_block::UseContext {
                player: id,
                hand: 0,
                item: ItemStack::empty(),
                creative: false,
                sneaking: false,
                face: Dir::Up,
                hit: [
                    f64::from(pos[0]) + 0.5,
                    f64::from(pos[1]) + 0.5,
                    f64::from(pos[2]) + 0.5,
                ],
                inside: false,
                yaw: 0.0,
                pitch: 0.0,
                eye: [0.0; 3],
                actions: Vec::new(),
            };
            self.with_level(|l| {
                magnetite_block::behaviour(state).use_without_item(l, state, pos, &mut ctx);
            });
        }
    }

    // Vanilla EndCrystal tick, fire in the air the crystal stands in, which plugins may forbid.
    fn crystal_fire(&mut self, id: i32, pos: [i32; 3]) {
        if !magnetite_data::blocks::is_air_state(self.bs(pos)) {
            return;
        }
        let cause = magnetite_block::plugin::cause::ENDER_CRYSTAL;
        if crate::plugin_hooks::ignite(&mut self.entities, pos, cause, Some(id)) {
            return;
        }
        self.with_level(|l| {
            let fire = magnetite_block::ticking::fire_state(l, pos);
            magnetite_block::set_block(l, pos, fire, flags::ALL);
        });
    }
}

#[cfg(test)]
#[path = "grief_tests.rs"]
mod tests;
