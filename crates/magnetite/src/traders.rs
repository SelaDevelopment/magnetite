// Wandering traders and their llamas.

use crate::dimension::OVERWORLD;
use crate::game::Game;
use crate::mob_world::add_finished;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::pre_spawn::pre_spawn;
use magnetite_entity::{Rng, Vec3, entity_rng, new_mob};
use magnetite_nbt::{Compound, Tag};
use std::path::{Path, PathBuf};

/// Timers of the wandering trader spawner.
pub(crate) struct TraderSpawner {
    loaded: bool,
    dirty: bool,
    tick_delay: i32,
    spawn_delay: i32,
    spawn_chance: i32,
    rng: Rng,
}

impl Default for TraderSpawner {
    fn default() -> Self {
        Self {
            loaded: false,
            dirty: false,
            tick_delay: 1200,
            spawn_delay: 24000,
            spawn_chance: 25,
            rng: entity_rng(),
        }
    }
}

fn data_file(root: &Path, dim: u8) -> PathBuf {
    root.join(crate::worlds::folder(dim))
        .join("data/minecraft/wandering_trader.dat")
}

impl TraderSpawner {
    fn load(&mut self, root: &Path, dim: u8) {
        self.loaded = true;
        let mut places = vec![data_file(root, dim)];
        if dim == OVERWORLD {
            places.push(root.join("data/minecraft/wandering_trader.dat"));
            places.push(root.join("data/wandering_trader.dat"));
        }
        let file = places.iter().find_map(|p| crate::storage::read_file(p));
        let Some(data) = file.and_then(|c| c.get("data").and_then(Tag::as_compound).cloned())
        else {
            return;
        };
        let int = |k: &str, d: i32| data.get(k).and_then(Tag::as_i64).map_or(d, |v| v as i32);
        self.spawn_delay = int("spawn_delay", 24000);
        self.spawn_chance = int("spawn_chance", 25);
    }

    // The contents to write when they changed.
    fn take_save(&mut self) -> Option<Compound> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        let mut data = Compound::new();
        data.insert("spawn_delay".into(), Tag::Int(self.spawn_delay));
        data.insert("spawn_chance".into(), Tag::Int(self.spawn_chance));
        let mut c = Compound::new();
        c.insert("data".into(), Tag::Compound(data));
        c.insert(
            "DataVersion".into(),
            Tag::Int(magnetite_data::version::DATA_VERSION),
        );
        Some(c)
    }
}

/// Counts down to the next trader once a minute.
pub(crate) fn tick(game: &mut Game) {
    if !crate::spawners::special(game) {
        return;
    }
    count_down(game);
    let file = data_file(&game.store.root, game.dims.active);
    if let Some(tag) = game.dims.cur.spawners.trader.take_save() {
        game.store.files.write(file, tag, false);
    }
}

fn count_down(game: &mut Game) {
    let s = &mut game.dims.cur.spawners.trader;
    if !s.loaded {
        let root = game.store.root.clone();
        let dim = game.dims.active;
        game.dims.cur.spawners.trader.load(&root, dim);
    }
    let rules = &game.world.cmd.rules;
    if !rules.bool(magnetite_command::rules::id::SPAWN_WANDERING_TRADERS) {
        return;
    }
    let s = &mut game.dims.cur.spawners.trader;
    s.tick_delay -= 1;
    if s.tick_delay > 0 {
        return;
    }
    s.tick_delay = 1200;
    s.spawn_delay -= 1200;
    s.dirty = true;
    if s.spawn_delay > 0 {
        return;
    }
    s.spawn_delay = 24000;
    let chance = s.spawn_chance;
    s.spawn_chance = (chance + 25).clamp(25, 75);
    if s.rng.next_int(100) <= chance && spawn(game) {
        game.dims.cur.spawners.trader.spawn_chance = 25;
    }
}

// Highest block that stops movement or holds fluid.
fn surface(game: &Game, x: i32, z: i32) -> i32 {
    let (min_y, max_y) = magnetite_data::dims::y_range(game.dims.active);
    for y in (min_y..=max_y).rev() {
        let s = game.bs([x, y, z]);
        let leaves =
            magnetite_data::blocks::block_of_state(s).is_some_and(|b| b.name.ends_with("_leaves"));
        let blocks = !magnetite_data::blocks::collision_boxes(s).is_empty()
            || magnetite_data::blocks::fluid(s) != magnetite_data::blocks::Fluid::None;
        if blocks && !leaves {
            return y + 1;
        }
    }
    min_y
}

