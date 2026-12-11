// Who an attack spares, like isAlliedTo with the considersEntityAsAlly overrides.

use super::attack::Arena;
use crate::game::GameEntity;
use magnetite_command::score::Scoreboard;
use magnetite_entity::{DamageSource, Store};
use magnetite_protocol::types::MetaValue;

// Scoreboard holder name of an entity, the player name or the UUID.
fn holder(e: &GameEntity) -> String {
    match e.player() {
        Some(p) => p.link.profile.name.clone(),
        None => e.uuid.to_string(),
    }
}

// Team of an entity, like getTeam.
fn team<'s>(teams: Option<&'s Scoreboard>, e: &GameEntity) -> Option<&'s str> {
    let t = teams?.team_of(&holder(e))?;
    Some(t.name.as_str())
}

// Team of an entity known only by id, a player by its remembered name.
fn team_by_id(teams: Option<&Scoreboard>, id: i32) -> Option<&str> {
    let name = crate::survival::damage::remembered_name(id)?;
    Some(teams?.team_of(&name)?.name.as_str())
}

/// True for a tamed animal, like TamableAnimal isTame.
pub(crate) fn is_tame(e: &GameEntity) -> bool {
    if !magnetite_entity::mob::nbt::is_tamable(e.kind.name) {
        return false;
    }
    let idx = magnetite_data::entity_data::tamable_animal::DATA_FLAGS_ID.index;
    matches!(e.meta.get(idx), Some(MetaValue::Byte(b)) if b & 4 != 0)
}

/// True when a tamed animal belongs to an entity, like isOwnedBy.
pub(crate) fn owned_by(e: &GameEntity, owner: &GameEntity) -> bool {
    e.mob().and_then(|m| m.x.owner) == Some(owner.id) || e.owner_uuid() == Some(owner.uuid)
}

// The owner of a tamed animal by id, like getRootOwner for an owner that is not tamed.
fn owner_id(e: &GameEntity) -> Option<i32> {
    e.mob().and_then(|m| m.x.owner)
}

fn is_illager(e: &GameEntity) -> bool {
    matches!(
        e.kind.name,
        "minecraft:pillager" | "minecraft:vindicator" | "minecraft:evoker" | "minecraft:illusioner"
    )
}

fn illager_friend(e: &GameEntity) -> bool {
    magnetite_block::items::stack::in_tag(
        "minecraft:entity_type",
        "minecraft:illager_friends",
        e.kind.id as i32,
    )
}

// The plain team rule of Entity considersEntityAsAlly.
fn same_team(teams: Option<&Scoreboard>, me: &GameEntity, other: &GameEntity) -> bool {
    team(teams, me).is_some_and(|t| team(teams, other) == Some(t))
}

// Whether one entity takes another for an ally, like considersEntityAsAlly.
fn considers(teams: Option<&Scoreboard>, me: &GameEntity, other: &GameEntity) -> bool {
    if is_tame(me) {
        if owned_by(me, other) && other.is_player() {
            return true;
        }
        if let Some(owner) = owner_id(me) {
            return team_by_id(teams, owner).is_some_and(|t| team(teams, other) == Some(t));
        }
        return same_team(teams, me, other);
    }
    if me.kind.name == "minecraft:allay" {
        let liked = other.is_player() && owner_id(me) == Some(other.id);
        return liked || same_team(teams, me, other);
    }
    if me.kind.name == "minecraft:evoker" {
        if me.id == other.id {
            return true;
        }
        if other.kind.name == "minecraft:vex"
            && let Some(root) = owner_id(other)
            && (root == me.id || illager_considers_id(teams, me, root))
        {
            return true;
        }
    }
    if is_illager(me) {
        return same_team(teams, me, other)
            || illager_friend(other) && team(teams, me).is_none() && team(teams, other).is_none();
    }
    same_team(teams, me, other)
}

// The illager rule toward an entity known only by id, which a vex owner always is.
fn illager_considers_id(teams: Option<&Scoreboard>, me: &GameEntity, id: i32) -> bool {
    team(teams, me).is_some_and(|t| team_by_id(teams, id) == Some(t))
}

/// True when two entities are allies, like Entity isAlliedTo.
pub(crate) fn allied(a: &Arena<'_>, me: &GameEntity, other: &GameEntity) -> bool {
    me.id == other.id || considers(a.teams, me, other) || considers(a.teams, other, me)
}

/// True unless pvp is off or two players share a team without friendly fire, like canHarmPlayer.
pub(crate) fn can_harm(a: &Arena<'_>, attacker: &GameEntity, victim: &GameEntity) -> bool {
    if !attacker.is_player() || !victim.is_player() {
        return true;
    }
    let names = (holder(victim), holder(attacker));
    harm_allowed(crate::survival::rules::pvp(), a.teams, &names.0, &names.1)
}

// Whether a victim player may be hurt by another, with the team rule of doTeamsAllowDamage.
fn harm_allowed(pvp: bool, teams: Option<&Scoreboard>, victim: &str, attacker: &str) -> bool {
    if !pvp {
        return false;
    }
    let Some(mine) = teams.and_then(|t| t.team_of(victim)) else {
        return true;
    };
    let theirs = teams.and_then(|t| t.team_of(attacker));
    theirs.is_none_or(|t| t.name != mine.name) || mine.friendly_fire
}

/// True when a player may harm another known by ids, like canHarmPlayer for an arrow owner.
pub(crate) fn can_harm_ids(teams: Option<&Scoreboard>, attacker: i32, victim: i32) -> bool {
    let pvp = crate::survival::rules::pvp();
    let names = crate::survival::damage::remembered_name(victim)
        .zip(crate::survival::damage::remembered_name(attacker));
    match names {
        Some((v, a)) => harm_allowed(pvp, teams, &v, &a),
        None => pvp,
    }
}

/// True when a hit may hurt a player, like the canHarmPlayer check of hurtServer.
pub(crate) fn player_hit_allowed(
    teams: &Scoreboard,
    entities: &Store<GameEntity>,
    victim: i32,
    src: &DamageSource,
) -> bool {
    let Some(attacker) = src.attacker.filter(|_| src.by_player) else {
        return true;
    };
    let kind = entities.published(victim).map(|p| p.read().kind);
    if kind
        .and_then(magnetite_data::entities::by_id)
        .is_none_or(|k| k.name != "minecraft:player")
    {
        return true;
    }
    can_harm_ids(Some(teams), attacker, victim)
}

#[cfg(test)]
mod tests {
    use super::harm_allowed;
    use magnetite_command::score::Scoreboard;

    #[test]
    fn the_pvp_rule_and_friendly_fire_decide_player_hits() {
        let mut board = Scoreboard::default();
        assert!(harm_allowed(true, Some(&board), "Alex", "Steve"));
        assert!(!harm_allowed(false, Some(&board), "Alex", "Steve"));
        assert!(
            !harm_allowed(false, None, "Alex", "Alex"),
            "not even oneself"
        );
        board.add_team("blue");
        board.join_team("Alex", "blue");
        assert!(harm_allowed(true, Some(&board), "Alex", "Steve"));
        board.join_team("Steve", "blue");
        assert!(harm_allowed(true, Some(&board), "Alex", "Steve"));
        board.modify_team("blue", |t| t.friendly_fire = false);
        assert!(!harm_allowed(true, Some(&board), "Alex", "Steve"));
        assert!(!harm_allowed(true, Some(&board), "Alex", "Alex"));
        board.add_team("red");
        board.join_team("Steve", "red");
        assert!(harm_allowed(true, Some(&board), "Alex", "Steve"));
    }
}
