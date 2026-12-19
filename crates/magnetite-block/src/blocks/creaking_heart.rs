// Creaking hearts.

use super::util::*;
use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, TrackedEntity, center, offset};
use crate::state::{prop, with};
use magnetite_entity::Gone;
use magnetite_entity::birth::SpawnReason;
use magnetite_entity::pre_spawn::pre_spawn;
use magnetite_nbt::Tag;
use magnetite_protocol::types::{Particle, ParticleOptions};
use std::sync::OnceLock;

const PLAYER_RANGE: f64 = 32.0;
const TOO_FAR: f64 = 34.0;
const SPAWN_XZ: i32 = 16;
const SPAWN_Y: i32 = 8;
const SPAWN_TRIES: i32 = 5;
const PLAYER_HEIGHT: f64 = 1.8;
/// Ticks a heart calls out after its creaking was hit.
const HURT_CALL_TICKS: i32 = 100;
/// Ticks between two hurt calls.
const HURT_CALL_INTERVAL: i32 = 10;
/// Trails fly while more than this is left of the call.
const HURT_CALL_PARTICLE_TICKS: i32 = 50;
/// Trail color toward the creaking.
const CREAKING_ORANGE: i32 = 16545810;
/// Trail color toward the heart.
const CREAKING_GRAY: i32 = 6250335;
/// Width and height of a creaking box.
const CREAKING_SIZE: [f64; 2] = [0.9, 2.7];
/// Ticks left of the hurt call.
const HURT_CALL: &str = "hurt_call";
/// Where the hurt call last found the creaking.
const HURT_CALL_TARGET: &str = "hurt_call_target";
/// Game time of the next look at the logs and the creaking.
const DUE: &str = "mm_due";
/// Ticks between two looks before the random part.
const LOOK_TICKS: i64 = 22;
/// Random part of the ticks between two looks.
const LOOK_SPREAD: i32 = 5;
/// Last known entity id of the creaking.
const CREAKING_ID: &str = "mm_creaking";
/// Ticks the creaking was not found.
const LOST: &str = "mm_lost";
/// Ticks after which a creaking that is gone is forgotten.
const LOST_TICKS: i64 = 30;
/// Looks in a row that found a player inside the creaking.
const STUCK: &str = "mm_stuck";
/// Looks with a player inside that a creaking endures.
const STUCK_LOOKS: i64 = 4;
/// Comparator signal told to the neighbours.
const SIGNAL: &str = "mm_signal";

fn axis_dirs(state: u32) -> [Dir; 2] {
    match prop(state, "axis") {
        Some("x") => [Dir::West, Dir::East],
        Some("z") => [Dir::North, Dir::South],
        _ => [Dir::Down, Dir::Up],
    }
}

/// True when pale oak logs of the same axis sit at both ends.
pub fn has_required_logs(level: &dyn Level, state: u32, pos: Pos) -> bool {
    let axis = prop(state, "axis");
    axis_dirs(state).iter().all(|&d| {
        let n = level.block(offset(pos, d));
        in_tag(n, "minecraft:pale_oak_logs") && prop(n, "axis").is_none_or(|a| Some(a) == axis)
    })
}

/// True while creakings are active at a heart.
fn creaking_active(level: &dyn Level, pos: Pos) -> bool {
    static CHECK: OnceLock<serde_json::Value> = OnceLock::new();
    let check = CHECK.get_or_init(
        || serde_json::json!({"attribute": "minecraft:gameplay/creaking_active", "value": true}),
    );
    // A level without its rules only knows the time of day.
    level
        .attribute_check(check, center(pos))
        .unwrap_or_else(|| (12600..23401).contains(&level.day_time().rem_euclid(24000)))
}

fn lively(level: &dyn Level, state: u32, pos: Pos) -> u32 {
    let s = if creaking_active(level, pos) {
        "awake"
    } else {
        "dormant"
    };
    with(state, "creaking_heart_state", s)
}

