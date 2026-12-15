// Plugin events about mobs at work, fishing hooks and vehicles on the move.

use crate::entity::Entity;
use crate::entity_events::Who;
use crate::fresh::{self, Fresh};
use crate::math::Vec3;
use crate::plugin_hooks::{self as hooks, Payload, ids};
use magnetite_protocol::types::ItemStack;

fn put<P>(p: &mut Payload, e: &Entity<P>) {
    p.entity(e.id, e.kind.name, e.pos.to_array());
}

fn who(p: &mut Payload, w: Who<'_>) {
    p.entity(w.id, w.kind, w.pos);
}

/// A fishing bobber changes its state.
pub(crate) fn bobber<P>(e: &Entity<P>, state: &str) {
    hooks::fire(ids::BOBBER_STATE, |p| {
        put(p, e);
        p.str(state);
    });
}

/// A warden gets angrier at an entity. Returns the new anger and none when it stays.
pub fn warden_anger<P>(e: &Entity<P>, target: Who<'_>, old: i32, new: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::WARDEN_ANGER, |p| {
        put(p, e);
        who(p, target);
        p.int(old).int(new);
    }) else {
        return Some(new);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(new))
}

/// What a sulfur cube does with an offered item.
#[derive(Debug, Clone, PartialEq)]
pub enum Swallow {
    /// It takes the item.
    Takes,
    /// It takes another item and the player keeps theirs.
    Instead(ItemStack),
    /// It takes nothing.
    Nothing,
}

/// A player feeds a sulfur cube.
pub fn swallow<P>(e: &Entity<P>, player: i32, old: &ItemStack, new: &ItemStack) -> Swallow {
    let Some(mut a) = hooks::fire(ids::CUBE_SWALLOW, |p| {
        put(p, e);
        p.int(player).item(old).item(new);
    }) else {
        return Swallow::Takes;
    };
    if a.cancelled() {
        return Swallow::Nothing;
    }
    match (a.int(), a.item()) {
        (Some(1), Some(item)) => Swallow::Instead(item),
        _ => Swallow::Takes,
    }
}

/// A copper golem looks at a chest. True when plugins keep it off.
pub(crate) fn golem_target<P>(e: &Entity<P>, at: [i32; 3]) -> bool {
    hooks::cancelled(ids::GOLEM_TARGET, |p| {
        put(p, e);
        p.pos(at);
    })
}

/// A copper golem compares its item with a chest. Returns what plugins want.
pub(crate) fn golem_sort<P>(e: &Entity<P>, item: &ItemStack, at: [i32; 3]) -> Option<bool> {
    let answer = hooks::fire(ids::GOLEM_SORT, |p| {
        put(p, e);
        p.item(item).pos(at);
    })?
    .int();
    match answer {
        Some(1) => Some(true),
        Some(2) => Some(false),
        _ => None,
    }
}

/// Two animals make an egg. Returns the experience and none when cancelled.
pub fn fertilize<P>(
    mother: &Entity<P>,
    father: &Entity<P>,
    player: Option<i32>,
    food: &ItemStack,
    xp: i32,
) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::FERTILIZE_EGG, |p| {
        put(p, mother);
        put(p, father);
        p.int(player.unwrap_or(-1)).item(food).int(xp);
    }) else {
        return Some(xp);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(xp))
}

/// A pattern of blocks turns into a mob. None when cancelled.
pub fn construct(dim: u8, new: Fresh, blocks: &[[i32; 3]]) -> Option<Fresh> {
    if !hooks::listening(ids::CONSTRUCT) {
        return Some(new);
    }
    let (new, denied) = fresh::show(Some(dim), new, |what| {
        hooks::cancelled(ids::CONSTRUCT, |p| {
            p.entity(what.id, what.kind, what.pos.to_array());
            p.int(blocks.len() as i32);
            for b in blocks {
                p.pos(*b);
            }
        })
    })?;
    (!denied).then_some(new)
}

/// A vehicle runs into a block.
pub(crate) fn vehicle_block<P>(e: &Entity<P>, block: [i32; 3], speed: Vec3) {
    hooks::fire(ids::VEHICLE_BLOCK, |p| {
        put(p, e);
        p.pos(block).vec(speed.to_array());
    });
}

/// True when plugins listen for vehicles that run into blocks.
pub(crate) fn vehicle_block_listening() -> bool {
    hooks::listening(ids::VEHICLE_BLOCK)
}

/// A vehicle ticked.
pub(crate) fn vehicle_update<P>(e: &Entity<P>) {
    hooks::fire(ids::VEHICLE_UPDATE, |p| put(p, e));
}

/// A game event is about to reach its listeners. Returns the radius and none when cancelled.
pub fn game_event(event: &str, at: [f64; 3], by: Option<Who<'_>>, radius: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::GAME_EVENT, |p| {
        p.str(event).vec(at);
        match by {
            Some(w) => who(p, w),
            None => {
                p.entity(-1, "", [0.0; 3]);
            }
        }
        p.int(radius);
    }) else {
        return Some(radius);
    };
    (!a.cancelled()).then(|| a.int().unwrap_or(radius).max(0))
}

/// True when plugins listen for game events.
pub fn game_event_listening() -> bool {
    hooks::listening(ids::GAME_EVENT)
}

/// A player fills an empty map. Returns the filled map.
pub fn map_filled(player: i32, empty: &ItemStack, map: ItemStack) -> ItemStack {
    hooks::fire(ids::MAP_FILLED, |p| {
        p.int(player).item(empty).item(&map);
    })
    .and_then(|mut a| a.item())
    .unwrap_or(map)
}

/// A map was made or read from disk.
pub fn map_init(id: i32) {
    hooks::fire(ids::MAP_INIT, |p| {
        p.int(id);
    });
}

/// Why a player move is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveFail {
    /// The target chunk is not loaded.
    Unloaded,
    /// The move is too long.
    TooQuick,
    /// The player would not end up there.
    Wrong,
    /// The target is inside a block.
    Clipped,
}

impl MoveFail {
    fn name(self) -> &'static str {
        match self {
            Self::Unloaded => "MOVED_INTO_UNLOADED_CHUNK",
            Self::TooQuick => "MOVED_TOO_QUICKLY",
            Self::Wrong => "MOVED_WRONGLY",
            Self::Clipped => "CLIPPED_INTO_BLOCK",
        }
    }
}

/// A player move is about to be refused. Returns whether it passes and whether it is logged.
pub fn fail_move(player: i32, why: MoveFail, from: [f64; 5], to: [f64; 5]) -> (bool, bool) {
    let logs = matches!(why, MoveFail::TooQuick | MoveFail::Wrong);
    let Some(mut a) = hooks::fire(ids::FAIL_MOVE, |p| {
        p.int(player).str(why.name()).int(0).int(i32::from(logs));
        for v in from.into_iter().chain(to) {
            p.double(v);
        }
    }) else {
        return (false, logs);
    };
    let passes = a.int() == Some(1);
    (passes, a.int().map_or(logs, |v| v != 0))
}
