// Beds, sleeping, the night skip and respawn points.

use super::{SpawnPoint, rules, set_meta, state};
use crate::game::{Game, GameEntity};
use crate::packets::PlayerCtx;
use magnetite_command::GameMode;
use magnetite_command::server::changed;
use magnetite_data::entity_data::{entity, living_entity};
use magnetite_protocol::packets::play::SystemChat;
use magnetite_protocol::types::{BlockPos, MetaValue};
use magnetite_text::Component;

const SLEEP_POSE: i32 = 2;
const STAND_POSE: i32 = 0;

/// Starts sleeping in the bed at a position, which also sets the respawn point.
pub(crate) fn sleep(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3]) {
    if crate::plugin_events::bed_enter(ctx.id, pos) {
        return;
    }
    set_spawn(ctx, pos);
    crate::stats::custom(ctx.player, "minecraft:sleep_in_bed", 1);
    let e = &mut *ctx.player;
    e.pos = magnetite_entity::Vec3::new(
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 0.0625,
        pos[2] as f64 + 0.5,
    );
    e.vel = magnetite_entity::Vec3::ZERO;
    e.needs_sync = true;
    set_meta(e, entity::DATA_POSE.index, MetaValue::Pose(SLEEP_POSE));
    set_meta(
        e,
        living_entity::SLEEPING_POS_ID.index,
        MetaValue::OptionalBlockPos(Some(BlockPos {
            x: pos[0],
            y: pos[1],
            z: pos[2],
        })),
    );
    if let Some(st) = state(e) {
        st.sleeping = Some(pos);
        st.sleep_ticks = 0;
    }
    crate::advancements::fire(e, "minecraft:slept_in_bed", Vec::new);
}

/// Stops sleeping, for the leave bed packet, damage and morning.
pub(crate) fn wake(e: &mut GameEntity) {
    if state(e).is_none_or(|s| s.sleeping.is_none()) {
        return;
    }
    set_meta(e, entity::DATA_POSE.index, MetaValue::Pose(STAND_POSE));
    set_meta(
        e,
        living_entity::SLEEPING_POS_ID.index,
        MetaValue::OptionalBlockPos(None),
    );
    if let Some(st) = state(e) {
        st.sleeping = None;
        st.sleep_ticks = 0;
    }
    e.needs_sync = true;
}

/// Sets the respawn point to a bed or anchor, telling the player when it changed.
pub(crate) fn set_spawn(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3]) {
    let angle = ctx.player.yaw;
    let new = SpawnPoint {
        pos,
        angle,
        forced: false,
        dim: ctx.player.dim,
    };
    let changed = state(ctx.player).is_some_and(|s| s.spawn.as_ref().map(|p| p.pos) != Some(pos));
    if let Some(st) = state(ctx.player) {
        st.spawn = Some(new);
    }
    if changed && let Some(p) = ctx.player.player() {
        p.link.send(&SystemChat {
            message: Component::translate("block.minecraft.set_spawn", vec![]),
            overlay: true,
        });
    }
}

/// Counts sleep time and wakes players at dawn.
pub(crate) fn tick(e: &mut GameEntity) {
    if let Some(st) = state(e)
        && st.sleeping.is_some()
    {
        st.sleep_ticks = (st.sleep_ticks + 1).min(101);
    }
}

fn is_day(day_time: i64) -> bool {
    let t = day_time.rem_euclid(24000);
    !(12542..=23459).contains(&t)
}

/// Main thread work, rule updates, the night skip and queued respawn needs.
pub(crate) fn global_tick(game: &mut Game) {
    rules::set_difficulty(game.world.difficulty as u8);
    let ids: Vec<i32> = game.views.keys().copied().collect();
    let (mut total, mut sleeping) = (0, 0);
    if is_day(game.world.day_time) {
        for &id in &ids {
            if let Some(e) = game.entities.get_mut(id) {
                wake(e);
            }
        }
        return;
    }
    for &id in &ids {
        let Some(e) = game.entities.get_mut(id) else {
            continue;
        };
        let Some(p) = e.player() else { continue };
        if p.game_mode == GameMode::Spectator {
            continue;
        }
        total += 1;
        if p.survival.sleeping.is_some() && p.survival.sleep_ticks >= 100 {
            sleeping += 1;
        }
    }
    if total == 0 || sleeping == 0 {
        return;
    }
    let percent = rules::sleep_percent();
    let enough = percent <= 0 || (sleeping * 100) / total >= percent.min(100) as usize;
    if !enough {
        return;
    }
    let next = game.world.day_time + 24000;
    let skip = next - next.rem_euclid(24000) - game.world.day_time;
    // Like Paper, a cancelled night skip keeps the clock and leaves the sleepers in bed.
    let skipped =
        crate::world_events::time_skip(crate::world_events::skip_reason::NIGHT_SKIP, skip);
    if let Some(ticks) = skipped {
        game.world.day_time += ticks;
        game.world.changed |= changed::TIME;
    }
    // Like vanilla, rain stops after the night only while the weather cycle runs.
    let advance = game
        .world
        .cmd
        .rules
        .bool(magnetite_command::rules::id::ADVANCE_WEATHER);
    if advance && game.world.weather.is_raining() {
        game.reset_weather_cycle(crate::world_events::weather_cause::SLEEP);
    }
    if skipped.is_none() {
        return;
    }
    for id in ids {
        if let Some(e) = game.entities.get_mut(id) {
            wake(e);
        }
    }
}