fn updated(level: &dyn Level, state: u32, pos: Pos) -> u32 {
    if has_required_logs(level, state, pos)
        && prop(state, "creaking_heart_state") == Some("uprooted")
    {
        return lively(level, state, pos);
    }
    state
}

// A number the heart keeps for itself.
fn kept(level: &dyn Level, pos: Pos, key: &str) -> i64 {
    level
        .block_entity(pos)
        .and_then(|be| be.data.get(key))
        .and_then(Tag::as_i64)
        .unwrap_or(0)
}

fn keep(level: &mut dyn Level, pos: Pos, key: &str, value: i64) {
    if kept(level, pos, key) == value {
        return;
    }
    if let Some(be) = level.block_entity_quiet(pos) {
        if value == 0 {
            be.data.shift_remove(key);
        } else {
            be.data.insert(key.into(), Tag::Long(value));
        }
    }
}

fn creaking_uuid(level: &dyn Level, pos: Pos) -> Option<u128> {
    let be = level.block_entity(pos)?;
    match be.data.get("creaking") {
        Some(Tag::IntArray(a)) if a.len() == 4 => Some(
            (a[0] as u32 as u128) << 96
                | (a[1] as u32 as u128) << 64
                | (a[2] as u32 as u128) << 32
                | a[3] as u32 as u128,
        ),
        _ => None,
    }
}

/// Ties a creaking to a heart by its uuid or forgets the one it has.
pub fn set_creaking(level: &mut dyn Level, pos: Pos, uuid: Option<u128>) {
    let Some(be) = level.block_entity_mut(pos) else {
        return;
    };
    match uuid {
        Some(u) => {
            let a = vec![
                (u >> 96) as u32 as i32,
                (u >> 64) as u32 as i32,
                (u >> 32) as u32 as i32,
                u as u32 as i32,
            ];
            be.data.insert("creaking".into(), Tag::IntArray(a));
        }
        None => {
            be.data.shift_remove("creaking");
        }
    }
    for key in [CREAKING_ID, LOST, STUCK] {
        be.data.shift_remove(key);
    }
}

// The creaking that guards a heart.
fn protector(level: &dyn Level, pos: Pos) -> Option<TrackedEntity> {
    let uuid = creaking_uuid(level, pos)?;
    let id = kept(level, pos, CREAKING_ID) as i32;
    if let Some(e) = (id > 0).then(|| level.tracked_entity(id, uuid)).flatten() {
        return Some(e);
    }
    let found = level.find_uuids(&[uuid]).into_iter().next().flatten();
    found.filter(|e| e.kind == "minecraft:creaking")
}

// The guarding creaking once more. One that stays away is forgotten.
fn look_for_protector(level: &mut dyn Level, pos: Pos) -> Option<TrackedEntity> {
    creaking_uuid(level, pos)?;
    let found = protector(level, pos);
    let lost = match &found {
        Some(e) => {
            keep(level, pos, CREAKING_ID, i64::from(e.id));
            0
        }
        None => kept(level, pos, LOST) + 1,
    };
    if lost > LOST_TICKS {
        set_creaking(level, pos, None);
    } else {
        keep(level, pos, LOST, lost);
    }
    found
}

fn distance(pos: Pos, at: [f64; 3]) -> f64 {
    let c = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
    ((at[0] - c[0]).powi(2) + (at[1] - c[1]).powi(2) + (at[2] - c[2]).powi(2)).sqrt()
}

/// Crumbles the guarding creaking away and forgets it.
pub fn remove_protector(level: &mut dyn Level, pos: Pos) {
    if let Some(TrackedEntity { id, pos: at, .. }) = protector(level, pos) {
        let center = creaking_center(at);
        let wood = crate::state::default_of("minecraft:pale_oak_wood");
        let heart = with(
            crate::state::default_of("minecraft:creaking_heart"),
            "creaking_heart_state",
            "awake",
        );
        let spread = [0.27, 0.81, 0.27];
        level.particles(crumble(wood), center, 100, spread, 0.0);
        level.particles(crumble(heart), center, 10, spread, 0.0);
        let pitch = (level.next_float() - level.next_float()) * 0.2 + 1.0;
        level.sound(at, "minecraft:entity.creaking.death", 1.0, pitch);
        level.discard_entity(id, Gone::Quiet);
    }
    set_creaking(level, pos, None);
}

