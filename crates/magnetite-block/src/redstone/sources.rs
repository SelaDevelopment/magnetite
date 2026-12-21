// Levers, buttons, plates, tripwire and other power sources.

use super::{face_center, face_rigid};
use crate::behaviour::{Behaviour, PlaceContext, Shot, UseContext, UseResult};
use crate::blocks::util::water_at;
use crate::level::{Dir, EntityRef, Level, Pos, center, offset};
use crate::plugin::kinds;
use crate::state::{self, block_id};
use crate::ticking;
use crate::update::{set_block, update_neighbors_at};
use magnetite_nbt::Tag;
use magnetite_world::BlockEntity;

fn dir_of(s: u32, key: &str) -> Dir {
    state::prop(s, key)
        .and_then(Dir::from_name)
        .unwrap_or(Dir::North)
}

// Direction a face attached block connects to.
fn connected_direction(s: u32) -> Dir {
    match state::prop(s, "face") {
        Some("ceiling") => Dir::Down,
        Some("floor") => Dir::Up,
        _ => dir_of(s, "facing"),
    }
}

fn can_attach(level: &dyn Level, pos: Pos, dir: Dir) -> bool {
    ticking::face_sturdy(level.block(offset(pos, dir)), dir.opposite())
}

fn face_attached_placement(level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
    for d in ctx.nearest_looking_directions() {
        let s = if !d.is_horizontal() {
            let face = if d == Dir::Up { "ceiling" } else { "floor" };
            state::with(
                state::with(default, "face", face),
                "facing",
                ctx.horizontal_facing().name(),
            )
        } else {
            state::with(
                state::with(default, "face", "wall"),
                "facing",
                d.opposite().name(),
            )
        };
        if can_attach(level, ctx.pos, connected_direction(s).opposite()) {
            return Some(s);
        }
    }
    None
}

// Lever.
struct Lever;

fn attached_neighbors(level: &mut dyn Level, s: u32, pos: Pos) {
    let front = connected_direction(s).opposite();
    let id = block_id(s);
    update_neighbors_at(level, pos, id);
    update_neighbors_at(level, offset(pos, front), id);
}

fn powered_directional_signal(s: u32, dir: Dir) -> i32 {
    if state::flag(s, "powered") && connected_direction(s) == dir {
        15
    } else {
        0
    }
}

impl Behaviour for Lever {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        face_attached_placement(level, ctx, default)
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        dir: Dir,
        _np: Pos,
        _n: u32,
    ) -> u32 {
        attached_update_shape(level, s, pos, dir)
    }

    fn can_survive(&self, level: &dyn Level, s: u32, pos: Pos) -> bool {
        can_attach(level, pos, connected_direction(s).opposite())
    }

    fn use_without_item(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _ctx: &mut UseContext,
    ) -> UseResult {
        pull_lever(level, s, pos);
        UseResult::Success
    }

    fn affect_neighbors_after_removal(&self, level: &mut dyn Level, s: u32, pos: Pos, moved: bool) {
        if !moved && state::flag(s, "powered") {
            attached_neighbors(level, s, pos);
        }
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn signal(&self, _level: &dyn Level, s: u32, _pos: Pos, _dir: Dir) -> i32 {
        if state::flag(s, "powered") { 15 } else { 0 }
    }

    fn direct_signal(&self, _level: &dyn Level, s: u32, _pos: Pos, dir: Dir) -> i32 {
        powered_directional_signal(s, dir)
    }
}

fn attached_update_shape(level: &dyn Level, s: u32, pos: Pos, dir: Dir) -> u32 {
    if connected_direction(s).opposite() == dir && !can_attach(level, pos, dir) {
        0
    } else {
        s
    }
}

/// Flips a lever. Nobody is named as the one who pulled it.
pub fn pull_lever(level: &mut dyn Level, s: u32, pos: Pos) {
    let on = !state::flag(s, "powered");
    if !crate::plugin::switches(pos, on) {
        return;
    }
    let new = state::with_flag(s, "powered", on);
    set_block(level, pos, new, 3);
    attached_neighbors(level, new, pos);
    let pitch = if state::flag(new, "powered") {
        0.6
    } else {
        0.5
    };
    level.sound(center(pos), "minecraft:block.lever.click", 0.3, pitch);
    let event = activation(state::flag(new, "powered"));
    crate::game_event(level, event, pos, None, None);
}

// Game event of a switch that turned on or off.
fn activation(on: bool) -> crate::GameEvent {
    if on {
        crate::GameEvent::BlockActivate
    } else {
        crate::GameEvent::BlockDeactivate
    }
}

// Buttons.
struct Button {
    arrows: bool,
    ticks: i32,
    on: &'static str,
    off: &'static str,
}

