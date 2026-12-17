// Credit for a death.

use crate::advancements::{Arg, DmgF, EntF};
use crate::combat::is_tame;
use crate::game::{Game, GameEntity};
use crate::names::{display_name, holder};
use crate::scores::count;
use crate::stats::{self, Kind};
use crate::survival::CombatEntry;
use crate::survival::damage::Striker;
use crate::survival::death::death_message;
use magnetite_block::flags;
use magnetite_block::plugin::{Who, form_by};
use magnetite_command::rules::id::MOB_GRIEFING;
use magnetite_command::score::{COLORS, Scoreboard};
use magnetite_entity::plugin_hooks::{self as hooks, ids};
use magnetite_entity::{DamageSource, Effect, Kill, Store, Vec3, new_item};
use magnetite_protocol::packets::play::SystemChat;
use magnetite_protocol::types::ItemStack;
use magnetite_text::Component;

/// The same hit with the owner of the tame wolf behind it.
pub(crate) fn with_tamer(entities: &mut Store<GameEntity>, mut src: DamageSource) -> DamageSource {
    let biter = src.attacker.and_then(|a| entities.get(a));
    if let Some(wolf) = biter.filter(|e| e.kind.name == "minecraft:wolf" && is_tame(e)) {
        let owner = wolf.mob().and_then(|m| m.x.owner);
        src.note.tamer = owner.or(wolf.owner_uuid().map(|_| -1));
    }
    src
}

// Counts a kill for one side when the other side wears a team color.
fn team_kill(board: &mut Scoreboard, prefix: &str, scorer: &str, other: &str) {
    let color = board.team_of(other).and_then(|t| t.color);
    if let Some(c) = color {
        count(board, &format!("{prefix}.{}", COLORS[c].name()), scorer);
    }
}

// Plugins may change or stop the message about a dead pet.
fn pet_death(pet: &GameEntity, message: Component) -> Option<Component> {
    let Some(mut a) = hooks::fire(ids::PET_DEATH, |p| {
        p.entity(pet.id, pet.kind.name, pet.pos.to_array())
            .str(&message.to_json().to_string());
    }) else {
        return Some(message);
    };
    if a.cancelled() {
        return None;
    }
    Some(a.str().map_or(message, |s| Component::from_json_str(&s)))
}

// What the kill triggers read.
fn facts(other: &GameEntity, src: &DamageSource) -> Vec<(&'static str, Arg)> {
    let blow = DmgF {
        kind: crate::survival::info::damage_info(src.kind).name,
        source: src.attacker,
        direct: src.direct_entity(),
        ..Default::default()
    };
    vec![
        ("entity", Arg::Entity(EntF::of(other))),
        ("killing_blow", Arg::Dmg(blow)),
    ]
}

impl Game {
    /// Credits a death to everyone behind it.
    pub(crate) fn credit_kill(&mut self, kill: Kill) {
        let Some(dead) = self.entities.get(kill.victim) else {
            return;
        };
        let (kind, player, name) = (dead.kind.name, dead.is_player(), holder(dead));
        if let Some(message) = kill.message {
            self.show_death(&name, &message);
        }
        if player {
            count(&mut self.world.cmd.scoreboard, "deathCount", &name);
        }
        self.tell_owner(kill.victim, &kill.src);
        let killer = kill.credit.and_then(|id| self.entities.get(id));
        let killer = killer.map(|k| (k.id, k.kind.name, k.is_player(), holder(k)));
        if let Some((id, killer_kind, by_player, killer_name)) = killer {
            if player && let Some(e) = self.entities.get_mut(kill.victim) {
                stats::entity(e, Kind::KilledBy, killer_kind);
            }
            if id != kill.victim {
                if player {
                    self.kill_trigger(
                        "minecraft:entity_killed_player",
                        (kill.victim, id),
                        &kill.src,
                    );
                }
                if by_player {
                    self.score_kill((id, &killer_name), (kill.victim, player, &name), &kill.src);
                }
            }
            if kill.drops && killer_kind == "minecraft:wither" {
                self.wither_rose(kill.victim, kill.pos);
            }
        }
        // Only mobs count for the statistic of their type and for a raid.
        if player {
            return;
        }
        if let Some(e) = kill.src.attacker.and_then(|a| self.entities.get_mut(a)) {
            stats::entity(e, Kind::Killed, kind);
            if let Some(p) = e.player_mut() {
                p.stats.kills.push((kill.victim, kill.pos));
            }
        }
    }