fn crumble(state: u32) -> Particle {
    Particle::named(
        "minecraft:block_crumble",
        ParticleOptions::BlockState(state as i32),
    )
}

// The first spot with a full top below and room above in a column near the heart.
fn spot_in_column(level: &dyn Level, x: i32, top: i32, z: i32) -> Option<Pos> {
    use magnetite_data::blocks::{collision_boxes, face_full};
    (0..=2 * SPAWN_Y)
        .map(|down| [x, top - down, z])
        .find(|&[x, y, z]| {
            let below = level.block([x, y - 1, z]);
            collision_boxes(level.block([x, y, z])).is_empty()
                && !in_tag(below, "minecraft:leaves")
                && face_full(below, 1)
        })
}

fn player_near(level: &dyn Level, pos: Pos) -> bool {
    let c = pos.map(f64::from);
    let r = PLAYER_RANGE;
    level
        .entities_in_box(c.map(|v| v - r), c.map(|v| v + r))
        .iter()
        .filter(|e| e.kind == "minecraft:player" && !e.spectator)
        .any(|e| (0..3).map(|i| (e.pos[i] - c[i]).powi(2)).sum::<f64>() < r * r)
}

/// Spawns the creaking of a heart close by and returns its uuid.
pub fn spawn_creaking(level: &mut dyn Level, pos: Pos) -> Option<u128> {
    let [w, h] = CREAKING_SIZE;
    for _ in 0..SPAWN_TRIES {
        let x = pos[0] + level.next_int(2 * SPAWN_XZ + 1) - SPAWN_XZ;
        let z = pos[2] + level.next_int(2 * SPAWN_XZ + 1) - SPAWN_XZ;
        if !level.in_border([x, pos[1] + SPAWN_Y, z]) {
            continue;
        }
        let Some(spot) = spot_in_column(level, x, pos[1] + SPAWN_Y, z) else {
            continue;
        };
        let at = [x as f64 + 0.5, spot[1] as f64, z as f64 + 0.5];
        let low = [at[0] - w / 2.0, at[1], at[2] - w / 2.0];
        let high = [at[0] + w / 2.0, at[1] + h, at[2] + w / 2.0];
        if super::trial::collides(level, low, high) {
            continue;
        }
        // A refused spot ends the search.
        if !pre_spawn("minecraft:creaking", spot, SpawnReason::Default, None).allowed() {
            return None;
        }
        let Some((id, uuid)) = level.spawn_creaking(at, pos) else {
            continue;
        };
        set_creaking(level, pos, Some(uuid));
        keep(level, pos, CREAKING_ID, i64::from(id));
        level.sound(
            center(pos),
            "minecraft:block.creaking_heart.spawn",
            1.0,
            1.0,
        );
        return Some(uuid);
    }
    None
}

// True when the eyes of a player sit inside the creaking.
fn player_inside(level: &dyn Level, feet: [f64; 3]) -> bool {
    let [w, h] = CREAKING_SIZE;
    let low = [feet[0] - w / 2.0, feet[1], feet[2] - w / 2.0];
    let high = [feet[0] + w / 2.0, feet[1] + h, feet[2] + w / 2.0];
    let reach = [low[0], low[1] - PLAYER_HEIGHT, low[2]];
    level
        .entities_in_box(reach, high)
        .iter()
        .filter(|e| e.kind == "minecraft:player" && !e.spectator)
        .filter_map(|e| level.player_facts(e.id))
        .any(|f| (0..3).all(|i| f.eye[i] >= low[i] && f.eye[i] < high[i]))
}

