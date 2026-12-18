// Memories of mobs that plugins read and write.

use super::allay::AllayState;
use super::feud::Grudge;
use super::feud_home::UNSEEN;
use super::goat::Pause;
use super::kinds::Behaviour;
use crate::entity::Entity;
use crate::item_nbt::{uuid_from_tag, uuid_tag};
use magnetite_data::dims;
use magnetite_nbt::{Compound, Tag};
use uuid::Uuid;

/// The timers a mob keeps when its chunk unloads.
pub(super) fn timers(kind: &str) -> &'static [&'static str] {
    const FOOD: &str = "temptation_cooldown_ticks";
    match kind {
        "goat" => &["ram_cooldown_ticks", "long_jump_cooling_down", FOOD],
        "frog" => &["long_jump_cooling_down", FOOD],
        "axolotl" => &["play_dead_ticks", "has_hunting_cooldown", FOOD],
        "nautilus" | "zombie_nautilus" => {
            &["charge_cooldown_ticks", "attack_target_cooldown", FOOD]
        }
        "armadillo" => &["danger_detected_recently", FOOD],
        "camel" | "camel_husk" | "tadpole" => &[FOOD],
        _ => &[],
    }
}

/// Adds memories to the saved brain of a mob.
pub(super) fn remember(tag: &mut Compound, all: Compound) {
    let brain = tag
        .entry("Brain".into())
        .or_insert_with(|| Tag::Compound(Compound::new()));
    if let Tag::Compound(brain) = brain {
        let old = brain
            .entry("memories".into())
            .or_insert_with(|| Tag::Compound(Compound::new()));
        if let Tag::Compound(old) = old {
            old.extend(all);
        }
    }
}

/// Mobs that remember food and fear.
const TEMPTED: [&str; 9] = [
    "goat",
    "axolotl",
    "camel",
    "camel_husk",
    "armadillo",
    "frog",
    "tadpole",
    "nautilus",
    "zombie_nautilus",
];

/// Something a mob remembers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Memory {
    /// Nothing right now.
    Nothing,
    /// A state that lasts.
    On,
    /// Ticks or a count.
    Number(i32),
    /// A world and a block.
    Place(u8, [i32; 3]),
    /// An entity.
    Who(Uuid),
}

impl Memory {
    fn on(yes: bool) -> Self {
        if yes { Self::On } else { Self::Nothing }
    }

    fn ticks(n: i32) -> Self {
        if n > 0 {
            Self::Number(n)
        } else {
            Self::Nothing
        }
    }

    // Ticks to count down for a value without an end.
    fn left(self) -> i32 {
        match self {
            Self::Nothing => 0,
            Self::Number(n) => n.max(0),
            _ => i32::MAX,
        }
    }

    fn place(self) -> Option<(u8, [i32; 3])> {
        match self {
            Self::Place(dim, at) => Some((dim, at)),
            _ => None,
        }
    }
}

impl<P> Entity<P> {
    /// Reads a memory. None for a memory this type never has.
    pub fn memory(&self, name: &str) -> Option<Memory> {
        let x = &self.mob()?.x;
        let goals = &self.mob()?.goals;
        if name == "hiding_place"
            && let Some(b) = self.villager_brain()
        {
            let at = b.hiding.map(|at| Memory::Place(self.dim, at));
            return Some(at.unwrap_or(Memory::Nothing));
        }
        match (x.name, name) {
            ("piglin", _) if x.piglin.is_some() => {
                if let Some(m) = self.gold_memory(name) {
                    return Some(m);
                }
            }
            ("goat", "ram_cooldown_ticks") => {
                return goals.goat_pause(Pause::Ram, self.age).map(Memory::ticks);
            }
            ("goat" | "frog", "long_jump_cooling_down") => {
                return goals.goat_pause(Pause::Leap, self.age).map(Memory::ticks);
            }
            ("goat" | "frog", "long_jump_mid_jump") => return Some(Memory::on(goals.leaps())),
            _ => {}
        }
        match (x.name, name) {
            ("frog", "is_pregnant") => return Some(Memory::on(x.pregnant)),
            ("axolotl", "play_dead_ticks") => return Some(Memory::ticks(x.play_dead)),
            ("axolotl", "has_hunting_cooldown") => return Some(Memory::on(x.hunt_rest > 0)),
            _ => {}
        }
        if matches!(x.name, "nautilus" | "zombie_nautilus") {
            let (peace, rest) = x
                .nautilus
                .as_deref()
                .map_or((0, 0), |n| (n.peace, n.charge_rest));
            match name {
                "charge_cooldown_ticks" => return Some(Memory::ticks(rest)),
                "attack_target_cooldown" => return Some(Memory::ticks(peace)),
                _ => {}
            }
        }
        if x.feud.is_some()
            && let Some(m) = self.feud_memory(name)
        {
            return Some(m);
        }
        if x.name == "allay" {
            let fresh = AllayState::default();
            let a = x.allay.as_deref().unwrap_or(&fresh);
            match name {
                "liked_player" => {
                    return Some(a.liked.map_or(Memory::Nothing, Memory::Who));
                }
                "liked_noteblock_cooldown_ticks" => return Some(Memory::ticks(a.note_cooldown)),
                "item_pickup_cooldown_ticks" => return Some(Memory::ticks(a.pickup_rest)),
                "liked_noteblock_position" => {
                    let at = a.note_block.map(|at| Memory::Place(self.dim, at));
                    return Some(at.unwrap_or(Memory::Nothing));
                }
                _ => {}
            }
        }
        match (x.behaviour.as_deref(), name) {
            (Some(Behaviour::Sniffer(b)), "sniffer_digging") => Some(Memory::on(b.digging)),
            (Some(Behaviour::Sniffer(b)), "sniffer_happy") => Some(Memory::on(b.happy)),
            (Some(Behaviour::Sniffer(b)), "temptation_cooldown_ticks") => {
                Some(Memory::ticks(b.temptation_cooldown))
            }
            (Some(Behaviour::CopperGolem(g)), "transport_items_cooldown_ticks") => {
                Some(Memory::ticks(g.transport_cooldown))
            }
            (Some(Behaviour::Armadillo(r)), "danger_detected_recently") => {
                Some(Memory::on(r.danger.is_some_and(|t| t > 0)))
            }
            (_, "temptation_cooldown_ticks") if TEMPTED.contains(&x.name) => {
                goals.food_pause().map(Memory::ticks)
            }
            (_, "is_panicking") if TEMPTED.contains(&x.name) => Some(Memory::on(goals.panicking())),
            _ => None,
        }
    }

