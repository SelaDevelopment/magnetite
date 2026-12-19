// Beds, sleeping, the night skip and respawn points.

use super::{SpawnPoint, rules, set_meta, state};
use crate::blocks::GameLevel;
use crate::game::{Game, GameEntity, teleport};
use crate::packets::PlayerCtx;
use crate::plugin_events::{BedAnswer, BedTry, bed_enter, bed_fail, bed_leave};
use magnetite_block::blocks::{blow_up_bed, is_bed, is_straw_bed};
use magnetite_command::GameMode;
use magnetite_command::clock;
use magnetite_data::entity_data::living_entity;
use magnetite_entity::{Aabb, BlockView, Effect, GameOp, Vec3, mth, player_type};
use magnetite_protocol::packets::play::{Animate, SystemChat};
use magnetite_protocol::types::{BlockPos, MetaValue};
use magnetite_text::Component;
use serde_json::Value;

const SLEEP_POSE: i32 = 2;
const STAND_POSE: i32 = 0;

/// Ticks of sleep that count for skipping the night.
const DEEP_SLEEP: i32 = 100;
/// Where the count of a finished sleep starts over.
const RESTED: i32 = 109;
/// Sky darkening from which beds can be used.
const DARK: i32 = 4;

/// Monsters that keep players around from sleeping.
const MONSTERS: &[&str] = &[
    "blaze",
    "bogged",
    "breeze",
    "cave_spider",
    "creaking",
    "creeper",
    "drowned",
    "elder_guardian",
    "enderman",
    "endermite",
    "evoker",
    "frostbite",
    "giant",
    "guardian",
    "husk",
    "illusioner",
    "parched",
    "piglin",
    "piglin_brute",
    "pillager",
    "ravager",
    "silverfish",
    "skeleton",
    "spider",
    "stray",
    "vex",
    "vindicator",
    "warden",
    "witch",
    "wither",
    "wither_skeleton",
    "zoglin",
    "zombie",
    "zombie_villager",
    "zombified_piglin",
];

/// Why a player does not fall asleep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Problem {
    /// Nobody sleeps in this world.
    NotHere = 1,
    /// It is too bright outside.
    NotNow = 2,
    TooFar = 3,
    /// No room above the bed.
    Obstructed = 4,
    /// Monsters are near.
    NotSafe = 5,
    /// A plugin said no.
    Other = 6,
    /// Beds explode in this world.
    Explosion = 7,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum When {
    Always,
    Dark,
    Never,
}

impl When {
    fn of(v: Option<&Value>) -> Self {
        match v.and_then(Value::as_str) {
            Some("always") => When::Always,
            Some("never") => When::Never,
            _ => When::Dark,
        }
    }

    fn holds(self, dark: bool) -> bool {
        match self {
            When::Always => true,
            When::Dark => dark,
            When::Never => false,
        }
    }
}

// What a dimension says about one kind of bed.
struct BedRule {
    sleep: When,
    spawn: When,
    destroy_on_use: bool,
    destroy_on_leave: bool,
    error: Option<Component>,
}

impl BedRule {
    fn of(dim: u8, bed: u32) -> Self {
        let straw = is_straw_bed(bed);
        let name = if straw {
            "minecraft:gameplay/straw_bed_rule"
        } else {
            "minecraft:gameplay/bed_rule"
        };
        let Some(v) = magnetite_data::dims::type_of(dim).attribute(name) else {
            return Self {
                sleep: When::Dark,
                spawn: if straw { When::Never } else { When::Always },
                destroy_on_use: false,
                destroy_on_leave: straw,
                error: Some(Component::translate("block.minecraft.bed.no_sleep", vec![])),
            };
        };
        let flag = |k: &str| v.get(k).and_then(Value::as_bool) == Some(true);
        Self {
            sleep: When::of(v.get("can_sleep")),
            spawn: When::of(v.get("can_set_spawn")),
            destroy_on_use: flag("destroy_on_use"),
            destroy_on_leave: flag("destroy_on_leave"),
            error: v.get("error_message").map(Component::from_json),
        }
    }

