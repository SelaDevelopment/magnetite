// Ender dragons and what their body does to the world.

use crate::end_fight::FightDragon;
use crate::explosion::Reader;
use crate::game::{Game, GameEntity};
use crate::host::GameHost;
use magnetite_block::flags;
use magnetite_command::rules::id as rule;
use magnetite_entity::entity_events::{Burner, Who, combust};
use magnetite_entity::entity_hooks::{self, Push};
use magnetite_entity::mob::{
    DragonTouch, DragonView, PART_KIND, PARTS, Prey, block_in, part_box, part_size,
};
use magnetite_entity::{
    Aabb, DamageSource, Explosion, ExplosionInteraction, Gone, NearEntity, Vec3, mth,
};
use magnetite_protocol::packets::play::LevelEvent;
use magnetite_protocol::types::BlockPos;
use uuid::Uuid;

/// The level event of blocks a dragon broke.
const BLOCKS_BROKE: i32 = 2008;
const WING_DAMAGE: f32 = 5.0;
const BITE_DAMAGE: f32 = 10.0;
const CRYSTAL_DAMAGE: f32 = 10.0;
/// How far from a player a global event sounds.
const HEARD: f64 = 32.0;

// A dragon and where its body is.
struct Live {
    id: i32,
    dim: u8,
    parts: Option<[Vec3; PARTS]>,
}

/// The bodies of all ender dragons as tiles see them.
#[derive(Default)]
pub(crate) struct Dragons {
    live: Vec<Live>,
}

impl Dragons {
    /// Notes a new entity.
    pub(crate) fn added(&mut self, e: &GameEntity, host: &GameHost) {
        if e.is_dragon() && self.live.iter().all(|l| l.id != e.id) {
            self.live.push(Live {
                id: e.id,
                dim: e.dim,
                parts: None,
            });
            host.dragon_ids.lock().push(e.id);
        }
    }

    /// The dragon and the part an id stands for. Other ids come back as they are.
    pub(crate) fn owner(&self, id: i32) -> (i32, Option<u8>) {
        owner_in(self.live.iter().map(|l| l.id), id)
    }

    /// The box of a part.
    pub(crate) fn part(&self, id: i32) -> Option<Aabb> {
        let (dragon, part) = self.owner(id);
        let part = usize::from(part?);
        let live = self.live.iter().find(|l| l.id == dragon)?;
        Some(part_box(part, live.parts.as_ref()?[part]))
    }

    /// A part as an area query finds it.
    pub(crate) fn near(&self, id: i32) -> Option<NearEntity> {
        let (dragon, part) = self.owner(id);
        let part = usize::from(part?);
        let live = self.live.iter().find(|l| l.id == dragon)?;
        Some(near_part(live.id, part, live.parts.as_ref()?[part]))
    }

    /// Parts in a world that touch an area.
    pub(crate) fn touching(&self, dim: u8, area: &Aabb, out: &mut Vec<NearEntity>) {
        for l in self.live.iter().filter(|l| l.dim == dim) {
            let parts = l.parts.iter().flatten().enumerate();
            out.extend(
                parts
                    .filter(|(i, at)| part_box(*i, **at).intersects(area))
                    .map(|(i, at)| near_part(l.id, i, *at)),
            );
        }
    }
}

fn owner_in(mut dragons: impl Iterator<Item = i32>, id: i32) -> (i32, Option<u8>) {
    let part = |dragon: &i32| (1..=PARTS as i32).contains(&(id - dragon));
    match dragons.find(part) {
        Some(dragon) => (dragon, Some((id - dragon - 1) as u8)),
        None => (id, None),
    }
}

impl GameHost {
    /// The dragon an id is a part of.
    pub(crate) fn dragon_of(&self, id: i32) -> Option<i32> {
        let (dragon, part) = owner_in(self.dragon_ids.lock().iter().copied(), id);
        part.map(|_| dragon)
    }
}

fn near_part(dragon: i32, part: usize, pos: Vec3) -> NearEntity {
    NearEntity {
        id: dragon + 1 + part as i32,
        kind: PART_KIND,
        size: part_size(part),
        pos,
        alive: true,
        attackable: true,
        is_player: false,
        love: false,
        adult: true,
    }
}

// Creative and spectator players feel nothing of a dragon.
fn feels(e: &GameEntity) -> bool {
    crate::combat::is_living(e)
        && !e
            .player()
            .is_some_and(|p| p.creative || crate::survival::is_spectator(e))
}

