// Fences, bars, glass panes, walls, fence gates, doors and trapdoors.

use super::util::*;
use crate::behaviour::{Behaviour, PlaceContext, UseContext, UseResult, behaviour};
use crate::level::{Dir, Level, Pos, flags, offset};
use crate::redstone::{best_neighbor_signal, has_neighbor_signal};
use crate::state::{block_id, flag, prop, with, with_flag};

const SIDES: [Dir; 4] = [Dir::North, Dir::East, Dir::South, Dir::West];

// Whether plugins let power open or close a door like block. Doors read both halves.
fn opens(level: &dyn Level, pos: Pos, half: Option<Pos>, on: bool) -> bool {
    let read = |p: Pos| best_neighbor_signal(level, p);
    let power = read(pos).max(half.map_or(0, read));
    let old = if on { 0 } else { 15 };
    (crate::plugin::current(pos, old, power) > 0) == on
}

fn is_gate(state: u32) -> bool {
    magnetite_data::block_data::is_a(state, "FenceGateBlock")
}

fn gate_connects(state: u32, dir: Dir) -> bool {
    is_gate(state) && facing(state).axis() == dir.clockwise().axis()
}

/// Fences.
pub struct Fence;

impl Fence {
    fn connects(this: u32, state: u32, sturdy: bool, dir: Dir) -> bool {
        let wooden = |s: u32| in_tag(s, "minecraft:wooden_fences");
        let same = in_tag(state, "minecraft:fences") && wooden(state) == wooden(this);
        (!connection_exception(state) && sturdy) || same || gate_connects(state, dir)
    }
}

impl Behaviour for Fence {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let mut s = waterlog_from(level, ctx.pos, default);
        for d in SIDES {
            let n = level.block(offset(ctx.pos, d));
            let c = Self::connects(default, n, face_sturdy(n, d.opposite()), d.opposite());
            s = with_flag(s, d.name(), c);
        }
        Some(s)
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        if dir.is_horizontal() {
            let c = Self::connects(state, n, face_sturdy(n, dir.opposite()), dir.opposite());
            with_flag(state, dir.name(), c)
        } else {
            state
        }
    }
}

/// Iron bars and glass panes.
pub struct Bars;

fn attaches(state: u32, sturdy: bool) -> bool {
    (!connection_exception(state) && sturdy)
        || magnetite_data::block_data::is_a(state, "IronBarsBlock")
        || in_tag(state, "minecraft:walls")
}

impl Behaviour for Bars {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let mut s = waterlog_from(level, ctx.pos, default);
        for d in SIDES {
            let n = level.block(offset(ctx.pos, d));
            s = with_flag(s, d.name(), attaches(n, face_sturdy(n, d.opposite())));
        }
        Some(s)
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        if dir.is_horizontal() {
            with_flag(
                state,
                dir.name(),
                attaches(n, face_sturdy(n, dir.opposite())),
            )
        } else {
            state
        }
    }
}

/// Walls.
pub struct Wall;

fn wall_connects(state: u32, sturdy: bool, dir: Dir) -> bool {
    in_tag(state, "minecraft:walls")
        || (!connection_exception(state) && sturdy)
        || magnetite_data::block_data::is_a(state, "IronBarsBlock")
        || gate_connects(state, dir)
}

fn wall_side(connected: bool, above: u32, arm: [i32; 4]) -> &'static str {
    if !connected {
        "none"
    } else if face_covers_part(above, Dir::Down, arm[0], arm[1], arm[2], arm[3]) {
        "tall"
    } else {
        "low"
    }
}

// Test footprints of the wall arms in sixteenths.
const ARMS: [[i32; 4]; 4] = [[7, 0, 9, 9], [7, 7, 16, 9], [7, 7, 9, 16], [0, 7, 9, 9]];

fn wall_shape(state: u32, above: u32, connected: [bool; 4]) -> u32 {
    let mut s = state;
    for (i, d) in SIDES.into_iter().enumerate() {
        s = with(s, d.name(), wall_side(connected[i], above, ARMS[i]));
    }
    let post = wall_post(s, above);
    with_flag(s, "up", post)
}

