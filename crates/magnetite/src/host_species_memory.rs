// Brain memories plugins read and write.

use super::{Val, bool_val};
use crate::game::GameEntity;
use magnetite_entity::mob::brain::{self, GlobalPos, VillagerBrain};
use magnetite_entity::mob::memories::Memory;
use uuid::Uuid;

/// What every memory property starts with.
pub(super) const PREFIX: &str = "memory:";
/// Ticks a villager remembers an iron golem.
const GOLEM: i64 = 599;

// A place as its world and block.
fn place(dim: u8, [x, y, z]: [i32; 3]) -> Val {
    Val::Text(format!("{dim},{x},{y},{z}"))
}

fn place_of(v: &Val) -> Option<Option<GlobalPos>> {
    if *v == Val::None {
        return Some(None);
    }
    let parts: Vec<i32> = v
        .text()?
        .split(',')
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    let [dim, x, y, z] = parts[..] else {
        return None;
    };
    Some(Some(GlobalPos {
        dim: u8::try_from(dim).ok()?,
        pos: [x, y, z],
    }))
}

// The slot of a claimed place.
fn slot(memory: &str) -> Option<usize> {
    Some(usize::from(match memory {
        "home" => brain::HOME,
        "job_site" => brain::JOB_SITE,
        "potential_job_site" => brain::POTENTIAL_JOB_SITE,
        "meeting_point" => brain::MEETING_POINT,
        _ => return None,
    }))
}

// The game time a villager remembers.
fn time<'a>(b: &'a mut VillagerBrain, memory: &str) -> Option<&'a mut Option<i64>> {
    Some(match memory {
        "last_slept" => &mut b.last_slept,
        "last_woken" => &mut b.last_woken,
        "last_worked_at_poi" => &mut b.last_worked,
        "heard_bell_time" => &mut b.heard_bell,
        _ => return None,
    })
}

/// Reads a memory the mob can have.
pub(super) fn read(e: &GameEntity, memory: &str) -> Option<Val> {
    let x = &e.mob()?.x;
    if let Some(b) = e.villager_brain() {
        if let Some(slot) = slot(memory) {
            return Some(b.pois[slot].map_or(Val::None, |g| place(g.dim, g.pos)));
        }
        let at = match memory {
            "last_slept" => b.last_slept,
            "last_woken" => b.last_woken,
            "last_worked_at_poi" => b.last_worked,
            "heard_bell_time" => b.heard_bell,
            "golem_detected_recently" if b.golem_seen > 0 => return Some(bool_val(true)),
            _ => return kept(e, memory),
        };
        return Some(at.map_or(Val::None, Val::Long));
    }
    let ticks = match memory {
        "play_dead_ticks" if super::kind(e) == "axolotl" => x.play_dead,
        _ => return kept(e, memory),
    };
    Some(if ticks > 0 {
        Val::Long(i64::from(ticks))
    } else {
        Val::None
    })
}

/// Writes a memory or forgets it without a value.
pub(super) fn write(e: &mut GameEntity, memory: &str, v: &Val) -> Option<()> {
    if let Some(b) = e.villager_brain_mut() {
        if let Some(slot) = slot(memory) {
            b.pois[slot] = place_of(v)?;
        } else if let Some(at) = time(b, memory) {
            *at = v.long();
        } else if memory == "golem_detected_recently" {
            b.golem_seen = if v.flag().unwrap_or(false) { GOLEM } else { 0 };
        } else {
            return keep(e, memory, v);
        }
        return Some(());
    }
    if memory == "play_dead_ticks" && super::kind(e) == "axolotl" {
        e.mob_mut()?.x.play_dead = v.int().unwrap_or(0).max(0);
        return Some(());
    }
    keep(e, memory, v)
}

// Reads a memory the mob code keeps.
fn kept(e: &GameEntity, memory: &str) -> Option<Val> {
    Some(match e.memory(memory)? {
        Memory::Nothing => Val::None,
        Memory::On => bool_val(true),
        Memory::Number(n) => Val::Long(i64::from(n)),
        Memory::Place(dim, at) => place(dim, at),
        Memory::Who(uuid) => Val::Text(uuid.to_string()),
    })
}

// Writes a memory the mob code keeps.
fn keep(e: &mut GameEntity, memory: &str, v: &Val) -> Option<()> {
    let to = match v {
        Val::None => Memory::Nothing,
        Val::Text(s) => match Uuid::parse_str(s) {
            Ok(uuid) => Memory::Who(uuid),
            Err(_) => place_of(v)?.map_or(Memory::Nothing, |g| Memory::Place(g.dim, g.pos)),
        },
        _ => match v.int()? {
            0 => Memory::Nothing,
            n => Memory::Number(n),
        },
    };
    e.set_memory(memory, to).then_some(())
}
