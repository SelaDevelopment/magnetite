// The entity relations of execute on, read from the live entity state.

use crate::game::{Game, GameEntity};
use magnetite_command::GameMode;
use magnetite_entity::{Body, Ext, ThingKind};
use magnetite_nbt::{Compound, Tag};
use uuid::Uuid;

/// The interaction entity type, whose last attack and use are player actions.
const INTERACTION: &str = "minecraft:interaction";

/// Ticks a hit keeps its attacker, like the vanilla last hurt by mob memory.
const ATTACKER_TICKS: u64 = 100;

/// Types that are vanilla OwnableEntity, whose owner is a tamer or a summoner.
const OWNABLE: &[&str] = &[
    "wolf",
    "cat",
    "parrot",
    "nautilus",
    "zombie_nautilus",
    "horse",
    "donkey",
    "mule",
    "llama",
    "trader_llama",
    "skeleton_horse",
    "zombie_horse",
    "camel",
    "camel_husk",
    "vex",
];

/// Riders that never steer, the non_controlling_rider tag.
fn steers(e: &GameEntity) -> bool {
    !magnetite_command::cond::in_tag(
        "entity_type",
        "minecraft:non_controlling_rider",
        e.kind.name,
    )
}

fn short(e: &GameEntity) -> &str {
    e.kind
        .name
        .strip_prefix("minecraft:")
        .unwrap_or(e.kind.name)
}

fn is_living(e: &GameEntity) -> bool {
    matches!(e.body, Body::Player(_) | Body::Mob(_))
}

impl Game {
    /// Entities related to an entity for execute on, empty when there are none.
    pub(crate) fn cmd_relation(&self, id: i32, rel: &str) -> Vec<i32> {
        let Some(e) = self.ent(id) else {
            return Vec::new();
        };
        let present = |o: &i32| self.ent(*o).is_some_and(|x| !x.removed);
        let one = |o: Option<i32>| o.filter(present).into_iter().collect();
        match rel {
            "owner" => one(self.owner_of(e)),
            "leasher" => one(e.leash.filter(|_| leashable(e))),
            "target" => one(self.target_of(e)),
            "attacker" => one(self.attacker_of(e)),
            "vehicle" => one(e.vehicle),
            "controller" => one(self.controller_of(e)),
            "origin" => one(self.origin_of(e)),
            "passengers" => e.passengers.iter().copied().filter(present).collect(),
            _ => Vec::new(),
        }
    }

    // OwnableEntity.getOwner, the tamer of a pet or mount or the evoker of a vex.
    fn owner_of(&self, e: &GameEntity) -> Option<i32> {
        let m = e.mob()?;
        OWNABLE.contains(&short(e)).then_some(m.x.owner)?
    }

    // Mob.getTarget, which hides creative and spectator players, or the last player using an interaction.
    fn target_of(&self, e: &GameEntity) -> Option<i32> {
        if e.kind.name == INTERACTION {
            return self.action_player(e, "interaction");
        }
        let t = e.mob()?.x.target?;
        let te = self.ent(t)?;
        if !te.is_alive() {
            return None;
        }
        let hidden = te
            .player()
            .is_some_and(|p| matches!(p.game_mode, GameMode::Creative | GameMode::Spectator));
        (!hidden && te.kind.name != "minecraft:ghast").then_some(t)
    }

    // LivingEntity.getLastAttacker, kept for a hundred ticks while the attacker lives.
    fn attacker_of(&self, e: &GameEntity) -> Option<i32> {
        if e.kind.name == INTERACTION {
            return self.action_player(e, "attack");
        }
        let now = self.tick;
        let (id, at) = match &e.body {
            Body::Mob(m) => m.last_hurt_by?,
            Body::Player(p) => p.survival.combat.iter().rev().find_map(|c| {
                let a = c.src.attacker?;
                (!c.src.is("minecraft:no_anger") && self.ent(a).is_some_and(is_living))
                    .then_some((a, c.tick))
            })?,
            _ => return None,
        };
        let a = self.ent(id)?;
        (now.saturating_sub(at) <= ATTACKER_TICKS && a.is_alive() && is_living(a)).then_some(id)
    }