fn wall_post(s: u32, above: u32) -> bool {
    if magnetite_data::block_data::is_a(above, "WallBlock") && flag(above, "up") {
        return true;
    }
    let none = |d: Dir| prop(s, d.name()) == Some("none");
    let (n, e, so, w) = (
        none(Dir::North),
        none(Dir::East),
        none(Dir::South),
        none(Dir::West),
    );
    if (n && so && w && e) || n != so || w != e {
        return true;
    }
    let tall = |d: Dir| prop(s, d.name()) == Some("tall");
    let high = (tall(Dir::North) && tall(Dir::South)) || (tall(Dir::East) && tall(Dir::West));
    if high {
        return false;
    }
    in_tag(above, "minecraft:wall_post_override") || face_covers_part(above, Dir::Down, 7, 7, 9, 9)
}

impl Behaviour for Wall {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let s = waterlog_from(level, ctx.pos, default);
        let mut c = [false; 4];
        for (i, d) in SIDES.into_iter().enumerate() {
            let n = level.block(offset(ctx.pos, d));
            c[i] = wall_connects(n, face_sturdy(n, d.opposite()), d.opposite());
        }
        let above = level.block(offset(ctx.pos, Dir::Up));
        Some(wall_shape(s, above, c))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        n: u32,
    ) -> u32 {
        keep_water(level, state, pos);
        if dir == Dir::Down {
            return state;
        }
        let mut c = [false; 4];
        for (i, d) in SIDES.into_iter().enumerate() {
            c[i] = if d == dir {
                wall_connects(n, face_sturdy(n, d.opposite()), d.opposite())
            } else {
                prop(state, d.name()) != Some("none")
            };
        }
        let above = if dir == Dir::Up {
            n
        } else {
            level.block(offset(pos, Dir::Up))
        };
        wall_shape(state, above, c)
    }
}

fn gate_walls(level: &dyn Level, pos: Pos, facing: Dir) -> bool {
    let w = |d: Dir| in_tag(level.block(offset(pos, d)), "minecraft:walls");
    match facing.axis() {
        "z" => w(Dir::West) || w(Dir::East),
        _ => w(Dir::North) || w(Dir::South),
    }
}

// Sounds of door like blocks by block name.
fn sound_set(state: u32) -> &'static str {
    let n = short(state);
    if n.contains("copper") {
        "copper"
    } else if n.starts_with("iron") {
        "iron"
    } else if n.starts_with("cherry") {
        "cherry"
    } else if n.starts_with("bamboo") {
        "bamboo"
    } else if n.starts_with("crimson") || n.starts_with("warped") {
        "nether"
    } else {
        "wood"
    }
}

fn door_sound(state: u32, open: bool) -> String {
    let o = if open { "open" } else { "close" };
    let kind = match sound_set(state) {
        "copper" => "copper_door",
        "iron" => "iron_door",
        "cherry" => "cherry_wood_door",
        "bamboo" => "bamboo_wood_door",
        "nether" => "nether_wood_door",
        _ => "wooden_door",
    };
    format!("minecraft:block.{kind}.{o}")
}

fn trapdoor_sound(state: u32, open: bool) -> String {
    let o = if open { "open" } else { "close" };
    let kind = match sound_set(state) {
        "copper" => "copper_trapdoor",
        "iron" => "iron_trapdoor",
        "cherry" => "cherry_wood_trapdoor",
        "bamboo" => "bamboo_wood_trapdoor",
        "nether" => "nether_wood_trapdoor",
        _ => "wooden_trapdoor",
    };
    format!("minecraft:block.{kind}.{o}")
}

fn gate_sound(state: u32, open: bool) -> String {
    let o = if open { "open" } else { "close" };
    let kind = match sound_set(state) {
        "cherry" => "cherry_wood_fence_gate",
        "bamboo" => "bamboo_wood_fence_gate",
        "nether" => "nether_wood_fence_gate",
        _ => "fence_gate",
    };
    format!("minecraft:block.{kind}.{o}")
}