// When a living entity hurt this one last.
fn hurt_at(e: &GameEntity) -> Option<u64> {
    if let Some(p) = e.player() {
        let hits = p.survival.combat.iter().rev();
        return hits.filter(|c| c.causer().is_some()).map(|c| c.tick).next();
    }
    e.mob()?.last_hurt_by.map(|h| h.1)
}

impl Game {
    /// Flies the dragons of the active world that ticked.
    pub(crate) fn dragons_tick(&mut self) {
        if self.dragons.live.is_empty() {
            return;
        }
        let entities = &mut self.entities;
        self.dragons.live.retain_mut(|l| {
            let e = entities.get_mut(l.id).filter(|e| !e.removed);
            if let Some(e) = &e {
                l.dim = e.dim;
            }
            e.is_some()
        });
        let ids = self.dragons.live.iter().map(|l| l.id).collect();
        *self.host.dragon_ids.lock() = ids;
        let here = self.dragons.live.iter().filter(|l| {
            l.dim == self.dims.active && self.ent(l.id).is_some_and(|e| e.last_tick == self.tick)
        });
        for id in here.map(|l| l.id).collect::<Vec<_>>() {
            self.dragon_tick(id);
        }
    }

    // Players of the world as a dragon sees them.
    fn preys(&self, dragon: &GameEntity) -> Vec<Prey> {
        let teams = Some(&self.world.cmd.scoreboard);
        self.world_views()
            .filter_map(|(id, _)| {
                let e = self.ent(*id).filter(|e| e.is_alive() && !e.dead)?;
                let enemy = e.player().is_some_and(|p| !p.creative)
                    && !crate::survival::is_spectator(e)
                    && !crate::combat::allied(teams, dragon, e);
                Some(Prey {
                    id: *id,
                    pos: e.pos,
                    size: e.size(),
                    enemy,
                    visible: crate::entities::player_visibility(e, dragon.kind.id),
                })
            })
            .collect()
    }

    // Runs a closure on a dragon that sees its world.
    fn with_dragon<R>(
        &mut self,
        id: i32,
        run: impl FnOnce(&mut GameEntity, &DragonView<'_, Reader<'_>>) -> R,
    ) -> Option<R> {
        let uuid = self.ent(id).filter(|e| e.is_dragon())?.uuid;
        let fight = self.fight_facts(uuid);
        // Safe because nothing ticks entities while the commit phase runs.
        let e = unsafe { self.entities.get_unchecked(id) }?;
        let players = self.preys(e);
        let is_crystal = |c: &&GameEntity| c.kind.name == "minecraft:end_crystal" && !c.removed;
        let there = e
            .dragon()
            .and_then(|d| d.crystal())
            .is_some_and(|c| self.ent(c).filter(is_crystal).is_some());
        let floor = magnetite_data::dims::y_range(self.dims.active).0;
        let view = DragonView {
            blocks: &Reader(&self.chunks),
            players: &players,
            crystals: &|area| {
                let found = self.ids_in(area).into_iter();
                found
                    .filter_map(|c| self.ent(c).filter(is_crystal))
                    .map(|c| (c.id, c.pos))
                    .collect()
            },
            crystal_there: there,
            fight,
            height: &|x, z, leaves| {
                let map = if leaves {
                    "motion_blocking"
                } else {
                    "motion_blocking_no_leaves"
                };
                self.cmd_height(map, x, z).unwrap_or(floor)
            },
        };
        Some(run(e, &view))
    }

    fn dragon_tick(&mut self, id: i32) {
        let mut fx = Vec::new();
        let touch = self.with_dragon(id, |e, view| e.dragon_step(view, &mut fx));
        self.apply_effects(fx);
        self.snuff_clouds(id);
        if let Some(Some(t)) = touch {
            self.dragon_touches(id, &t);
        }
        self.dragon_moved(id);
    }

    // Lets the tiles see the dragon where it is now.
    fn dragon_moved(&mut self, id: i32) {
        self.rehome(id);
        let Some(e) = self.ent(id) else {
            return;
        };
        if let Some(p) = self.entities.published(id) {
            p.publish(&e.pub_state());
        }
        let parts = e.dragon().and_then(|d| d.parts().copied());
        if let Some(l) = self.dragons.live.iter_mut().find(|l| l.id == id) {
            l.parts = parts;
        }
    }

