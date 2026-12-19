// Spectator mode, camera on an entity and teleport to a player.

use crate::entities::LeaseView;
use crate::game::{Game, GameEntity};
use crate::mounts::in_entity_tag;
use crate::packets::PlayerCtx;
use crate::survival::is_spectator;
use magnetite_data::packets::play::serverbound as sb;
use magnetite_entity::{Ext, Vec3};
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{SetCamera, SpectatorAction, TeleportToEntity};
use std::sync::atomic::Ordering;

/// True for entities a player can aim at.
pub(crate) fn pickable(e: &GameEntity) -> bool {
    let name = e.kind.name.trim_start_matches("minecraft:");
    if e.kind.is_living() {
        return name != "ender_dragon" && !e.is_marker() && !is_spectator(e);
    }
    matches!(e.ext(), Some(Ext::Boat(_) | Ext::Cart(_)))
        || matches!(
            name,
            "end_crystal"
                | "item_frame"
                | "glow_item_frame"
                | "painting"
                | "leash_knot"
                | "cushion"
                | "interaction"
                | "falling_block"
                | "tnt"
                | "shulker_bullet"
        )
        || in_entity_tag(e.kind.id, "minecraft:redirectable_projectile")
}

/// Handles the spectator packets.
pub(crate) fn packet(ctx: &mut PlayerCtx<'_, '_, '_>, id: i32, body: &[u8]) {
    if !crate::survival::is_spectator(ctx.player) || crate::survival::is_dead(ctx.player) {
        return;
    }
    match id {
        sb::SPECTATOR_ACTION => {
            let Ok(a) = SpectatorAction::decode(&mut &body[..]) else {
                return;
            };
            if let Some(target) = a.entity_id {
                look_through(ctx, target);
            }
        }
        sb::TELEPORT_TO_ENTITY => {
            let Ok(t) = TeleportToEntity::decode(&mut &body[..]) else {
                return;
            };
            ctx.shared
                .commands
                .push((ctx.id, format!("\u{1}spectate_tp {}", t.uuid)));
        }
        _ => {}
    }
}

// Starts spectating an entity within reach.
fn look_through(ctx: &PlayerCtx<'_, '_, '_>, target: i32) {
    if target == ctx.id {
        return;
    }
    let Some(s) = ctx.shared.entities.published(target).map(|p| p.read()) else {
        return;
    };
    let view = LeaseView::new(ctx.lease, ctx.shared);
    let aimed = view.covered_entity(target).is_some_and(pickable);
    if !s.alive || !aimed || ctx.shared.world.beyond_border(s.pos()) {
        return;
    }
    let eye = ctx.player.pos + Vec3::new(0.0, ctx.player.eye_height(), 0.0);
    let reach = crate::combat::attribute(ctx.player, "entity_interaction_range") + 3.0;
    if s.bbox().distance_sqr(eye) > reach * reach {
        return;
    }
    ask_camera(ctx, target);
}

// The main window turns the camera because plugins may have a say.
fn ask_camera(ctx: &PlayerCtx<'_, '_, '_>, target: i32) {
    ctx.shared
        .commands
        .push((ctx.id, format!("\u{1}spectate {target}")));
}

/// Keeps a spectating player on its camera.
pub(crate) fn tick(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(p) = ctx.player.player() else {
        return;
    };
    let Some(cam) = p.camera else {
        return;
    };
    let sneaking = p.host.flags.load(Ordering::Relaxed) & crate::host::flag::SNEAKING != 0;
    let state = ctx.shared.entities.published(cam).map(|p| p.read());
    let state = state.filter(|s| s.alive && crate::survival::is_spectator(ctx.player));
    if let Some(s) = state {
        ctx.player.pos = Vec3::new(s.x, s.y, s.z);
        (ctx.player.yaw, ctx.player.pitch) = (s.yaw, s.pitch);
    }
    if sneaking || state.is_none() {
        ask_camera(ctx, ctx.id);
    }
}

impl Game {
    /// Turns the camera of a player to an entity or back. False when that cannot be.
    pub(crate) fn set_camera(&mut self, id: i32, target: Option<i32>) -> bool {
        let eyes = match target {
            Some(t) => self.entities.get(t).filter(|e| e.is_alive() && !e.removed),
            None => self.entities.get(id),
        };
        let Some((dim, pos)) = eyes.map(|e| (e.dim, e.pos)) else {
            return false;
        };
        let player = self.entities.get(id).and_then(|e| e.player());
        let Some(old) = player.map(|p| p.camera) else {
            return false;
        };
        if old == target {
            return true;
        }
        if crate::deeds::spectate(id, old, target) {
            return false;
        }
        if let Some(p) = self.entities.get_mut(id).and_then(|e| e.player_mut()) {
            p.camera = target;
        }
        self.join_camera(id, dim, pos, None);
        if let Some(v) = self.views.get(&id) {
            v.link.send(&SetCamera {
                camera_id: target.unwrap_or(id),
            });
        }
        true
    }

    // Moves a spectator through the teleport event unless it is there already.
    fn join_camera(&mut self, id: i32, dim: u8, pos: Vec3, rot: Option<[f32; 2]>) {
        let here = self.dim_of(id);
        let there = here == dim && self.entities.get(id).is_some_and(|e| e.pos == pos);
        let to = pos.to_array();
        if there && rot.is_none() {
            self.move_entity(id, to, None);
            return;
        }
        let cause = crate::plugin_events::cause::SPECTATE;
        match self.teleport_event(id, cause, dim, to, rot) {
            Some((d, p, r)) if d == here => self.move_entity(id, p, Some(r)),
            Some((d, p, r)) => {
                self.teleport_dimension(id, crate::dimension::name(d), p, Some(r));
            }
            None => {}
        }
    }

    /// Handles what a spectator asked of its camera.
    pub(crate) fn ask_camera(&mut self, id: i32, target: &str) {
        if let Ok(target) = target.parse::<i32>() {
            self.set_camera(id, Some(target).filter(|&t| t != id));
        }
    }

    /// Teleports a spectator to a player by uuid.
    pub(crate) fn spectate_teleport(&mut self, id: i32, uuid: &str) {
        let Ok(uuid) = uuid.trim().parse::<uuid::Uuid>() else {
            return;
        };
        if !self
            .entities
            .get(id)
            .is_some_and(crate::survival::is_spectator)
        {
            return;
        }
        let wanted = |t: &i32| self.ent(*t).is_some_and(|e| e.uuid == uuid && !e.removed);
        let Some(target) = self.entities.ids().into_iter().find(wanted) else {
            return;
        };
        self.set_camera(id, None);
        let Some((pos, rot)) = self.entities.get(target).map(|e| (e.pos, [e.yaw, e.pitch])) else {
            return;
        };
        self.join_camera(id, self.dim_of(target), pos, Some(rot));
    }
}

#[cfg(test)]
#[path = "spectate_tests.rs"]
mod tests;
