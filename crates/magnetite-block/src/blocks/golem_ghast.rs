// Dried ghast blocks that hydrate into ghastlings.

use super::util::{keep_water, waterlog_from};
use crate::behaviour::{Behaviour, PlaceContext, UseContext, UseResult};
use crate::level::{Dir, Level, Pos, center, flags};
use crate::plugin::{fades, kinds, player_change_block, set_if};
use crate::state::{self, flag, int, with, with_int};
use crate::ticking::fluid::fluid_of;
use crate::update::set_block;
use magnetite_entity::birth::{SpawnReason, spawn_reason};
use magnetite_nbt::{Compound, Tag};
use magnetite_world::BlockEntity;

/// Ticks between hydration steps.
pub const HYDRATION_TICK_DELAY: i32 = 5000;
/// Hydration level at which a ghastling hatches.
pub const MAX_HYDRATION: i32 = 3;
/// Statue poses in vanilla order.
pub const POSES: [&str; 4] = ["standing", "sitting", "running", "star"];

/// Yaw a horizontal facing looks along.
pub fn facing_yaw(state: u32) -> f32 {
    match state::prop(state, "facing") {
        Some("west") => 90.0,
        Some("north") => 180.0,
        Some("east") => 270.0,
        _ => 0.0,
    }
}

fn block_change(level: &mut dyn Level, pos: Pos, state: u32, by: Option<i32>) {
    crate::game_event(level, crate::GameEvent::BlockChange, pos, by, Some(state));
}

fn facing_opposite(level: &dyn Level, ctx: &PlaceContext, default: u32) -> u32 {
    let dir = ctx.horizontal_facing().opposite();
    let name = match dir {
        Dir::North => "north",
        Dir::South => "south",
        Dir::West => "west",
        _ => "east",
    };
    waterlog_from(level, ctx.pos, with(default, "facing", name))
}

pub struct DriedGhast;

impl DriedGhast {
    // The block goes and a baby happy ghast takes its place.
    fn spawn_ghastling(level: &mut dyn Level, state: u32, pos: Pos) {
        crate::update::remove_block(level, pos, false);
        let yaw = facing_yaw(state);
        let at = [
            f64::from(pos[0]) + 0.5,
            f64::from(pos[1]),
            f64::from(pos[2]) + 0.5,
        ];
        let mut data = Compound::new();
        data.insert("Age".into(), Tag::Int(-24_000));
        data.insert(
            "Rotation".into(),
            Tag::List(vec![Tag::Float(yaw), Tag::Float(0.0)]),
        );
        spawn_reason(&mut data, SpawnReason::Rehydration);
        level.spawn_entity("minecraft:happy_ghast", at, data);
        level.sound(at, "entity.ghastling.spawn", 1.0, 1.0);
    }
}

impl Behaviour for DriedGhast {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(facing_opposite(level, ctx, default))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        state
    }
    fn is_randomly_ticking(&self, _state: u32) -> bool {
        true
    }
    fn random_tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let block = state::block_id(state);
        if (flag(state, "waterlogged") || int(state, "hydration") > 0)
            && !level.has_scheduled_tick(pos, block)
        {
            level.schedule_tick(pos, block, HYDRATION_TICK_DELAY, 0);
        }
    }
    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let hydration = int(state, "hydration");
        if flag(state, "waterlogged") {
            if hydration < MAX_HYDRATION {
                let wetter = with_int(state, "hydration", hydration + 1);
                let grows = kinds::BLOCK_GROW;
                if set_if(level, grows, pos, wetter, flags::CLIENTS) {
                    level.sound(center(pos), "block.dried_ghast.transition", 1.0, 1.0);
                    block_change(level, pos, state, None);
                }
            } else if fades(pos, crate::dflt!("minecraft:water")) {
                Self::spawn_ghastling(level, state, pos);
            }
        } else if hydration > 0 {
            set_block(
                level,
                pos,
                with_int(state, "hydration", hydration - 1),
                flags::CLIENTS,
            );
            block_change(level, pos, state, None);
        }
    }
    fn placed_by(&self, level: &mut dyn Level, state: u32, pos: Pos, _player: Option<i32>) {
        let sound = if flag(state, "waterlogged") {
            "block.dried_ghast.place_in_water"
        } else {
            "block.dried_ghast.place"
        };
        level.sound(center(pos), sound, 1.0, 1.0);
    }
}

/// Plays the sound of a dried ghast that water just flowed into.
pub fn dried_ghast_soaked(level: &mut dyn Level, state: u32, pos: Pos) {
    if state::name(state) == "minecraft:dried_ghast" {
        level.sound(center(pos), "block.dried_ghast.place_in_water", 1.0, 1.0);
    }
}

