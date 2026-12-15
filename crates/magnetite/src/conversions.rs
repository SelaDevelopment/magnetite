// Mobs turning into other mobs on the game side.

use crate::game::{Game, GameEntity};
use crate::plugin_events::reason as spawn;
use magnetite_data::entity_data::mushroom_cow;
use magnetite_entity::entity_events::{self, Burner, Who};
use magnetite_entity::life_events::{self, reason};
use magnetite_entity::mob::convert::{self, Conversion};
use magnetite_entity::{DamageSource, Effect, Entity, Vec3, VehicleOp, mth, spawned};
use magnetite_protocol::types::MetaValue;
use std::convert::Infallible;
use uuid::Uuid;

/// True when a plugin stops an entity turning into a new one.
pub(crate) fn transform_cancelled(old: &GameEntity, why: &str, new: &Entity<Infallible>) -> bool {
    if !life_events::listening_transform() {
        return false;
    }
    let into = Who {
        id: -1,
        kind: new.kind.name,
        pos: new.pos.to_array(),
    };
    life_events::transform(Who::of(old), why, &[into])
}

// Transform and spawn reasons of a conversion, by their Bukkit names.
fn reasons(how: Conversion) -> (&'static str, i32) {
    match how {
        Conversion::Drowned => (reason::DROWNED, spawn::DROWNED),
        Conversion::Frozen => (reason::FROZEN, spawn::FROZEN),
        Conversion::Zombified => (reason::PIGLIN_ZOMBIFIED, spawn::PIGLIN_ZOMBIFIED),
        Conversion::Metamorphosis => (reason::METAMORPHOSIS, spawn::METAMORPHOSIS),
        Conversion::Infection { .. } => (reason::INFECTION, spawn::INFECTION),
        Conversion::Sheared => (reason::SHEARED, spawn::SHEARED),
        Conversion::Lightning { .. } => (reason::LIGHTNING, spawn::LIGHTNING),
    }
}

fn block_of(p: Vec3) -> [i32; 3] {
    [mth::floor(p.x), mth::floor(p.y), mth::floor(p.z)]
}

// The frog variant of the biome.
fn frog_variant(game: &Game, pos: Vec3) -> &'static str {
    let id = crate::world_tick::biome_at(&game.chunks, block_of(pos)).and_then(|b| {
        magnetite_data::network::registry("minecraft:worldgen/biome")?.id_of(&b.name)
    });
    let Some(id) = id else {
        return "temperate";
    };
    let tagged = |tag: &str| {
        magnetite_data::network::tags()
            .get("minecraft:worldgen/biome")
            .and_then(|t| t.get(tag))
            .is_some_and(|v| v.contains(&(id as i32)))
    };
    if tagged("minecraft:spawns_cold_variant_frogs") {
        "cold"
    } else if tagged("minecraft:spawns_warm_variant_frogs") {
        "warm"
    } else {
        "temperate"
    }
}

/// Loot table of shearing a mooshroom of this color.
pub(crate) fn mooshroom_table(e: &GameEntity) -> &'static str {
    let brown = matches!(
        e.meta.get(mushroom_cow::DATA_TYPE.index),
        Some(MetaValue::Int(1))
    );
    if brown {
        "shearing/mooshroom/brown"
    } else {
        "shearing/mooshroom/red"
    }
}

// What shearing a mooshroom drops, one item entity per item, with the puff of smoke.
fn mooshroom_drops(e: &mut GameEntity, fx: &mut Vec<Effect>) {
    let shorn = e.mob_mut().and_then(|m| m.x.equip.shorn.take());
    let drops = shorn.unwrap_or_else(|| crate::dispense_entity::loot(e, mooshroom_table(e)));
    let h = f64::from(e.size().height);
    let at = e.pos + Vec3::new(0.0, h * 0.5, 0.0);
    crate::dispense_entity::particle("minecraft:explosion", at, fx);
    for stack in drops {
        for _ in 0..stack.count {
            let mut one = stack.clone();
            one.count = 1;
            crate::dispense_entity::drop_at(e, one, h, fx);
        }
    }
}