/// One tick of a creaking heart block entity.
pub fn tick_creaking_heart(level: &mut dyn Level, pos: Pos) {
    let state = level.block(pos);
    if prop(state, "creaking_heart_state").is_none_or(|s| s == "uprooted") {
        return;
    }
    let found = look_for_protector(level, pos);
    let signal = found.map_or(0, |e| signal_at(distance(pos, e.pos)));
    if kept(level, pos, SIGNAL) != i64::from(signal) {
        keep(level, pos, SIGNAL, i64::from(signal));
        crate::update::update_neighbour_for_output_signal(level, pos, state);
    }
    hurt_call_step(level, pos);
    let now = level.game_time();
    let wait = kept(level, pos, DUE) - now;
    if (1..LOOK_TICKS + i64::from(LOOK_SPREAD)).contains(&wait) {
        return;
    }
    let next = now + LOOK_TICKS + i64::from(level.next_int(LOOK_SPREAD));
    keep(level, pos, DUE, next);
    look(level, pos, state);
}

// A look at the logs and the creaking.
fn look(level: &mut dyn Level, pos: Pos, state: u32) {
    let has_creaking = creaking_uuid(level, pos).is_some();
    let uprooted = !has_creaking && !has_required_logs(level, state, pos);
    let s = if uprooted {
        with(state, "creaking_heart_state", "uprooted")
    } else {
        lively(level, state, pos)
    };
    if s != state {
        set(level, pos, s);
    }
    if uprooted {
        return;
    }
    if !has_creaking {
        let awake = prop(s, "creaking_heart_state") == Some("awake");
        if awake
            && level.rule("spawn_monsters") != 0
            && level.rule("difficulty") != 0
            && player_near(level, pos)
        {
            spawn_creaking(level, pos);
        }
        return;
    }
    let Some(e) = protector(level, pos) else {
        return;
    };
    let asleep = !creaking_active(level, pos) && !e.persistent;
    if asleep || distance(pos, e.pos) > TOO_FAR || stuck(level, pos, e.pos) {
        remove_protector(level, pos);
    }
}

// Counts the looks that found a player inside the creaking.
fn stuck(level: &mut dyn Level, pos: Pos, feet: [f64; 3]) -> bool {
    let looks = if player_inside(level, feet) {
        kept(level, pos, STUCK) + 1
    } else {
        0
    };
    keep(level, pos, STUCK, looks);
    looks > STUCK_LOOKS
}

/// Comparator signal of a heart.
fn heart_signal(level: &dyn Level, state: u32, pos: Pos) -> i32 {
    if prop(state, "creaking_heart_state").is_none_or(|s| s == "uprooted") {
        return 0;
    }
    kept(level, pos, SIGNAL) as i32
}

// Signal of a creaking this far from its heart.
fn signal_at(distance: f64) -> i32 {
    15 - (distance.clamp(0.0, 32.0) / 32.0 * 15.0).floor() as i32
}

// Center of the box of a creaking standing at a point.
fn creaking_center(feet: [f64; 3]) -> [f64; 3] {
    [feet[0], feet[1] + CREAKING_SIZE[1] / 2.0, feet[2]]
}

fn hurt_call_left(level: &dyn Level, pos: Pos) -> i32 {
    level
        .block_entity(pos)
        .and_then(|be| be.data.get(HURT_CALL))
        .and_then(Tag::as_i64)
        .unwrap_or(0) as i32
}

fn hurt_call_target(level: &dyn Level, pos: Pos) -> Option<[f64; 3]> {
    let Some(Tag::List(l)) = level.block_entity(pos)?.data.get(HURT_CALL_TARGET) else {
        return None;
    };
    match l.as_slice() {
        [Tag::Double(x), Tag::Double(y), Tag::Double(z)] => Some([*x, *y, *z]),
        _ => None,
    }
}

fn set_hurt_call(level: &mut dyn Level, pos: Pos, left: i32, target: Option<[f64; 3]>) {
    let Some(be) = level.block_entity_quiet(pos) else {
        return;
    };
    if left <= 0 {
        be.data.shift_remove(HURT_CALL);
        be.data.shift_remove(HURT_CALL_TARGET);
        return;
    }
    be.data.insert(HURT_CALL.into(), Tag::Int(left));
    if let Some(t) = target {
        let list = t.iter().map(|&v| Tag::Double(v)).collect();
        be.data.insert(HURT_CALL_TARGET.into(), Tag::List(list));
    }
}

