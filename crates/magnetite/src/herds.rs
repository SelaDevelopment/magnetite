// Caravans, schools and parrots on the shoulders of players.

use crate::combat::{Guard, answered_hit, flying, push_back};
use crate::game::{Game, GameEntity};
use crate::plugin_player::set_shoulder;
use magnetite_command::GameMode;
use magnetite_entity::birth::{Birth, SpawnReason};
use magnetite_entity::entity_hooks::Push;
use magnetite_entity::mob::herd::{HerdOp, Links, caravans, most_in_school};
use magnetite_entity::nbt::{entity_from_nbt, entity_state_nbt};
use magnetite_entity::{DamageSource, Effect, GameOp, Gone, Vec3, spawned};
use magnetite_nbt::{Compound, Tag};

/// Ticks a parrot stays on a shoulder at least.
const PERCH_TICKS: u64 = 20;
/// How far above the feet a parrot leaves a shoulder.
pub(crate) const SHOULDER: f64 = 0.699999988079071;
/// Fall from which parrots leave a shoulder.
const SCARY_FALL: f64 = 0.5;

/// True for a player who stands firm enough for a parrot.
pub(crate) fn may_carry(e: &GameEntity) -> bool {
    let Some(p) = e.player() else {
        return false;
    };
    p.game_mode != GameMode::Spectator && !flying(e) && !e.in_water && !p.survival.in_powder
}

// A shoulder nobody sits on.
fn free_shoulder(e: &GameEntity) -> Option<usize> {
    let p = e.player()?;
    if !e.is_alive() || e.vehicle.is_some() || !e.on_ground || !may_carry(e) {
        return None;
    }
    let free = |s: &Option<Compound>| s.as_ref().is_none_or(|c| c.is_empty());
    p.plugin.shoulders.iter().position(free)
}

/// Parrots leave a player who falls, flies, sleeps or gets wet.
pub(crate) fn unsettle(e: &GameEntity, fx: &mut Vec<Effect>) {
    let Some(p) = e.player() else {
        return;
    };
    let calm = e.fall_distance <= SCARY_FALL && may_carry(e) && p.survival.sleeping.is_none();
    if !calm {
        scare(e, fx);
    }
}

/// Parrots fly off the shoulders of a player.
pub(crate) fn scare(e: &GameEntity, fx: &mut Vec<Effect>) {
    let carries = e
        .player()
        .is_some_and(|p| p.plugin.shoulders.iter().any(Option::is_some));
    if carries {
        fx.push(Effect::Game(GameOp::Herd(HerdOp::FlyOff(e.id))));
    }
}

impl Game {
    /// Does what animals do to one another.
    pub(crate) fn herd(&mut self, op: HerdOp) {
        match op {
            HerdOp::Startle(panda) => {
                if let Some(e) = self.entities.get_mut(panda) {
                    e.panda_startle();
                }
            }
            HerdOp::Perch { parrot, owner } => self.perch(parrot, owner),
            HerdOp::FlyOff(player) => self.fly_off(player),
            HerdOp::Join { mob, leader } => self.join_herd(mob, leader),
            HerdOp::Leave(mob) => self.leave_herd(mob),
            HerdOp::Ram {
                goat,
                victim,
                damage,
                power,
                yaw,
            } => self.rammed(goat, victim, damage, f64::from(power), yaw),
            HerdOp::Charge {
                by,
                victim,
                damage,
                power,
                yaw,
            } => self.charged(by, victim, damage, f64::from(power), yaw),
        }
    }

    // A goat hurts whom it runs into and pushes it away.
    fn rammed(&mut self, goat: i32, victim: i32, damage: f32, power: f64, yaw: f32) {
        let Some(at) = self.ent(goat).map(|g| g.pos) else {
            return;
        };
        let tick = self.tick;
        let src = DamageSource::mob_attack_of("minecraft:mob_attack_no_aggro", goat, at);
        let Some(t) = self.ent(victim) else {
            return;
        };
        let guard = Guard::raised(t, tick);
        let blocked = guard.is_some_and(|g| !g.shares(t, &src).is_empty());
        answered_hit(self, victim, src, damage);
        if let Some(t) = self.entities.get_mut(victim) {
            let power = if blocked { power * 0.5 } else { power };
            push_back(t, power, yaw, Push::new(Some(goat), "ENTITY_ATTACK"));
        }
    }