static STONE_BUTTON: Button = Button {
    arrows: false,
    ticks: 20,
    on: "minecraft:block.stone_button.click_on",
    off: "minecraft:block.stone_button.click_off",
};
static WOOD_BUTTON: Button = Button {
    arrows: true,
    ticks: 30,
    on: "minecraft:block.wooden_button.click_on",
    off: "minecraft:block.wooden_button.click_off",
};
static NETHER_BUTTON: Button = Button {
    arrows: true,
    ticks: 30,
    on: "minecraft:block.nether_wood_button.click_on",
    off: "minecraft:block.nether_wood_button.click_off",
};
static BAMBOO_BUTTON: Button = Button {
    arrows: true,
    ticks: 30,
    on: "minecraft:block.bamboo_wood_button.click_on",
    off: "minecraft:block.bamboo_wood_button.click_off",
};
static CHERRY_BUTTON: Button = Button {
    arrows: true,
    ticks: 30,
    on: "minecraft:block.cherry_wood_button.click_on",
    off: "minecraft:block.cherry_wood_button.click_off",
};

impl Button {
    fn press(&self, level: &mut dyn Level, s: u32, pos: Pos, by: Option<i32>) {
        if !crate::plugin::switches(pos, true) {
            return;
        }
        set_block(level, pos, state::with_flag(s, "powered", true), 3);
        attached_neighbors(level, s, pos);
        level.schedule_tick(pos, block_id(s), self.ticks, 0);
        level.sound_by(by, center(pos), self.on, 1.0, 1.0);
        crate::game_event(level, crate::GameEvent::BlockActivate, pos, by, None);
    }

    fn check_pressed(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        let arrow = if self.arrows {
            let (min, max) = outline_bounds(level, s, pos);
            level
                .entities_in_box(min, max)
                .into_iter()
                .find(|e| is_arrow(&e.kind))
        } else {
            None
        };
        let pressed = arrow.is_some();
        let was = state::flag(s, "powered");
        if !was
            && let Some(a) = &arrow
            && crate::plugin::trigger(a, pos)
        {
            return;
        }
        if pressed != was {
            if !crate::plugin::switches(pos, pressed) {
                return;
            }
            set_block(level, pos, state::with_flag(s, "powered", pressed), 3);
            attached_neighbors(level, s, pos);
            let name = if pressed { self.on } else { self.off };
            level.sound(center(pos), name, 1.0, 1.0);
            crate::game_event(level, activation(pressed), pos, arrow.map(|a| a.id), None);
        }
        if pressed {
            level.schedule_tick(pos, block_id(s), self.ticks, 0);
        }
    }
}

// The box around the outline of a block. A block without one fills its cell.
fn outline_bounds(level: &dyn Level, s: u32, pos: Pos) -> ([f64; 3], [f64; 3]) {
    let shape = level.outline(s, pos);
    let (mut min, mut max) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for b in &shape {
        for i in 0..3 {
            min[i] = min[i].min(b[i]);
            max[i] = max[i].max(b[i + 3]);
        }
    }
    if shape.is_empty() {
        (min, max) = ([0.0; 3], [1.0; 3]);
    }
    let cell = pos.map(f64::from);
    (
        std::array::from_fn(|i| cell[i] + min[i]),
        std::array::from_fn(|i| cell[i] + max[i]),
    )
}

fn is_arrow(kind: &str) -> bool {
    matches!(
        kind,
        "minecraft:arrow" | "minecraft:spectral_arrow" | "minecraft:trident"
    )
}

impl Behaviour for Button {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        face_attached_placement(level, ctx, default)
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        dir: Dir,
        _np: Pos,
        _n: u32,
    ) -> u32 {
        attached_update_shape(level, s, pos, dir)
    }

    fn can_survive(&self, level: &dyn Level, s: u32, pos: Pos) -> bool {
        can_attach(level, pos, connected_direction(s).opposite())
    }

    fn use_without_item(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if state::flag(s, "powered") {
            return UseResult::Consume;
        }
        self.press(level, s, pos, Some(ctx.player));
        UseResult::Success
    }

    fn affect_neighbors_after_removal(&self, level: &mut dyn Level, s: u32, pos: Pos, moved: bool) {
        if !moved && state::flag(s, "powered") {
            attached_neighbors(level, s, pos);
        }
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        if state::flag(s, "powered") {
            self.check_pressed(level, s, pos);
        }
    }

    fn is_entity_sensitive(&self, _s: u32) -> bool {
        true
    }

    fn entity_inside(&self, level: &mut dyn Level, s: u32, pos: Pos, _e: &EntityRef) {
        if self.arrows && !state::flag(s, "powered") {
            self.check_pressed(level, s, pos);
        }
    }

    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _hit: [f64; 3],
        _face: Dir,
        shot: &Shot<'_>,
    ) {
        if self.arrows && is_arrow(shot.kind) && !state::flag(s, "powered") {
            let arrow = shot.id.map(|id| EntityRef {
                id,
                kind: shot.kind.to_owned(),
                pos: shot.at,
                living: false,
                spectator: false,
                ignores_triggers: false,
                on_ground: false,
            });
            if arrow.is_some_and(|a| crate::plugin::trigger(&a, pos)) {
                return;
            }
            self.press(level, s, pos, None);
        }
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn signal(&self, _level: &dyn Level, s: u32, _pos: Pos, _dir: Dir) -> i32 {
        if state::flag(s, "powered") { 15 } else { 0 }
    }

    fn direct_signal(&self, _level: &dyn Level, s: u32, _pos: Pos, dir: Dir) -> i32 {
        powered_directional_signal(s, dir)
    }
}

