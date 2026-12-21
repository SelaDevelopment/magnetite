// Leads.

use crate::entity::{Effect, Entity, Level};
use crate::entity_hooks;
use crate::ext::Ext;
use crate::gameevent::containing;
use crate::math::Vec3;
use crate::mob::equip::BODY;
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
    /// Holder movement of the last tick.
    pub motion: Vec3,
}

/// Kinds that hold four leads at their corners.
pub fn quad_leash_holder(kind: &str) -> bool {
    matches!(kind, "minecraft:happy_ghast" | "minecraft:ghast")
}

// Points the leads pull at.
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
    /// Ties this entity to a holder and tells trackers. It stops riding.
    pub fn leash_to(&mut self, holder: i32, fx: &mut Vec<Effect>) {
        if let Some(old) = self.leash.replace(holder).filter(|&old| old != holder) {
            fx.push(Effect::Vehicle(VehicleOp::KnotCheck { knot: old }));
        }
        self.leash_spin = 0.0;
        if self.vehicle.is_some() {
            let passenger = self.id;
            fx.push(Effect::Vehicle(VehicleOp::Dismount { passenger }));
        }
        fx.push(Effect::Tracking {
            id: self.id,
            packet: link_packet(self.id, holder),
        });
    }

    /// Unties this entity.
    pub fn unleash(&mut self, drop_lead: bool, fx: &mut Vec<Effect>) {
        self.leash_save = None;
        let Some(holder) = self.leash.take() else {
            return;
        };
        self.set_mob_home(None);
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
            self.drop_by(drop, fx);
        }
        fx.push(Effect::Vehicle(VehicleOp::KnotCheck { knot: holder }));
    }

    /// True for entities a quad holder ties by four leads.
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

    /// True when a lead may go onto this entity. A mount may be driven by a mob.
    pub fn takes_leads(&self, driven: bool) -> bool {
        if self.mob().is_none() {
            return matches!(self.ext(), Some(Ext::Boat(_)));
        }
        match self.kind.name.strip_prefix("minecraft:").unwrap_or("") {
            "villager" | "wandering_trader" | "bat" | "turtle" | "panda" | "mannequin" => false,
            "cod" | "salmon" | "pufferfish" | "tropical_fish" | "tadpole" => false,
            "hoglin" | "zoglin" => true,
            "wolf" => !self.angry_now(),
            "sulfur_cube" => !self.equipment(BODY).is_empty(),
            "nautilus" => !self.aggravated(),
            "zombie_nautilus" => !self.aggravated() && !driven,
            "camel_husk" => !driven,
            "zombie_horse" => self.horse_tamed() || !driven,
            _ => self.kind.category != "monster",
        }
    }

    // True while a nautilus is after somebody.
    fn aggravated(&self) -> bool {
        self.angry_now() || self.mob().is_some_and(|m| m.x.target.is_some())
    }

    /// Longest distance between the middles of this entity and the holder of its lead.
    pub fn leash_reach(&self) -> f64 {
        self.leash_distances().1
    }

    // Slack and snap distances of the lead.
    fn leash_distances(&self) -> (f64, f64) {
        if quad_leash_holder(self.kind.name) {
            (10.0, 16.0)
        } else {
            (6.0, 12.0)
        }
    }

    // What is left of the spin after a tick.
    fn spin_friction(&self, level: &impl Level) -> f32 {
        if self.on_ground {
            let [x, y, z] = self.on_pos(0.500_001);
            return magnetite_data::blocks::movement(level.block(x, y, z)).friction * 0.91;
        }
        if self.in_water || self.in_lava {
            0.8
        } else {
            0.91
        }
    }

    /// One tick of a leash. It snaps when too far and pulls past slack.
    pub fn tick_leash(&mut self, holder: Option<Holder>, level: &impl Level, fx: &mut Vec<Effect>) {
        let alive = self.is_alive();
        let Some(h) = holder.filter(|_| alive) else {
            let drops = crate::drop_rules::entity_drops();
            let why = if alive { "HOLDER_GONE" } else { "LEASHED_GONE" };
            let drop = entity_hooks::unleash(self, why, None, drops);
            self.unleash(drop.unwrap_or(drops), fx);
            return;
        };
        let b = self.bbox();
        let (w, ht) = (b.max.x - b.min.x, b.max.y - b.min.y);
        let mine = self.pos + Vec3::new(0.0, ht * 0.5, 0.0);
        let theirs = h.pos + Vec3::new(0.0, h.height as f64 * 0.5, 0.0);
        let dist = (mine - theirs).length();
        // A quad holder shows four leads while it holds one.
        let quad = h.quad && self.supports_quad_leash();
        if quad {
            fx.push(Effect::Game(crate::entity::GameOp::MobWork(
                crate::mob::copper_golem::MobWork::LeashHeld { holder: h.id },
            )));
        }
        let (slack, snap) = self.leash_distances();
        self.settle_by(containing(h.pos.to_array()), slack as i32 - 1);
        if dist > snap {
            let Some(drop) = entity_hooks::unleash(self, "DISTANCE", None, true) else {
                return;
            };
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
            self.unleash(drop, fx);
            self.stop_walks();
            return;
        }
        if dist > slack - h.width as f64 - w && self.leash_pull(&h, quad, slack, w, ht) {
            // An elastic pull caps the fall.
            if self.vel.y > -0.5 && self.fall_distance > 1.0 {
                self.fall_distance = 1.0;
            }
            if self.is_happy_ghast() {
                self.happy_ghast_wait();
            }
            self.stop_grazing();
            if self.is_camel() {
                self.pull_up_camel();
            }
        } else {
            self.walk_after(h.pos, level);
        }
        self.yaw -= self.leash_spin;
        self.leash_spin *= self.spin_friction(level);
    }

    // The springs of the leads. True when a lead pulled.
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