    // A nautilus hurts whom it runs into and pushes it along.
    fn charged(&mut self, by: i32, victim: i32, damage: f32, power: f64, yaw: f32) {
        let Some(at) = self.ent(by).map(|e| e.pos) else {
            return;
        };
        answered_hit(self, victim, DamageSource::mob_attack(by, at), damage);
        if let Some(t) = self.entities.get_mut(victim) {
            push_back(t, power, yaw, Push::new(Some(by), "ENTITY_ATTACK"));
        }
    }

    fn living_links(&self, id: i32) -> Option<(&'static str, Links)> {
        let e = self.ent(id).filter(|e| e.is_alive())?;
        Some((e.kind.name, e.links()))
    }

    fn set_links(&mut self, id: i32, links: Links) {
        if let Some(e) = self.entities.get_mut(id) {
            e.set_links(links);
        }
    }

    /// An animal goes after another one unless the line behind it is full.
    pub(crate) fn join_herd(&mut self, mob: i32, leader: i32) {
        let pair = self.living_links(mob).zip(self.living_links(leader));
        let Some(((kind, mut mine), (_, mut theirs))) = pair else {
            return;
        };
        let alive = |id: Option<i32>| id.is_some_and(|id| self.living_links(id).is_some());
        if mob == leader || alive(mine.ahead) {
            return;
        }
        if caravans(kind) {
            if alive(theirs.behind) {
                return;
            }
            theirs.behind = Some(mob);
        } else {
            if mine.size > 1 || theirs.size >= most_in_school(kind) {
                return;
            }
            theirs.size += 1;
        }
        mine.ahead = Some(leader);
        self.set_links(mob, mine);
        self.set_links(leader, theirs);
    }

    /// An animal no longer goes after its leader.
    pub(crate) fn leave_herd(&mut self, mob: i32) {
        let Some(mut mine) = self.ent(mob).map(GameEntity::links) else {
            return;
        };
        let Some(leader) = mine.ahead.take() else {
            return;
        };
        self.set_links(mob, mine);
        if let Some((kind, mut theirs)) = self.living_links(leader) {
            if caravans(kind) {
                theirs.behind = None;
            } else {
                theirs.size = (theirs.size - 1).max(1);
            }
            self.set_links(leader, theirs);
        }
    }

    // The parrot leaves the world and lives on in the data of its owner.
    fn perch(&mut self, parrot: i32, owner: i32) {
        let Some(side) = self.ent(owner).and_then(free_shoulder) else {
            return;
        };
        let Some(p) = self.ent(parrot).filter(|p| p.is_alive() && !p.removed) else {
            return;
        };
        let mut tag = entity_state_nbt(p);
        tag.insert("id".into(), Tag::String(p.kind.name.into()));
        let tick = self.tick;
        if let Some(e) = self.entities.get_mut(owner) {
            set_shoulder(e, side, Some(tag));
            if let Some(p) = e.player_mut() {
                p.plugin.perched = tick;
            }
        }
        self.remove_entity(parrot, Gone::Pickup);
    }

    /// Puts the parrots on the shoulders of a player back into the world.
    pub(crate) fn fly_off(&mut self, player: i32) {
        let Some(e) = self.ent(player) else {
            return;
        };
        let Some(p) = e.player().map(|p| &p.plugin) else {
            return;
        };
        if p.perched + PERCH_TICKS >= self.tick {
            return;
        }
        let (at, uuid) = (e.pos + Vec3::new(0.0, SHOULDER, 0.0), e.uuid);
        for (side, tag) in p.shoulders.clone().into_iter().enumerate() {
            let Some(tag) = tag else {
                continue;
            };
            // A parrot that a listener keeps out stays where it is.
            if self.release(&tag, at, player, uuid)
                && let Some(e) = self.entities.get_mut(player)
            {
                set_shoulder(e, side, None);
            }
        }
    }

    fn release(&mut self, tag: &Compound, at: Vec3, owner: i32, uuid: uuid::Uuid) -> bool {
        let kind = tag.get("id").and_then(Tag::as_str).unwrap_or("");
        let id = self.entities.reserve_for(kind);
        let Some(e) = entity_from_nbt(kind, at, tag, id) else {
            return true;
        };
        let mut e: GameEntity = spawned(e);
        e.birth = Birth {
            reason: SpawnReason::ShoulderEntity,
            ..Birth::default()
        };
        if let Some(m) = e.mob_mut() {
            m.x.owner = Some(owner);
            e.set_owner_uuid(uuid);
        }
        self.add_entity(e);
        self.entities.get(id).is_some()
    }
}

#[cfg(test)]
#[path = "herds_tests.rs"]
mod tests;