// Pressure plates.
#[derive(PartialEq)]
enum Sensitivity {
    Everything,
    Mobs,
    Weighted(i32),
}

struct Plate {
    sensitivity: Sensitivity,
    on: &'static str,
    off: &'static str,
}

static WOOD_PLATE: Plate = Plate {
    sensitivity: Sensitivity::Everything,
    on: "minecraft:block.wooden_pressure_plate.click_on",
    off: "minecraft:block.wooden_pressure_plate.click_off",
};
static NETHER_PLATE: Plate = Plate {
    sensitivity: Sensitivity::Everything,
    on: "minecraft:block.nether_wood_pressure_plate.click_on",
    off: "minecraft:block.nether_wood_pressure_plate.click_off",
};
static BAMBOO_PLATE: Plate = Plate {
    sensitivity: Sensitivity::Everything,
    on: "minecraft:block.bamboo_wood_pressure_plate.click_on",
    off: "minecraft:block.bamboo_wood_pressure_plate.click_off",
};
static CHERRY_PLATE: Plate = Plate {
    sensitivity: Sensitivity::Everything,
    on: "minecraft:block.cherry_wood_pressure_plate.click_on",
    off: "minecraft:block.cherry_wood_pressure_plate.click_off",
};
static STONE_PLATE: Plate = Plate {
    sensitivity: Sensitivity::Mobs,
    on: "minecraft:block.stone_pressure_plate.click_on",
    off: "minecraft:block.stone_pressure_plate.click_off",
};
static LIGHT_PLATE: Plate = Plate {
    sensitivity: Sensitivity::Weighted(15),
    on: "minecraft:block.metal_pressure_plate.click_on",
    off: "minecraft:block.metal_pressure_plate.click_off",
};
static HEAVY_PLATE: Plate = Plate {
    sensitivity: Sensitivity::Weighted(150),
    on: "minecraft:block.metal_pressure_plate.click_on",
    off: "minecraft:block.metal_pressure_plate.click_off",
};

impl Plate {
    fn weighted(&self) -> bool {
        matches!(self.sensitivity, Sensitivity::Weighted(_))
    }

    fn signal_of(&self, s: u32) -> i32 {
        if self.weighted() {
            state::int(s, "power")
        } else if state::flag(s, "powered") {
            15
        } else {
            0
        }
    }

    fn with_signal(&self, s: u32, signal: i32) -> u32 {
        if self.weighted() {
            state::with_int(s, "power", signal)
        } else {
            state::with_flag(s, "powered", signal > 0)
        }
    }

    fn pressed_time(&self) -> i32 {
        if self.weighted() { 10 } else { 20 }
    }

    // Plugins decide for each entity when the plate turns on. Weighted plates always ask.
    fn strength(&self, level: &dyn Level, pos: Pos, was: bool) -> i32 {
        let min = [
            pos[0] as f64 + 0.0625,
            pos[1] as f64,
            pos[2] as f64 + 0.0625,
        ];
        let max = [
            pos[0] as f64 + 0.9375,
            pos[1] as f64 + 0.25,
            pos[2] as f64 + 0.9375,
        ];
        let asks = (self.weighted() || !was) && crate::plugin::listening(kinds::PHYSICAL);
        let found = level.entities_in_box(min, max);
        let mut on = found
            .iter()
            .filter(|e| !e.spectator && !e.ignores_triggers)
            .filter(|e| self.sensitivity != Sensitivity::Mobs || e.living)
            .filter(|e| !asks || !crate::plugin::trigger(e, pos));
        let count = if self.weighted() {
            on.count() as i32
        } else {
            i32::from(on.next().is_some())
        };
        match self.sensitivity {
            Sensitivity::Weighted(max_weight) => {
                let count = count.min(max_weight);
                if count > 0 {
                    let percent = count.min(max_weight) as f32 / max_weight as f32;
                    (percent * 15.0).ceil() as i32
                } else {
                    0
                }
            }
            _ => {
                if count > 0 {
                    15
                } else {
                    0
                }
            }
        }
    }

