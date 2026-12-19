// Falls that end on a block and what they do to the one that lands.

use crate::entity::{Body, Effect, Entity, GameOp};
use crate::ext::Ext;
use crate::landing::{Landing, landing};
use crate::math::{Vec3, mth};
use crate::physics::BlockView;
use magnetite_data::blocks;
use magnetite_protocol::Packet;
use magnetite_protocol::packets::play::LevelParticles;
use magnetite_protocol::types::{Particle, ParticleOptions};
use std::sync::Arc;

/// Entity status of the particles a landing on honey makes.
const HONEY_LANDING: i8 = 54;

/// The shortest fall that blows a tnt minecart up.
pub(crate) const BLAST_FALL: f64 = 3.0;

/// The squared speed a fall adds to the blast of a tnt minecart.
pub(crate) fn blast_speed(fall: f64) -> f64 {
    (fall / 10.0).powi(2)
}

/// A fall that ended on a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fall {
    /// What counts of it.
    pub landing: Landing,
    /// The block.
    pub at: [i32; 3],
}

// Beasts with their own way to take a fall.
#[derive(PartialEq)]
enum Beast {
    Horse,
    Llama,
}

fn beast(name: &str) -> Option<Beast> {
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        "llama" | "trader_llama" => Some(Beast::Llama),
        "horse" | "donkey" | "mule" | "skeleton_horse" | "zombie_horse" | "camel"
        | "camel_husk" => Some(Beast::Horse),
        _ => None,
    }
}

