// Game side of projectile hits on fireballs, wither skulls, small fireballs and block hooks.

use crate::game::{Game, GameEntity};
use crate::mounts::in_entity_tag;
use magnetite_block::Shot;
use magnetite_command::GameMode;
use magnetite_command::rules::id::{MOB_GRIEFING, PROJECTILES_CAN_BREAK_BLOCKS};
use magnetite_entity::{DamageSource, Effect, EffectApply, EffectSpec, GameOp, Vec3, mth};
use uuid::Uuid;

/// Seconds of wither a skull hit gives by difficulty.
pub(crate) fn wither_seconds(difficulty: u8) -> i32 {
    match difficulty {
        2 => 10,
        3 => 40,
        _ => 0,
    }
}

/// A wither skull that hit an entity.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SkullHit {
    /// Entity hit.
    pub target: i32,
    /// Skull entity id.
    pub skull: i32,
    /// Owner of the skull.
    pub owner: Option<i32>,
    /// True when a player owns the skull.
    pub by_player: bool,
    /// Skull position.
    pub pos: Vec3,
}

// Alive in the vanilla sense.
fn alive(e: &GameEntity) -> bool {
    if e.is_player() {
        !e.removed && !crate::survival::is_dead(e)
    } else {
        e.is_alive()
    }
}

/// True when a player sent back the large fireball behind a hit.
pub(crate) fn sent_back(game: &Game, src: &DamageSource) -> bool {
    let ball = src.direct.filter(|_| src.by_player);
    ball.and_then(|id| game.ent(id))
        .is_some_and(|e| e.kind.name == "minecraft:fireball")
}

impl Game {
    /// Carries out the fireball work an entity tick asked for.
    pub(crate) fn fireball_op(&mut self, op: GameOp) {
        match op {
            GameOp::Redirect {
                target,
                owner,
                owner_uuid,
                by_player,
            } => self.redirect_projectile(target, owner, owner_uuid, by_player),
            GameOp::SkullHit {
                target,
                skull,
                owner,
                by_player,
                pos,
            } => {
                let hit = SkullHit {
                    target,
                    skull,
                    owner,
                    by_player,
                    pos,
                };
                self.skull_hit(hit, crate::survival::rules::difficulty());
            }
            GameOp::Kindle { pos, by } => self.kindle(pos, Some(by)),
            _ => {}
        }
    }

    /// Turns a ghast fireball or wind charge hit along its owner's view.
    pub(crate) fn redirect_projectile(
        &mut self,
        target: i32,
        owner: Option<i32>,
        owner_uuid: Option<Uuid>,
        by_player: bool,
    ) {
        let look = owner
            .and_then(|o| self.entities.get(o))
            .filter(|o| !o.removed)
            .map(|o| mth::view_vector(o.yaw, o.pitch));
        if let Some(e) = self.entities.get_mut(target) {
            e.redirect_projectile(owner, owner_uuid, by_player, look);
        }
    }

    /// A wither skull hit an entity. A living target withers by difficulty.
    pub(crate) fn skull_hit(&mut self, hit: SkullHit, difficulty: u8) {
        let owner = hit
            .owner
            .filter(|&o| self.entities.get(o).is_some_and(|e| !e.removed));
        let living_owner =
            owner.filter(|&o| self.entities.get(o).is_some_and(|e| e.kind.is_living()));
        let flight = self.entities.get(hit.skull).map(|e| e.vel);
        let (src, amount) = match living_owner {
            Some(o) => (
                DamageSource::projectile("minecraft:wither_skull", Some(o), hit.by_player, hit.pos)
                    .dealt_by(hit.skull)
                    .flying(flight.unwrap_or_default()),
                8.0,
            ),
            None => (
                DamageSource::named("minecraft:magic").shown_as(hit.skull),
                5.0,
            ),
        };
        if !self.hurt_reporting(hit.target, src, amount) {
            return;
        }
        let target = self.entities.get(hit.target);
        let killed = !target.is_some_and(alive);
        let living = target.is_some_and(|e| e.kind.is_living());
        // The wither and its skeletons shrug off the effect.
        let immune = target.is_some_and(|e| {
            matches!(
                e.kind.name,
                "minecraft:wither" | "minecraft:wither_skeleton"
            )
        });
        match living_owner {
            Some(o) if killed => self.heal_entity(o, 5.0),
            Some(_) => crate::combat::answer(self, hit.target, &src),
            None => {}
        }
        let seconds = wither_seconds(difficulty);
        if !living || immune || seconds == 0 {
            return;
        }
        let Some(wither) = magnetite_data::registries::MOB_EFFECT.id("wither") else {
            return;
        };
        self.apply_effects(vec![Effect::MobEffect(EffectApply {
            target: hit.target,
            spec: EffectSpec {
                effect: wither as i32,
                amplifier: 1,
                duration: 20 * seconds,
                ambient: false,
                visible: true,
                icon: true,
                hidden: None,
            },
            scale: 1.0,
            source: owner.or(Some(hit.skull)),
            origin: Some(hit.skull),
            cause: magnetite_entity::entity_events::cause::ATTACK,
        })]);
    }