    // Removes the breath of flames that ended.
    fn snuff_clouds(&mut self, id: i32) {
        let gone = self
            .entities
            .get_mut(id)
            .and_then(|e| e.dragon_mut())
            .map(|d| d.take_snuffed())
            .unwrap_or_default();
        for uuid in gone {
            let cloud = |id: &i32| self.ent(*id).is_some_and(|e| e.uuid == uuid && !e.removed);
            if let Some(cloud) = self.entities.ids().into_iter().find(cloud) {
                self.remove_entity(cloud, Gone::Discard);
            }
        }
    }

    fn dragon_touches(&mut self, id: i32, t: &DragonTouch) {
        if !t.hurt {
            for wing in &t.wings {
                self.dragon_wing(id, wing, t.center);
            }
            for jaw in &t.jaws {
                for target in self.dragon_reaches(id, jaw) {
                    if self.dragon_may_hurt(id, target) {
                        crate::combat::body_hit(self, id, target, BITE_DAMAGE);
                    }
                }
            }
        }
        let mut walled = false;
        for part in &t.walls {
            walled |= self.dragon_wall(id, part);
        }
        if let Some(d) = self.entities.get_mut(id).and_then(|e| e.dragon_mut()) {
            d.in_wall = walled;
        }
    }

    // Living entities around a part of the dragon.
    fn dragon_reaches(&self, id: i32, area: &Aabb) -> Vec<i32> {
        let mut ids = self.ids_in(area);
        ids.retain(|&t| t != id && self.ent(t).is_some_and(feels));
        ids
    }

    fn dragon_may_hurt(&self, id: i32, target: i32) -> bool {
        let pair = self.ent(id).zip(self.ent(target));
        pair.is_some_and(|(a, b)| crate::combat::teams_allow(&self.world.cmd.scoreboard, a, b))
    }

    // Throws everything under a wing around.
    fn dragon_wing(&mut self, id: i32, area: &Aabb, center: Vec3) {
        for target in self.dragon_reaches(id, area) {
            let sits = self
                .ent(id)
                .and_then(|e| e.dragon())
                .is_none_or(|d| d.phase().sits());
            let tick = self.tick;
            let Some(e) = self.entities.get_mut(target) else {
                continue;
            };
            let (x, z) = (e.pos.x - center.x, e.pos.z - center.z);
            let far = (x * x + z * z).max(0.1);
            let add = Vec3::new(x / far * 4.0, 0.20000000298023224, z / far * 4.0);
            let why = Push::new(Some(id), "PUSH");
            if let Some(add) = entity_hooks::push(e, why, add.length(), add) {
                e.vel = e.vel + add;
                e.needs_sync = true;
            }
            let rested = hurt_at(e).unwrap_or(0) + 2 < tick;
            if !sits && rested && self.dragon_may_hurt(id, target) {
                crate::combat::body_hit(self, id, target, WING_DAMAGE);
            }
        }
    }