// A ground spot a trader can stand on.
fn ground_ok(game: &Game, p: [i32; 3]) -> bool {
    let below = game.bs([p[0], p[1] - 1, p[2]]);
    let clear = |q: [i32; 3]| {
        let s = game.bs(q);
        magnetite_data::blocks::collision_boxes(s).is_empty()
            && magnetite_data::blocks::fluid(s) == magnetite_data::blocks::Fluid::None
    };
    magnetite_data::blocks::is_solid(below) && clear(p) && clear([p[0], p[1] + 1, p[2]])
}

fn find_spot(game: &mut Game, around: [i32; 3], radius: i32) -> Option<[i32; 3]> {
    for _ in 0..10 {
        let x = around[0] + game.dims.cur.spawners.trader.rng.next_int(radius * 2) - radius;
        let z = around[2] + game.dims.cur.spawners.trader.rng.next_int(radius * 2) - radius;
        let y = surface(game, x, z);
        if ground_ok(game, [x, y, z]) {
            return Some([x, y, z]);
        }
    }
    None
}

// Room for a trader at a spot.
fn has_space(game: &Game, p: [i32; 3]) -> bool {
    (0..=1).all(|dx| {
        (0..=2).all(|dy| {
            (0..=1).all(|dz| {
                magnetite_data::blocks::collision_boxes(game.bs([p[0] + dx, p[1] + dy, p[2] + dz]))
                    .is_empty()
            })
        })
    })
}

fn bottom(p: [i32; 3]) -> Vec3 {
    Vec3::new(p[0] as f64 + 0.5, p[1] as f64, p[2] as f64 + 0.5)
}

// Places a trader near a random player and its bell.
fn spawn(game: &mut Game) -> bool {
    let players: Vec<[i32; 3]> = game
        .world_views()
        .filter_map(|(&id, _)| game.entities.published(id).map(|p| p.read()))
        .filter(|s| s.alive)
        .map(|s| [s.x.floor() as i32, s.y.floor() as i32, s.z.floor() as i32])
        .collect();
    if players.is_empty() {
        return true;
    }
    let pick = game
        .dims
        .cur
        .spawners
        .trader
        .rng
        .next_int(players.len() as i32) as usize;
    let player = players[pick];
    if game.dims.cur.spawners.trader.rng.next_int(10) != 0 {
        return false;
    }
    let bell = game
        .dims
        .cur
        .pois
        .in_range(|t| t.name == "minecraft:meeting", player, 48)
        .first()
        .map(|r| r.pos);
    let reference = bell.unwrap_or(player);
    let Some(at) = find_spot(game, reference, 48) else {
        return false;
    };
    if !has_space(game, at) {
        return false;
    }
    let biome = crate::world_tick::biome_at(&game.chunks, at).map_or("", |b| b.name.as_str());
    if biome == "minecraft:the_void" {
        return false;
    }
    let Some(kind) = magnetite_data::entities::by_name("minecraft:wandering_trader") else {
        return false;
    };
    if !pre_spawn(kind.name, at, SpawnReason::Natural, None).allowed() {
        return false;
    }
    let Some(mut trader) = new_mob(0, kind, bottom(at), entity_rng()) else {
        return false;
    };
    trader.set_trader_plan(48000, Some(reference));
    trader.set_mob_home(Some((reference, 16)));
    trader.birth.reason = SpawnReason::Natural;
    let mut fx = Vec::new();
    trader.first_voice(&mut fx);
    let Some(trader_id) = add_finished(game, trader) else {
        return false;
    };
    game.apply_effects(fx);
    for _ in 0..2 {
        let Some(spot) = find_spot(game, at, 4) else {
            continue;
        };
        let Some(lk) = magnetite_data::entities::by_name("minecraft:trader_llama") else {
            continue;
        };
        if !pre_spawn(lk.name, spot, SpawnReason::Natural, None).allowed() {
            continue;
        }
        if let Some(mut llama) = new_mob(0, lk, bottom(spot), entity_rng()) {
            llama.birth.reason = SpawnReason::Natural;
            let mut fx = Vec::new();
            llama.first_voice(&mut fx);
            let Some(id) = add_finished(game, llama) else {
                continue;
            };
            let save = game.lead_save(trader_id);
            if let Some(l) = game.entities.get_mut(id) {
                l.leash_to(trader_id, &mut fx);
                l.leash_save = save;
            }
            game.apply_effects(fx);
        }
    }
    true
}
