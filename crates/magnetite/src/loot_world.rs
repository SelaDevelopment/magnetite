// The world a loot roll on this thread happens in.

use crate::blocks::WorldInfo;
use crate::environment::{Moment, check_holds};
use crate::game::{Game, Shared};
use crate::host::GameHost;
use crate::host_loot_env::{Damage, Facts, People, PluginEnv};
use crate::maps::Maps;
use crate::spawning::original::chunk_biome;
use crate::world_access;
use magnetite_entity::enchant_fx::EnchantContext;
use magnetite_entity::loot::{LootEnv, LootExtra, mob_env};
use magnetite_entity::{LootContext, Vec3};
use magnetite_lattice::{LeaseChunks, TileLease};
use magnetite_text::Component;
use magnetite_world::ChunkPos;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::sync::Arc;

/// The world clock with the rain and thunder levels.
#[derive(Clone, Copy, Default)]
pub(crate) struct Sky {
    ticks: i64,
    rain: f32,
    thunder: f32,
}

impl Sky {
    // What a dimension shows its attributes.
    fn over(self, dim: u8) -> Moment {
        Moment {
            ticks: self.ticks,
            weather: crate::dimension::has_weather(dim)
                .then_some((self.rain, self.thunder * self.rain)),
        }
    }
}

// The tile a worker thread runs.
#[derive(Clone, Copy)]
struct Tile {
    dim: u8,
    sky: Sky,
    chunks: LeaseChunks<'static>,
    host: &'static GameHost,
}

thread_local! {
    static TILE: Cell<Option<Tile>> = const { Cell::new(None) };
    // The sky as the Server thread last saw it.
    static SKY: Cell<Sky> = const { Cell::new(Sky { ticks: 0, rain: 0.0, thunder: 0.0 }) };
    // The maps of the game this thread ticks.
    static MAPS: RefCell<Option<Maps>> = const { RefCell::new(None) };
}

/// Lets rolls without a world of their own reach the one this thread works in.
pub(crate) fn install() {
    magnetite_entity::loot::set_attribute_check(check_here);
    magnetite_entity::explore::set_drawer(crate::atlas::draw);
}

/// Remembers the sky for rolls on this thread outside the main window.
pub(crate) fn note(sky: Sky, maps: &Maps) {
    SKY.set(sky);
    MAPS.with_borrow_mut(|m| {
        if !m.as_ref().is_some_and(|m| Arc::ptr_eq(m, maps)) {
            *m = Some(maps.clone());
        }
    });
}

/// The world and the maps of a roll on this thread.
pub(crate) fn here() -> Option<(u8, Maps)> {
    match TILE.get() {
        Some(t) => Some((t.dim, t.host.maps.get()?.clone())),
        None => Some((world_access::active(), MAPS.with_borrow(Clone::clone)?)),
    }
}

/// Keeps the tile of a worker known.
pub(crate) struct TileGuard(Option<Tile>);

impl Drop for TileGuard {
    fn drop(&mut self) {
        TILE.set(self.0);
    }
}

/// Marks the tile this worker rolls loot in until the guard drops.
pub(crate) fn enter(shared: &Shared<'_>, lease: &TileLease<'_>) -> TileGuard {
    // Safe because the guard drops before the stage gives the lease back.
    let chunks: LeaseChunks<'static> = unsafe { std::mem::transmute(lease.view()) };
    // Safe for the same reason.
    let host: &'static GameHost = unsafe { &*std::ptr::from_ref(shared.host) };
    TileGuard(TILE.replace(Some(Tile {
        dim: shared.world.dim,
        sky: sky_of(&shared.world),
        chunks,
        host,
    })))
}

fn sky_of(info: &WorldInfo) -> Sky {
    Sky {
        ticks: info.day_time,
        rain: info.storm[0],
        thunder: info.storm[1],
    }
}

/// The clock and weather block code sees in its world.
pub(crate) fn moment(info: &WorldInfo) -> Moment {
    sky_of(info).over(info.dim)
}

// Tests a check for a roll that only names its origin.
fn check_here(check: &Value, at: Option<[f64; 3]>) -> bool {
    let Some(t) = TILE.get() else {
        return check_in(world_access::active(), check, at);
    };
    let biome = |p: [i32; 3]| {
        // Safe because this worker owns the lease and changes no chunk while it rolls.
        let c = unsafe { t.chunks.chunk(ChunkPos::new(p[0] >> 4, p[2] >> 4)) };
        chunk_biome(c.ok()??, p)
    };
    check_holds(check, at, Some((t.dim, t.sky.over(t.dim))), &biome)
}

/// The regional difficulty multiplier at a place.
pub(crate) fn special_at(dim: u8, at: Vec3) -> f32 {
    let p = ChunkPos::of_block(at.x, at.z);
    let (ticks, lived) = match TILE.get() {
        Some(t) => {
            // Safe because this worker owns the lease and changes no chunk while it rolls.
            let c = unsafe { t.chunks.chunk(p) };
            let lived = c.ok().flatten().map(|c| c.meta.inhabited_time);
            (t.sky.ticks, lived)
        }
        None => {
            let sky = world_access::game(|g| g.sky(dim)).unwrap_or_else(|| SKY.get());
            let lived = world_access::with_chunk(dim, [p.x, p.z], |c| c.meta.inhabited_time);
            (sky.ticks, lived.ok())
        }
    };
    crate::mob_world::special_multiplier(dim, ticks, lived.unwrap_or(0))
}