    // What a piglin remembers about items.
    fn gold_memory(&self, name: &str) -> Option<Memory> {
        let p = self.mob()?.x.piglin.as_deref()?;
        Some(match name {
            "admiring_item" => Memory::on(p.admire > 0),
            "admiring_disabled" => Memory::on(p.offended > 0),
            "disable_walk_to_admire_item" => Memory::on(p.stays > 0),
            "time_trying_to_reach_admire_item" => Memory::ticks(p.tries),
            "ate_recently" => Memory::on(p.full > 0),
            _ => return None,
        })
    }

    // What a piglin or hoglin holds against others.
    fn feud_memory(&self, name: &str) -> Option<Memory> {
        let f = self.feud()?;
        let hoglin = self.kind.name == "minecraft:hoglin";
        Some(match name {
            "angry_at" if !hoglin => {
                let uuid = f.angry.and_then(|g| g.uuid);
                uuid.map_or(Memory::Nothing, Memory::Who)
            }
            "universal_anger" if !hoglin => Memory::on(f.every_player > 0),
            "hunted_recently" => Memory::on(f.rests > 0),
            "dancing" if !hoglin => Memory::on(f.dances),
            "pacified" if hoglin => Memory::on(f.peace > 0),
            "home" if !hoglin => f
                .home
                .map_or(Memory::Nothing, |(dim, at)| Memory::Place(dim, at)),
            "visible_adult_piglin_count" => Memory::Number(f.seen.piglins.len() as i32),
            "visible_adult_hoglin_count" => Memory::Number(f.seen.hoglins.len() as i32),
            _ => return None,
        })
    }

