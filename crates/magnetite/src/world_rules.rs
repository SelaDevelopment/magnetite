// Game rules and difficulty every world keeps for itself.

use crate::dimension::{OVERWORLD, name};
use crate::game::Game;
use crate::storage::{FileWriter, read_file};
use crate::worlds::{folder_of_key, unwrap, wrap};
use magnetite_command::rules::{GameRules, RULES, Value, id as rule};
use magnetite_command::server::changed;
use magnetite_command::{Difficulty, WorldState};
use magnetite_nbt::{Compound, Tag};
use magnetite_net::Link;
use magnetite_protocol::packets::play::{ChangeDifficulty, EntityEvent, GameEvent};
use std::path::{Path, PathBuf};

// Entity event that shortens the debug screen. The next one undoes it.
const REDUCED_DEBUG: i8 = 22;
// Game event of the respawn screen rule.
const IMMEDIATE_RESPAWN: u8 = 11;
// Game event of the limited crafting rule.
const LIMITED_CRAFTING: u8 = 12;

fn file(root: &Path, key: &str, name: &str) -> PathBuf {
    root.join(folder_of_key(key)).join("data").join(name)
}

/// The rules the overworld keeps in its own folder.
pub(crate) fn own_rules(root: &Path, key: &str) -> Option<Compound> {
    unwrap(read_file(&file(root, key, "minecraft/game_rules.dat")))
}

// The difficulty a world saved and whether it is locked.
fn own_difficulty(files: &FileWriter, root: &Path, key: &str) -> Option<(Difficulty, bool)> {
    let overrides = unwrap(files.read(&file(root, key, "paper/level_overrides.dat")))?;
    let d = overrides.get("difficulty_settings")?.as_compound()?;
    let of = d.get("difficulty")?.as_str().and_then(Difficulty::parse)?;
    let locked = d.get("locked").and_then(Tag::as_i64);
    Some((of, locked.is_some_and(|v| v != 0)))
}

/// Loads the rules and difficulty of a world other than the overworld.
pub(crate) fn load(files: &FileWriter, root: &Path, key: &str, old: bool, w: &mut WorldState) {
    let main = name(OVERWORLD);
    let saved = unwrap(files.read(&file(root, key, "minecraft/game_rules.dat")));
    let rules = match saved {
        Some(saved) => {
            let mut r = GameRules::default();
            r.load_nbt(&saved);
            r
        }
        // Older saves shared one set of rules.
        None if old => w.cmd.rules_of(main).into_owned(),
        None => GameRules::default(),
    };
    *w.cmd.rules_of_mut(key) = rules;
    let shared = w.difficulty_of(main).0;
    let of = own_difficulty(files, root, key).unwrap_or((shared, false));
    w.other_difficulties.insert(key.to_owned(), of);
}

/// Queues the rules of a world other than the overworld.
pub(crate) fn save(files: &FileWriter, root: &Path, key: &str, w: &WorldState) {
    let rules = w.cmd.rules_of(key).to_nbt();
    let path = file(root, key, "minecraft/game_rules.dat");
    files.write(path, wrap(rules), false);
}

/// True when a world saved its own difficulty before.
pub(crate) fn keeps_difficulty(files: &FileWriter, root: &Path, key: &str) -> bool {
    own_difficulty(files, root, key).is_some()
}

impl Game {
    /// Lets the active world decide about its monsters after a difficulty change.
    pub(crate) fn settle_monsters(&mut self) {
        if self.world.changed & changed::MONSTERS != 0 {
            self.world.changed &= !changed::MONSTERS;
            self.renew_monsters();
        }
    }

    /// Makes the rules and difficulty of a world the active ones.
    pub(crate) fn switch_rules(&mut self, dim: u8) {
        self.world.switch_world(name(dim));
        crate::survival::rules::apply(&self.world.cmd.rules, self.world.difficulty as u8);
    }

    /// Sets a game rule of the active world.
    pub(crate) fn set_rule(&mut self, index: usize, value: Value) {
        self.world.cmd.rules.set(index, value);
        self.rule_changed(index);
    }

    /// Applies a changed game rule of the active world and tells its players.
    pub(crate) fn rule_changed(&mut self, index: usize) {
        let rules = &self.world.cmd.rules;
        crate::survival::rules::set_rule(RULES[index].id, &rules.get(index).text());
        let on = rules.bool(index);
        if index == rule::SPAWN_MONSTERS {
            self.renew_monsters();
        }
        for (id, v) in self.views.iter().filter(|(_, v)| v.dim == self.dims.active) {
            match index {
                rule::REDUCED_DEBUG_INFO => v.link.send(&EntityEvent {
                    entity_id: *id,
                    event: REDUCED_DEBUG + i8::from(!on),
                }),
                rule::IMMEDIATE_RESPAWN => send_flag(&v.link, IMMEDIATE_RESPAWN, on),
                rule::LIMITED_CRAFTING => send_flag(&v.link, LIMITED_CRAFTING, on),
                _ => {}
            }
        }
    }

    /// Tells a player that came from another world the rules its client follows.
    pub(crate) fn send_rules(&self, id: i32, link: &Link) {
        let rules = &self.world.cmd.rules;
        link.send(&EntityEvent {
            entity_id: id,
            event: REDUCED_DEBUG + i8::from(!rules.bool(rule::REDUCED_DEBUG_INFO)),
        });
        let at_once = rules.bool(rule::IMMEDIATE_RESPAWN);
        send_flag(link, IMMEDIATE_RESPAWN, at_once);
    }

    /// Sets the difficulty of the active world for a plugin.
    pub(crate) fn write_difficulty(&mut self, id: i64) {
        self.world.difficulty = Difficulty::ALL[id.clamp(0, 3) as usize];
        self.world.changed |= changed::DIFFICULTY | changed::MONSTERS;
        self.apply_world_changes();
    }

    /// The difficulty packet of a world.
    pub(crate) fn difficulty_packet(&self, dim: u8) -> ChangeDifficulty {
        let (difficulty, locked) = self.world.difficulty_of(name(dim));
        ChangeDifficulty {
            difficulty: difficulty as i32,
            locked,
        }
    }
}

fn send_flag(link: &Link, event: u8, on: bool) {
    link.send(&GameEvent {
        event,
        param: f32::from(u8::from(on)),
    });
}

#[cfg(test)]
#[path = "world_rules_tests.rs"]
mod tests;