    fn check_pressed(&self, level: &mut dyn Level, pos: Pos, s: u32, old: i32, by: Option<i32>) {
        let was = old > 0;
        let mut signal = self.strength(level, pos, was);
        if was != (signal > 0) {
            signal = crate::plugin::current(pos, old, signal);
        }
        let is = signal > 0;
        if old != signal {
            set_block(level, pos, self.with_signal(s, signal), 2);
            self.update_neighbours(level, pos, s);
        }
        if !is && was {
            level.sound(center(pos), self.off, 1.0, 1.0);
            crate::game_event(level, crate::GameEvent::BlockDeactivate, pos, by, None);
        } else if is && !was {
            level.sound(center(pos), self.on, 1.0, 1.0);
            crate::game_event(level, crate::GameEvent::BlockActivate, pos, by, None);
        }
        if is {
            level.schedule_tick(pos, block_id(s), self.pressed_time(), 0);
        }
    }

    fn update_neighbours(&self, level: &mut dyn Level, pos: Pos, s: u32) {
        let id = block_id(s);
        update_neighbors_at(level, pos, id);
        update_neighbors_at(level, offset(pos, Dir::Down), id);
    }
}

impl Behaviour for Plate {
    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        dir: Dir,
        _np: Pos,
        _n: u32,
    ) -> u32 {
        if dir == Dir::Down && !self.can_survive(level, s, pos) {
            0
        } else {
            s
        }
    }

    fn can_survive(&self, level: &dyn Level, _s: u32, pos: Pos) -> bool {
        let below = offset(pos, Dir::Down);
        face_rigid(level, below, Dir::Up) || face_center(level, below, Dir::Up)
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        let signal = self.signal_of(s);
        if signal > 0 {
            self.check_pressed(level, pos, s, signal, None);
        }
    }

    fn is_entity_sensitive(&self, _s: u32) -> bool {
        true
    }

    fn entity_inside(&self, level: &mut dyn Level, s: u32, pos: Pos, e: &EntityRef) {
        if self.signal_of(s) == 0 && !e.spectator && !e.ignores_triggers {
            self.check_pressed(level, pos, s, 0, Some(e.id));
        }
    }

    fn affect_neighbors_after_removal(&self, level: &mut dyn Level, s: u32, pos: Pos, moved: bool) {
        if !moved && self.signal_of(s) > 0 {
            self.update_neighbours(level, pos, s);
        }
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn signal(&self, _level: &dyn Level, s: u32, _pos: Pos, _dir: Dir) -> i32 {
        self.signal_of(s)
    }

    fn direct_signal(&self, _level: &dyn Level, s: u32, _pos: Pos, dir: Dir) -> i32 {
        if dir == Dir::Up { self.signal_of(s) } else { 0 }
    }
}

// Redstone block.
struct PoweredBlock;

impl Behaviour for PoweredBlock {
    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn signal(&self, _level: &dyn Level, _s: u32, _pos: Pos, _dir: Dir) -> i32 {
        15
    }
}

// Target block.
struct Target;

fn target_strength(hit: [f64; 3], face: Dir) -> i32 {
    let frac = |v: f64| v - v.floor();
    let dx = (frac(hit[0]) - 0.5).abs();
    let dy = (frac(hit[1]) - 0.5).abs();
    let dz = (frac(hit[2]) - 0.5).abs();
    let distance = match face {
        Dir::Up | Dir::Down => dx.max(dz),
        Dir::North | Dir::South => dx.max(dy),
        _ => dy.max(dz),
    };
    1.max((15.0 * ((0.5 - distance) / 0.5).clamp(0.0, 1.0)).ceil() as i32)
}