// Trails between the creaking box and the heart block.
fn emit_trails(level: &mut dyn Level, pos: Pos, feet: [f64; 3], count: i32, towards: bool) {
    let color = if towards {
        CREAKING_ORANGE
    } else {
        CREAKING_GRAY
    };
    let [w, h] = CREAKING_SIZE;
    for _ in 0..count {
        let mut from = [
            feet[0] - w / 2.0 + level.next_double() * w,
            feet[1] + level.next_double() * h,
            feet[2] - w / 2.0 + level.next_double() * w,
        ];
        let mut to = [
            pos[0] as f64 + level.next_double(),
            pos[1] as f64 + level.next_double(),
            pos[2] as f64 + level.next_double(),
        ];
        if towards {
            std::mem::swap(&mut from, &mut to);
        }
        let trail = ParticleOptions::Trail {
            x: to[0],
            y: to[1],
            z: to[2],
            color,
            duration: level.next_int(40) + 10,
        };
        level.particles(
            Particle::named("minecraft:trail", trail),
            from,
            1,
            [0.0; 3],
            0.0,
        );
    }
}

// One tick of the hurt call with trails and a sound from creaking to heart.
fn hurt_call_step(level: &mut dyn Level, pos: Pos) {
    let left = hurt_call_left(level, pos);
    if left <= 0 {
        return;
    }
    let mut target = hurt_call_target(level, pos);
    let at_call = left % HURT_CALL_INTERVAL == 0;
    let creaking = if left > HURT_CALL_PARTICLE_TICKS || at_call {
        protector(level, pos).map(|e| e.pos)
    } else {
        None
    };
    if left > HURT_CALL_PARTICLE_TICKS
        && let Some(feet) = creaking
    {
        emit_trails(level, pos, feet, 1, true);
        emit_trails(level, pos, feet, 1, false);
    }
    if at_call && let Some(old) = target {
        let t = creaking.map_or(old, creaking_center);
        target = Some(t);
        let heart = [
            pos[0] as f64 + 0.5,
            pos[1] as f64 + 0.5,
            pos[2] as f64 + 0.5,
        ];
        let progress = (0.2 + 0.8 * (HURT_CALL_TICKS - left) as f32 / 100.0) as f64;
        let at = [0, 1, 2].map(|i| ((heart[i] - t[i]) * progress + t[i]).floor() + 0.5);
        let volume = left as f32 / 2.0 / 100.0 + 0.5;
        level.sound(at, "minecraft:block.creaking_heart.hurt", volume, 1.0);
    }
    set_hurt_call(level, pos, left - 1, target);
}

/// A creaking hit by a player makes its heart call out with trails and resin.
pub fn creaking_hurt(level: &mut dyn Level, pos: Pos) {
    let Some(feet) = protector(level, pos).map(|e| e.pos) else {
        return;
    };
    if hurt_call_left(level, pos) > 0 {
        return;
    }
    emit_trails(level, pos, feet, 20, false);
    let state = level.block(pos);
    if prop(state, "creaking_heart_state") == Some("awake") {
        let clumps = 2 + level.next_int(2);
        for _ in 0..clumps {
            if let Some(p) = spread_resin(level, pos) {
                let at = [p[0] as f64 + 0.5, p[1] as f64 + 0.5, p[2] as f64 + 0.5];
                level.sound(at, "minecraft:block.resin.place", 1.0, 1.0);
                crate::game_event(level, crate::GameEvent::BlockPlace, p, None, Some(state));
            }
        }
    }
    set_hurt_call(level, pos, HURT_CALL_TICKS, Some(creaking_center(feet)));
    // The heart ticks after the creaking in a vanilla tick.
    hurt_call_step(level, pos);
}

/// The creaking of a heart a player breaks or a blast destroys twitches to death.
pub fn twitch_protector(level: &mut dyn Level, pos: Pos, player: Option<i32>, explosion: bool) {
    if let Some(e) = protector(level, pos) {
        level.creaking_twitch(e.id, player, explosion);
    }
    set_creaking(level, pos, None);
}