impl Game {
    /// Turns a mob into another type, or lets lightning act on a mob that reacts to it.
    pub(crate) fn convert_mob(&mut self, id: i32, how: Conversion) {
        if self.entities.get(id).is_none_or(|e| e.removed) {
            return;
        }
        match how {
            Conversion::Infection { zombie } => self.infect(id, zombie),
            Conversion::Lightning { bolt, uuid, pos } => self.struck(id, bolt, uuid, pos),
            _ => self.convert_alive(id, how),
        }
    }

    // A conversion of a living mob by its own counters or by shears.
    fn convert_alive(&mut self, id: i32, how: Conversion) {
        let difficulty = self.world.difficulty as u8;
        let Some(pos) = self.entities.get(id).map(|e| e.pos) else {
            return;
        };
        let variant = (how == Conversion::Metamorphosis).then(|| frog_variant(self, pos));
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        if !e.is_alive() {
            return;
        }
        let Some(mut new) = e.conversion_of(how, difficulty) else {
            return;
        };
        if let Some(v) = variant {
            new.set_frog_variant(v);
        }
        let (why, spawn_reason) = reasons(how);
        if transform_cancelled(e, why, &new) {
            e.conversion_cancelled(how);
            return;
        }
        let mut fx = Vec::new();
        match how {
            // A piglin drops the item it was admiring and its inventory.
            Conversion::Zombified => {
                for item in e.piglin_gives_up() {
                    crate::dispense_entity::drop_at(e, item, 0.0, &mut fx);
                }
            }
            Conversion::Sheared => mooshroom_drops(e, &mut fx),
            _ => {}
        }
        e.conversion_sound(how, &mut fx);
        let event = convert::level_event(e.kind.name, how).filter(|_| !new.is_silent());
        let at = block_of(new.pos);
        self.apply_effects(fx);
        self.finish_conversion(id, new, spawn_reason);
        if let Some(event) = event {
            self.entity_level_event(event, at, 0);
        }
    }

    // A zombie killed a villager, which turns into a zombie villager on normal and hard.
    fn infect(&mut self, villager: i32, zombie: i32) {
        let difficulty = self.world.difficulty as u8;
        let (gear, zombie_at) = match self.entities.get_mut(zombie) {
            Some(z) => {
                let infects = difficulty == 3 || difficulty == 2 && !z.rng.next_bool();
                let at = (!z.is_silent()).then(|| block_of(z.pos));
                (Some(crate::cmd_host::killer_gear(z)), Some((infects, at)))
            }
            None => (None, None),
        };
        let (infects, at) = zombie_at.unwrap_or((difficulty == 3, None));
        let Some(v) = self.entities.get_mut(villager) else {
            return;
        };
        let how = Conversion::Infection { zombie };
        let new = infects
            .then(|| v.conversion_of(how, difficulty))
            .flatten()
            .filter(|n| !transform_cancelled(v, reason::INFECTION, n));
        let Some(new) = new else {
            let mut fx = Vec::new();
            match gear {
                Some(g) => magnetite_entity::loot::with_killer_gear(g, || v.uninfected(&mut fx)),
                None => v.uninfected(&mut fx),
            }
            self.apply_effects(fx);
            return;
        };
        self.finish_conversion(villager, new, spawn::INFECTION);
        if let Some(at) = at {
            self.entity_level_event(1026, at, 0);
        }
    }

