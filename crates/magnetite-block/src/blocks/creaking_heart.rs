// Creaking hearts, the pale oak block that spawns and guards a creaking.

use super::util::*;
use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, Level, Pos, offset};
use crate::state::{prop, with};
use magnetite_nbt::Tag;
use magnetite_protocol::types::{Particle, ParticleOptions};

const PLAYER_RANGE: f64 = 32.0;
const TOO_FAR: f64 = 34.0;
const SPAWN_XZ: i32 = 16;
const SPAWN_Y: i32 = 8;
/// Ticks a heart calls out after its creaking was hit, like HURT_CALL_TOTAL_TICKS.
const HURT_CALL_TICKS: i32 = 100;
/// Ticks between two hurt calls, like HURT_CALL_INTERVAL.
const HURT_CALL_INTERVAL: i32 = 10;
/// Trails fly while more than this is left of the call, like HURT_CALL_PARTICLE_TICKS.
const HURT_CALL_PARTICLE_TICKS: i32 = 50;
/// Trail color toward the creaking, like CREAKING_ORANGE.
const CREAKING_ORANGE: i32 = 16545810;
/// Trail color toward the heart, like CREAKING_GRAY.
const CREAKING_GRAY: i32 = 6250335;
/// Width and height of a creaking box.
const CREAKING_SIZE: [f64; 2] = [0.9, 2.7];
/// Ticks left of the hurt call, kept in data clients never see.
const HURT_CALL: &str = "hurt_call";
/// Where the hurt call last found the creaking, the center of its box.
const HURT_CALL_TARGET: &str = "hurt_call_target";

fn axis_dirs(state: u32) -> [Dir; 2] {
    match prop(state, "axis") {
        Some("x") => [Dir::West, Dir::East],
        Some("z") => [Dir::North, Dir::South],
        _ => [Dir::Down, Dir::Up],
    }
}

/// True when pale oak logs of the same axis sit at both ends, like hasRequiredLogs.
pub fn has_required_logs(level: &dyn Level, state: u32, pos: Pos) -> bool {
    let axis = prop(state, "axis");
    axis_dirs(state).iter().all(|&d| {
        let n = level.block(offset(pos, d));
        in_tag(n, "minecraft:pale_oak_logs") && prop(n, "axis") == axis
    })
}

/// True during the night of the overworld, like the creaking active attribute.
pub fn creaking_active(level: &dyn Level) -> bool {
    if !matches!(
        level.dim_type().key,
        "minecraft:overworld" | "minecraft:overworld_caves"
    ) {
        return false;
    }
    let t = level.day_time().rem_euclid(24000);
    (12600..23401).contains(&t)
}

