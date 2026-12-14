// Conduits give players in water their power and hunt hostile mobs close by.

use crate::blocks::{ChunkAccess, GameLevel};
use crate::game::GameEntity;
use crate::packets::PlayerCtx;
use crate::storage::{read_uuid, uuid_tag};
use magnetite_block::{Level, Pos};
use magnetite_data::blocks::{Fluid, fluid};
use magnetite_entity::entity_events::{EffectCause, cause};
use magnetite_entity::{DamageSource, Effect};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;

/// Block entity type of a conduit.
pub(crate) const KIND: &str = "minecraft:conduit";

// Ticks between two looks at the frame.
const CHECK: i64 = 40;
const ACTIVE_BLOCKS: usize = 16;
const HUNTING_BLOCKS: usize = 42;
const HUNTING_RANGE: f64 = 8.0;
const DAMAGE: f32 = 4.0;
const TARGET: &str = "Target";
const POWER_TICKS: i32 = 260;
/// Ticks a pulse waits for the players around it.
const PULSE_TICKS: i64 = 10;

// What a conduit remembers while its chunk is loaded.
#[derive(Debug, Clone, Copy, Default)]
struct Memory {
    active: bool,
    next_sound: i64,
    // Last tick it ran, an older one means it was unloaded or replaced.
    seen: i64,
}

type Memories = HashMap<(u8, Pos), Memory>;

fn memories() -> &'static Mutex<Memories> {
    static M: OnceLock<Mutex<Memories>> = OnceLock::new();
    M.get_or_init(Default::default)
}

// Power an active conduit sent out, players in range pick it up on their next tick.
#[derive(Debug, Clone, Copy)]
struct Pulse {
    id: u64,
    time: i64,
    dim: u8,
    pos: Pos,
    range: f64,
}

static NEWEST: AtomicU64 = AtomicU64::new(0);
static PULSES: Mutex<Vec<Pulse>> = Mutex::new(Vec::new());

fn send_power(dim: u8, pos: Pos, range: f64, now: i64) {
    let mut list = PULSES.lock();
    list.retain(|p| p.dim != dim || (now - PULSE_TICKS..=now).contains(&p.time));
    list.push(Pulse {
        id: NEWEST.fetch_add(1, Ordering::Relaxed) + 1,
        time: now,
        dim,
        pos,
        range,
    });
}

/// Gives a player in water or rain the power of the conduits around it, after the last pulse seen.
pub(crate) fn power_player(ctx: &mut PlayerCtx<'_, '_, '_>, last: u64) -> u64 {
    let newest = NEWEST.load(Ordering::Relaxed);
    if newest <= last {
        return last;
    }
    let now = ctx.shared.world.game_time;
    let e = &*ctx.player;
    let (dim, at) = (e.dim, e.pos.to_array().map(|v| v.floor() as i32));
    let near = !crate::survival::is_spectator(e)
        && PULSES
            .lock()
            .iter()
            .filter(|p| p.id > last && p.dim == dim)
            .filter(|p| (now - PULSE_TICKS..=now).contains(&p.time))
            .any(|p| block_within(p.pos, at, p.range));
    if near
        && crate::interact::in_water_or_rain(ctx)
        && let Some(mut power) =
            crate::survival::ActiveEffect::named("minecraft:conduit_power", 0, POWER_TICKS)
    {
        power.ambient = true;
        let why = EffectCause::of(cause::CONDUIT);
        let tick = ctx.shared.tick;
        crate::survival::add_effect(ctx.player, power, why, tick, &mut ctx.out.effects);
    }
    newest
}

// Drops conduits that stopped ticking and returns what this one knew.
fn recall(dim: u8, pos: Pos, now: i64) -> Memory {
    let mut all = memories().lock();
    if now % CHECK == 0 {
        all.retain(|k, m| k.0 != dim || (now - 2..=now).contains(&m.seen));
    }
    let known = all.get(&(dim, pos)).copied().unwrap_or_default();
    if (now - 1..=now).contains(&known.seen) {
        known
    } else {
        Memory::default()
    }
}

// The three rings two blocks away, each in one plane through the conduit.
fn in_frame(d: [i32; 3]) -> bool {
    d.iter().any(|v| v.abs() == 2) && d.contains(&0)
}

fn cube(half: i32) -> impl Iterator<Item = [i32; 3]> {
    (-half..=half)
        .flat_map(move |x| (-half..=half).flat_map(move |y| (-half..=half).map(move |z| [x, y, z])))
}

fn offset(pos: Pos, d: [i32; 3]) -> Pos {
    [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]]
}