    // Lightning struck a mob with its own thunderHit, villagers, mooshrooms, creepers.
    fn struck(&mut self, id: i32, bolt: i32, uuid: Uuid, pos: Vec3) {
        let difficulty = self.world.difficulty as u8;
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        if !e.is_alive() {
            return;
        }
        let how = Conversion::Lightning { bolt, uuid, pos };
        let mut fx = Vec::new();
        match e.kind.name {
            "minecraft:mooshroom" => e.mooshroom_struck(uuid, &mut fx),
            "minecraft:creeper" => e.charge_creeper(),
            "minecraft:pig" | "minecraft:villager" => {
                let pig = e.kind.name == "minecraft:pig";
                let Some(new) = e.conversion_of(how, difficulty) else {
                    return;
                };
                if transform_cancelled(e, reason::LIGHTNING, &new) {
                    // A stopped pig zap spares the pig and a villager takes the hit.
                    if !pig {
                        self.thunder_hit(id, bolt, pos);
                    }
                    return;
                }
                if !pig {
                    e.release_pois(&mut fx);
                }
                self.apply_effects(fx);
                self.finish_conversion(id, new, spawn::LIGHTNING);
                return;
            }
            _ => {}
        }
        self.apply_effects(fx);
    }

    // The plain thunderHit of an entity, it burns for eight seconds and takes five damage.
    fn thunder_hit(&mut self, id: i32, bolt: i32, pos: Vec3) {
        let Some(e) = self.entities.get(id) else {
            return;
        };
        let seconds = if entity_events::listening_combust() {
            let by = Who {
                id: bolt,
                kind: "minecraft:lightning_bolt",
                pos: pos.to_array(),
            };
            entity_events::combust(Who::of(e), 8.0, Burner::Entity(by))
        } else {
            Some(8.0)
        };
        let src =
            DamageSource::projectile("minecraft:lightning_bolt", None, false, pos).shown_as(bolt);
        let mut fx = vec![Effect::Hurt {
            target: id,
            src,
            amount: 5.0,
        }];
        if let Some(seconds) = seconds {
            fx.push(Effect::Ignite {
                target: id,
                seconds,
            });
        }
        self.apply_effects(fx);
    }

    /// Puts a converted mob in place of the old one. A cancelled spawn drops it.
    pub(crate) fn finish_conversion(
        &mut self,
        old: i32,
        new: Entity<Infallible>,
        spawn_reason: i32,
    ) -> Option<i32> {
        let e = self.entities.get(old)?;
        let (uuid, dim, riders, vehicle) = (e.uuid, e.dim, e.passengers.clone(), e.vehicle);
        let denied =
            crate::plugin_events::spawn(new.kind.name, new.pos.to_array(), spawn_reason, Some(dim));
        // The old mob leaves its vehicle and its riders get off.
        let mut fx: Vec<Effect> = riders
            .iter()
            .map(|&p| Effect::Vehicle(VehicleOp::Dismount { passenger: p }))
            .collect();
        if vehicle.is_some() {
            fx.push(Effect::Vehicle(VehicleOp::Dismount { passenger: old }));
        }
        self.apply_effects(fx);
        let id = if denied {
            None
        } else {
            let id = self.add_entity(spawned(new));
            self.entities.get(id).map(|_| id)
        };
        if let Some(id) = id {
            self.inherit_tags(uuid, id);
            let mut fx = Vec::new();
            if let Some(&rider) = riders.first() {
                fx.push(Effect::Vehicle(VehicleOp::Mount {
                    passenger: rider,
                    vehicle: id,
                    force: true,
                }));
            }
            if let Some(v) = vehicle {
                fx.push(Effect::Vehicle(VehicleOp::Mount {
                    passenger: id,
                    vehicle: v,
                    force: true,
                }));
            }
            self.apply_effects(fx);
        }
        self.remove_entity(old);
        id
    }

    // The new mob takes the command tags and the team of the old one.
    fn inherit_tags(&mut self, old: Uuid, new: i32) {
        let Some(to) = self.entities.get(new).map(|e| e.uuid) else {
            return;
        };
        let tags: std::collections::BTreeSet<String> =
            self.world.cmd.tags_of(&old).into_iter().collect();
        if !tags.is_empty() {
            self.world.cmd.set_tags(to, tags);
        }
        let board = &mut self.world.cmd.scoreboard;
        if let Some(team) = board.team_of(&old.to_string()).map(|t| t.name.clone()) {
            board.join_team(&to.to_string(), &team);
        }
    }
}

#[cfg(test)]
#[path = "conversions_tests.rs"]
mod tests;