impl<P> Entity<P> {
    /// Ends the fall of everything but a player. Returns the fall that counted.
    pub fn end_fall(
        &mut self,
        view: &impl BlockView,
        fall: f64,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> f64 {
        if fall <= 0.0 {
            return 0.0;
        }
        if self.kind.is_living() {
            self.kick_up_dust(view, fall, self.safe_fall().0, fx);
        }
        let fall = self.count_landing(fall, tick);
        if fall > 0.0
            && let Some(f) = self.fall_on(view, fall, fx)
        {
            let hurt = self.take_fall(view, f, tick, fx);
            self.leave_honey(view, f, hurt, fx);
        }
        fall
    }

    /// Counts a move the rider of this entity made and ends its fall on the ground.
    pub fn driven_fall(
        &mut self,
        view: &impl BlockView,
        moved: Vec3,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) {
        self.check_supporting_block(view, self.on_ground, Some(moved));
        if moved.y < 0.0 {
            self.fall_distance -= moved.y;
        }
        if self.in_water {
            self.fall_distance = 0.0;
        } else if self.in_lava {
            self.fall_distance *= 0.5;
        }
        if !self.on_ground {
            return;
        }
        let fall = std::mem::take(&mut self.fall_distance);
        if !self.lands_softly() && !matches!(self.ext(), Some(Ext::Boat(_))) {
            let landed = self.end_fall(view, fall, tick, fx);
            self.touch_events(view, landed, fx);
        }
    }

    /// True for what never falls hard.
    pub(crate) fn lands_softly(&self) -> bool {
        let name = self.kind.name;
        crate::mob::lands_softly(name.strip_prefix("minecraft:").unwrap_or(name))
            || name == "minecraft:strider" && self.in_lava
    }

    /// Shows the particles of the block a living entity lands hard on.
    pub fn kick_up_dust(&self, view: &impl BlockView, fall: f64, safe: f64, fx: &mut Vec<Effect>) {
        let power = (fall + 1.0e-6 - safe).floor();
        let on = self.on_pos(0.2);
        let state = view.block(on[0], on[1], on[2]);
        if power <= 0.0 || blocks::is_air_state(state) {
            return;
        }
        let mut at = self.pos;
        let own = self.block_pos();
        if on[0] != own[0] || on[2] != own[2] {
            let (x, z) = (f64::from(on[0]) + 0.5, f64::from(on[2]) + 0.5);
            let (dx, dz) = (at.x - x, at.z - z);
            let far = dx.abs().max(dz.abs());
            at.x = x + dx / far * 0.5;
            at.z = z + dz / far * 0.5;
        }
        let scale = (f64::from(0.2_f32) + power / 15.0).min(2.5);
        let speed = 0.15;
        let packet = LevelParticles {
            particle: Particle::named("minecraft:block", ParticleOptions::BlockState(state as i32)),
            override_limiter: false,
            always_show: false,
            x: at.x,
            y: at.y,
            z: at.z,
            x_dist: 0.0,
            y_dist: 0.0,
            z_dist: 0.0,
            x_max_speed: speed,
            y_max_speed: speed,
            z_max_speed: speed,
            count: (150.0 * scale) as i32,
            randomization: 0,
        };
        fx.push(Effect::Sound {
            pos: at,
            packet: Arc::new(packet.to_bytes()),
        });
    }

    /// What counts of a fall on the block below. None when the block stops it.
    pub fn fall_on(
        &mut self,
        view: &impl BlockView,
        fall: f64,
        fx: &mut Vec<Effect>,
    ) -> Option<Fall> {
        let at = self.on_pos(0.2);
        let state = view.block(at[0], at[1], at[2]);
        match blocks::block_of_state(state).map_or("", |b| b.name) {
            "minecraft:powder_snow" => {
                if fall >= 4.0 && self.kind.is_living() {
                    let facts = magnetite_data::entity_facts::of(self.kind.id);
                    let sound = if fall < 7.0 {
                        facts.small_fall
                    } else {
                        facts.big_fall
                    };
                    self.fall_sound(sound, 1.0, 1.0, fx);
                }
                return None;
            }
            // Nothing bounces while it sneaks.
            "minecraft:slime_block" if self.shared_flag(1) => return None,
            "minecraft:honey_block" => {
                self.fall_sound("minecraft:block.honey_block.slide", 1.0, 1.0, fx);
                self.broadcast_status(HONEY_LANDING, fx);
            }
            _ => {}
        }
        Some(Fall {
            landing: landing(state, fall),
            at,
        })
    }

    /// Honey sounds once more under a fall that hurt.
    pub fn leave_honey(
        &mut self,
        view: &impl BlockView,
        f: Fall,
        hurt: bool,
        fx: &mut Vec<Effect>,
    ) {
        let state = view.block(f.at[0], f.at[1], f.at[2]);
        if hurt && blocks::block_of_state(state).is_some_and(|b| b.name.ends_with(":honey_block")) {
            self.block_fall_sound(view, fx);
        }
    }

    /// A fall hurts everything but a player and its riders. True when it did.
    pub fn take_fall(
        &mut self,
        view: &impl BlockView,
        f: Fall,
        tick: u64,
        fx: &mut Vec<Effect>,
    ) -> bool {
        if matches!(self.body, Body::Falling(_)) {
            return false;
        }
        let far = f.landing.distance;
        let damage = self.fall_damage(&f.landing);
        if let Some(beast) = beast(self.kind.name) {
            if beast == Beast::Horse && far > 1.0 {
                let sound = if self.is_young() {
                    "minecraft:entity.baby_horse.land"
                } else {
                    "minecraft:entity.horse.land"
                };
                self.fall_sound(sound, 0.4, 1.0, fx);
            }
            if damage <= 0 {
                return false;
            }
            if beast == Beast::Horse || far >= 6.0 {
                self.hurt(&f.landing.source(f.at), damage as f32, tick, fx);
                self.pass_fall(f, fx);
            }
            self.block_fall_sound(view, fx);
            return true;
        }
        if self.kind.name == "minecraft:breeze" && far > 3.0 {
            self.fall_sound("minecraft:entity.breeze.land", 1.0, 1.0, fx);
        }
        if far >= BLAST_FALL {
            self.explode_minecart(blast_speed(far), fx);
        }
        self.pass_fall(f, fx);
        if damage > 0 {
            self.hurt_sounds(view, damage, fx);
            self.hurt(&f.landing.source(f.at), damage as f32, tick, fx);
        }
        if self.kind.name == "minecraft:creeper"
            && let Some(m) = self.mob_mut()
        {
            // A creeper that fell blows up sooner.
            m.x.swell = (m.x.swell + (far * 1.5) as i32).min(m.x.max_swell - 5);
        }
        damage > 0
    }

    /// Hands a fall on to the riders.
    pub fn pass_fall(&self, fall: Fall, fx: &mut Vec<Effect>) {
        let immune = crate::ext::in_entity_tag(self.kind.id, "minecraft:fall_damage_immune");
        if !immune && !self.passengers.is_empty() {
            fx.push(Effect::Game(GameOp::RidersFall { id: self.id, fall }));
        }
    }

    /// The sounds of a fall that hurts.
    pub fn hurt_sounds(&mut self, view: &impl BlockView, damage: i32, fx: &mut Vec<Effect>) {
        let facts = magnetite_data::entity_facts::of(self.kind.id);
        let sound = if damage > 4 {
            facts.big_fall
        } else {
            facts.small_fall
        };
        self.fall_sound(sound, 1.0, 1.0, fx);
        self.block_fall_sound(view, fx);
    }

    // Safe distance and damage factor of a fall.
    fn safe_fall(&self) -> (f64, f64) {
        if let Body::Mob(m) = &self.body {
            return (m.safe_fall, m.fall_multiplier);
        }
        let of = |name, normal| self.mob_attribute(name).map_or(normal, |(_, v)| v);
        (
            of("safe_fall_distance", 3.0),
            of("fall_damage_multiplier", 1.0),
        )
    }

    fn fall_damage(&self, landing: &Landing) -> i32 {
        let sure = match &self.body {
            Body::Mob(m) if m.fall_immune => return 0,
            Body::Mob(m) => m.x.sure_feet(),
            _ if self.kind.is_living() => 0,
            _ => return 0,
        };
        let (safe, factor) = self.safe_fall();
        landing.damage(safe, factor) - sure
    }

    // The block under the feet sounds.
    fn block_fall_sound(&mut self, view: &impl BlockView, fx: &mut Vec<Effect>) {
        let p = self.pos;
        let state = view.block(mth::floor(p.x), mth::floor(p.y - 0.2), mth::floor(p.z));
        if !blocks::is_air_state(state) {
            let of = magnetite_data::block_data::sound(state);
            self.fall_sound(of.fall, of.volume * 0.5, of.pitch * 0.75, fx);
        }
    }

    // The client of a player makes its own sounds.
    fn fall_sound(&mut self, name: &str, volume: f32, pitch: f32, fx: &mut Vec<Effect>) {
        let mut own = Vec::new();
        self.play_sound(name, volume, pitch, &mut own);
        let player = matches!(self.body, Body::Player(_));
        fx.extend(own.into_iter().map(|f| match f {
            Effect::Sound { pos, packet } if player => Effect::SoundExcept {
                pos,
                packet,
                player: self.id,
            },
            f => f,
        }));
    }
}

#[cfg(test)]
#[path = "fall_tests.rs"]
mod tests;