    /// Changes a memory. False for a memory this type never has.
    pub fn set_memory(&mut self, name: &str, to: Memory) -> bool {
        let (age, dim) = (self.age, self.dim);
        if name == "hiding_place"
            && let Some(b) = self.villager_brain_mut()
        {
            b.hiding = to.place().filter(|(d, _)| *d == dim).map(|(_, at)| at);
            return true;
        }
        let Some(m) = self.mob_mut() else {
            return false;
        };
        if matches!(m.x.name, "goat" | "frog") && m.goals.set_goat_pause(name, age, to.left()) {
            return true;
        }
        let own = match (m.x.name, name) {
            ("frog", "is_pregnant") => {
                m.x.pregnant = to != Memory::Nothing;
                return true;
            }
            ("axolotl", "play_dead_ticks") => Some(&mut m.x.play_dead),
            ("axolotl", "has_hunting_cooldown") => Some(&mut m.x.hunt_rest),
            ("nautilus" | "zombie_nautilus", "charge_cooldown_ticks") => {
                let n = m.x.nautilus.get_or_insert_with(Box::default);
                Some(&mut n.charge_rest)
            }
            ("nautilus" | "zombie_nautilus", "attack_target_cooldown") => {
                Some(&mut m.x.nautilus.get_or_insert_with(Box::default).peace)
            }
            _ => None,
        };
        if let Some(t) = own {
            *t = to.left();
            return true;
        }
        if let Some(p) = m.x.piglin.as_deref_mut() {
            let timer = match name {
                "admiring_item" => Some(&mut p.admire),
                "admiring_disabled" => Some(&mut p.offended),
                "disable_walk_to_admire_item" => Some(&mut p.stays),
                "time_trying_to_reach_admire_item" => Some(&mut p.tries),
                "ate_recently" => Some(&mut p.full),
                _ => None,
            };
            if let Some(t) = timer {
                *t = to.left();
                return true;
            }
        }
        if let Some(f) = m.x.feud.as_deref_mut() {
            match name {
                "angry_at" => {
                    f.angry = match to {
                        Memory::Who(uuid) => Some(Grudge {
                            id: UNSEEN,
                            uuid: Some(uuid),
                            left: i32::MAX,
                        }),
                        _ => None,
                    }
                }
                "universal_anger" => f.every_player = to.left(),
                "hunted_recently" => f.rests = to.left(),
                "dancing" => f.dances = to != Memory::Nothing && f.party.is_some(),
                "pacified" => f.peace = to.left(),
                "home" => f.home = to.place(),
                _ => return false,
            }
            return true;
        }
        if m.x.name == "allay" {
            let a = m.x.allay.get_or_insert_with(Box::default);
            match name {
                "liked_player" => {
                    a.liked = match to {
                        Memory::Who(uuid) => Some(uuid),
                        _ => None,
                    };
                    m.x.owner = None;
                }
                "liked_noteblock_position" => {
                    let here = to.place().filter(|(d, _)| *d == dim);
                    a.note_block = here.map(|(_, at)| at);
                }
                "liked_noteblock_cooldown_ticks" => a.note_cooldown = to.left(),
                "item_pickup_cooldown_ticks" => a.pickup_rest = to.left(),
                _ => return false,
            }
            return true;
        }
        match (m.x.behaviour.as_deref_mut(), name) {
            (Some(Behaviour::Sniffer(b)), "temptation_cooldown_ticks") => {
                b.temptation_cooldown = to.left();
            }
            (Some(Behaviour::CopperGolem(g)), "transport_items_cooldown_ticks") => {
                g.transport_cooldown = to.left();
            }
            (Some(Behaviour::Armadillo(r)), "danger_detected_recently") => {
                r.danger = (to != Memory::Nothing).then(|| i64::from(to.left()));
            }
            (_, "temptation_cooldown_ticks") if TEMPTED.contains(&m.x.name) => {
                return m.goals.set_food_pause(to.left());
            }
            _ => return false,
        }
        true
    }

    /// Writes some memories the way brains are saved.
    pub(super) fn save_memories(&self, names: &[&str], tag: &mut Compound) {
        let mut all = Compound::new();
        for name in names {
            let value = match self.memory(name) {
                None | Some(Memory::Nothing) => continue,
                Some(Memory::On) => Tag::from(true),
                Some(Memory::Number(n)) => Tag::Int(n),
                Some(Memory::Who(uuid)) => uuid_tag(&uuid),
                Some(Memory::Place(dim, at)) => {
                    let mut c = Compound::new();
                    c.insert("dimension".into(), Tag::from(dims::key_of(dim)));
                    c.insert("pos".into(), Tag::IntArray(at.to_vec()));
                    Tag::Compound(c)
                }
            };
            let mut c = Compound::new();
            c.insert("value".into(), value);
            if let Some(left) = self.memory_ends(name) {
                c.insert("ttl".into(), Tag::Long(left));
            }
            all.insert(format!("minecraft:{name}"), Tag::Compound(c));
        }
        if !all.is_empty() {
            remember(tag, all);
        }
    }

    // Ticks until a state ends by itself.
    fn memory_ends(&self, name: &str) -> Option<i64> {
        let x = &self.mob()?.x;
        match (name, x.behaviour.as_deref()) {
            ("has_hunting_cooldown", _) => Some(i64::from(x.hunt_rest)),
            ("danger_detected_recently", Some(Behaviour::Armadillo(r))) => r.danger,
            _ => None,
        }
    }

    /// Reads what save_memories wrote.
    pub(super) fn load_memories(&mut self, names: &[&str], tag: &Compound) {
        let inside = |c: &Compound, key: &str| c.get(key).and_then(Tag::as_compound).cloned();
        let Some(all) = inside(tag, "Brain").and_then(|b| inside(&b, "memories")) else {
            return;
        };
        for name in names {
            let Some(found) = inside(&all, &format!("minecraft:{name}")) else {
                continue;
            };
            let left = found.get("ttl").and_then(Tag::as_i64);
            let value = match found.get("value").and_then(read) {
                Some(Memory::On) if left.is_some() => {
                    left.map(|t| Memory::Number(t.clamp(0, i64::from(i32::MAX)) as i32))
                }
                other => other,
            };
            if let Some(m) = value {
                self.set_memory(name, m);
            }
        }
    }
}

// A saved value.
fn read(value: &Tag) -> Option<Memory> {
    Some(match value {
        Tag::Byte(b) => Memory::on(*b != 0),
        Tag::IntArray(_) => Memory::Who(uuid_from_tag(value)?),
        Tag::Compound(c) => {
            let dim = dims::id_of(c.get("dimension")?.as_str()?)?;
            match c.get("pos")? {
                Tag::IntArray(a) if a.len() == 3 => Memory::Place(dim, [a[0], a[1], a[2]]),
                _ => return None,
            }
        }
        _ => Memory::Number(value.as_i64()? as i32),
    })
}

#[cfg(test)]
#[path = "memories_tests.rs"]
mod tests;