    // Breaks the blocks in a part. True when some of them hold.
    fn dragon_wall(&mut self, id: i32, part: &Aabb) -> bool {
        use magnetite_block::ticking::in_tag;
        let grief = self.world_info().rules.is_none_or(|r| r.mob_griefing);
        let lo = [part.min.x, part.min.y, part.min.z].map(mth::floor);
        let hi = [part.max.x, part.max.y, part.max.z].map(mth::floor);
        let (mut walled, mut broken) = (false, Vec::new());
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    let state = self.bs([x, y, z]);
                    if magnetite_data::blocks::is_air_state(state)
                        || in_tag(state, "minecraft:dragon_transparent")
                    {
                        continue;
                    }
                    if grief && !in_tag(state, "minecraft:dragon_immune") {
                        broken.push([x, y, z]);
                    } else {
                        walled = true;
                    }
                }
            }
        }
        if !broken.is_empty() && self.dragon_breaks(id, broken) {
            let at = self
                .entities
                .get_mut(id)
                .map(|e| block_in(&mut e.rng, part));
            if let Some(at) = at {
                self.entity_level_event(BLOCKS_BROKE, at, 0);
            }
        }
        walled
    }

    // Removes blocks a dragon flew into. False when plugins keep them.
    fn dragon_breaks(&mut self, id: i32, mut blocks: Vec<[i32; 3]>) -> bool {
        let Some(pos) = self.ent(id).map(|e| e.pos) else {
            return false;
        };
        let blast = Explosion {
            pos,
            power: 0.0,
            fire: false,
            breaks_blocks: true,
            source: Some(id),
            direct: None,
            by_player: false,
            damage_kind: DamageSource::kind_of("minecraft:explosion"),
            interaction: ExplosionInteraction::Mob,
            block: None,
        };
        // The blocks drop nothing unless a plugin wants it.
        let mut keep = 0.0;
        let result = crate::explosion::outcome::DESTROY;
        if let Some(v) = self.explode_event(&blast, &blocks, keep, result) {
            if v.cancelled() {
                return false;
            }
            if let Some((chance, kept)) = crate::explosion::event_answer(&v) {
                (keep, blocks) = (chance, kept);
            }
        }
        if keep > 0.0 {
            self.blow_blocks(&blast, &blocks, keep, true);
            return true;
        }
        self.with_level(|level| {
            for p in blocks {
                let state = magnetite_block::Level::block(level, p);
                let left = crate::bosses::fluid_left(state);
                magnetite_block::set_block(level, p, left, flags::ALL);
            }
        });
        true
    }

    /// An end crystal broke. The dragon of the fight feels it.
    pub(crate) fn crystal_broke(
        &mut self,
        (crystal, uuid): (i32, Uuid),
        pos: Vec3,
        src: &DamageSource,
    ) {
        let Some(uuid) = self.crystal_lost(uuid) else {
            return;
        };
        let Some(id) = self.dragon_by_uuid(uuid) else {
            return;
        };
        let at = Vec3::from_array(pos.to_array().map(|v| f64::from(mth::floor(v))));
        let peace = crate::survival::rules::difficulty() == 0;
        let breaker = src.attacker.filter(|_| src.by_player);
        let by = self.with_dragon(id, |e, view| {
            let by = match breaker {
                Some(p) => view.players.iter().find(|v| v.id == p),
                None => view
                    .players
                    .iter()
                    .filter(|v| v.enemy && !peace)
                    .min_by(|a, b| a.pos.distance_sqr(at).total_cmp(&b.pos.distance_sqr(at))),
            };
            (by.copied(), e.dragon().and_then(|d| d.crystal()))
        });
        let Some((by, healer)) = by else {
            return;
        };
        if healer == Some(crystal) {
            let kind = match by {
                Some(_) => "minecraft:player_explosion",
                None => "minecraft:explosion",
            };
            let kind = DamageSource::kind_of(kind);
            let mut blast = DamageSource::explosion(kind, by.map(|p| p.id), by.is_some(), pos);
            blast.direct = Some(crystal);
            blast.note.part = Some(0);
            self.hurt_entity(id, blast, CRYSTAL_DAMAGE);
        }
        self.with_dragon(id, |e, view| e.crystal_broke(view, by.as_ref()));
    }

    /// Lights a projectile that hit a sitting dragon.
    pub(crate) fn singe(&mut self, id: i32) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        if let Some(secs) = combust(Who::of(e), 1.0, Burner::Nothing) {
            e.set_burn(mth::floor(f64::from(secs * 20.0)));
        }
    }

    /// A level event everyone on the server hears.
    pub(crate) fn global_level_event(&mut self, event: i32, pos: Vec3) {
        let block = pos.to_array().map(mth::floor);
        if !self.world.cmd.rules.bool(rule::GLOBAL_SOUND_EVENTS) {
            self.entity_level_event(event, block, 0);
            return;
        }
        let middle = Vec3::from_array(block.map(|v| f64::from(v) + 0.5));
        for (id, v) in &self.views {
            let Some(p) = self.ent(*id) else {
                continue;
            };
            // Far players hear it from its direction.
            let at = if p.dim != self.dims.active {
                p.pos
            } else if p.pos.distance_sqr(middle) < HEARD * HEARD {
                middle
            } else {
                p.pos + (middle - p.pos).normalize() * HEARD
            };
            let [x, y, z] = at.to_array().map(mth::floor);
            v.link.send(&LevelEvent {
                kind: event,
                pos: BlockPos { x, y, z },
                data: 0,
                global: true,
            });
        }
    }

    fn dragon_by_uuid(&self, uuid: Uuid) -> Option<i32> {
        let live = self.dragons.live.iter().map(|l| l.id);
        live.into_iter().find(|id| {
            self.ent(*id)
                .is_some_and(|e| e.uuid == uuid && !e.removed && e.dim == self.dims.active)
        })
    }

    /// Facts of the fight for its own dragon.
    fn fight_facts(&mut self, uuid: Uuid) -> Option<magnetite_entity::mob::FightFacts> {
        let FightDragon { dragon, facts } = self.fight_dragon_facts()?;
        (dragon == Some(uuid)).then_some(facts)
    }
}

#[cfg(test)]
#[path = "dragons_tests.rs"]
mod tests;