// Iron and gold blocks cannot be opened by hand.
fn opens_by_hand(state: u32) -> bool {
    sound_set(state) != "iron" && !short(state).starts_with("gold")
}

/// Fence gates.
pub struct FenceGate;

impl Behaviour for FenceGate {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let open = has_neighbor_signal(level, ctx.pos);
        let dir = ctx.horizontal_facing();
        let mut s = with_dir(default, "facing", dir);
        s = with_flag(s, "open", open);
        s = with_flag(s, "powered", open);
        Some(with_flag(s, "in_wall", gate_walls(level, ctx.pos, dir)))
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        n: u32,
    ) -> u32 {
        if facing(state).clockwise().axis() != dir.axis() {
            return state;
        }
        let other = level.block(offset(pos, dir.opposite()));
        let in_wall = in_tag(n, "minecraft:walls") || in_tag(other, "minecraft:walls");
        with_flag(state, "in_wall", in_wall)
    }
    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        let power = has_neighbor_signal(level, pos);
        if flag(state, "powered") != power && opens(level, pos, None, power) {
            let s = with_flag(with_flag(state, "powered", power), "open", power);
            set_quiet(level, pos, s);
            if flag(state, "open") != power {
                play_varied(level, None, pos, &gate_sound(state, power));
                crate::game_event(level, open_event(power), pos, None, None);
            }
        }
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        let mut s = state;
        if flag(state, "open") {
            s = with_flag(s, "open", false);
        } else {
            let d = Dir::from_yaw(ctx.yaw);
            if facing(s) == d.opposite() {
                s = with_dir(s, "facing", d);
            }
            s = with_flag(s, "open", true);
        }
        crate::update::set_block(level, pos, s, flags::CLIENTS | flags::IMMEDIATE);
        let sound = gate_sound(s, flag(s, "open"));
        play_varied(level, Some(ctx.player), pos, &sound);
        crate::game_event(
            level,
            open_event(flag(s, "open")),
            pos,
            Some(ctx.player),
            None,
        );
        UseResult::Success
    }
}

/// Trapdoors.
pub struct Trapdoor;

impl Trapdoor {
    fn toggle(level: &mut dyn Level, state: u32, pos: Pos, by: Option<i32>) {
        let s = cycle(state, "open");
        set_quiet(level, pos, s);
        keep_water(level, s, pos);
        play_varied(level, by, pos, &trapdoor_sound(s, flag(s, "open")));
    }
}

impl Behaviour for Trapdoor {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let mut s = default;
        if !ctx.replacing_clicked && ctx.face.is_horizontal() {
            s = with_dir(s, "facing", ctx.face);
            let top = ctx.hit[1] - ctx.pos[1] as f64 > 0.5;
            s = with(s, "half", if top { "top" } else { "bottom" });
        } else {
            s = with_dir(s, "facing", ctx.horizontal_facing().opposite());
            s = with(
                s,
                "half",
                if ctx.face == Dir::Up { "bottom" } else { "top" },
            );
        }
        if has_neighbor_signal(level, ctx.pos) {
            s = with_flag(with_flag(s, "open", true), "powered", true);
        }
        Some(waterlog_from(level, ctx.pos, s))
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
    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        _source: u32,
        _moved: bool,
    ) {
        let signal = has_neighbor_signal(level, pos);
        if signal != flag(state, "powered") && opens(level, pos, None, signal) {
            let mut s = state;
            if flag(s, "open") != signal {
                s = with_flag(s, "open", signal);
                play_varied(level, None, pos, &trapdoor_sound(s, signal));
                crate::game_event(level, open_event(signal), pos, None, None);
            }
            set_quiet(level, pos, with_flag(s, "powered", signal));
            keep_water(level, s, pos);
        }
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if !opens_by_hand(state) {
            return UseResult::Pass;
        }
        Self::toggle(level, state, pos, Some(ctx.player));
        let open = !flag(state, "open");
        crate::game_event(level, open_event(open), pos, Some(ctx.player), None);
        UseResult::Success
    }
}