/// A blast reaching a heart twitches its creaking to death.
pub fn heart_exploded(level: &mut dyn Level, pos: Pos, cause: Option<i32>) {
    let state = level.block(pos);
    if !crate::state::is(state, "minecraft:creaking_heart") {
        return;
    }
    twitch_protector(level, pos, cause, true);
    let facts = cause.and_then(|p| level.player_facts(p));
    if facts.is_some_and(|f| !f.creative && !f.spectator) {
        award_xp(level, state, pos);
    }
}

// Experience of a natural heart.
fn award_xp(level: &mut dyn Level, state: u32, pos: Pos) {
    if !crate::state::flag(state, "natural") {
        return;
    }
    let xp = 20 + level.next_int(5);
    crate::loot::pop_xp(level, pos, xp, None);
}

/// Places a resin clump face on a pale oak log within two logs of the heart.
pub fn spread_resin(level: &mut dyn Level, pos: Pos) -> Option<Pos> {
    let mut queue = vec![(pos, 0)];
    let mut seen = vec![pos];
    let mut i = 0;
    while i < queue.len() && seen.len() < 64 {
        let (p, depth) = queue[i];
        i += 1;
        let mut dirs = Dir::ALL;
        for k in (1..dirs.len()).rev() {
            let j = level.next_int(k as i32 + 1) as usize;
            dirs.swap(k, j);
        }
        if in_tag(level.block(p), "minecraft:pale_oak_logs") {
            for d in dirs {
                let n = offset(p, d);
                let mut ns = level.block(n);
                if magnetite_data::blocks::is_air_state(ns) {
                    ns = crate::state::default_of("minecraft:resin_clump");
                } else if crate::state::is(ns, "minecraft:water") && prop(ns, "level") == Some("0")
                {
                    ns = with(
                        crate::state::default_of("minecraft:resin_clump"),
                        "waterlogged",
                        "true",
                    );
                }
                let face = d.opposite().name();
                if crate::state::is(ns, "minecraft:resin_clump") && prop(ns, face) == Some("false")
                {
                    set(level, n, with(ns, face, "true"));
                    return Some(n);
                }
            }
        }
        if depth < 2 {
            for d in dirs {
                let n = offset(p, d);
                if !seen.contains(&n) && in_tag(level.block(n), "minecraft:pale_oak_logs") {
                    seen.push(n);
                    queue.push((n, depth + 1));
                }
            }
        }
    }
    None
}

/// Creaking hearts.
pub struct CreakingHeart;

impl Behaviour for CreakingHeart {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let axis = match ctx.face {
            Dir::East | Dir::West => "x",
            Dir::North | Dir::South => "z",
            _ => "y",
        };
        Some(updated(level, with(default, "axis", axis), ctx.pos))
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
        let id = crate::state::block_id(state);
        level.schedule_tick(pos, id, 1, 0);
        state
    }

    fn tick(&self, level: &mut dyn Level, state: u32, pos: Pos) {
        let s = updated(level, state, pos);
        if s != state {
            set(level, pos, s);
        }
    }

    fn analog_output(&self, level: &dyn Level, state: u32, pos: Pos) -> Option<i32> {
        Some(heart_signal(level, state, pos))
    }

    fn new_block_entity(&self, _state: u32) -> Option<magnetite_world::BlockEntity> {
        Some(magnetite_world::BlockEntity::new(
            "minecraft:creaking_heart",
        ))
    }

    fn pre_remove(&self, level: &mut dyn Level, _state: u32, pos: Pos) {
        remove_protector(level, pos);
    }

    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        player: i32,
        creative: bool,
    ) {
        twitch_protector(level, pos, Some(player), false);
        let spectator = level.player_facts(player).is_some_and(|f| f.spectator);
        if !creative && !spectator {
            award_xp(level, state, pos);
        }
    }
}

#[cfg(test)]
#[path = "heart_tests.rs"]
mod tests;