    // Hurts an entity and tells whether the hit landed.
    fn hurt_reporting(&mut self, target: i32, src: DamageSource, amount: f32) -> bool {
        if !self.entities.get(target).is_some_and(|e| e.is_player()) {
            return self.hurt_entity_hit(target, src, amount);
        }
        let scoreboard = &self.world.cmd.scoreboard;
        if !crate::combat::player_hit_allowed(scoreboard, &self.entities, target, &src) {
            return false;
        }
        let tick = self.tick;
        let (more, hurt) = crate::mobs::level_random(&self.world.cmd, |r| {
            crate::survival::damage::apply_queued_hit(
                (&mut self.entities, scoreboard),
                target,
                src,
                amount,
                tick,
                r,
            )
        });
        self.apply_effects(more);
        hurt
    }

    // Heals a living entity that still has health.
    fn heal_entity(&mut self, id: i32, amount: f32) {
        let Some(e) = self.entities.get_mut(id) else {
            return;
        };
        let wither = magnetite_entity::entity_events::regain::WITHER;
        if e.is_player() {
            crate::survival::damage::heal(e, amount, wither, false);
        } else if e.mob().is_some_and(|m| m.health > 0.0) {
            e.heal_mob(amount, wither);
        }
    }

    /// Sets fire in a still empty block.
    pub(crate) fn kindle(&mut self, pos: [i32; 3], by: Option<i32>) {
        if !magnetite_data::blocks::is_air_state(self.bs(pos)) {
            return;
        }
        let cause = magnetite_block::plugin::cause::FIREBALL;
        if crate::plugin_hooks::ignite(&mut self.entities, pos, cause, by) {
            return;
        }
        self.with_level(|lvl| {
            let fire = magnetite_block::ticking::fire_state(lvl, pos);
            magnetite_block::set_block(lvl, pos, fire, magnetite_block::flags::ALL);
        });
    }

    // Whether fire may spread around a block of the active world.
    fn fire_spreads(&self, pos: [i32; 3]) -> bool {
        let rules = &self.world.cmd.rules;
        let radius = rules.int(magnetite_command::rules::id::FIRE_SPREAD_RADIUS_AROUND_PLAYER);
        let at = Vec3::from_array(pos.map(f64::from));
        let near = |e: &crate::game::GameEntity| {
            !crate::survival::is_spectator(e) && e.pos.distance_sqr(at) < f64::from(radius).powi(2)
        };
        radius == -1
            || self
                .world_views()
                .any(|(id, _)| self.ent(*id).is_some_and(near))
    }

    /// The flash of a bolt. The first one also charges the rod below.
    pub(crate) fn lightning_fire(&mut self, bolt: i32, at: [f64; 3], first: bool, lights: bool) {
        if lights {
            self.lightning_lights(bolt, at, first);
        }
        if first {
            let below = [at[0], at[1] - 1.0e-6, at[2]].map(|c| c.floor() as i32);
            let who = magnetite_block::plugin::Who {
                id: bolt,
                kind: "minecraft:lightning_bolt",
                pos: at,
            };
            self.with_level(|level| {
                magnetite_block::redstone::lightning_rod_struck(level, below);
                magnetite_block::ticking::lightning_cleans(level, below, who);
            });
        }
    }

