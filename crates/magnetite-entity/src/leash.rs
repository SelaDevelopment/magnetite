// Leads, the pull of a leashed entity towards its holder, like vanilla Leashable.

use crate::entity::{Effect, Entity};
use crate::math::Vec3;
use crate::ride::{VehicleOp, y_rot};
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::SetEntityLink;
use std::sync::Arc;

/// Where the holder of a lead is.
#[derive(Debug, Clone, Copy)]
pub struct Holder {
    /// Holder feet position.
    pub pos: Vec3,
    /// Holder yaw.
    pub yaw: f32,
    /// Holder box width.
    pub width: f32,
    /// Holder box height.
    pub height: f32,
    /// True for a leash knot.
    pub knot: bool,
    /// Holder id.
    pub id: i32,
    /// The holder ties four leads to the corners of quad leashed entities.
    pub quad: bool,
    /// Holder movement of the last tick, zero for mobs without AI, like getHolderMovement.
    pub motion: Vec3,
}

/// Kinds that hold four leads at their corners, like vanilla supportQuadLeashAsHolder.
pub fn quad_leash_holder(kind: &str) -> bool {
    matches!(kind, "minecraft:happy_ghast" | "minecraft:ghast")
}

// Points the leads pull at, in box units, like the vanilla attachment point lists.
const ENTITY_POINT: [[f64; 3]; 1] = [[0.0, 0.5, 0.5]];
const LEASHER_POINT: [[f64; 3]; 1] = [[0.0, 0.5, 0.0]];
const QUAD_POINTS: [[f64; 3]; 4] = [
    [-0.5, 0.5, 0.5],
    [-0.5, 0.5, -0.5],
    [0.5, 0.5, -0.5],
    [0.5, 0.5, 0.5],
];

/// Link packet for the clients tracking an entity.
pub fn link_packet(source: i32, dest: i32) -> Arc<Vec<u8>> {
    Arc::new(
        SetEntityLink {
            source_id: source,
            dest_id: dest,
        }
        .to_bytes(),
    )
}

const DEG: f32 = 0.017_453_292;

impl<P> Entity<P> {
    /// Ties this entity to a holder and tells trackers.
    pub fn leash_to(&mut self, holder: i32, fx: &mut Vec<Effect>) {
        self.leash = Some(holder);
        self.leash_spin = 0.0;
        fx.push(Effect::Tracking {
            id: self.id,
            packet: link_packet(self.id, holder),
        });
    }

    /// Unties this entity, dropping the lead item when asked.
    pub fn unleash(&mut self, drop_lead: bool, fx: &mut Vec<Effect>) {
        self.leash_save = None;
        let Some(holder) = self.leash.take() else {
            return;
        };
        self.nautilus_unleashed();
        fx.push(Effect::Tracking {
            id: self.id,
            packet: link_packet(self.id, 0),
        });
        if drop_lead && let Some(id) = magnetite_data::registries::ITEM.id("lead") {
            let stack = magnetite_protocol::types::ItemStack::new(id as i32, 1);
            let drop = crate::item::new_item(
                0,
                self.pos,
                stack,
                None,
                10,
                crate::math::Rng::new(self.age as u64 + 17),
            );
            fx.push(Effect::Spawn(Box::new(drop)));
        }
        fx.push(Effect::Vehicle(VehicleOp::KnotCheck { knot: holder }));
    }

    /// True for entities a quad holder ties by four leads, like vanilla supportQuadLeash.
    pub fn supports_quad_leash(&self) -> bool {
        let n = self.kind.name;
        matches!(
            n,
            "minecraft:horse"
                | "minecraft:donkey"
                | "minecraft:mule"
                | "minecraft:skeleton_horse"
                | "minecraft:zombie_horse"
                | "minecraft:camel"
                | "minecraft:camel_husk"
                | "minecraft:sniffer"
        ) || n.ends_with("_boat")
            || n.ends_with("_raft")
    }

    // Slack and snap distances of the lead, like leashElasticDistance and leashSnapDistance.
    fn leash_distances(&self) -> (f64, f64) {
        if quad_leash_holder(self.kind.name) {
            (10.0, 16.0)
        } else {
            (6.0, 12.0)
        }
    }