    fn message(&self, p: Problem) -> Option<Component> {
        let key = match p {
            Problem::NotHere | Problem::NotNow | Problem::Explosion => return self.error.clone(),
            Problem::TooFar => "block.minecraft.bed.too_far_away",
            Problem::Obstructed => "block.minecraft.bed.obstructed",
            Problem::NotSafe => "block.minecraft.bed.not_safe",
            Problem::Other => return None,
        };
        Some(Component::translate(key, vec![]))
    }
}

/// Whether a bed in a dimension still works as a respawn point.
pub(crate) fn keeps_spawn(dim: u8, bed: u32, sky_darken: i32) -> bool {
    BedRule::of(dim, bed).spawn.holds(is_dark(dim, sky_darken))
}

fn is_dark(dim: u8, sky_darken: i32) -> bool {
    !magnetite_data::dims::type_of(dim).fixed_time && sky_darken >= DARK
}

fn overlay(e: &GameEntity, message: Component) {
    if let Some(p) = e.player() {
        p.link.send(&SystemChat {
            message,
            overlay: true,
        });
    }
}

// The foot half of a bed from its head half.
fn foot_of(head: [i32; 3], facing: [i32; 2]) -> [i32; 3] {
    [head[0] - facing[0], head[1], head[2] - facing[1]]
}

// Horizontal step toward the facing of a bed.
fn facing_of(bed: u32) -> [i32; 2] {
    match magnetite_block::state::prop(bed, "facing") {
        Some("north") => [0, -1],
        Some("south") => [0, 1],
        Some("west") => [-1, 0],
        _ => [1, 0],
    }
}

// True when a player stands close enough to one half of a bed.
fn reaches(player: Vec3, half: [i32; 3]) -> bool {
    (player.x - (f64::from(half[0]) + 0.5)).abs() <= 3.0
        && (player.y - f64::from(half[1])).abs() <= 2.0
        && (player.z - (f64::from(half[2]) + 0.5)).abs() <= 3.0
}

/// The box around a bed in which monsters keep a player awake.
fn danger_zone(bed: [i32; 3]) -> Aabb {
    let c = Vec3::new(
        f64::from(bed[0]) + 0.5,
        f64::from(bed[1]),
        f64::from(bed[2]) + 0.5,
    );
    Aabb::new(c, c).inflate(8.0, 5.0, 8.0)
}

// True when a monster near the bed keeps the player awake.
fn monsters_near(ctx: &PlayerCtx<'_, '_, '_>, bed: [i32; 3]) -> bool {
    let (me, uuid) = (ctx.id, ctx.player.uuid);
    let now = ctx.shared.world.game_time;
    let universal = ctx.shared.world.rules.is_some_and(|r| r.universal_anger);
    let zone = danger_zone(bed);
    crate::combat::in_lease(ctx.lease, ctx.shared, |a| {
        (a.near)(&zone).into_iter().any(|id| {
            if id == me || !(a.ours)(id) {
                return false;
            }
            // Safe because the mob is in the lease and is only read.
            let Some(e) = (unsafe { a.entities.get_shared(id) }) else {
                return false;
            };
            let name = e.kind.name.trim_start_matches("minecraft:");
            MONSTERS.contains(&name)
                && !e.removed
                && e.bbox().intersects(&zone)
                && (name != "zombified_piglin" || e.rages_at(me, uuid, universal, now))
        })
    })
}