/// Copper golem statue.
pub struct Statue;

/// True for an unwaxed statue that still weathers.
fn weathering(state: u32) -> bool {
    !state::name(state).starts_with("minecraft:waxed_")
}

/// True for the unwaxed statue without any oxidation.
fn unaffected(state: u32) -> bool {
    state::name(state) == "minecraft:copper_golem_statue"
}

fn is_axe(item: i32) -> bool {
    crate::items::stack::item_in_tag("minecraft:axes", item)
}

fn is_item(item: i32, name: &str) -> bool {
    magnetite_data::registries::ITEM.name(item as u32) == Some(name)
}

/// The next statue pose.
pub fn next_pose(pose: &str) -> &'static str {
    let i = POSES.iter().position(|p| *p == pose).unwrap_or(0);
    POSES[(i + 1) % POSES.len()]
}

impl Statue {
    // A click cycles the pose when plugins allow it.
    fn update_pose(level: &mut dyn Level, state: u32, pos: Pos, player: i32) -> UseResult {
        let pose = state::prop(state, "copper_golem_pose").unwrap_or("standing");
        let next = with(state, "copper_golem_pose", next_pose(pose));
        if player_change_block(player, pos, next) {
            return UseResult::Pass;
        }
        level.sound(center(pos), "entity.copper_golem_become_statue", 1.0, 1.0);
        set_block(level, pos, next, flags::ALL);
        crate::game_event(
            level,
            crate::GameEvent::BlockChange,
            pos,
            Some(player),
            Some(next),
        );
        UseResult::Success
    }

    // An axe brings an unoxidised statue back to life.
    fn revive(level: &mut dyn Level, state: u32, pos: Pos) {
        let mut data = Compound::new();
        let yaw = facing_yaw(state);
        data.insert(
            "Rotation".into(),
            Tag::List(vec![Tag::Float(yaw), Tag::Float(0.0)]),
        );
        data.insert("weather_state".into(), Tag::String("unaffected".into()));
        if let Some(name) = level.block_entity(pos).and_then(|be| statue_name(&be.data)) {
            data.insert("CustomName".into(), name);
        }
        let at = [
            f64::from(pos[0]) + 0.5,
            f64::from(pos[1]),
            f64::from(pos[2]) + 0.5,
        ];
        spawn_reason(&mut data, SpawnReason::Reanimate);
        level.spawn_entity("minecraft:copper_golem", at, data);
        level.sound(at, "entity.copper_golem.spawn", 1.0, 1.0);
        level.remove_block_entity(pos);
        crate::update::remove_block(level, pos, false);
    }
}

/// The custom name a statue keeps from its golem.
pub fn statue_name(data: &Compound) -> Option<Tag> {
    data.get("components")
        .and_then(Tag::as_compound)
        .and_then(|c| c.get("minecraft:custom_name"))
        .cloned()
}

impl Behaviour for Statue {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        Some(facing_opposite(level, ctx, default))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _dir: Dir,
        _npos: Pos,
        _n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        state
    }
    fn use_item_on(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        let item = if ctx.item.is_empty() {
            -1
        } else {
            ctx.item.item
        };
        if is_axe(item) {
            if unaffected(state) {
                let rest = fluid_of(state).map_or(0, |f| f.legacy_block());
                if player_change_block(ctx.player, pos, rest) {
                    return UseResult::Pass;
                }
                crate::items::hurt_held(level, ctx, 1);
                Self::revive(level, state, pos);
                return UseResult::Success;
            }
            // Other statues leave the axe to scrape or unwax them.
            return UseResult::Pass;
        }
        if weathering(state) && is_item(item, "minecraft:honeycomb") {
            return UseResult::Pass;
        }
        Self::update_pose(level, state, pos, ctx.player)
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        Self::update_pose(level, state, pos, ctx.player)
    }
    fn analog_output(&self, _level: &dyn Level, state: u32, _pos: Pos) -> Option<i32> {
        let pose = state::prop(state, "copper_golem_pose").unwrap_or("standing");
        Some(POSES.iter().position(|p| *p == pose).unwrap_or(0) as i32 + 1)
    }
    fn new_block_entity(&self, state: u32) -> Option<BlockEntity> {
        super::attached::default_entity(state)
    }
    fn affect_neighbors_after_removal(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _moved: bool,
    ) {
        crate::update::update_neighbour_for_output_signal(level, pos, state::block_id(state));
    }
}

#[cfg(test)]
#[path = "golem_ghast_tests.rs"]
mod tests;
