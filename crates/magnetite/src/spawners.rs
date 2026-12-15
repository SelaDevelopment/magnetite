// World spawners that run on a timer.

use crate::game::Game;
use crate::plugin_events::{PreSpawn, pre_spawn};
use crate::stats::Kind;
use magnetite_command::rules::id as rule;
use magnetite_entity::Rng;
use magnetite_entity::birth::SpawnReason;

/// Timers of the world spawners.
#[derive(Default)]
pub(crate) struct Spawners {
    next_phantom: u64,
    next_patrol: u64,
    /// Hives known to hold bees.
    pub(crate) hives: std::collections::HashMap<[i32; 3], i32>,
    /// The wandering trader spawner.
    pub(crate) trader: crate::traders::TraderSpawner,
    /// The cat spawner and the village siege.
    pub(crate) village: crate::mob_world::VillageSpawners,
}

fn dark(game: &Game) -> bool {
    game.world_info().sky_darken >= 4
}

fn empty(game: &Game, p: [i32; 3]) -> bool {
    magnetite_data::blocks::is_air_state(game.bs(p))
}

// Players that may be hunted.
fn players(game: &Game) -> Vec<(i32, [i32; 3], i32)> {
    let rest = magnetite_data::registries::CUSTOM_STAT
        .id("minecraft:time_since_rest")
        .map_or(-1, |i| i as i32);
    let mut out = Vec::new();
    for (&id, _) in game.world_views() {
        // Safe because this runs on the tick thread outside the stages.
        let Some(e) = (unsafe { game.entities.get_shared(id) }) else {
            continue;
        };
        let Some(p) = e.player() else {
            continue;
        };
        if e.dead
            || !matches!(
                p.game_mode,
                magnetite_command::GameMode::Survival | magnetite_command::GameMode::Adventure
            )
        {
            continue;
        }
        let pos = [
            e.pos.x.floor() as i32,
            e.pos.y.floor() as i32,
            e.pos.z.floor() as i32,
        ];
        out.push((id, pos, p.stats.get(Kind::Custom, rest)));
    }
    out
}

/// Runs the phantom and patrol spawners once per tick.
pub(crate) fn tick(game: &mut Game) {
    crate::mob_world::tick(game);
    let r = &game.world.cmd.rules;
    let monsters = r.bool(rule::SPAWN_MOBS) && r.bool(rule::SPAWN_MONSTERS);
    let phantoms = r.bool(rule::SPAWN_PHANTOMS);
    let patrols = r.bool(rule::SPAWN_PATROLS);
    let difficulty = crate::survival::rules::difficulty() as i32;
    if !monsters || difficulty == 0 || game.dims.active != 0 {
        return;
    }
    let mut rng = Rng::new(game.tick.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5bd1);
    if game.tick >= game.spawners.next_phantom {
        game.spawners.next_phantom = game.tick + (60 + rng.next_int(60)) as u64 * 20;
        if phantoms && dark(game) {
            spawn_phantoms(game, &mut rng, difficulty);
        }
    }
    if game.tick >= game.spawners.next_patrol {
        game.spawners.next_patrol = game.tick + 12000 + rng.next_int(1200) as u64;
        if patrols && !dark(game) && rng.next_int(5) == 0 {
            spawn_patrol(game, &mut rng, difficulty);
        }
    }
}

// Phantoms appear above players who went too long without sleeping.
fn spawn_phantoms(game: &mut Game, rng: &mut Rng, difficulty: i32) {
    for (player, pos, since_rest) in players(game) {
        let sees_sky = (pos[1]..pos[1] + 64).all(|y| empty(game, [pos[0], y, pos[2]]));
        if pos[1] < 63 || !sees_sky || difficulty as f32 + 0.5 <= rng.next_float() * 3.0 {
            continue;
        }
        if rng.next_int(since_rest.max(1)) < 72000 {
            continue;
        }
        let at = [
            pos[0] - 10 + rng.next_int(21),
            pos[1] + 20 + rng.next_int(15),
            pos[2] - 10 + rng.next_int(21),
        ];
        if !empty(game, at) {
            continue;
        }
        let uuid = game.ent(player).map(|p| p.uuid);
        for _ in 0..1 + rng.next_int(difficulty + 1) {
            match pre_spawn("minecraft:phantom", at, SpawnReason::Natural, Some(player)) {
                PreSpawn::Try => {}
                PreSpawn::Cancelled => continue,
                PreSpawn::Abort => break,
            }
            let id = game.spawn_kind(
                "minecraft:phantom",
                [at[0] as f64 + 0.5, at[1] as f64, at[2] as f64 + 0.5],
                SpawnReason::Natural,
            );
            // Paper remembers the player a phantom came for.
            if let (Some(u), Some(e)) = (uuid, id.and_then(|id| game.entities.get_mut(id))) {
                let (hi, lo) = u.as_u64_pair();
                let ints = vec![(hi >> 32) as i32, hi as i32, (lo >> 32) as i32, lo as i32];
                e.nbt_rest.get_or_insert_with(Default::default).insert(
                    "Paper.SpawningEntity".into(),
                    magnetite_nbt::Tag::IntArray(ints),
                );
            }
        }
    }
}

// A pillager patrol walks in near a random player.
fn spawn_patrol(game: &mut Game, rng: &mut Rng, difficulty: i32) {
    let list = players(game);
    if list.is_empty() {
        return;
    }
    let (_, pos, _) = list[rng.next_int(list.len() as i32) as usize];
    let dx = (24 + rng.next_int(24)) * if rng.next_int(2) == 0 { -1 } else { 1 };
    let dz = (24 + rng.next_int(24)) * if rng.next_int(2) == 0 { -1 } else { 1 };
    let (x, z) = (pos[0] + dx, pos[2] + dz);
    let (min_y, max_y) = magnetite_data::dims::y_range(game.dims.active);
    let Some(y) = (min_y..=max_y).rev().find(|&y| !empty(game, [x, y, z])) else {
        return;
    };
    let at = [x as f64 + 0.5, (y + 1) as f64, z as f64 + 0.5];
    for i in 0..difficulty + 2 {
        let id = game.spawn_kind(
            "minecraft:pillager",
            [
                at[0] + rng.next_int(5) as f64 - 2.0,
                at[1],
                at[2] + rng.next_int(5) as f64 - 2.0,
            ],
            SpawnReason::Patrol,
        );
        // The patrol walks toward a point far past the player.
        if let Some(m) = id
            .and_then(|id| game.entities.get_mut(id))
            .and_then(|e| e.mob_mut())
        {
            m.x.raid_goal = Some(magnetite_entity::Vec3::new(
                f64::from(pos[0] - dx * 6),
                f64::from(pos[1]),
                f64::from(pos[2] - dz * 6),
            ));
        }
        // The patrol captain leads and wears the ominous banner.
        if i == 0
            && let Some(e) = id.and_then(|id| game.entities.get_mut(id))
        {
            e.set_equipment(
                magnetite_entity::mob::equip::HEAD,
                magnetite_entity::mob::equip::ominous_banner(),
            );
            e.nbt_rest
                .get_or_insert_with(Default::default)
                .insert("PatrolLeader".into(), magnetite_nbt::Tag::from(true));
        }
    }
}