impl Behaviour for Target {
    fn projectile_hit(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        hit: [f64; 3],
        face: Dir,
        shot: &Shot<'_>,
    ) {
        let strength = target_strength(hit, face);
        let duration = if is_arrow(shot.kind) { 20 } else { 8 };
        let id = block_id(s);
        if !level.has_scheduled_tick(pos, id) {
            let Some(strength) = crate::asks::target_hit(shot.id, pos, face, strength) else {
                return;
            };
            let strength = crate::plugin::current(pos, state::int(s, "power"), strength);
            set_block(level, pos, state::with_int(s, "power", strength), 3);
            level.schedule_tick(pos, id, duration, 0);
        }
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        let power = state::int(s, "power");
        if power != 0 && crate::plugin::current(pos, power, 0) == 0 {
            set_block(level, pos, state::with_int(s, "power", 0), 3);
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

    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn signal(&self, _level: &dyn Level, s: u32, _pos: Pos, _dir: Dir) -> i32 {
        state::int(s, "power")
    }
}

// Daylight detector.
struct Daylight;

fn update_daylight(level: &mut dyn Level, s: u32, pos: Pos) {
    let mut target = (level.sky_light(pos) - level.sky_darken()).max(0);
    if state::flag(s, "inverted") {
        target = 15 - target;
    } else if target > 0 {
        let mut angle = level.sun_angle();
        let offset = if angle < std::f32::consts::PI {
            0.0
        } else {
            std::f32::consts::TAU
        };
        angle += (offset - angle) * 0.2;
        target = (target as f32 * angle.cos()).round() as i32;
    }
    let old = state::int(s, "power");
    let target = crate::plugin::current(pos, old, target.clamp(0, 15));
    if old != target {
        set_block(level, pos, state::with_int(s, "power", target), 3);
    }
}

pub(super) fn tick_daylight(level: &mut dyn Level, pos: Pos) {
    let s = level.block(pos);
    if state::is(s, "minecraft:daylight_detector")
        && level.game_time() % 20 == 0
        && level.dim_type().has_skylight
    {
        update_daylight(level, s, pos);
    }
}

impl Behaviour for Daylight {
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if !ctx.may_build {
            return UseResult::Pass;
        }
        let new = state::with_flag(s, "inverted", !state::flag(s, "inverted"));
        set_block(level, pos, new, 2);
        let what = crate::GameEvent::BlockChange;
        crate::game_event(level, what, pos, Some(ctx.player), Some(new));
        update_daylight(level, new, pos);
        UseResult::Success
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn signal(&self, _level: &dyn Level, s: u32, _pos: Pos, _dir: Dir) -> i32 {
        state::int(s, "power")
    }

    fn new_block_entity(&self, _s: u32) -> Option<BlockEntity> {
        Some(BlockEntity::new("minecraft:daylight_detector"))
    }
}

// Lightning rod.
struct Rod;

fn rod_neighbors(level: &mut dyn Level, s: u32, pos: Pos) {
    let front = dir_of(s, "facing").opposite();
    update_neighbors_at(level, offset(pos, front), block_id(s));
}

/// A lightning bolt struck the rod.
pub fn lightning_rod_struck(level: &mut dyn Level, pos: Pos) {
    let s = level.block(pos);
    if !state::has(s, "powered") || !state::name(s).ends_with("lightning_rod") {
        return;
    }
    if !state::flag(s, "powered") && !crate::plugin::switches_fully(pos, true) {
        return;
    }
    let new = state::with_flag(s, "powered", true);
    set_block(level, pos, new, 3);
    rod_neighbors(level, new, pos);
    level.schedule_tick(pos, block_id(s), 8, 0);
    let axis = match dir_of(s, "facing").axis() {
        "x" => 0,
        "y" => 1,
        _ => 2,
    };
    level.level_event(3002, pos, axis);
}

impl Behaviour for Rod {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let water = water_at(level, ctx.pos);
        Some(state::with_flag(
            state::with(default, "facing", ctx.face.name()),
            "waterlogged",
            water,
        ))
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
        if state::flag(s, "powered") && !crate::plugin::switches_fully(pos, false) {
            return;
        }
        set_block(level, pos, state::with_flag(s, "powered", false), 3);
        rod_neighbors(level, s, pos);
    }

    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, old: u32, _moved: bool) {
        if block_id(old) != block_id(s)
            && state::flag(s, "powered")
            && !level.has_scheduled_tick(pos, block_id(s))
        {
            level.schedule_tick(pos, block_id(s), 8, 0);
        }
    }

    fn affect_neighbors_after_removal(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        _moved: bool,
    ) {
        if state::flag(s, "powered") {
            rod_neighbors(level, s, pos);
        }
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn signal(&self, _level: &dyn Level, s: u32, _pos: Pos, _dir: Dir) -> i32 {
        if state::flag(s, "powered") { 15 } else { 0 }
    }

    fn direct_signal(&self, _level: &dyn Level, s: u32, _pos: Pos, dir: Dir) -> i32 {
        if state::flag(s, "powered") && dir_of(s, "facing") == dir {
            15
        } else {
            0
        }
    }

    fn is_randomly_ticking(&self, s: u32) -> bool {
        super::consumers::weathering(s).is_some_and(|b| b.is_randomly_ticking(s))
    }

    fn random_tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        if let Some(b) = super::consumers::weathering(s) {
            b.random_tick(level, s, pos);
        }
    }
}

// Tripwire.
struct Tripwire;
struct Hook;

fn is_hook(s: u32) -> bool {
    state::is(s, "minecraft:tripwire_hook")
}

fn is_wire(s: u32) -> bool {
    state::is(s, "minecraft:tripwire")
}

