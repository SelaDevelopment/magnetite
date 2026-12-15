// Events of the hook table about players, their jumps, gear, shears and respawn points.

use crate::game::GameEntity;
use crate::survival::SpawnPoint;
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

/// Asks plugins about shearing. Returns the stacks to drop, none when a plugin refuses.
pub(crate) fn shear(
    player: i32,
    e: &GameEntity,
    tool: &ItemStack,
    drops: Vec<ItemStack>,
) -> Option<Vec<ItemStack>> {
    let asked = hooks::fire(ids::SHEAR, |p| {
        p.int(player)
            .entity(e.id, e.kind.name, e.pos.to_array())
            .item(tool)
            .int(0)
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
    /// The new point, none to clear it.
    pub point: Option<SpawnPoint>,
    /// The message for the player.
    pub notice: Option<Component>,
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
            .double(0.0);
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
    let forced = a.int()? != 0;
    let notice = a.str().filter(|s| !s.is_empty());
    Some(SpawnChange {
        point: has.then_some(SpawnPoint {
            pos,
            angle,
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

/// Forgets a respawn point whose block is gone, unless a plugin keeps it.
pub(crate) fn lose_spawn(e: &mut GameEntity) {
    if let Some(change) = set_spawn(e.id, "PLAYER_RESPAWN", None, false) {
        apply_spawn(e, change);
    }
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