// The first thing that keeps a player from sleeping.
fn find_problem(
    ctx: &mut PlayerCtx<'_, '_, '_>,
    pos: [i32; 3],
    bed: u32,
    rule: &BedRule,
) -> Option<Problem> {
    if rule.destroy_on_use {
        return Some(Problem::Explosion);
    }
    let foot = foot_of(pos, facing_of(bed));
    if !reaches(ctx.player.pos, pos) && !reaches(ctx.player.pos, foot) {
        return Some(Problem::TooFar);
    }
    let blocked = {
        let view = crate::entities::LeaseView::new(ctx.lease, ctx.shared);
        let full = |p: [i32; 3]| crate::host_level::suffocating(view.block(p[0], p[1] + 1, p[2]));
        full(pos) || full(foot)
    };
    if blocked {
        return Some(Problem::Obstructed);
    }
    let dark = is_dark(ctx.player.dim, ctx.shared.world.sky_darken);
    if rule.spawn.holds(dark) {
        set_spawn(ctx, pos, "BED");
    }
    if !rule.sleep.holds(dark) {
        return Some(if rule.sleep == When::Never {
            Problem::NotHere
        } else {
            Problem::NotNow
        });
    }
    let creative = ctx
        .player
        .player()
        .is_some_and(|p| p.game_mode == GameMode::Creative);
    (!creative && monsters_near(ctx, pos)).then_some(Problem::NotSafe)
}

/// Lies down in the bed at a head position when nothing speaks against it.
pub(crate) fn sleep(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3], force: bool) {
    if ctx.player.dead || state(ctx.player).is_none_or(|s| s.sleeping.is_some()) {
        return;
    }
    let bed = crate::entities::LeaseView::new(ctx.lease, ctx.shared).block(pos[0], pos[1], pos[2]);
    if !is_bed(bed) {
        return;
    }
    let rule = BedRule::of(ctx.player.dim, bed);
    let found = find_problem(ctx, pos, bed, &rule).filter(|_| !force);
    let dark = is_dark(ctx.player.dim, ctx.shared.world.sky_darken);
    let message = found.and_then(|p| rule.message(p));
    let mut attempt = BedTry {
        player: ctx.id,
        bed: pos,
        problem: found.map_or(0, |p| p as i32),
        spawn: match rule.spawn {
            When::Never => 2,
            s => i32::from(!s.holds(dark)),
        },
        message: message.as_ref(),
    };
    let problem = match bed_enter(&attempt) {
        BedAnswer::Allow => None,
        BedAnswer::Deny => Some(Problem::Other),
        BedAnswer::Default => found,
    };
    let Some(problem) = problem else {
        ctx.out.effects.push(Effect::Game(GameOp::LieDown {
            player: ctx.id,
            bed: pos,
        }));
        return;
    };
    if problem == Problem::Other {
        (attempt.problem, attempt.message) = (problem as i32, None);
    }
    let Some(answer) = bed_fail(&attempt, problem == Problem::Explosion) else {
        return;
    };
    if answer.explode {
        let (shared, out) = (ctx.shared, &mut ctx.out.blocks);
        let mut level = GameLevel::new(&mut *ctx.lease, shared.world, shared.tick, out);
        blow_up_bed(&mut level, pos, bed);
    } else if let Some(m) = answer.message {
        overlay(ctx.player, m);
    }
}

fn set_pose(e: &mut GameEntity, pose: i32, bed: Option<[i32; 3]>) {
    crate::player_pose::set_pose(e, pose);
    let at = bed.map(|p| BlockPos {
        x: p[0],
        y: p[1],
        z: p[2],
    });
    set_meta(
        e,
        living_entity::SLEEPING_POS_ID.index,
        MetaValue::OptionalBlockPos(at),
    );
}

/// Stops sleeping unless a plugin keeps the player in bed.
pub(crate) fn wake(e: &mut GameEntity, fx: &mut Vec<Effect>) {
    let Some(bed) = state(e).and_then(|s| s.sleeping) else {
        return;
    };
    if bed_leave(e.id, bed) {
        return;
    }
    set_pose(e, STAND_POSE, None);
    if let Some(st) = state(e) {
        st.sleeping = None;
        st.sleep_ticks = DEEP_SLEEP;
    }
    e.needs_sync = true;
    fx.push(Effect::Game(GameOp::LeaveBed { player: e.id, bed }));
}

