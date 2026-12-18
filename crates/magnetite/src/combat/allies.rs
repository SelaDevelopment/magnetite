// Who an attack spares.

use super::attack::Arena;
use crate::game::GameEntity;
use crate::names::holder;
use magnetite_command::score::{COLLISION, Scoreboard, Team};
use magnetite_entity::{DamageSource, Store};
use magnetite_protocol::types::MetaValue;

// Team of an entity.
fn team<'s>(teams: Option<&'s Scoreboard>, e: &GameEntity) -> Option<&'s str> {
    let t = teams?.team_of(&holder(e))?;
    Some(t.name.as_str())
}

// Team of an entity known only by id.
fn team_by_id(teams: Option<&Scoreboard>, id: i32) -> Option<&str> {
    let name = crate::survival::damage::remembered_name(id)?;
    Some(teams?.team_of(&name)?.name.as_str())
}

/// True for a tamed animal.
pub(crate) fn is_tame(e: &GameEntity) -> bool {
    if !magnetite_entity::mob::nbt::is_tamable(e.kind.name) {
        return false;
    }
    let idx = magnetite_data::entity_data::tamable_animal::DATA_FLAGS_ID.index;
    matches!(e.meta.get(idx), Some(MetaValue::Byte(b)) if b & 4 != 0)
}

/// True when a tamed animal belongs to an entity.
pub(crate) fn owned_by(e: &GameEntity, owner: &GameEntity) -> bool {
    e.mob().and_then(|m| m.x.owner) == Some(owner.id) || e.owner_uuid() == Some(owner.uuid)
}

// The owner of a tamed animal by id.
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

/// False when two entities share a team without friendly fire.
pub(crate) fn teams_allow(teams: &Scoreboard, a: &GameEntity, b: &GameEntity) -> bool {
    let Some(mine) = teams.team_of(&holder(a)) else {
        return true;
    };
    mine.friendly_fire || team(Some(teams), b) != Some(mine.name.as_str())
}

/// True for an entity in a team.
pub(crate) fn teamed(teams: &Scoreboard, e: &GameEntity) -> bool {
    team(Some(teams), e).is_some()
}

/// Whether the collision rules of two teams let their members push each other.
pub(crate) fn teams_push(teams: &Scoreboard, a: &GameEntity, b: &GameEntity) -> bool {
    let (a, b) = (teams.team_of(&holder(a)), teams.team_of(&holder(b)));
    let rule = |t: Option<&Team>| COLLISION[t.map_or(0, |t| t.collision)];
    let (mine, theirs) = (rule(a), rule(b));
    let same = a.is_some_and(|a| b.is_some_and(|b| a.name == b.name));
    let either = |name: &str| mine == name || theirs == name;
    if either("never") || same && either("pushOwnTeam") {
        return false;
    }
    same || !either("pushOtherTeams")
}

// Whether one entity takes another for an ally.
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
        let liked = other.is_player() && me.liked_player() == Some(other.uuid);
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

// The illager rule toward an entity known only by id.
fn illager_considers_id(teams: Option<&Scoreboard>, me: &GameEntity, id: i32) -> bool {
    team(teams, me).is_some_and(|t| team_by_id(teams, id) == Some(t))
}

/// True when two entities are allies.
pub(crate) fn allied(teams: Option<&Scoreboard>, me: &GameEntity, other: &GameEntity) -> bool {
    me.id == other.id || considers(teams, me, other) || considers(teams, other, me)
}

/// True unless pvp is off or two players share a team without friendly fire.
pub(crate) fn can_harm(a: &Arena<'_>, attacker: &GameEntity, victim: &GameEntity) -> bool {
    if !attacker.is_player() || !victim.is_player() {
        return true;
    }
    let names = (holder(victim), holder(attacker));
    harm_allowed(crate::survival::rules::pvp(), a.teams, &names.0, &names.1)
}

// Whether a victim player may be hurt by another.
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

/// True when a player may harm another known by ids.
pub(crate) fn can_harm_ids(teams: Option<&Scoreboard>, attacker: i32, victim: i32) -> bool {
    let pvp = crate::survival::rules::pvp();
    let names = crate::survival::damage::remembered_name(victim)
        .zip(crate::survival::damage::remembered_name(attacker));
    match names {
        Some((v, a)) => harm_allowed(pvp, teams, &v, &a),
        None => pvp,
    }
}

/// True when a hit may hurt a player.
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
