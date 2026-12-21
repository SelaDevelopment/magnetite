// World spawners that run on a timer.

use crate::dimension::OVERWORLD;
use crate::game::Game;
use crate::mob_world::GameSpawn;
use crate::plugin_events::{PreSpawn, pre_spawn};
use crate::spawning::rules::SpawnLevel;
use crate::stats::Kind;
use crate::worlds::Source;
use magnetite_command::rules::id as rule;
use magnetite_entity::Rng;
use magnetite_entity::birth::SpawnReason;

/// Timers of the world spawners.
#[derive(Default)]
pub(crate) struct Spawners {
    next_phantom: u64,
    next_patrol: u64,
    /// Hives known to hold bees.
    pub(crate) hives: std::collections::HashSet<[i32; 3]>,
    /// The wandering trader spawner.
    pub(crate) trader: crate::traders::TraderSpawner,
    /// The cat spawner and the village siege.
    pub(crate) village: crate::mob_world::VillageSpawners,
}

/// True for the overworld and worlds plugins made.
pub(crate) fn special(game: &Game) -> bool {
    let dim = game.dims.active;
    dim == OVERWORLD
        || game
            .worlds
            .get(dim)
            .is_some_and(|d| d.source == Source::Plugin)
}

fn dark(game: &Game) -> bool {
    game.world_info().sky_darken >= 4
}

// True where a phantom may appear.
fn empty(game: &Game, p: [i32; 3]) -> bool {
    let kind = magnetite_data::entities::by_name("minecraft:phantom");
    kind.is_some_and(|k| crate::spawning::rules::empty_spawn_block(game.bs(p), k))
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
    let monsters = r.bool(rule::SPAWN_MOBS) && game.mob_spawn.plugin.allows(true);
    let phantoms = r.bool(rule::SPAWN_PHANTOMS);
    let patrols = r.bool(rule::SPAWN_PATROLS);
    let difficulty = crate::survival::rules::difficulty() as i32;
    if !special(game) {
        return;
    }
    let monsters = monsters && difficulty != 0;
    let mut rng = Rng::new(game.tick.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5bd1);
    let now = game.tick;
    let timers = &mut game.dims.cur.spawners;
    // A spawner that is off stops its clock.
    if !(monsters && phantoms) {
        timers.next_phantom += 1;
    } else if now >= timers.next_phantom {
        timers.next_phantom = now + (60 + rng.next_int(60)) as u64 * 20;
        if game.world_info().sky_darken >= 5 || !has_sky(game) {
            spawn_phantoms(game, &mut rng, difficulty);
        }
    }
    let timers = &mut game.dims.cur.spawners;
    if !(monsters && patrols) {
        timers.next_patrol += 1;
    } else if now >= timers.next_patrol {
        timers.next_patrol = now + 12000 + rng.next_int(1200) as u64;
        if !dark(game) && rng.next_int(5) == 0 {
            crate::patrols::spawn(game, &mut rng);
        }
    }
}

fn has_sky(game: &Game) -> bool {
    magnetite_data::dims::type_of(game.dims.active).has_skylight
}

// Phantoms appear above players who went too long without sleeping.
fn spawn_phantoms(game: &mut Game, rng: &mut Rng, difficulty: i32) {
    for (player, pos, since_rest) in players(game) {
        let open = || GameSpawn::new(game).sky(pos) >= 15;
        if has_sky(game) && (pos[1] < game.sea_level() || !open()) {
            continue;
        }
        if crate::mob_world::difficulty_at(game, pos) <= rng.next_float() * 3.0 {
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