/// Wakes a player without any rest.
pub(crate) fn startle(e: &mut GameEntity, fx: &mut Vec<Effect>) {
    if state(e).is_none_or(|s| s.sleeping.is_none()) {
        return;
    }
    wake(e, fx);
    if let Some(st) = state(e).filter(|s| s.sleeping.is_none()) {
        st.sleep_ticks = 0;
    }
}

/// Sets the respawn point to a bed or anchor.
pub(crate) fn set_spawn(ctx: &mut PlayerCtx<'_, '_, '_>, pos: [i32; 3], cause: &str) {
    let dim = ctx.player.dim;
    let bed = cause == "BED";
    let new = SpawnPoint {
        pos,
        angle: if bed { ctx.player.yaw } else { 0.0 },
        pitch: if bed { ctx.player.pitch } else { 0.0 },
        forced: false,
        dim,
    };
    let changed = state(ctx.player)
        .is_some_and(|s| s.spawn.as_ref().map(|p| (p.pos, p.dim)) != Some((pos, dim)));
    let Some(change) = crate::life_events::set_spawn(ctx.id, cause, Some(new), changed) else {
        return;
    };
    crate::life_events::apply_spawn(ctx.player, change);
    if !bed {
        let at = pos.map(|v| f64::from(v) + 0.5);
        let sound = "minecraft:block.respawn_anchor.set_spawn".to_owned();
        ctx.out.blocks.sounds.push((at, sound, 1.0, 1.0));
    }
}

/// Counts sleep time.
pub(crate) fn tick(e: &mut GameEntity) {
    let id = e.id;
    let Some(st) = state(e) else {
        return;
    };
    if st.sleeping.is_none() {
        // The last sleep fades for half a second.
        st.sleep_ticks = match st.sleep_ticks {
            t @ 1..RESTED => t + 1,
            _ => 0,
        };
    } else {
        let before = st.sleep_ticks;
        st.sleep_ticks = before.saturating_add(1).min(DEEP_SLEEP);
        // A player plugins keep awake never counts as fast asleep.
        if before == DEEP_SLEEP - 1 && crate::deeds::deep_sleep(id) {
            st.sleep_ticks = i32::MIN;
        }
    }
}

/// Players a world counts for skipping the night.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SleepStatus {
    /// Players that are no spectators.
    active: usize,
    sleeping: usize,
}

impl SleepStatus {
    // Sleepers the rule asks for.
    fn needed(self, percent: i32) -> usize {
        let share = (self.active as f32 * percent as f32 / 100.0).ceil();
        (share as usize).max(1)
    }

    // True when the players should hear about the change from an older count.
    fn news(self, old: Self) -> bool {
        (old.sleeping > 0 || self.sleeping > 0) && self != old
    }
}

/// Main thread work, rule updates, the night skip and queued respawn needs.
pub(crate) fn global_tick(game: &mut Game) {
    rules::set_difficulty(game.world.difficulty as u8);
    let ids: Vec<i32> = game.world_views().map(|(&id, _)| id).collect();
    let info = game.world_info();
    let dark = is_dark(info.dim, info.sky_darken);
    let mut status = SleepStatus::default();
    let mut deep = 0;
    let mut ignored = [0, 0];
    for &id in &ids {
        let Some(e) = game.entities.get_mut(id) else {
            continue;
        };
        let Some(p) = e.player() else { continue };
        let spectator = p.game_mode == GameMode::Spectator;
        let (bed, ticks) = (p.survival.sleeping, p.survival.sleep_ticks);
        let left_out = p.plugin.sleep_ignored;
        let in_bed = bed.is_some_and(|b| {
            let s = game.bs(b);
            is_bed(s) && BedRule::of(info.dim, s).sleep.holds(dark)
        });
        if bed.is_some() && (spectator || !in_bed) {
            wake_up(game, id);
        }
        if spectator {
            continue;
        }
        status.active += 1;
        if in_bed {
            status.sleeping += 1;
            deep += usize::from(ticks >= DEEP_SLEEP);
        }
        if left_out {
            ignored[0] += usize::from(!in_bed);
            ignored[1] += usize::from(!in_bed || ticks < DEEP_SLEEP);
        }
    }
    // Players plugins leave out count once somebody really sleeps.
    if status.sleeping > 0 {
        status.sleeping += ignored[0];
    }
    if deep > 0 {
        deep += ignored[1];
    }
    let percent = rules::sleep_percent();
    let old = std::mem::replace(&mut game.dims.cur.sleepers, status);
    if status.news(old) && percent <= 100 {
        let message = if status.sleeping >= status.needed(percent) {
            Component::translate("sleep.skipping_night", vec![])
        } else {
            let counts = [status.sleeping, status.needed(percent)];
            let args = counts.iter().map(|n| Component::text(n.to_string()));
            Component::translate("sleep.players_sleeping", args.collect())
        };
        for &id in &ids {
            if let Some(e) = game.ent(id) {
                overlay(e, message.clone());
            }
        }
    }
    if status.sleeping.min(deep) < status.needed(percent) {
        return;
    }
    skip_night(game);
    game.dims.cur.sleepers.sleeping = 0;
}

