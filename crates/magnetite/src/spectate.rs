// Spectator mode, camera on an entity and teleport to a player.

use crate::game::Game;
use crate::packets::PlayerCtx;
use magnetite_data::packets::play::serverbound as sb;
use magnetite_entity::{Aabb, Effect, Vec3};
use magnetite_protocol::Decode;
use magnetite_protocol::packets::play::{SetCamera, SpectatorAction, TeleportToEntity};

// Entities a spectator cannot look through.
fn pickable(name: &str) -> bool {
    !matches!(
        name,
        "minecraft:item"
            | "minecraft:experience_orb"
            | "minecraft:area_effect_cloud"
            | "minecraft:marker"
            | "minecraft:arrow"
            | "minecraft:spectral_arrow"
            | "minecraft:trident"
            | "minecraft:fishing_bobber"
            | "minecraft:lightning_bolt"
            | "minecraft:interaction"
    )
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

// Starts spectating an entity within reach, like ServerPlayer setCamera.
fn look_through(ctx: &mut PlayerCtx<'_, '_, '_>, target: i32) {
    if target == ctx.id {
        return;
    }
    let Some(s) = ctx.shared.entities.published(target).map(|p| p.read()) else {
        return;
    };
    let Some(kind) = magnetite_data::entities::by_id(s.kind) else {
        return;
    };
    if !s.alive || !pickable(kind.name) {
        return;
    }
    let eye = ctx.player.pos + Vec3::new(0.0, ctx.player.eye_height(), 0.0);
    let bb = Aabb::of_entity(Vec3::new(s.x, s.y, s.z), kind.width, kind.height);
    if bb.distance_sqr(eye) > 6.0 * 6.0 {
        return;
    }
    set_camera(ctx, Some(target), Vec3::new(s.x, s.y, s.z));
}

fn set_camera(ctx: &mut PlayerCtx<'_, '_, '_>, camera: Option<i32>, at: Vec3) {
    let id = ctx.id;
    let Some(p) = ctx.player.player_mut() else {
        return;
    };
    if p.camera == camera {
        return;
    }
    p.camera = camera;
    p.link.send(&SetCamera {
        camera_id: camera.unwrap_or(id),
    });
    if camera.is_some() {
        ctx.out.effects.push(Effect::Teleport {
            target: id,
            pos: at,
        });
    }
}

/// Keeps a spectating player on its camera, ends it on sneak, death or leaving spectator mode.
pub(crate) fn tick(ctx: &mut PlayerCtx<'_, '_, '_>) {
    let Some(cam) = ctx.player.player().and_then(|p| p.camera) else {
        return;
    };
    let sneaking = ctx.player.player().is_some_and(|p| {
        p.host.flags.load(std::sync::atomic::Ordering::Relaxed) & crate::host::flag::SNEAKING != 0
    });
    let state = ctx.shared.entities.published(cam).map(|p| p.read());
    match state {
        Some(s) if s.alive && !sneaking && crate::survival::is_spectator(ctx.player) => {
            let at = Vec3::new(s.x, s.y, s.z);
            if at.distance_sqr(ctx.player.pos) > 1.0e-6 {
                ctx.out.effects.push(Effect::Teleport {
                    target: ctx.id,
                    pos: at,
                });
            }
        }
        _ => {
            let at = ctx.player.pos;
            set_camera(ctx, None, at);
        }
    }
}

impl Game {
    /// Teleports a spectator to a player by uuid, from the spectator menu.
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
        let Some(target) = self
            .views
            .iter()
            .find(|(_, v)| v.link.uuid() == uuid)
            .map(|(&t, _)| t)
        else {
            return;
        };
        let Some(pos) = self.entities.get(target).map(|e| e.pos) else {
            return;
        };
        let cause = crate::plugin_events::cause::SPECTATE;
        let dim = self.dim_of(target);
        match self.teleport_event(id, cause, dim, pos.to_array(), None) {
            Some((d, p, r)) if d == self.dim_of(id) => self.move_entity(id, p, Some(r)),
            Some((d, p, r)) => {
                self.teleport_dimension(id, crate::dimension::name(d), p, Some(r));
            }
            None => {}
        }
    }
}
