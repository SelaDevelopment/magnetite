// Events of the hook table about players.

use crate::game::GameEntity;
use crate::survival::SpawnPoint;
use magnetite_command::{GameMode, ModeChange};
use magnetite_entity::Vec3;
use magnetite_entity::fresh::{self, Fresh};
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_protocol::packets::play::SystemChat;
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;

/// Asks plugins about a jump. Returns the place to put the player back to when one refuses it.
pub(crate) fn jump(e: &GameEntity, to: [f64; 3]) -> Option<[f64; 3]> {
    let grounded = e.player().is_some_and(|p| p.survival.last_ground);
    if !grounded || e.on_ground || to[1] <= e.pos.y {
        return None;
    }
    let (yaw, pitch) = (f64::from(e.yaw), f64::from(e.pitch));
    let mut a = hooks::fire(ids::PLAYER_JUMP, |p| {
        p.int(e.id).vec(e.pos.to_array()).double(yaw).double(pitch);
        p.vec(to).double(yaw).double(pitch);
    })?;
    if !a.cancelled() {
        return None;
    }
    Some([a.double()?, a.double()?, a.double()?])
}

/// Asks plugins about shearing. Returns the stacks to drop.
pub(crate) fn shear(
    (player, hand): (i32, u8),
    e: &GameEntity,
    tool: &ItemStack,
    drops: Vec<ItemStack>,
) -> Option<Vec<ItemStack>> {
    let asked = hooks::fire(ids::SHEAR, |p| {
        p.int(player)
            .entity(e.id, e.kind.name, e.pos.to_array())
            .item(tool)
            .int(i32::from(hand))
            .int(drops.len() as i32);
        for d in &drops {
            p.item(d);
        }
    });
    let Some(mut a) = asked.filter(|a| !a.is_empty()) else {
        return Some(drops);
    };
    if a.cancelled() {
        return None;
    }
    let count = a.int().unwrap_or(0);
    Some((0..count).map_while(|_| a.item()).collect())
}

/// What plugins left of a respawn point change.
pub(crate) struct SpawnChange {
    /// The new point.
    pub point: Option<SpawnPoint>,
    /// The message for the player.
    pub notice: Option<Component>,
}

/// Asks plugins about a game mode change.
pub(crate) fn game_mode(player: i32, mode: GameMode, cause: &str) -> ModeChange {
    let asked = hooks::fire(ids::GAME_MODE, |p| {
        p.int(player).int(i32::from(mode.id())).str(cause);
    });
    match asked {
        Some(mut a) if a.cancelled() => ModeChange::Refused(
            a.str()
                .filter(|s| !s.is_empty())
                .map(|s| Component::from_json_str(&s)),
        ),
        _ => ModeChange::Done,
    }
}

/// Asks plugins about a new respawn point. None when one refuses the change.
pub(crate) fn set_spawn(
    player: i32,
    cause: &str,
    point: Option<SpawnPoint>,
    notify: bool,
) -> Option<SpawnChange> {
    let asked = hooks::fire(ids::SET_SPAWN, |p| {
        p.int(player).str(cause).int(i32::from(point.is_some()));
        let at = point.as_ref().map_or([0; 3], |s| s.pos);
        p.int(point.as_ref().map_or(0, |s| i32::from(s.dim)))
            .vec(at.map(f64::from))
            .double(point.as_ref().map_or(0.0, |s| f64::from(s.angle)))
            .double(point.as_ref().map_or(0.0, |s| f64::from(s.pitch)));
        p.int(i32::from(point.as_ref().is_some_and(|s| s.forced)))
            .int(i32::from(notify));
    });
    let Some(mut a) = asked.filter(|a| !a.is_empty()) else {
        let notice = notify.then(|| Component::translate("block.minecraft.set_spawn", vec![]));
        return Some(SpawnChange { point, notice });
    };
    if a.cancelled() {
        return None;
    }
    let has = a.int()? != 0;
    let dim = u8::try_from(a.int()?).ok()?;
    let pos = [a.double()?, a.double()?, a.double()?].map(|v| v.floor() as i32);
    let angle = a.double()? as f32;
    let pitch = a.double()? as f32;
    let forced = a.int()? != 0;
    let notice = a.str().filter(|s| !s.is_empty());
    Some(SpawnChange {
        point: has.then_some(SpawnPoint {
            pos,
            angle,
            pitch,
            forced,
            dim,
        }),
        notice: notice.map(|s| Component::from_json_str(&s)),
    })
}

/// Stores a respawn point change and sends its message.
pub(crate) fn apply_spawn(e: &mut GameEntity, change: SpawnChange) {
    if let Some(st) = crate::survival::state(e) {
        st.spawn = change.point;
    }
    if let Some(message) = change.notice
        && let Some(p) = e.player()
    {
        p.link.send(&SystemChat {
            message,
            overlay: false,
        });
    }
}

/// Forgets a respawn point whose block is gone.
pub(crate) fn lose_spawn(e: &mut GameEntity) {
    if let Some(change) = set_spawn(e.id, "PLAYER_RESPAWN", None, false) {
        apply_spawn(e, change);
    }
}