// Moves the clock to the morning, gets everyone up and clears the rain.
fn skip_night(game: &mut Game) {
    use magnetite_command::rules::id;
    let dim = game.dims.active;
    let own = clock::default_of(crate::dimension::name(dim));
    let wake = own.and_then(|i| Some((i, clock::marker(i, clock::WAKE_UP)?)));
    let mut cancelled = false;
    if game.world.cmd.rules.bool(id::ADVANCE_TIME)
        && let Some((i, morning)) = wake
    {
        let now = game.world.clocks[i].ticks;
        let reason = crate::world_events::skip_reason::NIGHT_SKIP;
        let skip = crate::world_events::time_skip(dim, i, reason, morning.next(now) - now);
        match skip {
            Some(ticks) => game.change_clock(dim, i, |c| c.set(now + ticks)),
            None => cancelled = true,
        }
    }
    // A cancelled night skip leaves the sleepers in bed.
    if !cancelled {
        let ids: Vec<i32> = game.world_views().map(|(&id, _)| id).collect();
        for id in ids {
            wake_up(game, id);
        }
    }
    // Rain stops after the night only while the weather cycle runs.
    if game.world.cmd.rules.bool(id::ADVANCE_WEATHER) && game.world.weather.is_raining() {
        game.reset_weather_cycle(crate::world_events::weather_cause::SLEEP);
    }
}

/// Gets a sleeping player out of bed.
pub(crate) fn wake_up(game: &mut Game, id: i32) {
    let mut fx = Vec::new();
    if let Some(e) = game.entities.get_mut(id) {
        wake(e, &mut fx);
    }
    game.apply_effects(fx);
}

impl Game {
    /// Puts a player to sleep in a free bed.
    pub(crate) fn lie_down(&mut self, id: i32, bed: [i32; 3]) {
        let s = self.bs(bed);
        if !is_bed(s) || magnetite_block::state::flag(s, "occupied") {
            return;
        }
        self.cmd_dismount(id);
        let Some(e) = self
            .entities
            .get_mut(id)
            .filter(|e| !e.dead && e.vehicle.is_none())
        else {
            return;
        };
        let (height, stat) = if is_straw_bed(s) {
            (0.375, "minecraft:sleep_in_straw_bed")
        } else {
            (0.6875, "minecraft:sleep_in_bed")
        };
        crate::stats::custom(e, stat, 1);
        crate::stats::rested(e);
        set_pose(e, SLEEP_POSE, Some(bed));
        if let Some(st) = state(e) {
            st.sleeping = Some(bed);
            st.sleep_ticks = 0;
            st.fell_from = None;
        }
        e.vel = Vec3::ZERO;
        e.needs_sync = true;
        teleport(
            e,
            [
                f64::from(bed[0]) + 0.5,
                f64::from(bed[1]) + height,
                f64::from(bed[2]) + 0.5,
            ],
        );
        let dim = e.dim;
        if BedRule::of(dim, s).spawn != When::Never {
            crate::advancements::fire(e, "minecraft:slept_in_bed", Vec::new);
        }
        if rules::sleep_percent() > 100 {
            overlay(e, Component::translate("sleep.not_possible", vec![]));
        }
        self.game_op(GameOp::BedOccupied {
            pos: bed,
            occupied: true,
        });
    }