    /// One tick of a leash like Leashable tickLeash. It snaps when too far and pulls past slack.
    pub fn tick_leash(&mut self, holder: Option<Holder>, fx: &mut Vec<Effect>) {
        let Some(h) = holder else {
            self.unleash(true, fx);
            return;
        };
        let b = self.bbox();
        let (w, ht) = (b.max.x - b.min.x, b.max.y - b.min.y);
        let mine = self.pos + Vec3::new(0.0, ht * 0.5, 0.0);
        let theirs = h.pos + Vec3::new(0.0, h.height as f64 * 0.5, 0.0);
        let dist = (mine - theirs).length();
        self.nautilus_leashed_to(h.pos);
        // A quad holder shows four leads while it holds one, like notifyLeashHolder.
        let quad = h.quad && self.supports_quad_leash();
        if quad {
            fx.push(Effect::Game(crate::entity::GameOp::MobWork(
                crate::mob::copper_golem::MobWork::LeashHeld { holder: h.id },
            )));
        }
        let (slack, snap) = self.leash_distances();
        if dist > snap {
            let seed = self.rng.next_long();
            if let Some(packet) = crate::sound::sound_packet(
                "minecraft:item.lead.break",
                crate::sound::NEUTRAL,
                h.pos,
                1.0,
                1.0,
                seed,
            ) {
                fx.push(Effect::Sound { pos: h.pos, packet });
            }
            self.unleash(true, fx);
            return;
        }
        if dist > slack - h.width as f64 - w && self.leash_pull(&h, quad, slack, w, ht) {
            // An elastic pull caps the fall, like onElasticLeashPull.
            if self.vel.y > -0.5 && self.fall_distance > 1.0 {
                self.fall_distance = 1.0;
            }
            if self.is_happy_ghast() {
                self.happy_ghast_wait();
            }
        }
        self.yaw -= self.leash_spin;
        let friction = if self.on_ground { 0.6 * 0.91 } else { 0.91 };
        self.leash_spin *= friction;
    }

    // The springs of the leads, four at the corners for a quad pair. True when a lead pulled.
    fn leash_pull(&mut self, h: &Holder, quad: bool, slack: f64, w: f64, ht: f64) -> bool {
        let (mine, theirs): (&[[f64; 3]], &[[f64; 3]]) = if quad {
            (&QUAD_POINTS, &QUAD_POINTS)
        } else {
            (&ENTITY_POINT, &LEASHER_POINT)
        };
        let hw = h.width as f64;
        let hh = h.height as f64;
        let motion = if self.mob().is_some_and(|m| m.x.no_ai) {
            Vec3::ZERO
        } else {
            self.vel
        };
        let mut force = Vec3::ZERO;
        let mut torque = 0.0;
        let mut pulled = false;
        for (m, t) in mine.iter().zip(theirs) {
            let lever = y_rot(Vec3::new(m[0] * w, m[1] * ht, m[2] * w), -self.yaw * DEG);
            let at = self.pos + lever;
            let pivot = h.pos + y_rot(Vec3::new(t[0] * hw, t[1] * hh, t[2] * hw), -h.yaw * DEG);
            let d = (at - pivot).length();
            if d < slack {
                continue;
            }
            let mut disp = (pivot - at).normalize() * (d - slack);
            torque += lever.z * disp.x - lever.x * disp.z;
            if motion.x * disp.x + motion.y * disp.y + motion.z * disp.z >= 0.0 {
                disp = disp * 0.300_000_011_920_929;
            }
            force = force + disp;
            pulled = true;
        }
        if !pulled {
            return false;
        }
        let scale = if quad { 0.25 } else { 1.0 };
        let force = force * scale;
        self.leash_spin += (10.0 * torque * scale) as f32;
        // The lead also drags along the movement of the holder relative to this entity.
        let relative = h.motion - self.vel;
        self.vel = self.vel + force.multiply(0.8, 0.2, 0.8) + relative * 0.11;
        self.sync_velocity = true;
        self.needs_sync = true;
        true
    }
}