/// Doors.
pub struct Door;

fn is_door(state: u32) -> bool {
    magnetite_data::block_data::is_a(state, "DoorBlock")
}

fn full_collision_face(state: u32) -> bool {
    face_covers_part(state, Dir::Up, 0, 0, 16, 16) && full_collision(state)
}

fn hinge(level: &dyn Level, ctx: &PlaceContext) -> &'static str {
    let pos = ctx.pos;
    let place = ctx.horizontal_facing();
    let above = offset(pos, Dir::Up);
    let left = place.counter_clockwise();
    let right = place.clockwise();
    let lp = offset(pos, left);
    let la = offset(above, left);
    let rp = offset(pos, right);
    let ra = offset(above, right);
    let (ls, las, rs, ras) = (
        level.block(lp),
        level.block(la),
        level.block(rp),
        level.block(ra),
    );
    let balance = (if full_collision(ls) { -1 } else { 0 })
        + (if full_collision(las) { -1 } else { 0 })
        + (if full_collision(rs) { 1 } else { 0 })
        + (if full_collision(ras) { 1 } else { 0 });
    let door_left = is_door(ls) && prop(ls, "half") == Some("lower");
    let door_right = is_door(rs) && prop(rs, "half") == Some("lower");
    if (!door_left || door_right) && balance <= 0 {
        if (!door_right || door_left) && balance >= 0 {
            let (sx, sz) = (place.step()[0], place.step()[2]);
            let cx = ctx.hit[0] - pos[0] as f64;
            let cz = ctx.hit[2] - pos[2] as f64;
            if (sx >= 0 || cz >= 0.5)
                && (sx <= 0 || cz <= 0.5)
                && (sz >= 0 || cx <= 0.5)
                && (sz <= 0 || cx >= 0.5)
            {
                "left"
            } else {
                "right"
            }
        } else {
            "left"
        }
    } else {
        "right"
    }
}

impl Door {
    fn set_open(level: &mut dyn Level, state: u32, pos: Pos, open: bool, by: Option<i32>) {
        if flag(state, "open") != open {
            set_block_flags(level, pos, with_flag(state, "open", open));
            play_varied(level, by, pos, &door_sound(state, open));
            crate::game_event(level, open_event(open), pos, by, None);
        }
    }
}

fn set_block_flags(level: &mut dyn Level, pos: Pos, state: u32) {
    crate::update::set_block(level, pos, state, flags::CLIENTS | flags::IMMEDIATE);
}