    /// Frees the bed a player left and puts the player beside it.
    pub(crate) fn leave_bed(&mut self, id: i32, bed: [i32; 3]) {
        let wake_up = Animate { id, action: 0 };
        self.send_self_and_tracking(id, &wake_up);
        let s = self.bs(bed);
        let Some((dim, yaw)) = self.ent(id).map(|e| (e.dim, e.yaw)) else {
            return;
        };
        if is_bed(s) {
            self.game_op(GameOp::BedOccupied {
                pos: bed,
                occupied: false,
            });
            if BedRule::of(dim, s).destroy_on_leave {
                self.with_level(|l| magnetite_block::blocks::break_straw_bed(l, bed));
            }
            let facing = magnetite_block::state::prop(s, "facing").unwrap_or("north");
            let at = self
                .find_standing(player_type(), |s| s.beside_bed(bed, facing, yaw))
                .unwrap_or_else(|| {
                    Vec3::new(
                        f64::from(bed[0]) + 0.5,
                        f64::from(bed[1]) + 1.1,
                        f64::from(bed[2]) + 0.5,
                    )
                });
            if let Some(e) = self.entities.get_mut(id).filter(|e| !e.dead) {
                let (dx, dz) = (
                    f64::from(bed[0]) + 0.5 - at.x,
                    f64::from(bed[2]) + 0.5 - at.z,
                );
                let looked = e.yaw;
                e.yaw = mth::wrap_degrees((dz.atan2(dx) * 57.2957763671875 - 90.0) as f32);
                e.head_yaw = e.yaw;
                e.pitch = 0.0;
                teleport(e, [at.x, at.y, at.z]);
                let yaw = e.yaw;
                self.left_bed(id, at, looked, yaw);
            }
        } else if let Some(e) = self.entities.get_mut(id).filter(|e| !e.dead) {
            let at = [e.pos.x, e.pos.y, e.pos.z];
            teleport(e, at);
        }
    }

    // Plugins hear about the turn a player makes beside the bed.
    fn left_bed(&mut self, id: i32, at: Vec3, looked: f32, yaw: f32) {
        let cause = crate::plugin_events::cause::EXIT_BED;
        let spot = |yaw: f32| [at.x, at.y, at.z, f64::from(yaw), 0.0];
        if looked == yaw || !self.views.contains_key(&id) {
            return;
        }
        let dim = self.dim_of(id);
        let (from, to) = ((dim, spot(looked)), (dim, spot(yaw)));
        let (d, p) = crate::plugin_events::teleport(id, cause, from, to).unwrap_or(from);
        if (d, p) == to {
            return;
        }
        let (pos, rot) = ([p[0], p[1], p[2]], [p[3] as f32, p[4] as f32]);
        if d == dim {
            self.move_entity(id, pos, Some(rot));
        } else {
            self.teleport_dimension(id, crate::dimension::name(d), pos, Some(rot));
        }
    }

    /// Gets a villager out of a taken bed.
    pub(crate) fn bed_taken(&mut self, player: i32, bed: [i32; 3]) {
        let corner = Vec3::new(f64::from(bed[0]), f64::from(bed[1]), f64::from(bed[2]));
        let area = Aabb::new(corner, corner + Vec3::new(1.0, 1.0, 1.0));
        for id in self.ids_in(&area) {
            if self
                .entities
                .get_mut(id)
                .is_some_and(|e| e.villager_kicked())
            {
                return;
            }
        }
        if let Some(e) = self.ent(player) {
            let message = Component::translate("block.minecraft.bed.occupied", vec![]);
            overlay(e, message);
        }
    }
}

#[cfg(test)]
#[path = "sleep_tests.rs"]
mod tests;
