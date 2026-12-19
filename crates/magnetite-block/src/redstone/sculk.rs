// Sculk sensors and calibrated sculk sensors with their vibration listeners.

use super::signal;
use crate::behaviour::{Behaviour, PlaceContext};
use crate::level::{Dir, EntityRef, Level, Pos, offset};
use crate::sculk::{block_center, listener_ready, send_vibration_particle};
use crate::state::{self, block_id};
use crate::update::{set_block, update_neighbors_at};
use magnetite_entity::gameevent::{
    Emission, EventTag, GameEvent, Source, Vibrations, avoided_by, block_distance, containing,
    hears, occluded, redstone_strength, valid_vibration,
};
use magnetite_nbt::Tag;
use magnetite_world::BlockEntity;

struct Sensor {
    calibrated: bool,
}

static SENSOR: Sensor = Sensor { calibrated: false };
static CALIBRATED: Sensor = Sensor { calibrated: true };

pub(super) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    match name {
        "sculk_sensor" => Some(&SENSOR),
        "calibrated_sculk_sensor" => Some(&CALIBRATED),
        _ => crate::sculk::lookup(name),
    }
}

/// Pitch of the amethyst resonance per frequency.
const RESONANCE_NOTES: [i32; 16] = [0, 0, 2, 4, 6, 7, 9, 10, 12, 14, 15, 18, 19, 21, 22, 24];

fn facing(s: u32) -> Dir {
    state::prop(s, "facing")
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

fn phase(s: u32) -> &'static str {
    state::prop(s, "sculk_sensor_phase").unwrap_or("inactive")
}

fn can_activate(s: u32) -> bool {
    phase(s) == "inactive"
}

fn is_sensor(s: u32) -> Option<bool> {
    match state::name(s) {
        "minecraft:sculk_sensor" => Some(false),
        "minecraft:calibrated_sculk_sensor" => Some(true),
        _ => None,
    }
}

fn update_neighbours(level: &mut dyn Level, pos: Pos, s: u32) {
    let id = block_id(s);
    update_neighbors_at(level, pos, id);
    update_neighbors_at(level, offset(pos, Dir::Down), id);
}

fn frequency(level: &dyn Level, pos: Pos) -> i32 {
    level
        .block_entity(pos)
        .and_then(|b| b.data.get("last_vibration_frequency"))
        .and_then(Tag::as_i64)
        .unwrap_or(0) as i32
}

/// Listener radius of a sensor.
pub(crate) fn radius(calibrated: bool) -> i32 {
    if calibrated { 16 } else { 8 }
}

// Vanilla canReceiveVibration of both sensor users.
fn can_receive(level: &dyn Level, pos: Pos, s: u32, at: Pos, event: GameEvent) -> bool {
    if is_sensor(s) == Some(true) {
        let back = facing(s).opposite();
        let wanted = signal(level, offset(pos, back), back);
        if wanted != 0 && event.frequency() != wanted {
            return false;
        }
    }
    if at == pos && matches!(event, GameEvent::BlockDestroy | GameEvent::BlockPlace) {
        return false;
    }
    event.frequency() != 0 && can_activate(s)
}

/// A sensor hears a game event.
pub(crate) fn hear(level: &mut dyn Level, pos: Pos, e: &Emission, time: i64) -> bool {
    let s = level.block(pos);
    if is_sensor(s).is_none() {
        return false;
    }
    let Some(be) = level.block_entity(pos) else {
        return false;
    };
    let mut data = Vibrations::read(&be.data);
    if data.current.is_some() {
        return false;
    }
    if let Some(player) = avoided_by(EventTag::Vibrations, e) {
        let who = crate::Audience::Player(player);
        level.trigger(who, "minecraft:avoid_vibration", Vec::new());
    }
    if !valid_vibration(EventTag::Vibrations, e) {
        return false;
    }
    let dest = block_center(pos);
    let able = can_receive(level, pos, s, e.block_pos(), e.event);
    if !hears(dest, e, able) {
        return false;
    }
    if occluded(|p| level.block(p), e.pos, dest) {
        return false;
    }
    data.schedule(e, dest, time);
    if let Some(be) = level.block_entity_quiet(pos) {
        data.write(&mut be.data);
    }
    true
}

/// Vibration ticker of a sensor block entity.
pub(crate) fn tick_listener(level: &mut dyn Level, pos: Pos) {
    let Some(be) = level.block_entity(pos) else {
        return;
    };
    let mut data = Vibrations::read(&be.data);
    if data.is_idle() {
        return;
    }
    let dest = block_center(pos);
    let ready = listener_ready(level, pos);
    let out = data.tick(level.game_time(), dest, || ready);
    if let Some((from, ticks)) = out.particle {
        send_vibration_particle(level, from, pos, ticks);
    }
    if out.changed
        && let Some(be) = level.block_entity_quiet(pos)
    {
        data.write(&mut be.data);
    }
    let Some(v) = out.received else {
        return;
    };
    let s = level.block(pos);
    let Some(calibrated) = is_sensor(s) else {
        return;
    };
    if !can_activate(s) {
        return;
    }
    let freq = v.event.frequency();
    let dist = block_distance(containing(v.pos), pos);
    let range = level
        .block_entity(pos)
        .and_then(crate::sculk::listener_range)
        .unwrap_or_else(|| radius(calibrated));
    let power = redstone_strength(dist, range);
    let source = v.source.map(|(id, uuid)| Source {
        uuid,
        ..Source::by_id(id)
    });
    activate(level, pos, s, power, freq, source);
}