    // Lights the ground a bolt struck. The first flash also lights around it.
    fn lightning_lights(&mut self, bolt: i32, at: [f64; 3], first: bool) {
        use magnetite_command::Difficulty;
        // Later flashes light fires on every difficulty.
        if first && !matches!(self.world.difficulty, Difficulty::Normal | Difficulty::Hard) {
            return;
        }
        let center = at.map(|c| c.floor() as i32);
        if !self.fire_spreads(center) {
            return;
        }
        let who = self
            .entities
            .get(bolt)
            .map(|e| (bolt, [e.pos.x, e.pos.y, e.pos.z]));
        let lit = self.with_level(|lvl| {
            use magnetite_block::Level;
            let mut lit = 0;
            for i in 0..if first { 5 } else { 1 } {
                let p = if i == 0 {
                    center
                } else {
                    let dx = lvl.next_int(3) - 1;
                    let dy = lvl.next_int(3) - 1;
                    let dz = lvl.next_int(3) - 1;
                    [center[0] + dx, center[1] + dy, center[2] + dz]
                };
                if !magnetite_block::ticking::fire_can_be_placed_at(lvl, p) {
                    continue;
                }
                let by = who.map(|(id, pos)| magnetite_block::plugin::Who {
                    id,
                    kind: "minecraft:lightning_bolt",
                    pos,
                });
                let cause = magnetite_block::plugin::cause::LIGHTNING;
                if magnetite_block::plugin::ignite(p, cause, None, by) {
                    continue;
                }
                let fire = magnetite_block::ticking::fire_state(lvl, p);
                magnetite_block::set_block(lvl, p, fire, magnetite_block::flags::ALL);
                lit += 1;
            }
            lit
        });
        let bolt = self.entities.get_mut(bolt).and_then(|e| e.thing_mut());
        if let Some(t) = bolt {
            t.api.fires += lit;
        }
    }

    /// What a block hook knows of a projectile that hit the block at a position.
    pub(crate) fn block_shot<'a>(
        &mut self,
        kind: &'a str,
        owner: Option<i32>,
        projectile: i32,
        pos: [i32; 3],
    ) -> Shot<'a> {
        let burning = self
            .entities
            .get(projectile)
            .is_some_and(|e| e.projectile_burning());
        // Owner facts.
        let o = owner
            .and_then(|o| self.entities.get(o))
            .filter(|o| !o.removed)
            .map(|o| {
                let mode = o.player().map(|p| p.game_mode);
                (o.id, o.uuid, o.kind.is_living(), mode)
            });
        let may_interact = match o {
            Some((_, uuid, _, Some(_))) => self.player_may_interact(uuid, pos),
            Some(_) => self.world.cmd.rules.bool(MOB_GRIEFING),
            None => true,
        };
        // The owner may break blocks.
        let breaker = match o {
            Some((_, _, _, Some(mode))) => mode != GameMode::Adventure,
            Some(_) => self.world.cmd.rules.bool(MOB_GRIEFING),
            None => self.world.default_game_mode != GameMode::Adventure,
        };
        let may_break = breaker
            && self.world.cmd.rules.bool(PROJECTILES_CAN_BREAK_BLOCKS)
            && magnetite_data::entities::by_name(kind)
                .is_some_and(|k| in_entity_tag(k.id, "minecraft:impact_projectiles"));
        Shot {
            id: Some(projectile),
            owner: o
                .filter(|o| o.2)
                .map(|(id, uuid, _, _)| (id, uuid.as_u128())),
            burning,
            may_interact,
            adventure: matches!(o, Some((_, _, _, Some(GameMode::Adventure)))),
            may_break,
            ..Shot::of(kind)
        }
    }

    // A player may change a block outside spawn protection and inside the border.
    fn player_may_interact(&self, uuid: Uuid, pos: [i32; 3]) -> bool {
        let w = self.world_info();
        if w.outside_border(pos) {
            return false;
        }
        if w.spawn_protection <= 0 {
            return true;
        }
        let lists = self.lists.lock();
        if lists.ops.is_empty() || lists.level(uuid) > 0 {
            return true;
        }
        let d = (pos[0] - w.spawn_xz[0])
            .abs()
            .max((pos[2] - w.spawn_xz[1]).abs());
        d > w.spawn_protection
    }
}

#[cfg(test)]
#[path = "fireballs_tests.rs"]
mod tests;
