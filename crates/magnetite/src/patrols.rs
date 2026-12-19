// Pillager patrols that walk in near a player.

use crate::game::Game;
use crate::mob_world::{GameSpawn, close_to_village, difficulty_at};
use crate::spawning::rules::{self, SpawnLevel};
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::{Rng, Vec3, entity_rng, new_mob};
use magnetite_world::ChunkPos;

/// Attribute of places patrols come to.
const ALLOWED: &str = "gameplay/can_pillager_patrol_spawn";
/// Who patrols.
const MEMBER: &str = "minecraft:pillager";
/// Sections around a village that patrols keep out of.
const VILLAGE: i32 = 2;

// The place and time let patrols spawn.
fn allowed(game: &Game, at: [i32; 3]) -> bool {
    let Some(attr) = crate::environment::attribute_index(ALLOWED) else {
        return true;
    };
    let level = GameSpawn::new(game);
    let sky = game.world_info().moment();
    let biome = |p: [i32; 3]| level.biome(p);
    let dim = game.dims.active;
    crate::environment::flag_at(dim, attr, at.map(f64::from), sky, &biome)
}

// Every chunk around a column is loaded.
fn loaded(game: &Game, x: i32, z: i32) -> bool {
    let span = |v: i32| (v - 10) >> 4..=(v + 10) >> 4;
    span(x).all(|cx| span(z).all(|cz| game.chunks.contains_key(&ChunkPos::new(cx, cz))))
}

// One pillager of a patrol. False when it finds no room.
fn member(game: &mut Game, at: [i32; 3], leader: bool, rng: &mut Rng) -> bool {
    let Some(kind) = magnetite_data::entities::by_name(MEMBER) else {
        return false;
    };
    let level = GameSpawn::new(game);
    if !rules::empty_spawn_block(level.state(at), kind) || !rules::rules_ok(&level, kind, at, rng) {
        return false;
    }
    let id = game.entities.reserve_for(kind.name);
    let Some(mut e) = new_mob(id, kind, Vec3::ZERO, entity_rng()) else {
        return false;
    };
    e.birth.reason = SpawnReason::Patrol;
    if leader {
        e.set_patrol_leader();
        // The target is picked before the captain stands in the world.
        e.find_patrol_target();
    }
    e.pos = Vec3::from_array(at.map(f64::from));
    crate::mob_world::add_finished(game, e);
    true
}

/// Sends a patrol to a random player.
pub(crate) fn spawn(game: &mut Game, rng: &mut Rng) {
    let seen = crate::mob_world::onlookers(game);
    if seen.is_empty() {
        return;
    }
    let (pos, spectator) = seen[rng.next_int(seen.len() as i32) as usize];
    let here = [pos.x, pos.y, pos.z].map(|v| v.floor() as i32);
    if spectator || close_to_village(game, here, VILLAGE) {
        return;
    }
    let mut far = || (24 + rng.next_int(24)) * if rng.next_int(2) == 0 { -1 } else { 1 };
    let (mut x, mut z) = (here[0] + far(), here[2] + far());
    if !loaded(game, x, z) || !allowed(game, [x, here[1], z]) {
        return;
    }
    let size = difficulty_at(game, [x, here[1], z]).ceil() as i32 + 1;
    for i in 0..size {
        let y = game.cmd_height("motion_blocking_no_leaves", x, z);
        let came = y.is_some_and(|y| member(game, [x, y, z], i == 0, rng));
        if i == 0 && !came {
            return;
        }
        x += rng.next_int(5) - rng.next_int(5);
        z += rng.next_int(5) - rng.next_int(5);
    }
}

#[cfg(test)]
#[path = "patrols_tests.rs"]
mod tests;