/// True when a plugin stops a player from attacking an entity.
pub(crate) fn attack_refused(player: i32, target: i32, victim: &GameEntity, hits: bool) -> bool {
    hooks::cancelled(ids::PRE_ATTACK, |p| {
        p.int(player);
        p.entity(target, victim.kind.name, victim.pos.to_array());
        p.int(i32::from(hits));
    })
}

/// What a player picks and whether the data of it comes along.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Pick<'a> {
    /// A block at a position.
    Block([i32; 3], bool),
    /// An entity with its type and position.
    Entity((i32, &'a str, [f64; 3]), bool),
}

/// Asks plugins about picking. Returns the hotbar slot to fill and the slot that holds the item.
pub(crate) fn pick(
    player: i32,
    what: Pick<'_>,
    item: &ItemStack,
    target: usize,
    source: Option<usize>,
) -> Option<(usize, Option<usize>)> {
    let Some(mut a) = hooks::fire(ids::PICK, |p| {
        p.int(player);
        let data = match what {
            Pick::Block(pos, data) => {
                p.int(0).pos(pos);
                data
            }
            Pick::Entity((id, kind, pos), data) => {
                p.int(1).entity(id, kind, pos);
                data
            }
        };
        p.item(item)
            .int(i32::from(data))
            .int(target as i32)
            .int(source.map_or(-1, |s| s as i32));
    }) else {
        return Some((target, source));
    };
    if a.cancelled() {
        return None;
    }
    let (Some(to), Some(from)) = (a.int(), a.int()) else {
        return Some((target, source));
    };
    let to = usize::try_from(to).ok().filter(|&t| t < 9);
    let from = usize::try_from(from).ok().filter(|&f| f < 36);
    Some((to.unwrap_or(target), from))
}

/// True when a plugin listens to the items a broken block drops.
pub(crate) fn hears_block_drops() -> bool {
    hooks::listening(ids::BLOCK_DROPS)
}

/// The items plugins leave of what a broken block drops.
pub(crate) fn block_drops(player: i32, pos: [i32; 3], state: u32, drops: Vec<Fresh>) -> Vec<Fresh> {
    let stacks: Vec<_> = drops
        .iter()
        .map(|d| d.item().map(|i| i.stack.clone()).unwrap_or_default())
        .collect();
    let (mut drops, answer) = fresh::show_all(None, drops, |items| {
        hooks::fire(ids::BLOCK_DROPS, |p| {
            p.int(player).pos(pos).int(state as i32);
            p.int(items.len() as i32);
            for (n, stack) in items.iter().zip(&stacks) {
                p.entity(n.id, n.kind, n.pos.to_array()).item(stack);
            }
        })
    });
    let Some(mut a) = answer.flatten() else {
        return drops;
    };
    if a.cancelled() {
        return Vec::new();
    }
    let mut kept = Vec::new();
    for _ in 0..a.int().unwrap_or(0) {
        let (Some(id), Some(stack)) = (a.int(), a.item()) else {
            break;
        };
        if let Some(at) = drops.iter().position(|d| d.id == id) {
            let mut d = drops.swap_remove(at);
            if d.item().is_some_and(|i| i.stack != stack) {
                d.set_item_stack(stack);
            }
            kept.push(d);
        }
    }
    kept
}

/// True when a plugin stops a player from launching with a trident.
pub(crate) fn riptide_refused(player: i32, item: &ItemStack, speed: Vec3) -> bool {
    hooks::cancelled(ids::RIPTIDE, |p| {
        p.int(player).item(item).vec(speed.to_array());
    })
}

/// The ticks plugins let an item cool down. None when one stops the cooldown.
pub(crate) fn cooldown(player: i32, item: &str, group: &str, ticks: i32) -> Option<i32> {
    let Some(mut a) = hooks::fire(ids::COOLDOWN, |p| {
        p.int(player).str(item).str(group).int(ticks);
    }) else {
        return Some(ticks);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.int().unwrap_or(ticks).max(0))
}

/// Where and how a player respawns.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Respawning {
    pub dim: u8,
    pub pos: [f64; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub bed: bool,
    pub anchor: bool,
    pub reason: &'static str,
}

/// Tells plugins that a player has respawned.
pub(crate) fn respawned(player: i32, at: &Respawning) {
    hooks::fire(ids::POST_RESPAWN, |p| {
        p.int(player).int(i32::from(at.dim)).vec(at.pos);
        p.double(f64::from(at.yaw)).double(f64::from(at.pitch));
        p.int(i32::from(at.bed)).int(i32::from(at.anchor));
        p.str(at.reason);
    });
}

/// Tells plugins which movement keys a player holds now.
pub(crate) fn input(player: i32, keys: u8) {
    hooks::fire(ids::INPUT, |p| {
        p.int(player).int(i32::from(keys));
    });
}

/// Tells plugins that a player let go of an item after some ticks.
pub(crate) fn stop_using(player: i32, item: &ItemStack, ticks: i32) {
    hooks::fire(ids::STOP_USING, |p| {
        p.int(player).item(item).int(ticks);
    });
}

#[cfg(test)]
#[path = "life_event_tests.rs"]
mod life_event_tests;
