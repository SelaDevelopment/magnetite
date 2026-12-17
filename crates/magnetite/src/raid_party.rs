// Raiders that join a raid and the weapons a raid hands out.

use super::{Status, block_pos, join, may_lead, raid_at};
use crate::game::{Game, GameEntity};
use magnetite_entity::mob::equip::MAINHAND;
use magnetite_entity::mob::raider::{InRaid, is_raider};
use magnetite_protocol::types::{EnchantmentLevel, ItemStack};
use magnetite_world::ChunkPos;

/// Chunks around a raid that raiders join from.
const REACH: i32 = 6;

/// The state of a raid as its raiders know it.
fn standing(raid: &super::Raid) -> InRaid {
    InRaid {
        center: raid.center,
        active: raid.active,
        over: raid.is_over(),
        lost: raid.status == Status::Loss,
    }
}

/// Tells the raiders of a raid how it goes.
pub(super) fn tell(game: &mut Game, idx: usize) {
    let r = &game.raids.cur()[idx];
    let state = standing(r);
    let members: Vec<(i32, bool)> = r
        .raiders
        .iter()
        .flat_map(|(wave, ids)| {
            let missing = state.active && !state.over && !r.leaders.contains_key(wave);
            ids.iter().map(move |&id| (id, missing))
        })
        .collect();
    for (id, missing) in members {
        if let Some(m) = game.entities.get_mut(id).and_then(|e| e.mob_mut()) {
            m.x.raid = Some(state);
            m.x.leaderless = missing && may_lead(m.x.name);
        }
    }
}

/// A raider no longer fights for its raid.
pub(super) fn dismiss(game: &mut Game, id: i32) {
    if let Some(m) = game.entities.get_mut(id).and_then(|e| e.mob_mut()) {
        m.x.raid = None;
        m.x.leaderless = false;
    }
}

/// A raider belongs to a wave from now on.
pub(super) fn enroll(e: &mut GameEntity, raid: &super::Raid, wave: i32) {
    let state = standing(raid);
    e.join_wave(state, wave);
}

/// Raiders close to a raid join it.
pub(super) fn gather(game: &mut Game) {
    if game.world.game_time % 20 != 0 {
        return;
    }
    for idx in 0..game.raids.cur().len() {
        let r = &game.raids.cur()[idx];
        if !r.active {
            continue;
        }
        let (cx, cz) = (r.center[0] >> 4, r.center[2] >> 4);
        for x in cx - REACH..=cx + REACH {
            for z in cz - REACH..=cz + REACH {
                let ids = match game.chunks.get(&ChunkPos::new(x, z)) {
                    // Safe because this runs in the serial phase.
                    Some(c) => unsafe { c.get() }.entities.clone(),
                    None => continue,
                };
                for id in ids {
                    let Some(e) = game.entities.get(id) else {
                        continue;
                    };
                    let free = e.mob().is_some_and(|m| m.x.raid.is_none()) && e.joins_raids();
                    let at = block_pos(e);
                    if free && raid_at(game, at) == Some(idx) {
                        let wave = game.raids.cur()[idx].groups_spawned;
                        join(game, idx, wave, id);
                    }
                }
            }
        }
    }
}

/// A raider joins the raid of the one that called it.
pub(crate) fn enlist(game: &mut Game, mob: i32, leader: i32) {
    game.raids.active = game.dims.active;
    let of = |id: i32| {
        let raids = game.raids.cur();
        raids
            .iter()
            .position(|r| r.raiders.values().any(|ids| ids.contains(&id)))
    };
    let (Some(idx), None) = (of(leader), of(mob)) else {
        return;
    };
    if game.entities.get(mob).is_some_and(|e| e.joins_raids()) {
        let wave = game.raids.cur()[idx].groups_spawned;
        join(game, idx, wave, mob);
    }
}

// How likely a raider gets an enchanted weapon.
fn enchant_odds(omen_level: i32) -> f32 {
    match omen_level {
        2 => 0.1,
        3 => 0.25,
        4 => 0.5,
        5 => 0.75,
        _ => 0.0,
    }
}

// The enchantment of a weapon with its level.
fn enchantment(name: &str, wave: i32) -> Option<(&'static str, i32)> {
    let late = wave > super::groups_for(2);
    match name {
        "vindicator" => Some(("minecraft:sharpness", if late { 2 } else { 1 })),
        "pillager" if late => Some(("minecraft:quick_charge", 2)),
        "pillager" if wave > super::groups_for(1) => Some(("minecraft:quick_charge", 1)),
        _ => None,
    }
}

// The weapon of a raider in a wave.
fn weapon(name: &str, wave: i32, lucky: bool) -> Option<ItemStack> {
    let item = match name {
        "vindicator" => "iron_axe",
        "pillager" if lucky => "crossbow",
        _ => return None,
    };
    let id = magnetite_data::registries::ITEM.id(item)?;
    let mut stack = ItemStack::new(id as i32, 1);
    if let Some((what, level)) = enchantment(name, wave).filter(|_| lucky) {
        let reg = magnetite_data::network::registry("minecraft:enchantment")?;
        let list = vec![EnchantmentLevel {
            enchantment: reg.id_of(what)? as i32,
            level,
        }];
        magnetite_inventory::stack::set_enchantments(&mut stack, list, false);
    }
    Some(stack)
}

/// Hands a raider of a new wave its weapon.
pub(super) fn arm(game: &mut Game, idx: usize, wave: i32, id: i32) {
    let odds = enchant_odds(game.raids.cur()[idx].omen_level);
    let Some(e) = game.entities.get_mut(id) else {
        return;
    };
    let Some(name) = e.mob().map(|m| m.x.name).filter(|n| is_raider(n)) else {
        return;
    };
    let lucky = e.rng.next_float() <= odds;
    if let Some(stack) = weapon(name, wave, lucky) {
        e.set_equipment(MAINHAND, stack);
    }
}

#[cfg(test)]
#[path = "raid_party_tests.rs"]
mod tests;
