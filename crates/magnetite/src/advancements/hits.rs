// The advancement triggers of hits and kills.

use super::{Arg, DmgF, EntF, fire, listens};
use crate::game::{Game, GameEntity};
use magnetite_entity::{DamageSource, HitLanded, Vec3};

const HURT_ENTITY: &str = "minecraft:player_hurt_entity";
const HURT_PLAYER: &str = "minecraft:entity_hurt_player";

/// Whether a hit on a player counts for an advancement of either side.
pub(crate) fn hit_counts(victim: &GameEntity, src: &DamageSource) -> bool {
    src.by_player && src.attacker.is_some() || listens(victim, HURT_PLAYER)
}

/// Counts a hit on an interaction entity that never loses health.
pub(crate) fn hit_interaction(p: &mut GameEntity, hit: &GameEntity) {
    fire(p, HURT_ENTITY, || {
        let damage = DmgF {
            dealt: 1.0,
            taken: 1.0,
            ..DmgF::of(&DamageSource::named("generic"))
        };
        vec![
            ("entity", Arg::Entity(EntF::of(hit))),
            ("damage", Arg::Dmg(damage)),
        ]
    });
}

impl Game {
    /// Counts a landed hit for the player that dealt it and the player that took it.
    pub(crate) fn hit_landed(&mut self, hit: &HitLanded) {
        let damage = || {
            Arg::Dmg(DmgF {
                dealt: f64::from(hit.dealt),
                taken: f64::from(hit.taken),
                blocked: hit.blocked,
                ..DmgF::of(&hit.src)
            })
        };
        self.adv_raise(hit.victim, HURT_PLAYER, || vec![("damage", damage())]);
        if let Some(by) = hit.src.attacker.filter(|_| hit.src.by_player) {
            self.adv_raise(by, HURT_ENTITY, || {
                vec![("entity", Arg::EntId(hit.victim)), ("damage", damage())]
            });
        }
    }

    /// Counts a kill of a player or a death by somebody with the entity on the other side.
    pub(crate) fn killing_blow(
        &mut self,
        trigger: &'static str,
        (player, other): (i32, i32),
        src: &DamageSource,
    ) {
        self.adv_raise(player, trigger, || {
            vec![
                ("entity", Arg::EntId(other)),
                ("killing_blow", Arg::Dmg(DmgF::of(src))),
            ]
        });
    }

    /// Counts a death that fed a sculk catalyst for the player that hurt the mob last.
    pub(crate) fn fed_catalyst(&mut self, dead: i32) {
        let Some(m) = self.entities.get(dead).and_then(|e| e.mob()) else {
            return;
        };
        let Some((by, _)) = m.last_hurt_by else {
            return;
        };
        let last = m.last_damage.map(|d| d.0);
        let src = last.unwrap_or_else(|| {
            DamageSource::named("player_attack").caused_by(by, Vec3::ZERO, true)
        });
        self.killing_blow("minecraft:kill_mob_near_sculk_catalyst", (by, dead), &src);
    }
}