fn wire_connects_to(s: u32, dir: Dir) -> bool {
    if is_hook(s) {
        dir_of(s, "facing") == dir.opposite()
    } else {
        is_wire(s)
    }
}

fn tripwire_update_source(level: &mut dyn Level, pos: Pos, s: u32) {
    for dir in [Dir::South, Dir::West] {
        for i in 1..42 {
            let test = [
                pos[0] + dir.step()[0] * i,
                pos[1],
                pos[2] + dir.step()[2] * i,
            ];
            let b = level.block(test);
            if is_hook(b) {
                if dir_of(b, "facing") == dir.opposite() {
                    hook_calculate(level, test, b, false, true, i, Some(s));
                }
                break;
            }
            if !is_wire(b) {
                break;
            }
        }
    }
}

fn tripwire_check(level: &mut dyn Level, pos: Pos, entities: &[EntityRef]) {
    let s = level.block(pos);
    if !is_wire(s) {
        return;
    }
    let was = state::flag(s, "powered");
    let should = entities.iter().any(|e| !e.ignores_triggers);
    if should && !was {
        let mut touching = entities.iter().filter(|e| !e.ignores_triggers);
        if touching.all(|e| crate::plugin::trigger(e, pos)) {
            return;
        }
    }
    if should != was {
        let new = state::with_flag(s, "powered", should);
        set_block(level, pos, new, 3);
        tripwire_update_source(level, pos, new);
    }
    let id = block_id(s);
    if should {
        level.schedule_tick(pos, id, 10, 0);
    } else if was {
        level.schedule_tick(pos, id, 1, 0);
    }
}

/// An entity entered or left a tripwire.
pub fn tripwire_entity_changed(level: &mut dyn Level, pos: Pos, entity: &EntityRef) {
    let s = level.block(pos);
    if is_wire(s) && !state::flag(s, "powered") && !level.has_scheduled_tick(pos, block_id(s)) {
        tripwire_check(level, pos, std::slice::from_ref(entity));
    }
}

fn wire_connected(dir: Dir, level: &dyn Level, pos: Pos) -> bool {
    wire_connects_to(level.block(offset(pos, dir)), dir)
}

impl Behaviour for Tripwire {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let mut s = default;
        for d in Dir::PLANE {
            s = state::with_flag(s, d.name(), wire_connected(d, level, ctx.pos));
        }
        Some(s)
    }

    fn update_shape(
        &self,
        _level: &mut dyn Level,
        s: u32,
        _pos: Pos,
        dir: Dir,
        _np: Pos,
        n: u32,
    ) -> u32 {
        if dir.is_horizontal() {
            state::with_flag(s, dir.name(), wire_connects_to(n, dir))
        } else {
            s
        }
    }

    fn on_place(&self, level: &mut dyn Level, s: u32, pos: Pos, old: u32, _moved: bool) {
        if block_id(old) != block_id(s) {
            tripwire_update_source(level, pos, s);
        }
    }

    fn affect_neighbors_after_removal(&self, level: &mut dyn Level, s: u32, pos: Pos, moved: bool) {
        if !moved {
            tripwire_update_source(level, pos, state::with_flag(s, "powered", true));
        }
    }

    fn is_entity_sensitive(&self, _s: u32) -> bool {
        true
    }

    fn entity_inside(&self, level: &mut dyn Level, _s: u32, pos: Pos, e: &EntityRef) {
        tripwire_entity_changed(level, pos, e);
    }

    fn tick(&self, level: &mut dyn Level, _s: u32, pos: Pos) {
        if state::flag(level.block(pos), "powered") {
            let min = [pos[0] as f64, pos[1] as f64, pos[2] as f64];
            let attached = state::flag(level.block(pos), "attached");
            let (lo, hi) = if attached {
                (1.0 / 16.0, 2.5 / 16.0)
            } else {
                (0.0, 0.5)
            };
            let entities = level.entities_in_box(
                [min[0], min[1] + lo, min[2]],
                [min[0] + 1.0, min[1] + hi, min[2] + 1.0],
            );
            tripwire_check(level, pos, &entities);
        }
    }
}

/// A player cuts a tripwire with shears and its hooks stay quiet.
pub fn disarm_tripwire(level: &mut dyn Level, pos: Pos, player: i32) {
    let s = level.block(pos);
    if is_wire(s) {
        set_block(level, pos, state::with_flag(s, "disarmed", true), 260);
        crate::game_event(level, crate::GameEvent::Shear, pos, Some(player), None);
    }
}

fn hook_notify(level: &mut dyn Level, pos: Pos, dir: Dir, id: u32) {
    let front = dir.opposite();
    update_neighbors_at(level, pos, id);
    update_neighbors_at(level, offset(pos, front), id);
}