/// The biome this thread reads at a block.
pub(crate) fn biome_at(dim: u8, p: [i32; 3]) -> Option<u32> {
    let at = ChunkPos::new(p[0] >> 4, p[2] >> 4);
    match TILE.get() {
        // Safe because this worker owns the lease and changes no chunk while it rolls.
        Some(t) => chunk_biome(unsafe { t.chunks.chunk(at) }.ok()??, p),
        None => world_access::with_chunk(dim, [at.x, at.z], |c| chunk_biome(c, p)).ok()?,
    }
}

/// Tests a check in a world the Server thread can read.
pub(crate) fn check_in(dim: u8, check: &Value, at: Option<[f64; 3]>) -> bool {
    let sky = world_access::game(|g| g.sky(dim)).unwrap_or_else(|| SKY.get());
    let biome = |p: [i32; 3]| {
        let read = world_access::with_chunk(dim, [p[0] >> 4, p[2] >> 4], |c| chunk_biome(c, p));
        read.ok().flatten()
    };
    check_holds(check, at, Some((dim, sky.over(dim))), &biome)
}

/// A world of the game for rolls between the stages.
pub(crate) struct GameWorld<'a>(pub &'a Game, pub u8);

impl magnetite_entity::loot::LootWorld for GameWorld<'_> {
    fn biome(&self, pos: [i32; 3]) -> Option<String> {
        let id = self.0.biome_in(self.1, pos)?;
        magnetite_data::biomes::name_of(id).map(magnetite_data::biomes::full)
    }

    fn attribute_check(&self, check: &Value, at: Option<[f64; 3]>) -> Option<bool> {
        Some(self.0.attribute_check(self.1, check, at))
    }

    fn fill_text(&self, who: i32, text: &Component) -> Option<Component> {
        self.0.fill_text_for(who, text)
    }

    fn condition(
        &self,
        kind: &str,
        condition: &Value,
        ctx: &EnchantContext<'_>,
        level: i32,
    ) -> Option<bool> {
        let facts = Facts {
            origin: ctx.origin,
            damage: ctx.attack.map(|a| Damage {
                kind: a.damage.clone(),
                causing: None,
                direct: None,
            }),
            tool: ctx.tool.cloned(),
            state: ctx.state,
            enchantment_level: Some(level),
            enchantment_active: ctx.active,
            ..Default::default()
        };
        let roll = LootContext {
            this: ctx.this,
            origin: ctx.origin,
            world: Some(self),
            ..Default::default()
        };
        let mut rng = crate::host_loot::fresh();
        let extra = LootExtra::default();
        let mut env = PluginEnv {
            mob: &mut mob_env(&roll, &extra, ctx.attack, &mut rng),
            facts: &facts,
            people: &People::of_hit(ctx),
            game: Some(self.0),
            dim: self.1,
            random: None,
            head: None,
        };
        env.context_condition(kind, condition)
    }
}

impl Game {
    /// The clock and weather of a world.
    pub(crate) fn sky(&self, dim: u8) -> Sky {
        let w = self.world.sky_of(crate::dimension::name(dim)).1;
        Sky {
            ticks: self.day_time_of(dim),
            rain: w.rain_level,
            thunder: w.thunder_level,
        }
    }

    /// Clock and weather the active dimension shows its attributes.
    pub(crate) fn moment(&self) -> Moment {
        self.moment_in(self.dims.active)
    }

    /// Clock and weather a world shows its attributes.
    pub(crate) fn moment_in(&self, dim: u8) -> Moment {
        self.sky(dim).over(dim)
    }

    // Id of the biome at a position in a loaded dimension.
    fn biome_in(&self, dim: u8, p: [i32; 3]) -> Option<u32> {
        if dim == self.dims.active {
            let zoom = magnetite_worldgen::biome::obfuscate_seed(self.world_seed(dim));
            return self.level_biome(zoom, p);
        }
        let (chunks, _) = self.peek_world_gen(dim)?;
        let cell = chunks.get(&ChunkPos::new(p[0] >> 4, p[2] >> 4))?;
        // Safe because this runs on the tick thread outside the stages.
        chunk_biome(unsafe { cell.get() }, p)
    }

    /// Tests an environment attribute check at a position in a loaded dimension.
    pub(crate) fn attribute_check(&self, dim: u8, check: &Value, at: Option<[f64; 3]>) -> bool {
        let biome = |p: [i32; 3]| self.biome_in(dim, p);
        check_holds(check, at, Some((dim, self.sky(dim).over(dim))), &biome)
    }
}

#[cfg(test)]
#[path = "loot_world_tests.rs"]
mod tests;