    // Entity.getControllingPassenger with the boat and mob rules.
    fn controller_of(&self, e: &GameEntity) -> Option<i32> {
        let first = *e.passengers.first()?;
        let f = self.ent(first)?;
        match &e.body {
            Body::Thing(_) if matches!(e.ext(), Some(Ext::Boat(_))) => {
                f.is_player().then_some(first)
            }
            // Magnetite keeps no saddle or harness, so players never steer a mount.
            Body::Mob(m) => (!m.x.no_ai && f.mob().is_some() && steers(f)).then_some(first),
            _ => None,
        }
    }

    // TraceableEntity.getOwner, the shooter, thrower or igniter.
    fn origin_of(&self, e: &GameEntity) -> Option<i32> {
        match &e.body {
            Body::Item(i) => {
                let u = i.thrower?;
                self.views
                    .iter()
                    .find(|(_, v)| v.link.uuid() == u)
                    .map(|(id, _)| *id)
            }
            Body::Thing(t) => {
                let traced = match &t.kind {
                    ThingKind::Arrow { .. }
                    | ThingKind::Tnt { .. }
                    | ThingKind::Thrown(_)
                    | ThingKind::Fireball { .. }
                    | ThingKind::Bobber(_) => true,
                    ThingKind::Ext(x) => {
                        matches!(**x, Ext::Potion(_) | Ext::Cloud(_) | Ext::Firework(_))
                    }
                    ThingKind::Static => e.kind.name == "minecraft:area_effect_cloud",
                    _ => false,
                };
                traced.then_some(t.owner)?
            }
            Body::Mob(m) if short(e) == "vex" => m.x.owner,
            _ => None,
        }
    }
}

impl Game {
    // The online player of a saved interaction action, like Level.getPlayerByUUID.
    fn action_player(&self, e: &GameEntity, key: &str) -> Option<i32> {
        let action = e.nbt_rest.as_ref()?.get(key)?.as_compound()?;
        let u = match action.get("player")? {
            Tag::IntArray(a) if a.len() == 4 => {
                let n = a.iter().fold(0u128, |n, &v| n << 32 | u128::from(v as u32));
                Uuid::from_u128(n)
            }
            _ => return None,
        };
        self.views
            .iter()
            .find(|(_, v)| v.link.uuid() == u)
            .map(|(id, _)| *id)
    }
}

/// Whether a player used an interaction entity inside the lease of the player.
pub(crate) fn interaction_in_lease(
    lease: &magnetite_lattice::TileLease<'_>,
    shared: &crate::game::Shared<'_>,
    target: i32,
) -> bool {
    let Some(s) = shared.entities.published(target).map(|p| p.read()) else {
        return false;
    };
    magnetite_data::entities::by_name(INTERACTION).is_some_and(|k| k.id == s.kind)
        && lease.covers(magnetite_world::ChunkPos::new(s.chunk_x, s.chunk_z))
}

/// Records a player attacking or using an interaction entity, like Interaction.PlayerAction.
pub(crate) fn note_interaction(e: &mut GameEntity, key: &str, player: Uuid, time: i64) {
    if e.kind.name != INTERACTION {
        return;
    }
    let n = player.as_u128();
    let ints = (0..4).map(|i| (n >> (96 - 32 * i)) as u32 as i32).collect();
    let mut c = Compound::new();
    c.insert("player".into(), Tag::IntArray(ints));
    c.insert("timestamp".into(), Tag::Long(time));
    e.nbt_rest
        .get_or_insert_with(Default::default)
        .insert(key.into(), Tag::Compound(c));
}

// Leashable entities, every mob and every boat.
fn leashable(e: &GameEntity) -> bool {
    match &e.body {
        Body::Mob(_) => true,
        Body::Thing(_) => matches!(e.ext(), Some(Ext::Boat(_))),
        _ => false,
    }
}