/// Forces a step vibration from an entity walking on a sensor.
pub fn step_on(level: &mut dyn Level, pos: Pos, entity: &Source, by: &EntityRef, warden: bool) {
    let s = level.block(pos);
    if is_sensor(s).is_none() || !can_activate(s) || warden {
        return;
    }
    if !can_receive(level, pos, s, pos, GameEvent::Step) || crate::plugin::trigger(by, pos) {
        return;
    }
    let Some(be) = level.block_entity(pos) else {
        return;
    };
    let mut data = Vibrations::read(&be.data);
    let e = Emission::new(GameEvent::Step, by.pos).by(Some(*entity));
    data.schedule(&e, block_center(pos), level.game_time());
    if let Some(be) = level.block_entity_quiet(pos) {
        data.write(&mut be.data);
    }
}

fn activate(
    level: &mut dyn Level,
    pos: Pos,
    s: u32,
    power: i32,
    freq: i32,
    source: Option<Source>,
) {
    let power = crate::plugin::current(pos, state::int(s, "power"), power);
    if power <= 0 {
        return;
    }
    let cal = is_sensor(s) == Some(true);
    if let Some(be) = level.block_entity_quiet(pos) {
        be.data
            .insert("last_vibration_frequency".into(), Tag::Int(freq));
    }
    let new = state::with_int(
        state::with(s, "sculk_sensor_phase", "active"),
        "power",
        power,
    );
    set_block(level, pos, new, 3);
    level.schedule_tick(pos, block_id(s), if cal { 10 } else { 30 }, 0);
    update_neighbours(level, pos, s);
    resonate(level, pos, freq, source);
    level.game_event(Emission::at_block(GameEvent::SculkSensorTendrilsClicking, pos).by(source));
    if !state::flag(s, "waterlogged") {
        let pitch = level.next_float() * 0.2 + 0.8;
        level.sound(
            block_center(pos),
            "minecraft:block.sculk_sensor.clicking",
            1.0,
            pitch,
        );
    }
}

// Amethyst next to an active sensor passes the frequency on.
fn resonate(level: &mut dyn Level, pos: Pos, freq: i32, source: Option<Source>) {
    let Some(event) = GameEvent::resonance(freq) else {
        return;
    };
    for d in Dir::ALL {
        let p = offset(pos, d);
        let st = level.block(p);
        if !crate::ticking::in_tag(st, "minecraft:vibration_resonators") {
            continue;
        }
        level.game_event(Emission::at_block(event, p).by(source).with_state(Some(st)));
        let note = RESONANCE_NOTES[freq.clamp(0, 15) as usize];
        let pitch = 2f32.powf((note - 12) as f32 / 12.0);
        level.sound(
            block_center(p),
            "minecraft:block.amethyst_block.resonate",
            1.0,
            pitch,
        );
    }
}

impl Behaviour for Sensor {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let water = magnetite_data::blocks::fluid(level.block(ctx.pos))
            == magnetite_data::blocks::Fluid::Water;
        let mut s = state::with_flag(default, "waterlogged", water);
        if self.calibrated {
            s = state::with(s, "facing", ctx.horizontal_facing().name());
        }
        Some(s)
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _dir: Dir,
        _np: Pos,
        _n: u32,
    ) -> u32 {
        crate::ticking::fluid_shape_update(level, pos, s);
        s
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        match phase(s) {
            "active" => {
                let left = crate::plugin::current(pos, state::int(s, "power"), 0);
                if left > 0 {
                    set_block(level, pos, state::with_int(s, "power", left), 3);
                    return;
                }
                let new =
                    state::with_int(state::with(s, "sculk_sensor_phase", "cooldown"), "power", 0);
                set_block(level, pos, new, 3);
                level.schedule_tick(pos, block_id(s), 10, 0);
                update_neighbours(level, pos, s);
            }
            "cooldown" => {
                set_block(
                    level,
                    pos,
                    state::with(s, "sculk_sensor_phase", "inactive"),
                    3,
                );
                if !state::flag(s, "waterlogged") {
                    let pitch = level.next_float() * 0.2 + 0.8;
                    level.sound(
                        block_center(pos),
                        "minecraft:block.sculk_sensor.clicking_stop",
                        1.0,
                        pitch,
                    );
                }
            }
            _ => {}
        }
    }

    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, old: u32, _moved: bool) {
        if block_id(old) != block_id(s)
            && state::int(s, "power") > 0
            && !level.has_scheduled_tick(pos, block_id(s))
        {
            set_block(level, pos, state::with_int(s, "power", 0), 18);
        }
    }

    fn affect_neighbors_after_removal(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _moved: bool,
    ) {
        if phase(s) == "active" {
            update_neighbours(level, pos, s);
        }
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn signal(&self, _level: &dyn Level, s: u32, _pos: Pos, dir: Dir) -> i32 {
        if self.calibrated && dir == facing(s) {
            0
        } else {
            state::int(s, "power")
        }
    }

    fn direct_signal(&self, level: &dyn Level, s: u32, pos: Pos, dir: Dir) -> i32 {
        if dir == Dir::Up {
            self.signal(level, s, pos, dir)
        } else {
            0
        }
    }

    fn analog_output(&self, level: &dyn Level, s: u32, pos: Pos) -> Option<i32> {
        Some(if phase(s) == "active" {
            frequency(level, pos)
        } else {
            0
        })
    }

    fn new_block_entity(&self, _s: u32) -> Option<BlockEntity> {
        Some(BlockEntity::new(if self.calibrated {
            "minecraft:calibrated_sculk_sensor"
        } else {
            "minecraft:sculk_sensor"
        }))
    }
}