fn hook_emit(
    level: &mut dyn Level,
    pos: Pos,
    attached: bool,
    powered: bool,
    was_attached: bool,
    was_powered: bool,
) {
    let c = center(pos);
    use crate::GameEvent as G;
    let event = if powered && !was_powered {
        level.sound(c, "minecraft:block.tripwire.click_on", 0.4, 0.6);
        G::BlockActivate
    } else if !powered && was_powered {
        level.sound(c, "minecraft:block.tripwire.click_off", 0.4, 0.5);
        G::BlockDeactivate
    } else if attached && !was_attached {
        level.sound(c, "minecraft:block.tripwire.attach", 0.4, 0.7);
        G::BlockAttach
    } else if !attached && was_attached {
        let pitch = 1.2 / (level.next_float() * 0.2 + 0.9);
        level.sound(c, "minecraft:block.tripwire.detach", 0.4, pitch);
        G::BlockDetach
    } else {
        return;
    };
    crate::game_event(level, event, pos, None, None);
}

fn hook_calculate(
    level: &mut dyn Level,
    pos: Pos,
    s: u32,
    destroyed: bool,
    can_update: bool,
    wire_source: i32,
    wire_state: Option<u32>,
) {
    if !is_hook(s) {
        return;
    }
    let dir = dir_of(s, "facing");
    let was_attached = state::flag(s, "attached");
    let was_powered = state::flag(s, "powered");
    let hook_id = block_id(s);
    let mut attached = !destroyed;
    let mut powered = false;
    let mut receiver = 0;
    let mut wires: [Option<u32>; 42] = [None; 42];
    let at = |i: i32| {
        let st = dir.step();
        [pos[0] + st[0] * i, pos[1], pos[2] + st[2] * i]
    };
    for i in 1..42 {
        let mut w = level.block(at(i));
        if is_hook(w) {
            if dir_of(w, "facing") == dir.opposite() {
                receiver = i;
            }
            break;
        }
        if !is_wire(w) && i != wire_source {
            wires[i as usize] = None;
            attached = false;
        } else {
            if i == wire_source {
                w = wire_state.unwrap_or(w);
            }
            let armed = !state::flag(w, "disarmed");
            let wp = state::flag(w, "powered");
            powered |= armed && wp;
            wires[i as usize] = Some(w);
            if i == wire_source {
                level.schedule_tick(pos, hook_id, 10, 0);
                attached &= armed;
            }
        }
    }
    attached &= receiver > 1;
    powered &= attached;
    if powered != was_powered && !crate::plugin::switches(pos, powered) && !destroyed {
        return;
    }
    let new = state::with_flag(
        state::with_flag(state::default_state(s), "attached", attached),
        "powered",
        powered,
    );
    if receiver > 0 {
        let test = at(receiver);
        let opposite = dir.opposite();
        set_block(level, test, state::with(new, "facing", opposite.name()), 3);
        hook_notify(level, test, opposite, hook_id);
        if !is_hook(level.block(pos)) {
            hook_removed(level, pos, new);
            return;
        }
        hook_emit(level, test, attached, powered, was_attached, was_powered);
    }
    hook_emit(level, pos, attached, powered, was_attached, was_powered);
    if !destroyed {
        set_block(level, pos, state::with(new, "facing", dir.name()), 3);
        if can_update {
            hook_notify(level, pos, dir, hook_id);
        }
    }
    if was_attached != attached {
        for i in 1..receiver {
            let test = at(i);
            if let Some(w) = wires[i as usize] {
                let cur = level.block(test);
                if is_wire(cur) || is_hook(cur) {
                    set_block(level, test, state::with_flag(w, "attached", attached), 3);
                }
            }
        }
    }
}

fn hook_removed(level: &mut dyn Level, pos: Pos, s: u32) {
    let attached = state::flag(s, "attached");
    let powered = state::flag(s, "powered");
    if attached || powered {
        hook_calculate(level, pos, s, true, false, -1, None);
    }
    if powered {
        hook_notify(level, pos, dir_of(s, "facing"), block_id(s));
    }
}

/// Recomputes a hook after it was placed.
pub(super) fn hook_placed(level: &mut dyn Level, pos: Pos, s: u32) {
    hook_calculate(level, pos, s, false, false, -1, None);
}