fn updated(level: &dyn Level, state: u32, pos: Pos) -> u32 {
    if has_required_logs(level, state, pos)
        && prop(state, "creaking_heart_state") == Some("uprooted")
    {
        let s = if creaking_active(level) {
            "awake"
        } else {
            "dormant"
        };
        return with(state, "creaking_heart_state", s);
    }
    state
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

fn set_creaking(level: &mut dyn Level, pos: Pos, uuid: Option<u128>) {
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
}

// The guarding creaking with its id and position, none when it is not around.
fn protector(level: &dyn Level, pos: Pos) -> Option<(i32, [f64; 3])> {
    let uuid = creaking_uuid(level, pos)?;
    let r = TOO_FAR + 16.0;
    let c = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
    level
        .entity_uuids_in_box(
            [c[0] - r, c[1] - r, c[2] - r],
            [c[0] + r, c[1] + r, c[2] + r],
        )
        .into_iter()
        .find(|(u, e)| *u == uuid && e.kind == "minecraft:creaking")
        .map(|(_, e)| (e.id, e.pos))
}

fn distance(pos: Pos, at: [f64; 3]) -> f64 {
    let c = [pos[0] as f64 + 0.5, pos[1] as f64, pos[2] as f64 + 0.5];
    ((at[0] - c[0]).powi(2) + (at[1] - c[1]).powi(2) + (at[2] - c[2]).powi(2)).sqrt()
}

/// Crumbles the guarding creaking away and forgets it, like removeProtector without a source.
pub fn remove_protector(level: &mut dyn Level, pos: Pos) {
    if let Some((id, at)) = protector(level, pos) {
        let center = [at[0], at[1] + 1.35, at[2]];
        let wood = crate::state::default_of("minecraft:pale_oak_wood");
        let heart = with(
            crate::state::default_of("minecraft:creaking_heart"),
            "creaking_heart_state",
            "awake",
        );
        let spread = [0.27, 0.81, 0.27];
        level.particles(crumble(wood), center, 100, spread, 0.0);
        level.particles(crumble(heart), center, 10, spread, 0.0);
        level.sound(at, "minecraft:entity.creaking.death", 1.0, 1.0);
        level.discard_entity(id);
    }
    set_creaking(level, pos, None);
}

fn crumble(state: u32) -> Particle {
    Particle::named(
        "minecraft:block_crumble",
        ParticleOptions::BlockState(state as i32),
    )
}

// A free spot on top of a collider near the heart, like SpawnUtil trySpawnMob.
fn spawn_spot(level: &mut dyn Level, pos: Pos) -> Option<[f64; 3]> {
    for _ in 0..5 {
        let x = pos[0] + level.next_int(2 * SPAWN_XZ + 1) - SPAWN_XZ;
        let z = pos[2] + level.next_int(2 * SPAWN_XZ + 1) - SPAWN_XZ;
        let mut y = pos[1] + SPAWN_Y;
        while y >= pos[1] - SPAWN_Y {
            let here = level.block([x, y, z]);
            let below = level.block([x, y - 1, z]);
            let free = magnetite_data::blocks::collision_boxes(here).is_empty()
                && magnetite_data::blocks::collision_boxes(level.block([x, y + 1, z])).is_empty()
                && magnetite_data::blocks::collision_boxes(level.block([x, y + 2, z])).is_empty();
            let solid_top = !magnetite_data::blocks::collision_boxes(below).is_empty()
                && !in_tag(below, "minecraft:leaves");
            if free && solid_top {
                return Some([x as f64 + 0.5, y as f64, z as f64 + 0.5]);
            }
            y -= 1;
        }
    }
    None
}

fn nearest_player_within(level: &dyn Level, pos: Pos, range: f64) -> bool {
    let c = [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 0.5,
        pos[2] as f64 + 0.5,
    ];
    level
        .entities_in_box(
            [c[0] - range, c[1] - range, c[2] - range],
            [c[0] + range, c[1] + range, c[2] + range],
        )
        .iter()
        .any(|e| {
            e.kind == "minecraft:player" && !e.spectator && {
                let d = (0..3).map(|i| (e.pos[i] - c[i]).powi(2)).sum::<f64>();
                d <= range * range
            }
        })
}

/// One tick of a creaking heart block entity, like CreakingHeartBlockEntity serverTick.
pub fn tick_creaking_heart(level: &mut dyn Level, pos: Pos) {
    hurt_call_step(level, pos);
    let state = level.block(pos);
    if prop(state, "creaking_heart_state").is_none_or(|s| s == "uprooted") {
        return;
    }
    // The vanilla ticker waits twenty to twenty four ticks between updates.
    let phase = (pos[0] * 31 + pos[1] * 17 + pos[2] * 7).rem_euclid(20) as i64;
    if (level.game_time() + phase).rem_euclid(20) != 0 {
        return;
    }
    let has_creaking = creaking_uuid(level, pos).is_some();
    let mut s = state;
    if !has_required_logs(level, state, pos) && !has_creaking {
        s = with(state, "creaking_heart_state", "uprooted");
    } else {
        let st = if creaking_active(level) {
            "awake"
        } else {
            "dormant"
        };
        s = with(s, "creaking_heart_state", st);
    }
    if s != state {
        set(level, pos, s);
        if prop(s, "creaking_heart_state") == Some("uprooted") {
            return;
        }
    }
    crate::update::update_neighbour_for_output_signal(level, pos, state);
    if !has_creaking {
        let awake = prop(s, "creaking_heart_state") == Some("awake");
        if awake
            && level.rule("spawn_monsters") != 0
            && nearest_player_within(level, pos, PLAYER_RANGE)
            && let Some(at) = spawn_spot(level, pos)
        {
            let uuid = ((level.next_int(i32::MAX) as u128) << 64)
                | ((level.next_int(i32::MAX) as u128) << 32)
                | level.next_int(i32::MAX) as u128
                | 0x4000_0000_0000_0000_8000_0000_0000_0000;
            let mut data = magnetite_nbt::Compound::new();
            let u = vec![
                (uuid >> 96) as u32 as i32,
                (uuid >> 64) as u32 as i32,
                (uuid >> 32) as u32 as i32,
                uuid as u32 as i32,
            ];
            data.insert("UUID".into(), Tag::IntArray(u));
            data.insert("home_pos".into(), Tag::IntArray(pos.to_vec()));
            level.spawn_entity("minecraft:creaking", at, data);
            set_creaking(level, pos, Some(uuid));
            level.sound(at, "minecraft:entity.creaking.spawn", 1.0, 1.0);
            let c = [
                pos[0] as f64 + 0.5,
                pos[1] as f64 + 0.5,
                pos[2] as f64 + 0.5,
            ];
            level.sound(c, "minecraft:block.creaking_heart.spawn", 1.0, 1.0);
            crate::game_event_at(level, crate::GameEvent::EntityPlace, at, None, None);
        }
        return;
    }
    match protector(level, pos) {
        Some((_, at)) => {
            let active = prop(s, "creaking_heart_state") == Some("awake");
            if !active || distance(pos, at) > TOO_FAR {
                remove_protector(level, pos);
            }
        }
        None => {
            // A creaking that did not come back within the grace period is forgotten.
            if level.game_time() % 40 == 0 {
                set_creaking(level, pos, None);
            }
        }
    }
}

/// Comparator signal of a heart, stronger the closer its creaking is.
pub fn heart_signal(level: &dyn Level, state: u32, pos: Pos) -> i32 {
    if prop(state, "creaking_heart_state").is_none_or(|s| s == "uprooted") {
        return 0;
    }
    match protector(level, pos) {
        Some((_, at)) => {
            let d = distance(pos, at).clamp(0.0, 32.0) / 32.0;
            15 - (d * 15.0).floor() as i32
        }
        None => 0,
    }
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

// Trails between the creaking box and the heart block, like emitParticles.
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

// One tick of the hurt call with trails and a sound from creaking to heart, like serverTick.
fn hurt_call_step(level: &mut dyn Level, pos: Pos) {
    let left = hurt_call_left(level, pos);
    if left <= 0 {
        return;
    }
    let mut target = hurt_call_target(level, pos);
    let at_call = left % HURT_CALL_INTERVAL == 0;
    let creaking = if left > HURT_CALL_PARTICLE_TICKS || at_call {
        protector(level, pos).map(|(_, feet)| feet)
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

/// A creaking hit by a player makes its heart call out with trails and resin, like creakingHurt.
pub fn creaking_hurt(level: &mut dyn Level, pos: Pos) {
    let Some((_, feet)) = protector(level, pos) else {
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
    // The heart ticks after the creaking in a vanilla tick, so the first call goes out now.
    hurt_call_step(level, pos);
}

/// The creaking of a heart a player breaks or a blast destroys twitches to death.
pub fn twitch_protector(level: &mut dyn Level, pos: Pos, player: Option<i32>, explosion: bool) {
    if let Some((id, _)) = protector(level, pos) {
        level.creaking_twitch(id, player, explosion);
    }
    set_creaking(level, pos, None);
}

/// A blast reaching a heart twitches its creaking to death, blamed on the cause.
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

// Experience of a natural heart, like tryAwardExperience.
fn award_xp(level: &mut dyn Level, state: u32, pos: Pos) {
    if !crate::state::flag(state, "natural") {
        return;
    }
    let mut xp = 20 + level.next_int(5);
    let c = [
        pos[0] as f64 + 0.5,
        pos[1] as f64 + 0.5,
        pos[2] as f64 + 0.5,
    ];
    while xp > 0 {
        let v = magnetite_entity::orb_value(xp);
        xp -= v;
        let mut data = magnetite_nbt::Compound::new();
        data.insert("Value".into(), Tag::Short(v as i16));
        level.spawn_entity("minecraft:experience_orb", c, data);
    }
}

// Places a resin clump face on a pale oak log within two logs of the heart.
fn spread_resin(level: &mut dyn Level, pos: Pos) -> Option<Pos> {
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
