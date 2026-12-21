// Effects that act when the one who has them leaves the world.

use crate::game::{Game, GameEntity};
use crate::survival;
use crate::wind::{Burst, BurstSpec};
use magnetite_block::redstone::face_sturdy;
use magnetite_block::{Dir, flags};
use magnetite_command::rules::id as rule;
use magnetite_data::registries::MOB_EFFECT;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::entity_events::{EffectCause, Who, cause, may_clear};
use magnetite_entity::{
    Aabb, ExplosionInteraction, Gone, Vec3, entity_rng, lend, new_mob, sound_id,
};
use magnetite_protocol::types::{Particle, ParticleOptions};

const SLIMES: usize = 2;
const SLIME_SIZE: i32 = 2;
const COBWEB_TRIES: usize = 15;
const COBWEBS_WOVEN: i32 = 3018;

fn effects_of(e: &GameEntity) -> Vec<i32> {
    match e.player() {
        Some(p) => p.survival.effects.iter().map(|f| f.effect).collect(),
        None => e.mob_effects.iter().map(|f| f.effect).collect(),
    }
}

// Where the body was.
struct Remains {
    id: i32,
    pos: Vec3,
    area: Aabb,
    player: bool,
}

/// True when this removal kills a mob.
pub(crate) fn kills(e: &GameEntity, why: Gone) -> bool {
    why == Gone::Death || why == Gone::Explode && e.mob().is_some()
}

impl Game {
    /// Ends the effects of an entity that leaves the world. A killed one sets them off first.
    pub(crate) fn last_effects(&mut self, id: i32, killed: bool) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let list = effects_of(e);
        if list.is_empty() {
            return;
        }
        let at = Remains {
            id,
            pos: e.pos,
            area: e.bbox(),
            player: e.is_player(),
        };
        for effect in list.into_iter().filter(|_| killed) {
            match MOB_EFFECT.name(effect as u32).unwrap_or("") {
                "minecraft:oozing" => self.ooze(&at),
                "minecraft:weaving" => self.weave(&at),
                "minecraft:wind_charged" => self.last_gust(&at),
                _ => {}
            }
        }
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let why = EffectCause::of(cause::DEATH);
        if e.is_player() {
            survival::effects::clear_effects(e, why);
            return;
        }
        // The entity still counts as valid while plugins hear about it.
        let removed = std::mem::take(&mut e.removed);
        let list = std::mem::take(&mut e.mob_effects);
        let who = Who::of(e);
        lend(e, || list.iter().for_each(|f| _ = may_clear(who, f, why)));
        e.removed = removed;
    }

    // Slimes as long as the place is not crammed.
    fn ooze(&mut self, at: &Remains) {
        let limit = self.world.cmd.rules.int(rule::MAX_ENTITY_CRAMMING);
        let mut count = SLIMES;
        if limit > 0 {
            let area = at.area.inflate(2.0, 2.0, 2.0);
            let near = self
                .ids_in(&area)
                .into_iter()
                .filter(|&id| id != at.id)
                .filter_map(|id| self.ent(id))
                .filter(|e| e.kind.name == "minecraft:slime" && e.bbox().intersects(&area))
                .count();
            count = count.min((limit as usize).saturating_sub(near));
        }
        let Some(kind) = magnetite_data::entities::by_name("minecraft:slime") else {
            return;
        };
        for _ in 0..count {
            let spot = at.pos + Vec3::new(0.0, 0.5, 0.0);
            let Some(mut slime) = new_mob(0, kind, spot, entity_rng()) else {
                return;
            };
            slime.set_cube_size(SLIME_SIZE);
            slime.yaw = slime.rng.next_float() * 360.0;
            slime.birth.reason = SpawnReason::PotionEffect;
            self.add_entity(magnetite_entity::spawned(slime));
        }
    }

    // Cobwebs on free ground close by.
    fn weave(&mut self, at: &Remains) {
        if !at.player && !self.world.cmd.rules.bool(rule::MOB_GRIEFING) {
            return;
        }
        let mut rng = entity_rng();
        let wanted = 2 + rng.next_int(2) as usize;
        let [x, y, z] = magnetite_entity::gameevent::containing(at.pos.to_array());
        let mut spots: Vec<[i32; 3]> = Vec::new();
        for _ in 0..COBWEB_TRIES {
            let mut near = |c: i32| c - 1 + rng.next_int(3);
            let p = [near(x), near(y), near(z)];
            let free = magnetite_block::state::is_replaceable(self.bs(p))
                && self.with_level(|l| face_sturdy(l, [p[0], p[1] - 1, p[2]], Dir::Up));
            if free && !spots.contains(&p) {
                spots.push(p);
                if spots.len() >= wanted {
                    break;
                }
            }
        }
        let web = magnetite_block::state::default_of("minecraft:cobweb");
        for p in spots {
            if self.grief_cancelled(at.id, p, web) {
                continue;
            }
            self.with_level(|l| {
                magnetite_block::set_block(l, p, web, flags::ALL);
            });
            self.entity_level_event(COBWEBS_WOVEN, p, 0);
        }
    }

    // A gust of wind out of the body.
    fn last_gust(&mut self, at: &Remains) {
        let particle = |name| Some(Particle::named(name, ParticleOptions::None));
        let immune = magnetite_data::network::tags()
            .get("minecraft:block")
            .and_then(|t| t.get("minecraft:blocks_wind_charge_explosions"))
            .map(|v| v.iter().map(|&i| i as u32).collect());
        let radius = 3.0 + entity_rng().next_float() * 2.0;
        let middle = (at.area.max.y - at.area.min.y) / 2.0;
        self.wind_burst(Burst {
            pos: at.pos + Vec3::new(0.0, middle, 0.0),
            source: at.id,
            owner: None,
            breeze: false,
            size: None,
            custom: Some(BurstSpec {
                radius,
                knockback: None,
                sound: sound_id("minecraft:entity.breeze.wind_burst").unwrap_or(0),
                small: particle("gust_emitter_small"),
                large: particle("gust_emitter_large"),
                blocks: Vec::new(),
                damage: None,
                immune: Some(immune.unwrap_or_default()),
                interaction: ExplosionInteraction::Trigger,
                fire: false,
            }),
        });
    }
}

#[cfg(test)]
#[path = "last_effects_tests.rs"]
mod tests;