    // The statistics, scores and triggers of a player that takes the credit.
    fn score_kill(
        &mut self,
        (killer, killer_name): (i32, &str),
        (victim, player, name): (i32, bool, &str),
        src: &DamageSource,
    ) {
        if let Some(e) = self.entities.get_mut(killer) {
            let stat = if player {
                "minecraft:player_kills"
            } else {
                "minecraft:mob_kills"
            };
            stats::custom(e, stat, 1);
        }
        let board = &mut self.world.cmd.scoreboard;
        count(board, "totalKillCount", killer_name);
        if player {
            count(board, "playerKillCount", killer_name);
        }
        team_kill(board, "teamkill", killer_name, name);
        team_kill(board, "killedByTeam", name, killer_name);
        for trigger in [
            "minecraft:player_killed_entity",
            "minecraft:kill_mob_near_sculk_catalyst",
        ] {
            self.kill_trigger(trigger, (killer, victim), src);
        }
    }

    // Fires a kill trigger of a player with the entity on the other side.
    fn kill_trigger(
        &mut self,
        trigger: &'static str,
        (player, other): (i32, i32),
        src: &DamageSource,
    ) {
        let waits = |e: &GameEntity| crate::advancements::listens(e, trigger);
        if !self.entities.get(player).is_some_and(waits) {
            return;
        }
        let Some(args) = self.entities.get(other).map(|o| facts(o, src)) else {
            return;
        };
        if let Some(e) = self.entities.get_mut(player) {
            crate::advancements::fire(e, trigger, || args);
        }
    }

    // Shows a death message to the players the team of the dead one lets see it.
    fn show_death(&self, name: &str, message: &std::sync::Arc<Vec<u8>>) {
        let team = self.world.cmd.scoreboard.team_of(name);
        let rule = team.map_or(0, |t| t.death_messages);
        for v in self.views.values() {
            let mate = team.is_some_and(|t| t.players.contains(&v.link.profile.name));
            let shown = match rule {
                0 => true,
                1 => false,
                2 => mate,
                _ => !mate,
            };
            if shown {
                v.link.send_raw(message.clone());
            }
        }
    }

    // The owner of a pet reads how it died.
    fn tell_owner(&mut self, pet: i32, src: &DamageSource) {
        if !crate::survival::rules::show_death_messages() {
            return;
        }
        let Some(dead) = self.entities.get(pet) else {
            return;
        };
        let Some(owner) = dead.owner_uuid() else {
            return;
        };
        let Some(id) = self
            .views
            .iter()
            .find(|(_, v)| v.link.uuid() == owner)
            .map(|(id, _)| *id)
        else {
            return;
        };
        let teams = &self.world.cmd.scoreboard;
        let tick = self.tick;
        let blow = CombatEntry {
            src: *src,
            attacker: Striker::behind(teams, &mut self.entities, src),
            fall_distance: 0.0,
            tick,
            damage: 1.0,
            fall_location: None,
        };
        let Some(dead) = self.entities.get(pet) else {
            return;
        };
        let blow = CombatEntry {
            fall_distance: dead.fall_distance as f32,
            ..blow
        };
        let message = death_message(&display_name(Some(teams), dead), &[blow], tick);
        let Some(message) = pet_death(dead, message) else {
            return;
        };
        if let Some(v) = self.views.get(&id) {
            v.link.send(&SystemChat {
                message,
                overlay: false,
            });
        }
    }

    /// An entity forms a block when plugins agree. True when the block changed.
    pub(crate) fn form_block(&mut self, by: i32, at: [i32; 3], state: u32) -> bool {
        let who = self.former(by);
        self.with_level(|l| {
            let state = match &who {
                Some(w) => form_by(*w, at, state),
                None => Some(state),
            };
            state.is_some_and(|s| magnetite_block::set_block(l, at, s, flags::ALL))
        })
    }

    fn former(&self, id: i32) -> Option<Who<'static>> {
        self.ent(id).map(|e| Who {
            id: e.id,
            kind: e.kind.name,
            pos: e.pos.to_array(),
        })
    }

    // A wither leaves a rose where its victim died.
    fn wither_rose(&mut self, victim: i32, pos: Vec3) {
        let at = [
            pos.x.floor() as i32,
            pos.y.floor() as i32,
            pos.z.floor() as i32,
        ];
        let rose = magnetite_block::state::default_of("minecraft:wither_rose");
        let planted = self.world.cmd.rules.bool(MOB_GRIEFING)
            && magnetite_data::blocks::is_air_state(self.bs(at))
            && self.with_level(|l| magnetite_block::behaviour(rose).can_survive(l, rose, at))
            && self.form_block(victim, at, rose);
        if planted {
            return;
        }
        let Some(item) = magnetite_data::registries::ITEM.id("minecraft:wither_rose") else {
            return;
        };
        let stack = ItemStack {
            item: item as i32,
            count: 1,
            ..ItemStack::empty()
        };
        let drop = new_item(0, pos, stack, None, 0, magnetite_entity::entity_rng());
        let mut fx = Vec::new();
        match self.ent(victim) {
            Some(e) => e.drop_by(drop, &mut fx),
            None => fx.push(Effect::Spawn(Box::new(drop))),
        }
        self.apply_effects(fx);
    }
}