impl Behaviour for Door {
    fn placement_state(&self, level: &dyn Level, ctx: &PlaceContext, default: u32) -> Option<u32> {
        let above = offset(ctx.pos, Dir::Up);
        if !level.is_loaded(above) {
            return None;
        }
        let a = level.block(above);
        if !behaviour(a).can_be_replaced(a, ctx) {
            return None;
        }
        let powered = has_neighbor_signal(level, ctx.pos) || has_neighbor_signal(level, above);
        let mut s = with_dir(default, "facing", ctx.horizontal_facing());
        s = with(s, "hinge", hinge(level, ctx));
        s = with_flag(s, "powered", powered);
        s = with_flag(s, "open", powered);
        Some(with(s, "half", "lower"))
    }
    fn placed_by(&self, level: &mut dyn Level, state: u32, pos: Pos, _player: Option<i32>) {
        let up = with(state, "half", "upper");
        crate::update::set_block(level, offset(pos, Dir::Up), up, flags::ALL);
    }
    fn update_shape(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        dir: Dir,
        _npos: Pos,
        n: u32,
    ) -> u32 {
        let lower = prop(state, "half") == Some("lower");
        if dir.axis() != "y" || lower != (dir == Dir::Up) {
            if lower && dir == Dir::Down && !self.can_survive(level, state, pos) {
                0
            } else {
                state
            }
        } else if same_block(n, state) && prop(n, "half") != prop(state, "half") {
            with(n, "half", prop(state, "half").unwrap_or("lower"))
        } else {
            0
        }
    }
    fn can_survive(&self, level: &dyn Level, state: u32, pos: Pos) -> bool {
        let below = level.block(offset(pos, Dir::Down));
        if prop(state, "half") == Some("lower") {
            full_collision_face(below) || face_sturdy(below, Dir::Up)
        } else {
            same_block(below, state)
        }
    }
    fn neighbor_changed(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        source: u32,
        _moved: bool,
    ) {
        let other = if prop(state, "half") == Some("lower") {
            Dir::Up
        } else {
            Dir::Down
        };
        let signal =
            has_neighbor_signal(level, pos) || has_neighbor_signal(level, offset(pos, other));
        if source != block_id(state)
            && signal != flag(state, "powered")
            && opens(level, pos, Some(offset(pos, other)), signal)
        {
            if signal != flag(state, "open") {
                play_varied(level, None, pos, &door_sound(state, signal));
                crate::game_event(level, open_event(signal), pos, None, None);
            }
            let s = with_flag(with_flag(state, "powered", signal), "open", signal);
            set_quiet(level, pos, s);
        }
    }
    fn player_will_destroy(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        player: i32,
        creative: bool,
    ) {
        if creative && prop(state, "half") == Some("upper") {
            prevent_bottom_drop(level, state, pos, player);
        }
    }
    fn use_without_item(
        &self,
        level: &mut dyn Level,
        state: u32,
        pos: Pos,
        ctx: &mut UseContext,
    ) -> UseResult {
        if !opens_by_hand(state) {
            return UseResult::Pass;
        }
        let s = cycle(state, "open");
        set_block_flags(level, pos, s);
        let sound = door_sound(s, flag(s, "open"));
        play_varied(level, Some(ctx.player), pos, &sound);
        crate::game_event(
            level,
            open_event(flag(s, "open")),
            pos,
            Some(ctx.player),
            None,
        );
        UseResult::Success
    }
}

// Game event of a door, trapdoor or gate that opened or closed.
fn open_event(open: bool) -> crate::GameEvent {
    if open {
        crate::GameEvent::BlockOpen
    } else {
        crate::GameEvent::BlockClose
    }
}

/// Removes the lower half without drops when a creative player breaks the upper half.
pub fn prevent_bottom_drop(level: &mut dyn Level, state: u32, pos: Pos, by: i32) {
    let below = offset(pos, Dir::Down);
    let b = level.block(below);
    if same_block(b, state) && prop(b, "half") == Some("lower") {
        let rest = if is_water_source(b) {
            block_default("minecraft:water")
        } else {
            0
        };
        crate::update::set_block(level, below, rest, 35);
        level.level_event_by(Some(by), 2001, below, b as i32);
    }
}

/// A wind burst opens or closes a door, trapdoor or fence gate.
pub fn wind_toggle(level: &mut dyn Level, pos: Pos) -> bool {
    let s = level.block(pos);
    let wind_opens = sound_set(s) != "iron";
    if is_door(s) {
        if prop(s, "half") == Some("lower") && wind_opens && !flag(s, "powered") {
            Door::set_open(level, s, pos, !flag(s, "open"), None);
        }
        return true;
    }
    if magnetite_data::block_data::is_a(s, "TrapDoorBlock") {
        if wind_opens && !flag(s, "powered") {
            Trapdoor::toggle(level, s, pos, None);
        }
        return true;
    }
    if is_gate(s) {
        if !flag(s, "powered") {
            let open = flag(s, "open");
            let n = with_flag(s, "open", !open);
            crate::update::set_block(level, pos, n, flags::ALL);
            play_varied(level, None, pos, &gate_sound(s, !open));
            crate::game_event(level, open_event(!open), pos, None, Some(s));
        }
        return true;
    }
    false
}

/// A mob opens or closes a door.
pub fn set_door_open(level: &mut dyn Level, pos: Pos, open: bool, by: i32) {
    let s = level.block(pos);
    if is_door(s) {
        Door::set_open(level, s, pos, open, Some(by));
    }
}