impl Behaviour for Hook {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        for d in ctx.nearest_looking_directions() {
            if d.is_horizontal() {
                let s = state::with(default, "facing", d.opposite().name());
                if self.can_survive(level, s, ctx.pos) {
                    return Some(s);
                }
            }
        }
        None
    }

    fn update_shape(
        &self,
        level: &mut dyn Level,
        s: u32,
        pos: Pos,
        dir: Dir,
        _np: Pos,
        _n: u32,
    ) -> u32 {
        if dir.opposite() == dir_of(s, "facing") && !self.can_survive(level, s, pos) {
            0
        } else {
            s
        }
    }

    fn can_survive(&self, level: &dyn Level, s: u32, pos: Pos) -> bool {
        let d = dir_of(s, "facing");
        ticking::face_sturdy(level.block(offset(pos, d.opposite())), d)
    }

    fn placed_by(&self, level: &mut dyn Level, s: u32, pos: Pos, _player: Option<i32>) {
        hook_placed(level, pos, s);
    }

    fn tick(&self, level: &mut dyn Level, s: u32, pos: Pos) {
        hook_calculate(level, pos, s, false, true, -1, None);
    }

    fn affect_neighbors_after_removal(&self, level: &mut dyn Level, s: u32, pos: Pos, moved: bool) {
        if !moved {
            hook_removed(level, pos, s);
        }
    }

    fn is_signal_source(&self, _s: u32) -> bool {
        true
    }

    fn signal(&self, _level: &dyn Level, s: u32, _pos: Pos, _dir: Dir) -> i32 {
        if state::flag(s, "powered") { 15 } else { 0 }
    }

    fn direct_signal(&self, _level: &dyn Level, s: u32, _pos: Pos, dir: Dir) -> i32 {
        if state::flag(s, "powered") && dir_of(s, "facing") == dir {
            15
        } else {
            0
        }
    }
}

// Trapped chest support for the container owner.

/// Redstone output of a trapped chest from its open count.
pub fn trapped_chest_signal(level: &dyn Level, pos: Pos) -> i32 {
    level
        .block_entity(pos)
        .and_then(|be| be.data.get("OpenCount"))
        .and_then(Tag::as_i64)
        .unwrap_or(0)
        .clamp(0, 15) as i32
}

/// Stores the viewer count of a trapped chest and updates neighbours when it changed.
pub fn trapped_chest_viewers_changed(level: &mut dyn Level, pos: Pos, count: i32) {
    let old = trapped_chest_signal(level, pos);
    if let Some(be) = level.block_entity_mut(pos) {
        be.data.insert("OpenCount".into(), Tag::Int(count));
    }
    if old != count.clamp(0, 15) {
        crate::plugin::current(pos, old, count.clamp(0, 15));
        let id = block_id(level.block(pos));
        update_neighbors_at(level, pos, id);
        update_neighbors_at(level, offset(pos, Dir::Down), id);
    }
}

static LEVER: Lever = Lever;
static POWERED_BLOCK: PoweredBlock = PoweredBlock;
static TARGET: Target = Target;
static DAYLIGHT: Daylight = Daylight;
static ROD: Rod = Rod;
static TRIPWIRE: Tripwire = Tripwire;
static HOOK: Hook = Hook;

fn button_for(prefix: &str) -> &'static Button {
    match prefix {
        "stone" | "polished_blackstone" => &STONE_BUTTON,
        "crimson" | "warped" => &NETHER_BUTTON,
        "bamboo" => &BAMBOO_BUTTON,
        "cherry" => &CHERRY_BUTTON,
        _ => &WOOD_BUTTON,
    }
}

/// An explosion hit a block.
pub fn explosion_hit(level: &mut dyn Level, pos: Pos) {
    let s = level.block(pos);
    let name = state::name(s);
    if name == "minecraft:lever" {
        pull_lever(level, s, pos);
    } else if let Some(prefix) = name
        .strip_prefix("minecraft:")
        .and_then(|n| n.strip_suffix("_button"))
    {
        if !state::flag(s, "powered") {
            button_for(prefix).press(level, s, pos, None);
        }
    } else if name == "minecraft:bell" {
        super::consumers::ring_bell(level, pos, None, None);
    }
}

pub(super) fn lookup(name: &str) -> Option<&'static dyn Behaviour> {
    if let Some(prefix) = name.strip_suffix("_button") {
        return Some(button_for(prefix));
    }
    if let Some(prefix) = name.strip_suffix("_pressure_plate") {
        return Some(match prefix {
            "stone" | "polished_blackstone" => &STONE_PLATE,
            "light_weighted" => &LIGHT_PLATE,
            "heavy_weighted" => &HEAVY_PLATE,
            "crimson" | "warped" => &NETHER_PLATE,
            "bamboo" => &BAMBOO_PLATE,
            "cherry" => &CHERRY_PLATE,
            _ => &WOOD_PLATE,
        });
    }
    if name.ends_with("lightning_rod") {
        return Some(&ROD);
    }
    match name {
        "lever" => Some(&LEVER),
        "redstone_block" => Some(&POWERED_BLOCK),
        "target" => Some(&TARGET),
        "daylight_detector" => Some(&DAYLIGHT),
        "tripwire" => Some(&TRIPWIRE),
        "tripwire_hook" => Some(&HOOK),
        _ => None,
    }
}