/// Blocks that power the conduit, none unless water fills the cube around it.
pub(crate) fn frame_blocks(level: &dyn Level, pos: Pos) -> usize {
    if cube(1).any(|d| fluid(level.block(offset(pos, d))) != Fluid::Water) {
        return 0;
    }
    let tag = magnetite_data::network::tags()
        .get("minecraft:block")
        .and_then(|t| t.get("minecraft:conduit_effect_block"));
    let Some(tag) = tag else { return 0 };
    cube(2)
        .filter(|&d| in_frame(d))
        .filter(|&d| {
            let block = magnetite_block::state::block_id(level.block(offset(pos, d)));
            tag.contains(&(block as i32))
        })
        .count()
}

/// Squared distance between the corners of two blocks is under the range.
pub(crate) fn block_within(a: Pos, b: Pos, range: f64) -> bool {
    let d = |i: usize| f64::from(a[i] - b[i]);
    d(0) * d(0) + d(1) * d(1) + d(2) * d(2) < range * range
}

fn wet<A: ChunkAccess>(level: &GameLevel<'_, A>, e: &GameEntity) -> bool {
    let at = |y: f64| [e.pos.x, y, e.pos.z].map(|v| v.floor() as i32);
    e.in_water || level.is_raining_at(at(e.pos.y)) || level.is_raining_at(at(e.bbox().max.y))
}

// A random hostile mob in water or rain next to the conduit.
fn pick_target<A: ChunkAccess>(level: &mut GameLevel<'_, A>, pos: Pos) -> Option<(Uuid, i32)> {
    let store = level.store()?;
    let lo = pos.map(|v| f64::from(v) - HUNTING_RANGE);
    let hi = pos.map(|v| f64::from(v) + 1.0 + HUNTING_RANGE);
    let found: Vec<(Uuid, i32)> = level
        .entities_in_box(lo, hi)
        .into_iter()
        .filter_map(|r| {
            // Safe because entities do not change while block code runs.
            let e = unsafe { store.get_shared(r.id) }?;
            let hostile = e.kind.category == "monster";
            (hostile && e.is_alive() && wet(level, e)).then_some((e.uuid, e.id))
        })
        .collect();
    let n = i32::try_from(found.len()).ok().filter(|n| *n > 0)?;
    found.get(level.next_int(n) as usize).copied()
}

// Keeps or picks the target, then hurts it.
fn hunt<A: ChunkAccess>(
    level: &mut GameLevel<'_, A>,
    pos: Pos,
    hunting: bool,
    fx: &mut Vec<Effect>,
) {
    let Some(be) = level.block_entity(pos) else {
        return;
    };
    let old = be.data.get(TARGET).and_then(read_uuid);
    let target = match old {
        _ if !hunting => None,
        None => pick_target(level, pos),
        Some(u) => level
            .find_uuids(&[u.as_u128()])
            .pop()
            .flatten()
            .filter(|t| {
                let at = t.pos.map(|v| v.floor() as i32);
                t.alive && block_within(pos, at, HUNTING_RANGE)
            })
            .map(|t| (u, t.id)),
    };
    if let Some((_, id)) = target {
        // Safe because entities do not change while block code runs.
        let at = level.store().and_then(|s| unsafe { s.get_shared(id) });
        if let Some(at) = at.map(|e| e.pos.to_array()) {
            level.sound(at, "block.conduit.attack.target", 1.0, 1.0);
        }
        fx.push(Effect::Hurt {
            target: id,
            src: DamageSource::named("magic").by_block(pos),
            amount: DAMAGE,
        });
    }
    let new = target.map(|t| t.0);
    if new != old
        && let Some(be) = level.block_entity_mut(pos)
    {
        match new {
            Some(u) => be.data.insert(TARGET.into(), uuid_tag(&u)),
            None => be.data.shift_remove(TARGET),
        };
    }
}

/// One tick of a conduit.
pub(crate) fn tick<A: ChunkAccess>(
    level: &mut GameLevel<'_, A>,
    dim: u8,
    pos: Pos,
    fx: &mut Vec<Effect>,
) {
    let now = level.game_time();
    let center = pos.map(|v| f64::from(v) + 0.5);
    let mut memory = recall(dim, pos, now);
    if now % CHECK == 0 {
        let blocks = frame_blocks(level, pos);
        let active = blocks >= ACTIVE_BLOCKS;
        if active != memory.active {
            let sound = if active {
                "block.conduit.activate"
            } else {
                "block.conduit.deactivate"
            };
            level.sound(center, sound, 1.0, 1.0);
        }
        memory.active = active;
        if active {
            send_power(dim, pos, (blocks / 7 * 16) as f64, now);
            hunt(level, pos, blocks >= HUNTING_BLOCKS, fx);
        }
    }
    if memory.active {
        if now % 80 == 0 {
            level.sound(center, "block.conduit.ambient", 1.0, 1.0);
        }
        if now > memory.next_sound {
            memory.next_sound = now + 60 + i64::from(level.next_int(40));
            level.sound(center, "block.conduit.ambient.short", 1.0, 1.0);
        }
    }
    memory.seen = now;
    memories().lock().insert((dim, pos), memory);
}

#[cfg(test)]
#[path = "conduit_tests.rs"]
mod tests;
